// 自写严格格式 MyGO Music 插件（验证运行契约用，非第三方插件）。
// 规范：plugin.json + ESM 导出函数（参数对象进、值/Promise 出），
// host 全局（storage/setting/t/crypto），fetch 受 permissions.network 白名单限制。
// 音源：Archive.org 免费曲库 + LRCLIB 公开歌词 API。

export function home() {
  const last = host.storage.get("lastQuery");
  return {
    title: host.t("Archive.org"),
    sections: [{
      title: last ? "Last search: " + last : "Search the free archive",
      tracks: []
    }]
  };
}

export async function search({ query, kind, offset }) {
  if (kind !== "tracks") return { tracks: [], more: false };
  const rows = Number(host.setting("rows")) || 5;
  const url = "https://archive.org/advancedsearch.php?q=" +
    encodeURIComponent("(" + query + ") AND mediatype:audio") +
    "&fl[]=identifier&fl[]=title&fl[]=creator&rows=" + rows +
    "&page=1&output=json";
  const res = await fetch(url);
  if (!res.ok) throw new Error("Archive.org HTTP " + res.status);
  const data = await res.json();
  host.storage.set("lastQuery", query);
  const docs = (data.response && data.response.docs) || [];
  return {
    tracks: docs.map((d) => ({
      id: d.identifier,
      name: d.title || d.identifier,
      artists: (Array.isArray(d.creator) ? d.creator : [d.creator || "Unknown"])
        .map((name) => ({ id: host.crypto.md5(name), name })),
      album: { id: d.identifier, name: "Archive.org" },
      duration: 0
    })),
    more: false
  };
}

export async function stream({ id, quality }) {
  const res = await fetch("https://archive.org/metadata/" + encodeURIComponent(id));
  if (!res.ok) throw new Error("Archive.org metadata HTTP " + res.status);
  const data = await res.json();
  const files = (data.files || [])
    .filter((f) => /\.(mp3|ogg|flac|m4a|wav|opus)$/i.test(f.name))
    .sort((a, b) => (a.name.endsWith(".mp3") ? 0 : 1) - (b.name.endsWith(".mp3") ? 0 : 1));
  if (!files.length) {
    const err = new Error("该条目无音频文件");
    err.code = "unavailable";
    throw err;
  }
  return {
    url: "https://archive.org/download/" + id + "/" + encodeURIComponent(files[0].name),
    type: "mp3"
  };
}

export async function lyrics({ id }) {
  // MyGO lyrics 只拿到 id；本插件把最近搜索的标题/歌手存在 storage 里对齐
  const known = host.storage.get("known:" + id) || {};
  const url = "https://lrclib.net/api/get?artist_name=" +
    encodeURIComponent(known.artist || "") + "&track_name=" +
    encodeURIComponent(known.title || id);
  const res = await fetch(url);
  if (!res.ok) return { lrc: "" };
  const data = await res.json();
  return { lrc: data.syncedLyrics || "", translation: "" };
}
