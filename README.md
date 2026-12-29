# 音核 YinKernel — 可嵌入的音乐内核 SDK（MusicFree / 洛雪兼容 · Rust）

**简体中文** · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-blue.svg)](#快速开始)
[![MusicFree 兼容](https://img.shields.io/badge/MusicFree-兼容-purple.svg)](docs/SOURCE-FORMATS.md)
[![洛雪兼容](https://img.shields.io/badge/洛雪%20LX-兼容-teal.svg)](docs/SOURCE-FORMATS.md)

**音核 YinKernel 是一个可嵌入的音乐内核 SDK**：Rust 内核管音源、聚合搜索、播放队列、歌单导入、歌词与自动换源，兼容 MusicFree 插件、洛雪（LX Music）音源脚本、Baka、Ceru、MyGO 等多生态格式；开发者把内核接进自己的 App，只写或换前端改样子，即开即用。不是又一个播放器，是播放器底座。

典型场景：酒馆/社交类 App 想单开一个音乐模块，让用户听歌、以后和好友或 AI 一起听——接入音核即可，不用自己对接各大平台、不用写播放队列和歌词解析，前端样式还能让 AI 按约定生成新包。

## 截图

官方前端包（千千静听布局 + Win7 Aero 风格）跑在宿主示例上的真实页面，搜索结果为内核实时聚合返回（桌面 1280px / 移动 390px，2026-12-27 实拍）：

| 桌面版 | 移动版 |
|---|---|
| ![桌面版](docs/assets/screenshot-desktop.svg) | ![移动版](docs/assets/screenshot-mobile.svg) |

截图里平台行是内核自有搜索层（网易云/QQ音乐/酷狗/酷我/咪咕只查元数据与歌词）加 Archive.org 合法源。平台歌曲的播放地址由用户导入的插件解析，内核不内置任何第三方音源（见合规声明）。

## 特性总览

| 能力 | 说明 |
|---|---|
| 🎵 聚合搜索 | 五平台元数据 + 插件源并发搜索、去重、失败隔离 |
| 🔌 多生态兼容 | MusicFree / 洛雪 / Baka / Ceru / MyGO 插件与订阅清单自动识别 |
| 🔁 自动换源 | 取链失败自动试下一候选并探测音频流 |
| 📋 歌单导入 | 网易云/QQ/酷狗/酷我公开歌单链接导入、本地文件往返 |
| 🎤 同步歌词 | 多时间戳、翻译对齐、滚动高亮 |
| 🧩 多语言绑定 | Rust / JS-TS / C ABI / Python |
| 🤖 统一音乐 MCP | 一个 MCP 入口聚合五平台搜索/歌词/歌单导入，AI 与开发者只接一个（见 docs/MCP-INTEGRATION.md） |
| 🎨 前端包 | 千千静听布局 Win7 Aero 风格，桌面/移动双版，换包换样子 |
| 🔒 合规边界 | 不内置、不分发第三方音源，插件由用户导入、沙箱运行 |

## 特性细节

- **MusicFree 插件兼容**：QuickJS 沙箱加载现有 MusicFree 插件生态（8 个内置包垫片、Promise 桥、cookie/storage 隔离），订阅清单导入、预检、版本更新
- **洛雪取链兼容**：加载洛雪音源脚本取播放地址（事件总线、lx.request、crypto/buffer/zlib 宿主 API）
- **多格式清单识别**：MusicFree / 洛雪 / Baka / Ceru / MyGO 等生态的订阅清单与插件代码自动识别格式，支持的直接装、不支持的明确报生态名，不静默失败（见兼容矩阵）
- **五平台元数据搜索**：酷我/酷狗/QQ/网易/咪咕只查元数据与歌词，产出洛雪 musicInfo 字段，播放走用户导入的插件
- **歌单导入**：网易云/QQ音乐/酷狗/酷我/咪咕公开歌单分享链接（含分享文案、短链）/纯 ID 导入，只查公开元数据，曲目带 musicInfo 供插件取链；MusicFree 插件 `importPlaylist`/`importMusicSheet` 接入；本地歌单文件 JSON 导入导出往返一致
- **聚合搜索与自动换源**：多源并发、去重、单源失败隔离；取链失败自动试下一候选并探测音频流
- **播放队列**：顺序/循环/单曲/随机/插播，歌词同步解析（多时间戳、翻译对齐）
- **多语言绑定**：Rust crate、JS/TS 包（零运行时依赖）、C ABI（cdylib + 头文件）、Python ctypes 封装
- **前端包**：官方包为千千静听布局 + Win7 Aero 风格，桌面/移动双版，数值定版于 `frontend/default/tokens.json`；换包换样子，宿主不用改

## 兼容矩阵

用户手里有什么格式的音源链接，贴进来就该能识别。状态与 [docs/SOURCE-FORMATS.md](docs/SOURCE-FORMATS.md) 一致，未做的如实标注：

| 生态 | 清单解析/订阅导入 | 插件运行 | 取链 | 说明 |
|---|---|---|---|---|
| MusicFree | ✅ 解析+导入+预检+更新检查 | ✅ QuickJS 沙箱全功能 | ✅ getMediaSource | 主通道；webdav 内置包为占位 |
| 洛雪 LX | ✅ 清单解析 | ✅ 取链加载器（plugin-lx） | ✅ 只取链 | 不搜索，搜索靠内核五平台搜索层产出 musicInfo |
| Baka V1（旧） | ✅ 解析 | ⚠️ 与 MusicFree 同族，识别后按 MusicFree 试装 | ⚠️ 随试装结果 | 上游已归档 |
| Baka V2 Provider | ✅ 解析（baka-list/catalog） | ✅ 包装运行 | ✅ search/media.resolve/lyrics.get | capabilities 声明式契约；resolver 绑定等未接 |
| Ceru/澜音 v1 | ✅ 解析 | ✅ 自动包装为仅取链源 | ✅ musicUrl 契约 | 含 getLyric 包装 |
| Ceru v2/v3 | ✅ 解析（ceru-sub/ceru-list，含 manifestVersion） | ✅ 包装运行 | ✅ tracks.search/resolve/lyrics | definePlugin/ctx.providers；页面/账号等未接 |
| MyGO Music | ✅ 协议链接+plugin.json 解析 | ✅ 包装运行 | ✅ search/stream/lyrics | 文件夹形态，fetch 白名单执法；remote/spawn 未接 |
| YesPlayMusic 3.x 插件 | ⚠️ GitHub 仓库/zip 形态识别 | ❌ 未适配 | ❌ | plugin.json+JS，QuickJS |
| Listen1 | — 无插件生态 | — | — | 平台 provider 内置在应用里，无第三方格式可兼容 |
| AlgerMusicPlayer | — 无自有格式 | — | — | 内置网易云+LX 脚本导入，兼容 LX 即覆盖 |
| SPlayer | — 无插件格式 | — | — | 网易云 API+Subsonic，靠 Subsonic 覆盖 |
| Subsonic/Navidrome | 原生协议 | 🔜 规划原生适配器，未做 | 🔜 | 合法自建曲库，一套协议吃 Navidrome/Gonic/Airsonic/Ampache |
| Jellyfin/Emby | 原生协议 | 🔜 规划原生适配器，未做 | 🔜 | 合法自建曲库 |
| WebDAV | 原生协议 | 🔜 规划原生适配器，未做 | 🔜 | 合法自建曲库；MusicFree 的 webdav 包也等这层 |
| Archive.org / 本地目录 | 内置原生适配器 | ✅ | ✅ | 合法源，开箱可搜可播 |

## 快速开始

需要 Rust 工具链（`cargo`）。以下命令均已实跑验证（2026-12-27）。

```bash
# 1. 克隆
git clone https://github.com/yac0v0/yinkernel.git
cd yinkernel

# 2. 启动宿主示例（内核 + 官方前端包），浏览器打开 http://127.0.0.1:8765
cargo run -p music-host-web

# 或者只在终端聚合搜索
cargo run -p music-cli -- "jazz piano"

# 跑测试
cargo test
```

宿主启动后自带 8 个音源：Archive.org 原生源、五平台元数据搜索层、示例 MusicFree 插件、示例洛雪取链脚本（后两者都是本项目自写的 Archive.org 合法源示例，仅作格式演示）。页面打开即自动聚合搜索，点平台按钮按平台筛选，点歌曲播放（取链失败自动换源并探测音频流）。

指定端口 / 换前端包 / 关平台搜索层：

```bash
cargo run -p music-host-web -- 9000
MUSIC_FRONTEND_DIR=/path/to/my-frontend cargo run -p music-host-web
MUSIC_PLATFORM_SEARCH=0 cargo run -p music-host-web
```

### 添加音源

内核不内置第三方音源，音源由用户自己导入。宿主示例提供订阅导入 API：把 MusicFree 等生态的订阅清单 URL 发过去，内核自动识别格式、逐个预检安装，装好的插件立即进音源列表：

```bash
# 导入订阅清单（换成你自己的清单 URL；也支持本地清单文件路径）
curl -X POST http://127.0.0.1:8765/api/plugins/subscribe \
  -H 'Content-Type: application/json' \
  -d '{"name":"我的订阅","url":"https://example.com/plugins.json"}'

# 查看已装插件 / 检查更新
curl http://127.0.0.1:8765/api/plugins
curl -X POST http://127.0.0.1:8765/api/plugins/check-updates
```

返回的 `outcomes` 逐条给出每个插件的识别格式（`format`）、是否装上（`ok`）和失败原因；不支持运行的格式会明确报错，不会拿错加载器硬跑；Baka V2、Ceru v2/v3、MyGO 已按运行契约包装安装。订阅持久化：启动宿主时设 `MUSIC_SUBSCRIPTIONS_FILE=/path/to/state.json`，重启后已装插件自动组装回来。

洛雪脚本是仅取链型：内核搜索层产出的 `musicInfo` 直接喂给脚本取播放地址，宿主组装方式见 `examples/host-web/src/main.rs`。

## Demo 说明

上面快速开始启动的就是可用 demo：宿主示例 + 官方前端包，真搜真播。功能：

- 聚合搜索（全部音源并发，单源失败隔离并在状态行如实显示）与五平台筛选
- 点歌播放：取链失败自动换源 + 音频流探测，状态行显示换源结果
- 同步歌词滚动高亮、封面、进度拖动、音量、顺序/循环/单曲/随机四种播放模式
- 歌单导入：粘贴分享链接/ID 导入公开歌单，曲目点播走取链/自动换源；本地歌单文件导入/导出
- 桌面/移动双版布局（≤640px 自动切移动版数值，定版于 `frontend/default/tokens.json`）

添加音源方式见上一节的订阅导入 API（官方前端包目前没有添加音源面板，面板在宿主侧按 API 自行接；这是如实状态，不是隐藏功能）。Demo 不内置任何第三方音源：开箱能播的是 Archive.org 等合法源，平台歌曲要播需用户导入自己的插件/脚本，见合规声明。

## 架构

```
宿主 App（酒馆/社交/任意）
  └─ 前端包（网页，换包换样子，AI 可改样式）
       └─ JS SDK / HTTP API / Tauri command / C ABI
            └─ Rust 内核 music-core
                 ├─ 聚合搜索 / 播放队列 / 歌词 / 自动换源
                 └─ 统一音源接口 Source
                      ├─ 五平台元数据搜索（只搜不取链）
                      ├─ 原生适配器：Archive.org、本地目录（合法源）
                      ├─ MusicFree 插件（QuickJS 沙箱，用户导入）
                      └─ 洛雪音源脚本（仅取链，用户导入）
```

## 接入三步

1. **嵌入内核**：Rust 宿主直接依赖 `music-core` crate（Tauri 见 `examples/host-tauri`，Web 服务见 `examples/host-web`），按需组装音源适配器与用户导入的插件
2. **暴露 API 给前端**：`/api/search`、`/api/play-url`、`/api/lyric`、`/api/sources`、`/api/plugins/subscribe`、`/api/playlist/import`（歌单链接/ID 导入）、`/api/playlist/import-file`、`/api/playlist/export`（Song 的 `extra` 扩展袋原样透传，插件埋的 hash/mid 不丢）
3. **放前端包**：`frontend/default` 静态托管或打包进 App；换样子只换包

详细说明见 [docs/HOST-INTEGRATION.md](docs/HOST-INTEGRATION.md)。

## 目录

| 路径 | 说明 |
|---|---|
| `crates/music-core` | 内核：统一接口、聚合搜索、队列、歌词、自动换源 |
| `crates/plugin-musicfree` | MusicFree 插件加载器（沙箱）+ 多格式清单识别/订阅导入 |
| `crates/plugin-lx` | 洛雪取链加载器 |
| `crates/search-platforms` | 五平台元数据搜索层 |
| `crates/mcp-server` | 统一音乐 MCP 接入层（yinkernel-mcp，stdio） |
| `crates/source-archive` / `source-local` | 合法源原生适配器 |
| `crates/music-core-ffi` | C ABI 绑定 |
| `packages/music-core-js` / `music-core-py` | JS/TS、Python 绑定 |
| `frontend/default` | 官方前端包 |
| `examples/host-web` / `host-tauri` / `cli` | 宿主示例 |
| `docs/SOURCE-FORMATS.md` | 音源格式兼容矩阵与各格式细节 |
| `docs/reports/` | 各阶段实测报告（真实验证记录） |

示例插件（`crates/plugin-musicfree/examples/`、`crates/plugin-lx/examples/`）为本项目自写的合法源示例，对接 Archive.org 免费曲库，仅作格式演示。

## 合规声明

本项目**不内置、不分发、不推荐**任何商业音乐平台的音源或解析脚本。内置适配器只对接合法来源（本地音乐、Archive.org 等免费曲库）；平台搜索层只查公开元数据、歌词与公开歌单曲目列表，不取播放地址。第三方插件/脚本由用户自行导入，其行为与内容由插件作者和使用者负责。请通过正规渠道获取音乐内容。

## 状态

已真实验证：宿主真搜真播、MusicFree 真实格式插件兼容、洛雪取链、自动换源、订阅导入、多格式清单解析（MusicFree/Baka/Ceru/MyGO）、Ceru v1 包装运行、Baka V2 / Ceru v2/v3 / MyGO 运行契约（自写插件真搜真取链）、五平台搜索、歌单导入（网易/QQ/酷狗/酷我/咪咕真实公开歌单导入+本地文件往返+插件 importPlaylist）、JS/C/Python 三套绑定。未做：YesPlayMusic 运行契约、Subsonic/Jellyfin/WebDAV 原生适配器（见兼容矩阵）；一起听同步为第二版。实测记录见 `docs/reports/`。

## 许可证与赞助

MIT，见 [LICENSE](LICENSE)。全开源，靠赞助维护（赞助方式待补充）。
