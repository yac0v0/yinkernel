# Tauri 宿主真编译验证报告（2026-12-27）

## 结论

Tauri 宿主在 Linux（Ubuntu 24.04 x86_64）**真实编译通过、无头启动通过、真实搜索取链通过**。
release 产物 `music-host-tauri` **9.6 MB**（opt-level=s + LTO + strip）。

## transport 抽象

前端包 `frontend/default/index.html` 内置 transport 层，同一套代码双宿主：

- web 宿主：`api(name, args)` → HTTP `/api/*`（与原来完全一致）
- Tauri 宿主：检测到 `window.__TAURI__`（`withGlobalTauri: true`）→ `invoke(command, args)`

命令映射：sources / search / playUrl→play_url / lyric /
playlistImport→playlist_import / playlistImportFile→playlist_import_file /
playlistExport→playlist_export。前端已无直连 `fetch('/api…')`。

Tauri 侧 command 与 host-web 同名同语义，音源组装一致：
Archive.org 原生源 + 五平台搜索层 + 示例 MusicFree 插件 + 示例洛雪脚本 +
已订阅插件；play_url 支持 fallback 自动换源（标题门槛+流探测）；
歌单导入/导出齐全。

## 系统依赖（Linux）

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev pkg-config
```

本机实测版本：webkit2gtk-4.1 = 2.52.6，gtk+-3.0 = 3.24.41。
（注：本机 apt 原镜像 mirror.cogentco.com 出口不通，换
azure.archive.ubuntu.com https 源后装成；属本机网络问题非 Tauri 问题。）

## 编译

```bash
cd examples/host-tauri/src-tauri
cargo build --release   # Finished in 7m 35s（冷编译，含全部依赖）
ls -lh target/release/music-host-tauri   # 9.6M
```

## 真实验证

1. **无头自测**（`MUSIC_TAURI_SELFTEST=1`，与 command 相同内核路径）：
   - 8 个音源组装成功（archive.org / wy / tx / kg / kw / mg /
     Archive.org (real-format) / lx:Archive.org取链）
   - 真实搜 `jazz piano`：55 首（1 源报错隔离）
   - 取链+Range 探测通过：`HER FIRST DANCE - MISHA ALPERIN ( 1995 )`
     → archive.org mp3 直链，exit=0
2. **窗口启动**：`xvfb-run` 无头 X 下启动，进程存活 18 秒以上无崩溃
   （仅 libEGL DRI3 无加速警告，虚拟显示预期内）。
3. **web 宿主回归**：transport 改动后 host-web 页面与 /api/search 实测正常；
   `cargo test --workspace` 全过（59 passed）。

## 如实标注

- 窗口内前端 invoke 链路未做自动化点击验证（无头 X 无交互驱动）；
  command 逻辑与自测同路径，transport 映射已静态核对。
- 示例插件路径开发期相对仓库，打包分发需改 resource_dir 资源并随包附带。
- 未做 bundle 打包（deb/AppImage），只验证了二进制编译与启动。
- Windows/macOS 未验证。
