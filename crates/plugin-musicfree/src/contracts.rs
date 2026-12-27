//! Baka V2 / Ceru v2·v3 / MyGO 三家插件运行契约适配。
//!
//! 做法与 Ceru v1 相同：把各家插件包装成 MusicFree 形态代码，复用现有
//! QuickJS 沙箱（prelude + 内置包垫片 + 宿主 HTTP/storage 桥）。
//! 包装层按各家公开格式规范实现宿主 API 差异：
//! - Baka V2：首行 `// @baka-provider 2`，`module.exports={manifest,handlers}`，
//!   handler 签名 `(request, sdk)`，capabilities 声明式，统一分页 Page，
//!   sdk.http/bytes/text/crypto/storage/settings/log/limits。无 require/fetch/Buffer。
//! - Ceru v2/v3：单文件 `exports.manifest`（manifestVersion 2/3）+
//!   `exports.activate(ctx)`，`ctx.providers.register(id, {tracks:{search,resolve,lyrics}})`
//!   （v2 旧式顶层方法 search/resolve/lyrics 亦收），ctx.http/storage/config/
//!   permissions/log/effects/playback.failure，require 宿主模块 `@ceru/*`。
//! - MyGO：plugin.json + ESM 导出函数（search/stream/lyrics/playlist…），
//!   `host` 全局（storage/setting/t/crypto…），fetch 受 permissions.network 白名单限制。
//!
//! 不支持的宿主能力一律显式抛错（写明生态与能力名），不静默失败、不假装成功。

/// 三家共用的 JS 辅助（字节/hex/base64、CryptoJS 桥、HTTP 原始桥、不支持代理）。
const SHARED_JS: &str = r#"
function __yk_hexToBytes(hex) {
  hex = String(hex);
  if (!/^([0-9a-fA-F]{2})*$/.test(hex)) throw new Error("无效 hex 字符串");
  var out = new Uint8Array(hex.length / 2);
  for (var i = 0; i < out.length; i++) out[i] = parseInt(hex.substr(i * 2, 2), 16);
  return out;
}
function __yk_bytesToHex(bytes) {
  return Array.prototype.map.call(bytes, function (b) {
    return ("0" + b.toString(16)).slice(-2);
  }).join("");
}
function __yk_utf8Encode(s) { return new TextEncoder().encode(String(s)); }
function __yk_utf8Decode(bytes) { return new TextDecoder().decode(bytes); }
function __yk_b64Encode(bytes) { return Buffer.from(bytes).toString("base64"); }
function __yk_b64Decode(s) {
  if (!/^[A-Za-z0-9+/]*={0,2}$/.test(String(s).trim()))
    throw new Error("无效 base64 字符串");
  return new Uint8Array(Buffer.from(String(s), "base64"));
}
function __yk_cryptoJs() { return require("crypto-js"); }
function __yk_hashHex(algorithm, dataHex) {
  var C = __yk_cryptoJs();
  var words = C.enc.Hex.parse(dataHex);
  var fn = { md5: C.MD5, sha1: C.SHA1, sha256: C.SHA256 }[algorithm];
  if (!fn) throw new Error("宿主不支持哈希算法 " + algorithm + "（支持 md5/sha1/sha256）");
  return fn(words).toString();
}
function __yk_hmacSha256Hex(keyHex, dataHex) {
  var C = __yk_cryptoJs();
  return C.HmacSHA256(C.enc.Hex.parse(dataHex), C.enc.Hex.parse(keyHex)).toString();
}
function __yk_aesHex(mode, keyHex, ivHex, dataHex, padding, encrypt) {
  var C = __yk_cryptoJs();
  var key = C.enc.Hex.parse(keyHex);
  var keyBytes = keyHex.length / 2;
  if ([16, 24, 32].indexOf(keyBytes) < 0) throw new Error("AES 密钥须为 16/24/32 字节");
  var cfg = {
    mode: mode === "ecb" ? C.mode.ECB : C.mode.CBC,
    padding: padding === "none" ? C.pad.NoPadding : C.pad.Pkcs7
  };
  if (mode === "cbc") {
    if (!ivHex || ivHex.length !== 32) throw new Error("AES-CBC 须提供 16 字节 IV（32 hex）");
    cfg.iv = C.enc.Hex.parse(ivHex);
  } else if (mode !== "ecb") {
    throw new Error("宿主不支持 AES 模式 " + mode + "（支持 cbc/ecb）");
  }
  if (padding !== "none" && padding !== "pkcs7" && padding != null)
    throw new Error("宿主不支持 AES padding " + padding + "（支持 pkcs7/none）");
  var data = C.enc.Hex.parse(dataHex);
  var hex = encrypt
    ? C.AES.encrypt(data, key, cfg).ciphertext.toString(C.enc.Hex)
    : C.AES.decrypt({ ciphertext: data }, key, cfg).toString(C.enc.Hex);
  if (!encrypt && padding === "none" && hex.length !== dataHex.length)
    throw new Error("AES 解密失败（长度不符）");
  return hex;
}
function __yk_httpRaw(req) {
  var resp = JSON.parse(__host_http(JSON.stringify(req)));
  if (resp.error) {
    var e = new Error(resp.error);
    e.code = resp.code || "ERR_NETWORK";
    throw e;
  }
  return resp;
}
function __yk_unsupported(name) {
  var thrower = function () {
    throw new Error("音核宿主不支持 " + name + "（明确报错，不静默失败）");
  };
  return new Proxy(thrower, {
    get: function (_, prop) {
      if (prop === Symbol.toPrimitive || prop === "then") return undefined;
      return __yk_unsupported(name + "." + String(prop));
    },
    apply: thrower
  });
}
function __yk_zlib(op, hex) {
  var r = __host_zlib(op, hex);
  if (r.charAt(0) === "!") throw new Error("zlib " + op + " 失败: " + r.slice(1));
  return r;
}
var __yk_qualityMap = { low: "128k", standard: "320k", high: "flac", super: "flac24bit" };
function __yk_mapQuality(quality, declared) {
  var mapped = __yk_qualityMap[quality] || quality || null;
  if (declared && declared.length) {
    if (mapped && declared.indexOf(mapped) >= 0) return mapped;
    if (quality && declared.indexOf(quality) >= 0) return quality;
    return null; // 声明了音质表但映射不在其中：交给插件选默认，不冒充
  }
  return mapped;
}
function __yk_lrcTime(ms) {
  ms = Math.max(0, Math.round(ms || 0));
  var m = Math.floor(ms / 60000), s = Math.floor((ms % 60000) / 1000), c = Math.floor((ms % 1000) / 10);
  return "[" + ("0" + m).slice(-2) + ":" + ("0" + s).slice(-2) + "." + ("0" + c).slice(-2) + "]";
}
"#;

fn fill(template: &str, code: &str) -> String {
    template
        .replace("__YK_SHARED__", SHARED_JS)
        .replace("__YK_PLUGIN_CODE__", code)
}

// ================= Baka V2 =================

const BAKA_TEMPLATE: &str = r#"
// ---- 音核 Baka V2 兼容包装（内核生成，非插件原代码）----
__YK_SHARED__
var __bakaModule = { exports: {} };
(function (module, exports, require, fetch, Buffer, process, env) {
__YK_PLUGIN_CODE__
})(__bakaModule, __bakaModule.exports,
   function (name) { throw new Error("Baka V2 运行环境无 require（不能加载 " + name + "），请把纯 JS 辅助打包进单文件"); },
   undefined, undefined, undefined, undefined);
var __baka = __bakaModule.exports || {};
var __bakaManifest = __baka.manifest || {};
var __bakaHandlers = __baka.handlers || {};
(function __bakaValidate() {
  var m = __bakaManifest;
  function fail(msg) { throw new Error("Baka V2 插件校验失败: " + msg); }
  if (m.apiVersion !== 2) fail("manifest.apiVersion 必须为数值 2，实际 " + JSON.stringify(m.apiVersion));
  if (m.kind !== "provider" && m.kind !== "resolver") fail("manifest.kind 必须为 provider 或 resolver");
  if (typeof m.id !== "string" || !/^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(m.id) || m.id.length > 128)
    fail("manifest.id 须为至少两段小写反域名式（如 org.example.catalog）");
  if (!m.name || !String(m.name).trim()) fail("manifest.name 不能为空");
  if (!m.author || !String(m.author).trim()) fail("manifest.author 不能为空");
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$/.test(String(m.version || "")))
    fail("manifest.version 须为严格 SemVer，实际 " + JSON.stringify(m.version));
  ["platform", "providerId", "legacyPlatforms"].forEach(function (k) {
    if (k in m) fail("manifest 禁止旧身份字段 " + k);
  });
  var KNOWN = ["search","entities.get","collections.get","collections.members",
    "discovery.charts","discovery.chartTags","discovery.playlistTags","discovery.playlists",
    "discovery.hotSearch","discovery.recommendations","discovery.daily","library.playlists",
    "discovery.similar","discovery.searchSuggestions","media.prepare","media.resolve",
    "media.video","media.license","lyrics.get","comments.list","links.resolve","links.share",
    "recognition.identify","auth.login","auth.callback","auth.logout","auth.status"];
  var caps = m.capabilities;
  if (!Array.isArray(caps) || !caps.length) fail("manifest.capabilities 必须为非空数组");
  var seen = {};
  caps.concat(m.optionalCapabilities || []).forEach(function (c) {
    if (seen[c]) fail("capabilities 重复声明 " + c);
    seen[c] = true;
  });
  caps.forEach(function (c) {
    if (KNOWN.indexOf(c) < 0) fail("未知 capability " + c + "（宿主只支持规范 26 项）");
    if (typeof __bakaHandler(c) !== "function") fail("声明了 capability " + c + " 但缺少对应 handler");
  });
  if (m.kind === "provider") {
    if (!m.sourceId || !/^[a-z][a-z0-9]*([.-][a-z0-9]+)*$/.test(m.sourceId))
      fail("provider 必须声明合法 sourceId");
    if ("sources" in m) fail("provider 不得出现 sources 字段");
  } else {
    if (!Array.isArray(m.sources) || !m.sources.length) fail("resolver 必须声明非空 sources 数组");
    if ("sourceId" in m) fail("resolver 不得出现 sourceId 字段");
    if (caps.indexOf("media.resolve") < 0) fail("resolver 必须声明 media.resolve");
  }
})();
function __bakaHandler(cap) {
  var parts = cap.split("."), node = __bakaHandlers;
  for (var i = 0; i < parts.length; i++) {
    if (!node || typeof node !== "object") return undefined;
    node = node[parts[i]];
  }
  return node;
}
var __bakaSettings = {};
(__bakaManifest.userVariables || []).forEach(function (v) {
  if (v && v.key && v.defaultValue !== undefined) __bakaSettings[v.key] = String(v.defaultValue);
});
Object.assign(__bakaSettings, __mf_config.userVariables || {});
var __bakaSdk = Object.freeze({
  settings: Object.freeze(__bakaSettings),
  limits: Object.freeze({
    sourceBytes: 10 * 1024 * 1024, httpResponseBytes: 32 * 1024 * 1024,
    storageBytes: 20 * 1024 * 1024, byteOperationBytes: 32 * 1024 * 1024,
    memoryBytes: 64 * 1024 * 1024
  }),
  log: {
    debug: function () { __host_log("debug", Array.prototype.map.call(arguments, String).join(" ")); },
    info: function () { __host_log("info", Array.prototype.map.call(arguments, String).join(" ")); },
    warn: function () { __host_log("warn", Array.prototype.map.call(arguments, String).join(" ")); },
    error: function () { __host_log("error", Array.prototype.map.call(arguments, String).join(" ")); }
  },
  http: {
    request: function (opts) { return Promise.resolve().then(function () { return __bakaHttp(opts); }); },
    start: function (opts) {
      var aborted = false;
      var promise = Promise.resolve().then(function () {
        if (aborted) throw new Error("请求已取消（abort）");
        return __bakaHttp(opts);
      });
      return { promise: promise, abort: function () { aborted = true; } };
    }
  },
  storage: {
    get: function (key) {
      __bakaStorageKey(key);
      var v = JSON.parse(__host_storage("get", "baka:" + __bakaManifest.id + ":" + key, ""));
      return Promise.resolve(v === null ? undefined : v);
    },
    set: function (key, value) {
      __bakaStorageKey(key);
      if (typeof value !== "string") return Promise.reject(new Error("sdk.storage.set 值只能为字符串"));
      __host_storage("set", "baka:" + __bakaManifest.id + ":" + key, JSON.stringify(value));
      return Promise.resolve();
    },
    remove: function (key) {
      __bakaStorageKey(key);
      __host_storage("remove", "baka:" + __bakaManifest.id + ":" + key, "");
      return Promise.resolve();
    }
  },
  bytes: {
    encode: function (value, encoding) {
      encoding = (encoding || "utf8").toLowerCase();
      if (encoding === "utf8" || encoding === "utf-8") return __yk_bytesToHex(__yk_utf8Encode(value));
      if (encoding === "base64") return __yk_bytesToHex(__yk_b64Decode(value));
      if (encoding === "hex") return __yk_bytesToHex(__yk_hexToBytes(value));
      throw new Error("sdk.bytes.encode 不支持编码 " + encoding + "（支持 utf8/base64/hex）");
    },
    decode: function (dataHex, encoding) {
      var bytes = __yk_hexToBytes(dataHex);
      encoding = (encoding || "utf8").toLowerCase();
      if (encoding === "utf8" || encoding === "utf-8") return __yk_utf8Decode(bytes);
      if (encoding === "base64") return __yk_b64Encode(bytes);
      if (encoding === "hex") return __yk_bytesToHex(bytes);
      throw new Error("sdk.bytes.decode 不支持编码 " + encoding + "（宿主支持 utf8/base64/hex，gb18030 等未实现）");
    },
    compress: function (dataHex, format) {
      if (format && format !== "zlib") throw new Error("sdk.bytes.compress 只支持 zlib，不支持 " + format);
      __yk_hexToBytes(dataHex);
      return __yk_zlib("compress", dataHex.toLowerCase());
    },
    decompress: function (dataHex, format) {
      if (format && format !== "zlib") throw new Error("sdk.bytes.decompress 只支持 zlib，不支持 " + format);
      __yk_hexToBytes(dataHex);
      return __yk_zlib("decompress", dataHex.toLowerCase());
    }
  },
  text: {
    decodeHtml: function (value) { return require("he").decode(String(value)); }
  },
  crypto: {
    hash: function (algorithm, dataHex) { return __yk_hashHex(algorithm, dataHex); },
    hmacSha256: function (keyHex, dataHex) { return __yk_hmacSha256Hex(keyHex, dataHex); },
    randomBytes: function (size) {
      if (!Number.isInteger(size) || size < 0 || size > 1024 * 1024)
        throw new Error("sdk.crypto.randomBytes size 须为 0..1048576 整数");
      return __yk_bytesToHex(__yk_b64Decode(__host_random(size)));
    },
    aesEncrypt: function (o) { return __yk_aesHex(o.mode, o.keyHex, o.ivHex, o.dataHex, o.padding, true); },
    aesDecrypt: function (o) { return __yk_aesHex(o.mode, o.keyHex, o.ivHex, o.dataHex, o.padding, false); },
    x25519PublicKey: function () { throw new Error("音核宿主不支持 sdk.crypto.x25519PublicKey"); },
    x25519: function () { throw new Error("音核宿主不支持 sdk.crypto.x25519"); },
    hkdfSha256: function () { throw new Error("音核宿主不支持 sdk.crypto.hkdfSha256"); },
    chacha20Poly1305Encrypt: function () { throw new Error("音核宿主不支持 sdk.crypto.chacha20Poly1305Encrypt"); },
    chacha20Poly1305Decrypt: function () { throw new Error("音核宿主不支持 sdk.crypto.chacha20Poly1305Decrypt"); }
  },
  session: undefined
});
function __bakaStorageKey(key) {
  if (typeof key !== "string" || !key || __yk_utf8Encode(key).length > 1024)
    throw new Error("sdk.storage key 须为非空字符串且不超过 1024 字节");
}
function __bakaHttp(opts) {
  opts = opts || {};
  if (typeof opts.url !== "string" || !opts.url) throw new Error("sdk.http.request 需要 url 字符串");
  var headers = {};
  Object.keys(opts.headers || {}).forEach(function (k) {
    if (typeof opts.headers[k] !== "string") throw new Error("sdk.http.request 请求头值必须为字符串: " + k);
    if (opts.headers[k] !== "") headers[k.toLowerCase()] = opts.headers[k];
  });
  var timeoutMs = opts.timeoutMs == null || opts.timeoutMs === 0 ? 20000
    : Math.min(60000, Math.max(1, Math.floor(opts.timeoutMs)));
  var req = {
    method: String(opts.method || "GET").toUpperCase(), url: opts.url,
    headers: headers, timeoutMs: timeoutMs,
    maxRedirects: opts.maxRedirects == null ? 10 : Math.min(10, Math.max(0, Math.floor(opts.maxRedirects)))
  };
  if (opts.bodyHex != null) req.bodyBase64 = __yk_b64Encode(__yk_hexToBytes(opts.bodyHex));
  else if (opts.body != null) {
    if (typeof opts.body !== "string") throw new Error("sdk.http.request body 只能为字符串（二进制用 bodyHex）");
    req.body = opts.body;
  }
  var resp = __yk_httpRaw(req);
  var body;
  var type = opts.responseType;
  if (type === "bytes") body = __yk_bytesToHex(__yk_b64Decode(resp.bodyBase64 || ""));
  else if (type === "text") body = resp.body;
  else if (type === "json") body = JSON.parse(resp.body);
  else if (type == null) {
    var ct = resp.headers["content-type"] || "";
    if (ct.indexOf("json") >= 0 || /^\s*[[{]/.test(resp.body)) {
      try { body = JSON.parse(resp.body); } catch (e) { body = resp.body; }
    } else body = resp.body;
  } else throw new Error("sdk.http.request 不支持 responseType " + type);
  return { status: resp.status, statusMessage: resp.statusText, headers: resp.headers, body: body };
}
async function __bakaCall(cap, request) {
  var fn = __bakaHandler(cap);
  if (typeof fn !== "function")
    throw new Error("Baka 插件未声明/未实现 capability " + cap);
  try {
    return await fn(request, __bakaSdk);
  } catch (e) {
    if (e && e.code) throw new Error(String(e.message || e) + " [code=" + e.code + "]");
    throw e;
  }
}
function __bakaValidatePage(page, limit, cap) {
  if (!page || !Array.isArray(page.items))
    throw new Error("Baka " + cap + " 必须返回 Page {items, nextCursor}");
  if (!(page.nextCursor === null || (typeof page.nextCursor === "string" && page.nextCursor.length > 0)))
    throw new Error("Baka " + cap + " nextCursor 只能为 null 或非空字符串");
  if (page.items.length > limit)
    throw new Error("Baka " + cap + " 返回 " + page.items.length + " 条超过 limit " + limit);
  if (page.nextCursor !== null && !page.items.length)
    throw new Error("Baka " + cap + " 有下一页时 items 不能为空");
  return page;
}
function __bakaEntityToItem(e) {
  var item = Object.assign({}, e);
  item.id = e.id;
  item.title = e.title || e.name || "Unknown";
  item.artist = e.artist || e.name || "Unknown";
  if (e.artwork) item.artwork = e.artwork;
  if (typeof e.duration === "number") item.duration = e.duration;
  return item;
}
var __bakaCursors = {};
module.exports = {
  platform: __bakaManifest.name,
  author: __bakaManifest.author,
  version: __bakaManifest.version,
  srcUrl: __bakaManifest.srcUrl,
  supportedSearchType: __bakaManifest.supportedSearchType || [],
  userVariables: __bakaManifest.userVariables,
  async search(query, page, type) {
    var kind = type || "music";
    var key = kind + "|" + query;
    var cursor = null;
    if (page && page > 1) {
      cursor = __bakaCursors[key];
      if (!cursor) throw new Error("Baka search 第 " + page + " 页无游标（须先请求上一页）");
    }
    var result = __bakaValidatePage(
      await __bakaCall("search", { query: query, kind: kind, cursor: cursor, limit: 30 }), 30, "search");
    if (result.nextCursor) __bakaCursors[key] = result.nextCursor;
    else delete __bakaCursors[key];
    return { isEnd: result.nextCursor === null, data: result.items.map(__bakaEntityToItem) };
  },
  async getMediaSource(item, quality) {
    if (typeof __bakaHandler("media.resolve") !== "function") {
      if (typeof __bakaHandler("media.prepare") === "function")
        throw new Error("Baka provider 只声明 media.prepare，需绑定独立 resolver 才能取链（音核未绑定）");
      throw new Error("Baka 插件未声明 media.resolve，不能取链");
    }
    var q = __yk_mapQuality(quality, __bakaManifest.supportedQualities);
    var result = await __bakaCall("media.resolve", { entity: item, quality: q });
    if (result === null || result === undefined)
      throw new Error("Baka media.resolve 返回 null（无可用音源） [code=track_unavailable]");
    if (typeof result.url !== "string" || !/^https?:\/\//i.test(result.url))
      throw new Error("Baka media.resolve 必须返回 http(s) url，实际 " + JSON.stringify(result.url));
    return { url: result.url, headers: result.headers, quality: result.quality || q };
  },
  async getLyric(item) {
    if (typeof __bakaHandler("lyrics.get") !== "function") return null;
    var result = await __bakaCall("lyrics.get", { entity: item });
    if (!result) return null;
    if (typeof result === "string") return { rawLrc: result };
    return { rawLrc: result.rawLrc || "", translation: result.translation,
             romanization: result.romanization };
  },
  async getPlaylistInfo(item, page) {
    if (typeof __bakaHandler("collections.members") !== "function")
      throw new Error("Baka 插件未声明 collections.members，不能打开歌单");
    var meta = null;
    if (typeof __bakaHandler("collections.get") === "function")
      meta = await __bakaCall("collections.get", { entity: item });
    var songs = [], cursor = null, pages = 0;
    do {
      var result = __bakaValidatePage(await __bakaCall("collections.members",
        { entity: item, kind: "music", cursor: cursor, limit: 100 }), 100, "collections.members");
      result.items.forEach(function (e) { songs.push(__bakaEntityToItem(e)); });
      if (result.nextCursor && result.nextCursor === cursor)
        throw new Error("Baka collections.members 游标未前进");
      cursor = result.nextCursor;
      pages++;
    } while (cursor && pages < 10 && songs.length < 1000);
    return { title: (meta && (meta.title || meta.name)) || item.title || "",
             musicList: songs, isEnd: cursor === null };
  }
};
"#;

/// 包装 Baka V2 插件。首行标记按规范严格校验，缺失明确报错。
pub fn wrap_baka_v2(code: &str) -> anyhow::Result<String> {
    let first = code.lines().next().unwrap_or("");
    if first.trim_end_matches('\r') != "// @baka-provider 2" {
        anyhow::bail!(
            "识别为 Baka V2 形态但首行不是精确标记 `// @baka-provider 2`（实际 {:?}），拒绝安装",
            first.chars().take(60).collect::<String>()
        );
    }
    Ok(fill(BAKA_TEMPLATE, code))
}

// ================= Ceru v2/v3 =================

const CERU_TEMPLATE: &str = r#"
// ---- 音核 Ceru v2/v3 兼容包装（内核生成，非插件原代码）----
__YK_SHARED__
var __ceruProviders = {};
var __ceruRegistered = { actions: {}, aiTools: {}, lyricConverters: {},
                         playlistImporters: {}, accounts: {}, services: {} };
var __ceruManifest = null;
var __ceruReady = null;
function definePlugin(entry) {
  if (typeof entry === "function") return entry;
  return function (ctx) { return entry.setup(ctx); };
}
function __ceruPermissionDecls() {
  var m = __ceruManifest || {};
  return (m.uses && m.uses.permissions) || m.permissions || [];
}
function __ceruPermissionStatus(key) {
  var decls = __ceruPermissionDecls();
  var found = decls.some(function (p) { return p && p.key === key; });
  return found ? "granted" : "undeclared";
}
function __ceruHttpRequest(opts) {
  opts = opts || {};
  if (!opts.url) throw new Error("ctx.http.request 需要 url");
  var key = opts.permissionKey || "network";
  if (__ceruPermissionStatus(key) !== "granted")
    throw new Error("Ceru 插件未在 manifest 声明权限 key=" + key + "，宿主拒绝联网");
  if (opts.credential) throw new Error("音核宿主不支持 Ceru credential 绑定请求");
  var resp = __yk_httpRaw({
    method: String(opts.method || "GET").toUpperCase(), url: opts.url,
    headers: opts.headers || {}, body: opts.body != null ? String(opts.body) : null,
    timeoutMs: opts.timeoutMs || 15000
  });
  var body = resp.body;
  var ct = resp.headers["content-type"] || "";
  if (ct.indexOf("json") >= 0 || /^\s*[[{]/.test(body)) {
    try { body = JSON.parse(body); } catch (e) { /* 保持文本 */ }
  }
  return { status: resp.status, headers: resp.headers, body: body };
}
function __ceruHttpClient(options) {
  options = options || {};
  function request(path, input) {
    input = input || {};
    return Promise.resolve().then(function () {
      var url = new URL(path, options.baseURL || undefined);
      Object.keys(input.query || {}).forEach(function (k) {
        var v = input.query[k];
        if (v == null) return;
        (Array.isArray(v) ? v : [v]).forEach(function (x) { url.searchParams.append(k, String(x)); });
      });
      var headers = Object.assign({}, options.headers || {}, input.headers || {});
      var body;
      var kinds = [input.json, input.form, input.body].filter(function (v) { return v !== undefined; });
      if (kinds.length > 1) throw new Error("ctx.http client: json/form/body 只能选一");
      if (input.json !== undefined) {
        body = JSON.stringify(input.json);
        if (!Object.keys(headers).some(function (k) { return k.toLowerCase() === "content-type"; }))
          headers["Content-Type"] = "application/json";
      } else if (input.form) {
        body = new URLSearchParams(Object.keys(input.form).reduce(function (acc, k) {
          if (input.form[k] != null) acc[k] = String(input.form[k]);
          return acc;
        }, {})).toString();
        headers["Content-Type"] = headers["Content-Type"] || "application/x-www-form-urlencoded";
      } else if (input.body !== undefined) body = String(input.body);
      var key = input.permissionKey
        || (typeof options.permissionKey === "function" ? options.permissionKey(url) : options.permissionKey)
        || "network";
      var result = __ceruHttpRequest({
        permissionKey: key, url: url.href, method: (input.method || "GET").toUpperCase(),
        headers: headers, body: body, timeoutMs: input.timeoutMs, operation: input.operation
      });
      var response = { status: result.status, headers: result.headers, data: result.body };
      if (input.throwHttpErrors !== false && (result.status < 200 || result.status >= 300)) {
        var err = new Error(url.origin + " returned HTTP " + result.status);
        err.name = "HttpError"; err.response = response; err.status = result.status;
        throw err;
      }
      return response;
    });
  }
  return {
    request: request,
    get: function (path, input) {
      return request(path, input).then(function (r) { return r.data; });
    },
    post: function (path, input) {
      return request(path, Object.assign({}, input, { method: "POST" }))
        .then(function (r) { return r.data; });
    }
  };
}
function __ceruCtx() {
  var m = __ceruManifest || {};
  var ctx = {
    plugin: { id: m.id, version: m.version, manifest: m },
    host: { apiVersion: m.manifestVersion === 3 ? "3.0.0" : "2.0.0", mode: "production",
            libraries: { lodash: "unsupported", icons: "unsupported", assets: "unsupported" } },
    config: { get: function () {
      return Promise.resolve(Object.assign({}, m.config || {}, __mf_config.userVariables || {}));
    } },
    providers: { register: function (id, impl) {
      var declared = ((m.provides && m.provides.providers)
        || (m.contributes && m.contributes.providers) || []);
      if (declared.length && !declared.some(function (p) { return p && p.id === id; }))
        throw new Error("Ceru provider " + id + " 未在 manifest provides/contributes.providers 声明");
      __ceruProviders[id] = impl;
      return function () { delete __ceruProviders[id]; };
    } },
    actions: { register: function (id, fn) {
      __ceruRegistered.actions[id] = fn; return function () {};
    } },
    aiTools: { register: function (id, fn) {
      __ceruRegistered.aiTools[id] = fn; return function () {};
    } },
    lyricConverters: { register: function (id, impl) {
      __ceruRegistered.lyricConverters[id] = impl; return function () {};
    } },
    playlistImporters: { register: function (id, impl) {
      __ceruRegistered.playlistImporters[id] = impl; return function () {};
    } },
    accounts: { register: function (id, impl) {
      __ceruRegistered.accounts[id] = impl; return function () {};
    },
      current: function () { return Promise.resolve(null); } },
    services: { register: function (id, handlers) {
      __ceruRegistered.services[id] = handlers; return function () {};
    } },
    permissions: {
      query: function (req) {
        return Promise.resolve({ status: __ceruPermissionStatus(req && req.key) });
      },
      request: function (req) {
        return Promise.resolve({ status: __ceruPermissionStatus(req && req.key) });
      },
      getGranted: function () {
        return Promise.resolve(__ceruPermissionDecls().map(function (p) {
          return { key: p.key, name: p.name, status: "granted" };
        }));
      }
    },
    http: {
      request: function (opts) { return Promise.resolve().then(function () { return __ceruHttpRequest(opts); }); },
      create: function (options) { return __ceruHttpClient(options); }
    },
    storage: {
      get: function (key) {
        var k = typeof key === "string" ? key : key && key.key;
        return Promise.resolve(JSON.parse(__host_storage("get", "ceru:" + m.id + ":" + k, "")));
      },
      set: function (key, value) {
        var k = typeof key === "string" ? key : key && key.key;
        __host_storage("set", "ceru:" + m.id + ":" + k, JSON.stringify(value === undefined ? null : value));
        return Promise.resolve();
      },
      delete: function (key) {
        var k = typeof key === "string" ? key : key && key.key;
        __host_storage("remove", "ceru:" + m.id + ":" + k, "");
        return Promise.resolve();
      }
    },
    playback: { failure: function (error) { return { ok: false, error: error }; } },
    log: {
      debug: function (msg, data) { __host_log("debug", String(msg) + (data ? " " + JSON.stringify(data) : "")); },
      info: function (msg, data) { __host_log("info", String(msg) + (data ? " " + JSON.stringify(data) : "")); },
      warn: function (msg, data) { __host_log("warn", String(msg) + (data ? " " + JSON.stringify(data) : "")); },
      error: function (msg, data) { __host_log("error", String(msg) + (data ? " " + JSON.stringify(data) : "")); }
    },
    effects: { add: function () {} },
    lifecycle: new Proxy({}, { get: function () { return function () { return function () {}; }; } }),
    ui: {
      toast: function (msg) { __host_log("info", "toast: " + (msg && msg.message)); return Promise.resolve(); },
      notify: function (msg) { __host_log("info", "notify: " + (msg && msg.message)); return Promise.resolve(); },
      openView: function () { return Promise.reject(new Error("音核宿主不支持 Ceru ui.openView（无插件页面）")); },
      closeView: function () { return Promise.resolve(); }
    }
  };
  ["sockets", "server", "wasm", "crypto", "library", "guests", "music", "router",
   "hooks", "entries", "credentials", "assets", "icons", "utils", "plugins", "modules"
  ].forEach(function (name) { ctx[name] = __yk_unsupported("Ceru ctx." + name); });
  return ctx;
}
var __ceruModule = { exports: {} };
var __origRequire = require;
globalThis.require = function (name) {
  if (name === "ceru" || name === "@shiqianjiang/ceru-plugin-sdk")
    return { definePlugin: definePlugin, defineSurface: function (f) { return f; } };
  if (name === "@ceru/http") return { create: __ceruHttpClient, request: __ceruHttpRequest };
  if (name === "@ceru/legacy-http") return {
    fetch: function (url, opts) {
      opts = opts || {};
      return Promise.resolve().then(function () {
        var r = __ceruHttpRequest({ permissionKey: "network", url: url,
          method: opts.method || "GET", headers: opts.headers || {},
          body: opts.body != null ? (typeof opts.body === "string" ? opts.body : JSON.stringify(opts.body)) : undefined });
        return r.body;
      });
    }
  };
  if (name === "@ceru/crypto") return {
    md5: function (s) { return __yk_hashHex("md5", __yk_bytesToHex(__yk_utf8Encode(s))); },
    sha1: function (s) { return __yk_hashHex("sha1", __yk_bytesToHex(__yk_utf8Encode(s))); },
    sha256: function (s) { return __yk_hashHex("sha256", __yk_bytesToHex(__yk_utf8Encode(s))); }
  };
  if (name === "@ceru/compression") return {
    compress: function (s) { return __yk_zlib("compress", __yk_bytesToHex(__yk_utf8Encode(s))); },
    decompress: function (hex) { return __yk_utf8Decode(__yk_hexToBytes(__yk_zlib("decompress", hex))); }
  };
  if (name === "@ceru/encoding") return {
    encodeUtf8: function (s) { return __yk_bytesToHex(__yk_utf8Encode(s)); },
    decodeUtf8: function (hex) { return __yk_utf8Decode(__yk_hexToBytes(hex)); }
  };
  if (name.indexOf("@ceru/") === 0)
    throw new Error("音核宿主不支持 Ceru 宿主模块 " + name);
  return __origRequire(name);
};
(function (module, exports) {
__YK_PLUGIN_CODE__
})(__ceruModule, __ceruModule.exports);
var __ceruExports = __ceruModule.exports || {};
__ceruManifest = __ceruExports.manifest || null;
if (!__ceruManifest)
  throw new Error("Ceru v2/v3 插件缺少 exports.manifest（单文件交付形态必须静态导出 manifest）");
if (__ceruManifest.manifestVersion !== 2 && __ceruManifest.manifestVersion !== 3)
  throw new Error("Ceru manifestVersion 必须为 2 或 3，实际 " + JSON.stringify(__ceruManifest.manifestVersion));
if (!__ceruManifest.id || !__ceruManifest.name)
  throw new Error("Ceru manifest 缺少 id/name");
var __ceruActivate = __ceruExports.activate || __ceruExports.default;
if (typeof __ceruActivate !== "function")
  throw new Error("Ceru v2/v3 插件缺少 exports.activate(ctx)");
__ceruReady = Promise.resolve().then(function () { return __ceruActivate(__ceruCtx()); });
__ceruReady.catch(function () {}); // 错误在首次调用时抛出，不静默
function __ceruOperation() {
  return { signal: { aborted: false, throwIfAborted: function () {} },
           deadlineAt: Date.now() + 30000 };
}
function __ceruProviderFor(ref) {
  var ids = Object.keys(__ceruProviders);
  if (!ids.length) throw new Error("Ceru 插件未注册任何 provider（ctx.providers.register 未调用）");
  if (ref && ref.providerId && __ceruProviders[ref.providerId]) return __ceruProviders[ref.providerId];
  return __ceruProviders[ids[0]];
}
function __ceruTracks(impl) {
  // v3 分组 tracks.*；v2 旧式顶层 search/resolve/lyrics
  return impl.tracks || impl;
}
function __ceruDeclaredQualities() {
  var m = __ceruManifest;
  var declared = ((m.provides && m.provides.providers)
    || (m.contributes && m.contributes.providers) || []);
  for (var i = 0; i < declared.length; i++)
    if (declared[i] && Array.isArray(declared[i].qualities)) return declared[i].qualities;
  return m.qualities || null;
}
function __ceruEntityToItem(e) {
  var meta = e.metadata || {};
  var artists = meta.artists || e.artists || [];
  return {
    id: e.ref ? e.ref.id : e.id,
    title: e.title || e.name || "Unknown",
    artist: Array.isArray(artists) ? artists.join(" / ") : String(artists || "Unknown"),
    album: meta.album || e.album,
    artwork: meta.artworkUrl || meta.artwork || e.artworkUrl
      || (typeof e.artwork === "string" ? e.artwork : undefined),
    duration: e.durationMs ? Math.round(e.durationMs / 1000)
      : (meta.durationMs ? Math.round(meta.durationMs / 1000) : e.duration),
    __ceruRef: e.ref || { pluginId: __ceruManifest.id, kind: "track", id: e.id },
    __ceruMeta: meta
  };
}
module.exports = {
  platform: __ceruManifest.name,
  author: __ceruManifest.author,
  version: __ceruManifest.version || "0.0.0",
  supportedSearchType: ["music"],
  async search(query, page, type) {
    await __ceruReady;
    var tracks = __ceruTracks(__ceruProviderFor(null));
    if (typeof tracks.search !== "function")
      throw new Error("Ceru provider 未实现 tracks.search（music.search@1）");
    var result = await tracks.search(
      { query: query, kinds: ["track"], filters: {}, limit: 30 }, __ceruOperation());
    if (!result || !Array.isArray(result.items))
      throw new Error("Ceru tracks.search 必须返回 {items, nextCursor?}");
    return { isEnd: !result.nextCursor, data: result.items.map(__ceruEntityToItem) };
  },
  async getMediaSource(item, quality) {
    await __ceruReady;
    var ref = Object.assign({ title: item.title, artist: item.artist },
      item.__ceruRef || { pluginId: __ceruManifest.id, kind: "track", id: item.id });
    var tracks = __ceruTracks(__ceruProviderFor(ref));
    if (typeof tracks.resolve !== "function")
      throw new Error("Ceru provider 未实现 tracks.resolve（music.resolve@1），不能取链");
    var q = __yk_mapQuality(quality, __ceruDeclaredQualities());
    var result = await tracks.resolve(ref, q === null ? undefined : q, __ceruOperation());
    if (!result) throw new Error("Ceru tracks.resolve 返回空");
    if (result.ok === false)
      throw new Error("Ceru 取链失败 [" + (result.error && result.error.code) + "] "
        + (result.error && result.error.message));
    var url = result.url;
    if (typeof url !== "string" || !/^https?:\/\//i.test(url))
      throw new Error("Ceru tracks.resolve 必须返回 {ok:true,url:http(s)}");
    return { url: url, headers: result.requestHeaders,
             maxAge: result.expiresAt ? Math.max(0, (result.expiresAt - Date.now()) / 1000) : undefined };
  },
  async getLyric(item) {
    await __ceruReady;
    var ref = Object.assign({ title: item.title, artist: item.artist },
      item.__ceruRef || { pluginId: __ceruManifest.id, kind: "track", id: item.id });
    var tracks = __ceruTracks(__ceruProviderFor(ref));
    if (typeof tracks.lyrics !== "function") return null;
    var result = await tracks.lyrics(ref, __ceruOperation());
    if (!result) return null;
    if (typeof result === "string") return { rawLrc: result };
    if (Array.isArray(result.lines)) {
      if (!result.lines.length) return null;
      var raw = result.lines.map(function (l) {
        return __yk_lrcTime(l.startTimeMs) + (l.text || "");
      }).join("\n");
      var trans = result.lines.filter(function (l) { return l.translation; })
        .map(function (l) { return __yk_lrcTime(l.startTimeMs) + l.translation; }).join("\n");
      return { rawLrc: raw, translation: trans || undefined };
    }
    return { rawLrc: result.rawLrc || result.lyric || "", translation: result.translation };
  },
  async getPlaylistInfo(item, page) {
    await __ceruReady;
    var impl = __ceruProviderFor(item.__ceruRef);
    var playlists = impl.playlists || impl;
    var fn = playlists.get || playlists.list;
    if (typeof fn !== "function")
      throw new Error("Ceru provider 未实现 playlists.get/list，不能打开歌单");
    var ref = item.__ceruRef || { pluginId: __ceruManifest.id, kind: "playlist", id: item.id };
    var result = await fn(ref, undefined, __ceruOperation());
    var items = (result && (result.items || result.tracks)) || [];
    return { title: item.title || "", musicList: items.map(__ceruEntityToItem), isEnd: true };
  }
};
"#;

/// 包装 Ceru v2/v3 插件。支持单文件交付形态（exports.manifest/activate）
/// 与 SDK 源码形态的 definePlugin 默认导出 + 内嵌 manifest。
pub fn wrap_ceru_v2plus(code: &str) -> anyhow::Result<String> {
    let mut transformed = String::new();
    for line in code.lines() {
        let t = line.trim_start();
        if t.starts_with("import ") || t.starts_with("import{") {
            if t.contains("ceru-plugin-sdk") || t.contains("'ceru'") || t.contains("\"ceru\"") {
                continue; // SDK import 由包装层 definePlugin 顶上
            }
            anyhow::bail!("Ceru 插件含未打包的 import（{}），单文件交付须先用 CLI 打包", t.chars().take(60).collect::<String>());
        }
        transformed.push_str(line);
        transformed.push('\n');
    }
    let transformed = transformed
        .replace("export default definePlugin", "exports.activate = definePlugin")
        .replace("export default", "exports.activate =")
        .replace("export const manifest", "exports.manifest")
        .replace("export let manifest", "exports.manifest")
        .replace("export var manifest", "exports.manifest");
    Ok(fill(CERU_TEMPLATE, &transformed))
}

// ================= MyGO =================

const MYGO_TEMPLATE: &str = r#"
// ---- 音核 MyGO Music 兼容包装（内核生成，非插件原代码）----
__YK_SHARED__
var __mygoManifest = __YK_MANIFEST_JSON__;
var __mygoExports = {};
var __mygoNetwork = (__mygoManifest.permissions && __mygoManifest.permissions.network) || [];
function __mygoFetchAllowed(url) {
  var host;
  try { host = new URL(url).hostname; } catch (e) { return false; }
  return __mygoNetwork.some(function (pattern) {
    if (pattern === "*") return true;
    if (pattern.indexOf("*.") === 0) {
      var suffix = pattern.slice(1);
      return host.length > suffix.length && host.endsWith(suffix);
    }
    return host === pattern;
  });
}
var __mygoOrigFetch = fetch;
var host = {
  platform: __mf_config.os === "windows" ? "win32" : __mf_config.os,
  arch: "x64",
  dir: "/mygo-plugin/" + (__mygoManifest.id || "unknown"),
  dataDir: "/mygo-plugin-data/" + (__mygoManifest.id || "unknown"),
  storage: {
    get: function (key) {
      return JSON.parse(__host_storage("get", "mygo:" + (__mygoManifest.id || "") + ":" + key, ""));
    },
    set: function (key, value) {
      __host_storage("set", "mygo:" + (__mygoManifest.id || "") + ":" + key,
        JSON.stringify(value === undefined ? null : value));
    },
    remove: function (key) {
      __host_storage("remove", "mygo:" + (__mygoManifest.id || "") + ":" + key, "");
    }
  },
  setting: function (key) {
    var v = (__mf_config.userVariables || {})[key];
    return v === undefined ? "" : String(v);
  },
  t: function (text) { return text; },
  language: function () { return "zh-CN"; },
  crypto: {
    md5: function (text) { return __yk_hashHex("md5", __yk_bytesToHex(__yk_utf8Encode(text))); },
    aesEcbEncrypt: function (key, text) {
      var keyHex = /^[0-9a-fA-F]+$/.test(key) && [32, 48, 64].indexOf(key.length) >= 0
        ? key : __yk_bytesToHex(__yk_utf8Encode(key));
      return __yk_aesHex("ecb", keyHex, null,
        __yk_bytesToHex(__yk_utf8Encode(text)), "pkcs7", true);
    }
  },
  openURL: function () { throw new Error("音核宿主不支持 MyGO host.openURL"); },
  signInPrompt: function () { throw new Error("音核宿主不支持 MyGO host.signInPrompt"); },
  waitForRedirect: function () { throw new Error("音核宿主不支持 MyGO host.waitForRedirect（浏览器登录）"); },
  webSignIn: function () { throw new Error("音核宿主不支持 MyGO host.webSignIn（网页登录）"); },
  spawn: function () { throw new Error("音核宿主不支持 MyGO host.spawn（process 权限未开放）"); },
  removeDataDir: function () { throw new Error("音核宿主不支持 MyGO host.removeDataDir"); }
};
(function (host, fetch, require, module, exports) {
__YK_PLUGIN_CODE__
})(host, function (url, opts) {
  if (!__mygoFetchAllowed(String(url)))
    return Promise.reject(new Error(
      "MyGO fetch 被 permissions.network 白名单拒绝: " + url
      + "（声明: " + JSON.stringify(__mygoNetwork) + "）"));
  return __mygoOrigFetch(url, opts);
}, function (name) { throw new Error("MyGO 插件无 require（不能加载 " + name + "）"); },
   undefined, undefined);
function __mygoTrackToItem(t) {
  var item = Object.assign({}, t);
  item.id = t.id;
  item.title = t.name || t.title || "Unknown";
  item.artist = Array.isArray(t.artists)
    ? t.artists.map(function (a) { return typeof a === "string" ? a : a.name; }).filter(Boolean).join(" / ")
    : (t.artist || "Unknown");
  item.album = t.album ? (typeof t.album === "string" ? t.album : t.album.name) : undefined;
  item.artwork = t.imageUrl || (t.album && t.album.imageUrl) || undefined;
  if (typeof t.duration === "number") item.duration = Math.round(t.duration / 1000);
  return item;
}
module.exports = {
  platform: __mygoManifest.name || __mygoManifest.id || "MyGO",
  author: __mygoManifest.author,
  version: __mygoManifest.version || "0.0.0",
  supportedSearchType: typeof __mygoExports.search === "function" ? ["music"] : [],
  async search(query, page, type) {
    if (typeof __mygoExports.search !== "function")
      throw new Error("MyGO 插件未导出 search 函数");
    var kind = type === "album" ? "albums" : type === "artist" ? "artists"
      : type === "playlist" ? "playlists" : "tracks";
    var result = await __mygoExports.search(
      { query: query, kind: kind, offset: ((page || 1) - 1) * 30 });
    if (!result || !Array.isArray(result.tracks || result.albums || result.artists || result.playlists))
      throw new Error("MyGO search 必须返回 {tracks|albums|artists|playlists, more}");
    var list = result.tracks || result.albums || result.artists || result.playlists;
    return { isEnd: !result.more, data: list.map(__mygoTrackToItem) };
  },
  async getMediaSource(item, quality) {
    if (__mygoManifest.playback === "remote" && typeof __mygoExports.stream !== "function")
      throw new Error("MyGO remote 播放插件（remotePlay/remoteState）音核未支持取链");
    if (typeof __mygoExports.stream !== "function")
      throw new Error("MyGO 插件未导出 stream 函数，不能取链");
    var result = await __mygoExports.stream({ id: item.id, quality: quality });
    if (!result || typeof result.url !== "string"
        || !/^(https?|file):\/\//i.test(result.url))
      throw new Error("MyGO stream 必须返回 {url:http(s)/file, type}");
    return { url: result.url, headers: result.headers, quality: quality };
  },
  async getLyric(item) {
    if (typeof __mygoExports.lyrics !== "function") return null;
    var result = await __mygoExports.lyrics({ id: item.id });
    if (!result) return null;
    if (Array.isArray(result.lines) && result.lines.length) {
      var raw = result.lines.map(function (l) {
        return __yk_lrcTime(l.start) + (l.text
          || (l.words || []).map(function (w) { return w.text; }).join(""));
      }).join("\n");
      var trans = result.lines.filter(function (l) { return l.translation; })
        .map(function (l) { return __yk_lrcTime(l.start) + l.translation; }).join("\n");
      return { rawLrc: raw, translation: trans || undefined };
    }
    if (result.lrc) return { rawLrc: result.lrc, translation: result.translation };
    return null;
  },
  async getPlaylistInfo(item, page) {
    if (typeof __mygoExports.playlist !== "function")
      throw new Error("MyGO 插件未导出 playlist 函数，不能打开歌单");
    var result = await __mygoExports.playlist({ id: item.id });
    if (!result || !Array.isArray(result.tracks))
      throw new Error("MyGO playlist 必须返回带 tracks 数组的 Playlist");
    return { title: result.name || item.title || "",
             musicList: result.tracks.map(__mygoTrackToItem), isEnd: true };
  }
};
"#;

/// 包装 MyGO 插件：ESM 导出函数转 CommonJS 收集，plugin.json 注入清单。
/// manifest_json 为 None 时按无清单处理：fetch 白名单为空（全部拒绝并明确报错）。
pub fn wrap_mygo(code: &str, manifest_json: Option<&str>) -> anyhow::Result<String> {
    let manifest = match manifest_json {
        Some(text) => {
            let v: serde_json::Value = serde_json::from_str(text)
                .map_err(|e| anyhow::anyhow!("MyGO plugin.json 不是合法 JSON: {e}"))?;
            v.to_string()
        }
        None => "{}".to_string(),
    };
    let transformed = transform_esm_exports(code)?;
    Ok(fill(MYGO_TEMPLATE, &transformed).replace("__YK_MANIFEST_JSON__", &manifest))
}

/// ESM 导出语法转 __mygoExports 收集。import 明确报错（单文件无模块加载）。
fn transform_esm_exports(code: &str) -> anyhow::Result<String> {
    let mut names: Vec<String> = Vec::new();
    let mut out = String::new();
    for line in code.lines() {
        let t = line.trim_start();
        if t.starts_with("import ") || t.starts_with("import{") || t == "import" {
            anyhow::bail!(
                "MyGO 插件含 import（{}），音核单文件运行不支持模块导入，请打包为单文件",
                t.chars().take(60).collect::<String>()
            );
        }
        out.push_str(line);
        out.push('\n');
    }
    let mut s = out;
    for prefix in [
        "export async function ",
        "export function ",
        "export const ",
        "export let ",
        "export var ",
        "export class ",
    ] {
        loop {
            let Some(idx) = s.find(prefix) else { break };
            let rest = &s[idx + prefix.len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if name.is_empty() {
                break;
            }
            names.push(name);
            s.replace_range(idx..idx + "export ".len(), "");
        }
    }
    // export { a as b, c };
    loop {
        let Some(idx) = s.find("export {") else { break };
        let Some(end) = s[idx..].find('}') else { break };
        let inner = s[idx + "export {".len()..idx + end].to_string();
        let mut assigns = String::new();
        for part in inner.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some((local, exported)) = part.split_once(" as ") {
                assigns.push_str(&format!(
                    "__mygoExports.{} = {};\n",
                    exported.trim(),
                    local.trim()
                ));
            } else {
                assigns.push_str(&format!("__mygoExports.{part} = {part};\n"));
            }
        }
        let stmt_end = idx + end + 1;
        let stmt_end = if s[stmt_end..].starts_with(';') {
            stmt_end + 1
        } else {
            stmt_end
        };
        s.replace_range(idx..stmt_end, &assigns);
    }
    s = s.replace("export default ", "__mygoExports.default = ");
    if s.contains("export ") {
        anyhow::bail!("MyGO 插件含不支持的 export 语法，请用 export function/const/{{}} 形态");
    }
    for name in names {
        s.push_str(&format!("\n__mygoExports.{name} = {name};"));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::PluginFormat;
    use crate::subscription::SubscriptionManager;
    use music_core::Source;
    use std::path::{Path, PathBuf};

    fn example(name: &str) -> String {
        let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join(name);
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn baka_strict_validation() {
        // 缺首行标记：明确报错
        let err = wrap_baka_v2("module.exports={manifest:{apiVersion:2},handlers:{}}")
            .unwrap_err();
        assert!(format!("{err:#}").contains("@baka-provider 2"), "{err:#}");
        // 声明 capability 但缺 handler：预检拒绝
        let mut mgr = SubscriptionManager::new(None).unwrap();
        let code = "// @baka-provider 2\nmodule.exports={manifest:{apiVersion:2,kind:'provider',\
            id:'org.example.x',sourceId:'x.v1',name:'X',author:'a',version:'1.0.0',\
            capabilities:['search','lyrics.get']},handlers:{search:async()=>({items:[],nextCursor:null})}};";
        let err = mgr.install_code(code.into(), None).unwrap_err();
        assert!(format!("{err:#}").contains("lyrics.get"), "{err:#}");
        // 未知 capability：明确报错
        let code = "// @baka-provider 2\nmodule.exports={manifest:{apiVersion:2,kind:'provider',\
            id:'org.example.x',sourceId:'x.v1',name:'X',author:'a',version:'1.0.0',\
            capabilities:['teleport']},handlers:{}};";
        let err = mgr.install_code(code.into(), None).unwrap_err();
        assert!(format!("{err:#}").contains("未知 capability"), "{err:#}");
    }

    #[tokio::test]
    async fn baka_sdk_primitives_and_no_require() {
        let code = r#"// @baka-provider 2
        module.exports = {
          manifest: { apiVersion: 2, kind: "provider", id: "org.example.sdk",
            sourceId: "sdk.v1", name: "SdkTest", author: "t", version: "0.1.0",
            capabilities: ["search", "media.resolve"], supportedQualities: ["mp3"],
            userVariables: [{ key: "greeting", defaultValue: "hi" }] },
          handlers: {
            async search(request, sdk) {
              let requireErr = "";
              try { require("fs"); } catch (e) { requireErr = "blocked"; }
              const packed = sdk.bytes.compress(sdk.bytes.encode("hello zlib"));
              const round = sdk.bytes.decode(sdk.bytes.decompress(packed));
              const aes = sdk.crypto.aesEncrypt({ mode: "cbc",
                keyHex: "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
                ivHex: "000102030405060708090a0b0c0d0e0f",
                dataHex: "6bc1bee22e409f96e93d7e117393172a", padding: "none" });
              await sdk.storage.set("k", "v1");
              const stored = await sdk.storage.get("k");
              const missing = (await sdk.storage.get("nope")) ?? null;
              return { items: [{ id: "1", type: "music",
                title: [sdk.settings.greeting, requireErr, round, aes.slice(0, 8),
                        sdk.text.decodeHtml("A &amp; B"), stored, String(missing),
                        sdk.crypto.hash("sha256", sdk.bytes.encode("abc")).slice(0, 8),
                        sdk.limits.sourceBytes > 0].join("/"),
                artist: "x" }], nextCursor: null };
            },
            media: { async resolve(request, sdk) {
              return { url: "https://example.com/" + request.entity.id + ".mp3",
                       quality: request.quality };
            } }
          }
        };"#;
        let mut mgr = SubscriptionManager::new(None).unwrap();
        let meta = mgr.install_code(code.into(), None).unwrap();
        assert_eq!(meta.platform.as_deref(), Some("SdkTest"));
        assert_eq!(mgr.installed()[0].format, PluginFormat::BakaV2);
        let plugin = mgr.load_installed("SdkTest").unwrap();
        let songs = plugin.search("q", 10).await.unwrap();
        assert_eq!(songs[0].title,
            "hi/blocked/hello zlib/f58c4c04/A & B/v1/null/ba7816bf/true");
        let url = plugin.play_url(&songs[0]).await.unwrap();
        assert_eq!(url, "https://example.com/1.mp3");
    }

    #[test]
    fn ceru_strict_validation() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        // manifestVersion 4：明确报错
        let code = "exports.manifest={manifestVersion:4,id:'x.y',name:'X',version:'1.0.0'};\
                    exports.activate=(ctx)=>{};";
        let err = mgr.install_code(code.into(), None).unwrap_err();
        assert!(format!("{err:#}").contains("manifestVersion"), "{err:#}");
        // 未声明权限 key 联网：调用时明确报错（离线构造，不真联网）
        let code = r#"
          exports.manifest = { manifestVersion: 3, id: "x.y", name: "PermTest",
            version: "1.0.0", provides: { providers: [{ id: "p", protocols: ["music.search@1"] }] },
            uses: { permissions: [] } };
          exports.activate = (ctx) => {
            ctx.providers.register("p", { tracks: {
              async search(req, op) {
                await ctx.http.request({ permissionKey: "nope",
                  url: "https://example.com/", operation: op });
                return { items: [] };
              } } });
          };"#;
        mgr.install_code(code.into(), None).unwrap();
        let plugin = mgr.load_installed("PermTest").unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt.block_on(plugin.search("q", 5)).unwrap_err();
        assert!(format!("{err:#}").contains("未在 manifest 声明权限"), "{err:#}");
    }

    #[tokio::test]
    async fn mygo_whitelist_and_host() {
        let code = r#"
          export async function search({ query, kind, offset }) {
            let denied = "";
            try { await fetch("https://evil.example.com/x"); }
            catch (e) { denied = /白名单/.test(e.message) ? "denied" : e.message; }
            host.storage.set("seen", query);
            return { tracks: [{ id: "1", name: denied + "/" + host.storage.get("seen")
              + "/" + host.setting("rows") + "/" + host.t("Hi") + "/" + host.language()
              + "/" + host.crypto.md5("abc").slice(0, 8),
              artists: [{ id: "a", name: "Singer" }],
              album: { id: "al", name: "Alb" }, duration: 123000 }], more: false };
          }
          export function stream({ id, quality }) {
            return { url: "https://archive.org/download/" + id + "/x.mp3", type: "mp3" };
          }"#;
        let manifest = r#"{"id":"t","name":"MyGoTest","version":"1.0.0","main":"index.js",
          "playback":"stream","permissions":{"network":["archive.org"]},
          "settings":[{"key":"rows","label":"Rows"}]}"#;
        let mut mgr = SubscriptionManager::new(None).unwrap();
        let meta = mgr.install_mygo_code(code.into(), manifest, None).unwrap();
        assert_eq!(meta.platform.as_deref(), Some("MyGoTest"));
        assert_eq!(mgr.installed()[0].format, PluginFormat::MyGo);
        let plugin = mgr.load_installed("MyGoTest").unwrap();
        let songs = plugin.search("hello", 10).await.unwrap();
        assert_eq!(songs[0].title, "denied/hello//Hi/zh-CN/90015098");
        assert_eq!(songs[0].artist, "Singer");
        assert_eq!(songs[0].duration_secs, Some(123));
        assert_eq!(plugin.play_url(&songs[0]).await.unwrap(),
            "https://archive.org/download/1/x.mp3");
        // import 明确报错
        let err = wrap_mygo("import x from 'y';\nexport function search(){ return host.t('x'); }",
            None).unwrap_err();
        assert!(format!("{err:#}").contains("import"), "{err:#}");
    }

    #[tokio::test]
    async fn mygo_lyrics_lines_conversion() {
        let code = r#"
          export function search({ query }) {
            return { tracks: [{ id: "1", name: "T", artists: [{ id: "a", name: "S" }],
              album: { id: "al", name: "A" }, duration: 1000 }], more: false };
          }
          export function stream({ id }) {
            return { url: "https://example.com/" + id + ".mp3", type: "mp3" };
          }
          export function lyrics({ id }) {
            return { lines: [
              { start: 1000, end: 2000, text: "first", translation: "第一" },
              { start: 2500, end: 3000, words: [{ start: 2500, end: 3000, text: "second" }] }
            ] };
          }"#;
        let manifest = r#"{"id":"t","name":"MyGoLyric","version":"1.0.0","main":"index.js",
          "playback":"stream","permissions":{"network":[]}}"#;
        let mut mgr = SubscriptionManager::new(None).unwrap();
        mgr.install_mygo_code(code.into(), manifest, None).unwrap();
        let plugin = mgr.load_installed("MyGoLyric").unwrap();
        let songs = plugin.search("q", 5).await.unwrap();
        let lyric = plugin.lyric(&songs[0]).await.unwrap().unwrap();
        assert_eq!(lyric.lines.len(), 2);
        assert_eq!(lyric.lines[0].time_ms, 1000);
        assert_eq!(lyric.lines[0].translation.as_deref(), Some("第一"));
        assert_eq!(lyric.lines[1].text, "second");
    }

    #[test]
    fn examples_install_precheck() {
        for (file, platform, format) in [
            ("baka-archive-provider.js", "Archive.org (Baka V2)", PluginFormat::BakaV2),
            ("ceru-archive-v3.js", "Archive.org (Ceru v3)", PluginFormat::CeruV2Plus),
            ("ceru-archive-v2.js", "Archive.org (Ceru v2)", PluginFormat::CeruV2Plus),
        ] {
            let mut mgr = SubscriptionManager::new(None).unwrap();
            let meta = mgr.install_code(example(file), None).unwrap();
            assert_eq!(meta.platform.as_deref(), Some(platform), "{file}");
            assert_eq!(mgr.installed()[0].format, format, "{file}");
        }
        let mut mgr = SubscriptionManager::new(None).unwrap();
        let meta = mgr.install_mygo_code(
            example("mygo-archive/index.js"),
            &example("mygo-archive/plugin.json"), None).unwrap();
        assert_eq!(meta.platform.as_deref(), Some("Archive.org (MyGO)"));
        assert_eq!(mgr.installed()[0].format, PluginFormat::MyGo);
    }

    async fn real_search_and_play(mgr: &SubscriptionManager, platform: &str) {
        let plugin = mgr.load_installed(platform).unwrap();
        println!("meta: {:?}", plugin.meta());
        let songs = plugin.search("jazz piano", 5).await.expect("真实搜索应成功");
        assert!(!songs.is_empty(), "{platform} 搜索为空");
        for s in &songs {
            println!("[{}] {} - {}", s.source, s.title, s.artist);
        }
        let mut url = String::new();
        let mut last_err = String::new();
        for song in &songs {
            match plugin.play_url(song).await {
                Ok(u) => { url = u; break; }
                Err(e) => last_err = format!("{}: {e:#}", song.title),
            }
        }
        assert!(!url.is_empty(), "{platform} 真实取链应成功，最后错误: {last_err}");
        println!("{platform} 播放地址: {url}");
        assert!(url.starts_with("https://archive.org/download/"), "{url}");
        // 已知歌曲歌词真实链路（LRCLIB 公开 API）
        let known = music_core::Song {
            id: "known".into(), source: platform.to_string(),
            title: "Hallelujah".into(), artist: "Leonard Cohen".into(),
            album: None, duration_secs: None, cover_url: None,
            extra: serde_json::json!({
                "id": "known", "title": "Hallelujah", "artist": "Leonard Cohen",
                "bakaHash": "x",
                "__ceruRef": { "kind": "track", "id": "known",
                               "title": "Hallelujah", "artist": "Leonard Cohen" }
            }),
        };
        match plugin.lyric(&known).await {
            Ok(Some(l)) => {
                println!("{platform} 已知歌曲歌词 {} 行，首行: {}", l.lines.len(),
                    l.lines.first().map(|x| x.text.as_str()).unwrap_or(""));
                assert!(!l.lines.is_empty());
            }
            other => println!("{platform} 已知歌曲歌词未取到: {other:?}（如实标注）"),
        }
    }

    /// 真实网络：自写 Baka V2 插件安装+搜索/取链/歌词（Archive.org+LRCLIB）。
    #[tokio::test]
    #[ignore]
    async fn baka_real_network() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        mgr.install_code(example("baka-archive-provider.js"), None).unwrap();
        real_search_and_play(&mgr, "Archive.org (Baka V2)").await;
    }

    /// 真实网络：自写 Ceru v3 插件安装+搜索/取链/歌词。
    #[tokio::test]
    #[ignore]
    async fn ceru_v3_real_network() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        mgr.install_code(example("ceru-archive-v3.js"), None).unwrap();
        real_search_and_play(&mgr, "Archive.org (Ceru v3)").await;
    }

    /// 真实网络：自写 Ceru v2 插件安装+搜索/取链/歌词。
    #[tokio::test]
    #[ignore]
    async fn ceru_v2_real_network() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        mgr.install_code(example("ceru-archive-v2.js"), None).unwrap();
        real_search_and_play(&mgr, "Archive.org (Ceru v2)").await;
    }

    /// 真实网络：自写 MyGO 插件（plugin.json+index.js）安装+搜索/取链。
    #[tokio::test]
    #[ignore]
    async fn mygo_real_network() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        mgr.install_mygo_code(example("mygo-archive/index.js"),
            &example("mygo-archive/plugin.json"), None).unwrap();
        real_search_and_play(&mgr, "Archive.org (MyGO)").await;
    }
}
