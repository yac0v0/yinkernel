// @baka-provider 2
// 自写严格格式 Baka V2 Provider（验证运行契约用，非第三方插件）。
// 规范：首行标记 + module.exports={manifest,handlers}，handler (request, sdk)，
// capabilities 声明式，统一分页 {items,nextCursor}，无 require/fetch/Buffer。
// 音源：Archive.org 免费曲库（搜索/取链）+ LRCLIB 公开歌词 API。
module.exports = {
  manifest: {
    apiVersion: 2,
    kind: "provider",
    id: "org.yinkernel.archive",
    sourceId: "archive.v1",
    name: "Archive.org (Baka V2)",
    author: "music-core",
    version: "1.0.0",
    description: "Archive.org 免费曲库，自写契约验证插件",
    capabilities: ["search", "media.resolve", "lyrics.get"],
    supportedSearchType: ["music"],
    supportedQualities: ["mp3"],
    userVariables: [
      { key: "baseUrl", name: "服务地址", hint: "Archive.org 地址",
        defaultValue: "https://archive.org" }
    ]
  },
  handlers: {
    async search(request, sdk) {
      if (request.kind !== "music")
        throw new Error("不支持的搜索类型 " + request.kind);
      const base = sdk.settings.baseUrl || "https://archive.org";
      const url = base + "/advancedsearch.php?q=" +
        encodeURIComponent("(" + request.query + ") AND mediatype:audio") +
        "&fl[]=identifier&fl[]=title&fl[]=creator&rows=" + request.limit +
        "&page=1&output=json";
      const resp = await sdk.http.request({ url, responseType: "json", timeoutMs: 15000 });
      if (resp.status < 200 || resp.status >= 300)
        throw Object.assign(new Error("Archive.org HTTP " + resp.status),
          { code: "temporary_unavailable" });
      const docs = (resp.body.response && resp.body.response.docs) || [];
      await sdk.storage.set("lastQuery", request.query);
      const items = docs.map((d) => ({
        id: d.identifier,
        type: "music",
        title: sdk.text.decodeHtml(String(d.title || d.identifier)),
        artist: Array.isArray(d.creator) ? d.creator.join(" / ") : (d.creator || "Unknown"),
        // 扩展字段透传校验：取链时靠它确认实体未被改写
        bakaHash: sdk.crypto.hash("sha256", sdk.bytes.encode(d.identifier))
      }));
      sdk.log.info("baka search", request.query, items.length);
      return { items, nextCursor: null, total: items.length };
    },
    media: {
      async resolve(request, sdk) {
        const entity = request.entity;
        if (!entity.bakaHash) throw new Error("实体扩展字段未透传");
        const base = sdk.settings.baseUrl || "https://archive.org";
        const resp = await sdk.http.request({
          url: base + "/metadata/" + encodeURIComponent(entity.id),
          responseType: "json", timeoutMs: 15000
        });
        const files = (resp.body.files || [])
          .filter((f) => /\.(mp3|ogg|flac|m4a|wav|opus)$/i.test(f.name))
          .sort((a, b) => (a.name.endsWith(".mp3") ? 0 : 1) - (b.name.endsWith(".mp3") ? 0 : 1));
        if (!files.length)
          throw Object.assign(new Error("该条目无音频文件"), { code: "track_unavailable" });
        return {
          url: base + "/download/" + entity.id + "/" + encodeURIComponent(files[0].name),
          quality: "mp3"
        };
      }
    },
    lyrics: {
      async get(request, sdk) {
        const e = request.entity;
        const resp = await sdk.http.request({
          url: "https://lrclib.net/api/get?artist_name=" +
            encodeURIComponent(e.artist || "") + "&track_name=" +
            encodeURIComponent(e.title || ""),
          responseType: "json", timeoutMs: 15000
        });
        if (resp.status === 200 && resp.body && resp.body.syncedLyrics)
          return { rawLrc: resp.body.syncedLyrics };
        return null;
      }
    }
  }
};
