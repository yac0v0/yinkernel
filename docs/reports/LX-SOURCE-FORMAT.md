# 洛雪音源脚本格式研究（兼容层设计输入）

研究日期 2026-12-26。只读接口文档，未下载/运行任何音源脚本，未复制脚本内容。
来源：用户给的三个链接（音源列表站、pdone/lx-music-source 仓库、awaw.cc 文章）+ 洛雪自定义源 API 技术参考（基于 lx-music-desktop 2.12.5 源码，API 版本 2.0.0）。

## 最重要的结论

**洛雪音源脚本不负责搜索。** 它只做一件事：宿主把一首歌的信息给它，它返回播放地址。搜索、歌单、排行榜是洛雪 App 内置的各平台接口做的，脚本不参与。

对内核的直接影响：只兼容洛雪脚本 = 只能取链，搜不了歌。内核必须自己有搜索层（自研各平台搜索适配器，或靠 MusicFree 插件提供搜索），洛雪加载器只补「取播放地址」这一环。两套兼容正好互补：MusicFree 插件全功能（搜索+取链+歌词+歌单），洛雪脚本只取链但生态量大（pdone 仓库 13,832★，收录十几个活跃音源，每日检测可用性）。

## 脚本格式

- 单个 `.js` 文件，UTF-8，ES6+，以 script 方式求值，无 import/export。
- 文件第 0 字节必须是元数据块注释，含 `@name/@description/@version/@author/@homepage`，各有长度上限（24/36/56/1024/36），超长截断不拒绝。无 BOM、无前导空白，否则判定无效文件。
- 在线导入上限 900 万字符；最多导入约 20 个源。

## 事件模型（3 个事件）

脚本通过全局对象 `globalThis.lx` 与宿主通信：

- `inited`（脚本→宿主）：启动后必须发一次，声明能力。`inited` 前的未捕获错误 = 初始化失败；未发 `inited` 收不到任何请求。
- `request`（宿主→脚本）：用 `lx.on('request', handler)` 注册，handler 必须返回 Promise。
- `updateAlert`（脚本→宿主）：每次运行限发一次，`{log, updateUrl?}`，宿主可按源开关是否展示。

`lx` 对象成员：`EVENT_NAMES`、`version`（'2.0.0'）、`env`（'desktop'|'mobile'）、`currentScriptInfo`（元数据+脚本原文）、`request`、`send`、`on`、`utils`。

## 能力声明

`inited` 载荷：`{ openDevTools, sources: { kw: {type:'music', actions:['musicUrl'], qualitys:[...]}, ... } }`

- 平台标识只有六个能声明：`kw` 酷我、`kg` 酷狗、`tx` QQ、`wy` 网易、`mg` 咪咕、`local` 本地。其他键静默丢弃。
- 音质只有四档：`128k`、`320k`、`flac`、`flac24bit`。脚本声明的 hires/atmos/master 会被宿主过滤掉。
- 动作只有三个：`musicUrl`（所有平台）、`lyric`、`pic`（仅 local 伪源可用）。
- `type` 必须恰为 `'music'`；actions/qualitys 与宿主白名单取交集。

## request 载荷与返回

宿主发 `{ source, action, info: { type: 音质, musicInfo: 歌曲信息 } }`。
- `musicUrl`/`pic`：resolve 一个 http(s) URL 字符串，长度 ≤2048。
- `lyric`：resolve `{lyric, tlyric?, rlyric?, lxlyric?}`，lyric ≤51200 字符，lxlyric 是逐字歌词格式。
- 单次请求预算 20 秒。

musicInfo 是宿主搜索结果的歌曲对象（含各平台的歌曲 id/hash/mid 等字段），脚本靠它去远端换地址。内核若兼容洛雪脚本，自己的搜索层必须产出字段兼容的 musicInfo，否则脚本取不到链——这是兼容层最隐蔽的耦合点，需要逐平台对齐字段。

## 宿主必须提供的 API

- `lx.request(url, options, callback)`：脚本唯一的网络能力。options 含 method/headers/body/form/formData/timeout（上限 60 秒），回调 `(err, resp, body)`，resp 含 statusCode/headers/body（JSON 自动解析）。返回取消函数。fetch/XHR 不可用。
  - 坑：body 是对象且没写 JSON content-type 时按表单编码；formData 实际不是 multipart；桌面版丢弃 follow_max 等未声明选项。
- `lx.utils.crypto`：aesEncrypt(buffer, mode, key, iv)、rsaEncrypt(buffer, key)（左填充到 128 字节、RSA_NO_PADDING）、randomBytes(size)、md5(str)。
- `lx.utils.buffer`：from(...)（Node Buffer.from 全签名）、bufToString(buf, format)。
- `lx.utils.zlib`：inflate/deflate，返回 Promise（桌面版有，移动版差异需注意）。

## 更新机制

脚本本身无自动更新协议。更新靠：用户重新导入新版脚本（在线导入填 URL 拉取）、或脚本发 updateAlert 提示用户去 updateUrl 下载。生态侧（pdone 仓库）用 `latest.js` 固定链接 + 加速镜像分发，每日跑可用性检测。内核做更新可以沿用「记录导入 URL，定期拉取比对 @version」。

## 与 MusicFree 插件的异同

| | 洛雪脚本 | MusicFree 插件 |
|---|---|---|
| 形态 | 单 JS，事件总线 | 单 JS，CommonJS module.exports |
| 能力 | 只取链（+本地歌词/封面） | 搜索/取链/歌词/歌单/榜单/推荐/评论全套 |
| 平台 | 固定六个标识 | 任意 platform 名 |
| 音质 | 128k/320k/flac/flac24bit | low/standard/high/super |
| 网络 | 宿主给 lx.request | require 内置模块 axios/cheerio/crypto-js 等 |
| 元数据 | 文件头注释 | 导出对象字段（platform/version/srcUrl） |
| 更新 | updateAlert 提示+手动重导入 | srcUrl 自动更新+订阅清单 |
| 沙箱 | 隐藏 BrowserWindow（桌面）/ QuickJS（移动） | Function 包裹注入 require |

## Rust + QuickJS 兼容加载器要点

洛雪移动版本身就用 QuickJS 跑脚本，证明这条路可行。内核实现清单：

1. 解析文件头元数据（第 0 字节块注释，字段截断规则照抄）。
2. 注入 `globalThis.lx`：EVENT_NAMES/version/env/currentScriptInfo/on/send/request/utils，对象冻结防篡改。
3. `lx.request` 桥到 Rust HTTP 客户端（reqwest），复刻回调形态、JSON 自动解析、60 秒超时上限、取消函数；body 编码规则（JSON vs 表单）要与洛雪一致，否则脚本签名会错。
4. utils 用 Rust 实现：AES（多模式）、RSA 无填充、MD5、随机数、Buffer 语义（from 的多签名、binary/base64/hex 编解码）、zlib inflate/deflate。Buffer 语义是最容易出兼容 bug 的地方，脚本大量用它拼签名。
5. 事件状态机：inited 只收一次、updateAlert 只收一次、request 在 inited 后才分发、handler 返回非 Promise 判失败、20 秒请求预算、返回 URL 校验（http(s)、≤2048）。
6. 能力过滤：平台/音质/动作白名单取交集，未知键静默丢弃——和洛雪行为一致，脚本才不会误判。
7. 沙箱限制：无文件系统、无定时器滥用（限速）、内存与执行时间上限、每个脚本独立 QuickJS context 隔离。
8. musicInfo 字段对齐：内核搜索层产出的歌曲对象要带齐各平台脚本需要的 id/hash/mid 字段，这是取链成功率的关键，需要逐平台实测（用自写测试脚本验证，不跑第三方音源）。

## 对方案的修正建议

- 兼容层分工：MusicFree 加载器 = 全功能主通道；洛雪加载器 = 取链补充通道，依赖内核自有搜索层。
- 内核自有搜索层不可省：至少做各平台公开搜索接口的原生适配器（只搜不取链），与洛雪取链拼成完整链路。
- 第一版顺序：先 MusicFree 加载器（已拍板），洛雪加载器第二版；但 Source trait 设计时预留「仅取链」型音源。
