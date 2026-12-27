# 掘金版

## 标题

用 Rust 写了一个可嵌入的音乐内核 SDK：兼容 MusicFree / 洛雪 / Baka / Ceru / MyGO 五种音源插件格式

## 正文

### 背景：播放器不难，音源兼容才难

我想在自己的 App（酒馆/社交类）里加一个音乐模块。动手后发现，播放队列、歌词同步这些都是常规活，真正的坑在音源：国内几个音乐插件生态各有一套格式——MusicFree 是 CommonJS 插件 + 订阅清单，洛雪 LX 是事件总线取链脚本，Baka V2 是 capabilities 声明式 Provider，Ceru/澜音有 v1 的 musicUrl 契约和 v2/v3 的 definePlugin，MyGO 是 plugin.json + ESM 导出函数的文件夹形态。用户手里有什么格式的链接，贴进来就该能识别，这是我给自己定的目标。

于是把这层抽成一个独立内核：**音核 YinKernel**，Rust 实现，多语言绑定（JS/TS、C ABI、Python），开发者嵌入自己的 App 只写/换前端。官方前端包是千千静听布局 + Win7 Aero 风格，桌面/移动双版。

仓库：https://github.com/ya-chang/yinkernel （MIT）

### 架构

```
宿主 App（酒馆/社交/任意）
  └─ 前端包（网页，换包换样子）
       └─ JS SDK / HTTP API / Tauri command / C ABI
            └─ Rust 内核 music-core
                 ├─ 聚合搜索 / 播放队列 / 歌词 / 自动换源
                 └─ 统一音源接口 Source
                      ├─ 五平台元数据搜索（只搜不取链）
                      ├─ 原生适配器：Archive.org、本地目录（合法源）
                      ├─ MusicFree 插件（QuickJS 沙箱，用户导入）
                      └─ 洛雪音源脚本（仅取链，用户导入）
```

几个关键设计决定：

**1. 统一 Source 接口 + 格式识别层。** 所有生态最终都被包装成同一个 Source 接口（search / 取链 / 歌词）。清单和插件代码进来先识别格式：file 相对名、`ceru.` id、qualities 判 Ceru；baka 标记/反域名 id 判 Baka；`plugins+url` 判 MusicFree；代码侧看 lx 事件总线、definePlugin、pluginInfo+musicUrl、capabilities+provider、ESM export search+host 等特征。不支持的格式明确报生态名，不拿错加载器硬跑、不静默失败——这条在实测里救过很多次命，报错信息能直接告诉用户"这是 YesPlayMusic 插件，还没适配"。

**2. 插件跑在 QuickJS 沙箱里。** MusicFree 插件需要 require 内置包（axios/cheerio/crypto-js/dayjs/qs/he 等 8 个垫片）、Promise 桥、cookie/storage 隔离；洛雪脚本需要事件总线（inited/request/updateAlert）、lx.request、crypto/buffer/zlib 宿主 API。沙箱无 require/process/fs，内存上限 32MB。Baka V2、Ceru v2/v3、MyGO 则按各自运行契约包装：严格校验 manifest/capabilities 与 handler 对应关系，MyGO 的 fetch 按 plugin.json 里 permissions.network 白名单执法，没接的能力（remote 播放、spawn、页面/账号等）调用时明确报错。

**3. 搜索和取链分离。** 洛雪脚本只取链不搜索，所以内核自带五平台元数据搜索层：网易云/QQ音乐/酷狗/酷我/咪咕只查公开元数据与歌词，产出洛雪 musicInfo 字段（id/hash/mid 等），直接喂给用户导入的取链脚本。这条分界也是合规分界（见下）。

**4. 自动换源带音频流探测。** 取链拿到 URL 不算成功，还要 Range 请求探测音频流（401/403/404/超时算失败），失败自动试下一候选，全部失败时错误信息列明每次尝试。聚合搜索多源并发、标题+歌手归一化去重、单源失败隔离并在状态行如实显示。

### 合规边界

先说清：**内核不内置、不分发、不推荐任何商业平台的音源或解析脚本。** 内置适配器只对接合法来源（本地音乐、Archive.org 免费曲库）；平台搜索层只查公开元数据、歌词和公开歌单曲目列表，不取播放地址。第三方插件/脚本由用户自行导入，其行为由插件作者和使用者负责。

### 已验证 / 未做

已真实验证（记录在仓库 `docs/reports/`，非 mock）：宿主真搜真播、MusicFree 真实格式插件兼容、洛雪取链、自动换源、订阅导入、多格式清单解析、Ceru v1 包装运行、Baka V2 / Ceru v2/v3 / MyGO 运行契约（自写插件真搜真取链）、五平台搜索、歌单导入（网易/QQ/酷狗/酷我真实公开歌单 + 本地 JSON 往返 + 插件 importPlaylist）、JS/C/Python 三套绑定、Tauri 宿主真编译（Linux release 二进制 9.6MB，opt-level=s + LTO + strip；Windows/macOS 包靠 CI）。

未做，如实列：一起听同步（第二版）、咪咕歌单导入（公开接口实测不可用，明确报错）、YesPlayMusic 运行契约、Subsonic/Jellyfin/WebDAV 原生适配器（规划中）、MusicFree 的 webdav 内置包为占位、官方前端包尚无添加音源面板（走宿主订阅导入 API）。

### 快速开始

需要 Rust 工具链，以下命令实跑验证过：

```bash
git clone https://github.com/ya-chang/yinkernel.git
cd yinkernel

# 启动宿主示例（内核 + 官方前端包），浏览器打开 http://127.0.0.1:8765
cargo run -p music-host-web

# 或者只在终端聚合搜索
cargo run -p music-cli -- "jazz piano"

# 跑测试
cargo test
```

导入自己的订阅清单（换成你自己的清单 URL）：

```bash
curl -X POST http://127.0.0.1:8765/api/plugins/subscribe \
  -H 'Content-Type: application/json' \
  -d '{"name":"我的订阅","url":"https://example.com/plugins.json"}'
```

返回的 outcomes 逐条给出每个插件的识别格式、是否装上和失败原因。

MIT 全开源，靠赞助维护。如果你也在做需要音乐模块的 App，或者手里有识别不了的音源格式，欢迎来仓库提 issue：https://github.com/ya-chang/yinkernel
