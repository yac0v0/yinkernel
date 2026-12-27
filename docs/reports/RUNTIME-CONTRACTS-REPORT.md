# 运行契约报告：Baka V2 / Ceru v2·v3 / MyGO（2026-12-27）

任务：三家插件运行契约逐个啃。只读公开格式规范（Baka baka-plugin-dev
contract/capabilities/sdk、CeruMusic-Plugin-Cli docs+SDK 类型、MyGO Music README
插件章节），未下载运行第三方音源，未内置任何第三方音源；格式验证只用自写
严格格式插件对接 Archive.org + LRCLIB 合法源。改动本地 commit，不 push。

## 实现总览

新增 `crates/plugin-musicfree/src/contracts.rs`：与 Ceru v1 同一路线，
把三家插件包装成 MusicFree 形态代码，复用现有 QuickJS 沙箱
（prelude + 内置包垫片 + 宿主 HTTP/storage 桥）。`subscription.rs` 的
`prepare_code` 按识别格式分发包装；`install_mygo_code` 带 plugin.json 安装；
MyGO 订阅导入把 plugin.json 一并传入（TS 入口明确报错）。
配套宿主补强：`host_http` 支持 maxRedirects/bodyBase64；新增 `__host_zlib`
（flate2）；QuickJS 异常消息带出（不再只报 Exception generated）；
prelude 错误带 message+code，URL.href/search 改为实时访问器（WHATWG 语义，
修了 searchParams.append 后 href 不更新的真 bug，Ceru v3 实测抓到）。

## Baka V2

契约要点（按 baka-plugin-dev 规范）：
- 首行精确标记 `// @baka-provider 2`，同步 CommonJS 导出
  `{manifest, handlers}`；无 require/fetch/Buffer/process/env（包装层遮蔽，
  require 调用明确报错）。
- manifest 严格校验：apiVersion=2、kind provider/resolver、id 反域名式、
  name/author 非空、version 严格 SemVer、capabilities 非空去重且在规范
  26 项内、每项必须有对应分组 handler（handlers.media.resolve 形态）、
  provider 必 sourceId 且禁 sources、resolver 必 sources+media.resolve 且禁
  sourceId、禁 platform/providerId/legacyPlatforms 旧身份字段。
- handler `(request, sdk)` 单命名请求对象；统一分页 Page
  {items,nextCursor,total?} 强校验（items≤limit、nextCursor null/非空、
  有下一页 items 非空）；search 游标按 query+kind 缓存翻页。
- sdk 垫齐：http.request/start（responseType json/text/bytes-hex、bodyHex、
  timeout 钳制、maxRedirects、4xx/5xx 正常返回）、storage（异步字符串、
  按包 id 隔离、缺失返回 undefined 与原生一致）、bytes encode/decode
  （utf8/base64/hex）+ zlib compress/decompress、text.decodeHtml、
  crypto hash(md5/sha1/sha256)/hmacSha256/randomBytes/AES-CBC·ECB
  （pkcs7/none，NIST 向量验证）、settings（userVariables defaultValue +
  用户配置覆盖，冻结）、log、limits。
- 映射：search→Page 实体（扩展字段原样透传）、media.resolve→取链
  （音质按 supportedQualities 映射，无映射传 null 交插件默认，不冒充）、
  lyrics.get→rawLrc/translation、collections.get+members→歌单（游标遍历
  上限 10 页/1000 条）；错误 code 白名单透传到报错信息。

垫片缺口（调用明确报错）：resolver 绑定（只有 media.prepare 时取链报错说明
需绑定）、media.video/license、auth.*/recognition/comments/discovery 等
能力可声明可注册但内核无消费面（不调用）、sdk.session、crypto
x25519/hkdfSha256/chacha20Poly1305、sm3、bytes gb18030 等非 utf8 解码、
http.start 的 abort 只能在请求发出前生效（宿主 HTTP 同步执行）。

真实验证：自写 `examples/baka-archive-provider.js`（严格格式，用
sdk.http/storage/crypto/bytes/text/log/settings）真实安装+搜索/取链/歌词：
```
[Archive.org (Baka V2)] Artist Kene Wayne, And Artist Ellen Hayes Are On Air! - The Fierce Female Network
[Archive.org (Baka V2)] Dave Brubeck - Desert Island Discs: Fragment Archive 1942-1959
Archive.org (Baka V2) 播放地址: https://archive.org/download/4tuptpeys3nuoowf7iotvzfmzavztsobuqi12nq8/ruldju26fi0adps-artist-kene-wayne-and-artist-ellen-hayes-are-on-air.mp3
Archive.org (Baka V2) 已知歌曲歌词 52 行，首行: Now I've heard there was a secret chord
```

## Ceru v2/v3

契约要点（按 CeruMusic-Plugin-Cli docs/MANIFEST-V3、runtime-contract、
SDK 类型）：
- 单文件交付形态 `exports.manifest`（manifestVersion 2/3，静态字面量）+
  `exports.activate(ctx)`；SDK 源码形态 definePlugin 默认导出 + 内嵌
  manifest 亦收（SDK import 行剥离、export default 转 activate）；未打包的
  其他 import 明确报错；缺 manifest/activate 明确报错。
- v3 provides/uses.permissions、v2 contributes/permissions 两套声明都认；
  ctx.providers.register 校验 provider id 已声明；v3 tracks.* 分组与
  v2 旧式顶层 search/resolve/lyrics 都收；playlists.get/list 映射歌单。
- ctx 垫齐：plugin{id,version,manifest}、host、config.get（manifest.config
  + 用户配置）、http.request（低层，permissionKey 必须已声明否则拒绝联网）
  与 http.create 客户端（baseURL/query 数组展开/json/form/body 三选一/
  throwHttpErrors/HttpError）、storage get/set/delete（JSON）、permissions
  query/request/getGranted（已声明=granted，未声明=undeclared）、log
  （message+结构化详情）、effects.add、playback.failure、lifecycle 注册、
  ui.toast/notify（落日志）。
- require 宿主模块：ceru/@shiqianjiang/ceru-plugin-sdk（definePlugin）、
  @ceru/http、@ceru/legacy-http、@ceru/crypto、@ceru/compression、
  @ceru/encoding；其余 @ceru/* 明确报错；普通包仍走 MusicFree 内置垫片。
- 映射：tracks.search({query,kinds,filters,limit},operation)→
  ContentEntity{ref,title,metadata.artists} 转 Song（ref 原样保留在扩展字段，
  取链/歌词回传同一 ref 并补 title/artist）；tracks.resolve(ref,quality,op)
  ResolveResult {ok,url,requestHeaders,expiresAt} / {ok:false,error{code,message}}
  结构化失败明确报错；tracks.lyrics crlyric lines（毫秒）转 LRC+翻译。

垫片缺口：页面 Surface/视图、账号登录、sockets、server、wasm、library、
guests、music/router/hooks 等 ctx 面调用明确报错（Proxy 抛错写明能力名）；
actions/aiTools/lyricConverters/playlistImporters/accounts/services 注册
保留但内核无消费面不调用（如实标注，不假装支持）；credential 绑定请求
不支持明确报错；多 provider 插件搜索用第一个、取链按 ref.providerId 路由。

真实验证：自写 `examples/ceru-archive-v3.js`（provides/uses、http.create
双客户端、config、storage、crlyric）与 `examples/ceru-archive-v2.js`
（contributes/permissions、顶层方法、http.request）分别真实安装+搜索/取链/歌词：
```
[Archive.org (Ceru v3)] Sentimental Journey - Ollan Bell
Archive.org (Ceru v3) 播放地址: https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3
Archive.org (Ceru v3) 已知歌曲歌词 52 行，首行: Now I've heard there was a secret chord
[Archive.org (Ceru v2)] Sentimental Journey - Ollan Bell
Archive.org (Ceru v2) 播放地址: https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3
Archive.org (Ceru v2) 已知歌曲歌词 52 行，首行: Now I've heard there was a secret chord
```

## MyGO Music

契约要点（按 MyGO Music README 插件章节）：
- 文件夹形态 plugin.json（id/name/version/main/playback/permissions/
  settings/navigation）+ 单 JS 文件 ESM 导出函数；包装层把
  export function/async function/const/class、export {a as b}、
  export default 转收集对象；import 明确报错（单文件无模块加载）。
- host 全局：storage get/set/remove（同步 JSON）、setting（字符串）、
  t/language、platform/arch、dir/dataDir（虚拟路径）、crypto.md5、
  crypto.aesEcbEncrypt（hex 或 utf8 密钥，PKCS#7）。
- fetch 白名单执法：permissions.network 精确域名/*.domain/*，无声明
  全部拒绝并在报错里写明声明内容；无 plugin.json 直装代码时白名单为空。
- 映射：search({query,kind,offset})→{tracks,more}，Track
  {id,name,artists[{name}],album{name},duration 毫秒} 转 Song；
  stream({id,quality})→{url,type,headers}；lyrics({id})→{lrc,translation}
  或 {lines[{start,text,words,translation}]}；playlist({id})→{name,tracks}。

垫片缺口（明确报错）：playback=remote（remotePlay/remoteState 等）取链、
host.spawn（process 权限）、host.webSignIn/waitForRedirect/signInPrompt/
openURL/removeDataDir、TypeScript 入口（未内置转译）、locales 翻译文件
（host.t 原样返回）、requestHeaders 注入、home/browse 等页面导出可注册
但内核无消费面不调用。

真实验证：自写 `examples/mygo-archive/`（plugin.json 白名单
archive.org+lrclib.net、index.js 用 fetch/host.storage/setting/t/crypto）
真实安装+搜索/取链：
```
[Archive.org (MyGO)] Sentimental Journey - Ollan Bell
Archive.org (MyGO) 播放地址: https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3
Archive.org (MyGO) 已知歌曲歌词未取到: Ok(None)（如实标注）
```
MyGO lyrics 只拿到 id、自写插件靠 storage 对齐标题歌手，已知歌曲绕过搜索
直查故未取到；lyrics lines 转换由离线测试覆盖（start 毫秒/words 拼接/
translation），真实 LRCLIB 链路由 Baka/Ceru 两家同源验证。

## 测试

- `cargo test --workspace`：48 passed / 0 failed（基线 42，新增 6：
  Baka 严格校验、sdk 原语+无 require、Ceru 严格校验+权限拒绝、
  MyGO 白名单+host、MyGO 歌词转换、四例安装预检）。
- 真实网络（ignored，实跑）：baka/ceru_v3/ceru_v2/mygo 四个
  `*_real_network` 全过，输出见上；连同既有 MusicFree 真实格式共 5 个
  real_network 一并跑通。

## 仍未做项

- Baka：resolver 绑定与 media.prepare 流程、media.video/license、
  auth/recognition/comments/discovery/library 消费面、sdk.session、
  x25519/hkdf/chacha20-poly1305/sm3、gb18030 解码、http 真取消。
- Ceru：Surface 页面、账号、socket/server/wasm/library、AI 工具与
  actions/导入器/歌词转换器消费面、credential 绑定、guest 子插件。
- MyGO：remote 播放、spawn/process、网页/重定向登录、TS 入口转译、
  locales、requestHeaders、home/browse 页面消费面。
- YesPlayMusic 3.x 运行契约（形态与 MyGO 相近，可共用一层）未做；
  Subsonic/Jellyfin/WebDAV 原生适配器未做；MusicFree webdav 包仍占位。
- 前端 demo 需同步：添加音源面板三家从「运行待适配」改可安装运行，
  失败条目显示包装层明确报错（本轮未动 demo）。

## 状态

改动本地 commit，未 push。文件：contracts.rs（新）、lib.rs/manifest.rs/
subscription.rs/prelude.js/Cargo.toml、examples 四例、README 与
docs/SOURCE-FORMATS.md 兼容矩阵、本报告。
