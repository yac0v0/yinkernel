# 咪咕歌单尾巴补测报告

日期：2026-12-29。背景：2026-12-27 歌单导入轮次里咪咕未通（见
PLAYLIST-IMPORT-REPORT.md「未通 / 未验证」），当时试的是旧接口。
本轮换 v5 网页版同款接口实测，**已通并修复**，不是只标注。

## 接口实测（匿名、无登录 Cookie，只查元数据）

| 接口 | 结果 |
|---|---|
| `GET app.c.nf.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do?needSimple=01&resourceType=2021&resourceId=`（旧） | 2026-12-27 实测空 success，弃用 |
| `GET app.c.nf.migu.cn/MIGUM3.0/v1.0/content/musicListContent.do?musicListId=`（旧） | 2026-12-27 实测 code=299996「路由请求不支持」，弃用 |
| `GET m.music.migu.cn/migumusic/h5/playlist/info?songListId=` / `playlist/list`（旧 H5） | 2026-12-29 实测 301 跳 `m.music.migu.cn/v5`，已下线 |
| `GET app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0?pageNo=&pageSize=50&playlistId=`（v5 同款） | ✅ 200，`code=000000`，`data.totalCount` + `data.songList[]`，曲目字段与 app.u 搜索同形（songName/singerList/album/duration 秒/img1-3/audioFormats/contentId/copyrightId/lrcUrl） |
| `GET app.c.nf.migu.cn/resource/playlist/v2.0?playlistId=`（v5 同款） | ✅ 200，`data.title/summary/imgItem.img/ownerName/musicNum` |

接口形态参考开源项目 musicdl 的咪咕歌单解析实现（只学接口形态，
代码为本项目自写）；请求头只需普通浏览器 UA + Referer
`https://music.migu.cn/v5/`，实测无需任何 Cookie。

关键行为（均实测）：

- 曲目接口 `pageSize` 服务端封顶 50：传 200 仍只回 50，必须逐页拉。
  歌单 135765874 共 163 首，pageNo=1/2/4 分别回 50/50/13 首。
- 不存在 ID（999999999）返回 `code=000000` 但 `totalCount=0`、
  空 `songList`——不能当成功，代码按空曲目明确报错
  「歌单不存在、私有、已下架或为空歌单」。
- v5 分享链是 hash 路由
  `music.migu.cn/v5/#/playlist?playlistId=228114498&playlistType=ordinary`
  （`playlistType=create` 为自建歌单），链接解析已覆盖
  （含旧 `songListId` 参数与 v3 路径形态）。

## 代码改动（`crates/search-platforms/src/playlist.rs`）

- `fetch_mg_playlist` 改走 v5 两接口：曲目逐页拉（每页 50，上限
  1000 首，整页首尾 contentId 重复即停防死循环），元数据接口补
  歌单名/封面/简介/创建者；元数据失败不整单失败，标题退回
  「咪咕歌单 {id}」；曲目为空明确报错并提示插件/本地文件兜底。
- `parse_mg_playlist` 新增 v5 `data.songList` 形态（旧
  songItems/contentList 形态保留兼容），singerList/img1-3/
  audioFormats/mrcUrl 透传给 `parse_mg` 复用搜索层映射，
  曲目带齐洛雪 musicInfo（copyrightId/contentId/types 等）。
- 链接解析新增 `songListId` 参数；v5 hash 路由本已由
  fragment query 解析覆盖，补了回归测试。
- ignored 真实测试 `real_import_public_playlists` 改为五平台
  必须全通，咪咕用 v5 链接并断言分页拉全（>50 首）+ 创建者/封面。

## 真实验证（2026-12-29 实跑，非 mock）

```
[mg] 《周杰伦精品歌单大全》创建者=Some("阿健诶") 曲目 163 首，前 3 首:
  Mojito - 周杰伦 id=6005479Z069
  我是如此相信 (电影《天火》主题曲) - 周杰伦 id=60054704118
  说好不哭 (With 五月天阿信) - 周杰伦 id=6005479Z068
（同轮 wy 145 / tx 3 / kg 194 / kw 177 首，五平台全通）
```

宿主 API 端到端（真实启动 music-host-web 后 POST
`/api/playlist/import`）：

- v5 链接 `playlistId=228114498`：HTTP 200，
  《周杰伦｜那些年单曲循环的热门》创建者=咪咕音乐官方账号，
  50 首，首曲《晴天》- 周杰伦。
- 不存在 ID `mg:999999999`：明确报错「没有可导入的曲目：
  接口返回空曲目列表（歌单不存在、私有、已下架或为空歌单…）」。

`cargo test --workspace` 全绿（59 passed / 10 ignored）；
search-platforms 离线 18 passed，含新增 v5 形态 fixture
（按真实响应裁剪字段，只验映射）与 v5 链接解析。

## 未验证（如实标注）

- 咪咕短链（c.migu.cn）无真实样本，仍走通用重定向跟随逻辑，
  未真实验证（与其它平台短链同一状态）。
- 私有歌单只验证了「不存在 ID 返回空」的同形行为，
  没有真实私有歌单样本。
- 1000 首上限截断未用真实超大歌单验证（163 首分页已验证）。
- 曲目点播仍走用户导入插件取链，本轮只验元数据导入，
  未验咪咕曲目经洛雪脚本取链播放。
