# 打包发布 + 推广材料报告（2026-12-27）

## 1) 打包发布（commit 3ca6c35，未 push）

产物（本地 `examples/host-tauri/src-tauri/target/release/bundle/`，不入库）：

- deb：`YinKernel Host Example_0.1.0_amd64.deb`，3,830,668 B（3.65 MiB），包名 `yin-kernel-host-example`，Depends: libwebkit2gtk-4.1-0, libgtk-3-0
- AppImage：`YinKernel Host Example_0.1.0_amd64.AppImage`，82,414,072 B（78.60 MiB，含整套 webkit/gtk 库，解包 254 MB）
- 构建：tauri-cli 2.13.1（npm 装 /tmp，未污染仓库），`tauri build --bundles deb,appimage`

真实验证：

- deb：`dpkg-deb -I/-c` 内容齐全；`dpkg -i` 安装 exit 0；xvfb 启动安装版存活满 15s；安装版自测真实搜 55 首、取链探测成功 exit 0；验后已卸载
- AppImage：`--appimage-extract` 解包成功零截断；解包 AppRun 与本体 `--appimage-extract-and-run` 均 xvfb 存活
- 图标：`scripts/gen-icon.py` 纯标准库生成 icon.png 及各尺寸/ico/icns，两次运行字节一致；克隆/CI 跑脚本补齐（连接器传不了二进制，icon.png 推送会丢，靠脚本再生）
- `.github/workflows/release.yml`：ubuntu deb,appimage / windows nsis / macos dmg,app 三平台矩阵，tag `v*`+手动触发，含图标生成步骤；YAML 自查通过。Win/mac 未真实构建、未签名

踩坑如实：中文 productName 打出的 deb 包名非法装不上，新增 `tauri.linux.conf.json` 仅 Linux 覆盖 ASCII 名（Linux 显示名英文、产物文件名带空格）；AppImage 首打因本机 umask 0007 权限失败，umask 022 后成功（CI 不受影响）。

详情见 TAURI-BUNDLE-REPORT.md。

## 2) 推广材料（docs/promo/，未发帖）

- `v2ex.md` — V2EX 分享创造版，开发者口吻，结尾抛问题求反馈
- `juejin.md` — 掘金技术版，架构与四个设计决定
- `zhihu.md` — 知乎版，为什么做底座、兼容层思路
- `jike-bilibili.md` — 即刻/B站动态短版
- `demo-video-script.md` — 60 秒演示脚本，逐段录屏步骤+旁白，含如实录制原则

口吻真实不吹，缺口（一起听未做、咪咕歌单不通、Win/mac 靠 CI）均写入；每篇含仓库链接与快速开始命令。发布由用户本人决定，未替发。

## 状态

本地 commit 未 push（打包 3ca6c35 + 本报告与 promo 一并提交），push 需用户同意。
