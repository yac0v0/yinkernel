# 音乐内核原型骨架报告（2026-12-26）

## 做了什么

Rust workspace，4 个 crate + CLI 示例 + 前端包骨架：

```
music-core/
├── Cargo.toml
├── README.md
├── crates/
│   ├── music-core/src/lib.rs        # Source trait / Song·Playlist·Lyric 模型 / 聚合搜索去重 / 播放队列状态机
│   ├── source-archive/src/lib.rs    # Archive.org 原生适配器（真实 API）
│   ├── source-local/src/lib.rs      # 本地目录扫描适配器
│   └── plugin-musicfree/
│       ├── src/lib.rs               # QuickJS 沙箱插件加载器
│       └── examples/                # 示例插件（对接 Archive.org）+ 清单
├── examples/cli/src/main.rs         # 聚合搜索 CLI demo
└── frontend/default/                # index.html + manifest.json + SDK.md
```

注：目录里另有 MUSICFREE-PLUGIN-FORMAT.md、LX-SOURCE-FORMAT.md 两份格式研究文档，
不是本轮产物（并行工作写入），内容已作为兼容层设计输入参考。

## 设计要点

- 统一音源接口 `Source`（async）：search / song_detail / play_url / lyric / playlist，
  原生适配器与插件都翻译成这一套。
- 聚合搜索并发查所有源，标题+歌手归一化去重，单源失败隔离并报告错误。
- 播放队列纯逻辑状态机：顺序/循环全部/单曲循环/随机（确定性 xorshift，可测）、
  插播、删除修正当前下标。
- 插件沙箱：rquickjs，只注入 `hostFetch(url)` 宿主代发 HTTP，
  无 require/process/fs（有测试验证），内存上限 32MB。
- 音源边界：内置只有 Archive.org 免费曲库和本地目录，不含任何商业平台音源。

## 测试（真实结果）

`cargo test`：9 passed，0 failed，2 ignored（真实网络测试，默认跳过）。
- music-core 6：聚合去重+错误隔离、队列顺序/循环/随机不连重复/插播删除/空队列
- plugin-musicfree 2：插件加载调用+模型映射、沙箱无 fs 访问
- source-local 1：临时目录扫描搜索（真实文件）

真实网络测试单独跑过（`cargo test -- --ignored`）：2 passed。
- Archive.org 适配器真实搜索+解析播放地址
- 示例插件经 QuickJS 沙箱真实搜索 Archive.org，返回统一模型

## CLI 真实运行输出

`cargo run -p music-cli -- "jazz piano"`（Archive.org 原生源 + 示例插件聚合，去重后 5 首）：

```
聚合搜索: jazz piano（2 个音源）
 1. [archive.org] HER FIRST DANCE - MISHA ALPERIN ( 1995 ) - Gustavo Bustamante Mesa
 2. [archive.org] Lost On The Metro, IFM, and Liam Canet Leiva & Martin Litvin Are On Air - The Fierce Female Network
 3. [archive.org] dj internet's 2012 album - dj internet
 4. [archive.org] IUMA: Pruitt, Peggy Kelly - Unknown
 5. [archive.org] montymaster1-piano-enhanced - Unknown

第一首播放地址: https://archive.org/download/HerFirstDance-MishaAlperin1995/HerFirstDance-MishaAlperin1995.mp3
```

播放地址是真实解析出的 Archive.org 直链。未实际播放音频（CLI 无播放器），只验证到取链。

## 踩坑记录

首次真实搜索 TLS 失败（UnknownIssuer）：本机出口代理用自签 CA，
reqwest/rustls 默认只认 webpki 根、不读 SSL_CERT_FILE。
已修：两个 HTTP 客户端都尊重 SSL_CERT_FILE 注入根证书，之后真实搜索通过。

## 未做 / 如实标注

- 真实 MusicFree 插件是 async + axios 风格并依赖宿主内置包（cheerio/crypto-js 等），
  原型插件约定是同步 + hostFetch，只证明了沙箱加载调用链路；
  兼容真实插件需要 Promise 桥和内置包垫片，是下一阶段最大工作量。
- 插件 play_url 未实现（返回明确错误），下一阶段接 getMediaSource。
- 前端包是静态骨架，window.MusicCore SDK 注入桥未实现，页面已注明。
- 本地源只解析文件名，未读 ID3 元数据（后续 lofty）。
- 洛雪脚本加载器未做（方案定第二版）；格式研究结论：洛雪脚本只取链不搜索，
  与 MusicFree 全功能插件互补。
- 未建 GitHub 仓库、未 push。
