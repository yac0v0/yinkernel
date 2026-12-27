//! 最小宿主示例（Web）：证明开发者嵌入音乐内核就能用。
//!
//! 宿主只做三件事：
//! 1. 组装音源（Archive.org 原生源 + 示例 MusicFree 插件）；
//! 2. 把内核 API 暴露成 HTTP：/api/search、/api/play-url、/api/lyric；
//! 3. 静态托管前端包 frontend/default（换包换样子，宿主不用改）。
//!
//! 用法: cargo run -p music-host-web -- [端口，默认 8765]
//! 打开 http://127.0.0.1:8765

use music_core::{aggregate_search, playlist_from_json, playlist_to_json,
                 resolve_with_fallback, Playlist, Song, Source};
use plugin_lx::{LxScript, LxSource};
use plugin_musicfree::subscription::SubscriptionManager;
use plugin_musicfree::{MusicFreePlugin, PluginConfig};
use search_platforms::playlist::{parse_playlist_link, resolve_playlist_link, PlaylistLink};
use search_platforms::PlatformSearchSource;
use source_archive::ArchiveSource;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use tiny_http::{Header, Method, Response, Server};

struct Host {
    sources: RwLock<Vec<Arc<dyn Source>>>,
    /// 洛雪脚本声明的平台（取链候选组装用）
    lx_platforms: Vec<String>,
    subscriptions: Mutex<SubscriptionManager>,
    probe_client: reqwest::Client,
    frontend_dir: PathBuf,
    runtime: tokio::runtime::Runtime,
}

impl Host {
    fn sources_snapshot(&self) -> Vec<Arc<dyn Source>> {
        self.sources.read().unwrap().clone()
    }
    fn find_source(&self, name: &str) -> Option<Arc<dyn Source>> {
        self.sources.read().unwrap().iter().find(|s| s.name() == name).cloned()
    }
    /// 音频流探测：Range 请求头 1KB，401/403/404/超时都算不可播，触发自动换源。
    async fn probe(&self, url: String) -> anyhow::Result<()> {
        let resp = self.probe_client.get(&url)
            .header("Range", "bytes=0-1023")
            .timeout(std::time::Duration::from_secs(10))
            .send().await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            anyhow::bail!("音频流探测 HTTP {}", status.as_u16())
        }
    }
}

fn main() -> anyhow::Result<()> {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8765);

    // 1) 组装音源：原生源 + 内核自有平台搜索层 + 用户导入的插件
    let mut sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];
    // 平台搜索层（kw/kg/tx/wy/mg 只查元数据+歌词，不取链；
    // MUSIC_PLATFORM_SEARCH=0 可关）
    if std::env::var("MUSIC_PLATFORM_SEARCH").as_deref() != Ok("0") {
        match PlatformSearchSource::all() {
            Ok(platforms) => {
                println!("已加载平台搜索层: {} 个平台（只搜不取链）", platforms.len());
                sources.extend(platforms);
            }
            Err(e) => eprintln!("平台搜索层加载失败: {e:#}"),
        }
    }
    let plugin_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/plugin-musicfree/examples/archive-real-plugin.js");
    match std::fs::read_to_string(&plugin_path)
        .map_err(anyhow::Error::from)
        .and_then(|code| {
            MusicFreePlugin::from_code("archive-real-plugin".into(), code, PluginConfig::new())
        }) {
        Ok(p) => {
            println!("已加载示例 MusicFree 插件: {}", p.name());
            sources.push(Arc::new(p));
        }
        Err(e) => eprintln!("示例插件加载失败（继续只用原生源）: {e:#}"),
    }

    let frontend_dir = std::env::var("MUSIC_FRONTEND_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/default")
        });

    // 洛雪脚本（仅取链型）：聚合搜索自动跳过，自动换源时补取链
    let lx_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/plugin-lx/examples/archive-lx-source.js");
    let mut lx_platforms: Vec<String> = Vec::new();
    match std::fs::read_to_string(&lx_path)
        .map_err(anyhow::Error::from)
        .and_then(LxScript::from_code)
    {
        Ok(script) => {
            lx_platforms = script.capabilities().keys().cloned().collect();
            let src = LxSource::new(script);
            println!("已加载示例洛雪脚本: {}（仅取链，平台 {:?}）", src.name(), lx_platforms);
            sources.push(Arc::new(src));
        }
        Err(e) => eprintln!("示例洛雪脚本加载失败: {e:#}"),
    }

    let subscriptions = SubscriptionManager::new(
        std::env::var("MUSIC_SUBSCRIPTIONS_FILE").ok().map(PathBuf::from))?;
    // 已订阅插件一并组装
    for plugin in subscriptions.installed().to_vec() {
        match subscriptions.load_installed(&plugin.platform) {
            Ok(p) => sources.push(Arc::new(p)),
            Err(e) => eprintln!("订阅插件 {} 加载失败: {e:#}", plugin.platform),
        }
    }

    let mut probe_builder = reqwest::Client::builder().user_agent("music-core-host/0.1.0");
    if let Ok(path) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&path) {
            for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                probe_builder = probe_builder.add_root_certificate(cert);
            }
        }
    }

    let host = Arc::new(Host {
        sources: RwLock::new(sources),
        lx_platforms,
        subscriptions: Mutex::new(subscriptions),
        probe_client: probe_builder.build()?,
        frontend_dir,
        runtime: tokio::runtime::Runtime::new()?,
    });

    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| anyhow::anyhow!("监听 {port} 失败: {e}"))?;
    println!("音乐内核宿主示例: http://127.0.0.1:{port}  ({} 个音源)", host.sources.read().unwrap().len());

    for request in server.incoming_requests() {
        let host = host.clone();
        std::thread::spawn(move || {
            if let Err(e) = handle(&host, request) {
                eprintln!("请求处理失败: {e:#}");
            }
        });
    }
    Ok(())
}

fn handle(host: &Arc<Host>, mut req: tiny_http::Request) -> anyhow::Result<()> {
    let url = req.url().to_string();
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (url.clone(), HashMap::new()),
    };

    match (req.method(), path.as_str()) {
        (Method::Get, "/api/search") => {
            let q = query.get("q").cloned().unwrap_or_default();
            let limit: usize = query.get("limit").and_then(|s| s.parse().ok()).unwrap_or(10);
            // platform=kw/kg/tx/wy/mg（或任意音源名）只查该源；缺省聚合全部
            let all = host.sources_snapshot();
            let scoped: Vec<Arc<dyn Source>> = match query.get("platform") {
                Some(p) if !p.is_empty() && p != "全部" => {
                    all.into_iter().filter(|s| s.name() == p).collect()
                }
                _ => all,
            };
            let (songs, errors) =
                host.runtime.block_on(aggregate_search(&scoped, &q, limit));
            json_response(req, 200, &serde_json::json!({
                "query": q, "songs": songs,
                "errors": errors.iter().map(|(n, e)| serde_json::json!({"source": n, "error": e})).collect::<Vec<_>>(),
            }))
        }
        (Method::Get, "/api/play-url") => match song_from_query(&query) {
            Ok(song) => {
                let fallback = query.get("fallback").map(|v| v == "1" || v == "true").unwrap_or(false);
                if !fallback {
                    return match host.find_source(&song.source) {
                        Some(src) => match host.runtime.block_on(src.play_url(&song)) {
                            Ok(url) => json_response(req, 200, &serde_json::json!({ "url": url })),
                            Err(e) => json_response(req, 502, &serde_json::json!({ "error": format!("{e:#}") })),
                        },
                        None => json_response(req, 404, &serde_json::json!({ "error": format!("未知音源: {}", song.source) })),
                    };
                }
                // 自动换源：原歌曲 + 同名聚合结果 + 洛雪取链候选，逐个取链+探测
                let sources = host.sources_snapshot();
                let host2 = host.clone();
                let result = host.runtime.block_on(async move {
                    let mut candidates = vec![song.clone()];
                    let (found, _) = aggregate_search(
                        &sources, &format!("{} {}", song.title, song.artist), 10).await;
                    for cand in found {
                        // 只留能取链的候选（平台搜索层只搜不取链，进候选只会刷失败记录）
                        let playable = sources.iter()
                            .find(|s| s.name() == cand.source)
                            .map(|s| s.capabilities().play_url).unwrap_or(false);
                        // 标题必须对得上才算换源候选，宁可明示失败不播错歌
                        // （2026-12-27 实测：无门槛时 QQ 歌单曲目换到了无关的翻唱条目）
                        if playable && title_matches(&song.title, &cand.title)
                            && !candidates.iter().any(|c| c.source == cand.source && c.id == cand.id) {
                            candidates.push(cand);
                        }
                    }
                    // 洛雪仅取链候选：搜索层产出的 lxMusicInfo 直接喂脚本；
                    // 脚本没声明该平台时退回 local + 原歌曲 id（示例脚本形态）
                    if let Some(lx) = sources.iter().find(|s| s.name().starts_with("lx:")) {
                        let lx_platform = song.extra.get("lxPlatform")
                            .and_then(|v| v.as_str()).unwrap_or("local").to_string();
                        let mut lx_song = song.clone();
                        lx_song.source = lx.name().to_string();
                        if host2.lx_platforms.contains(&lx_platform)
                            && song.extra.get("lxMusicInfo").is_some() {
                            lx_song.extra = serde_json::json!({
                                "lxPlatform": lx_platform,
                                "lxMusicInfo": song.extra["lxMusicInfo"].clone(),
                            });
                            // 平台歌曲本身取不了链，洛雪候选排到最前
                            candidates.insert(0, lx_song);
                        } else if host2.lx_platforms.iter().any(|p| p == "local") {
                            lx_song.extra = serde_json::json!({
                                "lxPlatform": "local", "lxMusicInfo": { "id": song.id },
                            });
                            candidates.push(lx_song);
                        }
                    }
                    resolve_with_fallback(&sources, &candidates, |url| {
                        let host = host2.clone();
                        async move { host.probe(url).await }
                    }).await
                });
                match result {
                    Ok(res) => json_response(req, 200, &serde_json::json!({
                        "url": res.url, "song": res.song,
                        "switched": res.switched, "attempts": res.attempts,
                    })),
                    Err(e) => json_response(req, 502, &serde_json::json!({ "error": format!("{e:#}") })),
                }
            }
            Err(e) => json_response(req, 400, &serde_json::json!({ "error": e })),
        },
        (Method::Get, "/api/lyric") => match song_from_query(&query) {
            Ok(song) => match host.find_source(&song.source) {
                Some(src) => match host.runtime.block_on(src.lyric(&song)) {
                    Ok(lyric) => json_response(req, 200, &serde_json::json!({ "lyric": lyric })),
                    Err(e) => json_response(req, 502, &serde_json::json!({ "error": format!("{e:#}") })),
                },
                None => json_response(req, 404, &serde_json::json!({ "error": format!("未知音源: {}", song.source) })),
            },
            Err(e) => json_response(req, 400, &serde_json::json!({ "error": e })),
        },
        (Method::Get, "/api/sources") => {
            let snapshot = host.sources_snapshot();
            let names: Vec<String> = snapshot.iter()
                .map(|s| s.name().to_string()).collect();
            let detail: Vec<_> = snapshot.iter().map(|s| {
                let caps = s.capabilities();
                serde_json::json!({
                    "name": s.name(),
                    "label": search_platforms::platform_label(s.name()),
                    "search": caps.search, "playUrl": caps.play_url, "lyric": caps.lyric,
                })
            }).collect();
            json_response(req, 200, &serde_json::json!({
                "sources": names, "detail": detail,
                "platforms": search_platforms::PLATFORMS.iter()
                    .map(|(code, label)| serde_json::json!({"code": code, "label": label}))
                    .collect::<Vec<_>>(),
            }))
        }
        (Method::Get, "/api/plugins") => {
            let mgr = host.subscriptions.lock().unwrap();
            json_response(req, 200, &serde_json::json!({
                "subscriptions": mgr.sources(),
                "installed": mgr.installed().iter().map(|p| serde_json::json!({
                    "platform": p.platform, "version": p.version,
                    "author": p.author, "srcUrl": p.src_url,
                    "subscriptionUrl": p.subscription_url,
                })).collect::<Vec<_>>(),
            }))
        }
        (Method::Post, "/api/plugins/subscribe") => {
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let url = parsed["url"].as_str().unwrap_or("").to_string();
            let name = parsed["name"].as_str().unwrap_or("订阅").to_string();
            if url.is_empty() {
                return json_response(req, 400, &serde_json::json!({ "error": "缺少 url" }));
            }
            // 导入（预检+安装），新装插件立即组装进音源列表
            let outcomes = {
                let mut mgr = host.subscriptions.lock().unwrap();
                host.runtime.block_on(mgr.import_subscription(&name, &url))
            };
            match outcomes {
                Ok(outcomes) => {
                    let mgr = host.subscriptions.lock().unwrap();
                    for outcome in outcomes.iter().filter(|o| o.ok) {
                        if let Some(platform) = &outcome.platform {
                            if host.find_source(platform).is_none() {
                                if let Ok(p) = mgr.load_installed(platform) {
                                    host.sources.write().unwrap().push(Arc::new(p));
                                }
                            }
                        }
                    }
                    drop(mgr);
                    json_response(req, 200, &serde_json::json!({ "outcomes": outcomes }))
                }
                Err(e) => json_response(req, 502, &serde_json::json!({ "error": format!("{e:#}") })),
            }
        }
        (Method::Post, "/api/plugins/check-updates") => {
            let updates = {
                let mgr = host.subscriptions.lock().unwrap();
                host.runtime.block_on(mgr.check_updates())
            };
            json_response(req, 200, &serde_json::json!({ "updates": updates }))
        }
        (Method::Get, "/api/playlist/formats") => {
            json_response(req, 200, &serde_json::json!({
                "platforms": search_platforms::PLATFORMS.iter()
                    .map(|(code, label)| serde_json::json!({"code": code, "label": label}))
                    .collect::<Vec<_>>(),
                "hint": "粘贴网易云/QQ音乐/酷狗/酷我/咪咕歌单分享链接（含分享文案、短链），或纯 ID 并指定平台；识别不了的链接会交给已装 MusicFree 插件的 importPlaylist/importMusicSheet",
            }))
        }
        (Method::Post, "/api/playlist/import") => {
            let parsed = read_json_body(&mut req);
            let input = parsed["input"].as_str().unwrap_or("").trim().to_string();
            let hint = parsed["platform"].as_str()
                .filter(|p| !p.is_empty()).map(|p| p.to_string());
            if input.is_empty() {
                return json_response(req, 400, &serde_json::json!({ "error": "缺少 input（歌单链接/ID）" }));
            }
            let host2 = host.clone();
            let result = host.runtime.block_on(async move {
                import_playlist(&host2, &input, hint.as_deref()).await
            });
            match result {
                Ok((playlist, via)) => json_response(req, 200, &serde_json::json!({
                    "playlist": playlist, "via": via,
                })),
                Err((status, error)) => json_response(req, status,
                    &serde_json::json!({ "error": error })),
            }
        }
        (Method::Post, "/api/playlist/import-file") => {
            let parsed = read_json_body(&mut req);
            let content = parsed["content"].as_str().unwrap_or("");
            match playlist_from_json(content) {
                Ok(playlist) => json_response(req, 200, &serde_json::json!({
                    "playlist": playlist, "via": "本地歌单文件",
                })),
                Err(e) => json_response(req, 400,
                    &serde_json::json!({ "error": format!("{e:#}") })),
            }
        }
        (Method::Post, "/api/playlist/export") => {
            let parsed = read_json_body(&mut req);
            let playlist: Result<Playlist, _> =
                serde_json::from_value(parsed["playlist"].clone());
            match playlist {
                Ok(playlist) => match playlist_to_json(&playlist) {
                    Ok(content) => {
                        let safe: String = playlist.title.chars()
                            .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
                            .take(60).collect();
                        let filename = if safe.trim_matches('_').is_empty() {
                            "playlist.yinkernel.json".to_string()
                        } else {
                            format!("{safe}.yinkernel.json")
                        };
                        json_response(req, 200, &serde_json::json!({
                            "filename": filename, "content": content,
                        }))
                    }
                    Err(e) => json_response(req, 500,
                        &serde_json::json!({ "error": format!("{e:#}") })),
                },
                Err(e) => json_response(req, 400,
                    &serde_json::json!({ "error": format!("playlist 不是合法 Playlist JSON: {e}") })),
            }
        }
        (Method::Get, _) => serve_static(host, req, &path),
        _ => json_response(req, 405, &serde_json::json!({ "error": "method not allowed" })),
    }
}

/// 换源候选标题匹配：归一化（小写、去标点空格）后相等或互为包含
/// （「晴天」与「晴天 (女声版)」算同一首，「我们没有在一起」与「卜卦」不算）。
fn title_matches(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().chars()
        .filter(|c| c.is_alphanumeric()).collect::<String>();
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

fn read_json_body(req: &mut tiny_http::Request) -> serde_json::Value {
    let mut body = String::new();
    let _ = req.as_reader().read_to_string(&mut body);
    serde_json::from_str(&body).unwrap_or_default()
}

/// 歌单导入分发：平台链接/ID 走内核搜索层（只查公开元数据），
/// 识别不了的链接交给已装 MusicFree 插件 importPlaylist/importMusicSheet。
/// 返回 (歌单, 导入通道说明)；失败带 HTTP 状态与明示原因。
async fn import_playlist(
    host: &Arc<Host>,
    input: &str,
    platform_hint: Option<&str>,
) -> Result<(Playlist, String), (u16, String)> {
    match parse_playlist_link(input, platform_hint) {
        Ok(link) => {
            let link = match link {
                PlaylistLink::Ref { .. } => link,
                PlaylistLink::Resolve { url, .. } => {
                    resolve_playlist_link(&url).await
                        .map_err(|e| (502, format!("{e:#}")))?
                }
            };
            let PlaylistLink::Ref { platform, id } = link else {
                return Err((502, "短链落地后仍未解析出歌单 ID".into()));
            };
            let label = search_platforms::platform_label(platform).unwrap_or(platform);
            let Some(src) = host.find_source(platform) else {
                return Err((502, format!(
                    "平台搜索层未启用（{label}），无法导入该歌单；去掉 MUSIC_PLATFORM_SEARCH=0 后重试")));
            };
            match src.playlist(&id).await {
                Ok(Some(playlist)) => Ok((playlist, format!("{label}公开歌单"))),
                Ok(None) => Err((502, format!("{label}歌单 {id} 导入无结果"))),
                Err(e) => Err((502, format!("{e:#}"))),
            }
        }
        Err(parse_err) => {
            // 交给插件：平台搜索层与仅取链源不参与（它们已在上面判定过）
            let mut notes = Vec::new();
            for src in host.sources_snapshot() {
                if search_platforms::platform_label(src.name()).is_some()
                    || src.name().starts_with("lx:") {
                    continue;
                }
                match src.import_playlist(input).await {
                    Ok(Some(playlist)) => {
                        return Ok((playlist, format!("插件 {}", src.name())));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        // 插件错误常带 JS 堆栈，只留第一行给用户看
                        let msg = format!("{e:#}");
                        let first = msg.lines().next().unwrap_or("").trim();
                        notes.push(format!("{}: {first}", src.name()));
                    }
                }
            }
            let mut error = format!("{parse_err:#}");
            if !notes.is_empty() {
                error.push_str(&format!("；插件导入也未成功（{}）", notes.join("；")));
            }
            Err((400, error))
        }
    }
}

/// 前端把整首 Song JSON 编码进 ?song= 传回，extra 扩展字段原样透传给插件。
fn song_from_query(query: &HashMap<String, String>) -> Result<Song, String> {
    let raw = query.get("song").ok_or("缺少 song 参数")?;
    serde_json::from_str(raw).map_err(|e| format!("song 参数不是合法 Song JSON: {e}"))
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| {
            (
                urlencoding::decode(k).unwrap_or_default().into_owned(),
                urlencoding::decode(&v.replace('+', " ")).unwrap_or_default().into_owned(),
            )
        })
        .collect()
}

fn json_response(req: tiny_http::Request, status: u16, body: &serde_json::Value) -> anyhow::Result<()> {
    let data = serde_json::to_vec(body)?;
    let resp = Response::from_data(data)
        .with_status_code(status)
        .with_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap());
    req.respond(resp)?;
    Ok(())
}

fn serve_static(host: &Host, req: tiny_http::Request, path: &str) -> anyhow::Result<()> {
    let rel = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
    // 防目录穿越：只允许前端包目录内的普通文件
    if rel.contains("..") {
        return json_response(req, 403, &serde_json::json!({ "error": "forbidden" }));
    }
    let file = host.frontend_dir.join(rel);
    let mut buf = Vec::new();
    match std::fs::File::open(&file).and_then(|mut f| f.read_to_end(&mut buf)) {
        Ok(_) => {
            let ctype = match file.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("json") => "application/json; charset=utf-8",
                Some("png") => "image/png",
                Some("svg") => "image/svg+xml",
                _ => "application/octet-stream",
            };
            let resp = Response::from_data(buf)
                .with_header(Header::from_bytes(&b"Content-Type"[..], ctype.as_bytes()).unwrap());
            req.respond(resp)?;
            Ok(())
        }
        Err(_) => json_response(req, 404, &serde_json::json!({ "error": "not found" })),
    }
}
