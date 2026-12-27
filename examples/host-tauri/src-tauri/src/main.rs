//! Tauri 宿主骨架：同一前端包 + 同一内核，换宿主不换前端。
//!
//! 与 examples/host-web 的区别：没有 HTTP 服务，前端通过 Tauri command
//! 调内核。前端包里 fetch('/api/...') 的调用在 Tauri 里由注入的
//! window.MusicCore 桥接（见 examples/host-tauri/README.md 说明）。
//!
//! 未在本机编译验证：本机无 Tauri 构建环境（webkit2gtk/tauri-cli），
//! 代码按 Tauri 2 API 写，接入时在目标机器 cargo tauri dev 验证。

use music_core::{aggregate_search, Song, Source};
use plugin_musicfree::{MusicFreePlugin, PluginConfig};
use source_archive::ArchiveSource;
use std::path::Path;
use std::sync::Arc;

struct Kernel {
    sources: Vec<Arc<dyn Source>>,
}

impl Kernel {
    fn new() -> anyhow::Result<Self> {
        let mut sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];
        // 示例插件路径：打包时应改为资源目录（tauri::path::resource_dir）
        let plugin_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../crates/plugin-musicfree/examples/archive-real-plugin.js");
        if let Ok(code) = std::fs::read_to_string(&plugin_path) {
            if let Ok(p) =
                MusicFreePlugin::from_code("archive-real-plugin".into(), code, PluginConfig::new())
            {
                sources.push(Arc::new(p));
            }
        }
        Ok(Self { sources })
    }

    fn find(&self, name: &str) -> Option<Arc<dyn Source>> {
        self.sources.iter().find(|s| s.name() == name).cloned()
    }
}

#[tauri::command]
async fn search(
    kernel: tauri::State<'_, Kernel>,
    q: String,
    limit: Option<usize>,
) -> Result<serde_json::Value, String> {
    let (songs, errors) = aggregate_search(&kernel.sources, &q, limit.unwrap_or(10)).await;
    Ok(serde_json::json!({
        "query": q, "songs": songs,
        "errors": errors.iter().map(|(n, e)| serde_json::json!({"source": n, "error": e})).collect::<Vec<_>>(),
    }))
}

#[tauri::command]
async fn play_url(kernel: tauri::State<'_, Kernel>, song: Song) -> Result<serde_json::Value, String> {
    let src = kernel.find(&song.source).ok_or_else(|| format!("未知音源: {}", song.source))?;
    let url = src.play_url(&song).await.map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({ "url": url }))
}

#[tauri::command]
async fn lyric(kernel: tauri::State<'_, Kernel>, song: Song) -> Result<serde_json::Value, String> {
    let src = kernel.find(&song.source).ok_or_else(|| format!("未知音源: {}", song.source))?;
    let lyric = src.lyric(&song).await.map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({ "lyric": lyric }))
}

#[tauri::command]
fn sources(kernel: tauri::State<'_, Kernel>) -> serde_json::Value {
    serde_json::json!({ "sources": kernel.sources.iter().map(|s| s.name()).collect::<Vec<_>>() })
}

fn main() {
    let kernel = Kernel::new().expect("内核初始化失败");
    tauri::Builder::default()
        .manage(kernel)
        .invoke_handler(tauri::generate_handler![search, play_url, lyric, sources])
        .run(tauri::generate_context!())
        .expect("Tauri 宿主启动失败");
}
