# 歌单导入报告（第 3 件）

> **2026-12-29 更新**：咪咕歌单已通（改走 v5 网页版同款
> resource/playlist 接口，匿名实测 163 首分页导入），见
> MIGU-PLAYLIST-REPORT.md。下文「咪咕未通」为 2026-12-27 当时记录。

日期：2026-12-27。范围：搜歌已有 + 歌单导入，不做榜单。
只查公开歌单元数据（歌单名/封面/简介/创建者/曲目列表，曲目带平台 ID
与洛雪 musicInfo 供取链），不取播放地址、不绕登录付费墙。

## 做了什么

- **平台歌单导入**（`crates/search-platforms/src/playlist.rs`）：
  网易云/QQ音乐/酷狗/酷我/咪咕链接解析 + 公开元数据抓取。
  - 链接形态：分享链接、分享文案里抠 URL（「歌单名 https://… 来自@平台」）、
    hash 路由（`music.163.com/#/playlist?id=`）、移动分享链
    （`y.music.163.com/m/playlist`、`i.y.qq.com/.../taoge.html`）、
    纯 ID（须指定平台，或 `wy:123` / `网易云 123` 前缀）。
  - 短链：163cn.tv / c6.y.qq.com / t1.kugou.com / c.migu.cn 等先跟随
    重定向（最多 5 跳，只跟已知平台域名）再解析。
  - 单曲/专辑/歌手链接明确报错「不是歌单链接」；未知域名明确报错；
    私有/下架/不存在按接口 code 明示。单次上限 1000 首，超出在简介注明总数。
  - 接口：wy `api/v6/playlist/detail` + `api/song/detail` 按 trackIds
    分批补齐（detail 只带前 10 首）并按歌单顺序排；tx
    `fcg_ucc_getcdinfo_byids_cp`（song_begin 分页）；kg
    `mobilecdn special/info` + `special/song` 分页（filename 拆歌手/歌名）；
    kw `nplserver pl.svc getlistinfo` 分页；mg 见下。
  - 酷狗新版 `gcid_` 歌单链接暂不支持，明确报错并提示改用
    special/single 链接或数字 ID（如实标注，未假装）。
- **MusicFree 插件接入**（`crates/plugin-musicfree`）：统一接口新增
  `Source::import_playlist`；插件侧 `importPlaylist` 回退旧名
  `importMusicSheet`，两种返回形态都收（歌单项+musicList / 直接曲目数组），
  只回歌单项时用 `getPlaylistInfo` 补曲目；没实现返回 None 供宿主试下一个，
  实现但失败明示原因。示例插件新增 `importPlaylist`
  （archive.org/details/<identifier> 音频文件列表即曲目，曲目带 fileName
  供取链）。
- **本地歌单文件**（`crates/music-core`）：自有 JSON 格式
  `{"format":"yinkernel-playlist","version":1,"playlist":{...}}`，
  `playlist_to_json` / `playlist_from_json`，extra 扩展袋原样保留；
  格式标记/版本不对明确报错。Playlist 模型新增
  cover_url/description/creator（serde default，旧 JSON 兼容）。
- **宿主 API**（`examples/host-web`）：`POST /api/playlist/import`
  （平台链接走内核搜索层，识别不了交插件）、`POST /api/playlist/import-file`、
  `POST /api/playlist/export`、`GET /api/playlist/formats`。
  顺带修自动换源候选无标题门槛会播错歌的问题（见真实验证）。
- **前端包**（`frontend/default`）：工具栏新增粘贴链接/ID 导入、导入文件、
  导出歌单入口；导入后曲目进现有列表，点播走现有 play-url fallback
  取链/换源；纯 ID 时用上方已选平台。
- **JS SDK**（`packages/music-core-js`）：`importPlaylist` /
  `importPlaylistFile` / `exportPlaylist` + Playlist 新字段，tsc 构建通过。

## 真实验证（2026-12-27 实跑，非 mock）

真实公开歌单导入（ignored 测试 `real_import_public_playlists` + 宿主 API 各跑一遍，结果一致）：

```
[wy] 《周杰伦-Jay 『网易云精选』》创建者=Buradarrr 曲目 146 首
  屋顶 - 周杰伦、温岚、吴宗宪 id=5257138 musicInfo.songmid=5257138
[tx] 《默认收藏》创建者=Lucifer 曲目 3 首
  我们没有在一起 - 刘若英 id=004EkUyf2jSgJI musicInfo.songmid="004EkUyf2jSgJI"
[kg] 《周杰伦必听热歌｜播放属于我们的青春记忆》创建者=酷乐推荐 曲目 194 首
  反方向的钟 - 周杰伦 id=A6049AAB184A305CAA906C6BBB8E8233 musicInfo.songmid=158966
[kw] 《终于等到周杰伦，说好不哭你今天哭了吗？》创建者=adbcfdc 曲目 177 首
  最伟大的作品 - 周杰伦 id=226543302 musicInfo.songmid="226543302"
[mg] 导入失败（见下）
```

宿主 API 端到端（真实启动 music-host-web 后 curl 级调用）：

- wy 分享文案、tx 链接、kg 链接、kw 链接、tx 分享链
  （i.y.qq.com/taoge）、纯 ID+平台：全部 HTTP 200，曲目数与上一致。
- 纯 ID 无平台：HTTP 400「纯 ID 771905815 无法判断平台，请指定平台…」。
- 单曲链接：HTTP 400「这是网易云的单曲链接，不是歌单链接；插件导入也未成功（…）」。
- 本地文件往返：wy 歌单导出 198380 bytes → import-file 导回 146 首，
  歌单对象与原对象完全一致，再导出内容逐字一致。
- 插件 importPlaylist：导入 archive.org 真实条目
  `insubCDR02c_-_PLAISTOW_...` 得 8 首曲目；首曲点播
  play-url?fallback=1 取链成功，音频流 Range 探测 206 audio/flac。
- 平台曲目点播：无用户取链插件时如实失败并列明每次尝试
  （搜索层不取链 + 示例洛雪脚本只声明 local）。验证中发现旧换源逻辑
  会把 QQ 歌单曲目换到无关条目播错歌，已加标题匹配门槛
  （归一化后相等/互为包含才算候选），修后宁可明示失败不播错；
  插件歌单曲目点播不受影响。
- 前端页面含导入入口（importInput/importBtn/importFileBtn/exportBtn
  及 /api/playlist/import 调用）已核对；未做浏览器截图验证（如实标注）。

`cargo test` 全 workspace 通过（music-core 10、plugin-musicfree 22、
search-platforms 18，其余 crate 一并绿；真实网络用例为 ignored，
手动 `--ignored` 实跑通过，四平台通、咪咕按预期明示失败）。

## 未通 / 未验证（如实标注）

- **咪咕歌单导入未通**：链接/ID 可识别，但公开接口实测不可用——
  `resourceinfo.do`（resourceType=2021）返回空 success，
  `musicListContent.do` 返回 code=299996「路由请求不支持」，
  search_all 歌单搜索同样空返回（与搜索层复验结论一致）。
  代码保留两种已知响应形态的解析（离线合成 fixture 验证字段映射，
  不冒充真实返回），接口恢复即可用；当前导入明确报错并提示改用
  MusicFree 插件 importPlaylist 或本地歌单文件。
- **短链跳转无真实样本验证**：163cn.tv 等短链需要真实分享生成，
  本轮没有可用样本；重定向跟随+落地解析逻辑已实现并有离线解析测试，
  tx 分享链（i.y.qq.com，本身带 ID）真实导入已验证。
- 酷狗 gcid 新版歌单链接未支持（明确报错，见上）。
- QQ 歌单分页（song_begin）只在 3 首歌单上验证了单页路径，
  大歌单分页未真实验证；代码有去重与无新增即停的保护。
