use crate::readers::{read_json_file, Ctx};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

const PUBKEY_B64: &str = "MCowBQYDK2VwAyEAMpD7cLsnkwC0O7iRwEv6Rc3zYoIfbl1WrtuN/NXDsKM=";
const SP_BASE: &str = "https://dl.modulus.top/releases/silverpalace-toolbox/";
const AZUR_BASE: &str = "https://dl.modulus.top/releases/azur-toolbox/";
const MODULE_IDS: [&str; 2] = ["quality-rtx50", "quality-rtx2040"];
const AZUR_MODULE_IDS: [&str; 3] = ["quality-rtx50", "quality-rtx2040", "deblur"];

fn b64decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits = 0u32;
    for ch in s.trim().chars() {
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            '=' => break,
            _ => return None,
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

pub fn semver_cmp(a: &str, b: &str) -> i64 {
    let pa: Vec<i64> = a.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    let pb: Vec<i64> = b.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    for i in 0..3 {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return x - y;
        }
    }
    0
}

fn http_get(url: &str, version: &str) -> Result<String, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build()
        .new_agent();
    let mut resp = agent
        .get(url)
        .header("User-Agent", &format!("SilverPalaceToolbox/{}", version))
        .call()
        .map_err(|e| e.to_string())?;
    let len: u64 = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > 4 * 1024 * 1024 {
        return Err("too large".into());
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if body.len() > 4 * 1024 * 1024 {
        return Err("too large".into());
    }
    Ok(body)
}

fn verify_envelope(text: &str) -> Result<String, String> {
    if text.len() > 1024 * 1024 {
        return Err("too large".into());
    }
    let outer: Value = serde_json::from_str(text).map_err(|_| "bad json".to_string())?;
    if outer.get("schemaVersion").and_then(|v| v.as_i64()) != Some(2) {
        return Err("bad schema".into());
    }
    let manifest = outer.get("manifest").and_then(|v| v.as_str()).ok_or("no manifest")?;
    let signature = outer.get("signature").and_then(|v| v.as_str()).ok_or("no signature")?;
    if manifest.len() > 1024 * 1024 || signature.len() > 200 {
        return Err("bad size".into());
    }
    let key_der = b64decode(&catalog_pubkey()).ok_or("bad key")?;
    if key_der.len() < 32 {
        return Err("bad key len".into());
    }
    let key_bytes: [u8; 32] = key_der[key_der.len() - 32..].try_into().map_err(|_| "key len")?;
    let sig_bytes = b64decode(signature).ok_or("bad sig")?;
    if sig_bytes.len() != 64 {
        return Err("bad sig len".into());
    }
    use ed25519_dalek::Verifier;
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&key_bytes).map_err(|_| "bad key".to_string())?;
    let sig = ed25519_dalek::Signature::from_slice(&sig_bytes).map_err(|_| "bad sig".to_string())?;
    vk.verify(manifest.as_bytes(), &sig).map_err(|_| "sig mismatch".to_string())?;
    Ok(manifest.to_string())
}

#[derive(Clone)]
pub struct CatalogEntry {
    pub id: String,
    pub version: String,
    pub size: i64,
    pub sha256: String,
    pub path: String,
    pub min_app: String,
    pub quark: Option<String>,
    pub notes: Option<Value>,
    pub changes: Option<Value>,
    pub edition: Option<String>,
    pub patches: Vec<Value>,
}

pub struct Catalog {
    pub modules: Vec<CatalogEntry>,
    pub filters: Vec<CatalogEntry>,
}

fn clone_catalog(c: &Catalog) -> Catalog {
    Catalog {
        modules: c.modules.clone(),
        filters: c.filters.clone(),
    }
}

fn parse_catalog(manifest: &str, allowed: &[&str]) -> Result<Catalog, String> {
    let root: Value = serde_json::from_str(manifest).map_err(|_| "bad manifest".to_string())?;
    let arr = root.get("modules").and_then(|v| v.as_array()).ok_or("no modules")?;
    let mut modules = vec![];
    let mut filters = vec![];
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in arr {
        let id = e.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if id != "reshade-filters" && !allowed.contains(&id) {
            continue;
        }
        let version = e.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let path = e.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let sha = e.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
        let min_app = e.get("minApp").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let size = e.get("size").and_then(|v| v.as_i64()).unwrap_or(0);
        let valid = !version.is_empty()
            && !min_app.is_empty()
            && size > 0
            && size <= 4 * 1024 * 1024 * 1024
            && sha.len() == 64
            && sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && !path.is_empty()
            && path.len() <= 512;
        if !valid {
            continue;
        }
        let key = format!("{}@{}", id, version);
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        let entry = CatalogEntry {
            id: id.to_string(),
            version,
            size: e.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
            sha256: e.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            path,
            min_app: e.get("minApp").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            quark: e.get("quark").and_then(|v| v.as_str()).and_then(|q| {
                let ok = q.starts_with("https://pan.quark.cn/") && q.len() <= 2048 && !q.contains('#');
                if ok { Some(q.to_string()) } else { None }
            }),
            notes: e.get("notes").cloned(),
            changes: e.get("changes").cloned(),
            edition: e.get("edition").and_then(|v| v.as_str()).map(|s| s.to_string()),
            patches: e.get("patches").and_then(|v| v.as_array()).cloned().unwrap_or_default(),
        };
        if id == "reshade-filters" {
            filters.push(entry);
        } else {
            modules.push(entry);
        }
    }
    Ok(Catalog { modules, filters })
}

fn cache_get(slot: &Mutex<Option<Result<Catalog, String>>>) -> Option<Result<Catalog, String>> {
    slot.lock().ok()?.as_ref().map(|r| match r {
        Ok(c) => Ok(clone_catalog(c)),
        Err(e) => Err(e.clone()),
    })
}

fn cache_put(slot: &Mutex<Option<Result<Catalog, String>>>, r: &Result<Catalog, String>) {
    if let Ok(mut g) = slot.lock() {
        *g = Some(match r {
            Ok(c) => Ok(clone_catalog(c)),
            Err(e) => Err(e.clone()),
        });
    }
}

fn sp_slot() -> &'static Mutex<Option<Result<Catalog, String>>> {
    static SLOT: Mutex<Option<Result<Catalog, String>>> = Mutex::new(None);
    &SLOT
}

fn azur_slot() -> &'static Mutex<Option<Result<Catalog, String>>> {
    static SLOT: Mutex<Option<Result<Catalog, String>>> = Mutex::new(None);
    &SLOT
}

pub fn sp_base() -> String {
    std::env::var("SILVERNIA_SP_UPDATE_BASE").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| SP_BASE.to_string())
}

pub fn catalog_pubkey() -> String {
    std::env::var("SILVERNIA_SP_UPDATE_PUBKEY").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| PUBKEY_B64.to_string())
}

fn fetch_catalog(base: &str, version: &str) -> Result<Catalog, String> {
    let minute = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 60)
        .unwrap_or(0);
    let mut last_err = "no fetch".to_string();
    let urls = [
        format!("{}modules/modules-v2.json?t={}", base, minute),
        format!("{}modules/modules.json?t={}", base, minute),
    ];
    for url in &urls {
        match http_get(url, version) {
            Ok(text) => {
                let manifest = verify_envelope(&text)?;
                let allowed: Vec<&str> = if base == SP_BASE { MODULE_IDS.to_vec() } else { AZUR_MODULE_IDS.to_vec() };
                return parse_catalog(&manifest, &allowed);
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

pub fn sp_catalog(version: &str) -> Result<Catalog, String> {
    if let Some(r) = cache_get(sp_slot()) {
        return r;
    }
    let r = fetch_catalog(&sp_base(), version);
    if r.is_ok() {
        cache_put(sp_slot(), &r);
    }
    r
}

pub fn azur_catalog(version: &str) -> Result<Catalog, String> {
    if let Some(r) = cache_get(azur_slot()) {
        return r;
    }
    let r = fetch_catalog(AZUR_BASE, version);
    if r.is_ok() {
        cache_put(azur_slot(), &r);
    }
    r
}

fn best_offer(entries: &[CatalogEntry], id: &str, version: &str) -> Option<CatalogEntry> {
    let mut c: Vec<CatalogEntry> = entries
        .iter()
        .filter(|e| e.id == id && semver_cmp(&e.min_app, version) <= 0)
        .cloned()
        .collect();
    c.sort_by(|a, b| semver_cmp(&b.version, &a.version).cmp(&0));
    c.into_iter().next()
}

fn newest(entries: &[CatalogEntry], id: &str) -> Option<CatalogEntry> {
    let mut c: Vec<CatalogEntry> = entries.iter().filter(|e| e.id == id).cloned().collect();
    c.sort_by(|a, b| semver_cmp(&b.version, &a.version).cmp(&0));
    c.into_iter().next()
}

fn offer_json(e: &CatalogEntry, state: &str) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(e.id));
    o.insert("version".into(), json!(e.version));
    o.insert("size".into(), json!(e.size));
    o.insert("state".into(), json!(state));
    o.insert("minApp".into(), json!(e.min_app));
    if let Some(q) = &e.quark {
        o.insert("quark".into(), json!(q));
    }
    if let Some(n) = &e.notes {
        o.insert("notes".into(), n.clone());
    }
    Value::Object(o)
}

pub struct InstalledModule {
    pub id: String,
    pub version: String,
}

fn modules_dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.user_data.join("modules").join("silver")
}

fn pack_header_version(bytes: &[u8]) -> Option<String> {
    let txt = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let pos = txt.find("\"version\"")?;
    let rest = &txt[pos + 9..];
    let q1 = rest.find('"')?;
    let q2 = rest[q1 + 1..].find('"')?;
    Some(rest[q1 + 1..q1 + 1 + q2].to_string())
}

pub fn installed_modules(ctx: &Ctx) -> Vec<InstalledModule> {
    let mut out = vec![];
    let dir = modules_dir(ctx);
    for id in MODULE_IDS {
        let mut found: Option<InstalledModule> = None;
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                let stem = format!("{}-", id);
                if !name.starts_with(&stem) || !(name.ends_with(".sppack") || name.ends_with(".azpack")) {
                    continue;
                }
                let mut version = String::new();
                if let Ok(bytes) = std::fs::read(ent.path()) {
                    if let Some(v) = pack_header_version(&bytes) {
                        version = v;
                    }
                }
                let cand = InstalledModule { id: id.to_string(), version };
                found = Some(match found {
                    None => cand,
                    Some(prev) => {
                        if semver_cmp(&cand.version, &prev.version) > 0 {
                            cand
                        } else {
                            prev
                        }
                    }
                });
            }
        }
        if let Some(f) = found {
            out.push(f);
        }
    }
    out
}

pub fn module_offers(catalog: &Catalog, installed: &[InstalledModule], version: &str, ids: &[&str]) -> Value {
    let mut offers = vec![];
    for id in ids {
        let entries: Vec<&CatalogEntry> = catalog.modules.iter().filter(|e| e.id == *id).collect();
        if entries.is_empty() {
            continue;
        }
        let best = best_offer(&catalog.modules, id, version);
        let newv = newest(&catalog.modules, id);
        let inst = installed.iter().find(|m| m.id == *id);
        let state;
        if let Some(o) = &best {
            if let Some(r) = inst {
                if !r.version.is_empty() && semver_cmp(&r.version, &o.version) >= 0 {
                    let same = match (&newv, &best) {
                        (Some(n), Some(b)) => n.version == b.version && n.path == b.path,
                        _ => false,
                    };
                    state = if same { "current" } else { "needs-app" };
                } else {
                    state = "update";
                }
            } else {
                state = "missing";
            }
        } else {
            state = "needs-app";
        }
        let use_entry = if state == "needs-app" { newv.clone() } else { best.clone() };
        if let Some(e) = use_entry {
            offers.push(offer_json(&e, state));
        }
    }
    json!({ "offers": offers })
}

pub fn check_modules_sp(ctx: &Ctx, version: &str) -> Value {
    match sp_catalog(version) {
        Ok(cat) => {
            let inst = installed_modules(ctx);
            module_offers(&cat, &inst, version, &MODULE_IDS)
        }
        Err(e) => json!({ "error": { "kind": "network", "message": e } }),
    }
}

pub fn check_modules_azur(ctx: &Ctx, version: &str) -> Value {
    match azur_catalog(version) {
        Ok(cat) => {
            let inst = installed_modules(ctx);
            module_offers(&cat, &inst, version, &AZUR_MODULE_IDS)
        }
        Err(e) => json!({ "error": { "kind": "network", "message": e } }),
    }
}

pub fn filter_pack_current_classic(ctx: &Ctx) -> Option<(String, Option<String>)> {
    filter_pack_current_at(&ctx.user_data.join("modules").join("reshade-filters").join("pack.json"))
}

fn filter_pack_current_at(p: &std::path::Path) -> Option<(String, Option<String>)> {
    let v = read_json_file(p)?;
    let version = v.get("version").and_then(|x| x.as_str())?.to_string();
    let edition = v.get("edition").and_then(|x| x.as_str()).map(|s| s.to_string());
    Some((version, edition))
}

pub fn filter_pack_current(ctx: &Ctx) -> Option<(String, Option<String>)> {
    filter_pack_current_at(&modules_dir(ctx).join("reshade-filters").join("pack.json"))
}

#[allow(dead_code)]
fn filter_pack_current_unused(ctx: &Ctx) -> Option<(String, Option<String>)> {
    let p = modules_dir(ctx).join("reshade-filters").join("pack.json");
    let v = read_json_file(&p)?;
    let version = v.get("version").and_then(|x| x.as_str())?.to_string();
    let edition = v.get("edition").and_then(|x| x.as_str()).map(|s| s.to_string());
    Some((version, edition))
}

pub fn filters_check(ctx: &Ctx, version: &str, sp: bool) -> Value {
    let cat = if sp { sp_catalog(version) } else { azur_catalog(version) };
    let cat = match cat {
        Ok(c) => c,
        Err(e) => return json!({ "error": { "kind": "network", "message": e } }),
    };
    let mut avail: Vec<CatalogEntry> = cat.filters.iter().filter(|e| e.edition.as_deref() != Some("full")).cloned().collect();
    avail.sort_by(|a, b| semver_cmp(&b.version, &a.version).cmp(&0));
    if avail.is_empty() {
        return Value::Null;
    }
    let newest_e = avail[0].clone();
    let compat = avail.iter().find(|e| semver_cmp(&e.min_app, version) <= 0).cloned();
    let inst_ver = if sp { filter_pack_current(ctx).map(|(v, _)| v) } else { filter_pack_current_classic(ctx).map(|(v, _)| v) };
    let state;
    if let Some(i) = &compat {
        if let Some(iv) = &inst_ver {
            if semver_cmp(iv, &i.version) >= 0 {
                state = if newest_e.version == i.version { "current" } else { "needs-app" };
            } else {
                state = "update";
            }
        } else {
            state = "missing";
        }
    } else {
        state = "needs-app";
    }
    let use_entry = if state == "needs-app" {
        newest_e.clone()
    } else {
        compat.clone().unwrap_or_else(|| newest_e.clone())
    };
    let mut o = Map::new();
    o.insert("version".into(), json!(use_entry.version));
    o.insert("size".into(), json!(use_entry.size));
    o.insert("state".into(), json!(state));
    o.insert("minApp".into(), json!(use_entry.min_app));
    if state == "update" {
        if let Some(iv) = &inst_ver {
            if let Some(patch) = use_entry.patches.iter().find(|p| p.get("from").and_then(|v| v.as_str()) == Some(iv.as_str())) {
                if let Some(sz) = patch.get("size").and_then(|v| v.as_i64()) {
                    o.insert("patchSize".into(), json!(sz));
                }
            }
        }
    }
    if let Some(q) = &use_entry.quark {
        o.insert("quark".into(), json!(q));
    }
    if let Some(n) = &use_entry.notes {
        o.insert("notes".into(), n.clone());
    }
    if let Some(c) = &use_entry.changes {
        o.insert("changes".into(), c.clone());
    }
    Value::Object(o)
}
