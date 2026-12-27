# 音核 YinKernel

可嵌入的音乐内核 SDK：内核管音源、搜索、播放、歌单、歌词，开发者把内核接进自己的 App，只写或换前端改样子，即开即用。不是又一个播放器，是播放器底座。

典型场景：酒馆/社交类 App 想单开一个音乐模块，让用户听歌、以后和好友或 AI 一起听——接入音核即可，不用自己对接各大平台、不用写播放队列和歌词解析，前端样式还能让 AI 按约定生成新包。

## 特性

- **MusicFree 插件兼容**：QuickJS 沙箱加载现有 MusicFree 插件生态（8 个内置包垫片、Promise 桥、cookie/storage 隔离），订阅清单导入、预检、版本更新
- **洛雪取链兼容**：加载洛雪音源脚本取播放地址（事件总线、lx.request、crypto/buffer/zlib 宿主 API）
- **五平台元数据搜索**：酷我/酷狗/QQ/网易/咪咕只查元数据与歌词，产出洛雪 musicInfo 字段，播放走用户导入的插件
- **聚合搜索与自动换源**：多源并发、去重、单源失败隔离；取链失败自动试下一候选并探测音频流
- **播放队列**：顺序/循环/单曲/随机/插播，歌词同步解析（多时间戳、翻译对齐）
- **多语言绑定**：Rust crate、JS/TS 包（零运行时依赖）、C ABI（cdylib + 头文件）、Python ctypes 封装
- **前端包**：官方包为千千静听布局 + Win7 Aero 风格，桌面/移动双版，数值定版于 `frontend/default/tokens.json`；换包换样子，宿主不用改

## 快速开始

```bash
cargo run -p music-host-web   # 宿主示例：http://127.0.0.1:8765，真搜真播
cargo run -p music-cli -- "jazz piano"
cargo test
```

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
2. **暴露 API 给前端**：`/api/search`、`/api/play-url`、`/api/lyric`、`/api/sources`（Song 的 `extra` 扩展袋原样透传，插件埋的 hash/mid 不丢）
3. **放前端包**：`frontend/default` 静态托管或打包进 App；换样子只换包

详细说明见 [docs/HOST-INTEGRATION.md](docs/HOST-INTEGRATION.md)。

## 目录

| 路径 | 说明 |
|---|---|
| `crates/music-core` | 内核：统一接口、聚合搜索、队列、歌词、自动换源 |
| `crates/plugin-musicfree` | MusicFree 插件加载器（沙箱） |
| `crates/plugin-lx` | 洛雪取链加载器 |
| `crates/search-platforms` | 五平台元数据搜索层 |
| `crates/source-archive` / `source-local` | 合法源原生适配器 |
| `crates/music-core-ffi` | C ABI 绑定 |
| `packages/music-core-js` / `music-core-py` | JS/TS、Python 绑定 |
| `frontend/default` | 官方前端包 |
| `examples/host-web` / `host-tauri` / `cli` | 宿主示例 |
| `docs/reports/` | 各阶段实测报告（真实验证记录） |

示例插件（`crates/plugin-musicfree/examples/`、`crates/plugin-lx/examples/`）为本项目自写的合法源示例，对接 Archive.org 免费曲库，仅作格式演示。

## 合规声明

本项目**不内置、不分发、不推荐**任何商业音乐平台的音源或解析脚本。内置适配器只对接合法来源（本地音乐、Archive.org 等免费曲库）；平台搜索层只查公开元数据与歌词，不取播放地址。第三方插件/脚本由用户自行导入，其行为与内容由插件作者和使用者负责。请通过正规渠道获取音乐内容。

## 状态

已真实验证：宿主真搜真播、MusicFree 真实格式插件兼容、洛雪取链、自动换源、订阅导入、五平台搜索、JS/C/Python 三套绑定。一起听同步为第二版。实测记录见 `docs/reports/`。

## 许可证与赞助

MIT，见 [LICENSE](LICENSE)。全开源，靠赞助维护（赞助方式待补充）。
