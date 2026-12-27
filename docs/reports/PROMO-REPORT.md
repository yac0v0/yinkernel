# 门面推广报告（2026-12-27）

任务：README 真实截图 + 兼容矩阵 + 快速开始补全 + demo 说明。本地 commit，未 push。

## 改了哪些文件

- `README.md`：新增截图节、兼容矩阵表、快速开始（克隆/启动/添加音源）、Demo 说明；特性补多格式清单识别；接入三步补 `/api/plugins/subscribe`；状态节补未做项。合规声明原文保留。
- `docs/assets/screenshot-desktop.png`（1280×1100，487KB）、`docs/assets/screenshot-mobile.png`（390×1020 @2x，370KB）：新增真实截图。
- `docs/reports/PROMO-REPORT.md`：本报告。

## 截图怎么来的（真实页面，非 mock）

1. `cargo build -p music-host-web` 后启动宿主（127.0.0.1:8765，8 个音源：Archive.org + 五平台搜索层 + 示例 MusicFree 插件 + 示例洛雪脚本）。
2. 无头 Chromium（Playwright 缓存的 chrome）经 CDP 打开真实页面，等页面自动聚合搜索完成（实测搜到 55 首，状态行显示 tx 失败），再真实点击「网易云」平台按钮，等单平台搜索完成（搜到 10 首）后截图。桌面 1280px、移动 390px（≤640px 媒体查询切移动版 tokens）。
3. 截图内容为内核实时返回的真实元数据（Jazz Piano 等），未修图、未摆拍数据。

如实说明：尝试过拍「正在播放」状态，未成——点网易云歌曲取链失败（平台搜索层只搜不取链，示例洛雪脚本只声明 local 平台，自动换源 2 次尝试全失败）；点 Archive.org 歌曲音频流探测 401/403（该批条目受限，HOST-INTEGRATION 已记录此边界）。所以截图是真实搜索列表状态，README 图注已写明平台歌曲播放需用户导入插件。播放状态截图要等有可播合法源条目或用户插件时再补。

## 兼容矩阵

与 `docs/SOURCE-FORMATS.md` 一致，维度：清单解析/订阅导入、插件运行、取链。覆盖 MusicFree、洛雪 LX、Baka V1/V2、Ceru v1、Ceru v2/v3、MyGO、YesPlayMusic 3.x、Listen1、Alger、SPlayer、Subsonic/Navidrome、Jellyfin/Emby、WebDAV、Archive.org/本地目录。未做项如实标注 ❌/🔜（Baka V2、Ceru v2/v3、MyGO、YesPlayMusic 运行契约未适配；Subsonic/Jellyfin/WebDAV 原生适配器规划未做；MusicFree webdav 包占位）。

## 快速开始验证（全部实跑，2026-12-27）

- `git ls-remote https://github.com/ya-chang/yinkernel.git HEAD`：通，远程 HEAD 5e2cec7（克隆命令地址真实）。
- `cargo run -p music-host-web`：启动成功，http://127.0.0.1:8765 返回 HTTP 200，日志显示 8 个音源。
- `cargo run -p music-cli -- "jazz piano"`：聚合搜索返回 10 条真实结果。
- `cargo test`：42 passed / 0 failed / 5 ignored。
- 添加音源 API：本地清单（指向仓库自带示例插件 archive-plugin.js）POST `/api/plugins/subscribe` → `ok:true, format:"music-free", platform:"Archive.org (plugin)"`，`/api/plugins` 能查到已装记录。README 里的 curl 示例把 URL 换成用户自己的清单即可（本地路径与 http(s) 都支持）。
- 搜索实测：聚合搜到 55 首；单平台 wy/kw/mg 有结果，kg 空结果无报错，tx 接口 HTTP 500（本次网络环境下持续失败，状态行如实显示「tx 失败」，与五平台复验全通的历史记录不同，属接口/网络波动，未在 README 写死）。

## Demo 说明

README 新增 Demo 节：功能（聚合搜索+平台筛选、点歌自动换源播放、歌词滚动、进度/音量/四种模式、桌面移动双版）与添加音源方式（订阅导入 API）。如实标注：官方前端包目前没有添加音源面板，面板需宿主侧按 API 接；demo 不内置第三方音源，合规声明保留。注：在线 demo Space（yin-he-ke-yong-qian-duan-demo）的公开链接不在仓库里，README 未放链接，用户如有链接可补。

## 待用户手动项

1. **GitHub topics**：连接器设不了，请在仓库网页端手动加：`music`、`sdk`、`rust`、`musicfree`、`lx-music`。
2. 本次 commit 只在本地，未 push；push 由用户决定（本地还压着之前的兼容性 commit d2fe755 一并未推）。
3. 可选：补 demo Space 公开链接到 README；有可播音源时补一张播放状态截图。
