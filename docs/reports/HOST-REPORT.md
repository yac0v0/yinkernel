# 宿主示例报告：真搜真播（2026-12-26）

## 做了什么

```
examples/host-web/     最小 Web 宿主（tiny_http）：组装音源 + 暴露内核 API + 托管前端包
examples/host-tauri/   Tauri 宿主骨架（src-tauri 配置 + command 接入，未本机编译）
frontend/default/      官方前端包升级为可运行版（定版 tokens 数值 + Win7 Aero 千千静听布局）
HOST-INTEGRATION.md    开发者三步接入文档
```

宿主 API：`GET /api/sources`、`GET /api/search?q=&limit=`、
`GET /api/play-url?song=<Song JSON>`、`GET /api/lyric?song=<Song JSON>`。
音源：Archive.org 原生源 + 示例 MusicFree 插件（真实格式，沙箱运行）。
前端：聚合搜索、平台筛选、点歌 audio 真播放、进度/暂停/切歌/
四种模式/音量、歌词滚动。布局按定版 tokens.json（桌面 800 宽、
歌词 30px/54 行高、封面 176、右栏 300；移动 560、显示区 180、封面 74）。

启动：

```bash
cargo run -p music-host-web   # http://127.0.0.1:8765
```

## 真实验证（2026-12-26 本机实跑，非 mock）

服务启动输出：

```
已加载示例 MusicFree 插件: Archive.org (real-format)
音乐内核宿主示例: http://127.0.0.1:8765  (2 个音源)
GET /api/sources -> {"sources":["archive.org","Archive.org (real-format)"]}
GET /          -> HTTP 200, 15797 bytes
```

真实搜索 `jazz piano`（双源聚合，10 首，errors 为空），节选：

```
- archive.org | Lost On The Metro... | The Fierce Female Network
- archive.org | Lover Man | Dizzy Gilespie and his All Star Quintette
- Archive.org (real-format) | Eubanks Evans Experience – EEE (2021)...
```

取链 + 音频流实测（Range 请求）：

```
第一首 play-url 成功，但音频流 HTTP 401（该 Archive.org 条目受限，如实记录）
第二首取链失败：该条目没有可播放音频文件（内核明确报错）
第三首 IUMA: Pruitt, Peggy Kelly
  -> https://archive.org/download/iuma-pruitt_peggy_kelly/Pruitt%2C_Peggy_Kelly_-_Confess.mp3
  -> curl Range 0-65535: HTTP 206, Content-Type audio/mpeg, 65536 bytes, 帧头 fffb9244
  真实音频流可播，前端 audio 元素即用此地址播放
插件源取链（extra 透传）：hallelujah 搜索的插件结果 play-url 成功返回 mp3 直链
歌词接口：上述歌曲 lyric 为 null（无匹配，如实）；歌词链路本身已在
COMPAT-REPORT 验证（已知歌曲 52 行），前端滚动逻辑已接
```

`cargo test` 全 workspace：12 passed / 0 failed / 2 ignored（真实网络，历史已单独跑过）。

## 如实标注

- 前端真播验证到音频流层（206 + audio/mpeg + 帧头）；浏览器里实际出声
  需用户打开页面点一首，本机无头环境未做听觉验证，不宣称。
- 个别 Archive.org 条目 401/无音频是曲库本身的限制；前端已提示换一首，
  自动换源是下一步（队列层已预留）。
- Tauri 骨架未本机编译（无 webkit2gtk/tauri-cli 环境），代码按 Tauri 2 API 写，
  前端 transport 抽象（fetch/invoke 切换）待做，见 examples/host-tauri/README.md。
- 未建 GitHub 仓库、未 push。
