//! 音核统一音乐 MCP 接入层。
//!
//! 一个 MCP 入口聚合五大平台（网易云 wy / QQ tx / 酷狗 kg / 酷我 kw / 咪咕 mg）
//! 的**元数据**能力：搜索、歌词、歌单链接导入。开发者/Agent 只接这一个
//! MCP，不用为每个平台各接一个第三方 MCP、各处理一套登录态与字段格式。
//!
//! 边界（与音核一贯原则一致）：
//! - 不内置任何商业平台音源，**不取播放地址**；播放走用户自备的
//!   MusicFree 插件 / 洛雪脚本（搜索结果 extra 里带洛雪 musicInfo 可直接取链）。
//! - 不保存任何平台 Cookie/账号凭据；只查公开元数据接口。
//! - 洛雪（LX）本身无官方 MCP，其开放 API 控制的是本地播放器；本层产出的
//!   歌曲对象与洛雪 musicInfo 对齐，宿主可把结果交给洛雪播放。

use music_core::{aggregate_search, Song, Source};
use search_platforms::{platform_label, PlatformSearchSource, PLATFORMS};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct MusicMcp {
    sources: Vec<Arc<dyn Source>>,
}

impl MusicMcp {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self { sources: PlatformSearchSource::all()? })
    }

    /// 测试/宿主注入自有音源。
    pub fn with_sources(sources: Vec<Arc<dyn Source>>) -> Self {
        Self { sources }
    }

    fn source_for(&self, platform: &str) -> Option<Arc<dyn Source>> {
        // PlatformSearchSource::name() 形如 "wy"（见 search-platforms 实现），
        // 同时容忍宿主注入的自定义命名：按 extra 平台码回退匹配在调用方处理。
        self.sources.iter().find(|s| s.name() == platform).cloned()
    }

    pub fn tools() -> Value {
        json!([
            {
                "name": "list_platforms",
                "description": "列出统一接入的音乐平台及能力（搜索/歌词/歌单导入；不取播放地址）",
                "inputSchema": {"type": "object", "properties": {}}
            },
            {
                "name": "search_music",
                "description": "跨平台聚合搜索歌曲元数据（歌名/歌手/专辑/时长/封面/平台ID）。platform=all 聚合五平台，或指定 wy网易云/tx QQ/kg酷狗/kw酷我/mg咪咕。不返回播放地址，播放走用户自备音源插件。",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "搜索关键词"},
                        "platform": {"type": "string", "enum": ["all", "wy", "tx", "kg", "kw", "mg"], "default": "all"},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 50, "default": 10, "description": "每平台条数"}
                    },
                    "required": ["query"]
                }
            },
            {
                "name": "get_lyric",
                "description": "按 search_music 返回的歌曲对象取歌词（原样回传 song 对象即可）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "song": {"type": "object", "description": "search_music 结果中的一首歌曲对象"}
                    },
                    "required": ["song"]
                }
            },
            {
                "name": "import_playlist",
                "description": "按分享链接或ID导入歌单（自动识别网易云/QQ/酷狗/酷我/咪咕链接），返回统一歌单结构",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "input": {"type": "string", "description": "歌单分享链接或平台歌单ID"}
                    },
                    "required": ["input"]
                }
            }
        ])
    }

    pub async fn call(&self, name: &str, args: &Value) -> anyhow::Result<Value> {
        match name {
            "list_platforms" => Ok(json!({
                "platforms": PLATFORMS.iter().map(|(code, label)| json!({
                    "code": code, "label": label,
                    "capabilities": {"search": true, "lyric": true, "playlist_import": true, "play_url": false}
                })).collect::<Vec<_>>(),
                "note": "统一元数据层，不内置音源、不取播放地址、不保存账号凭据；播放走用户自备 MusicFree/洛雪插件"
            })),
            "search_music" => {
                let query = args.get("query").and_then(|v| v.as_str())
                    .filter(|q| !q.trim().is_empty())
                    .ok_or_else(|| anyhow::anyhow!("query 必填且不能为空"))?;
                let platform = args.get("platform").and_then(|v| v.as_str()).unwrap_or("all");
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(10).clamp(1, 50) as usize;
                let (songs, errors) = if platform == "all" {
                    aggregate_search(&self.sources, query, limit).await
                } else {
                    anyhow::ensure!(platform_label(platform).is_some(),
                        "未知平台 {platform}，可选 all/wy/tx/kg/kw/mg");
                    let src = self.source_for(platform)
                        .ok_or_else(|| anyhow::anyhow!("平台 {platform} 未装配"))?;
                    match src.search(query, limit).await {
                        Ok(list) => (list, Vec::new()),
                        Err(e) => (Vec::new(), vec![(platform.to_string(), format!("{e:#}"))]),
                    }
                };
                Ok(json!({
                    "query": query, "platform": platform,
                    "count": songs.len(),
                    "songs": songs,
                    "errors": errors.iter().map(|(n, e)| json!({"platform": n, "error": e})).collect::<Vec<_>>()
                }))
            }
            "get_lyric" => {
                let song: Song = serde_json::from_value(
                    args.get("song").cloned().ok_or_else(|| anyhow::anyhow!("song 必填"))?)
                    .map_err(|e| anyhow::anyhow!("song 不是合法的歌曲对象: {e}"))?;
                let src = self.source_for(&song.source)
                    .ok_or_else(|| anyhow::anyhow!("歌曲来源 {} 未装配，无法取歌词", song.source))?;
                match src.lyric(&song).await? {
                    Some(lyric) => Ok(json!({"found": true, "lyric": lyric})),
                    None => Ok(json!({"found": false, "song_id": song.id,
                        "note": "该平台未返回歌词（可能无歌词或接口限制）"})),
                }
            }
            "import_playlist" => {
                let input = args.get("input").and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| anyhow::anyhow!("input 必填且不能为空"))?;
                let mut errors = Vec::new();
                for src in &self.sources {
                    match src.import_playlist(input).await {
                        Ok(Some(playlist)) => return Ok(json!({
                            "found": true, "platform": src.name(), "playlist": playlist })),
                        Ok(None) => {}
                        Err(e) => errors.push(json!({"platform": src.name(), "error": format!("{e:#}")})),
                    }
                }
                Ok(json!({"found": false, "input": input, "errors": errors,
                    "note": "没有平台识别该链接/ID，或导入失败（见 errors）；咪咕歌单接口可能不支持"}))
            }
            other => anyhow::bail!("未知工具 {other}"),
        }
    }

    /// MCP JSON-RPC 分发（stdio 传输的纯逻辑层，可单测）。
    pub async fn handle(&self, req: &Value) -> Option<Value> {
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
        let result: anyhow::Result<Value> = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params.get("protocolVersion")
                    .and_then(|v| v.as_str()).unwrap_or("2024-11-05"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "yinkernel-mcp", "version": env!("CARGO_PKG_VERSION")}
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": Self::tools()})),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match self.call(name, &args).await {
                    Ok(v) => Ok(json!({
                        "content": [{"type": "text", "text": v.to_string()}],
                        "structuredContent": v,
                        "isError": false
                    })),
                    Err(e) => Ok(json!({
                        "content": [{"type": "text", "text": format!("{e:#}")}],
                        "isError": true
                    })),
                }
            }
            _ => Err(anyhow::anyhow!("method not found: {method}")),
        };
        id.map(|id| match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err(e) => json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("{e:#}")}}),
        })
    }
}
