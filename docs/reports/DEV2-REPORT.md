# 第二批开发报告：洛雪取链 / 自动换源 / 订阅导入（2026-12-26）

## 1. 洛雪取链加载器 `crates/plugin-lx`

- 元数据：文件第 0 字节块注释解析（@name/@description/@version/@author/@homepage，
  长度截断），BOM/无头注释/缺 @name 拒绝。
- 事件总线：inited（只收一次，未发报错）、request（handler 必须返回 Promise，
  20 秒预算）、updateAlert（只收第一次）。
- 能力过滤：平台 kw/kg/tx/wy/mg/local、音质 128k/320k/flac/flac24bit、
  动作 musicUrl（local 另 lyric/pic）白名单取交集，未知键静默丢弃。
- `lx.request`：唯一网络通道，回调 (err, resp, body)，JSON 自动解析，
  body 对象无 JSON content-type 时表单编码、form/formData 表单编码，
  超时上限 60 秒。取消函数为 no-op（同步桥，如实标注）。
- `utils.crypto`：md5 / aesEncrypt（ECB/CBC，PKCS7）/ rsaEncrypt
  （PEM 公钥 DER 解析 + 左填充 RSA_NO_PADDING）/ randomBytes；
  crypto-js、big-integer 复用 plugin-musicfree 的真实 npm 包垫片。
- `utils.buffer`：from（utf8/hex/base64/binary/数组）/ bufToString / slice；
  全局 Buffer（from/alloc/concat/isBuffer）子集。
- `utils.zlib`：inflate/deflate 返回 Promise，宿主 flate2 实现。
- 内核适配 `LxSource`：仅取链型（`SourceCapabilities::play_only()`，
  聚合搜索自动跳过）；Song.extra 约定 lxPlatform/lxQuality/lxMusicInfo。
- 示例脚本 `examples/archive-lx-source.js`：严格洛雪格式，声明 local 伪源，
  对接 Archive.org 免费曲库。

验证：离线 5 测试（元数据拒绝、能力过滤、updateAlert 只收一次、缺 inited、
crypto 向量含 FIPS AES 首块与 openssl 公钥 RSA 期望值、Buffer 编码、
zlib 往返、本地 echo 服务验表单编码+JSON 解析）全过。
真实网络（ignored，单独跑过）：

```
meta: LxMeta { name: "Archive.org取链", ... } caps: {"local": ...}
洛雪脚本真实取链: iuma-rick_gunn -> https://archive.org/download/iuma-rick_gunn/Rick_Gunn_-_Take_Away.mp3
pic: https://archive.org/services/img/iuma-rick_gunn
```

未下载、未运行任何第三方音源脚本。

## 2. 自动换源（内核 + 宿主 API + 前端）

- 内核 `music_core::resolve_with_fallback(sources, candidates, probe)`：
  按候选顺序逐个取链，取到地址后 probe 探测音频流（宿主注入，
  Range 请求 1KB，401/403/404/超时算失败），失败自动试下一候选；
  返回 PlayResolution { song, url, switched, attempts[] }，
  全部失败错误信息含每次尝试。本地文件路径不探测。
- `Source::capabilities()` 能力声明（全功能/仅取链），聚合搜索跳过仅取链源。
- 宿主 `GET /api/play-url?song=...&fallback=1`：原歌曲 + 同名聚合结果 +
  洛雪取链候选组装候选链，返回 {url, song, switched, attempts}；
  前端默认带 fallback=1，换源成功状态栏明示。宿主同时组装示例洛雪脚本。
- 顺带修宿主 query 解析 `+` 号解码（标准表单编码此前会 400）。

真实演示（宿主 8766 实跑，搜 jazz piano）：

```
play: archive.org | En Conexión con Cecil Lloyd | switched: False
   attempt: archive.org probe ok
play fail: Lost On The Metro... 自动换源全部失败（3 次尝试）:
   [archive.org:...] probe 失败: 音频流探测 HTTP 401; ...
play: archive.org | dj internet's 2012 album | switched: True
   attempt: archive.org play_url FAIL 该条目没有可播放音频文件
   attempt: archive.org probe ok
   url: https://archive.org/download/solomon_71/solomon.mp3
```

内核离线测试覆盖取链失败→探测 401→第三候选成功、全部失败报告。

## 3. MusicFree 插件订阅导入 `plugin_musicfree::subscription`

- 订阅清单 JSON（{plugins:[{name,url,version}]} 或裸数组），相对 url 按清单位置解析，
  http(s)/file://本地路径都支持；多订阅源登记/移除/同步全部，状态可落盘持久化。
- 安装预检：`MusicFreePlugin::precheck` 在无网络沙箱求值取元数据
  （PluginConfig.network_enabled=false，宿主 HTTP 桥直接拒绝），
  platform 缺失拒绝安装；单个失败不拖垮整批，逐条报告。
- 单插件更新：srcUrl 拉新版预检比 version（宽松 semver），
  check_updates / apply_update；同 platform 安装即替换。
- 宿主 API：`GET /api/plugins`、`POST /api/plugins/subscribe {name,url}`
  （导入后新插件立即组装进音源列表）、`POST /api/plugins/check-updates`。

验证：本地自建订阅清单 + 自写插件（v1 + srcUrl 指向 v2 + 一个无 platform
坏插件）真实导入：好插件装上并真实 search，坏插件预检拒绝，
更新检查发现 2.0.0 并应用后 search 返回 V2，持久化重开状态保留，
多源增删/卸载。宿主实跑订阅导入后 /api/sources 出现新插件。
未下载第三方插件。

## 测试总览

`cargo test` 全 workspace：21 passed / 0 failed / 3 ignored（真实网络）。
ignored 单独跑：plugin-lx 真实取链过；plugin-musicfree 真实插件过
（第一首无音频文件时逐首试，取链成功；已知歌曲歌词本次 LRCLIB 无匹配，
如实标注，此前验证过 52 行）。

## 缺口如实标注

- 洛雪：lx.request 取消函数 no-op（同步桥）；Buffer 为子集（无 write/readUInt 等）；
  aesEncrypt 只做 ECB/CBC + PKCS7（洛雪桌面版默认填充口径，第三方脚本实测前不宣称全兼容）；
  musicInfo 字段对齐各平台脚本需求未实测（没跑第三方脚本，这是取链成功率关键）；
  内核自有各平台搜索层未做，洛雪候选目前靠宿主用原歌曲 id 喂 local 平台。
- 自动换源：候选靠同名聚合搜索，标题歌手不完全一致时可能换到不同版本；
  probe 只验状态码不验内容类型/时长。
- 订阅：清单镜像线路切换、分类订阅未做（多源登记已支持，切换靠手动换 url）；
  插件 userVariables 设置界面未做；更新只比 version 不验签名。
- 未建 GitHub 仓库、未 push。验证用宿主进程已停（8766），8765 原宿主未动。
