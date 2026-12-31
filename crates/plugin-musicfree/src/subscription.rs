//! MusicFree 插件订阅导入与多订阅源管理。
//!
//! 订阅清单格式：JSON 顶层 `{plugins: [{name, url, version, ...}]}`，
//! 每项 url 是 .js 直链，其余字段仅展示。单插件更新走 srcUrl + version 比对。
//! 安装前一律无网络沙箱预检（precheck）取元数据，platform 缺失拒绝安装。
//!
//! 支持 http(s):// 与 file:// / 本地路径（本地清单方便离线包与测试）。

use crate::contracts::{wrap_baka_v2, wrap_ceru_v2plus, wrap_mygo};
use crate::manifest::{
    detect_plugin_format, parse_manifest as parse_any_manifest, parse_mygo_install,
    parse_mygo_plugin_json, wrap_ceru_v1, ManifestFormat, PluginFormat,
};

/// 按识别出的生态把插件代码包装成 MusicFree 形态（运行契约适配）。
/// MyGO 无 plugin.json 时 fetch 白名单为空（拒绝联网并明确报错）。
pub fn prepare_code(code: &str) -> anyhow::Result<(PluginFormat, String)> {
    prepare_code_with_manifest(code, None)
}

pub fn prepare_code_with_manifest(
    code: &str,
    mygo_manifest_json: Option<&str>,
) -> anyhow::Result<(PluginFormat, String)> {
    let format = detect_plugin_format(code);
    let wrapped = match format {
        PluginFormat::MusicFree | PluginFormat::Unknown => code.to_string(),
        PluginFormat::CeruV1 => wrap_ceru_v1(code),
        PluginFormat::CeruV2Plus => wrap_ceru_v2plus(code)?,
        PluginFormat::BakaV2 => wrap_baka_v2(code)?,
        PluginFormat::MyGo => wrap_mygo(code, mygo_manifest_json)?,
        PluginFormat::Lx => anyhow::bail!(
            "识别为{}：请用洛雪取链加载器（plugin-lx）导入，不走 MusicFree 通道",
            format.label()
        ),
    };
    Ok((format, wrapped))
}
pub use crate::manifest::{ManifestItem, ParsedManifest};
use crate::{MusicFreePlugin, PluginConfig, PluginMeta};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionSource {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPlugin {
    pub platform: String,
    pub version: String,
    pub author: Option<String>,
    pub src_url: Option<String>,
    /// 来自哪个订阅源（单插件直装为 None）
    pub subscription_url: Option<String>,
    /// 插件生态格式（旧存档无此字段时按 MusicFree）
    #[serde(default = "default_plugin_format")]
    pub format: PluginFormat,
    pub code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportOutcome {
    pub url: String,
    pub ok: bool,
    /// 识别出的插件格式（识别失败为 None）
    pub format: Option<PluginFormat>,
    pub platform: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub platform: String,
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub error: Option<String>,
}

fn default_plugin_format() -> PluginFormat { PluginFormat::MusicFree }

#[derive(Debug, Default, Serialize, Deserialize)]
struct Persisted {
    sources: Vec<SubscriptionSource>,
    installed: Vec<InstalledPlugin>,
}

pub struct SubscriptionManager {
    sources: Vec<SubscriptionSource>,
    installed: Vec<InstalledPlugin>,
    persist_path: Option<PathBuf>,
    client: reqwest::Client,
}

impl SubscriptionManager {
    pub fn new(persist_path: Option<PathBuf>) -> anyhow::Result<Self> {
        let mut builder = reqwest::Client::builder()
            .user_agent("music-core-subscription/0.1.0")
            .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            // Y-2：重定向逐跳查私网，公网跳内网同样拦截
            let u = attempt.url().clone();
            if music_core::url_host_blocked(u.host_str().unwrap_or(""),
                u.port().unwrap_or(if u.scheme() == "https" { 443 } else { 80 })) {
                attempt.error("private/loopback network blocked")
            } else if attempt.previous().len() >= 10 {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }));
        if let Ok(path) = std::env::var("SSL_CERT_FILE") {
            if let Ok(pem) = std::fs::read(&path) {
                for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }
        let persisted: Persisted = persist_path.as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok(Self {
            sources: persisted.sources,
            installed: persisted.installed,
            persist_path,
            client: builder.build()?,
        })
    }

    fn persist(&self) {
        if let Some(path) = &self.persist_path {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let data = Persisted {
                sources: self.sources.clone(),
                installed: self.installed.clone(),
            };
            let _ = std::fs::write(path, serde_json::to_string_pretty(&data).unwrap_or_default());
        }
    }

    pub fn sources(&self) -> &[SubscriptionSource] { &self.sources }
    pub fn installed(&self) -> &[InstalledPlugin] { &self.installed }

    pub fn add_source(&mut self, name: String, url: String) {
        if let Some(existing) = self.sources.iter_mut().find(|s| s.url == url) {
            existing.name = name;
        } else {
            self.sources.push(SubscriptionSource { name, url });
        }
        self.persist();
    }

    pub fn remove_source(&mut self, url: &str) -> bool {
        let before = self.sources.len();
        self.sources.retain(|s| s.url != url);
        self.persist();
        self.sources.len() != before
    }

    pub fn uninstall(&mut self, platform: &str) -> bool {
        let before = self.installed.len();
        self.installed.retain(|p| p.platform != platform);
        self.persist();
        self.installed.len() != before
    }

    async fn fetch_text(&self, url: &str) -> anyhow::Result<String> {
        if let Some(path) = url.strip_prefix("file://") {
            return Ok(std::fs::read_to_string(path)?);
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            // 裸本地路径（离线包）
            return Ok(std::fs::read_to_string(url)?);
        }
        // Y-2 私网拦截：订阅清单/插件直链不可指向宿主内网
        let parsed = reqwest::Url::parse(url)?;
        anyhow::ensure!(
            !music_core::url_host_blocked(
                parsed.host_str().unwrap_or(""),
                parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 })),
            "订阅地址指向私网/回环，已拦截（本地自托管请设 YINKERNEL_ALLOW_PRIVATE_NET=1）");
        Ok(self.client.get(url).send().await?.error_for_status()?.text().await?)
    }

    /// 解析任意生态订阅清单（MusicFree/Baka/Ceru/通用自动识别）。
    pub fn parse_manifest(text: &str, base_url: &str) -> anyhow::Result<ParsedManifest> {
        parse_any_manifest(text, base_url)
    }

    /// 预检 + 安装单个插件代码。同 platform 已装则替换（更新语义）。
    /// 先识别生态格式并按运行契约包装：MusicFree 直接装；Ceru v1 包装为仅取链源；
    /// Baka V2 / Ceru v2·v3 / MyGO 走 contracts 包装层；
    /// 洛雪脚本应走 plugin-lx 加载器；不支持的明确报错，不硬跑。
    pub fn install_code(&mut self, code: String, subscription_url: Option<String>)
        -> anyhow::Result<PluginMeta>
    {
        self.install_code_with_manifest(code, None, subscription_url)
    }

    /// 带 MyGO plugin.json 清单安装（fetch 白名单/名称/版本来自清单）。
    pub fn install_mygo_code(
        &mut self,
        code: String,
        plugin_json: &str,
        subscription_url: Option<String>,
    ) -> anyhow::Result<PluginMeta> {
        self.install_code_with_manifest(code, Some(plugin_json), subscription_url)
    }

    fn install_code_with_manifest(
        &mut self,
        code: String,
        mygo_manifest_json: Option<&str>,
        subscription_url: Option<String>,
    ) -> anyhow::Result<PluginMeta> {
        let (format, code) = prepare_code_with_manifest(&code, mygo_manifest_json)?;
        let meta = MusicFreePlugin::precheck(&code)?;
        let platform = meta.platform.clone().unwrap_or_default();
        self.installed.retain(|p| p.platform != platform);
        self.installed.push(InstalledPlugin {
            platform,
            version: meta.version.clone(),
            author: meta.author.clone(),
            src_url: meta.src_url.clone(),
            subscription_url,
            format,
            code,
        });
        self.persist();
        Ok(meta)
    }

    /// 从 URL 安装单个插件（.js 直链或本地文件）。
    pub async fn install_from_url(&mut self, url: &str) -> anyhow::Result<PluginMeta> {
        let code = self.fetch_text(url).await?;
        self.install_code(code, None)
    }

    /// 导入一个订阅：识别生态 -> 拉清单 -> 逐个下载 -> 预检 -> 安装。
    /// 支持 MusicFree/Baka/Ceru/通用清单与 MyGO 安装协议链接。
    /// 单个插件失败不拖垮整体，结果逐条报告（含识别出的格式）。订阅源自动登记。
    pub async fn import_subscription(&mut self, name: &str, url: &str)
        -> anyhow::Result<Vec<ImportOutcome>>
    {
        // MyGO 协议：解析仓库 -> 拉 plugin.json 元信息 -> 入口文件尝试安装
        if let Some(mygo) = parse_mygo_install(url) {
            self.add_source(name.to_string(), url.to_string());
            let mut last_err = String::new();
            for json_url in &mygo.plugin_json_urls {
                match self.fetch_text(json_url).await {
                    Ok(json_text) => {
                        let meta = match parse_mygo_plugin_json(&json_text) {
                            Ok(m) => m,
                            Err(e) => {
                                last_err = format!("plugin.json 解析失败: {e:#}");
                                continue;
                            }
                        };
                        let entry = meta.entry.as_deref().unwrap_or("index.js");
                        let entry_url = resolve_relative(json_url, entry);
                        if entry.ends_with(".ts") {
                            return Ok(vec![ImportOutcome {
                                url: entry_url, ok: false,
                                format: Some(PluginFormat::MyGo),
                                platform: meta.name.clone(),
                                version: meta.version.clone(),
                                error: Some("MyGO 入口为 TypeScript，音核未内置 TS 转译，请发布 JS 入口".into()),
                            }]);
                        }
                        let outcome = match self.fetch_text(&entry_url).await {
                            Ok(code) => {
                                let format = detect_plugin_format(&code);
                                match self.install_mygo_code(code, &json_text, Some(url.to_string())) {
                                    Ok(m) => ImportOutcome {
                                        url: entry_url, ok: true, format: Some(format),
                                        platform: m.platform,
                                        version: Some(m.version), error: None,
                                    },
                                    Err(e) => ImportOutcome {
                                        url: entry_url, ok: false, format: Some(format),
                                        platform: meta.name.clone(),
                                        version: meta.version.clone(),
                                        error: Some(format!("{e:#}")),
                                    },
                                }
                            }
                            Err(e) => ImportOutcome {
                                url: entry_url, ok: false,
                                format: Some(PluginFormat::MyGo),
                                platform: meta.name.clone(),
                                version: meta.version.clone(),
                                error: Some(format!("拉取入口失败: {e:#}")),
                            },
                        };
                        return Ok(vec![outcome]);
                    }
                    Err(e) => last_err = format!("{e:#}"),
                }
            }
            anyhow::bail!("MyGO 仓库 {} 的 plugin.json 拉取失败: {last_err}", mygo.repo);
        }

        let text = self.fetch_text(url).await?;
        let parsed = Self::parse_manifest(&text, url)?;
        self.add_source(name.to_string(), url.to_string());
        let mut outcomes = Vec::new();
        for item in parsed.items {
            let plugin_url = item.url.clone();
            let outcome = match self.fetch_text(&plugin_url).await {
                Ok(code) => {
                    let format = detect_plugin_format(&code);
                    match self.install_code(code, Some(url.to_string())) {
                        Ok(meta) => ImportOutcome {
                            url: plugin_url, ok: true, format: Some(format),
                            platform: meta.platform, version: Some(meta.version),
                            error: None,
                        },
                        Err(e) => ImportOutcome {
                            url: plugin_url, ok: false, format: Some(format),
                            platform: None, version: None,
                            error: Some(format!("{e:#}")),
                        },
                    }
                }
                Err(e) => ImportOutcome {
                    url: plugin_url, ok: false, format: None, platform: None,
                    version: None, error: Some(format!("{e:#}")),
                },
            };
            outcomes.push(outcome);
        }
        Ok(outcomes)
    }

    /// 只解析清单不安装：给前端预览订阅内容与生态格式用。
    pub async fn preview_subscription(&self, url: &str)
        -> anyhow::Result<ParsedManifest>
    {
        if let Some(mygo) = parse_mygo_install(url) {
            return Ok(ParsedManifest {
                format: ManifestFormat::MyGo,
                description: Some(format!("MyGO 插件仓库 {}", mygo.repo)),
                items: vec![ManifestItem {
                    name: Some(mygo.repo.clone()),
                    url: mygo.plugin_json_urls[0].clone(),
                    version: None, author: None, description: None,
                    id: Some(mygo.repo), qualities: vec![], sha256: None,
                    format: ManifestFormat::MyGo, manifest_version: None,
                }],
            });
        }
        let text = self.fetch_text(url).await?;
        Self::parse_manifest(&text, url)
    }

    /// 同步所有订阅源（重新导入，版本更新的会被替换）。
    pub async fn sync_all(&mut self) -> Vec<(String, anyhow::Result<Vec<ImportOutcome>>)> {
        let sources = self.sources.clone();
        let mut out = Vec::new();
        for src in sources {
            let result = self.import_subscription(&src.name, &src.url).await;
            out.push((src.url, result));
        }
        out
    }

    /// 单插件更新检查：按 srcUrl 拉新版代码，预检比 version。
    /// 返回每个已装插件的更新信息；无 srcUrl 的跳过。
    pub async fn check_updates(&self) -> Vec<UpdateInfo> {
        let mut out = Vec::new();
        for plugin in &self.installed {
            let Some(src_url) = &plugin.src_url else { continue };
            let info = match self.fetch_text(src_url).await {
                Ok(code) => match prepare_code(&code)
                    .and_then(|(_, wrapped)| MusicFreePlugin::precheck(&wrapped)) {
                    Ok(meta) => UpdateInfo {
                        platform: plugin.platform.clone(),
                        current_version: plugin.version.clone(),
                        latest_version: meta.version.clone(),
                        has_update: version_gt(&meta.version, &plugin.version),
                        error: None,
                    },
                    Err(e) => UpdateInfo {
                        platform: plugin.platform.clone(),
                        current_version: plugin.version.clone(),
                        latest_version: plugin.version.clone(),
                        has_update: false,
                        error: Some(format!("预检失败: {e:#}")),
                    },
                },
                Err(e) => UpdateInfo {
                    platform: plugin.platform.clone(),
                    current_version: plugin.version.clone(),
                    latest_version: plugin.version.clone(),
                    has_update: false,
                    error: Some(format!("拉取失败: {e:#}")),
                },
            };
            out.push(info);
        }
        out
    }

    /// 应用单插件更新（按 srcUrl 拉取并替换）。无更新返回 false。
    pub async fn apply_update(&mut self, platform: &str) -> anyhow::Result<bool> {
        let Some(plugin) = self.installed.iter().find(|p| p.platform == platform).cloned()
        else {
            anyhow::bail!("未安装插件: {platform}");
        };
        let Some(src_url) = plugin.src_url.clone() else {
            anyhow::bail!("插件 {platform} 没有 srcUrl，无法自动更新");
        };
        let code = self.fetch_text(&src_url).await?;
        let (_, wrapped) = prepare_code(&code)?;
        let meta = MusicFreePlugin::precheck(&wrapped)?;
        if !version_gt(&meta.version, &plugin.version) {
            return Ok(false);
        }
        self.install_code(code, plugin.subscription_url)?;
        Ok(true)
    }

    /// 把已装插件实例化为可用的 Source。
    pub fn load_installed(&self, platform: &str) -> anyhow::Result<MusicFreePlugin> {
        let plugin = self.installed.iter().find(|p| p.platform == platform)
            .ok_or_else(|| anyhow::anyhow!("未安装插件: {platform}"))?;
        MusicFreePlugin::from_code(
            plugin.platform.clone(), plugin.code.clone(), PluginConfig::new())
    }
}

fn resolve_relative(base: &str, item_url: &str) -> String {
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

/// semver 宽松比较：按 . 分段比数字，非数字段按字符串比。
pub fn version_gt(a: &str, b: &str) -> bool {
    let pa: Vec<&str> = a.trim_start_matches('v').split('.').collect();
    let pb: Vec<&str> = b.trim_start_matches('v').split('.').collect();
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or("0");
        let y = pb.get(i).copied().unwrap_or("0");
        match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(xn), Ok(yn)) if xn != yn => return xn > yn,
            (Ok(_), Ok(_)) => continue,
            _ if x != y => return x > y,
            _ => continue,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_core::Source;

    fn write(dir: &std::path::Path, name: &str, content: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        format!("file://{}", path.display())
    }

    #[test]
    fn version_compare() {
        assert!(version_gt("1.2.0", "1.1.9"));
        assert!(version_gt("v2.0.0", "1.9.9"));
        assert!(!version_gt("1.0.0", "1.0.0"));
        assert!(!version_gt("0.9.0", "1.0.0"));
    }

    #[tokio::test]
    async fn local_subscription_import_precheck_and_update() {
        let dir = std::env::temp_dir().join(format!("mf-sub-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 自写插件：search 真实执行（计算返回），srcUrl 指向本地 v2 文件
        let v2_path = dir.join("demo-plugin-v2.js");
        let v2_url = format!("file://{}", v2_path.display());
        write(&dir, "demo-plugin-v2.js", &format!(r#"
            module.exports = {{
              platform: "DemoSub", author: "tester", version: "2.0.0",
              srcUrl: "{v2_url}",
              async search(query) {{
                return {{ isEnd: true, data: [{{ id: "v2", title: "V2 " + query, artist: "Demo" }}] }};
              }},
              async getMediaSource(item) {{ return {{ url: "https://example.com/v2.mp3" }}; }}
            }};
        "#));
        let v1_code = format!(r#"
            module.exports = {{
              platform: "DemoSub", author: "tester", version: "1.0.0",
              srcUrl: "{v2_url}",
              async search(query) {{
                return {{ isEnd: true, data: [{{ id: "v1", title: "V1 " + query, artist: "Demo" }}] }};
              }},
              async getMediaSource(item) {{ return {{ url: "https://example.com/v1.mp3" }}; }}
            }};
        "#);
        write(&dir, "demo-plugin.js", &v1_code);
        // 坏插件：无 platform，预检应拒绝；顶层试图联网也应被无网络沙箱挡住
        write(&dir, "bad-plugin.js", r#"
            const axios = require("axios");
            axios.get("https://example.com/should-not-run").catch(() => {});
            module.exports = { version: "9.9.9", async search() { return { isEnd: true, data: [] }; } };
        "#);
        let manifest_url = write(&dir, "plugins.json", &serde_json::json!({
            "name": "本地测试订阅",
            "plugins": [
                { "name": "DemoSub", "url": "demo-plugin.js", "version": "1.0.0" },
                { "name": "Bad", "url": "bad-plugin.js", "version": "9.9.9" }
            ]
        }).to_string());

        let persist = dir.join("state.json");
        let mut mgr = SubscriptionManager::new(Some(persist.clone())).unwrap();
        let outcomes = mgr.import_subscription("本地测试订阅", &manifest_url).await.unwrap();
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes[0].ok, "{:?}", outcomes[0].error);
        assert_eq!(outcomes[0].platform.as_deref(), Some("DemoSub"));
        assert!(!outcomes[1].ok);
        assert!(outcomes[1].error.as_deref().unwrap().contains("platform"));
        assert_eq!(mgr.sources().len(), 1);
        assert_eq!(mgr.installed().len(), 1);

        // 已装插件真实可用
        let plugin = mgr.load_installed("DemoSub").unwrap();
        let songs = plugin.search("hello", 10).await.unwrap();
        assert_eq!(songs[0].title, "V1 hello");

        // 更新检查 + 应用（srcUrl 指向 v2）
        let updates = mgr.check_updates().await;
        assert_eq!(updates.len(), 1);
        assert!(updates[0].has_update, "{updates:?}");
        assert_eq!(updates[0].latest_version, "2.0.0");
        assert!(mgr.apply_update("DemoSub").await.unwrap());
        let plugin = mgr.load_installed("DemoSub").unwrap();
        let songs = plugin.search("hello", 10).await.unwrap();
        assert_eq!(songs[0].title, "V2 hello");
        // 再更新一次：无新版
        assert!(!mgr.apply_update("DemoSub").await.unwrap());

        // 持久化：重开管理器状态还在；多订阅源管理
        let mut mgr2 = SubscriptionManager::new(Some(persist)).unwrap();
        assert_eq!(mgr2.installed().len(), 1);
        assert_eq!(mgr2.installed()[0].version, "2.0.0");
        mgr2.add_source("另一个订阅".into(), "file:///nonexistent.json".into());
        assert_eq!(mgr2.sources().len(), 2);
        assert!(mgr2.remove_source("file:///nonexistent.json"));
        assert!(mgr2.uninstall("DemoSub"));
        assert!(mgr2.installed().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
    #[tokio::test]
    async fn ceru_v1_plugin_wrapped_and_playable() {
        // 自写 Ceru v1 格式插件（合法演示源，不联网计算取链）
        let code = r#"
            const pluginInfo = { name: "CeruDemo", author: "tester", version: "1.0.0" };
            const sources = { kw: { name: "酷我", qualitys: ["128k", "320k", "flac"] } };
            async function musicUrl(source, musicInfo, quality) {
              return "https://example.com/" + source + "/" + musicInfo.id + "-" + quality + ".mp3";
            }
            async function getLyric(source, musicInfo) {
              return { lyric: "[00:01.00]hello ceru" };
            }
            module.exports = { pluginInfo, sources, musicUrl, getLyric };
        "#.to_string();
        let mut mgr = SubscriptionManager::new(None).unwrap();
        let meta = mgr.install_code(code, None).unwrap();
        assert_eq!(meta.platform.as_deref(), Some("CeruDemo"));
        assert_eq!(mgr.installed()[0].format, PluginFormat::CeruV1);
        let plugin = mgr.load_installed("CeruDemo").unwrap();
        let song = music_core::Song {
            id: "42".into(), source: "kw".into(), title: "t".into(),
            artist: "a".into(), album: None, duration_secs: None,
            cover_url: None, extra: serde_json::json!({"id": "42", "source": "kw"}),
        };
        let url = plugin.play_url(&song).await.unwrap();
        assert_eq!(url, "https://example.com/kw/42-320k.mp3");
        let lyric = plugin.lyric(&song).await.unwrap().unwrap();
        assert_eq!(lyric.lines[0].text, "hello ceru");
    }

    #[test]
    fn unsupported_formats_rejected_with_label() {
        let mut mgr = SubscriptionManager::new(None).unwrap();
        // Ceru definePlugin 但无静态 manifest：明确报缺 manifest，不硬跑
        let err = mgr.install_code(
            "export default definePlugin((ctx) => { ctx.providers.register('x', {}); });".into(),
            None).unwrap_err();
        assert!(format!("{err:#}").contains("manifest"), "{err:#}");
        let err = mgr.install_code(
            "const { EVENT_NAMES, on, send } = globalThis.lx; on(EVENT_NAMES.request, () => {}); send(EVENT_NAMES.inited, {});".into(),
            None).unwrap_err();
        assert!(format!("{err:#}").contains("洛雪"), "{err:#}");
    }
}
