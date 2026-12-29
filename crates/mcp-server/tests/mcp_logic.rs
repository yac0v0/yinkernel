//! MCP 协议逻辑测试（假音源只测协议/分发；真实平台搜索在实测证据里）。
use async_trait::async_trait;
use music_core::{Lyric, LyricLine, Playlist, Song, Source};
use serde_json::json;
use std::sync::Arc;
use yinkernel_mcp::MusicMcp;

struct FakeWy;
#[async_trait]
impl Source for FakeWy {
    fn name(&self) -> &str { "wy" }
    async fn search(&self, q: &str, _limit: usize) -> anyhow::Result<Vec<Song>> {
        Ok(vec![Song { id: "1".into(), source: "wy".into(), title: q.into(),
            artist: "测试歌手".into(), album: None, duration_secs: Some(200),
            cover_url: None, extra: json!({}) }])
    }
    async fn play_url(&self, _s: &Song) -> anyhow::Result<String> {
        anyhow::bail!("不取链")
    }
    async fn lyric(&self, s: &Song) -> anyhow::Result<Option<Lyric>> {
        Ok(Some(Lyric { song_id: s.id.clone(), lines: vec![
            LyricLine { time_ms: 0, text: "第一行".into(), translation: None }] }))
    }
    async fn import_playlist(&self, input: &str) -> anyhow::Result<Option<Playlist>> {
        if input.contains("music.163.com") {
            Ok(Some(Playlist { id: "9".into(), source: "wy".into(), title: "单".into(),
                cover_url: None, description: None, creator: None, songs: vec![] }))
        } else { Ok(None) }
    }
}

fn server() -> MusicMcp { MusicMcp::with_sources(vec![Arc::new(FakeWy)]) }

#[tokio::test]
async fn protocol_and_tools() {
    let s = server();
    let init = s.handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await.unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "yinkernel-mcp");
    let list = s.handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await.unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);
    // 通知无 id 不回
    assert!(s.handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await.is_none());
}

#[tokio::test]
async fn search_lyric_import_and_errors() {
    let s = server();
    let r = s.call("search_music", &json!({"query":"夜曲","platform":"wy"})).await.unwrap();
    assert_eq!(r["count"], 1);
    let song = r["songs"][0].clone();
    let l = s.call("get_lyric", &json!({"song": song})).await.unwrap();
    assert_eq!(l["found"], true);
    let p = s.call("import_playlist", &json!({"input":"https://music.163.com/playlist?id=9"})).await.unwrap();
    assert_eq!(p["found"], true);
    let miss = s.call("import_playlist", &json!({"input":"https://example.com/x"})).await.unwrap();
    assert_eq!(miss["found"], false);
    assert!(s.call("search_music", &json!({"query":""})).await.is_err());
    assert!(s.call("search_music", &json!({"query":"x","platform":"zz"})).await.is_err());
    assert!(s.call("nope", &json!({})).await.is_err());
    let platforms = s.call("list_platforms", &json!({})).await.unwrap();
    assert_eq!(platforms["platforms"].as_array().unwrap().len(), 5);
}
