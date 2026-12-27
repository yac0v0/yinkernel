//! Tauri 宿主：同一前端包 + 同一内核，换宿主不换前端。
//!
//! 前端包 frontend/default 内置 transport 抽象：web 宿主走 HTTP /api/*，
//! Tauri 里检测到 window.__TAURI__ 后自动走 invoke command，本文件提供
//! 与 host-web 完全同名同语义的 command：sources/search/play_url/lyric/
//! playlist_import/playlist_import_file/playlist_export。
//! 音源组装与 host-web 一致：Archive.org 原生源 + 五平台搜索层 +
//! 示例 MusicFree 插件 + 示例洛雪脚本 + 已订阅插件。

use music_core::{aggregate_search, playlist_from_json, playlist_to_json,
                 resolve_with_fallback, Playlist, Song, Source};
use plugin_lx::{LxScript, LxSource};
use plugin_musicfree::subscription::SubscriptionManager;
use plugin_musicfree::{MusicFreePlugin, PluginConfig};
use search_platforms::playlist::{parse_playlist_link, resolve_playlist_link, PlaylistLink};
use search_platforms::PlatformSearchSource;
use source_archive::ArchiveSource;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

struct Kernel {
    sources: RwLock<Vec<Arc<dyn Source>>>,
    lx_platforms: Vec<String>,
    #[allow(dead_code)]
    subscriptions: Mutex<SubscriptionManager>,
    probe_client: reqwest::Client,
}

impl Kernel {
    fn new() -> anyhow::Result<Self> {
        let mut sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];
        if std::env::var("MUSIC_PLATFORM_SEARCH").as_deref() != Ok("0") {
            match PlatformSearchSource::all() {
                Ok(platforms) => {
                    println!("已加载平台搜索层: {} 个平台（只搜不取链）", platforms.len());
                    sources.extend(platforms);
                }
                Err(e) => eprintln!("平台搜索层加载失败: {e:#}"),
            }
        }
        // 示例插件路径：开发期相对仓库；打包分发时应改为 resource_dir 资源
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let plugin_path = base.join("crates/plugin-musicfree/examples/archive-real-plugin.js");
        match std::fs::read_to_string(&plugin_path)
            .map_err(anyhow::Error::from)
            .and_then(|code| MusicFreePlugin::from_code(
                "archive-real-plugin".into(), code, PluginConfig::new()))
        {
            Ok(p) => { println!("已加载示例 MusicFree 插件: {}", p.name()); sources.push(Arc::new(p)); }
            Err(e) => eprintln!("示例插件加载失败（继续只用原生源）: {e:#}"),
        }
        let lx_path = base.join("crates/plugin-lx/examples/archive-lx-source.js");
        let mut lx_platforms: Vec<String> = Vec::new();
        match std::fs::read_to_string(&lx_path).map_err(anyhow::Error::from).and_then(LxScript::from_code) {
            Ok(script) => {
                lx_platforms = script.capabilities().keys().cloned().collect();
                let src = LxSource::new(script);
                println!("已加载示例洛雪脚本: {}（仅取链，平台 {:?}）", src.name(), lx_platforms);
                sources.push(Arc::new(src));
            }
            Err(e) => eprintln!("示例洛雪脚本加载失败: {e:#}"),
        }
        let subscriptions = SubscriptionManager::new(
            std::env::var("MUSIC_SUBSCRIPTIONS_FILE").ok().map(std::path::PathBuf::from))?;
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
        Ok(Self { sources: RwLock::new(sources), lx_platforms,
                  subscriptions: Mutex::new(subscriptions),
                  probe_client: probe_builder.build()? })
    }
    fn snapshot(&self) -> Vec<Arc<dyn Source>> { self.sources.read().unwrap().clone() }
    fn find(&self, name: &str) -> Option<Arc<dyn Source>> {
        self.sources.read().unwrap().iter().find(|s| s.name() == name).cloned()
    }
    async fn probe(&self, url: String) -> anyhow::Result<()> {
        let resp = self.probe_client.get(&url).header("Range", "bytes=0-1023")
            .timeout(std::time::Duration::from_secs(10)).send().await?;
        if resp.status().is_success() { Ok(()) }
        else { anyhow::bail!("音频流探测 HTTP {}", resp.status().as_u16()) }
    }
}

fn title_matches(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

#[tauri::command]
fn sources(kernel: tauri::State<'_, Kernel>) -> serde_json::Value {
    let snapshot = kernel.snapshot();
    let names: Vec<String> = snapshot.iter().map(|s| s.name().to_string()).collect();
    let detail: Vec<_> = snapshot.iter().map(|s| {
        let caps = s.capabilities();
        serde_json::json!({"name": s.name(), "label": search_platforms::platform_label(s.name()),
            "search": caps.search, "playUrl": caps.play_url, "lyric": caps.lyric})
    }).collect();
    serde_json::json!({"sources": names, "detail": detail,
        "platforms": search_platforms::PLATFORMS.iter()
            .map(|(code, label)| serde_json::json!({"code": code, "label": label}))
            .collect::<Vec<_>>()})
}

#[tauri::command]
async fn search(kernel: tauri::State<'_, Kernel>, q: String, limit: Option<usize>,
                platform: Option<String>) -> Result<serde_json::Value, String> {
    let all = kernel.snapshot();
    let scoped: Vec<Arc<dyn Source>> = match platform.as_deref() {
        Some(p) if !p.is_empty() && p != "全部" =>
            all.into_iter().filter(|s| s.name() == p).collect(),
        _ => all,
    };
    let (songs, errors) = aggregate_search(&scoped, &q, limit.unwrap_or(10)).await;
    Ok(serde_json::json!({"query": q, "songs": songs,
        "errors": errors.iter().map(|(n, e)| serde_json::json!({"source": n, "error": e}))
            .collect::<Vec<_>>()}))
}

#[tauri::command]
async fn play_url(kernel: tauri::State<'_, Kernel>, song: Song,
                  fallback: Option<bool>) -> Result<serde_json::Value, String> {
    if !fallback.unwrap_or(false) {
        let src = kernel.find(&song.source)
            .ok_or_else(|| format!("未知音源: {}", song.source))?;
        let url = src.play_url(&song).await.map_err(|e| format!("{e:#}"))?;
        return Ok(serde_json::json!({"url": url}));
    }
    let sources = kernel.snapshot();
    let mut candidates = vec![song.clone()];
    let (found, _) = aggregate_search(&sources, &format!("{} {}", song.title, song.artist), 10).await;
    for cand in found {
        let playable = sources.iter().find(|s| s.name() == cand.source)
            .map(|s| s.capabilities().play_url).unwrap_or(false);
        if playable && title_matches(&song.title, &cand.title)
            && !candidates.iter().any(|c| c.source == cand.source && c.id == cand.id) {
            candidates.push(cand);
        }
    }
    if let Some(lx) = sources.iter().find(|s| s.name().starts_with("lx:")) {
        let lx_platform = song.extra.get("lxPlatform")
            .and_then(|v| v.as_str()).unwrap_or("local").to_string();
        let mut lx_song = song.clone();
        lx_song.source = lx.name().to_string();
        if kernel.lx_platforms.contains(&lx_platform) && song.extra.get("lxMusicInfo").is_some() {
            lx_song.extra = serde_json::json!({"lxPlatform": lx_platform,
                "lxMusicInfo": song.extra["lxMusicInfo"].clone()});
            candidates.insert(0, lx_song);
        } else if kernel.lx_platforms.iter().any(|p| p == "local") {
            lx_song.extra = serde_json::json!({"lxPlatform": "local",
                "lxMusicInfo": {"id": song.id}});
            candidates.push(lx_song);
        }
    }
    // probe 闭包需要 &Kernel 的 client，克隆一份 client（reqwest Client 本身是 Arc）
    let client = kernel.probe_client.clone();
    let res = resolve_with_fallback(&sources, &candidates, move |url| {
        let client = client.clone();
        async move {
            let resp = client.get(&url).header("Range", "bytes=0-1023")
                .timeout(std::time::Duration::from_secs(10)).send().await?;
            if resp.status().is_success() { Ok(()) }
            else { anyhow::bail!("音频流探测 HTTP {}", resp.status().as_u16()) }
        }
    }).await.map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({"url": res.url, "song": res.song,
        "switched": res.switched, "attempts": res.attempts}))
}

#[tauri::command]
async fn lyric(kernel: tauri::State<'_, Kernel>, song: Song) -> Result<serde_json::Value, String> {
    let src = kernel.find(&song.source)
        .ok_or_else(|| format!("未知音源: {}", song.source))?;
    let lyric = src.lyric(&song).await.map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({"lyric": lyric}))
}

#[tauri::command]
async fn playlist_import(kernel: tauri::State<'_, Kernel>, input: String,
                         platform: Option<String>) -> Result<serde_json::Value, String> {
    let (playlist, via) = import_playlist(&kernel, input.trim(), platform.as_deref()).await
        .map_err(|(_, e)| e)?;
    Ok(serde_json::json!({"playlist": playlist, "via": via}))
}

#[tauri::command]
fn playlist_import_file(content: String) -> Result<serde_json::Value, String> {
    let playlist = playlist_from_json(&content).map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({"playlist": playlist, "via": "本地歌单文件"}))
}

#[tauri::command]
fn playlist_export(playlist: Playlist) -> Result<serde_json::Value, String> {
    let content = playlist_to_json(&playlist).map_err(|e| format!("{e:#}"))?;
    let safe: String = playlist.title.chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .take(60).collect();
    let filename = if safe.trim_matches('_').is_empty() {
        "playlist.yinkernel.json".to_string()
    } else { format!("{safe}.yinkernel.json") };
    Ok(serde_json::json!({"filename": filename, "content": content}))
}

async fn import_playlist(kernel: &Kernel, input: &str, platform_hint: Option<&str>)
    -> Result<(Playlist, String), (u16, String)> {
    match parse_playlist_link(input, platform_hint) {
        Ok(link) => {
            let link = match link {
                PlaylistLink::Ref { .. } => link,
                PlaylistLink::Resolve { url, .. } =>
                    resolve_playlist_link(&url).await.map_err(|e| (502, format!("{e:#}")))?,
            };
            let PlaylistLink::Ref { platform, id } = link else {
                return Err((502, "短链落地后仍未解析出歌单 ID".into()));
            };
            let label = search_platforms::platform_label(platform).unwrap_or(platform);
            let Some(src) = kernel.find(platform) else {
                return Err((502, format!("平台搜索层未启用（{label}），无法导入该歌单")));
            };
            match src.playlist(&id).await {
                Ok(Some(playlist)) => Ok((playlist, format!("{label}公开歌单"))),
                Ok(None) => Err((502, format!("{label}歌单 {id} 导入无结果"))),
                Err(e) => Err((502, format!("{e:#}"))),
            }
        }
        Err(parse_err) => {
            let mut notes = Vec::new();
            for src in kernel.snapshot() {
                if search_platforms::platform_label(src.name()).is_some()
                    || src.name().starts_with("lx:") { continue; }
                match src.import_playlist(input).await {
                    Ok(Some(playlist)) => return Ok((playlist, format!("插件 {}", src.name()))),
                    Ok(None) => {}
                    Err(e) => {
                        let msg = format!("{e:#}");
                        notes.push(format!("{}: {}", src.name(),
                            msg.lines().next().unwrap_or("").trim()));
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

/// 无头自测：MUSIC_TAURI_SELFTEST=1 时不打开窗口，直接用与 command
/// 相同的内核路径真实搜索+取链+探测，打印结果后退出（CI/无显示器验证用）。
fn selftest(kernel: &Kernel) -> i32 {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    rt.block_on(async {
        let sources = kernel.snapshot();
        println!("SELFTEST sources={:?}", sources.iter().map(|s| s.name()).collect::<Vec<_>>());
        let (songs, errors) = aggregate_search(&sources, "jazz piano", 10).await;
        println!("SELFTEST search songs={} errors={}", songs.len(), errors.len());
        for song in songs.iter().filter(|s| sources.iter()
            .find(|x| x.name() == s.source).map(|x| x.capabilities().play_url).unwrap_or(false)) {
            if let Some(src) = kernel.find(&song.source) {
                match src.play_url(song).await {
                    Ok(url) => match kernel.probe(url.clone()).await {
                        Ok(()) => { println!("SELFTEST play_url ok title={} url={}", song.title, url);
                                    return 0; }
                        Err(e) => println!("SELFTEST probe fail {}: {e:#}", song.title),
                    },
                    Err(e) => println!("SELFTEST play_url fail {}: {e:#}", song.title),
                }
            }
        }
        println!("SELFTEST FAILED no playable song");
        1
    })
}

fn main() {
    let kernel = Kernel::new().expect("内核初始化失败");
    if std::env::var("MUSIC_TAURI_SELFTEST").as_deref() == Ok("1") {
        std::process::exit(selftest(&kernel));
    }
    tauri::Builder::default()
        .manage(kernel)
        .invoke_handler(tauri::generate_handler![
            sources, search, play_url, lyric,
            playlist_import, playlist_import_file, playlist_export])
        .run(tauri::generate_context!())
        .expect("Tauri 宿主启动失败");
}
