# Tauri 宿主打包报告（2026-12-27）

## 结论

Linux（Ubuntu 24.04 x86_64）**deb + AppImage 真实打包成功、真实安装/启动
验证通过**。Windows/macOS 只有 CI workflow（`.github/workflows/release.yml`），
未真实构建，未验证。

## 产物

| 产物 | 路径（相对仓库根） | 大小 |
|---|---|---|
| deb | `examples/host-tauri/src-tauri/target/release/bundle/deb/YinKernel Host Example_0.1.0_amd64.deb` | 3,830,668 B（3.65 MiB） |
| AppImage | `examples/host-tauri/src-tauri/target/release/bundle/appimage/YinKernel Host Example_0.1.0_amd64.AppImage` | 82,414,072 B（78.60 MiB） |

AppImage 大是因为 linuxdeploy 把 webkit2gtk/gtk 等整套动态库打了进去
（解包后 squashfs-root 约 254 MB）；deb 只依赖系统库
（`Depends: libwebkit2gtk-4.1-0, libgtk-3-0`），所以只有 3.65 MiB。

构建方式：tauri-cli 2.13.1（npm `@tauri-apps/cli@^2`，装在 /tmp，未污染仓库），
在 `examples/host-tauri` 执行 `tauri build --bundles deb,appimage`，
frontendDist 指向 `../../../frontend/default`（静态包，无前端构建步骤）。

## 验证证据（真实执行，非 mock）

- deb：`dpkg-deb -I` 包名 `yin-kernel-host-example` 0.1.0 amd64，
  `dpkg-deb -c` 含 `/usr/bin/music-host-tauri`（8,922,968 B）、
  32/128/256 图标、desktop 文件、gstreamer 插件。
  `dpkg -i` 安装成功（exit 0），`xvfb-run /usr/bin/music-host-tauri`
  存活满 15 秒被 timeout 杀（exit 124，仅 libEGL DRI3 无加速警告）。
  安装版二进制 `MUSIC_TAURI_SELFTEST=1` 真实搜索 55 首、取链探测成功
  exit 0。验证后 `dpkg -r` 已卸载干净。
- AppImage：`file` 为 ELF static-pie；`--appimage-extract` 解包成功
  （254 MB，零个 0 字节库文件）；解包后 `AppRun` 在 xvfb 下存活满 15 秒；
  本体 `--appimage-extract-and-run`（免 FUSE）xvfb 存活满 25 秒。
- 图标：`scripts/gen-icon.py`（纯 Python 标准库）生成
  icon.png 512 / 32x32 / 128x128 / 128x128@2x / icon.ico / icon.icns，
  `file` 与 PIL 均可打开（ICO 含 16/32/64/128/256，ICNS 含 16–1024），
  两次运行字节一致（确定性输出）。生成的图标除 icon.png 外不进 git，
  CI 里构建前跑脚本生成。

## 踩到的两个坑（已修）

1. **中文 productName 打出的 deb 装不上**：包名由 productName 派生，
   `Package: 音核宿主示例` 被 dpkg 拒绝
   （`invalid package name ... must start with an alphanumeric character`）。
   tauri-cli 2.13.1 不支持 `bundle.linux.deb.packageName`（试过，配置校验
   报错）。解法：新增 `src-tauri/tauri.linux.conf.json`，仅 Linux 覆盖
   productName 为 `YinKernel Host Example`（包名自动转
   `yin-kernel-host-example`）；Windows/macOS 仍是中文名，窗口标题不变。
   代价：Linux 下应用显示名与 desktop 文件名是英文，产物文件名带空格。
2. **AppImage 被文件权限卡住**：本机工作区 umask 0007，AppDir 文件
   0660/目录 2770，linuxdeploy 的 appimage 插件报 148 个权限问题后
   exit 1。`umask 022` + `chmod -R a+rX` 图标/bundle 目录后打包成功。
   GitHub runner 默认 umask 正常，CI 不受影响。

## 如实标注

- Windows（nsis）/ macOS（dmg,app）只写了 workflow，未在真实机器或 CI
  上跑过；workflow YAML 已用 PyYAML 解析自查（矩阵/触发器/步骤齐全），
  未用 actionlint。macOS/Windows 产物未签名。
- AppImage 78.6 MiB 偏大（整套 webkit 库）；如需瘦身可考虑只发 deb，
  或后续研究 bundleMediaFramework 等选项，本轮未做。
- 窗口内 invoke 点击验证仍未做（同 TAURI-REPORT.md 的标注）。
- 增量打包时曾出现 `__TAURI_BUNDLE_TYPE variable not found` warning
  （updater 相关，本项目未用 updater）；最终全量构建日志无此 warning。
