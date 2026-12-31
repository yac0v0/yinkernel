//! 音乐内核：统一音源接口、数据模型、聚合搜索、播放队列。
//! 内核不内置任何商业平台音源；音源由原生适配器或用户导入的插件提供。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Song {
    /// 音源内唯一 id
    pub id: String,
    /// 来源音源名，如 "archive.org" / "local" / 插件名
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_secs: Option<u64>,
    pub cover_url: Option<String>,
    /// 不透明扩展袋子：插件在 search 时埋的 hash/mid 等字段原样透传给后续方法。
    #[serde(default)]
    pub extra: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub source: String,
    pub title: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub creator: Option<String>,
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Lyric {
    pub song_id: String,
    pub lines: Vec<LyricLine>,
}

/// 音源能力声明。洛雪脚本是「仅取链」型（search=false），
/// 聚合搜索会跳过它，自动换源可以拿它补取链。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCapabilities {
    pub search: bool,
    pub play_url: bool,
    pub lyric: bool,
    pub playlist: bool,
}
impl SourceCapabilities {
    pub fn full() -> Self { Self { search: true, play_url: true, lyric: true, playlist: true } }
    pub fn play_only() -> Self { Self { search: false, play_url: true, lyric: false, playlist: false } }
}

/// 统一音源接口。所有音源（原生适配器 / MusicFree 插件 / 洛雪脚本）翻译成这一套。
#[async_trait]
pub trait Source: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self) -> SourceCapabilities { SourceCapabilities::full() }
    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>>;
    async fn song_detail(&self, id: &str) -> anyhow::Result<Option<Song>> {
        let _ = id;
        Ok(None)
    }
    /// 解析可直接播放的地址（http(s) URL 或本地文件路径）
    async fn play_url(&self, song: &Song) -> anyhow::Result<String>;
    async fn lyric(&self, song: &Song) -> anyhow::Result<Option<Lyric>> {
        let _ = song;
        Ok(None)
    }
    async fn playlist(&self, id: &str) -> anyhow::Result<Option<Playlist>> {
        let _ = id;
        Ok(None)
    }
    /// 按分享链接/ID 导入歌单（MusicFree importPlaylist/importMusicSheet、
    /// 平台搜索层的链接解析都走这里）。不支持导入的音源返回 Ok(None)，
    /// 宿主据此试下一个音源；支持但导入失败返回 Err 并明示原因。
    async fn import_playlist(&self, _input: &str) -> anyhow::Result<Option<Playlist>> {
        Ok(None)
    }
}

// ---------- 本地歌单文件（自有 JSON 格式，往返一致） ----------

pub const PLAYLIST_FILE_FORMAT: &str = "yinkernel-playlist";
pub const PLAYLIST_FILE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct PlaylistFile {
    format: String,
    version: u32,
    playlist: Playlist,
}

/// 导出为本地歌单文件内容（JSON）。曲目的 extra 扩展袋原样保留，
/// 导入回来仍可按原音源取链/换源。
pub fn playlist_to_json(playlist: &Playlist) -> anyhow::Result<String> {
    let file = PlaylistFile {
        format: PLAYLIST_FILE_FORMAT.to_string(),
        version: PLAYLIST_FILE_VERSION,
        playlist: playlist.clone(),
    };
    Ok(serde_json::to_string_pretty(&file)?)
}

/// 导入本地歌单文件内容。格式标记/版本不对、曲目缺字段都明确报错，
/// 不静默吞掉。export -> import -> export 往返一致。
pub fn playlist_from_json(text: &str) -> anyhow::Result<Playlist> {
    let file: PlaylistFile = serde_json::from_str(text)
        .map_err(|e| anyhow::anyhow!("歌单文件不是合法的音核歌单 JSON: {e}"))?;
    if file.format != PLAYLIST_FILE_FORMAT {
        anyhow::bail!("歌单文件格式标记为 {:?}，不是 {PLAYLIST_FILE_FORMAT:?}", file.format);
    }
    if file.version != PLAYLIST_FILE_VERSION {
        anyhow::bail!("歌单文件版本 {} 不支持（当前支持 {PLAYLIST_FILE_VERSION}）", file.version);
    }
    Ok(file.playlist)
}

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// 聚合搜索：并发查所有音源，合并去重（同一音源内标题+歌手归一化相同视为重复；
/// 不同音源的同名歌曲保留——平台筛选和自动换源都需要各平台的版本）。
/// 单个音源失败不拖垮整体，错误收集返回。
pub async fn aggregate_search(
    sources: &[Arc<dyn Source>],
    query: &str,
    limit_per_source: usize,
) -> (Vec<Song>, Vec<(String, String)>) {
    let mut handles = Vec::new();
    for src in sources.iter().filter(|s| s.capabilities().search) {
        let src = src.clone();
        let q = query.to_string();
        handles.push(tokio::spawn(async move {
            let name = src.name().to_string();
            (name, src.search(&q, limit_per_source).await)
        }));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut songs = Vec::new();
    let mut errors = Vec::new();
    for h in handles {
        match h.await {
            Ok((_name, Ok(list))) => {
                for song in list {
                    let key = format!("{}|{}|{}", song.source,
                        normalize(&song.title), normalize(&song.artist));
                    if seen.insert(key) {
                        songs.push(song);
                    }
                }
            }
            Ok((name, Err(e))) => errors.push((name, format!("{e:#}"))),
            Err(e) => errors.push(("join".into(), e.to_string())),
        }
    }
    (songs, errors)
}


// ---------- 自动换源 ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayAttempt {
    pub source: String,
    pub song_id: String,
    pub title: String,
    /// "play_url"（取链）或 "probe"（音频流可用性探测）
    pub stage: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayResolution {
    pub song: Song,
    pub url: String,
    /// 是否换了源（成功歌曲不是候选第一首）
    pub switched: bool,
    pub attempts: Vec<PlayAttempt>,
}

/// 自动换源：按候选顺序逐个取链，取到地址后用 probe 探测音频流是否真可用
/// （401/403/404/超时都算失败），失败自动试下一候选（通常是聚合搜索里
/// 同一首歌在其他音源的结果）。全部失败返回 Err，错误信息含每一次尝试。
///
/// probe 由宿主注入（内核不绑 HTTP 客户端）：入参播放地址，Ok=可播。
/// 候选歌曲的 source 必须能在 sources 里找到同名音源；找不到记一次失败尝试。
pub async fn resolve_with_fallback<F, Fut>(
    sources: &[Arc<dyn Source>],
    candidates: &[Song],
    probe: F,
) -> anyhow::Result<PlayResolution>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    if candidates.is_empty() {
        anyhow::bail!("自动换源：候选列表为空");
    }
    let mut attempts = Vec::new();
    for (i, song) in candidates.iter().enumerate() {
        let Some(src) = sources.iter().find(|s| s.name() == song.source) else {
            attempts.push(PlayAttempt {
                source: song.source.clone(), song_id: song.id.clone(),
                title: song.title.clone(), stage: "play_url".into(), ok: false,
                error: Some(format!("未知音源: {}", song.source)),
            });
            continue;
        };
        if !src.capabilities().play_url {
            attempts.push(PlayAttempt {
                source: song.source.clone(), song_id: song.id.clone(),
                title: song.title.clone(), stage: "play_url".into(), ok: false,
                error: Some("该音源不支持取链".into()),
            });
            continue;
        }
        let url = match src.play_url(song).await {
            Ok(u) => u,
            Err(e) => {
                attempts.push(PlayAttempt {
                    source: song.source.clone(), song_id: song.id.clone(),
                    title: song.title.clone(), stage: "play_url".into(), ok: false,
                    error: Some(format!("{e:#}")),
                });
                continue;
            }
        };
        // 本地文件路径不探测
        if !url.starts_with("http://") && !url.starts_with("https://") {
            attempts.push(PlayAttempt {
                source: song.source.clone(), song_id: song.id.clone(),
                title: song.title.clone(), stage: "probe".into(), ok: true, error: None,
            });
            return Ok(PlayResolution { song: song.clone(), url, switched: i > 0, attempts });
        }
        match probe(url.clone()).await {
            Ok(()) => {
                attempts.push(PlayAttempt {
                    source: song.source.clone(), song_id: song.id.clone(),
                    title: song.title.clone(), stage: "probe".into(), ok: true, error: None,
                });
                return Ok(PlayResolution { song: song.clone(), url, switched: i > 0, attempts });
            }
            Err(e) => attempts.push(PlayAttempt {
                source: song.source.clone(), song_id: song.id.clone(),
                title: song.title.clone(), stage: "probe".into(), ok: false,
                error: Some(format!("{e:#}")),
            }),
        }
    }
    let detail = attempts.iter()
        .map(|a| format!("[{}:{}] {} 失败: {}", a.source, a.song_id, a.stage,
            a.error.as_deref().unwrap_or("")))
        .collect::<Vec<_>>().join("; ");
    anyhow::bail!("自动换源全部失败（{} 次尝试）: {detail}", attempts.len())
}

// ---------- 播放队列（纯逻辑状态机，可测） ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayMode {
    Sequential,
    LoopAll,
    LoopOne,
    Shuffle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Queue {
    songs: Vec<Song>,
    current: Option<usize>,
    mode: PlayMode,
    shuffle_state: u64,
}

impl Queue {
    pub fn new(songs: Vec<Song>) -> Self {
        let current = if songs.is_empty() { None } else { Some(0) };
        Self { songs, current, mode: PlayMode::Sequential, shuffle_state: 0x9e3779b97f4a7c15 }
    }
    pub fn set_mode(&mut self, mode: PlayMode) { self.mode = mode; }
    pub fn mode(&self) -> PlayMode { self.mode }
    pub fn current(&self) -> Option<&Song> { self.current.and_then(|i| self.songs.get(i)) }
    pub fn len(&self) -> usize { self.songs.len() }
    pub fn is_empty(&self) -> bool { self.songs.is_empty() }

    pub fn play_at(&mut self, index: usize) -> Option<&Song> {
        if index < self.songs.len() {
            self.current = Some(index);
            self.current()
        } else {
            None
        }
    }

    fn next_shuffle_index(&mut self) -> usize {
        // xorshift64，确定性可测；避免连着重复当前首（队列>1 时）
        let n = self.songs.len();
        loop {
            let mut x = self.shuffle_state;
            x ^= x << 13; x ^= x >> 7; x ^= x << 17;
            self.shuffle_state = x;
            let idx = (x % n as u64) as usize;
            if n == 1 || Some(idx) != self.current { return idx; }
        }
    }

    /// 自然播完或手动下一首。Sequential 到末尾返回 None 并停在末尾。
    pub fn next(&mut self) -> Option<&Song> {
        let cur = self.current?;
        let n = self.songs.len();
        let idx = match self.mode {
            PlayMode::LoopOne => cur,
            PlayMode::Sequential => {
                if cur + 1 >= n { return None; }
                cur + 1
            }
            PlayMode::LoopAll => (cur + 1) % n,
            PlayMode::Shuffle => self.next_shuffle_index(),
        };
        self.current = Some(idx);
        self.current()
    }

    pub fn prev(&mut self) -> Option<&Song> {
        let cur = self.current?;
        let n = self.songs.len();
        let idx = match self.mode {
            PlayMode::LoopAll | PlayMode::Shuffle => (cur + n - 1) % n,
            _ => cur.saturating_sub(1),
        };
        self.current = Some(idx);
        self.current()
    }

    pub fn insert_next(&mut self, song: Song) {
        match self.current {
            Some(i) => self.songs.insert(i + 1, song),
            None => { self.songs.push(song); self.current = Some(0); }
        }
    }

    pub fn remove_at(&mut self, index: usize) -> Option<Song> {
        if index >= self.songs.len() { return None; }
        let removed = self.songs.remove(index);
        if self.songs.is_empty() {
            self.current = None;
        } else if let Some(cur) = self.current {
            if index < cur { self.current = Some(cur - 1); }
            else if index == cur && cur >= self.songs.len() {
                self.current = Some(self.songs.len() - 1);
            }
        }
        Some(removed)
    }
}


/// 锁中毒恢复：持锁线程 panic 后 Mutex 变 poisoned，`.lock().unwrap()`
/// 会让后续所有调用连环 panic。内核状态（缓存/cookie jar/限流时间戳）
/// 即使中途被打断也可继续用，恢复内层值而不是崩掉整个宿主。
pub fn lock_recover<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 私网/回环/链路本地判定（SSRF 防线，Y-2）。插件脚本与订阅清单都是
/// 不可信输入，其 HTTP 通道不得打到宿主内网。字面 IP 与保留域名在此判定；
/// 普通域名还要过 `host_resolves_private`（防 DNS 指向内网）。
pub fn ip_is_private(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_loopback() || v4.is_link_local()
                || v4.is_unspecified() || v4.is_broadcast() || v4.is_multicast()
                || v4.is_documentation()
                || v4.octets()[0] == 0
                // CGNAT 100.64.0.0/10
                || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
                // 198.18.0.0/15 基准测试网段
                || (v4.octets()[0] == 198 && (18..20).contains(&v4.octets()[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return ip_is_private(IpAddr::V4(v4));
            }
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()
                // fe80::/10 链路本地、fc00::/7 唯一本地
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

/// host 字符串（URL 解析后）是否私网：字面 IP、localhost 及保留后缀。
pub fn host_is_private(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || h == "localhost"
        || h.ends_with(".localhost") || h.ends_with(".local")
        || h.ends_with(".internal") || h.ends_with(".home.arpa")
    {
        return true;
    }
    match h.parse::<std::net::IpAddr>() {
        Ok(ip) => ip_is_private(ip),
        Err(_) => false,
    }
}

/// 域名解析结果任一落私网即拦截（防 rebinding 到内网的静态指向；
/// 解析失败不拦截，交给 HTTP 层报错）。同步 DNS，调用方应在阻塞上下文用。
pub fn host_resolves_private(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    if host_is_private(host) {
        return true;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return false; // 字面公网 IP 已在上面判过
    }
    match (host, port).to_socket_addrs() {
        Ok(addrs) => addrs.into_iter().any(|a| ip_is_private(a.ip())),
        Err(_) => false,
    }
}

/// 本地开发/自托管订阅逃生门：显式设 YINKERNEL_ALLOW_PRIVATE_NET=1 才放行私网。
pub fn private_net_allowed() -> bool {
    std::env::var("YINKERNEL_ALLOW_PRIVATE_NET").map(|v| v == "1").unwrap_or(false)
}

/// URL host 私网拦截总入口：返回 true 表示应拒绝该请求。
pub fn url_host_blocked(host: &str, port: u16) -> bool {
    !private_net_allowed() && host_resolves_private(host, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, artist: &str) -> Song {
        Song { id: id.into(), source: "test".into(), title: title.into(), artist: artist.into(),
               album: None, duration_secs: None, cover_url: None, extra: serde_json::Value::Null }
    }

    struct FakeSource { name: &'static str, songs: Vec<Song>, fail: bool }
    #[async_trait]
    impl Source for FakeSource {
        fn name(&self) -> &str { self.name }
        async fn search(&self, _q: &str, _l: usize) -> anyhow::Result<Vec<Song>> {
            if self.fail { anyhow::bail!("boom"); }
            Ok(self.songs.clone())
        }
        async fn play_url(&self, s: &Song) -> anyhow::Result<String> { Ok(format!("file:///{}", s.id)) }
    }

    #[tokio::test]
    async fn aggregate_dedupes_and_isolates_errors() {
        let a: Arc<dyn Source> = Arc::new(FakeSource { name: "a", fail: false,
            songs: vec![song("1", "Blue Sky", "Ann"), song("2", "Rain", "Bob")] });
        // b 的歌 source 标成 b：同名歌跨源保留（平台筛选/换源要用），
        // 同源内重复才去重
        let mut b1 = song("9", "blue-sky!", "ann"); b1.source = "b".into();
        let mut b2 = song("3", "Snow", "Cat"); b2.source = "b".into();
        let mut b3 = song("10", "snow", "cat"); b3.source = "b".into();
        let b: Arc<dyn Source> = Arc::new(FakeSource { name: "b", fail: false,
            songs: vec![b1, b2, b3] });
        let c: Arc<dyn Source> = Arc::new(FakeSource { name: "c", fail: true, songs: vec![] });
        let (songs, errors) = aggregate_search(&[a, b, c], "x", 10).await;
        assert_eq!(songs.len(), 4);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "c");
    }

    struct FlakySource { name: &'static str, fail_ids: Vec<&'static str> }
    #[async_trait]
    impl Source for FlakySource {
        fn name(&self) -> &str { self.name }
        async fn search(&self, _q: &str, _l: usize) -> anyhow::Result<Vec<Song>> { Ok(vec![]) }
        async fn play_url(&self, s: &Song) -> anyhow::Result<String> {
            if self.fail_ids.contains(&s.id.as_str()) {
                anyhow::bail!("该条目没有可播放音频文件");
            }
            Ok(format!("https://example.com/{}.mp3", s.id))
        }
    }

    #[tokio::test]
    async fn fallback_switches_on_play_url_and_probe_failure() {
        let a: Arc<dyn Source> = Arc::new(FlakySource { name: "a", fail_ids: vec!["1"] });
        let b: Arc<dyn Source> = Arc::new(FlakySource { name: "b", fail_ids: vec![] });
        let mut s1 = song("1", "Song", "x"); s1.source = "a".into();
        let mut s2 = song("2", "Song", "x"); s2.source = "b".into();
        let mut s3 = song("3", "Song", "x"); s3.source = "b".into();
        // s1 取链失败 -> s2 取链成功但探测 401 -> s3 成功
        let res = resolve_with_fallback(&[a, b], &[s1, s2, s3], |url| async move {
            if url.contains("/2.mp3") { anyhow::bail!("HTTP 401") } else { Ok(()) }
        }).await.unwrap();
        assert_eq!(res.song.id, "3");
        assert!(res.switched);
        assert_eq!(res.attempts.len(), 3);
        assert_eq!(res.attempts[0].stage, "play_url");
        assert_eq!(res.attempts[1].stage, "probe");
        assert!(res.attempts[2].ok);
    }

    #[tokio::test]
    async fn fallback_all_fail_reports_attempts() {
        let a: Arc<dyn Source> = Arc::new(FlakySource { name: "a", fail_ids: vec!["1"] });
        let mut s1 = song("1", "Song", "x"); s1.source = "a".into();
        let mut s2 = song("9", "Song", "x"); s2.source = "ghost".into();
        let err = resolve_with_fallback(&[a], &[s1, s2], |_| async { Ok(()) })
            .await.unwrap_err().to_string();
        assert!(err.contains("2 次尝试"), "{err}");
        assert!(err.contains("未知音源"), "{err}");
    }

    #[test]
    fn queue_sequential_stops_at_end() {
        let mut q = Queue::new(vec![song("1","A","x"), song("2","B","x")]);
        assert_eq!(q.current().unwrap().id, "1");
        assert_eq!(q.next().unwrap().id, "2");
        assert!(q.next().is_none());
        assert_eq!(q.current().unwrap().id, "2");
    }

    #[test]
    fn queue_loop_modes() {
        let mut q = Queue::new(vec![song("1","A","x"), song("2","B","x")]);
        q.set_mode(PlayMode::LoopAll);
        q.next(); assert_eq!(q.next().unwrap().id, "1");
        q.set_mode(PlayMode::LoopOne);
        assert_eq!(q.next().unwrap().id, "1");
    }

    #[test]
    fn queue_shuffle_no_immediate_repeat() {
        let mut q = Queue::new((0..5).map(|i| song(&i.to_string(), "T", "x")).collect());
        q.set_mode(PlayMode::Shuffle);
        let mut last = q.current().unwrap().id.clone();
        for _ in 0..50 {
            let id = q.next().unwrap().id.clone();
            assert_ne!(id, last);
            last = id;
        }
    }

    #[test]
    fn queue_insert_and_remove() {
        let mut q = Queue::new(vec![song("1","A","x"), song("3","C","x")]);
        q.insert_next(song("2","B","x"));
        assert_eq!(q.next().unwrap().id, "2");
        q.remove_at(0);
        assert_eq!(q.current().unwrap().id, "2");
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn playlist_file_roundtrip_identical() {
        let mut s1 = song("186016", "晴天", "周杰伦");
        s1.source = "wy".into();
        s1.album = Some("叶惠美".into());
        s1.duration_secs = Some(269);
        s1.cover_url = Some("https://p1.music.126.net/x.jpg".into());
        s1.extra = serde_json::json!({"lxPlatform": "wy",
            "lxMusicInfo": {"songmid": 186016, "types": [{"type": "128k", "size": "4.10 MB"}]}});
        let playlist = Playlist {
            id: "6792103822".into(), source: "wy".into(),
            title: "测试歌单".into(),
            cover_url: Some("https://p1.music.126.net/cover.jpg".into()),
            description: Some("简介".into()), creator: Some("某人".into()),
            songs: vec![s1, song("2", "Rain", "Bob")],
        };
        let text = playlist_to_json(&playlist).unwrap();
        let back = playlist_from_json(&text).unwrap();
        assert_eq!(back, playlist);
        // 再导出逐字一致（往返稳定）
        assert_eq!(playlist_to_json(&back).unwrap(), text);
    }

    #[test]
    fn playlist_file_rejects_wrong_format_and_version() {
        assert!(playlist_from_json("{}").is_err());
        assert!(playlist_from_json("not json").is_err());
        let bad_format = r#"{"format":"other","version":1,"playlist":
            {"id":"1","source":"wy","title":"t","songs":[]}}"#;
        assert!(playlist_from_json(bad_format).unwrap_err().to_string().contains("格式标记"));
        let bad_version = r#"{"format":"yinkernel-playlist","version":99,"playlist":
            {"id":"1","source":"wy","title":"t","songs":[]}}"#;
        assert!(playlist_from_json(bad_version).unwrap_err().to_string().contains("版本"));
        // 旧形态（无 cover_url 等新字段）仍可导入
        let old = r#"{"format":"yinkernel-playlist","version":1,"playlist":
            {"id":"1","source":"wy","title":"t","songs":[]}}"#;
        assert_eq!(playlist_from_json(old).unwrap().cover_url, None);
    }

    #[test]
    fn queue_empty() {
        let mut q = Queue::new(vec![]);
        assert!(q.current().is_none());
        assert!(q.next().is_none());
        q.insert_next(song("1","A","x"));
        assert_eq!(q.current().unwrap().id, "1");
    }

    #[test]
    fn private_host_detection() {
        for h in ["127.0.0.1","10.0.0.5","172.16.1.1","192.168.1.1","169.254.169.254",
                  "100.64.0.1","0.0.0.0","::1","fe80::1","fd00::1","::ffff:127.0.0.1",
                  "localhost","foo.localhost","nas.local","db.internal","x.home.arpa"] {
            assert!(host_is_private(h), "{h} 应判私网");
        }
        for h in ["8.8.8.8","1.1.1.1","music.163.com","example.com","2606:4700:4700::1111"] {
            assert!(!host_is_private(h), "{h} 不应判私网");
        }
        assert!(host_resolves_private("127.0.0.1", 80));
        assert!(!host_resolves_private("8.8.8.8", 80));
        std::env::remove_var("YINKERNEL_ALLOW_PRIVATE_NET");
        assert!(url_host_blocked("127.0.0.1", 8080));
        assert!(url_host_blocked("192.168.0.1", 80));
        assert!(!url_host_blocked("8.8.8.8", 443));
    }

    #[test]
    fn lock_recover_survives_poison() {
        let m = std::sync::Arc::new(std::sync::Mutex::new(41));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock().unwrap();
            panic!("poison it");
        }).join();
        assert!(m.is_poisoned());
        *lock_recover(&m) += 1;
        assert_eq!(*lock_recover(&m), 42);
    }
}
