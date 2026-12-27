// MusicFree 兼容层垫片（手写，MIT，本项目代码）。
// 宿主（Rust）注入：__host_http / __host_storage / __host_random / __host_log / __mf_config。
// 真实 npm 包 bundle 由 Rust 在本文件之后注入到 __mf_bundles。
"use strict";
var __mf_bundles = {};
var __mf_config = JSON.parse(__mf_config_json);

// ---------- console / 定时器 ----------
var console = {
  log: function () { __host_log("log", Array.prototype.map.call(arguments, String).join(" ")); },
  info: function () { __host_log("info", Array.prototype.map.call(arguments, String).join(" ")); },
  warn: function () { __host_log("warn", Array.prototype.map.call(arguments, String).join(" ")); },
  error: function () { __host_log("error", Array.prototype.map.call(arguments, String).join(" ")); },
  debug: function () {}
};
var __mf_timers = [], __mf_timer_id = 1;
function setTimeout(fn, ms) {
  var args = Array.prototype.slice.call(arguments, 2);
  var id = __mf_timer_id++;
  __mf_timers.push({ id: id, due: Date.now() + Math.max(0, ms || 0), fn: fn, args: args, interval: 0 });
  return id;
}
function setInterval(fn, ms) {
  var args = Array.prototype.slice.call(arguments, 2);
  var id = __mf_timer_id++;
  __mf_timers.push({ id: id, due: Date.now() + Math.max(1, ms || 1), fn: fn, args: args, interval: Math.max(1, ms || 1) });
  return id;
}
function clearTimeout(id) { __mf_timers = __mf_timers.filter(function (t) { return t.id !== id; }); }
var clearInterval = clearTimeout;
function setImmediate(fn) { return setTimeout(fn, 0); }
var clearImmediate = clearTimeout;
function requestAnimationFrame(fn) { return setTimeout(function () { fn(Date.now()); }, 16); }
// Rust 泵调用：触发到期定时器，返回距下一个定时器的毫秒数（无则 -1）
function __mf_run_timers() {
  var now = Date.now(), due = [], rest = [];
  __mf_timers.forEach(function (t) { (t.due <= now ? due : rest).push(t); });
  __mf_timers = rest;
  due.forEach(function (t) {
    if (t.interval) { t.due = now + t.interval; __mf_timers.push(t); }
    try { t.fn.apply(null, t.args); } catch (e) { console.error("timer error: " + e); }
  });
  if (!__mf_timers.length) return -1;
  return Math.max(0, Math.min.apply(null, __mf_timers.map(function (t) { return t.due; })) - Date.now());
}

// ---------- 编码 ----------
function __utf8_encode(str) {
  var out = [];
  for (var i = 0; i < str.length; i++) {
    var c = str.codePointAt(i);
    if (c > 0xffff) i++;
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
    else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 0x3f), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
  }
  return new Uint8Array(out);
}
function __utf8_decode(bytes) {
  var out = "", i = 0;
  while (i < bytes.length) {
    var b = bytes[i], c, n;
    if (b < 0x80) { c = b; n = 1; }
    else if ((b & 0xe0) === 0xc0) { c = b & 0x1f; n = 2; }
    else if ((b & 0xf0) === 0xe0) { c = b & 0x0f; n = 3; }
    else { c = b & 0x07; n = 4; }
    for (var j = 1; j < n && i + j < bytes.length; j++) c = (c << 6) | (bytes[i + j] & 0x3f);
    out += String.fromCodePoint(c);
    i += n;
  }
  return out;
}
var __B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
function __b64_encode(bytes) {
  var out = "";
  for (var i = 0; i < bytes.length; i += 3) {
    var a = bytes[i], b = bytes[i + 1], c = bytes[i + 2];
    out += __B64[a >> 2] + __B64[((a & 3) << 4) | ((b || 0) >> 4)] +
      (b === undefined ? "=" : __B64[((b & 15) << 2) | ((c || 0) >> 6)]) +
      (c === undefined ? "=" : __B64[c & 63]);
  }
  return out;
}
function __b64_decode(str) {
  str = String(str).replace(/[^A-Za-z0-9+/=]/g, "");
  var out = [];
  for (var i = 0; i < str.length; i += 4) {
    var a = __B64.indexOf(str[i]), b = __B64.indexOf(str[i + 1]);
    var c = __B64.indexOf(str[i + 2]), d = __B64.indexOf(str[i + 3]);
    out.push((a << 2) | (b >> 4));
    if (str[i + 2] !== "=" && c >= 0) out.push(((b & 15) << 4) | (c >> 2));
    if (str[i + 3] !== "=" && d >= 0) out.push(((c & 3) << 6) | d);
  }
  return new Uint8Array(out);
}
function btoa(s) { return __b64_encode(__utf8_encode(String(s))); }
function atob(s) { return __utf8_decode(__b64_decode(s)); }
function TextEncoder() {}
TextEncoder.prototype.encode = function (s) { return __utf8_encode(String(s)); };
function TextDecoder() {}
TextDecoder.prototype.decode = function (b) {
  if (b instanceof ArrayBuffer) b = new Uint8Array(b);
  return __utf8_decode(b);
};

// ---------- Buffer（常用子集） ----------
function Buffer(bytes) { this._b = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || []); this.length = this._b.length; }
Buffer.from = function (input, enc) {
  if (typeof input === "string") {
    if (enc === "base64") return new Buffer(__b64_decode(input));
    if (enc === "hex") {
      var out = [];
      for (var i = 0; i + 1 < input.length; i += 2) out.push(parseInt(input.substr(i, 2), 16));
      return new Buffer(new Uint8Array(out));
    }
    if (enc === "latin1" || enc === "binary") {
      var o2 = []; for (var j = 0; j < input.length; j++) o2.push(input.charCodeAt(j) & 0xff);
      return new Buffer(new Uint8Array(o2));
    }
    return new Buffer(__utf8_encode(input));
  }
  if (input instanceof Buffer) return new Buffer(new Uint8Array(input._b));
  if (input instanceof ArrayBuffer) return new Buffer(new Uint8Array(input));
  return new Buffer(new Uint8Array(input));
};
Buffer.alloc = function (n, fill) { var b = new Uint8Array(n); if (fill) b.fill(typeof fill === "number" ? fill : 0); return new Buffer(b); };
Buffer.allocUnsafe = Buffer.alloc;
Buffer.concat = function (list, total) {
  var len = total || list.reduce(function (s, b) { return s + b.length; }, 0);
  var out = new Uint8Array(len), off = 0;
  list.forEach(function (b) { var bytes = b instanceof Buffer ? b._b : b; out.set(bytes.subarray(0, len - off), off); off += bytes.length; });
  return new Buffer(out);
};
Buffer.isBuffer = function (x) { return x instanceof Buffer; };
Buffer.byteLength = function (s) { return __utf8_encode(String(s)).length; };
Buffer.prototype.toString = function (enc) {
  if (enc === "base64") return __b64_encode(this._b);
  if (enc === "hex") return Array.prototype.map.call(this._b, function (b) { return ("0" + b.toString(16)).slice(-2); }).join("");
  if (enc === "latin1" || enc === "binary") return Array.prototype.map.call(this._b, function (b) { return String.fromCharCode(b); }).join("");
  return __utf8_decode(this._b);
};
Buffer.prototype.slice = function (a, b) { return new Buffer(this._b.slice(a, b)); };
Buffer.prototype.subarray = Buffer.prototype.slice;
Buffer.prototype.toJSON = function () { return { type: "Buffer", data: Array.prototype.slice.call(this._b) }; };

// ---------- URL ----------
function URLSearchParams(init) {
  this._p = [];
  var self = this;
  if (typeof init === "string") {
    init.replace(/^\?/, "").split("&").forEach(function (kv) {
      if (!kv) return;
      var i = kv.indexOf("=");
      self._p.push([decodeURIComponent((i < 0 ? kv : kv.slice(0, i)).replace(/\+/g, " ")),
                    decodeURIComponent((i < 0 ? "" : kv.slice(i + 1)).replace(/\+/g, " "))]);
    });
  } else if (init && typeof init === "object") {
    Object.keys(init).forEach(function (k) { self._p.push([k, String(init[k])]); });
  }
}
URLSearchParams.prototype.get = function (k) { var f = this._p.filter(function (p) { return p[0] === k; }); return f.length ? f[0][1] : null; };
URLSearchParams.prototype.getAll = function (k) { return this._p.filter(function (p) { return p[0] === k; }).map(function (p) { return p[1]; }); };
URLSearchParams.prototype.has = function (k) { return this._p.some(function (p) { return p[0] === k; }); };
URLSearchParams.prototype.set = function (k, v) { this.delete(k); this._p.push([k, String(v)]); };
URLSearchParams.prototype.append = function (k, v) { this._p.push([k, String(v)]); };
URLSearchParams.prototype.delete = function (k) { this._p = this._p.filter(function (p) { return p[0] !== k; }); };
URLSearchParams.prototype.toString = function () {
  return this._p.map(function (p) { return encodeURIComponent(p[0]) + "=" + encodeURIComponent(p[1]); }).join("&");
};
URLSearchParams.prototype.forEach = function (fn) { this._p.forEach(function (p) { fn(p[1], p[0]); }); };

function URL(url, base) {
  var m = String(url).match(/^([a-zA-Z][a-zA-Z0-9+.-]*:)?(\/\/([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/);
  if (!m) throw new TypeError("Invalid URL: " + url);
  if (!m[1] && base) { var b = new URL(base); return new URL(b.protocol + "//" + b.host + (url.charAt(0) === "/" ? url : b.pathname.replace(/[^/]*$/, "") + url)); }
  this.protocol = m[1] || "";
  this.host = m[3] || "";
  var hp = this.host.split(":");
  this.hostname = hp[0]; this.port = hp[1] || "";
  this.pathname = m[4] || "/";
  this.search = m[5] || "";
  this.hash = m[6] || "";
  this.origin = this.protocol + "//" + this.host;
  this.searchParams = new URLSearchParams(this.search);
  var self = this;
  Object.defineProperty(this, "href", {
    get: function () { return self.toString(); },
    set: function (v) { var u = new URL(v); Object.assign(self, u); }
  });
  Object.defineProperty(this, "search", {
    get: function () { var q = self.searchParams.toString(); return q ? "?" + q : ""; },
    set: function (v) { self.searchParams = new URLSearchParams(v); }
  });
}
URL.prototype.toString = function () {
  var s = this.searchParams.toString();
  return this.protocol + (this.host ? "//" + this.host : "") + this.pathname + (s ? "?" + s : "") + this.hash;
};

// ---------- env / process / navigator / crypto ----------
var env = {
  getUserVariables: function () { return __mf_config.userVariables || {}; },
  userVariables: __mf_config.userVariables || {},
  os: __mf_config.os,
  appVersion: __mf_config.appVersion,
  lang: __mf_config.lang,
  capabilities: { structuredLyric: true }
};
var process = { env: env, platform: __mf_config.os === "windows" ? "win32" : __mf_config.os, version: "v0.0.0-musicfree-compat" };
var navigator = { product: "MusicFreeCompat", userAgent: "MusicFree/" + __mf_config.appVersion };
var performance = { now: function () { return Date.now(); } };
var crypto = {
  getRandomValues: function (arr) {
    var bytes = __b64_decode(__host_random(arr.length));
    for (var i = 0; i < arr.length; i++) arr[i] = bytes[i];
    return arr;
  }
};
function structuredClone(x) { return JSON.parse(JSON.stringify(x)); }

// ---------- 宿主 HTTP 桥 ----------
function __mf_http(req) {
  var resp = JSON.parse(__host_http(JSON.stringify(req)));
  if (resp.error) {
    var e = new Error(resp.error);
    e.code = resp.code || "ERR_NETWORK";
    throw e;
  }
  return resp;
}
function __mf_headers_obj(h) {
  var out = {};
  if (!h) return out;
  Object.keys(h).forEach(function (k) { out[k.toLowerCase()] = String(h[k]); });
  return out;
}

// fetch（常用子集）
function Headers(init) { this._h = __mf_headers_obj(init); }
Headers.prototype.get = function (k) { return this._h[k.toLowerCase()] || null; };
Headers.prototype.set = function (k, v) { this._h[k.toLowerCase()] = String(v); };
Headers.prototype.has = function (k) { return k.toLowerCase() in this._h; };
function fetch(url, opts) {
  opts = opts || {};
  return Promise.resolve().then(function () {
    var resp = __mf_http({
      method: (opts.method || "GET").toUpperCase(),
      url: String(url),
      headers: __mf_headers_obj(opts.headers),
      body: opts.body != null ? String(opts.body) : null,
      timeoutMs: 15000
    });
    var headers = new Headers(resp.headers);
    return {
      ok: resp.status >= 200 && resp.status < 300,
      status: resp.status, statusText: resp.statusText, url: resp.responseURL,
      headers: headers,
      text: function () { return Promise.resolve(resp.body); },
      json: function () { return Promise.resolve(JSON.parse(resp.body)); },
      arrayBuffer: function () { return Promise.resolve(__b64_decode(resp.bodyBase64 || "").buffer); }
    };
  });
}
// XMLHttpRequest（异步常用子集）
function XMLHttpRequest() { this._headers = {}; this.readyState = 0; }
XMLHttpRequest.prototype.open = function (method, url) { this._method = method; this._url = url; this.readyState = 1; };
XMLHttpRequest.prototype.setRequestHeader = function (k, v) { this._headers[k] = v; };
XMLHttpRequest.prototype.send = function (body) {
  var self = this;
  Promise.resolve().then(function () {
    var resp = __mf_http({ method: self._method.toUpperCase(), url: self._url, headers: __mf_headers_obj(self._headers), body: body != null ? String(body) : null, timeoutMs: self.timeout || 15000 });
    self.status = resp.status; self.statusText = resp.statusText;
    self.responseText = resp.body; self.response = resp.body; self.responseURL = resp.responseURL;
    self._respHeaders = resp.headers; self.readyState = 4;
    if (self.onreadystatechange) self.onreadystatechange();
    if (self.onload) self.onload();
  }).catch(function (e) { if (self.onerror) self.onerror(e); });
};
XMLHttpRequest.prototype.getResponseHeader = function (k) { return (this._respHeaders || {})[k.toLowerCase()] || null; };
XMLHttpRequest.prototype.getAllResponseHeaders = function () {
  var h = this._respHeaders || {};
  return Object.keys(h).map(function (k) { return k + ": " + h[k]; }).join("\r\n");
};
function AbortController() { this.signal = { aborted: false }; }
AbortController.prototype.abort = function () { this.signal.aborted = true; };
function FormData() { this._p = []; }
FormData.prototype.append = function (k, v) { this._p.push([k, v]); };
FormData.prototype.get = function (k) { var f = this._p.filter(function (p) { return p[0] === k; }); return f.length ? f[0][1] : null; };

// ---------- axios 语义复刻 ----------
// 独立实例、默认超时 2000ms（MusicFree 新运行时口径）、cookie 由宿主按插件隔离、
// responseURL 位置、validateStatus、拦截器（常用子集）。
function __axios_create(defaults) {
  defaults = defaults || {};
  var reqInterceptors = [], resInterceptors = [];
  function request(config) {
    if (typeof config === "string") config = { url: config };
    config = Object.assign({}, defaults, config);
    config.headers = Object.assign({}, defaults.headers || {}, config.headers || {});
    var chain = Promise.resolve(config);
    reqInterceptors.forEach(function (i) { chain = chain.then(i.onF, i.onR); });
    chain = chain.then(function (cfg) {
      var url = cfg.url;
      if (cfg.baseURL && !/^https?:\/\//.test(url)) url = cfg.baseURL.replace(/\/$/, "") + "/" + String(url).replace(/^\//, "");
      if (cfg.params) {
        var qs = Object.keys(cfg.params).filter(function (k) { return cfg.params[k] != null; })
          .map(function (k) { return encodeURIComponent(k) + "=" + encodeURIComponent(cfg.params[k]); }).join("&");
        if (qs) url += (url.indexOf("?") >= 0 ? "&" : "?") + qs;
      }
      var body = null;
      var headers = __mf_headers_obj(cfg.headers);
      if (cfg.data != null) {
        if (typeof cfg.data === "string") body = cfg.data;
        else if (cfg.data instanceof URLSearchParams) { body = cfg.data.toString(); headers["content-type"] = headers["content-type"] || "application/x-www-form-urlencoded"; }
        else { body = JSON.stringify(cfg.data); headers["content-type"] = headers["content-type"] || "application/json"; }
      }
      var resp = __mf_http({
        method: (cfg.method || "get").toUpperCase(), url: url, headers: headers, body: body,
        timeoutMs: cfg.timeout != null ? cfg.timeout : 2000
      });
      var data = resp.body;
      var ct = (resp.headers["content-type"] || "");
      if (cfg.responseType !== "text" && cfg.responseType !== "arraybuffer" &&
          (ct.indexOf("json") >= 0 || /^\s*[[{]/.test(data))) {
        try { data = JSON.parse(data); } catch (e) { /* 保持文本 */ }
      }
      var response = {
        data: data, status: resp.status, statusText: resp.statusText,
        headers: resp.headers, config: cfg,
        request: { responseURL: resp.responseURL, res: { responseUrl: resp.responseURL } }
      };
      var validate = cfg.validateStatus || function (s) { return s >= 200 && s < 300; };
      if (!validate(resp.status)) {
        var err = new Error("Request failed with status code " + resp.status);
        err.response = response; err.config = cfg; err.code = resp.status >= 500 ? "ERR_BAD_RESPONSE" : "ERR_BAD_REQUEST";
        throw err;
      }
      return response;
    });
    resInterceptors.forEach(function (i) { chain = chain.then(i.onF, i.onR); });
    return chain;
  }
  var instance = function (config) { return request(config); };
  ["get", "delete", "head", "options"].forEach(function (m) {
    instance[m] = function (url, config) { return request(Object.assign({}, config, { method: m, url: url })); };
  });
  ["post", "put", "patch"].forEach(function (m) {
    instance[m] = function (url, data, config) { return request(Object.assign({}, config, { method: m, url: url, data: data })); };
  });
  instance.request = request;
  instance.create = function (d) { return __axios_create(Object.assign({}, defaults, d)); };
  instance.defaults = defaults;
  instance.interceptors = {
    request: { use: function (onF, onR) { reqInterceptors.push({ onF: onF, onR: onR }); } },
    response: { use: function (onF, onR) { resInterceptors.push({ onF: onF, onR: onR }); } }
  };
  instance.all = function (ps) { return Promise.all(ps); };
  instance.spread = function (fn) { return function (arr) { return fn.apply(null, arr); }; };
  instance.isAxiosError = function (e) { return !!(e && e.response); };
  return instance;
}
var __axios = __axios_create({ timeout: 2000 });

// ---------- storage ----------
var __storage = {
  getItem: function (key) { return Promise.resolve(JSON.parse(__host_storage("get", key, ""))); },
  setItem: function (key, value) { __host_storage("set", key, JSON.stringify(value === undefined ? null : value)); return Promise.resolve(); },
  removeItem: function (key) { __host_storage("remove", key, ""); return Promise.resolve(); },
  clear: function () { __host_storage("clear", "", ""); return Promise.resolve(); },
  getAllKeys: function () { return Promise.resolve(JSON.parse(__host_storage("keys", "", ""))); }
};
__storage.get = __storage.getItem; __storage.set = __storage.setItem; __storage.remove = __storage.removeItem;

// ---------- require ----------
function require(name) {
  if (name === "axios") return __axios;
  if (name === "musicfree/storage" || name === "@musicfree/storage") return __storage;
  if (name === "webdav") return {
    createClient: function () { throw new Error("webdav 垫片未实现（占位）"); }
  };
  if (name === "@react-native-cookies/cookies") return {
    get: function () { return Promise.resolve({}); },
    set: function () { return Promise.resolve(true); },
    clearAll: function () { return Promise.resolve(true); }
  };
  if (__mf_bundles[name]) return __mf_bundles[name];
  throw new Error("Cannot find module '" + name + "'（宿主仅提供 MusicFree 内置包）");
}

// ---------- CommonJS + 调用协议 ----------
var module = { exports: {} };
var exports = module.exports;
var __mf_result = null;
function __mf_invoke(method, argsJson) {
  __mf_result = { settled: false, ok: false, value: null, error: null };
  var fn = module.exports[method];
  if (typeof fn !== "function") {
    __mf_result = { settled: true, ok: false, value: null, error: "插件未实现方法 " + method };
    return;
  }
  var args = JSON.parse(argsJson);
  Promise.resolve()
    .then(function () { return fn.apply(module.exports, args); })
    .then(function (v) {
      __mf_result = { settled: true, ok: true, value: JSON.stringify(v === undefined ? null : v), error: null };
    })
    .catch(function (e) {
      __mf_result = { settled: true, ok: false, value: null,
        error: String((e && e.message) || e)
          + (e && e.code ? " [code=" + e.code + "]" : "")
          + (e && e.stack ? "\n" + e.stack : "") };
    });
}
function __mf_meta() {
  var e = module.exports;
  var methods = ["search", "getMediaSource", "getLyric", "getMusicInfo", "getAlbumInfo",
    "getPlaylistInfo", "getMusicSheetInfo", "getArtistWorks", "getTopLists", "getTopListDetail",
    "getRecommendPlaylistTags", "getRecommendPlaylistsByTag", "getMusicComments",
    "importMusicItem", "importPlaylist", "importMusicSheet"];
  return JSON.stringify({
    platform: e.platform || null, author: e.author || null, version: e.version || "0.0.0",
    srcUrl: e.srcUrl || null, supportedSearchType: e.supportedSearchType || null,
    userVariables: e.userVariables || null,
    methods: methods.filter(function (m) { return typeof e[m] === "function"; })
  });
}
