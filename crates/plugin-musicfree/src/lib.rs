//! MusicFree 插件兼容加载器。
//!
//! 真实格式：CommonJS `module.exports`、async 方法、require 内置包。
//! 沙箱：rquickjs（QuickJS），一插件一实例线程一 context。
//! 宿主只注入 HTTP 桥 / storage / 随机数 / 日志，插件碰不到文件系统。
//! 内置包垫片在 `shims/`：真实 npm 包预打包（crypto-js/dayjs/qs/he/big-integer/cheerio）
//! + 手写 prelude（axios 语义复刻、Buffer/URL/env/fetch/storage 等）。
//!
//! Promise 桥：插件 async 方法 await 宿主请求时，宿主 HTTP 在 Rust 侧同步完成并
//! 立即 resolve，调用线程泵 QuickJS job 队列 + 定时器直到 Promise 落定；
//! 单次调用超时由 interrupt handler 兜底杀死失控脚本。

use async_trait::async_trait;

pub mod contracts;
pub mod manifest;
pub mod subscription;
use music_core::{lock_recover, url_host_blocked, Lyric, LyricLine, Playlist, Song, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PRELUDE: &str = include_str!("../shims/prelude.js");
const BUNDLES: [(&str, &str); 6] = [
    ("crypto-js", include_str!("../shims/bundles/crypto-js.js")),
    ("dayjs", include_str!("../shims/bundles/dayjs.js")),
    ("qs", include_str!("../shims/bundles/qs.js")),
    ("he", include_str!("../shims/bundles/he.js")),
    ("big-integer", include_str!("../shims/bundles/big-integer.js")),
    ("cheerio", include_str!("../shims/bundles/cheerio.js")),
];

#[derive(Debug, Clone, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub entry: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PluginConfig {
    /// env.getUserVariables() 返回值
    pub user_variables: Value,
    /// storage 落盘目录（None = 仅内存）
    pub storage_dir: Option<PathBuf>,
    /// 单次方法调用超时
    pub call_timeout: Duration,
    /// 是否允许插件联网。安装预检时关掉：在无网络沙箱里求值取元数据。
    pub network_enabled: bool,
}

impl PluginConfig {
    pub fn new() -> Self {
        Self { user_variables: json!({}), storage_dir: None, call_timeout: Duration::from_secs(30), network_enabled: true }
    }
}
impl Default for PluginConfig {
    fn default() -> Self { Self::new() }
}

/// 插件元信息（加载时从 module.exports 提取，旧别名已归一化）
#[derive(Debug, Clone)]
pub struct PluginMeta {
    pub platform: Option<String>,
    pub author: Option<String>,
    pub version: String,
    pub src_url: Option<String>,
    /// 已归一化：旧别名 sheet -> playlist
    pub supported_search_types: Vec<String>,
    pub methods: Vec<String>,
}

struct Cmd {
    method: String,
    args: Value,
    reply: mpsc::Sender<anyhow::Result<Value>>,
}

pub struct MusicFreePlugin {
    name: String,
    meta: PluginMeta,
    tx: mpsc::Sender<Cmd>,
    /// 取链缓存：(platform,id,quality) -> (url, 过期时刻)；maxAge 缺省 600 秒
    cache: Mutex<HashMap<(String, String, String), (String, Option<Instant>)>>,
}

impl MusicFreePlugin {
    pub fn load_from_manifest(manifest_path: &Path) -> anyhow::Result<Self> {
        let manifest: PluginManifest =
            serde_json::from_str(&std::fs::read_to_string(manifest_path)?)?;
        let dir = manifest_path.parent().unwrap_or(Path::new("."));
        let code = std::fs::read_to_string(dir.join(&manifest.entry))?;
        Self::from_code(manifest.name, code, PluginConfig::new())
    }

    pub fn from_code(name: String, code: String, config: PluginConfig) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (meta_tx, meta_rx) = mpsc::channel::<anyhow::Result<PluginMeta>>();
        let thread_name = name.clone();
        std::thread::Builder::new()
            .name(format!("mf-plugin-{thread_name}"))
            .spawn(move || run_instance(code, config, rx, meta_tx))?;
        let meta = meta_rx.recv().map_err(|_| anyhow::anyhow!("插件实例线程启动失败"))??;
        let name = meta.platform.clone().unwrap_or(name);
        Ok(Self { name, meta, tx, cache: Mutex::new(HashMap::new()) })
    }

    pub fn meta(&self) -> &PluginMeta { &self.meta }

    /// 安装预检：在无网络沙箱里求值插件代码，只取元数据，不安装。
    /// platform 缺失视为无效插件。
    pub fn precheck(code: &str) -> anyhow::Result<PluginMeta> {
        let mut config = PluginConfig::new();
        config.network_enabled = false;
        config.call_timeout = Duration::from_secs(5);
        let plugin = Self::from_code("precheck".into(), code.to_string(), config)?;
        let meta = plugin.meta().clone();
        if meta.platform.as_deref().unwrap_or("").is_empty() {
            anyhow::bail!("插件缺少 platform 字段，判定无效");
        }
        Ok(meta)
    }

    async fn call(&self, method: &str, args: Value) -> anyhow::Result<Value> {
        let tx = self.tx.clone();
        let method = method.to_string();
        tokio::task::spawn_blocking(move || {
            let (reply_tx, reply_rx) = mpsc::channel();
            tx.send(Cmd { method, args, reply: reply_tx })
                .map_err(|_| anyhow::anyhow!("插件实例已退出"))?;
            reply_rx.recv().map_err(|_| anyhow::anyhow!("插件实例无响应"))?
        })
        .await?
    }

    /// getMediaSource，带 platform+id+quality 缓存。quality: low/standard/high/super
    pub async fn media_source(&self, song: &Song, quality: &str) -> anyhow::Result<String> {
        let key = (self.name.clone(), song.id.clone(), quality.to_string());
        if let Some((url, expiry)) = lock_recover(&self.cache).get(&key) {
            if expiry.map(|e| Instant::now() < e).unwrap_or(true) {
                return Ok(url.clone());
            }
        }
        let result = self.call("getMediaSource", json!([song_to_item(song), quality])).await?;
        let url = result.get("url").and_then(|u| u.as_str())
            .ok_or_else(|| anyhow::anyhow!("插件 getMediaSource 未返回 url: {result}"))?
            .to_string();
        let expiry = match result.get("maxAge").and_then(|v| v.as_f64()) {
            Some(age) if age < 0.0 => None,
            Some(age) => Some(Instant::now() + Duration::from_secs_f64(age)),
            None => Some(Instant::now() + Duration::from_secs(600)),
        };
        lock_recover(&self.cache).insert(key, (url.clone(), expiry));
        Ok(url)
    }
}

fn song_to_item(song: &Song) -> Value {
    // extra 里存着插件原始媒体项，原样传回（扩展字段透传）
    if song.extra.is_object() {
        let mut item = song.extra.clone();
        item["platform"] = json!(song.source);
        item["id"] = json!(song.id);
        return item;
    }
    json!({
        "platform": song.source, "id": song.id, "title": song.title,
        "artist": song.artist, "album": song.album, "artwork": song.cover_url,
        "duration": song.duration_secs,
    })
}

fn item_to_song(item: &Value, source: &str) -> Option<Song> {
    let id = match item.get("id")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let s = |k: &str| item.get(k).and_then(|v| v.as_str()).map(|v| v.to_string());
    Some(Song {
        id,
        source: source.to_string(),
        title: s("title").unwrap_or_else(|| "Unknown".into()),
        artist: s("artist").unwrap_or_else(|| "Unknown".into()),
        album: s("album"),
        duration_secs: item.get("duration").and_then(|v| v.as_f64()).map(|d| d as u64),
        cover_url: s("artwork"),
        extra: item.clone(),
    })
}

#[async_trait]
impl Source for MusicFreePlugin {
    fn name(&self) -> &str { &self.name }

    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>> {
        let result = self.call("search", json!([query, 1, "music"])).await?;
        // 真实格式 {isEnd, data[]}；旧原型格式直接数组，两者都收
        let data = if let Some(arr) = result.as_array() {
            arr.clone()
        } else {
            result.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default()
        };
        Ok(data.iter().filter_map(|i| item_to_song(i, &self.name)).take(limit).collect())
    }

    async fn play_url(&self, song: &Song) -> anyhow::Result<String> {
        self.media_source(song, "standard").await
    }

    async fn lyric(&self, song: &Song) -> anyhow::Result<Option<Lyric>> {
        if !self.meta.methods.iter().any(|m| m == "getLyric") {
            return Ok(None);
        }
        let result = self.call("getLyric", json!([song_to_item(song)])).await?;
        if result.is_null() {
            return Ok(None);
        }
        if let Some(lines) = result.get("lines").and_then(|l| l.as_array()) {
            if !lines.is_empty() {
                return Ok(Some(Lyric {
                    song_id: song.id.clone(),
                    lines: lines.iter().map(|l| LyricLine {
                        time_ms: l.get("time").and_then(|t| t.as_f64()).map(|t| (t * 1000.0) as u64).unwrap_or(0),
                        text: l.get("line").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                        translation: l.get("translation").and_then(|t| t.as_str()).map(|t| t.to_string()),
                    }).collect(),
                }));
            }
        }
        match result.get("rawLrc").and_then(|r| r.as_str()) {
            Some(raw) if !raw.trim().is_empty() => Ok(Some(Lyric {
                song_id: song.id.clone(),
                lines: parse_lrc(raw, result.get("translation").and_then(|t| t.as_str())),
            })),
            _ => Ok(None),
        }
    }

    async fn playlist(&self, id: &str) -> anyhow::Result<Option<Playlist>> {
        // 旧名 getMusicSheetInfo 回退
        let method = if self.meta.methods.iter().any(|m| m == "getPlaylistInfo") {
            "getPlaylistInfo"
        } else if self.meta.methods.iter().any(|m| m == "getMusicSheetInfo") {
            "getMusicSheetInfo"
        } else {
            return Ok(None);
        };
        let result = self.call(method, json!([{ "id": id, "platform": self.name }, 1])).await?;
        let songs = result.get("musicList").and_then(|l| l.as_array())
            .map(|arr| arr.iter().filter_map(|i| item_to_song(i, &self.name)).collect())
            .unwrap_or_default();
        let text = |k: &str| result.get(k).and_then(|t| t.as_str())
            .filter(|t| !t.is_empty()).map(|t| t.to_string());
        Ok(Some(Playlist {
            id: id.to_string(),
            source: self.name.clone(),
            title: text("title").or_else(|| text("name")).unwrap_or_default(),
            cover_url: text("artwork").or_else(|| text("cover")),
            description: text("description"),
            creator: text("creator").or_else(|| text("author")),
            songs,
        }))
    }

    /// 链接导入歌单：importPlaylist（新名）回退 importMusicSheet（旧名）。
    /// 插件没实现导入返回 Ok(None)；实现了但导入失败返回 Err 明示原因。
    async fn import_playlist(&self, input: &str) -> anyhow::Result<Option<Playlist>> {
        let method = if self.meta.methods.iter().any(|m| m == "importPlaylist") {
            "importPlaylist"
        } else if self.meta.methods.iter().any(|m| m == "importMusicSheet") {
            "importMusicSheet"
        } else {
            return Ok(None);
        };
        let result = self.call(method, json!([input])).await?;
        if result.is_null() {
            anyhow::bail!("插件 {} 的 {method} 返回空，未能导入该链接", self.name);
        }
        // 旧名 importMusicSheet 直接返回曲目数组
        if let Some(arr) = result.as_array() {
            let songs: Vec<Song> = arr.iter()
                .filter_map(|i| item_to_song(i, &self.name)).collect();
            if songs.is_empty() {
                anyhow::bail!("插件 {} 的 {method} 返回空曲目列表", self.name);
            }
            return Ok(Some(Playlist {
                id: input.to_string(), source: self.name.clone(),
                title: format!("{} 导入歌单", self.name),
                cover_url: None, description: None, creator: None, songs,
            }));
        }
        let text = |k: &str| result.get(k).and_then(|t| t.as_str())
            .filter(|t| !t.is_empty()).map(|t| t.to_string());
        let id = match result.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => input.to_string(),
        };
        let songs: Vec<Song> = result.get("musicList").and_then(|l| l.as_array())
            .map(|arr| arr.iter().filter_map(|i| item_to_song(i, &self.name)).collect())
            .unwrap_or_default();
        if !songs.is_empty() {
            return Ok(Some(Playlist {
                id, source: self.name.clone(),
                title: text("title").or_else(|| text("name"))
                    .unwrap_or_else(|| format!("{} 导入歌单", self.name)),
                cover_url: text("artwork").or_else(|| text("cover")),
                description: text("description"),
                creator: text("creator").or_else(|| text("author")),
                songs,
            }));
        }
        // 只回了歌单项没带曲目：用 getPlaylistInfo 补曲目
        match self.playlist(&id).await? {
            Some(mut playlist) if !playlist.songs.is_empty() => {
                if playlist.title.is_empty() {
                    playlist.title = text("title").or_else(|| text("name")).unwrap_or_default();
                }
                if playlist.cover_url.is_none() {
                    playlist.cover_url = text("artwork").or_else(|| text("cover"));
                }
                Ok(Some(playlist))
            }
            _ => anyhow::bail!(
                "插件 {} 的 {method} 未返回曲目，getPlaylistInfo 也没补到", self.name),
        }
    }
}

fn parse_lrc(raw: &str, translation: Option<&str>) -> Vec<LyricLine> {
    fn parse(text: &str) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        for line in text.lines() {
            let mut rest = line;
            let mut times = Vec::new();
            while rest.starts_with('[') {
                let Some(end) = rest.find(']') else { break };
                let tag = &rest[1..end];
                if let Some((m, s)) = tag.split_once(':') {
                    if let (Ok(m), Ok(s)) = (m.parse::<u64>(), s.parse::<f64>()) {
                        times.push(m * 60_000 + (s * 1000.0) as u64);
                    }
                }
                rest = &rest[end + 1..];
            }
            for t in times {
                out.push((t, rest.trim().to_string()));
            }
        }
        out.sort_by_key(|(t, _)| *t);
        out
    }
    let trans: HashMap<u64, String> =
        translation.map(|t| parse(t).into_iter().collect()).unwrap_or_default();
    parse(raw).into_iter()
        .map(|(t, text)| LyricLine { time_ms: t, translation: trans.get(&t).cloned(), text })
        .collect()
}

// ---------- 实例线程 ----------

#[derive(Clone)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: Option<u64>,
}

type CookieJar = Arc<Mutex<Vec<Cookie>>>;

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn build_client() -> anyhow::Result<reqwest::blocking::Client> {
    let mut builder = reqwest::blocking::Client::builder()
        .user_agent("MusicFree/0.1.0-compat")
        .redirect(reqwest::redirect::Policy::none());
    if let Ok(path) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&path) {
            for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                builder = builder.add_root_certificate(cert);
            }
        }
    }
    Ok(builder.build()?)
}

#[allow(dead_code)]
fn host_http(client: &reqwest::blocking::Client, jar: &CookieJar, req_json: &str) -> String {
    host_http_net(client, jar, req_json, true)
}

fn host_http_net(client: &reqwest::blocking::Client, jar: &CookieJar, req_json: &str, network_enabled: bool) -> String {
    if !network_enabled {
        return json!({ "error": "network disabled (precheck sandbox)", "code": "ERR_NETWORK_DISABLED" }).to_string();
    }
    let err = |msg: String, code: &str| json!({ "error": msg, "code": code }).to_string();
    let req: Value = match serde_json::from_str(req_json) {
        Ok(v) => v,
        Err(e) => return err(e.to_string(), "ERR_BAD_REQUEST"),
    };
    let mut method = req["method"].as_str().unwrap_or("GET").to_string();
    let mut url = req["url"].as_str().unwrap_or("").to_string();
    let timeout_ms = req["timeoutMs"].as_u64().unwrap_or(2000);
    let mut body = req["body"].as_str().map(|s| s.to_string());
    let mut body_bytes: Option<Vec<u8>> = req["bodyBase64"].as_str().map(|b| base64_decode(b));
    let max_redirects = req["maxRedirects"].as_u64().unwrap_or(20).min(20) as usize;
    let headers: Vec<(String, String)> = req["headers"].as_object()
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect())
        .unwrap_or_default();

    // 手动跟随重定向（最多 20 次），逐跳存 cookie、最终 responseURL 准确
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));
    for hop in 0..=max_redirects {
        let parsed = match reqwest::Url::parse(&url) {
            Ok(u) => u,
            Err(e) => return err(format!("invalid url: {e}"), "ERR_INVALID_URL"),
        };
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return err("only http/https allowed".into(), "ERR_INVALID_URL");
        }
        // Y-2 私网拦截：插件脚本不可打宿主内网（逐跳查，重定向也不放过）
        if url_host_blocked(parsed.host_str().unwrap_or(""),
            parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 })) {
            return err("private/loopback network blocked".into(), "ERR_PRIVATE_NET");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return err(format!("timeout of {timeout_ms}ms exceeded"), "ECONNABORTED");
        }
        let m = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
        let mut rb = client.request(m, parsed.clone()).timeout(remaining);
        for (k, v) in &headers {
            if k.eq_ignore_ascii_case("cookie") { continue; }
            rb = rb.header(k, v);
        }
        let host = parsed.host_str().unwrap_or("").to_string();
        let path = parsed.path().to_string();
        let cookie_header: Vec<String> = lock_recover(&jar).iter()
            .filter(|c| c.expires.map(|e| e > now_unix()).unwrap_or(true))
            .filter(|c| host == c.domain
                || host.ends_with(&format!(".{}", c.domain.trim_start_matches('.'))))
            .filter(|c| path.starts_with(&c.path))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        if !cookie_header.is_empty() {
            rb = rb.header("cookie", cookie_header.join("; "));
        }
        if let Some(b) = &body_bytes {
            rb = rb.body(b.clone());
        } else if let Some(b) = &body {
            rb = rb.body(b.clone());
        }
        let resp = match rb.send() {
            Ok(r) => r,
            Err(e) if e.is_timeout() =>
                return err(format!("timeout of {timeout_ms}ms exceeded"), "ECONNABORTED"),
            Err(e) => return err(e.to_string(), "ERR_NETWORK"),
        };
        for v in resp.headers().get_all(reqwest::header::SET_COOKIE) {
            if let Ok(s) = v.to_str() {
                if let Some(c) = parse_set_cookie(s, &host) {
                    let mut jar = lock_recover(&jar);
                    jar.retain(|x| !(x.name == c.name && x.domain == c.domain && x.path == c.path));
                    if c.expires.map(|e| e > now_unix()).unwrap_or(true) {
                        jar.push(c);
                    }
                }
            }
        }
        let status = resp.status();
        if status.is_redirection() {
            if hop == max_redirects {
                if max_redirects == 0 {
                    // 调用方要求不跟随重定向：原样返回重定向响应
                    let mut resp_headers = serde_json::Map::new();
                    for (k, v) in resp.headers() {
                        if let Ok(s) = v.to_str() {
                            resp_headers.insert(k.as_str().to_lowercase(), json!(s));
                        }
                    }
                    return json!({
                        "status": status.as_u16(),
                        "statusText": status.canonical_reason().unwrap_or(""),
                        "headers": resp_headers, "body": "", "bodyBase64": "",
                        "responseURL": url,
                    }).to_string();
                }
                return err("max redirects exceeded".into(), "ERR_TOO_MANY_REDIRECTS");
            }
            if let Some(loc) = resp.headers().get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            {
                url = parsed.join(loc).map(|u| u.to_string()).unwrap_or_else(|_| loc.to_string());
                if status.as_u16() == 303
                    || ((status.as_u16() == 301 || status.as_u16() == 302) && method == "POST")
                {
                    method = "GET".into();
                    body = None;
                    body_bytes = None;
                }
                continue;
            }
        }
        let mut resp_headers = serde_json::Map::new();
        for (k, v) in resp.headers() {
            if let Ok(s) = v.to_str() {
                resp_headers.insert(k.as_str().to_lowercase(), json!(s));
            }
        }
        let bytes = match resp.bytes() {
            Ok(b) => b,
            Err(e) => return err(e.to_string(), "ERR_NETWORK"),
        };
        return json!({
            "status": status.as_u16(),
            "statusText": status.canonical_reason().unwrap_or(""),
            "headers": resp_headers,
            "body": String::from_utf8_lossy(&bytes),
            "bodyBase64": base64_encode(&bytes),
            "responseURL": url,
        }).to_string();
    }
    err("max redirects exceeded".into(), "ERR_TOO_MANY_REDIRECTS")
}

fn parse_set_cookie(s: &str, default_domain: &str) -> Option<Cookie> {
    let mut parts = s.split(';');
    let (name, value) = parts.next()?.split_once('=')?;
    let mut cookie = Cookie {
        name: name.trim().to_string(),
        value: value.trim().to_string(),
        domain: default_domain.to_string(),
        path: "/".to_string(),
        expires: None,
    };
    for attr in parts {
        let attr = attr.trim();
        if let Some((k, v)) = attr.split_once('=') {
            match k.trim().to_lowercase().as_str() {
                "domain" => cookie.domain = v.trim().trim_start_matches('.').to_string(),
                "path" => cookie.path = v.trim().to_string(),
                "max-age" => {
                    if let Ok(age) = v.trim().parse::<i64>() {
                        cookie.expires = Some(if age <= 0 { 0 } else { now_unix() + age as u64 });
                    }
                }
                _ => {}
            }
        }
    }
    Some(cookie)
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut vals = Vec::new();
    for c in s.bytes() {
        if c == b'=' { break; }
        if let Some(v) = T.iter().position(|&t| t == c) {
            vals.push(v as u8);
        }
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        if chunk.len() >= 2 {
            out.push((chunk[0] << 2) | (chunk[1] >> 4));
        }
        if chunk.len() >= 3 {
            out.push(((chunk[1] & 15) << 4) | (chunk[2] >> 2));
        }
        if chunk.len() >= 4 {
            out.push(((chunk[2] & 3) << 6) | chunk[3]);
        }
    }
    out
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 { return None; }
    (0..s.len()).step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Baka sdk.bytes.compress/decompress、Ceru @ceru/compression 的宿主 zlib（hex 进出）。
fn host_zlib(op: &str, data_hex: &str) -> String {
    use std::io::{Read, Write};
    let Some(bytes) = hex_decode(data_hex) else {
        return json!({ "error": "invalid hex" }).to_string();
    };
    let result: std::io::Result<Vec<u8>> = match op {
        "compress" => {
            let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(&bytes).and_then(|_| enc.finish())
        }
        "decompress" => {
            let mut dec = flate2::read::ZlibDecoder::new(&bytes[..]);
            let mut out = Vec::new();
            dec.read_to_end(&mut out).map(|_| out)
        }
        _ => return json!({ "error": format!("unknown zlib op {op}") }).to_string(),
    };
    match result {
        Ok(out) => json!({ "hex": hex_encode(&out) }).to_string(),
        Err(e) => json!({ "error": e.to_string() }).to_string(),
    }
}

fn run_instance(
    code: String,
    config: PluginConfig,
    rx: mpsc::Receiver<Cmd>,
    meta_tx: mpsc::Sender<anyhow::Result<PluginMeta>>,
) {
    if let Err(e) = run_instance_inner(&code, &config, &rx, &meta_tx) {
        let _ = meta_tx.send(Err(e));
    }
}

/// eval 并把 QuickJS 异常消息带出来（不只报 "Exception generated by QuickJS"）。
fn eval_checked<T>(ctx: &rquickjs::Ctx, code: &str, what: &str) -> anyhow::Result<T>
where
    T: for<'js> rquickjs::FromJs<'js>,
{
    ctx.eval::<T, _>(code).map_err(|e| {
        let exc = ctx.catch();
        let msg = exc.as_exception()
            .map(|ex| {
                let message = ex.message().unwrap_or_default();
                let stack = ex.stack().unwrap_or_default();
                if stack.is_empty() { message } else { format!("{message}\n{stack}") }
            })
            .unwrap_or_else(|| format!("{e}"));
        anyhow::anyhow!("{what}失败: {msg}")
    })
}

fn run_instance_inner(
    code: &str,
    config: &PluginConfig,
    rx: &mpsc::Receiver<Cmd>,
    meta_tx: &mpsc::Sender<anyhow::Result<PluginMeta>>,
) -> anyhow::Result<()> {
    let runtime = rquickjs::Runtime::new()?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    let deadline: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let dl = deadline.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        lock_recover(&dl).map(|d| Instant::now() > d).unwrap_or(false)
    })));
    let ctx = rquickjs::Context::full(&runtime)?;
    let client = build_client()?;
    let jar: CookieJar = Arc::new(Mutex::new(Vec::new()));
    let storage: Arc<Mutex<HashMap<String, Value>>> = Arc::new(Mutex::new(load_storage(config)));

    let meta = ctx.with(|ctx| -> anyhow::Result<PluginMeta> {
        let globals = ctx.globals();
        let os = if cfg!(target_os = "windows") { "windows" }
            else if cfg!(target_os = "macos") { "macos" } else { "linux" };
        globals.set("__mf_config_json", json!({
            "userVariables": config.user_variables, "os": os,
            "appVersion": "0.1.0-compat", "lang": "zh-CN",
        }).to_string())?;

        let (c, j, net) = (client.clone(), jar.clone(), config.network_enabled);
        globals.set("__host_http", rquickjs::Function::new(ctx.clone(), move |req: String| {
            host_http_net(&c, &j, &req, net)
        })?)?;
        let (st, cfg2) = (storage.clone(), config.clone());
        globals.set("__host_storage", rquickjs::Function::new(ctx.clone(),
            move |op: String, key: String, value: String| -> String {
                let mut map = lock_recover(&st);
                let out = match op.as_str() {
                    "get" => map.get(&key).cloned().unwrap_or(Value::Null).to_string(),
                    "set" => { map.insert(key, serde_json::from_str(&value).unwrap_or(Value::Null)); "null".into() }
                    "remove" => { map.remove(&key); "null".into() }
                    "clear" => { map.clear(); "null".into() }
                    "keys" => json!(map.keys().collect::<Vec<_>>()).to_string(),
                    _ => "null".into(),
                };
                if matches!(op.as_str(), "set" | "remove" | "clear") {
                    save_storage(&cfg2, &map);
                }
                out
            })?)?;
        globals.set("__host_random", rquickjs::Function::new(ctx.clone(), |n: u32| -> String {
            let mut buf = vec![0u8; n as usize];
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
                use std::io::Read;
                let _ = f.read_exact(&mut buf);
            }
            base64_encode(&buf)
        })?)?;
        globals.set("__host_zlib", rquickjs::Function::new(ctx.clone(), |op: String, hex: String| -> String {
            let resp: Value = serde_json::from_str(&host_zlib(&op, &hex)).unwrap_or(Value::Null);
            match resp["hex"].as_str() {
                Some(h) => h.to_string(),
                None => format!("!{}", resp["error"].as_str().unwrap_or("zlib failed")),
            }
        })?)?;
        globals.set("__host_log", rquickjs::Function::new(ctx.clone(), |level: String, msg: String| {
            eprintln!("[plugin:{level}] {msg}");
        })?)?;
        // 旧原型插件兼容
        let (c2, j2, net2) = (client.clone(), jar.clone(), config.network_enabled);
        globals.set("hostFetch", rquickjs::Function::new(ctx.clone(), move |url: String| -> String {
            let resp = host_http_net(&c2, &j2,
                &json!({"method":"GET","url":url,"headers":{},"timeoutMs":15000}).to_string(), net2);
            serde_json::from_str::<Value>(&resp)
                .ok()
                .and_then(|v| v.get("body").and_then(|b| b.as_str()).map(|s| s.to_string()))
                .unwrap_or(resp)
        })?)?;

        eval_checked::<()>(&ctx, PRELUDE, "垫片注入")?;
        for (name, bundle) in BUNDLES {
            let wrapped = format!("(function(){{ {bundle}\n; __mf_bundles[{name:?}] = __mf_bundle; }})();");
            eval_checked::<()>(&ctx, wrapped.as_str(), &format!("垫片 {name} 注入"))?;
        }
        eval_checked::<()>(&ctx, code, "插件代码求值")?;
        let meta_json: String = eval_checked(&ctx, "__mf_meta()", "插件元信息提取")?;
        let raw: Value = serde_json::from_str(&meta_json)?;
        let mut types: Vec<String> = raw["supportedSearchType"].as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| {
                if s == "sheet" { "playlist".to_string() } else { s.to_string() }
            })).collect())
            .unwrap_or_else(|| vec!["music".into(), "album".into(), "artist".into(),
                                     "playlist".into(), "lyric".into()]);
        types.dedup();
        Ok(PluginMeta {
            platform: raw["platform"].as_str().map(|s| s.to_string()),
            author: raw["author"].as_str().map(|s| s.to_string()),
            version: raw["version"].as_str().unwrap_or("0.0.0").to_string(),
            src_url: raw["srcUrl"].as_str().map(|s| s.to_string()),
            supported_search_types: types,
            methods: raw["methods"].as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default(),
        })
    })?;
    let _ = meta_tx.send(Ok(meta));

    while let Ok(cmd) = rx.recv() {
        let result = ctx.with(|ctx| -> anyhow::Result<Value> {
            *lock_recover(&deadline) = Some(Instant::now() + config.call_timeout);
            eval_checked::<()>(&ctx,
                &format!("__mf_invoke({:?}, {:?})", cmd.method, cmd.args.to_string()),
                "插件方法调用")?;
            let call_deadline = Instant::now() + config.call_timeout;
            loop {
                while ctx.execute_pending_job() {}
                if ctx.eval::<bool, _>("__mf_result && __mf_result.settled")? {
                    break;
                }
                if Instant::now() > call_deadline {
                    *lock_recover(&deadline) = None;
                    anyhow::bail!("插件方法 {} 调用超时（{:?}）", cmd.method, config.call_timeout);
                }
                let wait_ms: f64 = ctx.eval("__mf_run_timers()")?;
                while ctx.execute_pending_job() {}
                if ctx.eval::<bool, _>("__mf_result && __mf_result.settled")? {
                    break;
                }
                if wait_ms > 0.0 {
                    std::thread::sleep(Duration::from_millis((wait_ms as u64).min(50)));
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            *lock_recover(&deadline) = None;
            let out: String = ctx.eval("JSON.stringify(__mf_result)")?;
            let result: Value = serde_json::from_str(&out)?;
            if result["ok"].as_bool().unwrap_or(false) {
                Ok(serde_json::from_str(result["value"].as_str().unwrap_or("null"))?)
            } else {
                anyhow::bail!("插件方法 {} 失败: {}", cmd.method,
                    result["error"].as_str().unwrap_or("unknown"))
            }
        });
        let _ = cmd.reply.send(result);
    }
    Ok(())
}

fn storage_file(config: &PluginConfig) -> Option<PathBuf> {
    config.storage_dir.as_ref().map(|d| d.join("plugin-storage.json"))
}
fn load_storage(config: &PluginConfig) -> HashMap<String, Value> {
    storage_file(config)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
fn save_storage(config: &PluginConfig, map: &HashMap<String, Value>) {
    if let Some(f) = storage_file(config) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(map).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(code: &str) -> MusicFreePlugin {
        MusicFreePlugin::from_code("test".into(), code.to_string(), PluginConfig::new()).unwrap()
    }

    #[tokio::test]
    async fn real_format_async_plugin_with_shims() {
        let code = r#"
            const CryptoJS = require("crypto-js");
            const dayjs = require("dayjs");
            const qs = require("qs");
            const he = require("he");
            const bigInt = require("big-integer");
            module.exports = {
              platform: "ShimTest", version: "1.2.3", supportedSearchType: ["music", "sheet"],
              async search(query, page, type) {
                await new Promise(r => setTimeout(r, 10));
                const hash = CryptoJS.MD5(query).toString();
                return { isEnd: true, data: [{
                  id: "42", title: he.decode("A &amp; B") + " " + query,
                  artist: "Singer", duration: 123,
                  myHash: hash, myBig: bigInt("9007199254740993").toString(),
                  myQs: qs.stringify({ a: [1, 2] }), myDay: dayjs("2026-01-02").format("YYYY/MM/DD"),
                  myEnv: env.os, myBuf: Buffer.from("hi").toString("base64"),
                }]};
              },
              async getMediaSource(item, quality) {
                if (!item.myHash) throw new Error("extra 未透传");
                return { url: "https://example.com/" + item.id + ".mp3?q=" + quality, maxAge: 60 };
              },
              async getLyric(item) {
                return { rawLrc: "[00:01.00]first\n[00:02.50]second", translation: "[00:01.00]第一" };
              }
            };
        "#;
        let p = plugin(code);
        assert_eq!(p.name(), "ShimTest");
        assert_eq!(p.meta().supported_search_types, vec!["music", "playlist"]);
        let songs = p.search("hello", 10).await.unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].title, "A & B hello");
        assert_eq!(songs[0].duration_secs, Some(123));
        assert_eq!(songs[0].extra["myBig"], "9007199254740993");
        assert_eq!(songs[0].extra["myQs"], "a%5B0%5D=1&a%5B1%5D=2");
        assert_eq!(songs[0].extra["myDay"], "2026/01/02");
        assert_eq!(songs[0].extra["myBuf"], "aGk=");
        assert_eq!(songs[0].extra["myHash"].as_str().unwrap().len(), 32);
        let url = p.play_url(&songs[0]).await.unwrap();
        assert_eq!(url, "https://example.com/42.mp3?q=standard");
        assert_eq!(p.media_source(&songs[0], "standard").await.unwrap(), url);
        let lyric = p.lyric(&songs[0]).await.unwrap().unwrap();
        assert_eq!(lyric.lines.len(), 2);
        assert_eq!(lyric.lines[0].time_ms, 1000);
        assert_eq!(lyric.lines[0].translation.as_deref(), Some("第一"));
    }

    #[tokio::test]
    async fn cheerio_parses_html() {
        let code = r#"
            const cheerio = require("cheerio");
            module.exports = {
              platform: "CheerioTest",
              async search(query) {
                const $ = cheerio.load("<ul><li class='s'>One</li><li class='s'>Two</li></ul>");
                const titles = $(".s").map((i, el) => $(el).text()).get();
                return { isEnd: true, data: titles.map((t, i) => ({ id: String(i), title: t, artist: "x" })) };
              }
            };
        "#;
        let p = plugin(code);
        let songs = p.search("x", 10).await.unwrap();
        assert_eq!(songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), vec!["One", "Two"]);
    }

    #[tokio::test]
    async fn sandbox_isolation_and_unknown_module() {
        let code = r#"
            module.exports = {
              platform: "IsoTest",
              async search() {
                let leaked = typeof global;
                let modErr = "";
                try { require("fs"); } catch (e) { modErr = "blocked"; }
                let webdavErr = "";
                try { require("webdav").createClient("x"); } catch (e) { webdavErr = "placeholder"; }
                return { isEnd: true, data: [{ id: "1", title: leaked + "/" + modErr + "/" + webdavErr, artist: "x" }] };
              }
            };
        "#;
        let p = plugin(code);
        let songs = p.search("x", 10).await.unwrap();
        assert_eq!(songs[0].title, "undefined/blocked/placeholder");
    }

    #[tokio::test]
    async fn storage_and_user_variables() {
        let code = r#"
            const storage = require("musicfree/storage");
            module.exports = {
              platform: "StorageTest",
              userVariables: [{ key: "token" }],
              async search() {
                await storage.setItem("k", { v: 7 });
                const got = await storage.getItem("k");
                return { isEnd: true, data: [{ id: "1",
                  title: got.v + "/" + env.getUserVariables().token, artist: "x" }] };
              }
            };
        "#;
        let mut config = PluginConfig::new();
        config.user_variables = json!({ "token": "abc" });
        let p = MusicFreePlugin::from_code("t".into(), code.to_string(), config).unwrap();
        let songs = p.search("x", 10).await.unwrap();
        assert_eq!(songs[0].title, "7/abc");
    }

    #[tokio::test]
    async fn import_playlist_new_and_old_shapes() {
        // 新名 importPlaylist：返回歌单项 + musicList
        let code = r#"
            module.exports = {
              platform: "ImportNew",
              async search() { return { isEnd: true, data: [] }; },
              async importPlaylist(urlLike) {
                if (!urlLike.includes("example.com")) throw new Error("只认 example.com 链接");
                return { id: "sheet1", title: "导入的歌单", artwork: "https://x/c.jpg",
                  musicList: [{ id: "s1", title: "Song One", artist: "Ann", duration: 61, myHash: "h1" }] };
              }
            };
        "#;
        let p = plugin(code);
        let playlist = p.import_playlist("https://example.com/playlist/1").await.unwrap().unwrap();
        assert_eq!(playlist.title, "导入的歌单");
        assert_eq!(playlist.cover_url.as_deref(), Some("https://x/c.jpg"));
        assert_eq!(playlist.songs.len(), 1);
        assert_eq!(playlist.songs[0].extra["myHash"], "h1");
        // 插件抛错明示，不吞
        let err = p.import_playlist("https://other.com/x").await.unwrap_err().to_string();
        assert!(err.contains("只认 example.com"), "{err}");

        // 旧名 importMusicSheet：直接返回曲目数组
        let code = r#"
            module.exports = {
              platform: "ImportOld",
              async search() { return { isEnd: true, data: [] }; },
              async importMusicSheet(urlLike) {
                return [{ id: "a", title: "Old Song", artist: "Bob" }];
              }
            };
        "#;
        let p = plugin(code);
        let playlist = p.import_playlist("https://whatever/1").await.unwrap().unwrap();
        assert_eq!(playlist.songs[0].title, "Old Song");
        assert_eq!(playlist.source, "ImportOld");

        // 只回歌单项、曲目靠 getPlaylistInfo 补
        let code = r#"
            module.exports = {
              platform: "ImportTwoStep",
              async search() { return { isEnd: true, data: [] }; },
              async importPlaylist(urlLike) { return { id: "sheet9", title: "两步歌单" }; },
              async getPlaylistInfo(item, page) {
                return { isEnd: true, musicList: [{ id: "s9", title: "Nine", artist: "Cat" }] };
              }
            };
        "#;
        let p = plugin(code);
        let playlist = p.import_playlist("https://x/9").await.unwrap().unwrap();
        assert_eq!(playlist.title, "两步歌单");
        assert_eq!(playlist.songs[0].id, "s9");

        // 没实现导入的插件返回 None，宿主可试下一个
        let p = plugin(r#"module.exports = { platform: "NoImport",
            async search() { return { isEnd: true, data: [] }; } };"#);
        assert!(p.import_playlist("https://x/1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn old_prototype_plugin_still_works() {
        let code = r#"
            module.exports = { platform: "Old", search: function (q) {
              return [{ id: "1", title: "Song " + q, artist: "Singer", album: null }];
            }};
        "#;
        let p = plugin(code);
        let songs = p.search("hello", 10).await.unwrap();
        assert_eq!(songs[0].title, "Song hello");
    }

    /// 真实网络测试：自写真实格式插件（axios+cheerio+crypto-js）打 Archive.org + LRCLIB。
    /// `cargo test -p plugin-musicfree -- --ignored --nocapture` 跑。
    #[tokio::test]
    #[ignore]
    async fn real_format_plugin_real_network() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/archive-real-plugin.js");
        let code = std::fs::read_to_string(path).unwrap();
        let p = MusicFreePlugin::from_code("archive-real".into(), code, PluginConfig::new()).unwrap();
        println!("meta: {:?}", p.meta());
        let songs = p.search("jazz piano", 5).await.expect("真实搜索应成功");
        assert!(!songs.is_empty());
        for s in &songs {
            println!("[{}] {} - {} extra.hash={}", s.source, s.title, s.artist,
                s.extra["mfHash"].as_str().unwrap_or("-"));
        }
        // 个别 Archive.org 条目无音频文件，逐首试直到一首取链成功（仍要求真实成功）
        let mut url = String::new();
        let mut last_err = String::new();
        for song in &songs {
            match p.play_url(song).await {
                Ok(u) => { url = u; break; }
                Err(e) => last_err = format!("{}: {e:#}", song.title),
            }
        }
        assert!(!url.is_empty(), "真实取链应成功，最后错误: {last_err}");
        println!("播放地址: {url}");
        assert!(url.starts_with("https://archive.org/download/"));
        match p.lyric(&songs[0]).await {
            Ok(Some(l)) => println!("歌词 {} 行，首行: {}", l.lines.len(),
                l.lines.first().map(|x| x.text.as_str()).unwrap_or("")),
            Ok(None) => println!("歌词: LRCLIB 无匹配（如实标注）"),
            Err(e) => println!("歌词失败: {e:#}"),
        }
        // 已知歌曲验证 getLyric 真实链路（LRCLIB 公开 API）
        let known = Song {
            id: "known".into(), source: p.name().to_string(),
            title: "Hallelujah".into(), artist: "Leonard Cohen".into(),
            album: None, duration_secs: None, cover_url: None,
            extra: json!({"id":"known","title":"Hallelujah","artist":"Leonard Cohen","mfHash":"x"}),
        };
        match p.lyric(&known).await {
            Ok(Some(l)) => {
                println!("已知歌曲歌词 {} 行，首行: {}", l.lines.len(),
                    l.lines.first().map(|x| x.text.as_str()).unwrap_or(""));
                assert!(!l.lines.is_empty());
            }
            other => println!("已知歌曲歌词未取到: {other:?}（如实标注）"),
        }
    }
}
