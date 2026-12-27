# 内核自有搜索层报告（2026-12-26）

## 做了什么

`crates/search-platforms`：五个平台元数据搜索适配器，标识与洛雪一致
（kw 酷我 / kg 酷狗 / tx QQ / wy 网易 / mg 咪咕）。
**只查歌名/歌手/专辑/时长/封面/平台 ID 和歌词，不从平台接口取播放地址**；
`capabilities = {search: true, lyric: true, play_url: false}`，
播放走用户导入的 MusicFree 插件 / 洛雪脚本。不内置任何侵权音源。

接口形态参考洛雪（lx-music-desktop）公开的各平台搜索实现：
浏览器 UA、单源限速 300ms、12 秒超时、失败由聚合层隔离。

| 平台 | 搜索接口 | 歌词接口 | musicInfo 关键字段 |
|---|---|---|---|
| kw | search.kuwo.cn/r.s | m.kuwo.cn songinfoandlrc | songmid（MUSICRID 去前缀）、albumId、types（N_MINFO 解析） |
| kg | songsearch.kugou.com/song_search_v2 | krcs 搜索 + lyrics 下载（fmt=lrc） | hash、_types 各档 hash（HQ/SQ/Res）、albumId、songmid=Audioid |
| tx | c.y.qq.com client_search_cp（空时退 smartbox） | fcg_query_lyric_new（base64+翻译） | songmid=mid、albumMid、strMediaMid、types（file.size_*） |
| wy | music.163.com/api/search/get/web | api/song/lyric（原文+翻译） | songmid=id（数字）、albumId、types（l/m/hMusic） |
| mg | pd.musicapp.migu.cn search_all.do | 搜索结果 lrcUrl 直取 | songmid/id/copyrightId、lrcUrl/mrcUrl、types（rateFormats PQ/HQ/SQ/ZQ） |

统一输出：`Song.source` = 平台标识，`extra = {lxPlatform, lxMusicInfo}`，
musicInfo 含 name/singer/source/songmid/albumId/interval/albumName/img/types/_types/typeUrl，
与洛雪宿主产出的歌曲对象对齐，脚本取链可直接用。

## 接入

- 聚合搜索：五平台源进 `aggregate_search`；去重改成**同源内去重**，
  跨平台同名歌保留（平台筛选和自动换源需要各平台版本）。
- 宿主：默认组装五平台（`MUSIC_PLATFORM_SEARCH=0` 可关）；
  `/api/search?platform=kw|kg|tx|wy|mg` 只查该平台；
  `/api/sources` 新增 detail（能力）和 platforms（标识+中文名）。
- 前端：平台行显示 网易云/QQ音乐/酷狗/酷我/咪咕（+其他音源），
  点平台带 platform 参数重新真实搜索；列表平台列显示中文名。
- 自动换源：候选过滤掉不能取链的搜索层歌曲；原歌曲带 lxMusicInfo 且
  洛雪脚本声明了该平台时，洛雪候选排最前直接用 musicInfo 取链，
  否则退回 local + 原 id（示例脚本形态）。

## 真实验证（2026-12-26，本机云电脑出口）

真实搜「周杰伦」（`cargo test -p search-platforms -- --ignored --nocapture`）：

```
[tx QQ音乐] 4 条，第一首: 发如雪 - 周杰伦 id=0027oMO61wWi55
[tx QQ音乐] 歌词 69 行，第一行: "发如雪 - 周杰伦 (Jay Chou)"
[wy 网易云] 失败: 请求超时（music.163.com 12 秒无响应）
[kg 酷狗] 失败: 请求超时（songsearch.kugou.com）
[kw 酷我] 失败: 请求超时（search.kuwo.cn）
[mg 咪咕] 失败: 请求超时（pd.musicapp.migu.cn）
```

如实说明：

- **只有 tx 真实跑通**。QQ 主搜索接口在本机出口返回空列表
  （musicu 接口 code 2001，疑似地区/未登录限制），退回 smartbox
  联想接口拿到真实 4 条（发如雪/晴天/搁浅/红尘客栈，mid 齐全），
  歌词接口真实返回 69 行。smartbox 只有 mid/歌名/歌手，
  专辑/时长/封面/types 为空，是字段缺口。
- wy/kg/kw/mg 四个平台接口从本机出口全部连接超时（curl、python、
  Rust 三种客户端一致；archive.org、QQ 域名正常）。判断是本机
  出口网络到这些国内接口不通，不是接口形态问题；**未在能通的
  网络环境验证过，不宣称这四家可用**。换到国内网络的机器上
  跑 ignored 测试即可复验。
- 解析器离线测试用的是按公开接口形态手写的合成 fixture（值是编的），
  只验字段映射，不冒充真实返回。

宿主实跑（8767，验证后已停，8765 原宿主未动）：

- `/api/sources` 返回 8 个音源，五平台 playUrl=false、中文名齐全。
- `/api/search?q=周杰伦&platform=tx` 真实返回 4 首，extra 带
  lxPlatform/lxMusicInfo，errors 为空。

`cargo test` 全 workspace：28 passed / 0 failed / 4 ignored
（ignored 为真实网络测试，其中 search-platforms 的如上四家未通）。

## 缺口

- wy/kg/kw/mg 未真实验证（本机出口超时），字段映射按公开形态写，
  接口若已改版需在能通的网络上校准。
- tx smartbox 退回路径字段不全（无专辑/时长/封面/types，
  strMediaMid 暂填 mid）；主搜索通的环境自动走全字段路径。
- 歌词只接了五家各自接口，未做逐字歌词（kg krc / mg mrc 解码未做）。
- 搜索分页只取第一页；歌单/排行榜未做（本批范围外）。
- 未建 GitHub 仓库、未 push。
