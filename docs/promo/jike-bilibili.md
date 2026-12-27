# 即刻 / B站动态短版

## 即刻版

做了个小东西：音核 YinKernel，一个可嵌入的音乐内核 SDK。

起因是自己的 App 想加音乐模块，结果发现播放器不难，难的是音源格式——MusicFree、洛雪、Baka、Ceru、MyGO 五个生态各一套。干脆把兼容层抽成 Rust 内核：聚合搜索、播放队列、歌词、自动换源都归内核，开发者接进自己的 App 只写/换前端。官方前端包长这样：千千静听布局 + Win7 Aero 风格，桌面/移动双版，多少带点情怀。

说清边界：内核不内置任何音源，开箱能播的只有 Archive.org 这类合法源，平台歌曲靠用户自己导入插件/订阅。一起听还没做，咪咕歌单导入不通（会明确报错），都写在 README 里了，不藏。

MIT 开源：https://github.com/ya-chang/yinkernel

有 Rust 环境的话三行跑起来：
git clone https://github.com/ya-chang/yinkernel.git && cd yinkernel && cargo run -p music-host-web
然后打开 http://127.0.0.1:8765

手里有识别不了的音源格式，欢迎提 issue，我拿真实格式补兼容。

## B站动态版

【开源】音核 YinKernel：不是又一个播放器，是播放器底座

给自己 App 加音乐模块时踩了音源兼容的坑，干脆把这层做成可嵌入的 Rust 内核 SDK：兼容 MusicFree / 洛雪 LX / Baka / Ceru / MyGO 五种音源插件格式，清单贴进来自动识别；内核自带五平台元数据搜索（只查元数据+歌词）；歌单导入、自动换源、同步歌词都有；JS/C/Python 绑定齐全；官方前端包是千千静听 + Win7 Aero 风格，桌面/移动双版。

合规先讲清：不内置任何音源，播放源由用户自己导入插件/订阅，开箱只有 Archive.org 等合法源。一起听未做、咪咕歌单导入不通，如实标注。

仓库（MIT）：https://github.com/ya-chang/yinkernel
快速开始：git clone 后 cargo run -p music-host-web，打开 http://127.0.0.1:8765

演示视频随后发，识别不了的音源格式欢迎评论区/issue 丢给我。
