// 自写真实格式 MusicFree 插件（验证兼容层用，非第三方插件）。
// 严格按真实格式：CommonJS + async + require 内置包（axios/cheerio/crypto-js）。
// 音源：Archive.org 免费曲库（搜索/取链）+ LRCLIB 公开歌词 API。
const axios = require("axios");
const cheerio = require("cheerio");
const CryptoJS = require("crypto-js");

const http = axios.create({ timeout: 15000 });

module.exports = {
  platform: "Archive.org (real-format)",
  author: "music-core",
  version: "0.1.0",
  supportedSearchType: ["music"],

  async search(query, page, type) {
    const resp = await http.get("https://archive.org/advancedsearch.php", {
      params: {
        q: `(${query}) AND mediatype:audio`,
        "fl[]": "identifier",
        rows: 5,
        page: page || 1,
        output: "json",
      },
    });
    // axios params 不支持同名数组展开时 fl 只剩一个，标题改从详情页 cheerio 解析
    const docs = resp.data.response.docs;
    const data = [];
    for (const d of docs.slice(0, 5)) {
      let title = d.identifier;
      let artist = "Unknown";
      try {
        const pageHtml = await http.get(`https://archive.org/details/${d.identifier}`);
        const $ = cheerio.load(pageHtml.data);
        const t = $("meta[property='og:title']").attr("content");
        if (t) title = t.replace(/\s*:\s*[^:]*:\s*Free Download.*$/i, "").trim() || title;
        const creator = $("meta[name='creator']").attr("content");
        if (creator) artist = creator;
      } catch (e) {
        // 详情页失败不拖垮搜索
      }
      data.push({
        id: d.identifier,
        title,
        artist,
        // 扩展字段：取链时靠它校验 extra 透传
        mfHash: CryptoJS.MD5(d.identifier).toString(),
      });
    }
    return { isEnd: true, data };
  },

  async getMediaSource(musicItem, quality) {
    if (!musicItem.mfHash) throw new Error("extra 字段未透传");
    // 歌单导入的曲目带 fileName，直接取该文件
    if (musicItem.fileName) {
      return {
        url: `https://archive.org/download/${musicItem.id}/${encodeURIComponent(musicItem.fileName)}`,
        quality,
        maxAge: 3600,
      };
    }
    const resp = await http.get(`https://archive.org/metadata/${musicItem.id}`);
    const files = resp.data.files || [];
    const audio = files
      .filter((f) => /\.(mp3|ogg|flac|m4a|wav|opus)$/i.test(f.name))
      .sort((a, b) => (a.name.endsWith(".mp3") ? 0 : 1) - (b.name.endsWith(".mp3") ? 0 : 1));
    if (!audio.length) return null;
    return {
      url: `https://archive.org/download/${musicItem.id}/${encodeURIComponent(audio[0].name)}`,
      quality,
      maxAge: 3600,
    };
  },

  // 链接导入歌单：archive.org/details/<identifier> 的音频文件列表即曲目
  async importPlaylist(urlLike) {
    const m = String(urlLike).match(/archive\.org\/(?:details|download)\/([^/?#]+)/);
    const identifier = m ? decodeURIComponent(m[1]) : String(urlLike).trim();
    if (!identifier || /[\s/]/.test(identifier)) {
      throw new Error("只认 archive.org/details/<identifier> 链接或 identifier");
    }
    const resp = await http.get(`https://archive.org/metadata/${identifier}`);
    const meta = resp.data.metadata || {};
    const files = (resp.data.files || [])
      .filter((f) => /\.(mp3|ogg|flac|m4a|wav|opus)$/i.test(f.name));
    if (!files.length) throw new Error(`Archive.org 条目 ${identifier} 没有音频文件`);
    const creator = Array.isArray(meta.creator) ? meta.creator.join("、") : (meta.creator || "Unknown");
    return {
      id: identifier,
      title: meta.title || identifier,
      artwork: `https://archive.org/services/img/${identifier}`,
      musicList: files.map((f) => ({
        id: identifier,
        title: (f.title || f.name.replace(/\.[^.]+$/, "")).trim(),
        artist: creator,
        duration: f.length ? Math.round(parseFloat(f.length)) : undefined,
        fileName: f.name,
        mfHash: CryptoJS.MD5(identifier + "/" + f.name).toString(),
      })),
    };
  },

  async getLyric(musicItem) {
    try {
      const resp = await http.get("https://lrclib.net/api/get", {
        params: { artist_name: musicItem.artist, track_name: musicItem.title },
        validateStatus: (s) => s < 500,
      });
      if (resp.status === 200 && resp.data && resp.data.syncedLyrics) {
        return { rawLrc: resp.data.syncedLyrics };
      }
    } catch (e) {
      // 无歌词不算失败
    }
    return null;
  },
};
