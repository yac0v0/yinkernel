//! Archive.org 原生适配器：合法免费曲库，公开 API，无需密钥。
//! 搜索：advancedsearch.php；播放地址：metadata API 里挑音频文件。

use async_trait::async_trait;
use music_core::{Song, Source};
use serde::Deserialize;

pub struct ArchiveSource {
    client: reqwest::Client,
}

impl ArchiveSource {
    pub fn new() -> anyhow::Result<Self> {
        let mut builder = reqwest::Client::builder().user_agent("music-core-prototype/0.1");
        // 尊重 SSL_CERT_FILE（企业/代理环境自签 CA），rustls 默认只认 webpki 根
        if let Ok(path) = std::env::var("SSL_CERT_FILE") {
            if let Ok(pem) = std::fs::read(&path) {
                for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }
        Ok(Self { client: builder.build()? })
    }
}

#[derive(Deserialize)]
struct SearchResp { response: SearchBody }
#[derive(Deserialize)]
struct SearchBody { docs: Vec<Doc> }
#[derive(Deserialize)]
struct Doc {
    identifier: String,
    title: Option<serde_json::Value>,
    creator: Option<serde_json::Value>,
}

fn value_to_string(v: &Option<serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(a)) => a.iter()
            .filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

#[derive(Deserialize)]
struct MetadataResp { files: Vec<FileEntry> }
#[derive(Deserialize)]
struct FileEntry { name: String, format: Option<String> }

const AUDIO_EXTS: [&str; 6] = ["mp3", "ogg", "flac", "m4a", "wav", "opus"];

#[async_trait]
impl Source for ArchiveSource {
    fn name(&self) -> &str { "archive.org" }

    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>> {
        let q = format!("({query}) AND mediatype:audio");
        let url = format!(
            "https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=creator&rows={}&output=json",
            urlencoding::encode(&q), limit
        );
        let resp: SearchResp = self.client.get(&url).send().await?.error_for_status()?.json().await?;
        Ok(resp.response.docs.into_iter().map(|d| Song {
            id: d.identifier.clone(),
            source: self.name().into(),
            title: { let t = value_to_string(&d.title); if t.is_empty() { d.identifier.clone() } else { t } },
            artist: { let a = value_to_string(&d.creator); if a.is_empty() { "Unknown".into() } else { a } },
            album: None,
            duration_secs: None,
            cover_url: Some(format!("https://archive.org/services/img/{}", d.identifier)),
            extra: serde_json::Value::Null,
        }).collect())
    }

    async fn play_url(&self, song: &Song) -> anyhow::Result<String> {
        let url = format!("https://archive.org/metadata/{}", song.id);
        let meta: MetadataResp = self.client.get(&url).send().await?.error_for_status()?.json().await?;
        // 优先 mp3，其次其他音频格式；跳过衍生预览文件
        let mut candidates: Vec<&FileEntry> = meta.files.iter().filter(|f| {
            let lower = f.name.to_lowercase();
            AUDIO_EXTS.iter().any(|e| lower.ends_with(&format!(".{e}")))
                && !lower.contains("_sample") && !lower.contains("preview")
        }).collect();
        candidates.sort_by_key(|f| {
            let lower = f.name.to_lowercase();
            AUDIO_EXTS.iter().position(|e| lower.ends_with(&format!(".{e}"))).unwrap_or(99)
        });
        let file = candidates.first()
            .ok_or_else(|| anyhow::anyhow!("该条目没有可播放音频文件: {}", song.id))?;
        let _ = &file.format;
        Ok(format!("https://archive.org/download/{}/{}", song.id, urlencoding::encode(&file.name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实网络测试：默认忽略，`cargo test -- --ignored` 跑。
    #[tokio::test]
    #[ignore]
    async fn real_search_and_play_url() {
        let src = ArchiveSource::new().unwrap();
        let songs = src.search("jazz piano", 5).await.expect("archive.org 搜索应成功");
        assert!(!songs.is_empty());
        let url = src.play_url(&songs[0]).await.expect("应能解析播放地址");
        assert!(url.starts_with("https://archive.org/download/"));
        println!("{} - {} => {}", songs[0].title, songs[0].artist, url);
    }
}
