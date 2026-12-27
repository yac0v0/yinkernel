// 洛雪音源脚本宿主环境（lx 全局对象）。
// 宿主注入：__lx_http / __lx_send / __lx_random / __lx_zlib / __lx_log，
// 以及 __lx_bundles（crypto-js / big-integer 真实 npm 包预打包，复用 plugin-musicfree 的垫片）。
// 脚本没有 fetch/XHR/fs，只有 lx.request 一条网络通道（与洛雪一致）。
'use strict';
var __lx_bundles = {};
var __lx_handlers = {};
var __lx_result = null;
var __lx_timers = [];
var __lx_timer_seq = 1;

function setTimeout(fn, ms) {
  var id = __lx_timer_seq++;
  __lx_timers.push({ id: id, at: Date.now() + (ms || 0), fn: fn, interval: 0 });
  return id;
}
function setInterval(fn, ms) {
  var id = __lx_timer_seq++;
  __lx_timers.push({ id: id, at: Date.now() + (ms || 0), fn: fn, interval: ms || 0 });
  return id;
}
function clearTimeout(id) { __lx_timers = __lx_timers.filter(function (t) { return t.id !== id; }); }
function clearInterval(id) { clearTimeout(id); }
function __lx_run_timers() {
  var now = Date.now();
  var due = __lx_timers.filter(function (t) { return t.at <= now; });
  __lx_timers = __lx_timers.filter(function (t) { return t.at > now; });
  due.forEach(function (t) {
    if (t.interval) { t.at = now + t.interval; __lx_timers.push(t); }
    try { t.fn(); } catch (e) { __lx_log('error', 'timer: ' + e); }
  });
  if (!__lx_timers.length) return 0;
  return Math.max(0, Math.min.apply(null, __lx_timers.map(function (t) { return t.at; })) - now);
}
var console = {
  log: function () { __lx_log('log', Array.prototype.map.call(arguments, String).join(' ')); },
  info: function () { __lx_log('info', Array.prototype.map.call(arguments, String).join(' ')); },
  warn: function () { __lx_log('warn', Array.prototype.map.call(arguments, String).join(' ')); },
  error: function () { __lx_log('error', Array.prototype.map.call(arguments, String).join(' ')); },
};

// ---------- Buffer（Node 语义子集：from/toString/concat/slice/alloc） ----------
var __b64chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
function __bytesToB64(bytes) {
  var out = '';
  for (var i = 0; i < bytes.length; i += 3) {
    var a = bytes[i], b = i + 1 < bytes.length ? bytes[i + 1] : 0, c = i + 2 < bytes.length ? bytes[i + 2] : 0;
    out += __b64chars[a >> 2] + __b64chars[((a & 3) << 4) | (b >> 4)];
    out += i + 1 < bytes.length ? __b64chars[((b & 15) << 2) | (c >> 6)] : '=';
    out += i + 2 < bytes.length ? __b64chars[c & 63] : '=';
  }
  return out;
}
function __b64ToBytes(s) {
  s = String(s).replace(/[^A-Za-z0-9+/=]/g, '');
  var out = [];
  for (var i = 0; i < s.length; i += 4) {
    var a = __b64chars.indexOf(s[i]), b = __b64chars.indexOf(s[i + 1]);
    var c = s[i + 2] === '=' ? 0 : __b64chars.indexOf(s[i + 2]);
    var d = s[i + 3] === '=' ? 0 : __b64chars.indexOf(s[i + 3]);
    out.push(((a << 2) | (b >> 4)) & 255);
    if (s[i + 2] !== '=') out.push((((b & 15) << 4) | (c >> 2)) & 255);
    if (s[i + 3] !== '=') out.push((((c & 3) << 6) | d) & 255);
  }
  return out;
}
function __utf8Encode(str) {
  var out = [];
  for (var i = 0; i < str.length; i++) {
    var cp = str.codePointAt(i);
    if (cp > 0xffff) i++;
    if (cp < 0x80) out.push(cp);
    else if (cp < 0x800) out.push(0xc0 | (cp >> 6), 0x80 | (cp & 63));
    else if (cp < 0x10000) out.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 63), 0x80 | (cp & 63));
    else out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 63), 0x80 | ((cp >> 6) & 63), 0x80 | (cp & 63));
  }
  return out;
}
function __utf8Decode(bytes) {
  var out = '', i = 0;
  while (i < bytes.length) {
    var b = bytes[i];
    if (b < 0x80) { out += String.fromCharCode(b); i++; }
    else if ((b & 0xe0) === 0xc0) { out += String.fromCharCode(((b & 31) << 6) | (bytes[i + 1] & 63)); i += 2; }
    else if ((b & 0xf0) === 0xe0) { out += String.fromCharCode(((b & 15) << 12) | ((bytes[i + 1] & 63) << 6) | (bytes[i + 2] & 63)); i += 3; }
    else {
      var cp = ((b & 7) << 18) | ((bytes[i + 1] & 63) << 12) | ((bytes[i + 2] & 63) << 6) | (bytes[i + 3] & 63);
      out += String.fromCodePoint(cp); i += 4;
    }
  }
  return out;
}
function LxBuffer(bytes) { this._bytes = bytes; this.length = bytes.length; }
LxBuffer.prototype.toString = function (encoding) {
  var enc = (encoding || 'utf8').toLowerCase();
  if (enc === 'hex') return this._bytes.map(function (b) { return ('0' + b.toString(16)).slice(-2); }).join('');
  if (enc === 'base64') return __bytesToB64(this._bytes);
  if (enc === 'binary' || enc === 'latin1') return this._bytes.map(function (b) { return String.fromCharCode(b); }).join('');
  return __utf8Decode(this._bytes);
};
LxBuffer.prototype.slice = function (start, end) {
  return new LxBuffer(this._bytes.slice(start || 0, end));
};
LxBuffer.prototype.toJSON = function () { return { type: 'Buffer', data: this._bytes.slice() }; };
function __toBytes(input, encoding) {
  if (input instanceof LxBuffer) return input._bytes.slice();
  if (Array.isArray(input)) return input.map(function (b) { return b & 255; });
  if (input instanceof ArrayBuffer) return Array.prototype.slice.call(new Uint8Array(input));
  if (ArrayBuffer.isView && ArrayBuffer.isView(input)) return Array.prototype.slice.call(new Uint8Array(input.buffer, input.byteOffset, input.byteLength));
  var str = String(input);
  var enc = (encoding || 'utf8').toLowerCase();
  if (enc === 'hex') {
    var out = [];
    for (var i = 0; i + 1 < str.length; i += 2) out.push(parseInt(str.substr(i, 2), 16) & 255);
    return out;
  }
  if (enc === 'base64') return __b64ToBytes(str);
  if (enc === 'binary' || enc === 'latin1') return str.split('').map(function (c) { return c.charCodeAt(0) & 255; });
  return __utf8Encode(str);
}
var __bufferUtil = {
  from: function (input, encoding) { return new LxBuffer(__toBytes(input, encoding)); },
  bufToString: function (buf, format) { return new LxBuffer(__toBytes(buf)).toString(format); },
};
// 脚本里偶尔直接用全局 Buffer
var Buffer = {
  from: __bufferUtil.from,
  alloc: function (n, fill) { return new LxBuffer(new Array(n).fill(fill || 0)); },
  concat: function (list) {
    var out = [];
    list.forEach(function (b) { out = out.concat(__toBytes(b)); });
    return new LxBuffer(out);
  },
  isBuffer: function (x) { return x instanceof LxBuffer; },
};

// ---------- crypto（crypto-js + big-integer 真实包） ----------
function __wordArrayToBytes(wa) {
  var out = [];
  for (var i = 0; i < wa.sigBytes; i++) {
    out.push((wa.words[i >>> 2] >>> (24 - (i % 4) * 8)) & 255);
  }
  return out;
}
function __bytesToWordArray(CryptoJS, bytes) {
  var words = [];
  for (var i = 0; i < bytes.length; i++) {
    words[i >>> 2] = (words[i >>> 2] || 0) | (bytes[i] << (24 - (i % 4) * 8));
  }
  return CryptoJS.lib.WordArray.create(words, bytes.length);
}
// RSA 公钥 DER 最小解析：SubjectPublicKeyInfo 或 PKCS#1，取 modulus/exponent
function __parseRsaPublicKey(pem) {
  var b64 = String(pem).replace(/-----[^-]+-----/g, '').replace(/\s+/g, '');
  var der = __b64ToBytes(b64);
  var pos = 0;
  function readLen() {
    var b = der[pos++];
    if (b < 0x80) return b;
    var n = b & 0x7f, len = 0;
    for (var i = 0; i < n; i++) len = (len << 8) | der[pos++];
    return len;
  }
  function readTlv() {
    var tag = der[pos++];
    var len = readLen();
    var start = pos;
    pos += len;
    return { tag: tag, start: start, len: len };
  }
  var outer = readTlv(); // SEQUENCE
  pos = outer.start;
  var first = readTlv();
  if (first.tag === 0x30) {
    // SubjectPublicKeyInfo: algorithm SEQUENCE + BIT STRING
    var bit = readTlv();
    pos = bit.start + 1; // 跳过 unused-bits 字节
    var inner = readTlv(); // RSAPublicKey SEQUENCE
    pos = inner.start;
  } else {
    pos = outer.start; // PKCS#1 直接是 modulus/exponent
  }
  var mod = readTlv();
  var exp = readTlv();
  function intHex(t) {
    var bytes = der.slice(t.start, t.start + t.len);
    while (bytes.length > 1 && bytes[0] === 0) bytes.shift();
    return bytes.map(function (b) { return ('0' + b.toString(16)).slice(-2); }).join('') || '0';
  }
  return { modulusHex: intHex(mod), exponentHex: intHex(exp) };
}
var __cryptoUtil = {
  md5: function (str) {
    return __lx_bundles['crypto-js'].MD5(String(str)).toString();
  },
  aesEncrypt: function (buffer, mode, key, iv) {
    var CryptoJS = __lx_bundles['crypto-js'];
    var m = String(mode || '').toLowerCase();
    var isEcb = m.indexOf('ecb') >= 0;
    var data = __bytesToWordArray(CryptoJS, __toBytes(buffer));
    var keyWa = __bytesToWordArray(CryptoJS, __toBytes(key));
    var opts = { mode: isEcb ? CryptoJS.mode.ECB : CryptoJS.mode.CBC, padding: CryptoJS.pad.Pkcs7 };
    if (!isEcb) opts.iv = __bytesToWordArray(CryptoJS, __toBytes(iv));
    var enc = CryptoJS.AES.encrypt(data, keyWa, opts);
    return new LxBuffer(__wordArrayToBytes(enc.ciphertext));
  },
  rsaEncrypt: function (buffer, key) {
    var bigInt = __lx_bundles['big-integer'];
    var parsed = __parseRsaPublicKey(key);
    var modulus = bigInt(parsed.modulusHex, 16);
    var exponent = bigInt(parsed.exponentHex, 16);
    var keyBytes = Math.ceil(parsed.modulusHex.length / 2);
    var data = __toBytes(buffer);
    if (data.length > keyBytes) throw new Error('rsaEncrypt: data longer than key');
    // 左填充 0 到密钥长度（RSA_NO_PADDING，与洛雪一致）
    var padded = new Array(keyBytes - data.length).fill(0).concat(data);
    var hex = padded.map(function (b) { return ('0' + b.toString(16)).slice(-2); }).join('');
    var cipher = bigInt(hex || '0', 16).modPow(exponent, modulus);
    var outHex = cipher.toString(16);
    while (outHex.length < keyBytes * 2) outHex = '0' + outHex;
    return new LxBuffer(__toBytes(outHex, 'hex'));
  },
  randomBytes: function (size) {
    return new LxBuffer(__b64ToBytes(__lx_random(size)));
  },
};

// ---------- zlib（宿主 flate2） ----------
var __zlibUtil = {
  inflate: function (buffer) {
    return Promise.resolve().then(function () {
      var out = __lx_zlib('inflate', __bytesToB64(__toBytes(buffer)));
      if (out.indexOf('ERR:') === 0) throw new Error(out.slice(4));
      return new LxBuffer(__b64ToBytes(out));
    });
  },
  deflate: function (buffer) {
    return Promise.resolve().then(function () {
      var out = __lx_zlib('deflate', __bytesToB64(__toBytes(buffer)));
      if (out.indexOf('ERR:') === 0) throw new Error(out.slice(4));
      return new LxBuffer(__b64ToBytes(out));
    });
  },
};

// ---------- lx.request（唯一网络通道，回调形态） ----------
function __lxRequest(url, options, callback) {
  if (typeof options === 'function') { callback = options; options = {}; }
  options = options || {};
  var respJson = __lx_http(JSON.stringify({
    url: String(url),
    method: (options.method || 'GET').toUpperCase(),
    headers: options.headers || {},
    body: options.body === undefined ? null : options.body,
    form: options.form === undefined ? null : options.form,
    formData: options.formData === undefined ? null : options.formData,
    timeoutMs: Math.min(options.timeout || 60000, 60000),
  }));
  var r = JSON.parse(respJson);
  if (r.error) {
    callback(new Error(r.error), null, null);
  } else {
    var body = r.body;
    // JSON 自动解析（与洛雪一致）：content-type 含 json 或正文可解析为对象/数组
    var ct = (r.headers && (r.headers['content-type'] || '')) || '';
    if (typeof body === 'string' && body) {
      var trimmed = body.trim();
      if (ct.indexOf('json') >= 0 || trimmed[0] === '{' || trimmed[0] === '[') {
        try { body = JSON.parse(body); } catch (e) { /* 保持原文 */ }
      }
    }
    callback(null, {
      statusCode: r.status,
      statusMessage: r.statusText || '',
      headers: r.headers || {},
      body: body,
      raw: r.body,
    }, body);
  }
  return function () { /* 同步桥已完成，取消为 no-op（如实标注） */ };
}

// ---------- lx 全局对象 ----------
var lx = {
  EVENT_NAMES: { inited: 'inited', request: 'request', updateAlert: 'updateAlert' },
  version: '2.0.0',
  env: 'desktop',
  currentScriptInfo: JSON.parse(__lx_script_info_json),
  on: function (event, handler) { __lx_handlers[event] = handler; },
  send: function (event, data) { __lx_send(event, JSON.stringify(data === undefined ? null : data)); },
  request: __lxRequest,
  utils: { crypto: __cryptoUtil, buffer: __bufferUtil, zlib: __zlibUtil },
};
globalThis.lx = lx;

// 宿主分发 request：handler 必须返回 Promise
function __lx_dispatch(payloadJson) {
  __lx_result = { settled: false, ok: false, value: null, error: null };
  var payload = JSON.parse(payloadJson);
  var handler = __lx_handlers['request'];
  if (!handler) {
    __lx_result = { settled: true, ok: false, value: null, error: '脚本未注册 request handler' };
    return;
  }
  var ret;
  try {
    ret = handler(payload);
  } catch (e) {
    __lx_result = { settled: true, ok: false, value: null, error: String(e && e.message || e) };
    return;
  }
  if (!ret || typeof ret.then !== 'function') {
    __lx_result = { settled: true, ok: false, value: null, error: 'request handler 必须返回 Promise' };
    return;
  }
  ret.then(function (v) {
    __lx_result = { settled: true, ok: true, value: JSON.stringify(v === undefined ? null : v), error: null };
  }, function (e) {
    __lx_result = { settled: true, ok: false, value: null, error: String(e && e.message || e) };
  });
}
