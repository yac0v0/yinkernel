//! 歌单导入：各平台公开歌单链接/ID 解析 + 公开元数据抓取。
//!
//! 只查歌单名/封面/简介/创建者与曲目列表（曲目带平台 ID 与洛雪
//! musicInfo，供用户导入的插件/脚本取链），**不取播放地址、不绕登录
//! 与付费墙**。私有/下架歌单接口会报错或返回空，这里明示原因。
//!
//! 2026-12-27 实测（见 docs/reports/PLAYLIST-IMPORT-REPORT.md）：
//! wy/tx/kg/kw 公开接口真实可用；mg 当时试的 resourceinfo /
//! musicListContent 返回空 success / 路由不支持。
//! 2026-12-29 补测（见 docs/reports/MIGU-PLAYLIST-REPORT.md）：mg 改走
//! v5 网页版同款 resource/playlist 接口后真实可用（匿名，曲目分页
//! 每页封顶 50 首）；不存在/私有/下架返回空曲目，明确报错。

use crate::{parse_kg, parse_kw, parse_mg, parse_tx, parse_wy, platform_label, s,
            strip_tags, PlatformSearchSource, UA};
use music_core::{Playlist, Song};
use serde_json::{json, Value};
use std::time::Duration;

/// 单次导入曲目上限（超出截断并在简介里注明总数）。
pub const MAX_PLAYLIST_TRACKS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistLink {
    /// 已解析出平台与歌单 ID，可直接抓取。
    Ref { platform: &'static str, id: String },
    /// 短链/分享跳转链接，需要先跟随重定向再解析。
    Resolve { platform: Option<&'static str>, url: String },
}

fn platform_from_host(host: &str) -> Option<&'static str> {
    let host = host.to_lowercase();
    let ends = |suffix: &str| host == suffix || host.ends_with(&format!(".{suffix}"));
    if ends("music.163.com") || host == "163cn.tv" {
        Some("wy")
    } else if ends("y.qq.com") {
        Some("tx")
    } else if ends("kugou.com") {
        Some("kg")
    } else if ends("kuwo.cn") {
        Some("kw")
    } else if ends("migu.cn") {
        Some("mg")
    } else {
        None
    }
}

fn is_short_host(host: &str) -> bool {
    matches!(host.to_lowercase().as_str(),
        "163cn.tv" | "c6.y.qq.com" | "t1.kugou.com" | "c.migu.cn" | "u.y.qq.com")
}

/// 从分享文本里抠出第一个 URL（分享文案常是「歌单名 https://… 来自@平台」）。
fn extract_url(input: &str) -> Option<String> {
    let start = input.find("http://").or_else(|| input.find("https://"))?;
    let rest = &input[start..];
    let end = rest.find(|c: char| {
        c.is_whitespace() || matches!(c, '）' | ')' | '】' | ']' | '"' | '\'' | '「' | '」' | '，' | '。')
    }).unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches(['.', ',', ';']).to_string())
}

fn query_param(url: &reqwest::Url, keys: &[&str]) -> Option<String> {
    // 普通 query 与 hash 路由 query（music.163.com/#/playlist?id=）都查
    for (k, v) in url.query_pairs() {
        if keys.contains(&k.as_ref()) && !v.is_empty() {
            return Some(v.into_owned());
        }
    }
    if let Some(fragment) = url.fragment() {
        if let Some((_, q)) = fragment.split_once('?') {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if keys.contains(&k) && !v.is_empty() {
                        return Some(urlencoding::decode(v)
                            .map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string()));
                    }
                }
            }
        }
    }
    None
}

fn valid_id(platform: &str, id: &str) -> bool {
    if platform == "kg" && id.starts_with("gcid_") {
        return id.len() > 5 && id[5..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    }
    !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
}

/// 从已识别平台的 URL 里提取歌单 ID。
fn id_from_url(platform: &str, url: &reqwest::Url) -> Option<String> {
    let path = url.path().to_lowercase();
    let segments: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    let seg_after = |marker: &str| -> Option<String> {
        segments.windows(2).find(|w| w[0].eq_ignore_ascii_case(marker))
            .map(|w| w[1].trim_end_matches(".html").to_string())
    };
    let candidate = match platform {
        "wy" => query_param(url, &["id"]).or_else(|| seg_after("playlist")),
        "tx" => query_param(url, &["disstid", "dissid", "id"])
            .or_else(|| seg_after("playlist"))
            .or_else(|| seg_after("taoge")),
        "kg" => query_param(url, &["specialid", "id"])
            .or_else(|| seg_after("single"))
            .or_else(|| seg_after("list"))
            .or_else(|| segments.iter()
                .find(|s| s.to_lowercase().starts_with("gcid_"))
                .map(|s| s.trim_end_matches(".html").to_string())),
        "kw" => query_param(url, &["pid", "id"]).or_else(|| seg_after("playlist_detail")),
        // v5 分享链是 hash 路由 #/playlist?playlistId=&playlistType=，
        // query_param 已覆盖 fragment；songListId 是旧 H5 分享参数。
        "mg" => query_param(url, &["playlistId", "musicListId", "songListId", "id"])
            .or_else(|| seg_after("playlist")),
        _ => None,
    };
    let _ = path;
    candidate.filter(|id| valid_id(platform, id))
}

fn looks_like_non_playlist(url: &reqwest::Url) -> Option<&'static str> {
    // 按路径段精确匹配，避免酷狗 /songlist/ 被误判成单曲
    let fragment_path = url.fragment().unwrap_or("")
        .split('?').next().unwrap_or("").to_string();
    let segments: Vec<String> = url.path().split('/')
        .chain(fragment_path.split('/'))
        .map(|s| s.to_lowercase()).collect();
    for (marker, label) in [("song", "单曲"), ("album", "专辑"), ("artist", "歌手")] {
        if segments.iter().any(|s| s == marker) {
            return Some(label);
        }
    }
    None
}

/// 解析用户粘贴的歌单链接/分享文本/纯 ID。
///
/// - 分享链接与带域名的链接：按域名识别平台，再从路径/query 取 ID；
/// - 短链（163cn.tv、c6.y.qq.com、t1.kugou.com 等）：返回 Resolve，
///   由调用方跟随重定向后重新解析；
/// - 纯 ID：必须带 platform_hint，或写成 `wy:123456` / `网易云 123456`；
/// - 识别不了时 Err 并说明支持的形态，宿主可再交给插件 importPlaylist 试。
pub fn parse_playlist_link(
    input: &str,
    platform_hint: Option<&str>,
) -> anyhow::Result<PlaylistLink> {
    let input = input.trim();
    if input.is_empty() {
        anyhow::bail!("歌单链接/ID 为空");
    }
    if let Some(hint) = platform_hint {
        anyhow::ensure!(platform_label(hint).is_some(),
            "未知平台 {hint}（支持 wy/tx/kg/kw/mg）");
    }

    // 前缀形态：wy:123 / 网易云 123456
    for (code, label) in crate::PLATFORMS {
        for prefix in [code, label, label.trim_end_matches('云')] {
            if let Some(rest) = input.strip_prefix(prefix) {
                let rest = rest.trim_start_matches([':', '：', ' ', '\t']);
                if rest != input && valid_id(code, rest) {
                    return Ok(PlaylistLink::Ref { platform: code, id: rest.to_string() });
                }
            }
        }
    }

    // 纯 ID
    let bare = input.trim();
    if bare.chars().all(|c| c.is_ascii_digit()) && !bare.is_empty()
        || bare.starts_with("gcid_")
    {
        return match platform_hint {
            Some(hint) if valid_id(hint, bare) => Ok(PlaylistLink::Ref {
                platform: crate::PLATFORMS.iter().find(|(c, _)| *c == hint).unwrap().0,
                id: bare.to_string(),
            }),
            Some(hint) => anyhow::bail!(
                "{bare} 不是合法的{}歌单 ID", platform_label(hint).unwrap()),
            None => anyhow::bail!(
                "纯 ID {bare} 无法判断平台，请指定平台（wy 网易云/tx QQ音乐/kg 酷狗/kw 酷我/mg 咪咕），或粘贴完整分享链接"),
        };
    }

    // URL（分享文本里抠，或无 scheme 的域名链接补 scheme）
    let url_text = extract_url(input).or_else(|| {
        let first = input.split_whitespace().next().unwrap_or("");
        if first.contains('.') && first.contains('/') {
            Some(format!("https://{first}"))
        } else {
            None
        }
    });
    let Some(url_text) = url_text else {
        anyhow::bail!("无法识别的歌单输入「{}」：请粘贴网易云/QQ音乐/酷狗/酷我/咪咕的歌单分享链接，或纯 ID 并指定平台",
            input.chars().take(60).collect::<String>());
    };
    let url = reqwest::Url::parse(&url_text)
        .map_err(|e| anyhow::anyhow!("链接解析失败 {url_text}: {e}"))?;
    let host = url.host_str().unwrap_or("").to_string();
    let Some(platform) = platform_from_host(&host) else {
        anyhow::bail!("链接域名 {host} 不是已知音乐平台（网易云/QQ音乐/酷狗/酷我/咪咕），无法按平台歌单导入");
    };
    if let Some(kind) = looks_like_non_playlist(&url) {
        anyhow::bail!("这是{}的{}链接，不是歌单链接", platform_label(platform).unwrap(), kind);
    }
    if let Some(id) = id_from_url(platform, &url) {
        return Ok(PlaylistLink::Ref { platform, id });
    }
    // 短链或需要跳转才露出 ID 的分享链接
    let _ = is_short_host(&host);
    Ok(PlaylistLink::Resolve { platform: Some(platform), url: url_text })
}

/// 跟随短链/分享链接重定向（最多 5 跳，只允许已知平台域名），
/// 落地后再解析歌单 ID。
pub async fn resolve_playlist_link(url: &str) -> anyhow::Result<PlaylistLink> {
    let mut builder = reqwest::Client::builder()
        .user_agent(UA)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15));
    if let Ok(path) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&path) {
            for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
                builder = builder.add_root_certificate(cert);
            }
        }
    }
    let client = builder.build()?;
    let mut current = url.to_string();
    for _ in 0..5 {
        let parsed = reqwest::Url::parse(&current)
            .map_err(|e| anyhow::anyhow!("链接解析失败 {current}: {e}"))?;
        let host = parsed.host_str().unwrap_or("").to_string();
        anyhow::ensure!(platform_from_host(&host).is_some(),
            "短链跳转到未知域名 {host}，已停止跟随（只跟随已知音乐平台域名）");
        if let Ok(PlaylistLink::Ref { .. }) = parse_playlist_link(&current, None) {
            return parse_playlist_link(&current, None);
        }
        let resp = client.get(&current).send().await
            .map_err(|e| anyhow::anyhow!("短链请求失败 {current}: {e}"))?;
        let status = resp.status();
        if status.is_redirection() {
            let location = resp.headers().get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| anyhow::anyhow!("短链 {current} 返回 {status} 但没有 Location"))?;
            current = parsed.join(location)
                .map(|u| u.to_string()).unwrap_or_else(|_| location.to_string());
            continue;
        }
        anyhow::bail!(
            "短链落地页 {} 没有解析出歌单 ID（HTTP {}；可能是单曲/专辑分享，或链接已失效）",
            current.chars().take(120).collect::<String>(), status.as_u16());
    }
    anyhow::bail!("短链重定向超过 5 跳仍未落地: {url}")
}

fn finish_playlist(mut playlist: Playlist, total: usize) -> Playlist {
    if total > playlist.songs.len() {
        let note = format!("（共 {total} 首，本次导入 {} 首）", playlist.songs.len());
        playlist.description = Some(match playlist.description.take() {
            Some(d) if !d.is_empty() => format!("{d}\n{note}"),
            _ => note,
        });
    }
    playlist
}

impl PlatformSearchSource {
    /// 按平台歌单 ID 抓公开元数据（歌单名/封面/曲目+musicInfo，不取播放地址）。
    pub async fn fetch_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        match self.platform {
            "wy" => self.fetch_wy_playlist(id).await,
            "tx" => self.fetch_tx_playlist(id).await,
            "kg" => self.fetch_kg_playlist(id).await,
            "kw" => self.fetch_kw_playlist(id).await,
            "mg" => self.fetch_mg_playlist(id).await,
            _ => unreachable!(),
        }
    }

    async fn fetch_wy_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        let v = self.get_json(
            &format!("https://music.163.com/api/v6/playlist/detail?id={id}"),
            Some("https://music.163.com/")).await?;
        let code = v["code"].as_i64().unwrap_or(0);
        if code != 200 || !v["playlist"].is_object() {
            anyhow::bail!("网易云歌单 {id} 导入失败：接口 code={code} {}（歌单不存在、私有或已下架时会出现）",
                s(&v["message"]));
        }
        let detail = &v["playlist"];
        let track_ids: Vec<i64> = detail["trackIds"].as_array()
            .map(|a| a.iter().filter_map(|t| t["id"].as_i64()).collect())
            .unwrap_or_default();
        let total = detail["trackCount"].as_u64()
            .map(|n| n as usize).unwrap_or(track_ids.len());
        // detail.tracks 只带前 10 首；trackIds 齐全时按 ID 批量补齐元数据
        let wanted: Vec<i64> = track_ids.iter().take(MAX_PLAYLIST_TRACKS).cloned().collect();
        let mut songs: Vec<Song> = Vec::new();
        if wanted.is_empty() {
            songs = parse_wy(&json!({"result": {"songs": detail["tracks"].clone()}}));
        } else {
            let mut by_id: std::collections::HashMap<String, Song> = Default::default();
            for chunk in wanted.chunks(200) {
                let ids = serde_json::to_string(chunk)?;
                let v = self.get_json(
                    &format!("https://music.163.com/api/song/detail?ids={}",
                        urlencoding::encode(&ids)),
                    Some("https://music.163.com/")).await?;
                for song in parse_wy(&json!({"result": {"songs": v["songs"].clone()}})) {
                    by_id.insert(song.id.clone(), song);
                }
            }
            // 按歌单顺序排（song/detail 返回顺序不保证）；下架曲目缺失则跳过
            for tid in &wanted {
                if let Some(song) = by_id.remove(&tid.to_string()) {
                    songs.push(song);
                }
            }
        }
        if songs.is_empty() {
            anyhow::bail!("网易云歌单 {id} 没有可导入的曲目（空歌单或曲目全部下架）");
        }
        Ok(finish_playlist(Playlist {
            id: id.to_string(), source: "wy".into(),
            title: strip_tags(&s(&detail["name"])),
            cover_url: { let c = s(&detail["coverImgUrl"]); if c.is_empty() { None } else { Some(c) } },
            description: { let d = s(&detail["description"]); if d.is_empty() { None } else { Some(d) } },
            creator: { let c = s(&detail["creator"]["nickname"]); if c.is_empty() { None } else { Some(c) } },
            songs,
        }, total))
    }

    async fn fetch_tx_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        let mut all_items: Vec<Value> = Vec::new();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let mut cd: Option<Value> = None;
        loop {
            let begin = all_items.len();
            let url = format!(
                "https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg\
                 ?type=1&json=1&utf8=1&onlysong=0&disstid={id}&song_begin={begin}\
                 &format=json&g_tk=5381&loginUin=0&hostUin=0&inCharset=utf8\
                 &outCharset=utf-8&notice=0&platform=yqq.json&needNewCode=0");
            let v = self.get_json(&url, Some("https://y.qq.com/")).await?;
            let code = v["code"].as_i64().unwrap_or(-1);
            let Some(first) = v["cdlist"].as_array().and_then(|a| a.first()).cloned() else {
                anyhow::bail!("QQ音乐歌单 {id} 导入失败：接口 code={code} 且无 cdlist（歌单不存在、私有或已下架时会出现）");
            };
            if code != 0 {
                anyhow::bail!("QQ音乐歌单 {id} 导入失败：接口 code={code}（歌单不存在、私有或已下架时会出现）");
            }
            let total = first["songnum"].as_u64().unwrap_or(0) as usize;
            let page = first["songlist"].as_array().cloned().unwrap_or_default();
            let mut added = 0;
            for item in page {
                let mid = s(&item["songmid"]);
                if !mid.is_empty() && seen.insert(mid) {
                    all_items.push(item);
                    added += 1;
                }
            }
            cd = Some(first);
            if added == 0 || all_items.len() >= total.min(MAX_PLAYLIST_TRACKS)
                || all_items.len() >= MAX_PLAYLIST_TRACKS {
                break;
            }
        }
        let cd = cd.unwrap();
        let total = cd["songnum"].as_u64().unwrap_or(all_items.len() as u64) as usize;
        let songs = parse_tx_playlist_songs(&all_items);
        if songs.is_empty() {
            anyhow::bail!("QQ音乐歌单 {id} 没有可导入的曲目（空歌单或曲目全部下架）");
        }
        Ok(finish_playlist(Playlist {
            id: id.to_string(), source: "tx".into(),
            title: strip_tags(&s(&cd["dissname"])),
            cover_url: { let c = s(&cd["logo"]); if c.is_empty() { None } else { Some(c) } },
            description: { let d = s(&cd["desc"]); if d.is_empty() { None } else { Some(d) } },
            creator: { let c = s(&cd["nickname"]); if c.is_empty() { None } else { Some(c) } },
            songs,
        }, total))
    }

    async fn fetch_kg_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        if id.starts_with("gcid_") {
            anyhow::bail!("酷狗新版 gcid 歌单链接（{id}）暂不支持导入：请改用酷狗分享的 special/single 链接或数字歌单 ID");
        }
        let info = self.get_json(
            &format!("http://mobilecdn.kugou.com/api/v3/special/info?specialid={id}&format=json"),
            None).await?;
        if info["status"].as_i64() != Some(1) || !info["data"].is_object() {
            anyhow::bail!("酷狗歌单 {id} 导入失败：info 接口 status={}（歌单不存在、私有或已下架时会出现）",
                s(&info["status"]));
        }
        let data = &info["data"];
        let total = data["songcount"].as_u64().unwrap_or(0) as usize;
        let mut items: Vec<Value> = Vec::new();
        let mut page = 1;
        loop {
            let v = self.get_json(
                &format!("http://mobilecdn.kugou.com/api/v3/special/song\
                          ?specialid={id}&page={page}&pagesize=300&format=json"),
                None).await?;
            if v["status"].as_i64() != Some(1) {
                anyhow::bail!("酷狗歌单 {id} 曲目接口 status={}，导入失败", s(&v["status"]));
            }
            let list = v["data"]["info"].as_array().cloned().unwrap_or_default();
            let got = list.len();
            items.extend(list);
            if got == 0 || items.len() >= total.min(MAX_PLAYLIST_TRACKS)
                || items.len() >= MAX_PLAYLIST_TRACKS {
                break;
            }
            page += 1;
        }
        items.truncate(MAX_PLAYLIST_TRACKS);
        let songs = parse_kg_playlist_songs(&items);
        if songs.is_empty() {
            anyhow::bail!("酷狗歌单 {id} 没有可导入的曲目（空歌单或曲目全部下架）");
        }
        Ok(finish_playlist(Playlist {
            id: id.to_string(), source: "kg".into(),
            title: strip_tags(&s(&data["specialname"])),
            cover_url: {
                let c = s(&data["imgurl"]).replace("{size}", "400");
                if c.is_empty() { None } else { Some(c) }
            },
            description: { let d = s(&data["intro"]); if d.is_empty() { None } else { Some(d) } },
            creator: { let c = s(&data["nickname"]); if c.is_empty() { None } else { Some(c) } },
            songs,
        }, total))
    }

    async fn fetch_kw_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        let mut items: Vec<Value> = Vec::new();
        let mut head: Option<Value> = None;
        let mut pn = 0;
        loop {
            let v = self.get_json(
                &format!("http://nplserver.kuwo.cn/pl.svc?op=getlistinfo&pid={id}\
                          &pn={pn}&rn=300&encode=utf8&keyset=pl2012&identity=kuwo\
                          &pcmp4=1&vipver=MUSIC_9.0.5.0_W1&newver=1"),
                None).await?;
            if s(&v["result"]) != "ok" && v["musiclist"].as_array().is_none() {
                anyhow::bail!("酷我歌单 {id} 导入失败：接口 result={}（歌单不存在、私有或已下架时会出现）",
                    s(&v["result"]));
            }
            let total = v["total"].as_u64().unwrap_or(0) as usize;
            let list = v["musiclist"].as_array().cloned().unwrap_or_default();
            let got = list.len();
            items.extend(list);
            head = Some(v);
            if got == 0 || items.len() >= total.min(MAX_PLAYLIST_TRACKS)
                || items.len() >= MAX_PLAYLIST_TRACKS {
                break;
            }
            pn += 1;
        }
        let head = head.unwrap();
        let total = head["total"].as_u64().unwrap_or(items.len() as u64) as usize;
        items.truncate(MAX_PLAYLIST_TRACKS);
        let songs = parse_kw_playlist_songs(&items);
        if songs.is_empty() {
            anyhow::bail!("酷我歌单 {id} 没有可导入的曲目（空歌单或曲目全部下架）");
        }
        Ok(finish_playlist(Playlist {
            id: id.to_string(), source: "kw".into(),
            title: strip_tags(&s(&head["title"])),
            cover_url: { let c = s(&head["pic"]); if c.is_empty() { None } else { Some(c) } },
            description: { let d = s(&head["info"]); if d.is_empty() { None } else { Some(d) } },
            creator: { let c = s(&head["uname"]); if c.is_empty() { None } else { Some(c) } },
            songs,
        }, total))
    }

    async fn fetch_mg_playlist(&self, id: &str) -> anyhow::Result<Playlist> {
        // 2026-12-29 实测通（匿名、无需登录 Cookie）：v5 网页版同款接口。
        // 旧路径 resourceinfo.do 返回空 success、musicListContent.do
        // 返回「路由请求不支持」、H5 playlist/info 301 跳 /v5，均已弃用。
        // 曲目接口 pageSize 服务端封顶 50（传 200 仍回 50），逐页拉；
        // 不存在/私有/下架的 ID 返回 code=000000 但 totalCount=0 空
        // songList，必须按空曲目明确报错，不能当导入成功。
        let referer = Some("https://music.migu.cn/v5/");
        let mut items: Vec<Value> = Vec::new();
        let mut total;
        let mut prev_page_key: Option<String> = None;
        let mut page_no = 1usize;
        loop {
            let v = self
                .get_json(
                    &format!(
                        "https://app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0\
                          ?pageNo={page_no}&pageSize=50&playlistId={id}"
                    ),
                    referer,
                )
                .await?;
            if s(&v["code"]) != "000000" {
                anyhow::bail!("咪咕歌单 {id} 导入失败：曲目接口 code={} info={}（歌单不存在、私有或已下架时会出现）",
                    s(&v["code"]), s(&v["info"]));
            }
            total = v["data"]["totalCount"].as_u64().unwrap_or(0) as usize;
            let page = v["data"]["songList"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if page.is_empty() {
                break;
            }
            // 防服务端忽略 pageNo 时死循环：整页首尾 contentId 与上一页
            // 相同就停，且不重复计入。
            let page_key = format!(
                "{}|{}",
                s(&page.first().unwrap()["contentId"]),
                s(&page.last().unwrap()["contentId"])
            );
            if prev_page_key.as_deref() == Some(page_key.as_str()) {
                break;
            }
            prev_page_key = Some(page_key);
            items.extend(page);
            if items.len() >= total.min(MAX_PLAYLIST_TRACKS) || items.len() >= MAX_PLAYLIST_TRACKS {
                break;
            }
            page_no += 1;
        }
        items.truncate(MAX_PLAYLIST_TRACKS);
        let songs = parse_mg(&Value::Array(items));
        if songs.is_empty() {
            anyhow::bail!(
                "咪咕歌单 {id} 没有可导入的曲目：接口返回空曲目列表（歌单不存在、私有、已下架或为空歌单时会出现）。\
                 链接/ID 已识别，可改用 MusicFree 插件的 importPlaylist 导入，或导出为本地歌单文件再导入");
        }
        // 歌单名/封面/简介/创建者在独立的元数据接口；曲目已拿到时
        // 元数据失败不整单失败，标题退回「咪咕歌单 {id}」如实标注。
        let meta = self
            .get_json(
                &format!("https://app.c.nf.migu.cn/resource/playlist/v2.0?playlistId={id}"),
                referer,
            )
            .await
            .ok()
            .filter(|v| s(&v["code"]) == "000000");
        let data = meta.as_ref().map(|v| &v["data"]);
        let field = |key: &str| data.map(|d| s(&d[key])).unwrap_or_default();
        let title = field("title");
        Ok(finish_playlist(
            Playlist {
                id: id.to_string(),
                source: "mg".into(),
                title: if title.is_empty() {
                    format!("咪咕歌单 {id}")
                } else {
                    strip_tags(&title)
                },
                cover_url: {
                    let c = data.map(|d| s(&d["imgItem"]["img"])).unwrap_or_default();
                    let c = if c.is_empty() {
                        field("originalImgUrl")
                    } else {
                        c
                    };
                    if c.is_empty() {
                        None
                    } else {
                        Some(c)
                    }
                },
                description: {
                    let d = field("summary");
                    if d.is_empty() {
                        None
                    } else {
                        Some(d)
                    }
                },
                creator: {
                    let c = field("ownerName");
                    if c.is_empty() {
                        None
                    } else {
                        Some(c)
                    }
                },
                songs,
            },
            total,
        ))
    }
}

/// QQ cdinfo songlist[] -> Song（转成 parse_tx 的 new_json 形态复用映射）。
pub fn parse_tx_playlist_songs(items: &[Value]) -> Vec<Song> {
    let list: Vec<Value> = items.iter().map(|item| json!({
        "mid": s(&item["songmid"]),
        "name": s(&item["songname"]),
        "singer": item["singer"].clone(),
        "album": {
            "mid": s(&item["albummid"]),
            "name": s(&item["albumname"]),
            "id": item["albumid"].clone(),
        },
        "interval": item["interval"].clone(),
        "file": {
            "media_mid": s(&item["strMediaMid"]),
            "size_128mp3": item["size128"].clone(),
            "size_320mp3": item["size320"].clone(),
            "size_flac": item["sizeflac"].clone(),
        },
    })).collect();
    parse_tx(&json!({"data": {"song": {"list": list}}}))
}

/// 酷狗 special/song info[] -> Song。歌单形态没有 songname/singername，
/// 只有 filename「歌手 - 歌名」，拆开后复用 parse_kg 的 mobilecdn 映射。
pub fn parse_kg_playlist_songs(items: &[Value]) -> Vec<Song> {
    let list: Vec<Value> = items.iter().map(|item| {
        let mut item = item.clone();
        if s(&item["songname"]).is_empty() {
            let filename = s(&item["filename"]);
            let (artist, title) = match filename.split_once(" - ") {
                Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
                None => (String::new(), filename),
            };
            item["songname"] = json!(title);
            item["singername"] = json!(artist);
        }
        item
    }).collect();
    parse_kg(&json!({"data": {"info": list}}))
}

/// 酷我 getlistinfo musiclist[] -> Song（转成 parse_kw 的 abslist 形态）。
pub fn parse_kw_playlist_songs(items: &[Value]) -> Vec<Song> {
    let list: Vec<Value> = items.iter().map(|item| json!({
        "MUSICRID": format!("MUSIC_{}", s(&item["id"])),
        "NAME": s(&item["name"]),
        "ARTIST": s(&item["artist"]),
        "ALBUM": s(&item["album"]),
        "ALBUMID": s(&item["albumid"]),
        "DURATION": s(&item["duration"]),
        "web_albumpic_short": "",
        "N_MINFO": s(&item["N_MINFO"]),
    })).collect();
    let mut songs = parse_kw(&json!({"abslist": list}));
    // 封面在 albumpic/musicPic（完整 URL），parse_kw 的短路径拼法用不上
    for (song, item) in songs.iter_mut().zip(items.iter()) {
        let cover = [s(&item["albumpic"]), s(&item["musicPic"])]
            .into_iter().find(|c| c.starts_with("http"));
        if cover.is_some() {
            song.cover_url = cover.clone();
            song.extra["lxMusicInfo"]["img"] = json!(cover);
        }
    }
    songs
}

/// 咪咕歌单响应 -> Playlist。三种形态：
/// - v5 曲目接口 data.songList[]（2026-12-29 实测主路径，字段与
///   app.u 搜索同形：songName/singerList/album/duration 秒/img1-3/
///   audioFormats），元数据字段 title/summary/imgItem/ownerName 若在
///   同一响应里一并取（fetch_mg_playlist 是两接口分开拉再合并）；
/// - 旧 resourceinfo songItems / musicListContent contentList
///   （接口已实测不可用，仅形态兼容，离线 fixture 验证）。
pub fn parse_mg_playlist(id: &str, v: &Value) -> Option<Playlist> {
    let root = if v["data"].is_object() { &v["data"] } else { v };
    let items = root["songList"]
        .as_array()
        .or_else(|| root["songItems"].as_array())
        .or_else(|| root["contentList"].as_array())
        .or_else(|| root["musicList"].as_array())?;
    let normalized: Vec<Value> = items
        .iter()
        .map(|item| {
            let song = if item["song"].is_object() {
                &item["song"]
            } else {
                item
            };
            let name = {
                let n = s(&song["songName"]);
                if n.is_empty() {
                    s(&song["name"])
                } else {
                    n
                }
            };
            let album = {
                let a = s(&song["album"]);
                if a.is_empty() {
                    s(&song["albumName"])
                } else {
                    a
                }
            };
            json!({
                "copyrightId": s(&song["copyrightId"]),
                "songId": s(&song["songId"]),
                "contentId": s(&song["contentId"]),
                "name": name,
                "singers": song["singers"].clone(),
                "singerList": song["singerList"].clone(),
                "singer": s(&song["singerName"]),
                "album": album,
                "albumId": s(&song["albumId"]),
                "duration": song["duration"].clone(),
                "imgItems": song["imgItems"].clone(),
                "img1": s(&song["img1"]), "img2": s(&song["img2"]), "img3": s(&song["img3"]),
                "rateFormats": song["rateFormats"].clone(),
                "audioFormats": song["audioFormats"].clone(),
                "lrcUrl": s(&song["lrcUrl"]),
                "mrcUrl": s(&song["mrcUrl"]),
            })
        })
        .collect();
    let songs = parse_mg(&json!({"songResultData": {"result": normalized}}));
    Some(Playlist {
        id: id.to_string(),
        source: "mg".into(),
        title: {
            let t = s(&root["title"]);
            if t.is_empty() {
                s(&root["musicListName"])
            } else {
                t
            }
        },
        cover_url: {
            let c = s(&root["imgItem"]["img"]);
            let c = if c.is_empty() {
                root["imgItems"]
                    .as_array()
                    .and_then(|a| a.first())
                    .map(|x| s(&x["img"]))
                    .unwrap_or_default()
            } else {
                c
            };
            let c = if c.is_empty() {
                s(&root["originalImgUrl"])
            } else {
                c
            };
            if c.is_empty() {
                None
            } else {
                Some(c)
            }
        },
        description: {
            let d = s(&root["summary"]);
            if d.is_empty() {
                None
            } else {
                Some(d)
            }
        },
        creator: {
            let c = s(&root["ownerName"]);
            if c.is_empty() {
                None
            } else {
                Some(c)
            }
        },
        songs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ref_of(input: &str) -> (&'static str, String) {
        match parse_playlist_link(input, None).unwrap() {
            PlaylistLink::Ref { platform, id } => (platform, id),
            other => panic!("期望 Ref，得到 {other:?}"),
        }
    }

    #[test]
    fn parse_share_links_all_platforms() {
        assert_eq!(ref_of("https://music.163.com/#/playlist?id=6792103822"), ("wy", "6792103822".into()));
        assert_eq!(ref_of("https://music.163.com/playlist?id=6792103822&userid=123"), ("wy", "6792103822".into()));
        assert_eq!(ref_of("https://y.music.163.com/m/playlist?id=6792103822"), ("wy", "6792103822".into()));
        assert_eq!(ref_of("分享歌单《周杰伦》 https://music.163.com/playlist/6792103822 （来自@网易云音乐）"),
            ("wy", "6792103822".into()));
        assert_eq!(ref_of("https://y.qq.com/n/ryqq/playlist/771905815"), ("tx", "771905815".into()));
        assert_eq!(ref_of("https://i.y.qq.com/n2/m/share/details/taoge.html?id=771905815"),
            ("tx", "771905815".into()));
        assert_eq!(ref_of("https://www.kugou.com/yy/special/single/6409645.html"), ("kg", "6409645".into()));
        assert_eq!(ref_of("https://www.kugou.com/songlist/gcid_3z2abc/"), ("kg", "gcid_3z2abc".into()));
        assert_eq!(ref_of("https://www.kuwo.cn/playlist_detail/2867496601"), ("kw", "2867496601".into()));
        assert_eq!(ref_of("https://m.kuwo.cn/newh5app/playlist_detail/2867496601"), ("kw", "2867496601".into()));
        assert_eq!(ref_of("https://music.migu.cn/v3/music/playlist/135765874"), ("mg", "135765874".into()));
        // v5 分享链 hash 路由（2026-12-29 实测形态）
        assert_eq!(ref_of("https://music.migu.cn/v5/#/playlist?playlistId=228114498&playlistType=ordinary"),
            ("mg", "228114498".into()));
        assert_eq!(ref_of("https://music.migu.cn/v5/#/playlist?playlistId=208219194&playlistType=create"),
            ("mg", "208219194".into()));
    }

    #[test]
    fn parse_short_links_need_resolve() {
        for input in ["https://163cn.tv/abc123", "https://c6.y.qq.com/base/fcgi-bin/u?__=xyz",
                      "https://t1.kugou.com/abc"] {
            assert!(matches!(parse_playlist_link(input, None).unwrap(),
                PlaylistLink::Resolve { .. }), "{input}");
        }
    }

    #[test]
    fn parse_bare_id_needs_platform() {
        assert!(parse_playlist_link("6792103822", None).unwrap_err()
            .to_string().contains("无法判断平台"));
        assert_eq!(match parse_playlist_link("6792103822", Some("wy")).unwrap() {
            PlaylistLink::Ref { platform, id } => (platform, id),
            other => panic!("{other:?}"),
        }, ("wy", "6792103822".to_string()));
        assert_eq!(ref_of("wy:6792103822"), ("wy", "6792103822".into()));
        assert_eq!(ref_of("网易云 6792103822"), ("wy", "6792103822".into()));
        assert!(parse_playlist_link("123", Some("xx")).is_err());
    }

    #[test]
    fn parse_rejects_song_links_and_unknown_hosts() {
        assert!(parse_playlist_link("https://music.163.com/#/song?id=186016", None)
            .unwrap_err().to_string().contains("单曲"));
        assert!(parse_playlist_link("https://example.com/playlist/123", None)
            .unwrap_err().to_string().contains("不是已知音乐平台"));
        assert!(parse_playlist_link("", None).is_err());
        assert!(parse_playlist_link("随便一段话", None).is_err());
    }

    // 以下 fixture 按 2026-12-27 真实接口响应裁剪的字段形态手写，
    // 只验字段映射；真实导入见 ignored 测试。

    #[test]
    fn parse_tx_playlist_fixture() {
        let items = vec![json!({
            "songmid": "004EkUyf2jSgJI", "songname": "我们没有在一起",
            "singer": [{"id": 51, "mid": "003jJGvv3C82KZ", "name": "刘若英"}],
            "albumname": "在一起", "albummid": "001l375f07xGOc", "albumid": 56485,
            "interval": 279, "strMediaMid": "003mlAAv1HUptu",
            "size128": 4474037, "size320": 11184789, "sizeflac": 30757382
        })];
        let songs = parse_tx_playlist_songs(&items);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].source, "tx");
        assert_eq!(songs[0].extra["lxMusicInfo"]["songmid"], "004EkUyf2jSgJI");
        assert_eq!(songs[0].extra["lxMusicInfo"]["strMediaMid"], "003mlAAv1HUptu");
        assert_eq!(songs[0].extra["lxMusicInfo"]["types"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn parse_kg_playlist_fixture() {
        let items = vec![json!({
            "hash": "A6049AAB184A305CAA906C6BBB8E8233",
            "320hash": "FD0126696CB3DB528D87EBAE8CDB2573",
            "sqhash": "D01164807F85C7F89FB2F2747923BD40",
            "filesize": 4130888, "320filesize": 10326924, "sqfilesize": 28349759,
            "filename": "周杰伦 - 反方向的钟", "album_id": "978031",
            "audio_id": 158966, "duration": 258,
            "trans_param": {"union_cover": "http://imge.kugou.com/stdmusic/{size}/x.jpg"}
        })];
        let songs = parse_kg_playlist_songs(&items);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].title, "反方向的钟");
        assert_eq!(songs[0].artist, "周杰伦");
        assert_eq!(songs[0].extra["lxMusicInfo"]["hash"], "A6049AAB184A305CAA906C6BBB8E8233");
    }

    #[test]
    fn parse_kw_playlist_fixture() {
        let items = vec![json!({
            "id": "226543302", "name": "最伟大的作品", "artist": "周杰伦",
            "album": "最伟大的作品", "albumid": "29593612", "duration": "244",
            "albumpic": "https://img1.kuwo.cn/star/albumcover/120/x.jpg",
            "N_MINFO": "level:ff,bitrate:128,format:mp3,size:3.73Mb;level:pp,bitrate:320,format:mp3,size:9.31Mb"
        })];
        let songs = parse_kw_playlist_songs(&items);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "226543302");
        assert_eq!(songs[0].duration_secs, Some(244));
        assert_eq!(songs[0].cover_url.as_deref(),
            Some("https://img1.kuwo.cn/star/albumcover/120/x.jpg"));
        assert_eq!(songs[0].extra["lxMusicInfo"]["types"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn parse_mg_playlist_fixture() {
        // v5 曲目接口形态：按 2026-12-29 真实响应裁剪字段手写，
        // 只验字段映射；真实导入见 ignored 测试。
        let v = json!({"code": "000000", "info": "操作成功", "data": {
            "totalCount": 50,
            "title": "周杰伦｜那些年单曲循环的热门",
            "summary": "精选周杰伦热门歌曲50首",
            "imgItem": {"img": "https://d.musicapp.migu.cn/prod/playlist-service/playListimg/x.jpg"},
            "ownerName": "咪咕音乐官方账号",
            "songList": [{
                "resourceType": "2", "contentId": "600902000006889366",
                "songId": "3790007", "songName": "晴天",
                "copyrightId": "60054701923",
                "singerList": [{"id": "112", "name": "周杰伦"}],
                "album": "叶惠美", "albumId": "8592", "duration": 270,
                "img1": "/data/oss/resource/00/4t/9y/x.webp",
                "lrcUrl": "https://d.musicapp.migu.cn/data/oss/resource/00/5b/o7/y",
                "audioFormats": [
                    {"resourceType": "2", "formatType": "PQ", "isize": "4317311"},
                    {"resourceType": "2", "formatType": "HQ", "isize": "10792962"},
                    {"resourceType": "E", "formatType": "SQ", "isize": "31931278"}]
            }]
        }});
        let playlist = parse_mg_playlist("228114498", &v).unwrap();
        assert_eq!(playlist.title, "周杰伦｜那些年单曲循环的热门");
        assert_eq!(playlist.creator.as_deref(), Some("咪咕音乐官方账号"));
        assert!(playlist
            .cover_url
            .as_deref()
            .unwrap()
            .contains("playListimg"));
        assert_eq!(playlist.songs.len(), 1);
        let song = &playlist.songs[0];
        assert_eq!(song.title, "晴天");
        assert_eq!(song.artist, "周杰伦");
        assert_eq!(song.album.as_deref(), Some("叶惠美"));
        assert_eq!(song.duration_secs, Some(270));
        assert_eq!(song.extra["lxMusicInfo"]["copyrightId"], "60054701923");
        assert_eq!(song.extra["lxMusicInfo"]["contentId"], "600902000006889366");
        assert_eq!(
            song.extra["lxMusicInfo"]["types"].as_array().unwrap().len(),
            3
        );
        // 不存在 ID 的真实形态：code 成功但空曲目，不产出可用歌单
        let empty = parse_mg_playlist(
            "999999999",
            &json!({"code": "000000", "data": {"totalCount": 0, "songList": []}}),
        )
        .unwrap();
        assert!(empty.songs.is_empty());
        // 旧 resourceinfo 形态兼容（接口已不可用，仅映射）
        let old = json!({"data": {
            "title": "周杰伦精品歌单大全",
            "imgItems": [{"img": "http://d.musicapp.migu.cn/x.jpg"}],
            "songItems": [{
                "copyrightId": "60054701931", "songId": "114790",
                "contentId": "600929000000096577", "songName": "晴天",
                "singerName": "周杰伦", "albumName": "叶惠美", "duration": "04:29",
                "rateFormats": [{"formatType": "PQ", "size": 4300000}]
            }]
        }});
        let playlist = parse_mg_playlist("135765874", &old).unwrap();
        assert_eq!(playlist.songs.len(), 1);
        assert_eq!(
            playlist.songs[0].extra["lxMusicInfo"]["copyrightId"],
            "60054701931"
        );
        // 空 success 形态不产出歌单
        assert!(parse_mg_playlist("1", &json!({"code": "000000", "info": "success"})).is_none());
    }

    /// 真实网络验证：五平台各导入一个真实公开歌单（咪咕 2026-12-29
    /// 改 v5 接口后通，163 首跨 4 页分页一并验证）。
    /// `cargo test -p search-platforms -- --ignored --nocapture playlist`
    #[tokio::test]
    #[ignore]
    async fn real_import_public_playlists() {
        let cases = [
            ("wy", "https://music.163.com/playlist?id=6792103822"),
            ("tx", "https://y.qq.com/n/ryqq/playlist/771905815"),
            ("kg", "https://www.kugou.com/yy/special/single/6409645.html"),
            ("kw", "https://www.kuwo.cn/playlist_detail/2867496601"),
            ("mg", "https://music.migu.cn/v5/#/playlist?playlistId=135765874&playlistType=ordinary"),
        ];
        let mut failed = Vec::new();
        for (code, link) in cases {
            let PlaylistLink::Ref { platform, id } = parse_playlist_link(link, None).unwrap()
            else { panic!("{link} 应解析出 Ref") };
            assert_eq!(platform, code);
            let src = PlatformSearchSource::new(code).unwrap();
            match src.fetch_playlist(&id).await {
                Ok(p) => {
                    println!("[{code}] 《{}》创建者={:?} 曲目 {} 首，前 3 首:",
                        p.title, p.creator, p.songs.len());
                    for s in p.songs.iter().take(3) {
                        println!("  {} - {} id={} musicInfo.songmid={}",
                            s.title, s.artist, s.id, s.extra["lxMusicInfo"]["songmid"]);
                    }
                    assert!(!p.title.is_empty() && !p.songs.is_empty());
                    if code == "mg" {
                        assert!(p.songs.len() > 50, "咪咕分页未拉全: {} 首", p.songs.len());
                        assert!(p.creator.is_some() && p.cover_url.is_some());
                    }
                }
                Err(e) => {
                    println!("[{code}] 导入失败: {e:#}");
                    failed.push(code);
                }
            }
        }
        assert!(failed.is_empty(), "平台导入失败: {failed:?}");
    }
}
