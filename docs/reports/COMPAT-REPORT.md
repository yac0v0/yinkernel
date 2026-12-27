# MusicFree 真实插件兼容报告（2026-12-26）

## 做了什么

加载器从原型约定（同步 + hostFetch）升级为真实 MusicFree 格式兼容：
CommonJS `module.exports`、async 方法、require 内置包、env、独立 cookie jar、
取链缓存、旧别名兼容。一插件一实例线程一 QuickJS context，插件状态
（模块变量、cookie、storage）跨调用保留。

### Promise 桥
插件 async 方法 await 宿主请求时，宿主 HTTP 在 Rust 侧同步完成并立即 resolve，
实例线程泵 QuickJS job 队列 + JS 定时器直到 Promise 落定；单次调用超时
（默认 30s）由 interrupt handler 兜底。注：未用 rquickjs AsyncRuntime，
用的是同步 Runtime + job 泵，功能等价且无 Send 问题，如实标注。

### require 垫片（crates/plugin-musicfree/shims/）
- 真实 npm 包 esbuild 预打包注入：crypto-js 4.2.0 / dayjs 1.11.13 / qs 6.13.0 /
  he 1.2.0 / big-integer 1.6.52 / cheerio 1.0.0（官方口径 rc.12，用正式版）。
  构建脚本 build-shims.sh + package.json 锁定版本，许可证见 SHIMS-LICENSES.md。
- axios：手写语义复刻（prelude.js）。独立实例 create()、默认超时 2000ms、
  get/post/put/patch/delete/head、params、JSON/urlencoded body、拦截器、
  validateStatus、错误对象 response/code、request.responseURL 与
  request.res.responseUrl 双位置。cookie 由 Rust 侧每插件独立 jar 管理，
  手动跟随重定向最多 20 次逐跳存 cookie。
- webdav：占位，createClient 抛明确错误。
- musicfree/storage：getItem/setItem/removeItem/clear/getAllKeys（Promise），
  可选落盘目录。
- @react-native-cookies/cookies：兼容空实现。
- 未知模块：抛错（与官方一致）。

### Web API / env
env（getUserVariables/userVariables/os/appVersion/lang/capabilities.structuredLyric）、
process.env/platform、fetch、XMLHttpRequest（异步子集）、Headers、AbortController、
FormData（子集）、Buffer（from/alloc/concat/toString 多编码/slice）、URL/URLSearchParams、
TextEncoder/Decoder、atob/btoa、structuredClone、crypto.getRandomValues（宿主真随机）、
setTimeout/setInterval/setImmediate/requestAnimationFrame、console、navigator、performance。

### 模型与兼容细节
- Song 新增不透明 extra 袋子（serde_json::Value）：插件媒体项原样存入，
  getMediaSource/getLyric 时原样传回，扩展字段不丢。
- search 收 {isEnd, data[]} 真实格式，也收旧原型数组格式。
- getMediaSource 带 platform+id+quality 缓存，maxAge 缺省 600 秒，负数永久。
- getLyric：结构化 lines 优先，rawLrc 解析兜底，translation 按时间戳合并。
- playlist：getPlaylistInfo，旧名 getMusicSheetInfo 回退；
  supportedSearchType 旧别名 sheet 归一化为 playlist。
- 元信息提取：platform/author/version/srcUrl/方法清单；platform 为插件标识。

## 验证（真实结果）

`cargo test`（全 workspace）：12 passed，0 failed，2 ignored（真实网络）。
plugin-musicfree 新增离线测试 5 个：真实格式 async 插件全垫片
（crypto-js MD5/dayjs/qs/he/big-integer/Buffer/env/extra 透传/缓存/歌词解析）、
cheerio 真解析 HTML、沙箱隔离与未知模块、storage+userVariables、旧原型插件兼容。

真实网络测试（`cargo test -p plugin-musicfree -- --ignored --nocapture`）：
自写严格真实格式插件 examples/archive-real-plugin.js（axios+cheerio+crypto-js+async），
对接 Archive.org 免费曲库 + LRCLIB 公开歌词 API，真实输出：

```
meta: PluginMeta { platform: Some("Archive.org (real-format)"), author: Some("music-core"), version: "0.1.0", src_url: None, supported_search_types: ["music"], methods: ["search", "getMediaSource", "getLyric"] }
[Archive.org (real-format)] Artist Kene Wayne, And Artist Ellen Hayes Are On Air! - Unknown extra.hash=bd7580c1c3a10d049a2d33a09e14ff8f
[Archive.org (real-format)] El Oh El, I'm JK: Art Bell, The Founding of Comedy Central - Unknown extra.hash=8226a99d9434cd7d37f96f3a392e402e
[Archive.org (real-format)] Dave Brubeck : Desert Island Discs - Unknown extra.hash=da6872aea9cd80d410a9007920b7cb2f
[Archive.org (real-format)] 102526 - Blotchouts (Butthole Surfers Tribute Set) - MILF HAUS Halloween Show - Unknown extra.hash=047ceae6d3072f071767c8ddd919bf75
[Archive.org (real-format)] G.R.N. MUSIC - Surreal Dream Sequence (soundscape) - Unknown extra.hash=a6d5a67582ae85189807ada0542873bc
播放地址: https://archive.org/download/4tuptpeys3nuoowf7iotvzfmzavztsobuqi12nq8/ruldju26fi0adps-artist-kene-wayne-and-artist-ellen-hayes-are-on-air.mp3
歌词: LRCLIB 无匹配（如实标注）
已知歌曲歌词 52 行，首行: Now I've heard there was a secret chord
```

标题由 cheerio 解析详情页 og:title 得到，extra.hash 为插件用 crypto-js 算的 MD5，
取链时插件校验 extra 透传后才返回地址。歌词首搜歌曲无匹配属实，
已知歌曲（Leonard Cohen - Hallelujah）真实取到 52 行同步歌词。
只验证到取链，未实际播放音频。

## 如实标注

- 这是自写真实格式插件验证加载器，未下载、未运行任何第三方音源插件。
  第三方插件还可能用到：axios 更深语义（transformRequest、取消令牌）、
  cheerio 更深 API、FormData 文件上传、Stream、WebSocket（官方也没有）——
  未覆盖的会在运行时抛错，需逐个真实插件试了才知道，本轮不宣称全兼容。
- 垫片完整度：crypto-js/dayjs/qs/he/big-integer/cheerio 为真实包（完整）；
  axios 为语义复刻（常用子集）；Buffer/URL/fetch/XHR/FormData 为常用子集；
  webdav 占位未实现；storage 为本项目约定实现。
- 垫片内部变量 __mf_bundles/__mf_result 等与插件同 context 可见（非安全边界，
  安全边界是无 fs/无原生模块/内存上限/超时中断）。
- cookie jar：domain/path/max-age 已实现，Expires 日期格式未解析（会话 cookie 按会话保留）。
- 未建 GitHub 仓库、未 push。
