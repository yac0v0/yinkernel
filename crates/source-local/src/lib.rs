//! 本地音乐目录适配器：递归扫描音频文件，文件名解析歌手/标题。
//! 原型阶段不读 ID3 元数据（后续接 lofty）。

use async_trait::async_trait;
use music_core::{Song, Source};
use std::path::{Path, PathBuf};

pub struct LocalSource {
    root: PathBuf,
}

const AUDIO_EXTS: [&str; 8] = ["mp3", "flac", "ogg", "m4a", "wav", "opus", "aac", "wma"];

impl LocalSource {
    pub fn new(root: impl Into<PathBuf>) -> Self { Self { root: root.into() } }

    fn scan(&self) -> Vec<Song> {
        let mut out = Vec::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if is_audio(&path) {
                    out.push(song_from_path(&path));
                }
            }
        }
        out.sort_by(|a, b| a.title.cmp(&b.title));
        out
    }
}

fn is_audio(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn song_from_path(path: &Path) -> Song {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown");
    // 约定文件名 "歌手 - 标题"
    let (artist, title) = match stem.split_once(" - ") {
        Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
        None => ("Unknown".to_string(), stem.to_string()),
    };
    Song {
        id: path.to_string_lossy().into_owned(),
        source: "local".into(),
        title,
        artist,
        album: path.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()).map(|s| s.to_string()),
        duration_secs: None,
        cover_url: None,
        extra: serde_json::Value::Null,
    }
}

#[async_trait]
impl Source for LocalSource {
    fn name(&self) -> &str { "local" }

    async fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Song>> {
        let q = query.to_lowercase();
        Ok(self.scan().into_iter()
            .filter(|s| q.is_empty()
                || s.title.to_lowercase().contains(&q)
                || s.artist.to_lowercase().contains(&q))
            .take(limit)
            .collect())
    }

    async fn play_url(&self, song: &Song) -> anyhow::Result<String> {
        if Path::new(&song.id).exists() {
            Ok(song.id.clone())
        } else {
            anyhow::bail!("本地文件不存在: {}", song.id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scans_and_searches_temp_dir() {
        let dir = std::env::temp_dir().join(format!("music-core-test-{}", std::process::id()));
        let sub = dir.join("专辑A");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("周杰伦 - 晴天.mp3"), b"fake").unwrap();
        std::fs::write(dir.join("readme.txt"), b"x").unwrap();
        std::fs::write(dir.join("NoArtist.flac"), b"fake").unwrap();

        let src = LocalSource::new(&dir);
        let all = src.search("", 10).await.unwrap();
        assert_eq!(all.len(), 2);
        let hit = src.search("晴天", 10).await.unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].artist, "周杰伦");
        let url = src.play_url(&hit[0]).await.unwrap();
        assert!(url.ends_with("晴天.mp3"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
