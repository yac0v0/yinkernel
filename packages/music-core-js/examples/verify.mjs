// 真实验证：连真实宿主（先 cargo run -p music-host-web -- 8791）跑搜索+取链。
// 用法: node examples/verify.mjs [baseUrl] [关键词]
import { MusicCoreClient } from "../dist/index.js";

const baseUrl = process.argv[2] ?? "http://127.0.0.1:8791";
const query = process.argv[3] ?? "jazz piano";
const client = new MusicCoreClient(baseUrl);

const sources = await client.sources();
console.log("sources:", JSON.stringify(sources.sources));
console.log("detail:", JSON.stringify(sources.detail));

const result = await client.search(query, { limit: 5, platform: "archive.org" });
console.log(`search "${query}" -> ${result.songs.length} songs, errors=${JSON.stringify(result.errors)}`);
for (const s of result.songs) {
  console.log(`  [${s.source}] ${s.title} — ${s.artist} (id=${s.id})`);
}
if (result.songs.length === 0) {
  console.error("FAIL: 搜索无结果");
  process.exit(1);
}

// 个别 Archive.org 条目无音频文件会 502，逐首试到能播的（也覆盖错误路径）
let first = null;
let play = null;
for (const song of result.songs) {
  try {
    play = await client.playUrl(song);
    first = song;
    break;
  } catch (e) {
    console.log(`playUrl 失败（换下一首）: [${e.status}] ${e.message}`);
  }
}
if (!play || !play.url.startsWith("http")) {
  console.error("FAIL: 全部取链失败");
  process.exit(1);
}
console.log("playUrl:", play.url);

const lyric = await client.lyric(first);
console.log("lyric:", lyric.lyric ? `${lyric.lyric.lines.length} lines` : "null（该源无歌词）");

const plugins = await client.plugins();
console.log("plugins: subscriptions=", plugins.subscriptions.length, "installed=", plugins.installed.length);
console.log("OK");
