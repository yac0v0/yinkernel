/*!
 * @name Archive.org取链
 * @description 自写洛雪格式示例脚本，对接 Archive.org 免费曲库，只取链
 * @version 0.1.0
 * @author music-core
 * @homepage https://archive.org
 */
// 严格按洛雪音源脚本格式：元数据注释在文件头、事件总线、lx.request 取链。
// 声明 local 伪源（musicUrl/lyric/pic），musicInfo.id 为 Archive.org identifier。
const { EVENT_NAMES, on, send, request, utils } = globalThis.lx;

on(EVENT_NAMES.request, ({ source, action, info }) => {
  return new Promise((resolve, reject) => {
    const id = info.musicInfo && (info.musicInfo.id || info.musicInfo.songmid);
    if (!id) return reject(new Error('musicInfo 缺少 id'));
    if (action === 'pic') {
      return resolve('https://archive.org/services/img/' + id);
    }
    if (action === 'lyric') {
      return resolve({ lyric: '' });
    }
    // musicUrl：查 metadata 挑音频文件；顺带用 md5/buffer 验证 utils 可用
    const tag = utils.crypto.md5(id);
    const buf = utils.buffer.from(tag, 'utf8');
    if (utils.buffer.bufToString(buf, 'utf8') !== tag) return reject(new Error('buffer 异常'));
    request('https://archive.org/metadata/' + id, { method: 'GET', timeout: 30000 }, (err, resp, body) => {
      if (err) return reject(err);
      const files = (body && body.files) || [];
      const exts = ['.mp3', '.ogg', '.flac', '.m4a', '.wav', '.opus'];
      let picked = null;
      for (const ext of exts) {
        picked = files.find(f => f.name && f.name.toLowerCase().endsWith(ext)
          && !f.name.toLowerCase().includes('_sample'));
        if (picked) break;
      }
      if (!picked) return reject(new Error('该条目没有可播放音频文件'));
      resolve('https://archive.org/download/' + id + '/' + encodeURIComponent(picked.name));
    });
  });
});

send(EVENT_NAMES.inited, {
  openDevTools: false,
  sources: {
    local: {
      type: 'music',
      actions: ['musicUrl', 'lyric', 'pic'],
      qualitys: ['128k', '320k', 'flac', 'flac24bit'],
    },
  },
});
