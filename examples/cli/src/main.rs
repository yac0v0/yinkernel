//! CLI demo：聚合搜索（Archive.org 原生 + MusicFree 示例插件 + 可选本地目录）
//! 用法: music-cli <关键词> [本地音乐目录]

use music_core::{aggregate_search, Source};
use plugin_musicfree::MusicFreePlugin;
use source_archive::ArchiveSource;
use source_local::LocalSource;
use std::path::Path;
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let query = args.get(1).map(|s| s.as_str()).unwrap_or("jazz piano");

    let mut sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/plugin-musicfree/examples/archive-plugin.manifest.json");
    match MusicFreePlugin::load_from_manifest(&manifest) {
        Ok(p) => sources.push(Arc::new(p)),
        Err(e) => eprintln!("示例插件加载失败: {e:#}"),
    }
    if let Some(dir) = args.get(2) {
        sources.push(Arc::new(LocalSource::new(dir)));
    }

    println!("聚合搜索: {query}（{} 个音源）", sources.len());
    let (songs, errors) = aggregate_search(&sources, query, 5).await;
    for (name, err) in &errors {
        eprintln!("音源 {name} 失败: {err}");
    }
    for (i, s) in songs.iter().enumerate() {
        println!("{:>2}. [{}] {} - {}", i + 1, s.source, s.title, s.artist);
    }
    if let Some(first) = songs.first() {
        // 按来源找对应音源解析播放地址
        if let Some(src) = sources.iter().find(|s| s.name() == first.source) {
            match src.play_url(first).await {
                Ok(url) => println!("\n第一首播放地址: {url}"),
                Err(e) => println!("\n第一首播放地址解析失败: {e:#}"),
            }
        }
    }
    Ok(())
}
