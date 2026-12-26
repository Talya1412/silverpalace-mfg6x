pub const GB_ID_OFFSET: u64 = 100_000_000;
pub const NEXUS_ID_OFFSET: u64 = 200_000_000;
use std::path::Path;
use std::time::Duration;

const USER_AGENT: &str = "SilverniaLauncher (+https://github.com/Talya1412/silvernia-launcher)";

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .user_agent(USER_AGENT)
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn infer_character_name(title: &str, cat: &str) -> String {
    let hay = format!("{} {}", title, cat).to_ascii_lowercase();
    for (needle, zh) in [
        ("munin", "女主"),
        ("protagonist", "女主"),
        ("female mc", "女主"),
        ("fmc", "女主"),
        ("cinderella", "灰姑娘"),
        ("gratia", "格拉蒂亚"),
        ("cordelia", "科迪莉亚"),
        ("bentham", "边沁"),
        ("cynthia", "辛西娅"),
        ("argos", "阿尔戈斯"),
        ("bunsen", "本森"),
        ("alf", "阿尔夫"),
        ("fes", "菲斯"),
        ("firtho", "菲尔托"),
        ("gameplay", "功能"),
        ("other/misc", "功能"),
        ("miscellaneous", "功能"),
        ("controller", "功能"),
        ("cursor", "功能"),
        ("font", "功能"),
        ("fps", "功能"),
        ("ui", "功能"),
        ("hud", "功能"),
        ("camera", "功能"),
        ("shader", "功能"),
    ] {
        if hay.contains(needle) {
            return zh.to_string();
        }
    }
    String::new()
}

fn unix_ts_to_iso(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S.000").to_string())
        .unwrap_or_default()
}

fn fetch_gamebanana_catalog() -> Result<Vec<serde_json::Value>, String> {
    let gb_api = crate::testenv::var("SILVERNIA_GB_API_BASE").unwrap_or_else(|| "https://gamebanana.com/apiv11".to_string());
    let agent = build_agent(20);
    let mut out: Vec<serde_json::Value> = Vec::new();
    for page in 1..=4 {
        let url = format!(
            "{}/Mod/Index?_nPerpage=50&_aFilters[Generic_Game]=24145&_sSort=Generic_Newest&_nPage={}",
            gb_api, page
        );
        let mut resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("GameBanana catalog page {} failed: {}", page, e))?;
        let j: serde_json::Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| format!("Invalid GameBanana JSON: {}", e))?;
        let Some(recs) = j.get("_aRecords").and_then(|v| v.as_array()) else {
            break;
        };
        for rec in recs {
            let gb_id = rec.get("_idRow").and_then(|v| v.as_u64()).unwrap_or(0);
            if gb_id == 0 {
                continue;
            }
            if rec.get("_bIsObsolete").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            }
            let name = rec
                .get("_sName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let profile_url = rec
                .get("_sProfileUrl")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("https://gamebanana.com/mods/{}", gb_id));
            let author = rec
                .get("_aSubmitter")
                .and_then(|u| u.get("_sName"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cat = rec
                .get("_aRootCategory")
                .and_then(|c| c.get("_sName"))
                .and_then(|v| v.as_str())
                .unwrap_or("Mod")
                .to_string();
            let version = rec
                .get("_sVersion")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("1.0")
                .to_string();
            let ts_mod = rec
                .get("_tsDateModified")
                .and_then(|v| v.as_i64())
                .filter(|&t| t > 0)
                .or_else(|| rec.get("_tsDateAdded").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            let updated_at = unix_ts_to_iso(ts_mod);
            let views = rec.get("_nViewCount").and_then(|v| v.as_u64()).unwrap_or(0);
            let has_files = rec.get("_bHasFiles").and_then(|v| v.as_bool()).unwrap_or(true);

            let mut images: Vec<String> = Vec::new();
            if let Some(arr) = rec
                .get("_aPreviewMedia")
                .and_then(|m| m.get("_aImages"))
                .and_then(|a| a.as_array())
            {
                for img in arr.iter().take(6) {
                    let base = img.get("_sBaseUrl").and_then(|v| v.as_str()).unwrap_or("");
                    let file = img
                        .get("_sFile530")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| img.get("_sFile").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    if !base.is_empty() && !file.is_empty() {
                        images.push(format!("{}/{}", base.trim_end_matches('/'), file));
                    }
                }
            }
            let image_url = images.first().cloned().unwrap_or_default();
            let character_name = infer_character_name(&name, &cat);
            let desc_en = format!(
                "Category: {} | Author: {} | Source: {}",
                cat,
                if author.is_empty() { "Community" } else { &author },
                profile_url
            );

            out.push(serde_json::json!({
                "id": GB_ID_OFFSET + gb_id,
                "kind": "pak",
                "gameId": "silver-palace",
                "catalogSource": "gamebanana",
                "gbModId": gb_id,
                "gbModUrl": if has_files { serde_json::Value::String(profile_url.clone()) } else { serde_json::Value::Null },
                "name": name,
                "nameEn": name,
                "characterName": character_name,
                "characterAliases": [],
                "author": author,
                "description": desc_en,
                "descriptionEn": desc_en,
                "version": version,
                "gameVersion": "v1.0",
                "imageUrl": image_url,
                "images": images,
                "tags": [{ "name": cat, "nameEn": cat }],
                "downloadCount": views,
                "updatedAt": updated_at,
                "fileSize": 0,
                "hasDirectInstall": has_files,
                "pageUrl": profile_url,
                "sources": [{ "id": "gamebanana", "label": "GameBanana", "url": profile_url }]
            }));
        }
        if recs.len() < 50 {
            break;
        }
    }
    Ok(out)
}

fn fetch_nexus_catalog() -> Result<Vec<serde_json::Value>, String> {
    let agent = build_agent(20);
    let body = serde_json::json!({
        "query": "query { mods(filter: { gameDomainName: { value: \"silverpalace\", op: EQUALS } }, count: 80, sort: { updatedAt: { direction: DESC } }) { totalCount nodes { modId name summary description version author pictureUrl thumbnailUrl downloads updatedAt createdAt fileSize modCategory { name } } } }"
    });
    let mut resp = agent
        .post(&crate::testenv::var("SILVERNIA_NEXUS_GRAPHQL").unwrap_or_else(|| "https://api.nexusmods.com/v2/graphql".to_string()))
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|e| format!("Nexus GraphQL failed: {}", e))?;
    let j: serde_json::Value = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid Nexus JSON: {}", e))?;

    let mut out: Vec<serde_json::Value> = Vec::new();
    let Some(nodes) = j
        .get("data")
        .and_then(|d| d.get("mods"))
        .and_then(|m| m.get("nodes"))
        .and_then(|n| n.as_array())
    else {
        return Ok(out);
    };

    for m in nodes {
        let nexus_id = m.get("modId").and_then(|v| v.as_u64()).unwrap_or(0);
        if nexus_id == 0 {
            continue;
        }
        let name = m
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let summary = m
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let raw_desc = m.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let desc = if !summary.is_empty() {
            summary
        } else {
            strip_bbcode_and_html(raw_desc)
        };
        let author = m
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let version = m
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("1.0")
            .to_string();
        let cat = m
            .get("modCategory")
            .and_then(|c| c.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Mod")
            .to_string();
        let pic = m
            .get("pictureUrl")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| m.get("thumbnailUrl").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let images: Vec<String> = if pic.is_empty() { vec![] } else { vec![pic.clone()] };
        let downloads = m.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0);
        let file_size_kb = m.get("fileSize").and_then(|v| v.as_u64()).unwrap_or(0);
        let updated_raw = m
            .get("updatedAt")
            .and_then(|v| v.as_str())
            .or_else(|| m.get("createdAt").and_then(|v| v.as_str()))
            .unwrap_or("");
        let updated_at = updated_raw.replace('T', " ").trim_end_matches('Z').to_string();
        let page_url = format!(
            "https://www.nexusmods.com/silverpalace/mods/{}?tab=files",
            nexus_id
        );
        let character_name = infer_character_name(&name, &cat);

        out.push(serde_json::json!({
            "id": NEXUS_ID_OFFSET + nexus_id,
            "kind": "pak",
            "gameId": "silver-palace",
            "catalogSource": "nexus",
            "nexusModId": nexus_id,
            "name": name,
            "nameEn": name,
            "characterName": character_name,
            "characterAliases": [],
            "author": author,
            "description": desc,
            "descriptionEn": desc,
            "version": version,
            "gameVersion": "v1.0",
            "imageUrl": pic,
            "images": images,
            "tags": [{ "name": cat, "nameEn": cat }],
            "downloadCount": downloads,
            "updatedAt": updated_at,
            "fileSize": file_size_kb.saturating_mul(1024),
            "hasDirectInstall": false,
            "pageUrl": page_url,
            "sources": [{ "id": "nexus", "label": "Nexus Mods", "url": page_url }]
        }));
    }
    Ok(out)
}

pub fn fetch_extra_catalogs(cache_path: &Path) -> Result<String, String> {
    let (gb_res, nx_res) = std::thread::scope(|s| {
        let h_gb = s.spawn(fetch_gamebanana_catalog);
        let h_nx = s.spawn(fetch_nexus_catalog);
        (
            h_gb.join().unwrap_or_else(|_| Err("GB thread panicked".into())),
            h_nx.join().unwrap_or_else(|_| Err("Nexus thread panicked".into())),
        )
    });

    // Preserve previous cached items per source if one remote source is temporarily unreachable
    let prev: serde_json::Value = if cache_path.is_file() {
        std::fs::read_to_string(cache_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    let gb_items = match gb_res {
        Ok(v) if !v.is_empty() => v,
        _ => prev
            .get("gamebanana")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
    };
    let nx_items = match nx_res {
        Ok(v) if !v.is_empty() => v,
        _ => prev
            .get("nexus")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
    };

    let payload = serde_json::json!({
        "ok": true,
        "syncedAt": chrono::Utc::now().to_rfc3339(),
        "gamebanana": gb_items,
        "nexus": nx_items,
    });

    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = cache_path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string(&payload) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, cache_path);
        }
    }
    serde_json::to_string(&payload).map_err(|e| e.to_string())
}

fn strip_bbcode_and_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(600));
    let mut in_tag = false;
    let mut tag_end = '>';
    for ch in s.chars() {
        if !in_tag && (ch == '<' || ch == '[') {
            in_tag = true;
            tag_end = if ch == '<' { '>' } else { ']' };
            continue;
        }
        if in_tag {
            if ch == tag_end {
                in_tag = false;
            }
            continue;
        }
        out.push(ch);
        if out.len() >= 520 {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
