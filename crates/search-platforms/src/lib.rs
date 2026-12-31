//! 内核自有搜索层：各平台公开搜索接口的元数据适配器。
//!
//! 只查歌名/歌手/专辑/时长/封面/平台 ID 和歌词，**不从平台接口取播放地址**。
//! 播放走用户导入的 MusicFree 插件 / 洛雪脚本；本层产出的 Song.extra 里
//! 带齐洛雪 musicInfo（lxPlatform + lxMusicInfo），洛雪取链可直接用。
//!
//! 平台标识与洛雪一致：kw 酷我 / kg 酷狗 / tx QQ / wy 网易 / mg 咪咕。
//! 接口形态参考洛雪（lx-music-desktop）公开的各平台搜索实现。
//! 请求头为普通浏览器 UA，单源限速（默认间隔 300ms），失败由聚合层隔离。
//!
//! 2026-12-27 复验校准（见 SEARCH-RETEST.md）：wy 改 cloudsearch/pc 明文接口
//! （原 POST 接口现返回加密 hex）；kg 改 mobilecdn http（songsearch 现返回空
//! lists，mobilecdn https 空回复）；mg 改 v5 网页版 app.u song/item/search
//! （search_all.do 现返回空 success，jadeite searchAll 需签名 403/411）；
//! kw 原接口真实可用不变。旧路径保留为备选（主路径空/失败时才走）。

pub mod playlist;

use async_trait::async_trait;
use music_core::{lock_recover, Lyric, LyricLine, Playlist, Song, Source, SourceCapabilities};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const PLATFORMS: [(&str, &str); 5] = [
    ("wy", "网易云"),
    ("tx", "QQ音乐"),
    ("kg", "酷狗"),
    ("kw", "酷我"),
    ("mg", "咪咕"),
];

pub fn platform_label(code: &str) -> Option<&'static str> {
    PLATFORMS.iter().find(|(c, _)| *c == code).map(|(_, l)| *l)
}

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                  (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

pub struct PlatformSearchSource {
    platform: &'static str,
    client: reqwest::Client,
    min_interval: Duration,
    last_request: Mutex<Option<Instant>>,
}

impl PlatformSearchSource {
    pub fn new(platform: &'static str) -> anyhow::Result<Self> {
        anyhow::ensure!(platform_label(platform).is_some(), "未知平台 {platform}");
        let mut builder = reqwest::Client::builder()
            .user_agent(UA)
            // 复验实测单请求 0.7–4.3s、偶发 >8s，12s 太紧，放到 20s。
            .timeout(Duration::from_secs(20));
        if let Ok(path) = std::env::var("SSL_CERT_FILE") {
            if let Ok(pem) = std::fs::read(&path) {
                for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }
        Ok(Self {
            platform,
            client: builder.build()?,
            min_interval: Duration::from_millis(300),
            last_request: Mutex::new(None),
        })
    }

    /// 五个平台全组装（宿主默认用这个）。
    pub fn all() -> anyhow::Result<Vec<std::sync::Arc<dyn Source>>> {
        PLATFORMS.iter()
            .map(|(code, _)| Ok(std::sync::Arc::new(Self::new(code)?) as std::sync::Arc<dyn Source>))
            .collect()
    }

    pub fn platform(&self) -> &'static str { self.platform }

    async fn throttle(&self) {
        let wait = {
            let mut last = lock_recover(&self.last_request);
            let now = Instant::now();
            let wait = match *last {
                Some(t) if now.duration_since(t) < self.min_interval => {
                    self.min_interval - now.duration_since(t)
                }
                _ => Duration::ZERO,
            };
            *last = Some(now + wait);
            wait
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    async fn get_json(&self, url: &str, referer: Option<&str>) -> anyhow::Result<Value> {
        self.throttle().await;
        let mut rb = self.client.get(url);
        if let Some(r) = referer {
            rb = rb.header("Referer", r);
        }
        let resp = rb.send().await
            .map_err(|e| anyhow::anyhow!("{} 搜索请求失败: {e}", self.platform))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            anyhow::bail!("{} 接口 HTTP {}: {}", self.platform, status.as_u16(),
                text.chars().take(200).collect::<String>());
        }
        // 个别接口返回 JSONP / 带前缀，剥到第一个 { 或 [
        let start = text.find(['{', '[']).unwrap_or(0);
        let end = text.rfind(['}', ']']).map(|i| i + 1).unwrap_or(text.len());
        serde_json::from_str(&text[start..end])
            .map_err(|e| anyhow::anyhow!("{} 响应不是 JSON: {e}（前200字: {}）",
                self.platform, text.chars().take(200).collect::<String>()))
    }

    async fn post_form_json(&self, url: &str, referer: &str, form: &[(&str, String)])
        -> anyhow::Result<Value>
    {
        self.throttle().await;
        let resp = self.client.post(url)
            .header("Referer", referer)
            .form(form)
            .send().await
            .map_err(|e| anyhow::anyhow!("{} 请求失败: {e}", self.platform))?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            anyhow::bail!("{} 接口 HTTP {}", self.platform, status.as_u16());
        }
        serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("{} 响应不是 JSON: {e}", self.platform))
    }

    async fn search_platform(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>> {
        let q = urlencoding::encode(query);
        match self.platform {
            "kw" => {
                let url = format!(
                    "http://search.kuwo.cn/r.s?client=kt&all={q}&pn=0&rn={limit}&uid=794762570\
                     &ver=kwplayer_ar_9.2.2.1&vipver=1&show_copyright_off=1&newver=1&ft=music\
                     &cluster=0&strategy=2012&encoding=utf8&rformat=json&vermerge=1&mobi=1&issubtitle=1");
                Ok(parse_kw(&self.get_json(&url, None).await?))
            }
            "kg" => {
                // 主路径（2026-12-27 实测通）：mobilecdn http，data.info[] 小写字段。
                // https 同域名空回复（curl 52），故用 http。只查元数据。
                let url = format!(
                    "http://mobilecdn.kugou.com/api/v3/search/song?format=json\
                     &keyword={q}&page=1&pagesize={limit}&showtype=1");
                if let Ok(v) = self.get_json(&url, None).await {
                    let songs = parse_kg(&v);
                    if !songs.is_empty() {
                        return Ok(songs);
                    }
                }
                // 备选原路径：songsearch 现实测 status=1 但 lists 为空，保留待环境变化。
                let url = format!(
                    "https://songsearch.kugou.com/song_search_v2?keyword={q}&page=1&pagesize={limit}\
                     &userid=-1&clientver=&platform=WebFilter&tag=em&filter=2&iscorrection=1&privilege_filter=0");
                Ok(parse_kg(&self.get_json(&url, Some("https://www.kugou.com/")).await?))
            }
            "tx" => {
                let url = format!(
                    "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?ct=24&qqmusic_ver=1298\
                     &new_json=1&remoteplace=txt.yqq.song&t=0&aggr=1&cr=1&catZhida=1&lossless=0\
                     &flag_qc=0&p=1&n={limit}&w={q}&g_tk=5381&loginUin=0&hostUin=0&format=json\
                     &inCharset=utf8&outCharset=utf-8&notice=0&platform=yqq.json&needNewCode=0");
                let songs = parse_tx(&self.get_json(&url, Some("https://y.qq.com/")).await?);
                if !songs.is_empty() {
                    return Ok(songs);
                }
                // 主搜索接口在部分地区/未登录时返回空列表（实测 code 2001），
                // 退回 smartbox 联想接口：只有 mid/歌名/歌手，字段不全但真实可用。
                let url = format!(
                    "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?is_xml=0\
                     &format=json&key={q}&g_tk=5381&loginUin=0&hostUin=0&inCharset=utf8\
                     &outCharset=utf-8&notice=0&platform=yqq.json&needNewCode=0");
                Ok(parse_tx_smartbox(
                    &self.get_json(&url, Some("https://y.qq.com/")).await?))
            }
            "wy" => {
                // 主路径（2026-12-27 实测通）：cloudsearch/pc 明文 JSON，
                // result.songs[] 用 ar/al/dt/l/h/sq 字段（parse_wy 双形态兼容）。
                let url = format!(
                    "https://music.163.com/api/cloudsearch/pc?s={q}&type=1&offset=0&limit={limit}");
                if let Ok(v) = self.get_json(&url, Some("https://music.163.com/")).await {
                    let songs = parse_wy(&v);
                    if !songs.is_empty() {
                        return Ok(songs);
                    }
                }
                // 备选原路径：search/get/web 现实测 result 为加密 hex、解析为空，
                // 保留待接口形态变化时自动可用。
                let v = self.post_form_json(
                    "https://music.163.com/api/search/get/web?csrf_token=",
                    "https://music.163.com/",
                    &[("s", query.to_string()), ("type", "1".into()),
                      ("offset", "0".into()), ("limit", limit.to_string())],
                ).await?;
                Ok(parse_wy(&v))
            }
            "mg" => {
                // 主路径（2026-12-27 实测通）：咪咕 v5 网页版同款公开接口，
                // 裸数组返回，pageSize 被忽略（固定 20 条），本地截断到 limit。
                let url = format!(
                    "https://app.u.nf.migu.cn/pc/resource/song/item/search/v1.0\
                     ?text={q}&pageNo=1&pageSize={limit}");
                if let Ok(v) = self.get_json(&url, Some("https://music.migu.cn/v5/")).await {
                    let mut songs = parse_mg(&v);
                    if !songs.is_empty() {
                        songs.truncate(limit);
                        return Ok(songs);
                    }
                }
                // 备选原路径：search_all.do 现实测 code=000000 但无数据字段
                // （pd/app.c.nf/c.musicapp、MIGUM2.0/3.0 均然），保留待环境变化。
                let switch = urlencoding::encode(
                    r#"{"song":1,"album":0,"singer":0,"tagSong":1,"mvSong":0,"bestShow":1}"#);
                let url = format!(
                    "https://pd.musicapp.migu.cn/MIGUM3.0/v1.0/content/search_all.do\
                     ?isCorrect=1&isCopyright=1&searchSwitch={switch}&pageSize={limit}\
                     &text={q}&pageNo=1&sort=0&sid=USS&channel=0146951");
                Ok(parse_mg(&self.get_json(&url, None).await?))
            }
            _ => unreachable!(),
        }
    }

    async fn lyric_platform(&self, song: &Song) -> anyhow::Result<Option<Lyric>> {
        let info = song.extra.get("lxMusicInfo").cloned().unwrap_or(Value::Null);
        let text_pair: Option<(String, Option<String>)> = match self.platform {
            "kw" => {
                let id = info["songmid"].as_str().unwrap_or(&song.id).to_string();
                let url = format!(
                    "http://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={}",
                    urlencoding::encode(&id));
                let v = self.get_json(&url, None).await?;
                let lines = v["data"]["lrclist"].as_array().map(|arr| {
                    arr.iter().filter_map(|l| {
                        let t: f64 = l["time"].as_str()?.parse().ok()?;
                        Some(format!("[{:02}:{:05.2}]{}",
                            (t / 60.0) as u64, t % 60.0, l["lineLyric"].as_str().unwrap_or("")))
                    }).collect::<Vec<_>>().join("\n")
                });
                lines.filter(|s| !s.is_empty()).map(|s| (s, None))
            }
            "kg" => {
                let hash = info["hash"].as_str().unwrap_or("").to_string();
                if hash.is_empty() { return Ok(None); }
                let dur_ms = song.duration_secs.unwrap_or(0) * 1000;
                let search_url = format!(
                    "https://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword={}\
                     &duration={dur_ms}&hash={hash}",
                    urlencoding::encode(&format!("{} {}", song.title, song.artist)));
                let v = self.get_json(&search_url, None).await?;
                let Some(cand) = v["candidates"].as_array().and_then(|a| a.first()) else {
                    return Ok(None);
                };
                // id 可能是字符串或数字，s() 统一去引号（Value 直接格式化会带引号，
                // 2026-12-27 复验发现歌词下载因此返回空内容）。
                let (id, key) = (s(&cand["id"]), cand["accesskey"].as_str().unwrap_or("").to_string());
                let dl = format!(
                    "https://lyrics.kugou.com/download?ver=1&client=pc&id={id}\
                     &accesskey={key}&fmt=lrc&charset=utf8");
                let v = self.get_json(&dl, None).await?;
                v["content"].as_str()
                    .and_then(|c| base64_decode(c).ok())
                    .map(|bytes| (String::from_utf8_lossy(&bytes).into_owned(), None))
            }
            "tx" => {
                let mid = info["songmid"].as_str().unwrap_or(&song.id).to_string();
                let url = format!(
                    "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg\
                     ?songmid={}&g_tk=5381&format=json&inCharset=utf8&outCharset=utf-8\
                     &notice=0&platform=yqq.json&needNewCode=0",
                    urlencoding::encode(&mid));
                let v = self.get_json(&url, Some("https://y.qq.com/")).await?;
                let decode = |k: &str| v[k].as_str()
                    .and_then(|c| base64_decode(c).ok())
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .filter(|s| !s.trim().is_empty());
                decode("lyric").map(|l| (l, decode("trans")))
            }
            "wy" => {
                let id = info["songmid"].as_i64()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| song.id.clone());
                let url = format!(
                    "https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1");
                let v = self.get_json(&url, Some("https://music.163.com/")).await?;
                v["lrc"]["lyric"].as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(|l| (l.to_string(),
                        v["tlyric"]["lyric"].as_str().map(|s| s.to_string())))
            }
            "mg" => {
                let Some(lrc_url) = info["lrcUrl"].as_str().filter(|s| !s.is_empty()) else {
                    return Ok(None);
                };
                self.throttle().await;
                let text = self.client.get(lrc_url).send().await?
                    .error_for_status()?.text().await?;
                if text.trim().is_empty() { None } else { Some((text, None)) }
            }
            _ => None,
        };
        Ok(text_pair.map(|(lrc, trans)| Lyric {
            song_id: song.id.clone(),
            lines: parse_lrc(&lrc, trans.as_deref()),
        }))
    }
}

#[async_trait]
impl Source for PlatformSearchSource {
    /// name 即洛雪平台标识（kw/kg/tx/wy/mg），Song.source 与之一致。
    fn name(&self) -> &str { self.platform }

    fn capabilities(&self) -> SourceCapabilities {
        // 搜索 + 歌词 + 公开歌单导入（只查元数据）；取链交给用户导入的插件/脚本
        SourceCapabilities { search: true, play_url: false, lyric: true, playlist: true }
    }

    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>> {
        self.search_platform(query, limit.clamp(1, 50)).await
    }

    async fn play_url(&self, _song: &Song) -> anyhow::Result<String> {
        anyhow::bail!(
            "搜索层只查元数据，不取播放地址；请导入 MusicFree 插件或洛雪脚本取链（平台 {}）",
            self.platform)
    }

    async fn lyric(&self, song: &Song) -> anyhow::Result<Option<Lyric>> {
        self.lyric_platform(song).await
    }

    async fn playlist(&self, id: &str) -> anyhow::Result<Option<Playlist>> {
        Ok(Some(self.fetch_playlist(id).await?))
    }

    async fn import_playlist(&self, input: &str) -> anyhow::Result<Option<Playlist>> {
        // 只认本平台链接；纯 ID 不在这里认领（宿主带平台提示走 parse_playlist_link）
        let link = match playlist::parse_playlist_link(input, None) {
            Ok(link) => link,
            Err(_) => return Ok(None),
        };
        let link = match link {
            playlist::PlaylistLink::Ref { platform, id } => {
                if platform != self.platform {
                    return Ok(None);
                }
                playlist::PlaylistLink::Ref { platform, id }
            }
            playlist::PlaylistLink::Resolve { platform, url } => {
                if platform != Some(self.platform) {
                    return Ok(None);
                }
                playlist::resolve_playlist_link(&url).await?
            }
        };
        match link {
            playlist::PlaylistLink::Ref { platform, id } if platform == self.platform => {
                Ok(Some(self.fetch_playlist(&id).await?))
            }
            _ => Ok(None),
        }
    }
}

// ---------- 工具 ----------

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn strip_tags(x: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in x.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").trim().to_string()
}
fn interval(secs: u64) -> String { format!("{:02}:{:02}", secs / 60, secs % 60) }
fn size_str(bytes: u64) -> String {
    if bytes == 0 { return String::new(); }
    format!("{:.2} MB", bytes as f64 / 1024.0 / 1024.0)
}
fn types_json(pairs: &[(&str, String)]) -> (Value, Value) {
    // 洛雪 musicInfo 同时带 types 数组和 _types 对象
    let types: Vec<Value> = pairs.iter()
        .map(|(t, size)| json!({ "type": t, "size": size })).collect();
    let mut map = serde_json::Map::new();
    for (t, size) in pairs {
        map.insert(t.to_string(), json!({ "size": size }));
    }
    (Value::Array(types), Value::Object(map))
}
fn make_song(platform: &str, id: String, title: String, artist: String,
             album: Option<String>, duration_secs: Option<u64>,
             cover_url: Option<String>, music_info: Value) -> Song {
    Song {
        id, source: platform.to_string(), title, artist, album,
        duration_secs, cover_url,
        extra: json!({
            "lxPlatform": platform,
            "lxMusicInfo": music_info,
        }),
    }
}

pub fn base64_decode(input: &str) -> anyhow::Result<Vec<u8>> {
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
    let clean: Vec<u8> = input.bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let v: Vec<u8> = chunk.iter().map(|c| val(*c)).collect::<anyhow::Result<_>>()?;
        if v.len() >= 2 { out.push((v[0] << 2) | (v[1] >> 4)); }
        if v.len() >= 3 { out.push(((v[1] & 15) << 4) | (v[2] >> 2)); }
        if v.len() >= 4 { out.push(((v[2] & 3) << 6) | v[3]); }
    }
    Ok(out)
}

/// LRC 解析：[mm:ss.xx]文本，支持一行多时间戳；translation 按时间戳对齐。
pub fn parse_lrc(lrc: &str, translation: Option<&str>) -> Vec<LyricLine> {
    fn parse_map(text: &str) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        for line in text.lines() {
            let mut rest = line.trim();
            let mut times = Vec::new();
            while rest.starts_with('[') {
                let Some(close) = rest.find(']') else { break };
                let tag = &rest[1..close];
                if let Some((m, sec)) = tag.split_once(':') {
                    if let (Ok(m), Ok(sec)) = (m.parse::<u64>(), sec.parse::<f64>()) {
                        times.push(m * 60000 + (sec * 1000.0) as u64);
                    }
                }
                rest = &rest[close + 1..];
            }
            let text = rest.trim().to_string();
            for t in times {
                out.push((t, text.clone()));
            }
        }
        out.sort_by_key(|(t, _)| *t);
        out
    }
    let trans: std::collections::HashMap<u64, String> = translation
        .map(|t| parse_map(t).into_iter().collect())
        .unwrap_or_default();
    parse_map(lrc).into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(t, text)| LyricLine {
            time_ms: t,
            translation: trans.get(&t).filter(|x| !x.is_empty()).cloned(),
            text,
        })
        .collect()
}

// ---------- 各平台响应解析（纯函数，离线可测） ----------

/// 酷我 kw：abslist[]，MUSICRID="MUSIC_123"，N_MINFO 带各音质大小。
pub fn parse_kw(v: &Value) -> Vec<Song> {
    let Some(list) = v["abslist"].as_array() else { return vec![] };
    list.iter().filter_map(|item| {
        let rid = s(&item["MUSICRID"]);
        let songmid = rid.strip_prefix("MUSIC_").unwrap_or(&rid).to_string();
        if songmid.is_empty() { return None; }
        let title = strip_tags(&s(&item["NAME"]));
        let artist = strip_tags(&s(&item["ARTIST"]));
        let album = strip_tags(&s(&item["ALBUM"]));
        let duration: u64 = s(&item["DURATION"]).parse().unwrap_or(0);
        let pic = s(&item["web_albumpic_short"]);
        let cover = if pic.is_empty() { None }
            else { Some(format!("https://img1.kuwo.cn/star/albumcover/{pic}")) };
        // N_MINFO: "level:ff,bitrate:128,format:mp3,size:3.54Mb;level:...,bitrate:320,..."
        let mut pairs: Vec<(&str, String)> = Vec::new();
        for part in s(&item["N_MINFO"]).split(';') {
            let mut bitrate = "";
            let mut size = "";
            for kv in part.split(',') {
                if let Some((k, val)) = kv.split_once(':') {
                    match k.trim() {
                        "bitrate" => bitrate = val.trim(),
                        "size" => size = val.trim(),
                        _ => {}
                    }
                }
            }
            let quality = match bitrate {
                "128" => Some("128k"),
                "320" => Some("320k"),
                "2000" => Some("flac"),
                "4000" => Some("flac24bit"),
                _ => None,
            };
            if let Some(q) = quality {
                if !pairs.iter().any(|(t, _)| *t == q) {
                    pairs.push((q, size.to_string()));
                }
            }
        }
        let (types, _types) = types_json(&pairs);
        let info = json!({
            "name": title, "singer": artist, "source": "kw",
            "songmid": songmid, "albumId": s(&item["ALBUMID"]),
            "interval": interval(duration), "albumName": album,
            "img": cover, "types": types, "_types": _types, "typeUrl": {},
        });
        Some(make_song("kw", songmid, title, artist,
            if album.is_empty() { None } else { Some(album) },
            if duration == 0 { None } else { Some(duration) }, cover, info))
    }).collect()
}

/// 酷狗 kg 双形态：
/// - mobilecdn（2026-12-27 实测主路径）：data.info[]，hash/320hash/sqhash、
///   filesize/320filesize/sqfilesize、songname/singername/album_name/album_id/
///   audio_id/duration(秒)，封面在 trans_param.union_cover（{size} 占位）。
/// - songsearch（备选）：data.lists[]，FileHash/HQFileHash/SQFileHash/ResFileHash。
pub fn parse_kg(v: &Value) -> Vec<Song> {
    if let Some(list) = v["data"]["info"].as_array() {
        return list.iter().filter_map(|item| {
            let hash = s(&item["hash"]);
            if hash.is_empty() { return None; }
            let title = strip_tags(&s(&item["songname"]));
            let artist = strip_tags(&s(&item["singername"]));
            let album = strip_tags(&s(&item["album_name"]));
            let duration = item["duration"].as_u64().unwrap_or(0);
            let img = s(&item["trans_param"]["union_cover"]).replace("{size}", "240");
            let cover = if img.is_empty() { None } else { Some(img) };
            let mut pairs: Vec<(&str, String)> = Vec::new();
            let mut type_hashes = serde_json::Map::new();
            for (q, hash_key, size_key) in [
                ("128k", "hash", "filesize"),
                ("320k", "320hash", "320filesize"),
                ("flac", "sqhash", "sqfilesize"),
            ] {
                let h = s(&item[hash_key]);
                if !h.is_empty() && h.chars().any(|c| c != '0') {
                    let size = size_str(item[size_key].as_u64().unwrap_or(0));
                    pairs.push((q, size.clone()));
                    type_hashes.insert(q.into(), json!({ "hash": h, "size": size }));
                }
            }
            let (types, _) = types_json(&pairs);
            let info = json!({
                "name": title, "singer": artist, "source": "kg",
                "songmid": item["audio_id"].clone(), "albumId": s(&item["album_id"]),
                "interval": interval(duration), "albumName": album,
                "img": cover, "hash": hash,
                "types": types, "_types": Value::Object(type_hashes), "typeUrl": {},
            });
            Some(make_song("kg", hash, title, artist,
                if album.is_empty() { None } else { Some(album) },
                if duration == 0 { None } else { Some(duration) }, cover, info))
        }).collect();
    }
    let Some(list) = v["data"]["lists"].as_array() else { return vec![] };
    list.iter().filter_map(|item| {
        let hash = s(&item["FileHash"]);
        if hash.is_empty() { return None; }
        let title = strip_tags(&s(&item["SongName"]));
        let artist = strip_tags(&s(&item["SingerName"]));
        let album = strip_tags(&s(&item["AlbumName"]));
        let duration = item["Duration"].as_u64().unwrap_or(0);
        let img = s(&item["Image"]).replace("{size}", "240");
        let cover = if img.is_empty() { None } else { Some(img) };
        let mut pairs: Vec<(&str, String)> = vec![
            ("128k", size_str(item["FileSize"].as_u64().unwrap_or(0)))];
        let mut type_hashes = serde_json::Map::new();
        type_hashes.insert("128k".into(), json!({
            "hash": hash, "size": size_str(item["FileSize"].as_u64().unwrap_or(0)) }));
        for (q, hash_key, size_key) in [
            ("320k", "HQFileHash", "HQFileSize"),
            ("flac", "SQFileHash", "SQFileSize"),
            ("flac24bit", "ResFileHash", "ResFileSize"),
        ] {
            let h = s(&item[hash_key]);
            if !h.is_empty() && h.chars().any(|c| c != '0') {
                let size = size_str(item[size_key].as_u64().unwrap_or(0));
                pairs.push((q, size.clone()));
                type_hashes.insert(q.into(), json!({ "hash": h, "size": size }));
            }
        }
        let (types, _) = types_json(&pairs);
        let info = json!({
            "name": title, "singer": artist, "source": "kg",
            "songmid": item["Audioid"].clone(), "albumId": s(&item["AlbumID"]),
            "interval": interval(duration), "albumName": album,
            "img": cover, "hash": hash,
            "types": types, "_types": Value::Object(type_hashes), "typeUrl": {},
        });
        Some(make_song("kg", hash, title, artist,
            if album.is_empty() { None } else { Some(album) },
            if duration == 0 { None } else { Some(duration) }, cover, info))
    }).collect()
}

/// QQ tx：data.song.list[]（new_json），mid / album.mid / file.media_mid。
pub fn parse_tx(v: &Value) -> Vec<Song> {
    let Some(list) = v["data"]["song"]["list"].as_array() else { return vec![] };
    list.iter().filter_map(|item| {
        let mid = s(&item["mid"]);
        if mid.is_empty() { return None; }
        let title = strip_tags(&s(&item["name"]));
        let singers = item["singer"].as_array().map(|a| {
            a.iter().map(|x| s(&x["name"])).collect::<Vec<_>>().join("、")
        }).unwrap_or_default();
        let album = strip_tags(&s(&item["album"]["name"]));
        let album_mid = s(&item["album"]["mid"]);
        let duration = item["interval"].as_u64().unwrap_or(0);
        let cover = if album_mid.is_empty() { None } else {
            Some(format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{album_mid}.jpg"))
        };
        let file = &item["file"];
        let mut pairs: Vec<(&str, String)> = Vec::new();
        for (q, key) in [("128k", "size_128mp3"), ("320k", "size_320mp3"),
                         ("flac", "size_flac"), ("flac24bit", "size_hires")] {
            let size = file[key].as_u64().unwrap_or(0);
            if size > 0 { pairs.push((q, size_str(size))); }
        }
        let (types, _types) = types_json(&pairs);
        let info = json!({
            "name": title, "singer": singers, "source": "tx",
            "songmid": mid, "albumId": item["album"]["id"].clone(),
            "albumMid": album_mid, "strMediaMid": s(&file["media_mid"]),
            "interval": interval(duration), "albumName": album,
            "img": cover, "types": types, "_types": _types, "typeUrl": {},
        });
        Some(make_song("tx", mid, title, singers,
            if album.is_empty() { None } else { Some(album) },
            if duration == 0 { None } else { Some(duration) }, cover, info))
    }).collect()
}

/// QQ smartbox 联想（主搜索为空时的退回）：data.song.itemlist[]，只有 mid/name/singer。
pub fn parse_tx_smartbox(v: &Value) -> Vec<Song> {
    let Some(list) = v["data"]["song"]["itemlist"].as_array() else { return vec![] };
    list.iter().filter_map(|item| {
        let mid = s(&item["mid"]);
        if mid.is_empty() { return None; }
        let title = strip_tags(&s(&item["name"]));
        let artist = strip_tags(&s(&item["singer"]));
        let info = json!({
            "name": title, "singer": artist, "source": "tx",
            "songmid": mid, "albumId": "", "albumMid": "", "strMediaMid": mid,
            "interval": "", "albumName": "", "img": Value::Null,
            "types": [], "_types": {}, "typeUrl": {},
        });
        Some(make_song("tx", mid, title, artist, None, None, None, info))
    }).collect()
}

/// 网易 wy 双形态（result.songs[]，id 数字）：
/// - cloudsearch/pc（2026-12-27 实测主路径）：ar[]/al/dt(毫秒)，
///   l=128k、h=320k、sq=flac、hr=flac24bit（m 为 192k 不映射）。
/// - search/get/web 旧形态：artists[]/album/duration(毫秒)，lMusic/mMusic/hMusic。
pub fn parse_wy(v: &Value) -> Vec<Song> {
    let Some(list) = v["result"]["songs"].as_array() else { return vec![] };
    list.iter().filter_map(|item| {
        let id = item["id"].as_i64()?;
        let title = strip_tags(&s(&item["name"]));
        let artist_list = item["artists"].as_array().or_else(|| item["ar"].as_array());
        let artists = artist_list.map(|a| {
            a.iter().map(|x| s(&x["name"])).collect::<Vec<_>>().join("、")
        }).unwrap_or_default();
        let album_obj = if item["album"].is_object() { &item["album"] } else { &item["al"] };
        let album = strip_tags(&s(&album_obj["name"]));
        let duration_ms = item["duration"].as_u64()
            .or_else(|| item["dt"].as_u64()).unwrap_or(0);
        let duration = duration_ms / 1000;
        let pic = s(&album_obj["picUrl"]);
        let cover = if pic.is_empty() { None } else { Some(pic) };
        let mut pairs: Vec<(&str, String)> = Vec::new();
        for (q, keys) in [("128k", ["lMusic", "l"]), ("320k", ["mMusic", "h"]),
                          ("flac", ["hMusic", "sq"]), ("flac24bit", ["", "hr"])] {
            let size = keys.iter()
                .filter(|k| !k.is_empty())
                .map(|k| item[k]["size"].as_u64().unwrap_or(0))
                .find(|n| *n > 0).unwrap_or(0);
            if size > 0 { pairs.push((q, size_str(size))); }
        }
        if pairs.is_empty() {
            pairs.push(("128k", String::new()));
        }
        let (types, _types) = types_json(&pairs);
        let info = json!({
            "name": title, "singer": artists, "source": "wy",
            "songmid": id, "id": id,
            "albumId": album_obj["id"].clone(),
            "interval": interval(duration), "albumName": album,
            "img": cover, "types": types, "_types": _types, "typeUrl": {},
        });
        Some(make_song("wy", id.to_string(), title, artists,
            if album.is_empty() { None } else { Some(album) },
            if duration == 0 { None } else { Some(duration) }, cover, info))
    }).collect()
}

/// 咪咕 mg 双形态：
/// - app.u song/item/search（2026-12-27 实测主路径）：裸数组，songName/
///   singerList[]/album(字符串)/duration(秒数)/img1-3(相对路径)/
///   audioFormats[](isize/asize 字符串)/contentId/copyrightId/songId/lrcUrl。
/// - search_all.do（备选）：songResultData.result[]（或 resultList 嵌套），
///   name/singers[]/imgItems[]/rateFormats[]。
pub fn parse_mg(v: &Value) -> Vec<Song> {
    // resultList 是 [[item,...],...] 嵌套，先拍平
    let flattened: Vec<Value> = v["songResultData"]["resultList"].as_array()
        .map(|groups| groups.iter()
            .filter_map(|g| g.as_array())
            .flatten().cloned().collect())
        .unwrap_or_default();
    let list = v.as_array()
        .or_else(|| v["songResultData"]["result"].as_array())
        .or_else(|| v["data"]["songResultData"]["result"].as_array())
        .or_else(|| v["data"].as_array())
        .or_else(|| if flattened.is_empty() { None } else { Some(&flattened) });
    let Some(list) = list else { return vec![] };
    list.iter().filter_map(|item| {
        let copyright_id = s(&item["copyrightId"]);
        let song_id = s(&item["songId"]);
        let id = if !copyright_id.is_empty() { copyright_id.clone() } else { song_id.clone() };
        if id.is_empty() { return None; }
        let title = strip_tags(&{
            let t = s(&item["name"]);
            if t.is_empty() { s(&item["songName"]) } else { t }
        });
        let singers = item["singers"].as_array()
            .or_else(|| item["singerList"].as_array())
            .map(|a| {
                a.iter().map(|x| s(&x["name"])).collect::<Vec<_>>().join("、")
            }).filter(|x| !x.is_empty()).unwrap_or_else(|| s(&item["singer"]));
        let album = strip_tags(&{
            let a = s(&item["album"]);
            if !a.is_empty() { a }
            else if !s(&item["albumName"]).is_empty() { s(&item["albumName"]) }
            else {
                item["albums"].as_array().and_then(|arr| arr.first())
                    .map(|x| s(&x["name"])).unwrap_or_default()
            }
        });
        // duration 可能是 "03:45" 或秒数
        let duration = {
            let d = s(&item["duration"]);
            if let Some((m, sec)) = d.split_once(':') {
                m.parse::<u64>().unwrap_or(0) * 60 + sec.parse::<u64>().unwrap_or(0)
            } else {
                d.parse::<u64>().unwrap_or(0)
            }
        };
        let cover = item["imgItems"].as_array()
            .and_then(|a| a.first())
            .map(|x| s(&x["img"]))
            .filter(|x| !x.is_empty())
            .or_else(|| {
                // app.u 形态 img1/img2/img3 是相对路径，挂 d.musicapp 域名
                // （与同响应 lrcUrl 的域名一致，2026-12-27 实测）。
                ["img2", "img1", "img3"].iter()
                    .map(|k| s(&item[k]))
                    .find(|x| !x.is_empty())
                    .map(|p| if p.starts_with("http") { p }
                             else { format!("https://d.musicapp.migu.cn{p}") })
            })
            .or_else(|| {
                let c = s(&item["cover"]);
                if c.is_empty() { None } else { Some(c) }
            });
        let mut pairs: Vec<(&str, String)> = Vec::new();
        let formats = item["rateFormats"].as_array()
            .or_else(|| item["newRateFormats"].as_array())
            .or_else(|| item["audioFormats"].as_array());
        if let Some(formats) = formats {
            for f in formats {
                let q = match s(&f["formatType"]).as_str() {
                    "PQ" => Some("128k"),
                    "HQ" => Some("320k"),
                    "SQ" => Some("flac"),
                    "ZQ" | "ZQ24" => Some("flac24bit"),
                    _ => None,
                };
                if let Some(q) = q {
                    if !pairs.iter().any(|(t, _)| *t == q) {
                        // 旧形态 size 数字；app.u 形态 isize/asize 字符串
                        let size = f["size"].as_u64()
                            .or_else(|| s(&f["size"]).parse().ok())
                            .or_else(|| s(&f["isize"]).parse().ok())
                            .or_else(|| s(&f["asize"]).parse().ok())
                            .unwrap_or(0);
                        pairs.push((q, size_str(size)));
                    }
                }
            }
        }
        let (types, _types) = types_json(&pairs);
        let info = json!({
            "name": title, "singer": singers, "source": "mg",
            "songmid": id, "id": song_id, "copyrightId": copyright_id,
            "contentId": s(&item["contentId"]),
            "albumId": s(&item["albumId"]),
            "interval": interval(duration), "albumName": album,
            "img": cover,
            "lrcUrl": s(&item["lrcUrl"]), "mrcUrl": s(&item["mrcUrl"]),
            "trcUrl": s(&item["trcUrl"]),
            "types": types, "_types": _types, "typeUrl": {},
        });
        Some(make_song("mg", id, title, singers,
            if album.is_empty() { None } else { Some(album) },
            if duration == 0 { None } else { Some(duration) }, cover, info))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // 以下 fixture 是按各平台公开接口响应形态手写的合成样本（值是编的），
    // 只验解析器字段映射，不冒充真实接口返回。真实验证见 ignored 测试。

    #[test]
    fn parse_kw_fixture() {
        let v = json!({"abslist": [{
            "MUSICRID": "MUSIC_123456", "NAME": "晴天", "ARTIST": "周杰伦",
            "ALBUM": "叶惠美", "ALBUMID": "789", "DURATION": "269",
            "web_albumpic_short": "120/s4s/1.jpg",
            "N_MINFO": "level:ff,bitrate:128,format:mp3,size:4.21Mb;level:pp,bitrate:320,format:mp3,size:10.5Mb;level:zp,bitrate:2000,format:flac,size:28.1Mb"
        }]});
        let songs = parse_kw(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.source, "kw");
        assert_eq!(s.id, "123456");
        assert_eq!(s.duration_secs, Some(269));
        assert_eq!(s.extra["lxPlatform"], "kw");
        assert_eq!(s.extra["lxMusicInfo"]["songmid"], "123456");
        assert_eq!(s.extra["lxMusicInfo"]["interval"], "04:29");
        let types = s.extra["lxMusicInfo"]["types"].as_array().unwrap();
        assert_eq!(types.len(), 3);
        assert_eq!(types[2]["type"], "flac");
    }

    #[test]
    fn parse_kg_fixture() {
        let v = json!({"data": {"lists": [{
            "FileHash": "ABC123", "HQFileHash": "DEF456", "SQFileHash": "0000",
            "SongName": "晴<em>天</em>", "SingerName": "周杰伦", "AlbumName": "叶惠美",
            "AlbumID": "111", "Audioid": 222, "Duration": 269,
            "Image": "http://imge.kugou.com/stdmusic/{size}/x.jpg",
            "FileSize": 4300000, "HQFileSize": 10700000
        }]}});
        let songs = parse_kg(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.title, "晴天");
        assert_eq!(s.extra["lxMusicInfo"]["hash"], "ABC123");
        assert_eq!(s.extra["lxMusicInfo"]["_types"]["320k"]["hash"], "DEF456");
        assert!(s.extra["lxMusicInfo"]["_types"].get("flac").is_none());
        assert!(s.cover_url.as_ref().unwrap().contains("/240/"));
    }

    #[test]
    fn parse_tx_fixture() {
        let v = json!({"data": {"song": {"list": [{
            "mid": "0039MnYb0qxYhV", "name": "晴天",
            "singer": [{"mid": "0025NhlN2yWrP4", "name": "周杰伦"}],
            "album": {"mid": "000MkMni19ClKG", "name": "叶惠美", "id": 14325},
            "interval": 269,
            "file": {"media_mid": "0039MnYb0qxYhV", "size_128mp3": 4300000,
                     "size_320mp3": 10700000, "size_flac": 28000000}
        }]}}});
        let songs = parse_tx(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.extra["lxMusicInfo"]["songmid"], "0039MnYb0qxYhV");
        assert_eq!(s.extra["lxMusicInfo"]["albumMid"], "000MkMni19ClKG");
        assert_eq!(s.extra["lxMusicInfo"]["strMediaMid"], "0039MnYb0qxYhV");
        assert_eq!(s.extra["lxMusicInfo"]["types"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn parse_wy_fixture() {
        let v = json!({"result": {"songs": [{
            "id": 186016, "name": "晴天",
            "artists": [{"id": 6452, "name": "周杰伦"}],
            "album": {"id": 34209, "name": "叶惠美", "picUrl": "https://p1.music.126.net/x.jpg"},
            "duration": 269000,
            "lMusic": {"bitrate": 128000, "size": 4300000},
            "mMusic": {"bitrate": 320000, "size": 10700000},
            "hMusic": {"bitrate": 999000, "size": 28000000}
        }]}});
        let songs = parse_wy(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.id, "186016");
        assert_eq!(s.extra["lxMusicInfo"]["songmid"], 186016);
        assert_eq!(s.duration_secs, Some(269));
    }

    #[test]
    fn parse_mg_fixture() {
        let v = json!({"songResultData": {"result": [{
            "copyrightId": "60054701931", "songId": "114790", "name": "晴天",
            "singers": [{"id": "112", "name": "周杰伦"}],
            "album": "叶惠美", "albumId": "555", "duration": "04:29",
            "imgItems": [{"img": "https://cdnmusic.migu.cn/x.jpg"}],
            "lrcUrl": "https://cdnmusic.migu.cn/x.lrc",
            "rateFormats": [
                {"formatType": "PQ", "size": 4300000},
                {"formatType": "HQ", "size": 10700000},
                {"formatType": "SQ", "size": 28000000}
            ]
        }]}});
        let songs = parse_mg(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.extra["lxMusicInfo"]["copyrightId"], "60054701931");
        assert_eq!(s.extra["lxMusicInfo"]["lrcUrl"], "https://cdnmusic.migu.cn/x.lrc");
        assert_eq!(s.duration_secs, Some(269));
        assert_eq!(s.extra["lxMusicInfo"]["types"].as_array().unwrap().len(), 3);
    }

    // 以下三组是 2026-12-27 真实接口响应裁剪后的字段形态（值取自实测第一首），
    // 只留解析用字段；完整真实验证见 ignored 测试。

    #[test]
    fn parse_kg_mobilecdn_real_shape() {
        let v = json!({"status": 1, "data": {"total": 480, "info": [{
            "hash": "b3a52a7a958bf0aed0ebfba2e9a818b7",
            "320hash": "1b56126a8a03924f1dd066259c095cbc",
            "sqhash": "0a69169202de95aaf24a9944ccf0730d",
            "filesize": 4317292, "320filesize": 10792943, "sqfilesize": 31633244,
            "songname": "晴天", "singername": "周杰伦", "album_name": "叶惠美",
            "album_id": "966846", "audio_id": 20505418, "duration": 269,
            "trans_param": {"union_cover":
                "http://imge.kugou.com/stdmusic/{size}/20230920/20230920142503632013.jpg"}
        }]}});
        let songs = parse_kg(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.title, "晴天");
        assert_eq!(s.duration_secs, Some(269));
        assert_eq!(s.extra["lxMusicInfo"]["songmid"], 20505418);
        assert_eq!(s.extra["lxMusicInfo"]["_types"]["flac"]["hash"],
            "0a69169202de95aaf24a9944ccf0730d");
        assert!(s.cover_url.as_ref().unwrap().contains("/240/"));
    }

    #[test]
    fn parse_wy_cloudsearch_real_shape() {
        let v = json!({"code": 200, "result": {"songCount": 278, "songs": [{
            "id": 5257138, "name": "屋顶", "dt": 329000,
            "ar": [{"id": 6452, "name": "周杰伦"}, {"id": 1204, "name": "温岚"}],
            "al": {"id": 34209, "name": "周杰伦的床边故事",
                   "picUrl": "http://p1.music.126.net/x.jpg"},
            "l": {"br": 128000, "size": 5268000},
            "m": {"br": 192000, "size": 7902000},
            "h": {"br": 320000, "size": 13170000},
            "sq": {"br": 918368, "size": 37790000}
        }]}});
        let songs = parse_wy(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.id, "5257138");
        assert_eq!(s.artist, "周杰伦、温岚");
        assert_eq!(s.duration_secs, Some(329));
        let types = s.extra["lxMusicInfo"]["types"].as_array().unwrap();
        assert_eq!(types.len(), 3); // 128k/320k/flac，192k 的 m 不映射
        assert_eq!(types[1]["type"], "320k");
    }

    #[test]
    fn parse_mg_appu_real_shape() {
        let v = json!([{
            "songId": "1140505222", "copyrightId": "60054704965",
            "contentId": "600929000000096577",
            "songName": "圣诞星（feat. 杨瑞代）",
            "singerList": [{"id": "112", "name": "周杰伦"}],
            "album": "圣诞星", "albumId": "1140505221", "duration": 182,
            "img2": "/data/oss/resource/00/5u/7q/x.webp",
            "lrcUrl": "https://d.musicapp.migu.cn/data/oss/resource/00/2t/1l/y",
            "audioFormats": [
                {"formatType": "PQ", "isize": "2925089"},
                {"formatType": "HQ", "isize": "7312407"},
                {"formatType": "SQ", "isize": "20022015"},
                {"formatType": "ZQ24", "isize": "37564009"},
                {"formatType": "AV3A", "isize": "19008764"}
            ]
        }]);
        let songs = parse_mg(&v);
        assert_eq!(songs.len(), 1);
        let s = &songs[0];
        assert_eq!(s.id, "60054704965");
        assert_eq!(s.duration_secs, Some(182));
        assert_eq!(s.extra["lxMusicInfo"]["contentId"], "600929000000096577");
        assert_eq!(s.cover_url.as_deref(),
            Some("https://d.musicapp.migu.cn/data/oss/resource/00/5u/7q/x.webp"));
        let types = s.extra["lxMusicInfo"]["types"].as_array().unwrap();
        assert_eq!(types.len(), 4); // AV3A 不映射
    }

    #[test]
    fn parse_lrc_with_translation() {
        let lines = parse_lrc(
            "[ti:晴天]\n[00:01.50]故事的小黄花\n[00:05.00][00:10.00]从出生那年就飘着\n",
            Some("[00:01.50]Little yellow flower\n"));
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, 1500);
        assert_eq!(lines[0].translation.as_deref(), Some("Little yellow flower"));
        assert_eq!(lines[2].time_ms, 10000);
    }

    #[tokio::test]
    async fn capabilities_search_and_lyric_only() {
        let src = PlatformSearchSource::new("wy").unwrap();
        let caps = src.capabilities();
        assert!(caps.search && caps.lyric && caps.playlist && !caps.play_url);
        let song = make_song("wy", "1".into(), "t".into(), "a".into(),
            None, None, None, json!({}));
        assert!(src.play_url(&song).await.is_err());
    }

    /// 真实网络验证：每个平台真实搜「周杰伦」，打印条数和第一首字段。
    /// 接口不通/返回空时测试失败并打印原因（不 mock 冒充）。
    /// `cargo test -p search-platforms -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_search_all_platforms() {
        let mut ok = Vec::new();
        let mut failed = Vec::new();
        for (code, label) in PLATFORMS {
            let src = PlatformSearchSource::new(code).unwrap();
            match src.search("周杰伦", 5).await {
                Ok(songs) if !songs.is_empty() => {
                    let s = &songs[0];
                    println!("[{code} {label}] {} 条，第一首: {} - {} 专辑={:?} 时长={:?} id={} musicInfo={}",
                        songs.len(), s.title, s.artist, s.album, s.duration_secs, s.id,
                        s.extra["lxMusicInfo"]);
                    match src.lyric(s).await {
                        Ok(Some(lyric)) => println!(
                            "[{code} {label}] 歌词 {} 行，第一行: {:?}",
                            lyric.lines.len(),
                            lyric.lines.first().map(|l| &l.text)),
                        Ok(None) => println!("[{code} {label}] 歌词无匹配"),
                        Err(e) => println!("[{code} {label}] 歌词失败: {e:#}"),
                    }
                    ok.push(code);
                }
                Ok(_) => {
                    println!("[{code} {label}] 接口通但返回 0 条");
                    failed.push(format!("{code}: 返回 0 条"));
                }
                Err(e) => {
                    println!("[{code} {label}] 失败: {e:#}");
                    failed.push(format!("{code}: {e:#}"));
                }
            }
        }
        println!("真实搜索成功平台: {ok:?}；失败: {failed:?}");
        assert_eq!(failed.len(), 0, "有平台真实搜索未通: {failed:?}");
    }
}
