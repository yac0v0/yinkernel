//! 多生态订阅清单解析与插件格式识别。
//!
//! 主打兼容性：用户贴什么格式的订阅链接，内核先识别再解析。
//! 已识别的清单形态（2026-12-27 调研，见 docs/SOURCE-FORMATS.md）：
//! - MusicFree：`{desc?, plugins:[{name,url,version}]}` 或裸数组
//! - Baka：同上 + 每项 `id`（反域名式，如 org.xxx.qq）；V1/V2 订阅端点不同，清单结构同族
//! - Ceru/澜音：`{desc,count,plugins:[{name,version,file,id,category,qualities,topQuality}]}`
//!   无 url，`file` 是相对清单目录的文件名；社区投稿形态用 `download`+`sha256`
//! - MyGO Music：`mygo-music://install-plugin?repo=owner/repo` 协议链接，
//!   插件是 GitHub 仓库根目录 plugin.json + index.js 的文件夹形态
//! - 通用兜底：顶层 data/list/items 数组，条目 url/download/file/path/srcUrl 任一字段

use serde::{Deserialize, Serialize};

/// 清单所属生态（自动识别结果）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ManifestFormat {
    MusicFree,
    Baka,
    Ceru,
    MyGo,
    Generic,
}

impl ManifestFormat {
    pub fn label(&self) -> &'static str {
        match self {
            Self::MusicFree => "MusicFree 订阅",
            Self::Baka => "Baka 订阅",
            Self::Ceru => "Ceru/澜音 订阅",
            Self::MyGo => "MyGO Music 插件仓库",
            Self::Generic => "通用清单",
        }
    }
}

/// 插件代码所属生态（安装前识别，避免拿错加载器硬跑）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginFormat {
    MusicFree,
    Lx,
    CeruV1,
    CeruV2Plus,
    BakaV2,
    MyGo,
    Unknown,
}

impl PluginFormat {
    pub fn label(&self) -> &'static str {
        match self {
            Self::MusicFree => "MusicFree 插件",
            Self::Lx => "洛雪 LX 音源脚本",
            Self::CeruV1 => "澜音 Ceru v1 插件",
            Self::CeruV2Plus => "澜音 Ceru v2/v3 插件",
            Self::BakaV2 => "Baka V2 Provider",
            Self::MyGo => "MyGO Music 插件",
            Self::Unknown => "未知格式",
        }
    }
    /// 内核当前能否直接加载运行
    pub fn loadable(&self) -> bool {
        matches!(self, Self::MusicFree | Self::Lx | Self::CeruV1
            | Self::CeruV2Plus | Self::BakaV2 | Self::MyGo)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestItem {
    pub name: Option<String>,
    /// 插件文件地址（相对地址已按清单位置解析为绝对地址）
    pub url: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    /// 生态内插件 id（Baka org.xxx / Ceru ceru.xxx），MusicFree 清单通常没有
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Ceru 清单声明的音质档位
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qualities: Vec<String>,
    /// 社区投稿形态的完整性校验
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub format: ManifestFormat,
    /// Ceru v2/v3 清单声明的插件契约版本
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_version: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParsedManifest {
    pub format: ManifestFormat,
    pub description: Option<String>,
    pub items: Vec<ManifestItem>,
}

/// 解析任意生态的订阅清单。base_url 是清单自身地址，用于解析相对 file/url。
pub fn parse_manifest(text: &str, base_url: &str) -> anyhow::Result<ParsedManifest> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| anyhow::anyhow!("清单不是合法 JSON: {e}"))?;
    let description = value.get("desc")
        .or_else(|| value.get("description"))
        .and_then(|v| v.as_str()).map(|s| s.to_string());
    let raw_items: Vec<serde_json::Value> = if let Some(arr) = value.as_array() {
        arr.clone()
    } else {
        ["plugins", "data", "list", "items"].iter()
            .find_map(|k| value.get(k).and_then(|p| p.as_array()).cloned())
            .ok_or_else(|| anyhow::anyhow!(
                "清单里找不到插件数组（plugins/data/list/items 都没有）"))?
    };

    // 先逐条抽字段，再按特征判定生态
    struct Raw {
        name: Option<String>, addr: String, version: Option<String>,
        author: Option<String>, description: Option<String>,
        id: Option<String>, qualities: Vec<String>, sha256: Option<String>,
        addr_field: &'static str,
        manifest_version: Option<u64>,
    }
    let mut raws = Vec::new();
    for item in &raw_items {
        let s = |k: &str| item.get(k).and_then(|v| v.as_str()).map(|v| v.to_string());
        let (addr, addr_field) = ["url", "download", "file", "path", "srcUrl"].iter()
            .find_map(|k| s(k).map(|v| (v, *k)))
            .map(|(v, k)| (v, k))
            .unwrap_or_default();
        if addr.is_empty() { continue; }
        let qualities = item.get("qualities").and_then(|q| q.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        raws.push(Raw {
            name: s("name"), addr, version: s("version"), author: s("author"),
            description: s("description"), id: s("id"), qualities,
            sha256: s("sha256"), addr_field,
            manifest_version: item.get("manifestVersion").and_then(|v| v.as_u64()),
        });
    }
    if raws.is_empty() {
        anyhow::bail!("清单解析出 0 个插件条目");
    }

    let format = detect_manifest_format(&value, &raws.iter().map(|r| (
        r.addr_field, r.id.as_deref(), r.addr.as_str())).collect::<Vec<_>>(), base_url);

    let items = raws.into_iter().map(|r| ManifestItem {
        name: r.name,
        url: resolve_item_url(base_url, &r.addr, r.addr_field, format),
        version: r.version,
        author: r.author,
        description: r.description,
        id: r.id,
        qualities: r.qualities,
        sha256: r.sha256,
        format,
        manifest_version: r.manifest_version,
    }).collect();
    Ok(ParsedManifest { format, description, items })
}

fn detect_manifest_format(
    value: &serde_json::Value,
    items: &[(&str, Option<&str>, &str)],
    base_url: &str,
) -> ManifestFormat {
    let base = base_url.to_lowercase();
    // Ceru：条目用 file 相对文件名，或 id 以 ceru. 开头，或顶层带 count+qualities
    if items.iter().any(|(f, id, _)| *f == "file"
        || id.map(|i| i.starts_with("ceru.")).unwrap_or(false))
        || (value.get("count").is_some()
            && value.get("plugins").and_then(|p| p.as_array())
                .map(|a| a.iter().any(|i| i.get("qualities").is_some()))
                .unwrap_or(false))
    {
        return ManifestFormat::Ceru;
    }
    // Baka：清单地址或插件地址带 baka 标记，或 id 是反域名式
    if base.contains("baka")
        || items.iter().any(|(_, id, addr)| addr.to_lowercase().contains("baka")
            || id.map(|i| i.matches('.').count() >= 2).unwrap_or(false))
    {
        return ManifestFormat::Baka;
    }
    // MusicFree：标准 plugins+url 形态
    if value.get("plugins").is_some() || value.is_array() {
        return ManifestFormat::MusicFree;
    }
    ManifestFormat::Generic
}

/// MyGO Music 安装协议解析结果
#[derive(Debug, Clone, Serialize)]
pub struct MyGoInstall {
    /// owner/repo
    pub repo: String,
    /// 仓库根目录 plugin.json 的 raw 地址候选（main/master）
    pub plugin_json_urls: Vec<String>,
    /// 仓库主页
    pub repo_url: String,
}

/// 识别并解析 MyGO 安装链接 / GitHub 仓库引用。
/// 收：mygo-music://install-plugin?repo=owner/repo、mygo-music-dev:// 同形、
/// https://github.com/owner/repo、裸 owner/repo（需带 mygo 语境时才由调用方传入）。
pub fn parse_mygo_install(input: &str) -> Option<MyGoInstall> {
    let input = input.trim();
    let repo = if let Some(rest) = input.strip_prefix("mygo-music://install-plugin")
        .or_else(|| input.strip_prefix("mygo-music-dev://install-plugin"))
    {
        let query = rest.trim_start_matches('?');
        query.split('&').find_map(|kv| kv.strip_prefix("repo="))
            .map(|v| urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string()))?
    } else if let Some(rest) = input.strip_prefix("https://github.com/")
        .or_else(|| input.strip_prefix("http://github.com/"))
    {
        let parts: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
        if parts.len() != 2 { return None; }
        format!("{}/{}", parts[0], parts[1].trim_end_matches(".git"))
    } else {
        return None;
    };
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty()
        || p.starts_with('.') || p.contains("..")
        || !p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))) {
        return None;
    }
    Some(MyGoInstall {
        plugin_json_urls: ["main", "master"].iter()
            .map(|b| format!("https://raw.githubusercontent.com/{repo}/{b}/plugin.json"))
            .collect(),
        repo_url: format!("https://github.com/{repo}"),
        repo,
    })
}

/// MyGO plugin.json 清单字段（文件夹形态插件的元信息）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyGoPluginJson {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    /// 入口 JS/TS 文件，缺省 index.js（真实清单用 main 字段）
    #[serde(alias = "main")]
    pub entry: Option<String>,
    #[serde(default)]
    pub permissions: serde_json::Value,
    #[serde(default, rename = "minAppVersion")]
    pub min_app_version: Option<String>,
}

pub fn parse_mygo_plugin_json(text: &str) -> anyhow::Result<MyGoPluginJson> {
    Ok(serde_json::from_str(text)?)
}

/// 按代码特征识别插件生态。只看结构标记，不运行代码。
pub fn detect_plugin_format(code: &str) -> PluginFormat {
    let head: String = code.chars().take(200_000).collect();
    let has = |s: &str| head.contains(s);
    // 洛雪：事件总线 + 全局 lx 对象
    if (has("lx.on(") || has("globalThis.lx") || has("EVENT_NAMES"))
        && (has("inited") || has("musicUrl")) {
        return PluginFormat::Lx;
    }
    // Ceru v2/v3：definePlugin / exports.manifest / ctx.providers
    if has("definePlugin") || has("ctx.providers.register")
        || has("exports.manifest") || has("exports.activate")
        || (has("manifestVersion") && (has("provides") || has("contributes"))) {
        return PluginFormat::CeruV2Plus;
    }
    // Ceru v1：pluginInfo + sources + musicUrl 导出，宿主全局 cerumusic
    if has("musicUrl") && (has("pluginInfo") || has("cerumusic")) {
        return PluginFormat::CeruV1;
    }
    // Baka V2：首行标记，或 manifest{apiVersion:2,kind,capabilities}+handlers
    if head.starts_with("// @baka-provider")
        || (has("apiVersion") && has("capabilities") && has("handlers"))
        || has("bakamusic") || has("BakaMusic") {
        return PluginFormat::BakaV2;
    }
    // MyGO：ESM 导出函数（MusicFree/Ceru/Baka 交付形态都不用 ESM export；
    // host. 引用不是必需，纯本地插件可以不碰 host）
    if ["search", "stream", "lyrics", "home", "browse", "playlist", "suggest"]
        .iter().any(|name| {
            has(&format!("export function {name}"))
                || has(&format!("export async function {name}"))
                || has(&format!("export const {name}"))
        })
    {
        return PluginFormat::MyGo;
    }
    // MusicFree：CommonJS 导出 + platform/search/getMediaSource
    if has("module.exports") && (has("platform") || has("getMediaSource")) {
        return PluginFormat::MusicFree;
    }
    PluginFormat::Unknown
}

/// 把 Ceru v1 插件包装成 MusicFree 形态代码，复用现有加载器。
/// v1 只有取链（musicUrl(source, musicInfo, quality)）+ 可选歌词/封面，无搜索，
/// 包装后是仅取链源：platform 取 pluginInfo.name，getMediaSource 转调 musicUrl，
/// 音质名映射 low/standard/high/super -> 128k/320k/flac/flac24bit。
/// 宿主全局 cerumusic.request 用现有 axios 垫片顶上。
pub fn wrap_ceru_v1(code: &str) -> String {
    format!(r#"
// ---- 音核 Ceru v1 兼容包装（内核生成，非插件原代码）----
globalThis.cerumusic = globalThis.cerumusic || {{
  request: async (url, opts) => {{
    const axios = require("axios");
    const res = await axios({{ url, method: (opts && opts.method) || "GET",
      headers: (opts && opts.headers) || {{}}, data: opts && opts.body }});
    return res.data;
  }},
}};
const __ceruModule = {{ exports: {{}} }};
(function (module, exports) {{
{code}
}})(__ceruModule, __ceruModule.exports);
const __ceru = __ceruModule.exports || {{}};
const __info = __ceru.pluginInfo || {{}};
const __qualityMap = {{ low: "128k", standard: "320k", high: "flac", super: "flac24bit" }};
module.exports = {{
  platform: __info.name || "Ceru",
  author: __info.author,
  version: __info.version || "0.0.0",
  supportedSearchType: [],
  async getMediaSource(item, quality) {{
    const source = item.source || item.platform
      || Object.keys(__ceru.sources || {{}})[0];
    const q = __qualityMap[quality] || quality || "320k";
    const result = await __ceru.musicUrl(source, item, q);
    const url = typeof result === "string" ? result : result && result.url;
    if (!url) throw new Error("Ceru 插件 musicUrl 未返回地址");
    return {{ url }};
  }},
  async getLyric(item) {{
    if (!__ceru.getLyric) return null;
    const source = item.source || item.platform
      || Object.keys(__ceru.sources || {{}})[0];
    const result = await __ceru.getLyric(source, item);
    if (!result) return null;
    if (typeof result === "string") return {{ rawLrc: result }};
    return {{ rawLrc: result.lyric || result.rawLrc || "",
              translation: result.tlyric || result.translation }};
  }},
}};
"#)
}

/// 条目地址解析。Ceru 清单的 file 是相对 ceru-plugins/ 目录的文件名
/// （实测：清单在站点根，插件在 ceru-plugins/，v3 在 ceru-plugins/v3/），
/// 不是相对清单目录，单独处理。
fn resolve_item_url(base: &str, addr: &str, field: &str, format: ManifestFormat) -> String {
    if format == ManifestFormat::Ceru && field == "file"
        && !addr.starts_with("http") && !base.contains("ceru-plugins")
    {
        return resolve_relative(base, &format!("ceru-plugins/{addr}"));
    }
    resolve_relative(base, addr)
}

pub fn resolve_relative(base: &str, item_url: &str) -> String {
    if item_url.starts_with("http://") || item_url.starts_with("https://")
        || item_url.starts_with("file://") || item_url.starts_with('/')
    {
        return item_url.to_string();
    }
    match base.rfind('/') {
        Some(idx) => format!("{}/{}", &base[..idx], item_url),
        None => item_url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_musicfree_manifest() {
        let text = r#"{"desc":"常用","plugins":[
            {"name":"QQ音乐","url":"https://example.com/qq.js","version":"1.9.65"}]}"#;
        let m = parse_manifest(text, "https://example.com/sub/main.json").unwrap();
        assert_eq!(m.format, ManifestFormat::MusicFree);
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.items[0].url, "https://example.com/qq.js");
    }

    #[test]
    fn parse_baka_manifest() {
        let text = r#"{"plugins":[
            {"id":"org.example.qq","name":"QQ音乐","author":"x","version":"1.7.17",
             "url":"https://example.com/baka-plugins/qq.js"}]}"#;
        let m = parse_manifest(text, "https://example.com/baka-list-common.json").unwrap();
        assert_eq!(m.format, ManifestFormat::Baka);
        assert_eq!(m.items[0].id.as_deref(), Some("org.example.qq"));
    }

    #[test]
    fn parse_ceru_manifest_relative_file() {
        let text = r#"{"desc":"common","count":1,"plugins":[
            {"name":"B站","version":"1.0.6","file":"bilibili.ceru.js",
             "id":"ceru.bilibili","qualities":["64k","hires"],"topQuality":"hires"}]}"#;
        let m = parse_manifest(text, "https://example.com/ceru-sub-v2-common.json").unwrap();
        assert_eq!(m.format, ManifestFormat::Ceru);
        assert_eq!(m.items[0].url, "https://example.com/ceru-plugins/bilibili.ceru.js");
        assert_eq!(m.items[0].qualities, vec!["64k", "hires"]);
    }

    #[test]
    fn parse_generic_and_download_forms() {
        let text = r#"{"data":[{"name":"x","download":"https://example.com/p.js",
            "sha256":"abc"}]}"#;
        let m = parse_manifest(text, "https://example.com/list.json").unwrap();
        assert_eq!(m.format, ManifestFormat::Generic);
        assert_eq!(m.items[0].sha256.as_deref(), Some("abc"));
        let bare = r#"[{"name":"y","url":"rel.js"}]"#;
        let m = parse_manifest(bare, "file:///tmp/sub/list.json").unwrap();
        assert_eq!(m.items[0].url, "file:///tmp/sub/rel.js");
    }

    #[test]
    fn parse_mygo_protocol() {
        let m = parse_mygo_install("mygo-music://install-plugin?repo=hebijunge/mygo-music-plugin").unwrap();
        assert_eq!(m.repo, "hebijunge/mygo-music-plugin");
        assert!(m.plugin_json_urls[0].ends_with("/main/plugin.json"));
        assert!(parse_mygo_install("https://github.com/owner/repo").is_some());
        assert!(parse_mygo_install("https://example.com/x").is_none());
        assert!(parse_mygo_install("mygo-music://install-plugin?repo=../etc").is_none());
    }

    #[test]
    fn detect_plugin_formats() {
        assert_eq!(detect_plugin_format(
            "module.exports = { platform: 'X', async search(){} };"),
            PluginFormat::MusicFree);
        assert_eq!(detect_plugin_format(
            "const { EVENT_NAMES, on, send } = globalThis.lx; on(EVENT_NAMES.request, () => {}); send(EVENT_NAMES.inited, {});"),
            PluginFormat::Lx);
        assert_eq!(detect_plugin_format(
            "const pluginInfo = {name:'x'}; async function musicUrl(s,i,q){} module.exports = {pluginInfo, sources:{}, musicUrl};"),
            PluginFormat::CeruV1);
        assert_eq!(detect_plugin_format(
            "export default definePlugin({ manifest: { manifestVersion: 2, provides: {} } });"),
            PluginFormat::CeruV2Plus);
        assert_eq!(detect_plugin_format(
            "export function search({query}) { return host.storage.get('x'); }"),
            PluginFormat::MyGo);
        assert_eq!(detect_plugin_format("console.log(1)"), PluginFormat::Unknown);
    }

    /// 真实公开清单格式解析验证（只解析结构，不下载运行其中插件）。
    /// cargo test -- --ignored real_manifests
    #[test]
    #[ignore]
    fn real_manifests_parse() {
        for (url, expect) in [
            ("https://hebijunge.github.io/musicfree-plugins/sub/padao/main.json",
             ManifestFormat::MusicFree),
            ("https://hebijunge.github.io/musicfree-plugins/baka-list-common.json",
             ManifestFormat::Baka),
            ("https://hebijunge.github.io/musicfree-plugins/ceru-sub-v2-common.json",
             ManifestFormat::Ceru),
        ] {
            let mut builder = reqwest::blocking::Client::builder();
            if let Ok(path) = std::env::var("SSL_CERT_FILE") {
                if let Ok(pem) = std::fs::read(&path) {
                    for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                        builder = builder.add_root_certificate(cert);
                    }
                }
            }
            let text = builder.build().unwrap().get(url).send().unwrap().text().unwrap();
            let m = parse_manifest(&text, url).unwrap();
            println!("{} -> {:?} {} items, first: {:?} {}",
                url, m.format, m.items.len(), m.items[0].name, m.items[0].url);
            assert_eq!(m.format, expect, "{url}");
            assert!(!m.items.is_empty());
            assert!(m.items.iter().all(|i| i.url.starts_with("http")));
        }
    }
}
