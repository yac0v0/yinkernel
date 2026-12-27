# 宿主接入文档：三步给你的 App 加音乐模块

适用：酒馆/社交类 App，或任何想单开音乐模块的应用。
你不用接各大平台、不用写播放队列和歌词解析，嵌入内核 + 放一个前端包即可。

## 第一步：嵌入内核，组装音源

Rust 宿主直接依赖 crate（Tauri 见 `examples/host-tauri`，Web 服务见 `examples/host-web`）：

```rust
use music_core::{aggregate_search, Source};
use source_archive::ArchiveSource;
use plugin_musicfree::{MusicFreePlugin, PluginConfig};
use std::sync::Arc;

let mut sources: Vec<Arc<dyn Source>> = vec![Arc::new(ArchiveSource::new()?)];
// 用户导入的 MusicFree 插件（兼容现有插件生态，沙箱运行）
let code = std::fs::read_to_string("user-plugin.js")?;
sources.push(Arc::new(MusicFreePlugin::from_code("user-plugin".into(), code, PluginConfig::new())?));
```

音源边界：内核不内置商业平台音源。内置适配器只对接合法来源
（Archive.org 免费曲库、本地目录、自建服务器）；各平台播放由用户
自行导入插件解析，责任边界干净。

## 第二步：暴露三个 API 给前端

| API | 说明 |
|---|---|
| `GET /api/search?q=关键词&limit=10` | 聚合搜索所有音源，返回 `{songs, errors}` |
| `GET /api/play-url?song=<Song JSON>` | 解析可直接播放的地址，返回 `{url}` |
| `GET /api/lyric?song=<Song JSON>` | 同步歌词，返回 `{lyric: {lines:[{time_ms,text}]} \| null}` |
| `GET /api/sources` | 已接入音源（平台行）列表 |
| `POST /api/playlist/import` `{input, platform?}` | 歌单导入：平台分享链接（含分享文案/短链）/纯 ID（带 platform）走内核公开元数据，识别不了的链接交给 MusicFree 插件 importPlaylist/importMusicSheet；返回 `{playlist, via}`，失败明示原因 |
| `POST /api/playlist/import-file` `{content}` | 导入本地歌单文件（yinkernel-playlist JSON） |
| `POST /api/playlist/export` `{playlist}` | 导出本地歌单文件，返回 `{filename, content}`，与导入往返一致 |

Song 模型：`{id, source, title, artist, album, duration_secs, cover_url, extra}`。
`extra` 是不透明扩展袋子，前端把整首 Song 原样传回，插件埋的
hash/mid 等字段不丢。Tauri 宿主把同样的四个调用做成 command 即可，
见 `examples/host-tauri/src-tauri/src/main.rs`。

## 第三步：放前端包

把 `frontend/default`（官方包：Win7 Aero 千千静听布局，数值定版于
`tokens.json`）静态托管或打包进 App。换样子 = 换前端包，宿主不用改、
不用重新编译；前端包只调上面三个 API，AI 也能按约定生成新包。

前端已实现：聚合搜索、平台筛选、歌单链接/文件导入与导出、点歌真播放（audio 元素）、
进度拖动、暂停/切歌、四种播放模式、音量、歌词滚动高亮。

## 跑起来看

```bash
cargo run -p music-host-web          # http://127.0.0.1:8765
cargo run -p music-host-web -- 9000  # 指定端口
MUSIC_FRONTEND_DIR=/path/to/my-frontend cargo run -p music-host-web  # 换自己的前端包
```

## 已知边界（如实）

- 一起听同步：第二版，第一版只有单机播放。
- 洛雪音源脚本兼容：第二版（洛雪脚本只取链不搜索，与 MusicFree 互补）。
- Tauri 骨架未在无构建环境的机器上编译验证，内核逻辑与 Web 宿主一致。
- 个别 Archive.org 条目受版权限制会 401/无音频文件，前端已提示换一首；
  正式产品应在取链失败时自动换源（队列层已预留）。
