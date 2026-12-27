// 示例 MusicFree 风格插件：对接 Archive.org（合法免费曲库），证明插件链路通。
// 原型约定：插件用宿主注入的 hostFetch(url) 同步取文本，search 返回歌曲数组。
// 真实 MusicFree 插件是 async + axios 风格，兼容垫片是下一阶段工作。
module.exports = {
  platform: "Archive.org (plugin)",
  version: "0.1.0",
  search: function (query) {
    var q = encodeURIComponent("(" + query + ") AND mediatype:audio");
    var url = "https://archive.org/advancedsearch.php?q=" + q +
      "&fl[]=identifier&fl[]=title&fl[]=creator&rows=5&output=json";
    var data = JSON.parse(hostFetch(url));
    return data.response.docs.map(function (d) {
      return {
        id: d.identifier,
        title: Array.isArray(d.title) ? d.title[0] : (d.title || d.identifier),
        artist: Array.isArray(d.creator) ? d.creator.join(", ") : (d.creator || "Unknown"),
        album: null
      };
    });
  }
};
