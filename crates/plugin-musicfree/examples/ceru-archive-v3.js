// 自写严格格式 Ceru v3 单文件插件（验证运行契约用，非第三方插件）。
// 规范：exports.manifest（manifestVersion 3，provides/uses）+ exports.activate(ctx)，
// ctx.providers.register(id, { tracks: { search, resolve, lyrics } })，
// ResolveResult 结构化返回，歌词 crlyric 结构，权限声明后联网。
// 音源：Archive.org 免费曲库 + LRCLIB 公开歌词 API。
exports.manifest = {
  manifestVersion: 3,
  id: "org.yinkernel.archive",
  name: "Archive.org (Ceru v3)",
  version: "1.0.0",
  author: "music-core",
  description: "Archive.org 免费曲库，自写契约验证插件",
  engines: { hostApi: "^3.0.0", logicRuntime: "ceru-js@1" },
  entry: { logic: { module: "logic.main" } },
  provides: {
    providers: [{
      id: "archive",
      name: "Archive.org",
      protocols: ["music.search@1", "music.resolve@1", "music.lyrics@1"],
      qualities: ["mp3"]
    }]
  },
  uses: {
    permissions: [
      { key: "archive-http", name: "network.request", reason: "访问 Archive.org 曲库" },
      { key: "lrclib-http", name: "network.request", reason: "访问 LRCLIB 歌词" }
    ]
  },
  config: { rows: 5 },
  dataSchemas: { config: 1, state: 1 }
};

exports.activate = async function (ctx) {
  const config = await ctx.config.get();
  const archive = ctx.http.create({
    baseURL: "https://archive.org",
    permissionKey: "archive-http"
  });
  const lrclib = ctx.http.create({
    baseURL: "https://lrclib.net",
    permissionKey: "lrclib-http"
  });
  ctx.log.info("Ceru v3 Archive 插件已启动", { rows: config.rows });

  ctx.providers.register("archive", {
    tracks: {
      async search(request, operation) {
        const data = await archive.get("advancedsearch.php", {
          operation,
          query: {
            q: "(" + request.query + ") AND mediatype:audio",
            "fl[]": ["identifier", "title", "creator"],
            rows: config.rows || request.limit || 5,
            page: 1,
            output: "json"
          }
        });
        const docs = (data.response && data.response.docs) || [];
        await ctx.storage.set("lastQuery", request.query);
        return {
          items: docs.map((d) => ({
            ref: { pluginId: ctx.plugin.id, providerId: "archive", kind: "track", id: d.identifier },
            title: d.title || d.identifier,
            metadata: {
              artists: Array.isArray(d.creator) ? d.creator : [d.creator || "Unknown"],
              qualities: ["mp3"]
            },
            playable: true,
            capabilities: ["music.resolve@1", "music.lyrics@1"]
          }))
        };
      },
      async resolve(ref, quality, operation) {
        const data = await archive.get("metadata/" + encodeURIComponent(ref.id), { operation });
        const files = (data.files || [])
          .filter((f) => /\.(mp3|ogg|flac|m4a|wav|opus)$/i.test(f.name))
          .sort((a, b) => (a.name.endsWith(".mp3") ? 0 : 1) - (b.name.endsWith(".mp3") ? 0 : 1));
        if (!files.length)
          return ctx.playback.failure({ code: "NOT_FOUND", message: "该条目无音频文件" });
        return {
          ok: true,
          url: "https://archive.org/download/" + ref.id + "/" + encodeURIComponent(files[0].name)
        };
      },
      async lyrics(ref, operation) {
        const title = ref.title || "";
        const artist = ref.artist || "";
        try {
          const data = await lrclib.get("api/get", {
            operation,
            query: { artist_name: artist, track_name: title }
          });
          if (data && data.syncedLyrics) {
            const lines = data.syncedLyrics.split("\n").map((line) => {
              const m = line.match(/^\[(\d+):(\d+(?:\.\d+)?)\](.*)$/);
              if (!m) return null;
              return {
                startTimeMs: Math.round((Number(m[1]) * 60 + Number(m[2])) * 1000),
                text: m[3].trim()
              };
            }).filter(Boolean);
            return { format: "crlyric", version: 1, track: ref, offsetMs: 0, lines };
          }
        } catch (e) {
          ctx.log.warn("LRCLIB 无歌词", { message: String(e && e.message || e) });
        }
        return { format: "crlyric", version: 1, track: ref, offsetMs: 0, lines: [] };
      }
    }
  });
};

exports.resources = {};
