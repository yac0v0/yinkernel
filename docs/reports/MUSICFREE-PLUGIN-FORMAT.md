# MusicFree 插件格式与分发研究（音乐内核兼容层设计输入）

日期：2026-12-26。只读研究，未下载运行任何插件，未复制插件代码。
来源：MusicFree 官方文档 musicfree.catcat.work（插件协议/运行时/内置包）、
hebijunge 订阅站与仓库、imwzh 音源页、订阅清单格式公开说明。

## 结论先行

MusicFree 插件是全功能音源：搜索、取链、歌词、歌单、排行榜、导入都由插件实现，
宿主只管播放与 UI。这正是内核主通道要兼容的形态。
插件是单个 CommonJS JS 文件，`module.exports` 导出属性 + 异步方法。
宿主必须提供：`require`（8 个内置 npm 包 + storage）、`env`、fetch/XHR、
Buffer/URL 等 Web API、每插件独立 cookie 与 axios 实例。
Rust+QuickJS 可行，最大工作量是把 8 个内置包（尤其 cheerio、axios、crypto-js）
以兼容语义塞进沙箱，并复刻 cookie/重定向/超时细节。

## 1. 插件格式

### 元信息（属性）

| 字段 | 必填 | 说明 |
|---|---|---|
| `platform` | 是 | 插件名兼唯一标识，同名视为同一插件；保留名「本地」不可用 |
| `author` | 否 | 展示用 |
| `version` | 否 | semver，缺省 0.0.0，更新比较依据 |
| `srcUrl` | 否 | 插件 JS 直链，更新时拉取比较 version（>= 则替换） |
| `supportedSearchType` | 否 | `music/album/artist/playlist/lyric` 子集；缺省视为全支持；旧别名 `sheet`=playlist 需兼容 |
| `userVariables` | 否 | `[{key, name?, hint?}]`，用户在设置里填（如 cookie），运行时 `env.getUserVariables()` 读 |
| `hints` | 否 | importMusicItem/importPlaylist 的提示文案数组 |
| `appVersion`/`primaryKey`/`cacheControl` | 已弃用 | 新版忽略，兼容层可只读不处理 |

### 方法（全部可选，async，缺失则对应功能隐藏/不可用）

- `search(query, page, type)` → `{isEnd, data[]}`，page 从 1 起；type 五种
- `getMediaSource(mediaItem, quality)` → `{url, headers?, userAgent?, maxAge?, quality?, size?, loudness?, peak?}` 或 null；quality 四档 `low/standard/high/super`；返回 null/抛错时宿主按设置换档重试
- `getLyric(musicItem)` → `{rawLrc?, translation?, romanization?, lines?}`；lines 为结构化逐字歌词（需 env.capabilities.structuredLyric），建议同时给 rawLrc 兜底
- `getMusicInfo(musicItem)` → Partial 补全
- `getAlbumInfo(albumItem, page)` / `getPlaylistInfo(playlistItem, page)` → `{isEnd, musicList, ...}`
- `getArtistWorks(artistItem, page, type)` → `{isEnd, data}`
- `getTopLists()` / `getTopListDetail(topListItem, page)` 排行榜
- `getRecommendPlaylistTags()` / `getRecommendPlaylistsByTag(tag, page)` 推荐歌单
- `getMusicComments(musicItem, page)` 评论
- `importMusicItem(urlLike)` / `importPlaylist(urlLike)` 链接导入（旧名 importMusicSheet 需回退识别）

最小可播插件只需 `platform` + `search` + `getMediaSource`，加 `getLyric` 显示歌词。

### 媒体项模型

- 基类：`{platform, id}`，两者构成主键；宿主自动把 platform 注入返回项，插件写的值被忽略
- 歌曲 IMusicItem：`id, title, artist, album?, artwork?, duration?(秒), url?, source?/qualities?（各音质预置地址）`
- 专辑/歌手/歌单同理：id + title/name + artwork 等
- **扩展字段**：任意可 JSON 序列化字段原样保存并传回后续方法——插件靠这个在 search 时埋 hash/mid 给 getMediaSource 用。内核的 Song 模型必须保留一个不透明 extra 袋子，不能只留标准字段。

## 2. 宿主须提供的 API

新运行时（官方文档，安卓/桌面待发布版；旧版语义略有差异）：
- 模块：`require`、`module`、`exports` 直接可用（不在 globalThis 上）；严格模式 CommonJS；方法必须在加载结束前定义完，后加的不识别
- `env`：`getUserVariables()`/`userVariables`、`os`、`appVersion`、`lang`、`capabilities`（目前仅 structuredLyric）；`process.env` 指向 env，`process.platform` 可用
- 网络：`fetch/Headers/Request/Response`、异步 `XMLHttpRequest`、AbortController、FormData；仅 http/https，不走 HTTP 缓存；默认 UA `MusicFree/<版本>`、gzip，可覆盖
- 数据/编码：`URL/URLSearchParams/Buffer/Blob/File/FileReader/TextEncoder/TextDecoder/atob/btoa/structuredClone`、Stream 家族、Event 家族
- 定时器：setTimeout/setInterval/setImmediate/requestAnimationFrame 等
- 其他：`crypto.getRandomValues`、`performance.now`、`navigator.product`、`console`
- 没有：DOM、global、WebSocket、alert、Node/Electron API、原生模块

### 内置 npm 包（require 直接拿，版本两端统一）

crypto-js 4.2.0、axios 1.21.1、cheerio 1.0.0-rc.12、dayjs 1.11.21、
big-integer 1.6.52、qs 6.15.3、he 1.2.0、webdav 5.10.0；
另有 `musicfree/storage`（别名 `@musicfree/storage`）持久存储，
`@react-native-cookies/cookies` 仅兼容引入不读写 cookie。其他模块名抛错；
插件自带依赖须 webpack 打进单文件，纯 JS 才行。

### 关键语义细节

- 每插件独立 axios 实例，默认超时 **2 秒**（旧版桌面 15 秒）；跟随重定向最多 20 次；最终地址在 `res.request.responseURL`/`res.request.res.responseUrl`
- **每插件独立 cookie 存储**，实例重建保留；重启后只保留未过期带过期时间的 cookie
- 插件实例可能被重建（更新/卡死/内存不足），模块级变量会丢，持久数据走 storage
- 多个插件可能共享运行时与全局对象（官方上限 4 个运行时）——内核建议一插件一沙箱，比官方更隔离，但要注意插件若依赖共享全局会行为不同（极少）
- 取链缓存：宿主按 platform+id+quality 缓存，maxAge 秒，缺省 10 分钟，负数/Infinity 永久
- 插件可发起任意网络请求，官方明确警告只装可信来源——内核要给用户同样的风险提示与权限开关

## 3. 订阅/分发方式

- 单插件：本地 .js 文件，或网络 .js 直链安装
- 订阅清单：一个 JSON URL，顶层 `{plugins: [{name, url, version, ...}]}`；
  真正被安装的是每项的 `url`（可匿名访问的 .js 直链），name/version/author/description 仅展示；
  顶层也可带 name 等订阅源信息。地址以 .json 结尾或正文含 plugins 数组即按清单处理
- 更新：订阅同步拉清单比对；单插件按 srcUrl 拉新版比 version；可开启动自动更新
- 官方示例插件仓 MusicFreePlugins 提供 plugins.json 订阅；官方口径：示例插件只包装公开 API、过滤 VIP/付费、不做破解

### hebijunge/musicfree-plugins 仓库组织（用户补充链接）

- 定位：一站式分发站，同一批音源出四种生态格式：MusicFree 58 个插件、
  澜音 Ceru 55 组双版本（.ceru.js v2/v3）、Baka V2 58 个 Provider、洛雪六源合一脚本 1 个
- 仓库结构：`plugins/`（MusicFree 插件本体）、`ceru-plugins/`、`baka-plugins/`、
  `sub/`（分类订阅清单）、`dl/`（离线包）、`scripts/` + GitHub Actions 自动生成清单
- 订阅清单分层：分类订阅 `sub/padao/{main,dj,radio,music,all}.json`（常用/DJ/听书电台/其他/全部），
  全量 `plugins.json`、`mf-cats.json`；另有大量 `plugins-proxy-*.json`/`plugins-cdn.json` 等
  备用线路清单（同一清单换加速域名，解决 raw.githubusercontent 访问问题）
- 分发渠道：GitHub Pages 订阅站 + raw 直链 + 代理加速 + 离线 zip 包（解压多选 .js 导入）
- 启示：生态已出现「一份音源、多格式转译」的分发层；内核若同时兼容 MusicFree 与洛雪，
  等于直接吃下这类订阅站的全部存量。分类订阅与备用线路是分发刚需，内核订阅管理要支持多订阅源、分类、镜像线路切换

### imwzh 音源页

- 第三方可用音源清单页：单选复制链接、勾选批量生成订阅地址在 MusicFree 批量导入；
  约 31 个音源，含多平台聚合与单平台、DJ/电台类。说明分发形态已从「找插件文件」
  进化到「网页勾选生成订阅」，内核的插件发现体验可借鉴。

## 4. 与洛雪音源脚本的异同

| | MusicFree 插件 | 洛雪音源脚本 |
|---|---|---|
| 能力 | 全功能：搜索/取链/歌词/歌单/排行/导入 | 只取链（musicUrl），搜索是 App 内置 |
| 形态 | CommonJS 模块，module.exports 对象 | 单文件 script，元数据注释 + 事件总线 |
| 接口 | async 方法集，全部可选 | inited/request/updateAlert 三事件 |
| 平台标识 | platform 自由命名 | 固定 kw/kg/tx/wy/mg/local |
| 音质 | low/standard/high/super | 128k/320k/flac/flac24bit |
| 宿主 API | require 内置包 + env + fetch/XHR + storage | lx.request + utils.crypto/buffer/zlib |
| 网络 | 插件自己发（axios/fetch），独立 cookie | 只能走宿主 lx.request 回调 |
| 用户变量 | userVariables 声明式 | 无标准机制 |
| 分发 | 订阅 JSON 清单 + srcUrl 更新 | 单脚本 URL 重导入 + updateAlert |
| 歌曲对象 | 插件自己产出，扩展字段透传 | 宿主搜索产出，字段强耦合脚本需求 |

互补关系成立：MusicFree 做主通道（自带搜索），洛雪第二版补取链；
内核 Source trait 需区分「全功能源」与「仅取链源」两种能力声明。

## 5. Rust + QuickJS 沙箱实现要点与坑

1. **内置包是最大工作量**：cheerio（HTML 解析，依赖 parse5 等）、axios（依赖适配器语义）、
   crypto-js、webdav 都不是小库。路径：把这些包的纯 JS 构建产物预打包成 bundle 注入沙箱
   （构建期用 esbuild 打好，运行时 require 时返回），版本对齐官方表，避免插件因版本差异行为漂移。
   cheerio 的 Node 依赖面最宽，需实测其在 QuickJS 的兼容（Buffer、stream、url 等 shim）。
2. **axios 语义复刻**：独立实例、2 秒默认超时、重定向 20 次、responseURL 位置、
   cookie jar 每插件隔离、错误对象 code/cause。插件大量依赖这些细节，差一点就取不到链。
   实现：axios JS 本体注入 + 自定义 adapter 把请求桥到 Rust reqwest，cookie 在 Rust 侧按插件存。
3. **fetch/XHR/Buffer/URL 等 Web API**：QuickJS 本体没有，需用 JS shim + Rust 桥实现；
   Buffer 语义（base64/hex/utf8、concat、slice 共享内存）插件签名计算常用，要测。
4. **异步桥**：插件方法全是 Promise，网络请求在 Rust 侧异步完成再 resolve；
   rquickjs 的 async runtime + job 泵要处理好超时与取消（插件卡死要能杀沙箱重建）。
5. **隔离与限额**：一插件一 QuickJS context；内存上限、单次调用超时、网络域名不限制但要记录；
   storage 按插件命名空间落盘，卸载清数据；userVariables 加密存储（多为 cookie/token）。
6. **兼容旧插件**：sheet 别名、getMusicSheetInfo 等旧方法名回退、cacheControl 旧缓存策略、
   appVersion 忽略、platform 自动注入、扩展字段透传——这些都要在加载器层做。
7. **元数据提取**：安装时先在沙箱里求值一次取 platform/version/方法清单再决定装不装，
   求值本身有副作用风险，要在无网络权限的预检沙箱里跑。
8. **验证方法**：自写合规测试插件（对接 Archive.org 等合法源）跑通 search→getMediaSource→getLyric；
   再用官方示例插件的接口形态做兼容测试。不要拿第三方侵权音源插件做公开测试素材。
