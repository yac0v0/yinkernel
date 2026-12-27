// 自写严格格式 Ceru v2 单文件插件（验证运行契约用，非第三方插件）。
// 规范：exports.manifest（manifestVersion 2，modules/contributes/permissions）+
// exports.activate(ctx)，provider 旧式顶层方法 search/resolve/lyrics，
// ctx.http.request 低层接口 + permissionKey。
// 音源：Archive.org 免费曲库 + LRCLIB 公开歌词 API。
exports.manifest = {
  manifestVersion: 2,
  id: "org.yinkernel.archive.v2",
  name: "Archive.org (Ceru v2)",
  version: "1.0.0",
  author: "music-core",
  engines: { hostApi: "^2.0.0", logicRuntime: "ceru-js@1" },
  modules: { logic: { entry: "logic.main" } },
  contributes: {
    providers: [{
      id: "archive",
      name: "Archive.org",
      protocols: ["music.search@1", "music.resolve@1", "music.lyrics@1"],
      qualities: ["mp3"]
    }]
  },
  permissions: [
    { key: "network", name: "network.request", reason: "访问 Archive.org 与 LRCLIB" }
  ],
  config: { rows: 5 }
};

exports.activate = async function (ctx) {
  const config = await ctx.config.get();
  ctx.providers.register("archive", {
    async search(request, operation) {
      const url = "https://archive.org/advancedsearch.php?q=" +
        encodeURIComponent("(" + request.query + ") AND mediatype:audio") +
        "&fl[]=identifier&fl[]=title&fl[]=creator&rows=" + (config.rows || 5) +
        "&page=1&output=json";
      const resp = await ctx.http.request({
        permissionKey: "network", url, method: "GET", operation, timeoutMs: 15000
      });
      if (resp.status < 200 || resp.status >= 300)
        throw new Error("Archive.org HTTP " + resp.status);
      const docs = (resp.body.response && resp.body.response.docs) || [];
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
      const resp = await ctx.http.request({
        permissionKey: "network",
        url: "https://archive.org/metadata/" + encodeURIComponent(ref.id),
        method: "GET", operation, timeoutMs: 15000
      });
      const files = ((resp.body && resp.body.files) || [])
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
      try {
        const resp = await ctx.http.request({
          permissionKey: "network",
          url: "https://lrclib.net/api/get?artist_name=" +
            encodeURIComponent(ref.artist || "") + "&track_name=" +
            encodeURIComponent(ref.title || ""),
          method: "GET", operation, timeoutMs: 15000
        });
        if (resp.status === 200 && resp.body && resp.body.syncedLyrics) {
          const lines = resp.body.syncedLyrics.split("\n").map((line) => {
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
  });
};

exports.resources = {};
