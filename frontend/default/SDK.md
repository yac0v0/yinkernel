# 前端包约定

前端包 = `manifest.json` + 网页文件 + `tokens.json`（布局数值）。
宿主把前端包静态托管（Web）或打包进 App（Tauri），前端只调宿主 API：

```
GET /api/sources                          -> {sources: string[]}
GET /api/search?q=关键词&limit=10          -> {songs: Song[], errors: [{source,error}]}
GET /api/play-url?song=<Song JSON>        -> {url}
GET /api/lyric?song=<Song JSON>           -> {lyric: {song_id, lines:[{time_ms,text,translation}]} | null}
```

Song：`{id, source, title, artist, album, duration_secs, cover_url, extra}`，
整首原样传回 play-url/lyric，extra 扩展字段不丢。

换包即换样子，宿主不用重新编译。AI 改样式按本约定生成新包，
宿主校验接口调用后预览启用，可回退。接入说明见docs/HOST-INTEGRATION.md。

状态：默认包已可运行（真搜真播），宿主示例 examples/host-web。
