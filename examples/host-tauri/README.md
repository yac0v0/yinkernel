# Tauri 宿主示例

同一前端包（`frontend/default`）+ 同一内核 crate，桌面宿主形态。
2026-12-27 已在 Linux 真实编译+无头启动+真实搜索取链验证，
产物 9.6 MB，详见 `docs/reports/TAURI-REPORT.md`。

## 运行

Linux 先装系统依赖：

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev pkg-config
cd examples/host-tauri/src-tauri
cargo build --release
./target/release/music-host-tauri
# 无头自测（真实搜索+取链，不开窗口）：
MUSIC_TAURI_SELFTEST=1 ./target/release/music-host-tauri
```

或用 tauri-cli：`cargo install tauri-cli --version "^2"` 后在
`examples/host-tauri` 执行 `cargo tauri dev`。

## transport 抽象

前端包内置 transport 层：web 宿主走 HTTP `/api/*`，Tauri 检测到
`window.__TAURI__` 自动走 invoke command（sources/search/play_url/lyric/
playlist_import/playlist_import_file/playlist_export），与 host-web
同名同语义，换宿主前端零改动。

## 如实标注

- 窗口内 invoke 未做自动化点击验证；command 与自测同路径。
- 示例插件路径开发期相对仓库，打包需改 resource_dir。
- 未做 bundle（deb/AppImage）；Windows/macOS 未验证。
