# 前端包约定

前端包 = `manifest.json` + 网页文件 + `tokens.json`（布局数值）。
宿主把前端包静态托管（Web）或打包进 App（Tauri），前端只调宿主 API：

```
GET /api/sources                          -> {sources: string[]}
GET /api/search?q=关键词&limit=10          -> {songs: Song[], errors: [{source,error}]}
GET /api/play-url?song=<Song JSON>        -> {url}
GET /api/lyric?song=<Song JSON>           -> {lyric: {song_id, lines:[{time_ms,text,translation}]} | null}
POST /api/playlist/import {input, platform?} -> {playlist: Playlist, via}（分享链接/短链/纯ID；识别不了交插件 importPlaylist）
POST /api/playlist/import-file {content}  -> {playlist, via}（本地歌单文件）
POST /api/playlist/export {playlist}      -> {filename, content}（本地歌单文件，往返一致）
```

Playlist：`{id, source, title, cover_url, description, creator, songs: Song[]}`，
导入后曲目就是普通 Song 列表，点播仍走 play-url（fallback=1 取链/换源）。

Song：`{id, source, title, artist, album, duration_secs, cover_url, extra}`，
整首原样传回 play-url/lyric，extra 扩展字段不丢。

换包即换样子，宿主不用重新编译。AI 改样式按本约定生成新包，
宿主校验接口调用后预览启用，可回退。接入说明见docs/HOST-INTEGRATION.md。

状态：默认包已可运行（真搜真播），宿主示例 examples/host-web。
