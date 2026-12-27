# 多语言绑定报告（2026-12-27）

三套绑定全部真实验证通过：JS/TS（连真实宿主）、C ABI（cc 链接真实调用）、
Python（ctypes 真实调用），搜索与取链都打的是 Archive.org 真实接口。
没建仓库、没 push；没动 crates/search-platforms。

## 1) JS/TS 包 packages/music-core-js

- `src/index.ts`：类型齐全（Song/Playlist/Lyric/LyricLine/SearchResult/
  PlayUrlResult/PlayAttempt/SourceInfo/SourcesResult/PluginsResult/
  ImportOutcome/UpdateInfo 等，与 host-web 实际返回形态逐字段对齐，
  如 SourceInfo.label 可为 null、playUrl 的 song/switched/attempts
  仅 fallback 时返回）。
- `MusicCoreClient` 封装宿主全部 7 个端点：search（limit/platform）、
  playUrl（fallback 自动换源）、lyric、sources、plugins、
  subscribePlugin、checkPluginUpdates；非 2xx 抛 MusicCoreError（带 status）。
- 零运行时依赖（全局 fetch，Node 18+/浏览器）；typescript 只是 devDependency。
  `npm install && npm run build`（tsc）真实构建出 dist/index.js + dist/index.d.ts。

真实验证：宿主 `MUSIC_PLATFORM_SEARCH=0 ./target/debug/music-host-web 8791`
（关平台搜索层是宿主自带开关，避免国内接口超时拖慢；音源仍有
archive.org + 示例 MusicFree 插件 + 洛雪脚本 3 个），
Node 进程跑 `node examples/verify.mjs http://127.0.0.1:8791 "jazz piano"`：

```
sources: ["archive.org","Archive.org (real-format)","lx:Archive.org取链"]
detail: [{"label":null,"lyric":true,"name":"archive.org","playUrl":true,"search":true},{"label":null,"lyric":true,"name":"Archive.org (real-format)","playUrl":true,"search":true},{"label":null,"lyric":false,"name":"lx:Archive.org取链","playUrl":true,"search":false}]
search "jazz piano" -> 5 songs, errors=[]
  [archive.org] Sentimental Journey — Ollan Bell (id=Prodabiertas)
  [archive.org] El Oh El, I'm JK: Art Bell, The Founding of Comedy Central — The Unladylike Lounge (id=2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de)
  [archive.org] Dave Brubeck — Desert Island Discs: Fragment Archive 1942-1959 (id=ehkncnbax8qzvua7wf1wrg8szarbm3bfy9kvrx4r)
  [archive.org] 102526 - Blotchouts (Butthole Surfers Tribute Set) - MILF HAUS Halloween Show — Blotchouts (id=102526-blotchouts-butthole-surfers-tribute-set-milf-haus-halloween-show)
  [archive.org] G.R.N. MUSIC - Surreal Dream Sequence (soundscape) — Greg R Norton (GRN MUSIC, GRN PODCASTS) (id=g.-r.-n.-music-surreal-dream-sequence)
playUrl 失败（换下一首）: [502] 该条目没有可播放音频文件: Prodabiertas
playUrl: https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3
lyric: null（该源无歌词）
plugins: subscriptions= 0 installed= 0
OK
```

注：第一首取链 502 是 Archive.org 条目本身无音频文件（已知问题），
验证脚本逐首换到能播的，顺带覆盖了错误路径。

## 2) C ABI crates/music-core-ffi

- cdylib + staticlib + rlib，已加入 workspace members；
  手写头文件 `include/music_core.h`。
- 接口：music_core_create/destroy、music_core_search、
  music_core_play_url、music_core_lyric、music_core_sources、
  music_core_free_string、music_core_version。JSON 进出；
  失败返回 {"error": "..."}；返回字符串必须用 music_core_free_string
  释放；全部入口 catch_unwind，panic 不穿过 FFI 边界；
  句柄自带 tokio runtime，同步阻塞，多线程共用安全（destroy 除外）。
- 默认音源只有 Archive.org 原生源。平台搜索层/插件组装仍走 Rust 宿主；
  FFI 后续可加 music_core_add_* 扩展，不破坏现有 ABI（如实标注：这是
  当前边界，不是已实现）。
- 单元测试 3 个（创建/音源/销毁、NULL 与非法入参返回 error JSON、版本）。

真实验证：`cargo build -p music-core-ffi` 后 cc 链接
`examples/c_demo.c` 运行（对 Archive.org 真实搜索+取链）：

```
cc crates/music-core-ffi/examples/c_demo.c -I crates/music-core-ffi/include \
   -L target/debug -lmusic_core_ffi -Wl,-rpath,"$PWD/target/debug" -o /tmp/music_c_demo
/tmp/music_c_demo "jazz piano"
```

```
music-core-ffi version: 0.1.0
sources: {"sources":["archive.org"]}
search "jazz piano": {"errors":[],"query":"jazz piano","songs":[{"album":null,"artist":"Ollan Bell","cover_url":"https://archive.org/services/img/Prodabiertas","duration_secs":null,"extra":null,"id":"Prodabiertas","source":"archive.org","title":"Sentimental Journey"},{"album":null,"artist":"The Unladylike Lounge","cover_url":"https://archive.org/services/img/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de","duration_secs":null,"extra":null,"id":"2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de","source":"archive.org","title":"El Oh El, I'm JK: Art Bell, The Founding of Comedy Central"},{"album":null,"artist":"Desert Island Discs ...(截断显示)
song[0]: {"album":null,"artist":"Ollan Bell","cover_url":"https://archive.org/services/img/Prodabiertas","duration_secs":null,"extra":null,"id":"Prodabiertas","source":"archive.org","title":"Sentimental Journey"}
play_url: {"error":"该条目没有可播放音频文件: Prodabiertas"}
song[1]: {"album":null,"artist":"The Unladylike Lounge","cover_url":"https://archive.org/services/img/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de","duration_secs":null,"extra":null,"id":"2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de","source":"archive.org","title":"El Oh El, I'm JK: Art Bell, The Founding of Comedy ...
play_url: {"url":"https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3"}
lyric: {"lyric":null}
OK
```

## 3) Python 绑定 packages/music-core-py

- `music_core/__init__.py`：ctypes 薄封装 C ABI，零第三方依赖；
  MusicCore 类（with 语句、close），search/play_url/lyric/sources/version；
  失败抛 MusicCoreError。找库顺序：lib_path 参数 > MUSIC_CORE_LIB >
  仓库 target/release、target/debug。pyproject.toml 已备（未发布）。
- 同步阻塞调用；异步需求自己丢线程池（如实标注）。

真实验证：`python3 examples/verify.py "jazz piano"`：

```
version: 0.1.0
sources: {'sources': ['archive.org']}
search "jazz piano" -> 5 songs, errors=[]
  [archive.org] Sentimental Journey — Ollan Bell (id=Prodabiertas)
  [archive.org] El Oh El, I'm JK: Art Bell, The Founding of Comedy Central — The Unladylike Lounge (id=2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de)
  [archive.org] Dave Brubeck — Desert Island Discs: Fragment Archive 1942-1959 (id=ehkncnbax8qzvua7wf1wrg8szarbm3bfy9kvrx4r)
  [archive.org] 102526 - Blotchouts (Butthole Surfers Tribute Set) - MILF HAUS Halloween Show — Blotchouts (id=102526-blotchouts-butthole-surfers-tribute-set-milf-haus-halloween-show)
  [archive.org] G.R.N. MUSIC - Surreal Dream Sequence (soundscape) — Greg R Norton (GRN MUSIC, GRN PODCASTS) (id=g.-r.-n.-music-surreal-dream-sequence)
play_url 失败（换下一首）: 该条目没有可播放音频文件: Prodabiertas
play_url: https://archive.org/download/2zkspkdmf0piunqh7dtimoqyixd6gj0dckjpo8de/ruee3fxs224a87x-asset_3b4087e09f2486a3a5e0ebeed9785a08.mp3
lyric: None
OK
```

## cargo test（全 workspace）

全过：31 passed / 0 failed / 4 ignored（ignored 是既有的联网/插件
真实测试，非本次新增）。各 crate：music-core 8、music-core-ffi 3（新增）、
plugin-lx 5、plugin-musicfree 7、search-platforms 7、source-local 1，
其余 0（cli/host-web/source-archive 仅 ignored 或无单测）。

## 文件清单

- packages/music-core-js/：src/index.ts、package.json、tsconfig.json、
  dist/（已构建）、examples/verify.mjs、README.md、.gitignore
- crates/music-core-ffi/：Cargo.toml、src/lib.rs、include/music_core.h、
  examples/c_demo.c、README.md；根 Cargo.toml members 已加
- packages/music-core-py/：music_core/__init__.py、pyproject.toml、
  examples/verify.py、README.md
