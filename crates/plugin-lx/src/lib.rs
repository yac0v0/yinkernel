//! 洛雪音源脚本兼容加载器（只取链，不搜索）。
//!
//! 格式（见 LX-SOURCE-FORMAT.md）：单 JS 文件、文件头元数据注释、
//! inited/request/updateAlert 事件总线、lx.request 唯一网络通道、
//! utils.crypto/buffer/zlib。平台固定 kw/kg/tx/wy/mg/local，音质四档。
//!
//! 沙箱：rquickjs，一脚本一实例线程一 context；无 fetch/XHR/fs。
//! crypto-js / big-integer 复用 plugin-musicfree 的真实 npm 包垫片。

use async_trait::async_trait;
use music_core::{lock_recover, url_host_blocked, Song, Source, SourceCapabilities};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const PRELUDE: &str = include_str!("prelude.js");
const BUNDLES: [(&str, &str); 2] = [
    ("crypto-js", include_str!("../../plugin-musicfree/shims/bundles/crypto-js.js")),
    ("big-integer", include_str!("../../plugin-musicfree/shims/bundles/big-integer.js")),
];

pub const PLATFORMS: [&str; 6] = ["kw", "kg", "tx", "wy", "mg", "local"];
pub const QUALITYS: [&str; 4] = ["128k", "320k", "flac", "flac24bit"];
/// 单次 request 预算（与洛雪一致）
pub const REQUEST_BUDGET: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LxMeta {
    pub name: String,
    pub description: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
}

/// 解析文件头元数据：文件第 0 字节必须是块注释，含 @name 等字段。
/// 无 BOM、无前导空白，否则判定无效（与洛雪一致）。
pub fn parse_meta(code: &str) -> anyhow::Result<LxMeta> {
    if code.starts_with('\u{feff}') {
        anyhow::bail!("洛雪脚本不能带 BOM");
    }
    if !code.starts_with("/*") {
        anyhow::bail!("洛雪脚本文件头必须是元数据块注释（第 0 字节）");
    }
    let end = code.find("*/").ok_or_else(|| anyhow::anyhow!("元数据注释未闭合"))?;
    let head = &code[..end];
    let mut meta = LxMeta::default();
    for line in head.lines() {
        let line = line.trim().trim_start_matches("/*").trim_start_matches('*').trim();
        if let Some(rest) = line.strip_prefix('@') {
            if let Some((key, value)) = rest.split_once(|c: char| c.is_whitespace()) {
                let value = value.trim().to_string();
                let trunc = |s: String, n: usize| s.chars().take(n).collect::<String>();
                match key {
                    "name" => meta.name = trunc(value, 24),
                    "description" => meta.description = Some(trunc(value, 1024)),
                    "version" => meta.version = Some(trunc(value, 36)),
                    "author" => meta.author = Some(trunc(value, 56)),
                    "homepage" => meta.homepage = Some(trunc(value, 1024)),
                    _ => {}
                }
            }
        }
    }
    if meta.name.is_empty() {
        anyhow::bail!("洛雪脚本元数据缺少 @name");
    }
    Ok(meta)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LxSourceCap {
    pub actions: Vec<String>,
    pub qualitys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LxUpdateAlert {
    pub log: String,
    pub update_url: Option<String>,
}

/// inited 载荷过滤：平台/音质/动作白名单取交集，未知键静默丢弃（与洛雪一致）。
fn filter_capabilities(inited: &Value) -> HashMap<String, LxSourceCap> {
    let mut out = HashMap::new();
    let Some(sources) = inited.get("sources").and_then(|s| s.as_object()) else {
        return out;
    };
    for (platform, cap) in sources {
        if !PLATFORMS.contains(&platform.as_str()) {
            continue;
        }
        if cap.get("type").and_then(|t| t.as_str()) != Some("music") {
            continue;
        }
        let allowed_actions: &[&str] = if platform == "local" {
            &["musicUrl", "lyric", "pic"]
        } else {
            &["musicUrl"]
        };
        let actions: Vec<String> = cap.get("actions").and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str())
                .filter(|a| allowed_actions.contains(a)).map(|a| a.to_string()).collect())
            .unwrap_or_default();
        let qualitys: Vec<String> = cap.get("qualitys").and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str())
                .filter(|q| QUALITYS.contains(q)).map(|q| q.to_string()).collect())
            .unwrap_or_default();
        if !actions.is_empty() {
            out.insert(platform.clone(), LxSourceCap { actions, qualitys });
        }
    }
    out
}

struct Cmd {
    payload: Value,
    reply: mpsc::Sender<anyhow::Result<Value>>,
}

pub struct LxScript {
    meta: LxMeta,
    capabilities: HashMap<String, LxSourceCap>,
    update_alert: Option<LxUpdateAlert>,
    tx: mpsc::Sender<Cmd>,
}

impl LxScript {
    pub fn from_code(code: String) -> anyhow::Result<Self> {
        let meta = parse_meta(&code)?;
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (init_tx, init_rx) =
            mpsc::channel::<anyhow::Result<(HashMap<String, LxSourceCap>, Option<LxUpdateAlert>)>>();
        let thread_meta = meta.clone();
        std::thread::Builder::new()
            .name(format!("lx-script-{}", meta.name))
            .spawn(move || run_instance(code, thread_meta, rx, init_tx))?;
        let (capabilities, update_alert) = init_rx.recv()
            .map_err(|_| anyhow::anyhow!("洛雪脚本实例线程启动失败"))??;
        Ok(Self { meta, capabilities, update_alert, tx })
    }

    pub fn meta(&self) -> &LxMeta { &self.meta }
    pub fn capabilities(&self) -> &HashMap<String, LxSourceCap> { &self.capabilities }
    pub fn update_alert(&self) -> Option<&LxUpdateAlert> { self.update_alert.as_ref() }

    async fn dispatch(&self, payload: Value) -> anyhow::Result<Value> {
        let tx = self.tx.clone();
        tokio::task::spawn_blocking(move || {
            let (reply_tx, reply_rx) = mpsc::channel();
            tx.send(Cmd { payload, reply: reply_tx })
                .map_err(|_| anyhow::anyhow!("洛雪脚本实例已退出"))?;
            reply_rx.recv().map_err(|_| anyhow::anyhow!("洛雪脚本实例无响应"))?
        })
        .await?
    }

    /// 取播放地址。platform: kw/kg/tx/wy/mg/local；quality: 128k/320k/flac/flac24bit。
    /// music_info 是宿主搜索产出的歌曲对象（须带脚本需要的 id/hash/mid 等字段）。
    pub async fn music_url(&self, platform: &str, quality: &str, music_info: Value)
        -> anyhow::Result<String>
    {
        let cap = self.capabilities.get(platform)
            .ok_or_else(|| anyhow::anyhow!("脚本未声明平台 {platform}"))?;
        if !cap.actions.iter().any(|a| a == "musicUrl") {
            anyhow::bail!("脚本平台 {platform} 不支持 musicUrl");
        }
        if !cap.qualitys.is_empty() && !cap.qualitys.iter().any(|q| q == quality) {
            anyhow::bail!("脚本平台 {platform} 不支持音质 {quality}（声明: {:?}）", cap.qualitys);
        }
        let result = self.dispatch(json!({
            "source": platform, "action": "musicUrl",
            "info": { "type": quality, "musicInfo": music_info },
        })).await?;
        let url = result.as_str()
            .ok_or_else(|| anyhow::anyhow!("musicUrl 应返回 URL 字符串，实际: {result}"))?;
        if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() > 2048 {
            anyhow::bail!("musicUrl 返回非法 URL: {url}");
        }
        Ok(url.to_string())
    }

    /// local 伪源歌词/封面。
    pub async fn lyric(&self, music_info: Value) -> anyhow::Result<Value> {
        self.local_action("lyric", music_info).await
    }
    pub async fn pic(&self, music_info: Value) -> anyhow::Result<String> {
        let v = self.local_action("pic", music_info).await?;
        v.as_str().map(|s| s.to_string())
            .ok_or_else(|| anyhow::anyhow!("pic 应返回 URL 字符串，实际: {v}"))
    }
    async fn local_action(&self, action: &str, music_info: Value) -> anyhow::Result<Value> {
        let cap = self.capabilities.get("local")
            .ok_or_else(|| anyhow::anyhow!("脚本未声明 local 平台"))?;
        if !cap.actions.iter().any(|a| a == action) {
            anyhow::bail!("脚本 local 不支持 {action}");
        }
        self.dispatch(json!({
            "source": "local", "action": action,
            "info": { "type": "320k", "musicInfo": music_info },
        })).await
    }
}

/// 把洛雪脚本适配成内核 Source（仅取链型：capabilities().search=false）。
/// Song.extra 约定：{"lxPlatform":"wy","lxQuality":"320k","lxMusicInfo":{...}}；
/// 缺省时 platform 取 song.source（须是六平台之一，否则 local），
/// musicInfo 用 extra 本体或由 Song 字段拼 {name,singer,albumName,songmid:id}。
pub struct LxSource {
    script: Arc<LxScript>,
    name: String,
}

impl LxSource {
    pub fn new(script: LxScript) -> Self {
        let name = format!("lx:{}", script.meta().name);
        Self { script: Arc::new(script), name }
    }
    pub fn script(&self) -> &LxScript { &self.script }
}

#[async_trait]
impl Source for LxSource {
    fn name(&self) -> &str { &self.name }
    fn capabilities(&self) -> SourceCapabilities { SourceCapabilities::play_only() }

    async fn search(&self, _query: &str, _limit: usize) -> anyhow::Result<Vec<Song>> {
        anyhow::bail!("洛雪脚本只取链，不提供搜索（聚合搜索应跳过仅取链源）")
    }

    async fn play_url(&self, song: &Song) -> anyhow::Result<String> {
        let extra = &song.extra;
        let platform = extra.get("lxPlatform").and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if PLATFORMS.contains(&song.source.as_str()) { song.source.clone() }
                else { "local".to_string() }
            });
        let quality = extra.get("lxQuality").and_then(|v| v.as_str()).unwrap_or("320k");
        let music_info = extra.get("lxMusicInfo").cloned().unwrap_or_else(|| {
            if extra.is_object() && extra.get("lxPlatform").is_none() {
                extra.clone()
            } else {
                json!({
                    "name": song.title, "singer": song.artist,
                    "albumName": song.album, "songmid": song.id, "id": song.id,
                })
            }
        });
        self.script.music_url(&platform, quality, music_info).await
    }
}

// ---------- 实例线程 ----------

fn run_instance(
    code: String,
    meta: LxMeta,
    rx: mpsc::Receiver<Cmd>,
    init_tx: mpsc::Sender<anyhow::Result<(HashMap<String, LxSourceCap>, Option<LxUpdateAlert>)>>,
) {
    if let Err(e) = run_instance_inner(&code, &meta, &rx, &init_tx) {
        let _ = init_tx.send(Err(e));
    }
}

fn run_instance_inner(
    code: &str,
    meta: &LxMeta,
    rx: &mpsc::Receiver<Cmd>,
    init_tx: &mpsc::Sender<anyhow::Result<(HashMap<String, LxSourceCap>, Option<LxUpdateAlert>)>>,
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
    // inited / updateAlert 收集（各只收一次，与洛雪一致）
    let sent: Arc<Mutex<HashMap<String, Value>>> = Arc::new(Mutex::new(HashMap::new()));

    let init_result = ctx.with(|ctx| -> anyhow::Result<()> {
        let globals = ctx.globals();
        globals.set("__lx_script_info_json", json!({
            "name": meta.name, "description": meta.description,
            "version": meta.version, "author": meta.author,
            "homepage": meta.homepage, "rawScript": code,
        }).to_string())?;
        let c = client.clone();
        globals.set("__lx_http", rquickjs::Function::new(ctx.clone(), move |req: String| {
            host_http(&c, &req)
        })?)?;
        let s = sent.clone();
        globals.set("__lx_send", rquickjs::Function::new(ctx.clone(),
            move |event: String, data: String| {
                let mut map = lock_recover(&s);
                // inited / updateAlert 各只收第一次
                map.entry(event).or_insert_with(|| {
                    serde_json::from_str(&data).unwrap_or(Value::Null)
                });
            })?)?;
        globals.set("__lx_random", rquickjs::Function::new(ctx.clone(), |n: u32| -> String {
            let mut buf = vec![0u8; n as usize];
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
                let _ = f.read_exact(&mut buf);
            }
            base64_encode(&buf)
        })?)?;
        globals.set("__lx_zlib", rquickjs::Function::new(ctx.clone(),
            |op: String, b64: String| -> String {
                match zlib_op(&op, &b64) {
                    Ok(out) => out,
                    Err(e) => format!("ERR:{e}"),
                }
            })?)?;
        globals.set("__lx_log", rquickjs::Function::new(ctx.clone(), |level: String, msg: String| {
            eprintln!("[lx:{level}] {msg}");
        })?)?;

        ctx.eval::<(), _>(PRELUDE)?;
        for (name, bundle) in BUNDLES {
            let wrapped = format!("(function(){{ {bundle}\n; __lx_bundles[{name:?}] = __mf_bundle; }})();");
            ctx.eval::<(), _>(wrapped.as_str())
                .map_err(|e| anyhow::anyhow!("垫片 {name} 注入失败: {e}"))?;
        }
        // 脚本求值：inited 前的未捕获错误 = 初始化失败
        *lock_recover(&deadline) = Some(Instant::now() + Duration::from_secs(10));
        let eval = ctx.eval::<(), _>(code);
        *lock_recover(&deadline) = None;
        eval.map_err(|e| anyhow::anyhow!("洛雪脚本初始化失败: {e}"))?;
        Ok(())
    });
    if let Err(e) = init_result {
        let _ = init_tx.send(Err(e));
        return Ok(());
    }
    let (capabilities, update_alert) = {
        let map = lock_recover(&sent);
        let Some(inited) = map.get("inited") else {
            let _ = init_tx.send(Err(anyhow::anyhow!(
                "洛雪脚本未发送 inited 事件（未声明能力，收不到请求）")));
            return Ok(());
        };
        let caps = filter_capabilities(inited);
        let alert = map.get("updateAlert").map(|v| LxUpdateAlert {
            log: v.get("log").and_then(|l| l.as_str()).unwrap_or("").to_string(),
            update_url: v.get("updateUrl").and_then(|u| u.as_str()).map(|s| s.to_string()),
        });
        (caps, alert)
    };
    let _ = init_tx.send(Ok((capabilities, update_alert)));

    while let Ok(cmd) = rx.recv() {
        let result = ctx.with(|ctx| -> anyhow::Result<Value> {
            *lock_recover(&deadline) = Some(Instant::now() + REQUEST_BUDGET);
            ctx.eval::<(), _>(
                format!("__lx_dispatch({:?})", cmd.payload.to_string()).as_str())?;
            let call_deadline = Instant::now() + REQUEST_BUDGET;
            loop {
                while ctx.execute_pending_job() {}
                if ctx.eval::<bool, _>("__lx_result && __lx_result.settled")? {
                    break;
                }
                if Instant::now() > call_deadline {
                    *lock_recover(&deadline) = None;
                    anyhow::bail!("洛雪脚本 request 超过 20 秒预算");
                }
                let wait_ms: f64 = ctx.eval("__lx_run_timers()")?;
                while ctx.execute_pending_job() {}
                if ctx.eval::<bool, _>("__lx_result && __lx_result.settled")? {
                    break;
                }
                std::thread::sleep(Duration::from_millis(
                    if wait_ms > 0.0 { (wait_ms as u64).min(50) } else { 5 }));
            }
            *lock_recover(&deadline) = None;
            let out: String = ctx.eval("JSON.stringify(__lx_result)")?;
            let result: Value = serde_json::from_str(&out)?;
            if result["ok"].as_bool().unwrap_or(false) {
                Ok(serde_json::from_str(result["value"].as_str().unwrap_or("null"))?)
            } else {
                anyhow::bail!("洛雪脚本 request 失败: {}",
                    result["error"].as_str().unwrap_or("unknown"))
            }
        });
        let _ = cmd.reply.send(result);
    }
    Ok(())
}

fn build_client() -> anyhow::Result<reqwest::blocking::Client> {
    let mut builder = reqwest::blocking::Client::builder()
        .user_agent("lx-music-compat/0.1.0")
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            // Y-2：重定向逐跳查私网，公网跳内网同样拦截
            let u = attempt.url().clone();
            if music_core::url_host_blocked(u.host_str().unwrap_or(""),
                u.port().unwrap_or(if u.scheme() == "https" { 443 } else { 80 })) {
                attempt.error("private/loopback network blocked")
            } else if attempt.previous().len() >= 10 {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }));
    if let Ok(path) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&path) {
            for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                builder = builder.add_root_certificate(cert);
            }
        }
    }
    Ok(builder.build()?)
}

/// lx.request 宿主实现。body 编码规则与洛雪一致：
/// body 为对象且未写 JSON content-type -> 表单编码；form/formData -> 表单编码。
fn host_http(client: &reqwest::blocking::Client, req_json: &str) -> String {
    let err = |msg: String| json!({ "error": msg }).to_string();
    let req: Value = match serde_json::from_str(req_json) {
        Ok(v) => v,
        Err(e) => return err(e.to_string()),
    };
    let url = req["url"].as_str().unwrap_or("");
    let parsed = match reqwest::Url::parse(url) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u,
        _ => return err(format!("invalid url: {url}")),
    };
    // Y-2 私网拦截：洛雪脚本不可打宿主内网
    if url_host_blocked(parsed.host_str().unwrap_or(""),
        parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 })) {
        return err("private/loopback network blocked".into());
    }
    let method = reqwest::Method::from_bytes(
        req["method"].as_str().unwrap_or("GET").as_bytes()).unwrap_or(reqwest::Method::GET);
    let timeout_ms = req["timeoutMs"].as_u64().unwrap_or(60000).min(60000);
    let headers: Vec<(String, String)> = req["headers"].as_object()
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect())
        .unwrap_or_default();
    let has_json_ct = headers.iter().any(|(k, v)|
        k.eq_ignore_ascii_case("content-type") && v.contains("json"));
    let mut rb = client.request(method, parsed).timeout(Duration::from_millis(timeout_ms.max(1)));
    for (k, v) in &headers {
        rb = rb.header(k, v);
    }
    let form_encode = |v: &Value| -> String {
        match v {
            Value::Object(o) => o.iter().map(|(k, val)| {
                let s = match val { Value::String(s) => s.clone(), other => other.to_string() };
                format!("{}={}", urlencoding::encode(k), urlencoding::encode(&s))
            }).collect::<Vec<_>>().join("&"),
            other => other.to_string(),
        }
    };
    if let Some(form) = req.get("form").filter(|v| !v.is_null()) {
        rb = rb.header("content-type", "application/x-www-form-urlencoded").body(form_encode(form));
    } else if let Some(fd) = req.get("formData").filter(|v| !v.is_null()) {
        // 洛雪 formData 实际不是 multipart，按表单编码（与桌面版一致）
        rb = rb.header("content-type", "application/x-www-form-urlencoded").body(form_encode(fd));
    } else if let Some(body) = req.get("body").filter(|v| !v.is_null()) {
        match body {
            Value::String(s) => rb = rb.body(s.clone()),
            other if has_json_ct => rb = rb.body(other.to_string()),
            other => rb = rb.header("content-type", "application/x-www-form-urlencoded")
                .body(form_encode(other)),
        }
    }
    match rb.send() {
        Ok(resp) => {
            let status = resp.status();
            let mut resp_headers = serde_json::Map::new();
            for (k, v) in resp.headers() {
                if let Ok(s) = v.to_str() {
                    resp_headers.insert(k.as_str().to_lowercase(), json!(s));
                }
            }
            match resp.bytes() {
                Ok(bytes) => json!({
                    "status": status.as_u16(),
                    "statusText": status.canonical_reason().unwrap_or(""),
                    "headers": resp_headers,
                    "body": String::from_utf8_lossy(&bytes),
                }).to_string(),
                Err(e) => err(e.to_string()),
            }
        }
        Err(e) => err(e.to_string()),
    }
}

fn zlib_op(op: &str, b64: &str) -> anyhow::Result<String> {
    let data = base64_decode(b64)?;
    let out = match op {
        "deflate" => {
            let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(&data)?;
            enc.finish()?
        }
        "inflate" => {
            let mut dec = flate2::read::ZlibDecoder::new(&data[..]);
            let mut buf = Vec::new();
            dec.read_to_end(&mut buf)?;
            buf
        }
        _ => anyhow::bail!("未知 zlib 操作 {op}"),
    };
    Ok(base64_encode(&out))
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

fn base64_decode(s: &str) -> anyhow::Result<Vec<u8>> {
    fn val(c: u8) -> anyhow::Result<u8> {
        Ok(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => anyhow::bail!("非法 base64 字符"),
        })
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let v: Vec<u8> = chunk.iter().map(|c| val(*c)).collect::<anyhow::Result<_>>()?;
        if v.len() >= 2 { out.push((v[0] << 2) | (v[1] >> 4)); }
        if v.len() >= 3 { out.push(((v[1] & 15) << 4) | (v[2] >> 2)); }
        if v.len() >= 4 { out.push(((v[2] & 3) << 6) | v[3]); }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "/*!\n * @name 测试源\n * @version 1.0.0\n * @author tester\n */\n";

    fn script(body: &str) -> LxScript {
        LxScript::from_code(format!("{HEAD}{body}")).unwrap()
    }

    #[test]
    fn meta_parse_and_reject() {
        let m = parse_meta(&format!("{HEAD}code")).unwrap();
        assert_eq!(m.name, "测试源");
        assert_eq!(m.version.as_deref(), Some("1.0.0"));
        assert!(parse_meta("const x=1;").is_err());
        assert!(parse_meta(&format!("\u{feff}{HEAD}")).is_err());
        assert!(parse_meta("/* no name */").is_err());
    }

    #[tokio::test]
    async fn capability_filtering_and_update_alert_once() {
        let s = script(r#"
            const { EVENT_NAMES, on, send } = globalThis.lx;
            on(EVENT_NAMES.request, ({source, action, info}) =>
              Promise.resolve('https://example.com/' + source + '/' + info.type + '.mp3'));
            send(EVENT_NAMES.updateAlert, { log: '有新版', updateUrl: 'https://example.com' });
            send(EVENT_NAMES.updateAlert, { log: '第二次应被忽略' });
            send(EVENT_NAMES.inited, { sources: {
              wy: { type: 'music', actions: ['musicUrl', 'lyric'], qualitys: ['320k', 'hires', 'flac'] },
              xx: { type: 'music', actions: ['musicUrl'], qualitys: ['320k'] },
              kg: { type: 'video', actions: ['musicUrl'], qualitys: ['320k'] },
            }});
        "#);
        assert_eq!(s.capabilities().len(), 1);
        let wy = &s.capabilities()["wy"];
        assert_eq!(wy.actions, vec!["musicUrl"]);
        assert_eq!(wy.qualitys, vec!["320k", "flac"]);
        assert_eq!(s.update_alert().unwrap().log, "有新版");
        let url = s.music_url("wy", "flac", json!({"songmid": "1"})).await.unwrap();
        assert_eq!(url, "https://example.com/wy/flac.mp3");
        assert!(s.music_url("wy", "128k", json!({})).await.is_err());
        assert!(s.music_url("tx", "320k", json!({})).await.is_err());
    }

    #[test]
    fn missing_inited_is_error() {
        let r = LxScript::from_code(format!("{HEAD}const x = 1;"));
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn crypto_buffer_zlib_vectors() {
        let s = script(r#"
            const { EVENT_NAMES, on, send, utils } = globalThis.lx;
            on(EVENT_NAMES.request, () => new Promise(async (resolve) => {
              const out = {};
              out.md5 = utils.crypto.md5('hello');
              const key = utils.buffer.from('000102030405060708090a0b0c0d0e0f', 'hex');
              const plain = utils.buffer.from('00112233445566778899aabbccddeeff', 'hex');
              out.aesEcb = utils.buffer.bufToString(
                utils.crypto.aesEncrypt(plain, 'aes-128-ecb', key, null), 'hex');
              out.aesCbc = utils.buffer.bufToString(
                utils.crypto.aesEncrypt(plain, 'aes-128-cbc', key, key), 'hex');
              out.buf = utils.buffer.bufToString(
                utils.buffer.from('你好', 'utf8'), 'base64');
              out.bufBack = utils.buffer.bufToString(
                utils.buffer.from(out.buf, 'base64'), 'utf8');
              out.randLen = utils.crypto.randomBytes(16).length;
              const zipped = await utils.zlib.deflate(utils.buffer.from('hello zlib hello zlib', 'utf8'));
              const unzipped = await utils.zlib.inflate(zipped);
              out.zlib = utils.buffer.bufToString(unzipped, 'utf8');
              const pub = `-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQC6WSL6Ow9leYqLjjWlEQorEus4
WylWLjCvrBsPFlR4gB+2F6DKGE8DkU5bFKQ6PZF59dnCAVW31VpdCTTfRShBGBE7
FQETL/G2SCAuSynlS7iiGJ6VqN1t5rMFH5izctmSeG8pofZVVVhu/ud4P9hWpe6c
piGakYbTWQw/zg3uuQIDAQAB
-----END PUBLIC KEY-----`;
              out.rsa = utils.buffer.bufToString(
                utils.crypto.rsaEncrypt(utils.buffer.from('hello-lx', 'utf8'), pub), 'hex');
              resolve('https://example.com/?' + encodeURIComponent(JSON.stringify(out)));
            }));
            send(EVENT_NAMES.inited, { sources: {
              local: { type: 'music', actions: ['musicUrl'], qualitys: ['320k'] } } });
        "#);
        let url = s.music_url("local", "320k", json!({})).await.unwrap();
        let q = url.split('?').nth(1).unwrap();
        let out: Value = serde_json::from_str(&urlencoding::decode(q).unwrap()).unwrap();
        assert_eq!(out["md5"], "5d41402abc4b2a76b9719d911017c592");
        // FIPS-197 AES-128 向量首块（PKCS7 填充后总长 32 字节）
        assert!(out["aesEcb"].as_str().unwrap().starts_with("69c4e0d86a7b0430d8cdb78070b4c55a"));
        assert_eq!(out["aesEcb"].as_str().unwrap().len(), 64);
        assert_eq!(out["aesCbc"].as_str().unwrap().len(), 64);
        assert_ne!(out["aesCbc"], out["aesEcb"]);
        assert_eq!(out["bufBack"], "你好");
        assert_eq!(out["randLen"], 16);
        assert_eq!(out["zlib"], "hello zlib hello zlib");
        // openssl 生成的 1024 位测试公钥，左填充 NO_PADDING，python pow() 独立算的期望值
        assert_eq!(out["rsa"],
            "39e37f4c42d3a59689317fe8385aba7f3d728278f9d7e6d2facb040334ee770642adafb75405583fe9bb716cea1053f5241e31538379e0a9e905a201bbe743f2392e4b49dd5a8d54d7a30040526aaed3d4241878ee1944e9918349eddf4e8d287289e4dc00b9b951d3704d6b24025bf046e74df1b2af0f58e65b41d44cf7c093");
    }

    #[tokio::test]
    async fn lx_request_form_encoding_and_json_parse() {
        // 本地 echo 服务在回环上：显式打开私网逃生门（生产默认拦截）
        std::env::set_var("YINKERNEL_ALLOW_PRIVATE_NET", "1");
        // 本地 echo 服务：回显收到的 content-type/body，并返回 JSON
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                let ct = text.lines()
                    .find(|l| l.to_lowercase().starts_with("content-type:"))
                    .unwrap_or("").to_string();
                let payload = json!({ "echoBody": body, "echoCt": ct }).to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(), payload);
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        let s = script(&format!(r#"
            const {{ EVENT_NAMES, on, send, request }} = globalThis.lx;
            on(EVENT_NAMES.request, () => new Promise((resolve, reject) => {{
              request('http://127.0.0.1:{port}/x', {{
                method: 'POST', body: {{ a: '1', b: '你好' }},
              }}, (err, resp, body) => {{
                if (err) return reject(err);
                resolve('https://example.com/?' + encodeURIComponent(
                  body.echoBody + '|' + body.echoCt + '|' + resp.statusCode));
              }});
            }}));
            send(EVENT_NAMES.inited, {{ sources: {{
              local: {{ type: 'music', actions: ['musicUrl'], qualitys: ['320k'] }} }} }});
        "#));
        let url = s.music_url("local", "320k", json!({})).await.unwrap();
        let decoded = urlencoding::decode(url.split('?').nth(1).unwrap()).unwrap();
        // body 对象无 JSON content-type -> 表单编码；响应 JSON 自动解析
        assert!(decoded.contains("a=1&b=%E4%BD%A0%E5%A5%BD"), "{decoded}");
        assert!(decoded.contains("application/x-www-form-urlencoded"), "{decoded}");
        assert!(decoded.ends_with("|200"), "{decoded}");
    }

    /// 真实网络：自写洛雪格式脚本对接 Archive.org 真实取链。
    /// `cargo test -p plugin-lx -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn archive_lx_script_real_network() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/archive-lx-source.js");
        let code = std::fs::read_to_string(path).unwrap();
        let s = LxScript::from_code(code).unwrap();
        println!("meta: {:?} caps: {:?}", s.meta(), s.capabilities());
        // 先用原生搜索拿一个真实 identifier，再喂给洛雪脚本取链
        let mut builder = reqwest::Client::builder();
        if let Ok(path) = std::env::var("SSL_CERT_FILE") {
            if let Ok(pem) = std::fs::read(&path) {
                for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }
        let client = builder.build().unwrap();
        let search: Value = client.get(
            "https://archive.org/advancedsearch.php?q=(jazz%20piano)%20AND%20mediatype:audio&fl[]=identifier&rows=5&output=json")
            .send().await.unwrap().json().await.unwrap();
        let docs = search["response"]["docs"].as_array().unwrap();
        let mut last_err = String::new();
        let mut got = None;
        for d in docs {
            let id = d["identifier"].as_str().unwrap();
            match s.music_url("local", "320k", json!({ "id": id })).await {
                Ok(url) => { got = Some((id.to_string(), url)); break; }
                Err(e) => last_err = format!("{id}: {e:#}"),
            }
        }
        let (id, url) = got.unwrap_or_else(|| panic!("全部取链失败，最后错误: {last_err}"));
        println!("洛雪脚本真实取链: {id} -> {url}");
        assert!(url.starts_with("https://archive.org/download/"));
        let pic = s.pic(json!({ "id": id })).await.unwrap();
        println!("pic: {pic}");
    }
}
