# 垫片来源与许可证

`bundles/*.js` 由 `build-shims.sh` 用 esbuild 从 npm 真实包预打包生成（构建期联网，
运行时零依赖）。版本对齐 MusicFree 宿主内置包口径（cheerio 官方为 1.0.0-rc.12，
此处用 1.0.0 正式版，API 兼容）。

| 包 | 版本 | 许可证 | 实现方式 |
|---|---|---|---|
| crypto-js | 4.2.0 | MIT | 真实包 bundle |
| dayjs | 1.11.13 | MIT | 真实包 bundle |
| qs | 6.13.0 | BSD-3-Clause | 真实包 bundle |
| he | 1.2.0 | MIT | 真实包 bundle |
| big-integer | 1.6.52 | Unlicense | 真实包 bundle |
| cheerio | 1.0.0 | MIT（含 parse5 等传递依赖，各自许可证） | 真实包 bundle |
| axios | — | MIT（语义参照） | 手写语义复刻（prelude.js），非 axios 本体 |
| webdav | — | — | 占位，createClient 抛错 |
| musicfree/storage | — | — | 手写（prelude.js + Rust 落盘） |
| Buffer/URL/fetch/XHR/env 等 | — | — | 手写常用子集（prelude.js） |

prelude.js 为本项目手写代码。bundle 文件头已标注来源，勿手改，改版本走 build-shims.sh。
