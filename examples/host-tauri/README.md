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

## 打包（bundle）

2026-12-27 已在 Linux 真实打出 deb + AppImage 并安装/启动验证，
详见 `docs/reports/TAURI-BUNDLE-REPORT.md`。三平台 CI 见
`.github/workflows/release.yml`（tag `v*` 或手动触发，产物传 artifact）。

```bash
# 1) 图标是生成物（纯标准库脚本，克隆后先跑一次；产物不进 git）
python3 scripts/gen-icon.py
# 2) 打包（tauri CLI 也可用 npm: npx @tauri-apps/cli@^2）
cd examples/host-tauri
cargo tauri build --bundles deb,appimage   # Linux
# 产物: src-tauri/target/release/bundle/{deb,appimage}/
```

注意：

- Linux 的 productName 在 `src-tauri/tauri.linux.conf.json` 里覆盖为
  ASCII（`YinKernel Host Example`）：deb 包名由 productName 派生，
  中文名会被 dpkg 拒绝（`invalid package name`）。窗口标题不受影响。
- AppImage 打包要求 AppDir 文件对 others 可读可执行；若工作区 umask
  很严（如 0007），先 `umask 022` 并 `chmod -R a+rX` 图标与 bundle 目录，
  否则 linuxdeploy 的 appimage 插件会报错退出。

## transport 抽象

前端包内置 transport 层：web 宿主走 HTTP `/api/*`，Tauri 检测到
`window.__TAURI__` 自动走 invoke command（sources/search/play_url/lyric/
playlist_import/playlist_import_file/playlist_export），与 host-web
同名同语义，换宿主前端零改动。

## 如实标注

- 窗口内 invoke 未做自动化点击验证；command 与自测同路径。
- 示例插件路径开发期相对仓库，打包需改 resource_dir。
- Linux deb/AppImage 已打包并验证；Windows/macOS 只有 CI workflow，未真实构建验证。
