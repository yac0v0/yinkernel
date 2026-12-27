# music-core-js

音乐内核宿主 HTTP API 的 TypeScript 客户端。零运行时依赖，用全局
`fetch`（Node 18+ / 浏览器 / Deno / Bun）。

对接 `examples/host-web` 的实际端点：

| 方法 | 端点 |
|---|---|
| `search(q, {limit, platform})` | `GET /api/search` |
| `playUrl(song, {fallback})` | `GET /api/play-url` |
| `lyric(song)` | `GET /api/lyric` |
| `sources()` | `GET /api/sources` |
| `plugins()` | `GET /api/plugins` |
| `subscribePlugin(url, name?)` | `POST /api/plugins/subscribe` |
| `checkPluginUpdates()` | `POST /api/plugins/check-updates` |

```ts
import { MusicCoreClient } from "music-core-js";

const client = new MusicCoreClient("http://127.0.0.1:8765");
const { songs, errors } = await client.search("jazz piano", { limit: 10 });
const { url } = await client.playUrl(songs[0], { fallback: true }); // 自动换源
```

`Song.extra` 是不透明扩展袋子：把整首 Song 原样传回 `playUrl`/`lyric`，
插件埋的字段不丢。宿主返回非 2xx 时抛 `MusicCoreError`（带 `status`）。

构建：`npm install && npm run build`（typescript 只是 devDependency）。
真实验证：先起宿主 `cargo run -p music-host-web -- 8791`，
再 `node examples/verify.mjs`。
