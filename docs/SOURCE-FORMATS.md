# 音源格式兼容矩阵

音核主打兼容性：用户手里有什么格式的音源链接，贴进来就该能识别。
本文是各生态格式的调研结论（2026-12-27，公开文档/仓库/清单只读调研，
未下载运行第三方音源，未内置任何音源）与内核支持状态。

## 支持状态总表

| 生态 | 清单/订阅 | 插件运行 | 说明 |
|---|---|---|---|
| MusicFree | ✅ 解析+导入 | ✅ QuickJS 沙箱全功能 | 主通道 |
| 洛雪 LX | ✅ 清单解析 | ✅ 取链加载器（plugin-lx） | 只取链，搜索靠内核搜索层 |
| Baka V1（旧） | ✅ 解析 | ⚠️ 旧 Baka/MusicFree 同族，识别后按 MusicFree 试装 | 上游已归档 |
| Baka V2 Provider | ✅ 解析（baka-list/catalog） | ✅ 包装运行（search/media.resolve/lyrics.get/collections） | capabilities 声明式，见下；resolver 绑定/media.video/license/auth 等未接 |
| Ceru/澜音 v1 | ✅ 解析 | ✅ 自动包装为仅取链源 | musicUrl 契约 |
| Ceru v2/v3 | ✅ 解析（ceru-sub/ceru-list，含 manifestVersion） | ✅ 包装运行（tracks.search/resolve/lyrics、playlists） | definePlugin/ctx.providers；页面/账号/socket/server 等未接，明确报错 |
| MyGO Music | ✅ 协议链接+plugin.json 解析 | ✅ 包装运行（search/stream/lyrics/playlist，fetch 白名单） | 文件夹形态；remote/spawn/网页登录/TS 入口未接，明确报错 |
| YesPlayMusic 3.x 插件 | ⚠️ GitHub 仓库/zip 形态识别 | ❌ 未适配 | plugin.json+JS，QuickJS |
| Listen1 | — 无插件生态 | — | 平台 provider 内置在应用里，无第三方格式 |
| AlgerMusicPlayer | — | — | 内置网易云+LX 脚本导入，无自有格式 |
| SPlayer | — | — | 网易云 API+Subsonic，无插件格式 |
| Subsonic/Navidrome | 原生协议 | 🔜 规划原生适配器 | 合法自建曲库 |
| Jellyfin/Emby | 原生协议 | 🔜 规划原生适配器 | 合法自建曲库 |
| WebDAV | 原生协议 | 🔜 规划原生适配器 | 合法自建曲库 |

## 各格式细节

### MusicFree
- 清单：`{desc?, plugins:[{name,url,version}]}`，url 是 .js 直链（常经 gh 代理）。
  镜像站同仓库多份清单（plugins.json / plugins-cdn.json / plugins-proxy-XX.json）
  只是 url 前缀不同，结构一致。
- 插件：单文件 CommonJS，`module.exports = {platform, version, author, srcUrl,
  supportedSearchType, search, getMediaSource, getLyric, getPlaylistInfo, ...}`。
- 宿主 API：require 内置包（axios/cheerio/crypto-js/dayjs/big-integer/qs/he/webdav
  + musicfree/storage）、env、fetch/XHR、Buffer/URL。内核已垫齐（webdav 为占位）。
- 缺口：webdav 包未实现；个别插件深用 axios/Buffer 边角语义未覆盖。

### 洛雪 LX
- 脚本：单 JS 文件，头部元数据注释，事件总线 inited/request/updateAlert，
  只取链不搜索；平台 kw/kg/tx/wy/mg/local（改版有 qs 汽水），音质四档。
- 清单：lx-list.json 同 MusicFree 形态 `{name, plugins:[{name,url,version}]}`。
- 宿主 API：lx.request、utils.crypto/buffer/zlib。内核 plugin-lx 已实现。
- 缺口：lx.request 取消为 no-op；Buffer 子集；musicInfo 字段靠内核搜索层对齐。

### BakaMusic
- V2 清单：baka-list*.json `{plugins:[{id(org.xxx),name,author,version,url}]}`；
  baka-catalog.json 另带 file/sourceId/capabilities/supportedQualities/category。
  订阅服务形态 `/api/v2/subscription.json?source=&key=`（V1 为
  `/api/subscription.json?format=.json`），清单结构同族。
- V2 插件：Provider 声明 capabilities（search/collections.*/discovery.*/
  media.resolve 等），Rust QuickJS 隔离进程运行，无 Node/npm 全局，
  播放 resolver 与 provider 分离可绑定。契约细节在 baka-plugin-dev 仓库，
  内核已包装运行（contracts.rs）：严格校验首行标记/manifest/capabilities 与
  handler 对应关系，sdk.http/bytes/text/crypto/storage/settings/log/limits 垫齐；
  resolver 绑定、media.video/license、auth/recognition、sdk.session、
  x25519/hkdf/chacha20-poly1305、gb18030 解码未接，调用明确报错。
- V1 旧插件与 MusicFree 同族且已被上游退役；LX 脚本在 Baka 内可直接导入。

### CeruMusic 澜音
- 清单：ceru-sub-v2-*.json / ceru-list.json
  `{desc,count,plugins:[{name,version,file,id(ceru.xxx),category,qualities,topQuality}]}`，
  **file 相对 ceru-plugins/ 目录**（不是清单目录，实测）；v3 清单
  ceru-list-v3.json 带 manifestVersion:3，file 为 `v3/xxx.ceru.js`。
  社区投稿形态：plugin.json + plugin.js，或 download+sha256。
- v1 插件：头部注释元信息，`module.exports={pluginInfo,sources,musicUrl,getPic?,getLyric?}`，
  musicUrl(source, musicInfo, quality) 只取链，宿主全局 cerumusic.request；
  同时兼容 LX 事件格式。内核已自动包装为仅取链源运行。
- v2/v3 插件：单文件 plugin.js 内嵌静态 manifest（manifestVersion 2/3），
  definePlugin + ctx.providers.register，tracks.search/resolve/lyrics 分组契约，
  ResolveResult 结构化返回，权限声明。内核已包装运行：exports.manifest/activate
  单文件形态与 definePlugin 源码形态、v2 顶层方法与 v3 tracks 分组、
  ctx.http.create/request+权限 key 校验、storage/config/log/playback.failure；
  页面 Surface、账号、socket、server、wasm、library、AI 工具调用未接（注册保留不调用或明确报错）。

### MyGO Music
- 安装协议：`mygo-music://install-plugin?repo=owner/repo`（开发版 mygo-music-dev://）。
- 插件：GitHub 仓库根目录 plugin.json + index.js（或 .ts）文件夹形态，
  plugin.json 字段 id/name/version/main/permissions{network:[host...],process}/
  minAppVersion/navigation；发布取 Release zip 或源码；topic mygo-music-plugin 上架。
- 运行时：ESM 导出函数（search/stream/home/lyrics 等），参数对象进、值/Promise 出，
  host 全局提供存储/设置/登录/加密，fetch 受 permissions.network 白名单限制。
- 内核已支持协议解析+plugin.json 拉取解析与运行契约包装：ESM 导出函数转收集、
  host.storage/setting/t/language/crypto、fetch 按 permissions.network 白名单执法；
  remote 播放、host.spawn/webSignIn/waitForRedirect/openURL、TS 入口未接，明确报错。

### YesPlayMusic 3.x
- 插件：plugin.json + 一段 JS，导出函数对应功能，QuickJS 沙箱独立线程，
  清单声明可访问站点，本机程序需单独放行；GitHub 仓库地址或 zip 链接安装，
  topic yesplaymusic-plugin。官方插件覆盖 Jellyfin/Emby/Plex/Subsonic/WebDAV。
- 与 MyGO 形态相近（文件夹+plugin.json+导出函数），适配时可共用一层。

### Listen1 / Alger / SPlayer
- 都没有第三方音源插件格式：Listen1 平台 provider 写死在应用内；
  Alger 内置网易云 API + 导入 LX 脚本 + 自定义 API 源配置；
  SPlayer 网易云 API + Subsonic。兼容它们等于兼容 LX/Subsonic，已覆盖。

### 合法自建曲库协议（原生适配器规划）
- Subsonic API（Navidrome/Gonic/Airsonic/Ampache）：REST，search3/stream/getCoverArt/
  getLyrics，token+salt 鉴权。优先级最高，一套协议吃四家服务器。
- Jellyfin/Emby：REST，Items 搜索 + Audio stream，API key/用户 token。
- WebDAV：PROPFIND 列目录 + GET 播放，Basic/Digest 鉴权；MusicFree 插件的
  webdav 包占位也等这层。

## 内核识别逻辑（crates/plugin-musicfree/src/manifest.rs）

- 清单自动识别：file 相对名/ceru. id/qualities → Ceru；baka 标记/反域名 id → Baka；
  plugins+url → MusicFree；data/list/items+download/sha256 → 通用。
- 插件代码识别：lx 事件总线 → LX；definePlugin/ctx.providers → Ceru v2+；
  pluginInfo+musicUrl → Ceru v1；bakamusic/capabilities+provider → Baka V2；
  ESM export search+host → MyGO；module.exports+platform → MusicFree。
- 不支持的格式明确报生态名，不静默失败、不拿错加载器硬跑。
