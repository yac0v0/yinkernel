# 四平台搜索复验报告（2026-12-27）

上次（2026-12-26，SEARCH-REPORT.md）wy/kg/kw/mg 从云电脑出口全部连接超时，
只有 tx 通。本次换思路复验：**四平台全部真实搜通**，加上 tx 五平台全通。
只查公开元数据搜索和歌词，未取任何播放地址，未绕登录/付费墙，无 mock。

## 环境与网络层结论

- 出口走环境变量里的 HTTP 代理；DNS 是 fake-IP（各域名解析到 198.18.x.x），
  真实解析在代理侧，所以 `curl --resolve`/改 DNS 没意义。
- 直连（`--noproxy '*'`）失败：SSL wrong version number（被网关拦截），必须走代理。
- `curl -4` 强制 IPv4 经代理正常（music.163.com 200，2.3s）。
- 本次各接口响应 0.7–4.3s；但首轮探 wy 时 8s 超时、放宽到 25s 后 1.8s 返回，
  说明出口偶发慢。适配器超时已由 12s 放到 20s。
- 判断：上次全超时是当时出口网络问题；但**原接口形态本身也有三家已失效**
  （见下），即使网络通了原路径也拿不到数据，所以这次同时换了接口。

## 逐平台结果（真实搜「周杰伦」，limit=5）

### wy 网易云 ✅ 通（换接口）

- 原路径 `POST music.163.com/api/search/get/web`：现在能连上，但
  `result` 返回加密 hex 字符串（eapi 形态），解析为空。`interface.music.163.com`
  同样加密。保留为备选。
- **新主路径** `GET music.163.com/api/cloudsearch/pc?s=&type=1&offset=0&limit=`
  （Referer music.163.com）：明文 JSON，code=200，songCount=278，1.8s。
- 第一条：想你就写信 (Live) - 周杰伦、李硕、张鑫，专辑《中国新歌声第二季 第13期》，
  时长 238s，id=509781655。
- 字段校准：新形态用 `ar[]`（歌手）/`al`（专辑，含 picUrl）/`dt`（毫秒时长），
  音质 `l`=128k、`m`=192k（不映射）、`h`=320k、`sq`=flac、`hr`=flac24bit。
  `parse_wy` 已双形态兼容（旧 artists/album/duration/lMusic/mMusic/hMusic 保留）。
- 歌词原接口真实可用：第一首 35 行。

### kg 酷狗 ✅ 通（换接口）

- 原路径 `songsearch.kugou.com/song_search_v2`：HTTP 200、status=1，
  但 `data.lists=[]`、total=0（疑似地区/过滤）。保留为备选。
- **新主路径** `GET http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword=&page=1&pagesize=&showtype=1`：
  total=480，0.8s。注意 **https 同域名空回复（curl 52 Empty reply）**，必须 http；
  `msearch.kugou.com` http 同形态也通。
- 第一条：晴天 - 周杰伦，专辑《叶惠美》，时长 269s，
  hash=b3a52a7a958bf0aed0ebfba2e9a818b7，songmid(audio_id)=20505418。
- 字段校准：`data.info[]` 小写字段 hash/320hash/sqhash、
  filesize/320filesize/sqfilesize、songname/singername/album_name/album_id/
  audio_id/duration（秒）；封面不在顶层，在 `trans_param.union_cover`
  （`{size}` 占位，替换为 240）。无 Res/flac24bit 档。`parse_kg` 已双形态兼容。
- 歌词：krcs 搜索 + lyrics 下载真实可用（63 行）。顺带修了一个存量 bug：
  下载 URL 里 id 用 `Value` 直接格式化带上了 JSON 引号，之前歌词恒为空。

### kw 酷我 ✅ 通（原接口不变）

- 原路径 `http://search.kuwo.cn/r.s?...` 真实可用：TOTAL=3292，0.7s；
  https 同路径也通。适配器未改搜索路径。
- 第一条：发如雪 - 周杰伦，专辑《十一月的萧邦》，时长 299s，id=118990，
  types 128k/320k/flac 齐全（N_MINFO 现含大量新档位 bitrate，
  解析器只取 128/320/2000/4000，实测映射正确），封面 URL 实测 200。
- 备选探过：`wapi.kuwo.cn/api/www/search/searchMusicBykeyWord` 返回 200 但无 data
  （需 csrf cookie）；`www.kuwo.cn/openapi/v1/...` 返回的是无关结果（关键词被忽略）。
  都不如原路径，未采用。
- 歌词：m.kuwo.cn songinfoandlrc 对《发如雪》返回 status=301「音乐查询失败」
  （单曲版权/地区），换《海阔天空》(id=5886682) 真实返回完整 lrclist。
  路径本身没问题，适配器对无歌词返回 None。

### mg 咪咕 ✅ 通（换接口，最曲折）

试过且不通的路径（都真实请求过）：

| 路径 | 结果 |
|---|---|
| pd.musicapp.migu.cn/MIGUM3.0 search_all.do（原路径） | 200 code=000000，但无任何数据字段（61B） |
| app.c.nf.migu.cn / c.musicapp.migu.cn search_all.do（MIGUM2.0/3.0、极简参数、isCopyright=0、英文关键词） | 同上空 success |
| pd MIGUM2.0 + ua=Android_migu&version=5.0.1 + 移动 UA + Referer | 同上空 success |
| jadeite.migu.cn/music_search/v3/search/searchAll（443） | code=411 参数异常 |
| jadeite.migu.cn:7090 v2/v3 searchAll（feature/uiVersion/pageIndex 全参数） | HTTP 403 code=403（需签名） |
| m.music.migu.cn/migumusic/h5/search/all、scr_search_tag | 301 跳 /v5 网页 |
| music.migu.cn/v3/api/search/searchAll | 301 |
| 第三方 api.migu.jsososo.com/search | 空回复（服务已死），未采用第三方代理 |

- 诊断证据：`jadeite.migu.cn:7090/music_search/v3/search/hotword` 真实返回热词，
  说明到咪咕的网络没问题，卡在搜索接口的签名/参数/地区过滤。
- **新主路径**（从咪咕 v5 网页版公开 JS 里找到的同款接口）：
  `GET https://app.u.nf.migu.cn/pc/resource/song/item/search/v1.0?text=&pageNo=1&pageSize=`
  （Referer music.migu.cn/v5/）：裸数组返回，1.8s。
  **pageSize 被忽略，固定返回 20 条**，适配器本地截断到 limit。
- 第一条：圣诞星（feat. 杨瑞代）- 周杰伦，专辑《圣诞星》，时长 182s，
  copyrightId=60054704965，songId=1140505222，contentId=600929000000096577。
- 字段校准：songName/singerList[]/album（字符串）/duration（秒数）/
  img1-img3（相对路径，挂 https://d.musicapp.migu.cn，与同响应 lrcUrl 域名一致）/
  audioFormats[]（formatType PQ/HQ/SQ/ZQ24，另有 AV3A/Z3D 不映射；
  大小在 isize/asize 字符串）/lrcUrl/mrcUrl 直给。
  `parse_mg` 已兼容裸数组 + 旧 songResultData.result/resultList 嵌套；
  musicInfo 新增 contentId。原 search_all.do 保留为备选。
- 歌词：lrcUrl 直取真实可用（48 行）。

### tx QQ（对照）✅ 仍通

主搜索仍返回空、走 smartbox 退回：4 条，第一首发如雪 id=0027oMO61wWi55，
歌词 69 行。与上次一致，字段缺口（无专辑/时长/封面/types）未变。

## 适配器改动（crates/search-platforms/src/lib.rs）

- wy/kg/mg 主路径换成上表实测通的接口，旧路径保留为备选
  （主路径失败或返回空时才走，代码注释注明原因）。
- parse_wy / parse_kg / parse_mg 双形态兼容，旧 fixture 测试不变；
  新增三组真实形态解析测试（2026-12-27 实测响应裁剪）。
- kg 歌词下载 id 引号 bug 修复。
- 请求超时 12s → 20s。
- mg 结果截断到 limit（接口固定 20 条）。

## 真实验证证据

`cargo test -p search-platforms -- --ignored --nocapture`（真实网络，搜「周杰伦」）：

```
[wy 网易云] 5 条，第一首: 想你就写信 (Live) - 周杰伦、李硕、张鑫 专辑=Some("中国新歌声第二季 第13期") 时长=Some(238) id=509781655
[wy 网易云] 歌词 35 行
[tx QQ音乐] 4 条，第一首: 发如雪 - 周杰伦 id=0027oMO61wWi55；歌词 69 行
[kg 酷狗] 5 条，第一首: 晴天 - 周杰伦 专辑=Some("叶惠美") 时长=Some(269) id=b3a52a7a958bf0aed0ebfba2e9a818b7
[kg 酷狗] 歌词 63 行
[kw 酷我] 5 条，第一首: 发如雪 - 周杰伦 专辑=Some("十一月的萧邦") 时长=Some(299) id=118990
[kw 酷我] 歌词无匹配（该单曲 301，换歌实测通）
[mg 咪咕] 5 条，第一首: 圣诞星（feat. 杨瑞代）- 周杰伦 专辑=Some("圣诞星") 时长=Some(182) id=60054704965
[mg 咪咕] 歌词 48 行
真实搜索成功平台: ["wy", "tx", "kg", "kw", "mg"]；失败: []
```

- `cargo test -p search-platforms`：10 passed / 0 failed / 1 ignored。
- `cargo test --workspace`：全部通过（34 passed / 4 ignored）。

## 残留缺口 / 注意

- kg、kw 主路径是 http 明文（https 分别空回复/虽通但原路径即 http）；
  只查公开元数据，不带任何凭据。kw 可考虑切 https（实测通），本次未动原路径。
- tx 仍只有 smartbox 字段（无专辑/时长/封面/types）。
- kw 个别单曲歌词 301（版权/地区），属平台侧限制。
- mg 新接口是网页版公开接口，pageSize 不生效、固定 20 条；
  接口若再改版，备选 search_all.do 目前仍是空返回。
- 未建仓库、未 push。
