//! ReShade filter-pack subsystem — 1:1 port of the Electron 1.7.6.11 filter
//! engine: the `Jd` library (pack install/read), the `nQ` sync engine that
//! copies pack + user files into the game tree with `.sp-filters-backup`
//! backups and the `.sp-filters.json` deploy manifest, the `ja` addon deploy,
//! and the `Ca` ReShade.ini search-path editor. Verbatim sources:
//! silvernia-build/filters_core_verbatim.txt, jd_library.txt, hq_class_full.txt.

use super::dlss5::{be, io_p, j, ma, ta, te, va, wa, za, P, PR};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const FA: &str = "DLSS5-XeFG-ReShade";
pub const NI: &str = ".sp-filters.json";
pub const VO: &str = ".sp-filters-backup";
pub const KI: &str = "User";
pub const FE: &str = "sp-filters.addon64";
pub const ZI: &str = "reshade-filters";
pub const JA_OFF: &str = "Disabled.ini";

fn objv(v: &mut Value) -> &mut Map<String, Value> {
    if !v.is_object() {
        *v = json!({});
    }
    v.as_object_mut().unwrap()
}

/// `mE` — pack entries live under these three roots.
pub fn me_valid(name: &str) -> bool {
    name.starts_with("Presets/") || name.starts_with("Shaders/") || name.starts_with("Textures/")
}

/// `Xs` — empty deploy manifest.
fn xs() -> Value {
    json!({"schemaVersion":1,"files":{},"user":{},"backups":[]})
}

fn sha_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn str_map(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(|x| x.as_object()).cloned().unwrap_or_default()
}

/// `Qe` — read the deploy manifest; corrupt (parse-invalid) is an error with
/// the verbatim text, missing is None.
pub fn qe(bin_dir: &Path) -> PR<Option<Value>> {
    let p = bin_dir.join(FA).join(NI);
    if !p.exists() {
        return Ok(None);
    }
    let v = va(&p).map_err(|_| {
        P::new(
            "state",
            format!("滤镜记录 {} 已损坏。请删除它后重新同步滤镜。", p.display()),
            format!("Bản ghi bộ lọc {} đã bị hỏng. Hãy xóa nó rồi đồng bộ lại bộ lọc.", p.display()),
        )
    })?;
    if !valid_deploy(&v) {
        return Err(P::new(
            "state",
            format!("滤镜记录 {} 已损坏。请删除它后重新同步滤镜。", p.display()),
            format!("Bản ghi bộ lọc {} đã bị hỏng. Hãy xóa nó rồi đồng bộ lại bộ lọc.", p.display()),
        ));
    }
    Ok(Some(v))
}

/// eQ safeParse equivalent: strict shape check.
fn valid_deploy(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    if v.get("schemaVersion") != Some(&json!(1)) {
        return false;
    }
    for k in o.keys() {
        match k.as_str() {
            "schemaVersion" | "version" | "preset" | "files" | "user" | "backups" | "addon" => {}
            _ => return false,
        }
    }
    let files = v.get("files").and_then(|x| x.as_object());
    let user = v.get("user").and_then(|x| x.as_object());
    let backups = v.get("backups").and_then(|x| x.as_array());
    let (Some(f), Some(u), Some(b)) = (files, user, backups) else { return false };
    if !f.values().all(|x| x.as_str().map(sha_ok).unwrap_or(false)) {
        return false;
    }
    if !u.values().all(|x| x.as_str().map(sha_ok).unwrap_or(false)) {
        return false;
    }
    if !b.iter().all(|x| x.as_str().map(|s| s.len() <= 400).unwrap_or(false)) {
        return false;
    }
    true
}

/// `Jt` — write the deploy manifest atomically in the ZA byte format.
pub fn jt(bin_dir: &Path, manifest: &Value) -> PR<()> {
    za(&bin_dir.join(FA).join(NI), manifest)
}

/// `tQ` — versioned rename for user-modified presets.
fn tq(name: &str, version: &str) -> String {
    if name.to_lowercase().ends_with(".ini") {
        format!("{} (v{}).ini", &name[..name.len() - 4], version)
    } else {
        name.to_string()
    }
}

/// `iQ` — user files are mirrored under `<root>/User/`.
fn iq(name: &str) -> String {
    match name.find('/') {
        Some(i) => format!("{}/{}/{}", &name[..i], KI, &name[i + 1..]),
        None => name.to_string(),
    }
}

fn readdir_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let p = ent.path();
        match ent.file_type() {
            Ok(t) if t.is_dir() => readdir_recursive(&p, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

/// `PE` — recursive file listing.
pub fn pe(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    readdir_recursive(dir, &mut v);
    v
}

/// `JE` — restore a backup file to its original place when the deployed file
/// is gone, then drop it from the backups list.
pub fn je_restore(filters_dir: &Path, name: &str, manifest: &mut Value) -> PR<()> {
    let backups = manifest.get("backups").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    if !backups.iter().any(|x| x.as_str() == Some(name)) {
        return Ok(());
    }
    let bak = j(&filters_dir.join(VO), name)?;
    let orig = j(filters_dir, name)?;
    if bak.exists() && !orig.exists() {
        if let Some(p) = orig.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        std::fs::rename(&bak, &orig).map_err(|e| io_p("rename", &orig, &e))?;
    }
    let arr: Vec<Value> = backups.into_iter().filter(|x| x.as_str() != Some(name)).collect();
    objv(manifest).insert("backups".into(), Value::Array(arr));
    Ok(())
}

/// `VI` — prune empty directories bottom-up; never removes the filters root
/// itself (`!t.endsWith(FA)`).
pub fn vi(dir: &Path, filters_root: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let mut all_empty = true;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir && vi(&p, filters_root) {
                // pruned
            } else {
                all_empty = false;
            }
        }
    }
    if all_empty && dir != filters_root {
        let _ = std::fs::remove_dir(dir);
    }
    all_empty
}

pub struct SyncOut {
    pub copied: usize,
    pub removed: usize,
    pub kept: Vec<String>,
    pub moved_aside: usize,
}

pub struct UserFiles {
    pub root: PathBuf,
    pub files: Vec<(String, String)>, // (name, sha256)
}

/// `nQ` — the sync engine. `bin_dir` is the game Binaries\Win64, `pack` is the
/// library's current pack (version + files + root), `user` the user-preset
/// store. Faithful to the Electron loop ordering and manifest write timing.
pub fn nq(
    bin_dir: &Path,
    pack: Option<&FilterPack>,
    user: &UserFiles,
    progress: &mut dyn FnMut(usize, usize),
) -> PR<SyncOut> {
    let n = bin_dir.join(FA);
    let s = qe(bin_dir)?.unwrap_or_else(xs);
    let version = pack.map(|p| p.version.as_str());
    let mut a = json!({"schemaVersion":1});
    if let Some(v) = version {
        objv(&mut a).insert("version".into(), json!(v));
    }
    if let Some(pr) = s.get("preset") {
        objv(&mut a).insert("preset".into(), pr.clone());
    }
    objv(&mut a).insert("files".into(), json!({}));
    objv(&mut a).insert("user".into(), json!({}));
    objv(&mut a).insert("backups".into(), s.get("backups").cloned().unwrap_or_else(|| json!([])));

    let mut out = SyncOut { copied: 0, removed: 0, kept: Vec::new(), moved_aside: 0 };
    let entries: Vec<(String, String)> = pack
        .map(|p| p.files.iter().filter(|(name, _)| me_valid(name)).cloned().collect())
        .unwrap_or_default();
    let total = entries.len() + user.files.len();
    let mut c = 0usize;

    for (name, sha) in &entries {
        let d = j(&n, name)?;
        let q = ta(&d);
        let m = s.get("files").and_then(|x| x.as_object()).and_then(|x| x.get(name)).and_then(|x| x.as_str());
        if q.as_deref() == Some(sha.as_str()) {
            obj_files(&mut a).insert(name.to_string(), json!(sha));
        } else if q.is_some() && m.is_some() && q.as_deref() != m && name.starts_with("Presets/") {
            // user modified the deployed preset: keep theirs, deploy the new
            // versioned copy alongside
            obj_files(&mut a).insert(name.to_string(), json!(m.unwrap()));
            let h = tq(name, version.unwrap_or(""));
            let src = j(&pack.unwrap().root, name)?;
            let dst = j(&n, &h)?;
            be(&src, &dst, Some(sha))?;
            obj_files(&mut a).insert(h, json!(sha));
            out.kept.push(name.to_string());
            out.copied += 1;
        } else {
            let in_backups = s.get("backups").and_then(|x| x.as_array()).map(|arr| arr.iter().any(|x| x.as_str() == Some(name))).unwrap_or(false);
            if q.is_some() && m.is_none() && !in_backups {
                // foreign file at the target: move it into the backup dir first
                let h = j(&n.join(VO), name)?;
                if let Some(p) = h.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                std::fs::rename(&d, &h).map_err(|e| io_p("rename", &h, &e))?;
                obj_backups(&mut a).push(json!(name));
            }
            let src = j(&pack.unwrap().root, name)?;
            be(&src, &d, Some(sha))?;
            obj_files(&mut a).insert(name.to_string(), json!(sha));
            out.copied += 1;
        }
        c += 1;
        if c % 50 == 0 {
            progress(c, total);
            jt(bin_dir, &a)?;
        }
    }

    // adopt versioned renames whose base file was deployed this run
    let s_files = str_map(s.get("files"));
    for (l, d) in &s_files {
        let lv = l.as_str();
        if obj_files(&mut a).contains_key(lv) {
            continue;
        }
        if !versioned_re(lv) {
            continue;
        }
        let q = unversioned(lv);
        if obj_files(&mut a).contains_key(&q) && ta(&j(&n, lv)?).as_deref() == d.as_str() {
            obj_files(&mut a).insert(lv.to_string(), json!(d));
        }
    }

    // remove deployed files that are no longer in the pack (hash-verified)
    for (l, d) in &s_files {
        let lv = l.as_str();
        if obj_files(&mut a).contains_key(lv) {
            continue;
        }
        let q = j(&n, lv)?;
        if ta(&q).as_deref() == d.as_str() {
            wa(&q)?;
            out.removed += 1;
            je_restore(&n, lv, &mut a)?;
        }
    }

    // user files mirror
    for (name, sha) in &user.files {
        let d = iq(name);
        let q = j(&n, &d)?;
        if ta(&q).as_deref() != Some(sha.as_str()) {
            let src = j(&user.root, name)?;
            be(&src, &q, Some(sha))?;
            out.copied += 1;
        }
        obj_user(&mut a).insert(d, json!(sha));
        c += 1;
        if c % 50 == 0 {
            progress(c, total);
        }
    }

    // remove user-mirrored files that vanished from the user store
    let s_user = str_map(s.get("user"));
    for (l, d) in &s_user {
        let lv = l.as_str();
        if obj_user(&mut a).contains_key(lv) {
            continue;
        }
        let q = j(&n, lv)?;
        if ta(&q).as_deref() == d.as_str() {
            wa(&q)?;
            out.removed += 1;
        }
    }

    // foreign files inside Shaders/Textures are moved aside into the backup dir
    if !entries.is_empty() {
        for sub in ["Shaders", "Textures"] {
            let root = n.join(sub);
            for d in pe(&root) {
                let rel = d.strip_prefix(&root).unwrap().iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                let q = format!("{}/{}", sub, rel);
                if obj_files(&mut a).contains_key(&q)
                    || obj_user(&mut a).contains_key(&q)
                    || q.split('/').nth(1).map(|x| x.to_lowercase()) == Some(KI.to_lowercase())
                    || obj_backups(&mut a).iter().any(|x| x.as_str() == Some(&q))
                {
                    continue;
                }
                let m = j(&n.join(VO), &q)?;
                if let Some(p) = m.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                std::fs::rename(&d, &m).map_err(|e| io_p("rename", &m, &e))?;
                obj_backups(&mut a).push(json!(q));
                out.moved_aside += 1;
            }
        }
    }

    vi(&n, &n);
    jt(bin_dir, &a)?;
    ca(bin_dir, !entries.is_empty() || !user.files.is_empty())?;
    progress(total, total);
    Ok(out)
}

fn versioned_re(name: &str) -> bool {
    // / \(v\d+\.\d+\.\d+\)\.ini$/
    let Some(stem) = name.strip_suffix(".ini") else { return false };
    let Some(open) = stem.rfind(" (v") else { return false };
    let close = stem.ends_with(')');
    if !close {
        return false;
    }
    let ver = &stem[open + 3..stem.len() - 1];
    let parts: Vec<&str> = ver.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn unversioned(name: &str) -> String {
    let stem = &name[..name.len() - 4];
    let open = stem.rfind(" (v").unwrap();
    format!("{}.ini", &stem[..open])
}

fn obj_files(v: &mut Value) -> &mut Map<String, Value> {
    objv(v).get_mut("files").and_then(|x| x.as_object_mut()).unwrap()
}
fn obj_user(v: &mut Value) -> &mut Map<String, Value> {
    objv(v).get_mut("user").and_then(|x| x.as_object_mut()).unwrap()
}
fn obj_backups(v: &mut Value) -> &mut Vec<Value> {
    objv(v).get_mut("backups").and_then(|x| x.as_array_mut()).unwrap()
}

/// `ja` — deploy sp-filters.addon64 next to the game when ReShade.ini exists.
/// Returns true when the addon was (re)written.
pub fn ja(bin_dir: &Path, addon_src: Option<&Path>) -> PR<bool> {
    let Some(src) = addon_src else { return Ok(false) };
    if !src.exists() || !bin_dir.join("ReShade.ini").exists() {
        return Ok(false);
    }
    let Some(e) = ta(src) else { return Ok(false) };
    let dst = bin_dir.join(FE);
    if ta(&dst).as_deref() == Some(e.as_str()) {
        return Ok(false);
    }
    be(src, &dst, Some(&e))?;
    let mut m = qe(bin_dir)?.unwrap_or_else(xs);
    objv(&mut m).insert("addon".into(), json!(e));
    jt(bin_dir, &m)?;
    Ok(true)
}

/// `sQ` — remove the addon when its hash still matches the manifest record.
pub fn sq(bin_dir: &Path, manifest: &Value) -> PR<bool> {
    let Some(a) = manifest.get("addon").and_then(|x| x.as_str()) else { return Ok(false) };
    let p = bin_dir.join(FE);
    if ta(&p).as_deref() != Some(a) {
        return Ok(false);
    }
    wa(&p)?;
    Ok(true)
}

/// `aQ` — remove every synced file from the game (restore path). Returns the
/// count of removed files (addon counts as one).
pub fn aq(bin_dir: &Path) -> PR<usize> {
    let a = bin_dir.join(FA);
    let Some(e) = qe(bin_dir)? else { return Ok(0) };
    let mut i = 0usize;
    let entries: Vec<(String, String)> = str_map(e.get("files"))
        .into_iter()
        .chain(str_map(e.get("user")))
        .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
        .collect();
    for (n, s) in entries {
        let p = j(&a, &n)?;
        if ta(&p).as_deref() == Some(s.as_str()) {
            wa(&p)?;
            i += 1;
        }
    }
    let backups: Vec<String> = e.get("backups").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
    let mut m = e.clone();
    for n in backups {
        je_restore(&a, &n, &mut m)?;
    }
    if sq(bin_dir, &e)? {
        i += 1;
    }
    let _ = wa(&a.join(NI));
    ca(bin_dir, false)?;
    vi(&a, &a);
    Ok(i)
}

/// `removeFromGame` — Electron: `const e = await aQ(A); for (const i of [RE, UE])
/// await WA(join(A, FA, i)).catch(()=>{}); return e` — the in-game liveness /
/// preset-request markers are removed best-effort after the filter cleanup.
pub fn remove_from_game(bin_dir: &Path) -> PR<usize> {
    let count = aq(bin_dir)?;
    for name in [".azur-preset-request", ".azur-filters-live"] {
        let _ = std::fs::remove_file(bin_dir.join(FA).join(name));
    }
    Ok(count)
}

const KE: [(&str, &str); 2] = [
    ("EffectSearchPaths", ".\\DLSS5-XeFG-ReShade\\Shaders\\**"),
    ("TextureSearchPaths", ".\\DLSS5-XeFG-ReShade\\Textures\\**"),
];

/// `Tr` — true when both search paths are already the managed ones.
pub fn tr(ini_text: &str) -> bool {
    KE.iter().all(|(k, want)| {
        super::settings::ha(ini_text, "GENERAL", k)
            .map(|v| v.split(',').next().unwrap_or("").trim().to_lowercase() == want.to_lowercase())
            .unwrap_or(false)
    })
}

/// `Ca` — add (or remove) the managed search paths in ReShade.ini, preserving
/// any user entries after (or without) the managed prefix.
pub fn ca(bin_dir: &Path, add: bool) -> PR<bool> {
    let e = bin_dir.join("ReShade.ini");
    if !e.exists() {
        return Ok(false);
    }
    let text = te(&e)?;
    let mut changes: Vec<(String, String)> = Vec::new();
    for (k, want) in KE {
        let cur = super::settings::ha(&text, "GENERAL", k).unwrap_or_default();
        let parts: Vec<String> = cur.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let rest: Vec<String> = parts.iter().filter(|x| x.to_lowercase() != want.to_lowercase()).cloned().collect();
        let newlist: Vec<String> = if add {
            std::iter::once(want.to_string()).chain(rest).collect()
        } else {
            rest
        };
        if newlist.join(",") != parts.join(",") {
            changes.push((k.to_string(), newlist.join(",")));
        }
    }
    if changes.is_empty() {
        return Ok(false);
    }
    let out = super::settings::ie(&text, "GENERAL", &changes);
    ma(&e, &out)?;
    Ok(true)
}

// ---------- the `Jd` library ----------

#[derive(Debug, Clone)]
pub struct FilterPack {
    pub version: String,
    pub edition: Option<String>,
    pub files: Vec<(String, String)>, // (name, sha256)
    pub root: PathBuf,
    pub source: &'static str, // "installed" | "stage"
}

fn valid_pack_file_name(t: &str) -> bool {
    // `dE` — pack entry path validation (verbatim rules incl. filters.json).
    if t.len() > 400 || t.contains('\\') {
        return false;
    }
    let parts: Vec<&str> = t.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return false;
    }
    if t == "filters.json" {
        return true;
    }
    let top = parts[0];
    if parts.len() > 1 && parts[1].eq_ignore_ascii_case(KI) {
        return false;
    }
    let ext = t.rsplit_once('.').map(|(_, e)| format!(".{}", e.to_lowercase())).unwrap_or_default();
    let shader_exts = [".fx", ".fxh", ".h", ".hlsl", ".txt", ".md", ".ini"];
    let tex_exts = [".png", ".jpg", ".jpeg", ".dds", ".bmp", ".tga", ".cube", ".txt", ".md"];
    match top {
        "Presets" => parts.len() == 2 && ext == ".ini",
        "Shaders" => parts.len() >= 2 && shader_exts.contains(&ext.as_str()),
        "Textures" => parts.len() >= 2 && tex_exts.contains(&ext.as_str()),
        _ => false,
    }
}

fn valid_pack_json(v: &Value) -> bool {
    // `Cd` strict: {schemaVersion:1, id:"reshade-filters", version x.y.z, edition?, files[]}
    let Some(o) = v.as_object() else { return false };
    for k in o.keys() {
        match k.as_str() {
            "schemaVersion" | "id" | "version" | "edition" | "files" => {}
            _ => return false,
        }
    }
    if v.get("schemaVersion") != Some(&json!(1)) || v.get("id") != Some(&json!(ZI)) {
        return false;
    }
    let Some(ver) = v.get("version").and_then(|x| x.as_str()) else { return false };
    let parts: Vec<&str> = ver.split('.').collect();
    if !(parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))) {
        return false;
    }
    if let Some(ed) = v.get("edition") {
        if !(ed == &json!("presets") || ed == &json!("full")) {
            return false;
        }
    }
    let Some(files) = v.get("files").and_then(|x| x.as_array()) else { return false };
    files.iter().all(|f| {
        f.get("name").and_then(|x| x.as_str()).is_some()
            && f.get("sha256").and_then(|x| x.as_str()).map(sha_ok).unwrap_or(false)
            && f.get("size").and_then(|x| x.as_u64()).is_some()
    })
}

pub fn library_folder(modules_dir: &Path) -> PathBuf {
    modules_dir.join(ZI)
}

/// `Jd.read` — installed pack only (the stage branch is a dev-build concern;
/// the harness/release layout never has stageDir).
pub fn library_read(modules_dir: &Path) -> Option<FilterPack> {
    let folder = library_folder(modules_dir);
    let pj = folder.join("pack.json");
    if !pj.exists() {
        return None;
    }
    let v = va(&pj).ok()?;
    if !valid_pack_json(&v) {
        return None;
    }
    let files: Vec<(String, String)> = v
        .get("files")?
        .as_array()?
        .iter()
        .map(|f| (f.get("name").unwrap().as_str().unwrap().to_string(), f.get("sha256").unwrap().as_str().unwrap().to_string()))
        .collect();
    Some(FilterPack {
        version: v.get("version").unwrap().as_str().unwrap().to_string(),
        edition: v.get("edition").and_then(|x| x.as_str()).map(|s| s.to_string()),
        files,
        root: folder.join("files"),
        source: "installed",
    })
}

fn rand_hex(n: usize) -> String {
    use sha2::Digest;
    let seed = format!("{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
    let h = sha2::Sha256::digest(seed.as_bytes());
    h.iter().map(|x| format!("{:02x}", x)).collect::<String>()[..n * 2].chars().take(n * 2).collect::<String>()[..n].to_string()
        + &sha2::Sha256::digest(format!("x{}", seed).as_bytes()).iter().map(|x| format!("{:02x}", x)).collect::<String>()
}

/// `Ii` — the invalid-filter-pack error factory.
fn ii() -> P {
    P::new("integrity", "这不是有效的滤镜包，或者文件已损坏。请重新下载。", "Tệp không phải gói bộ lọc hợp lệ hoặc đã bị hỏng. Hãy tải lại.")
}

/// `Pd` — validate the target file list: valid names, no lowercase dups,
/// non-empty, total size <= 4 GB.
fn pd(files: &[(String, String, u64)]) -> PR<()> {
    let mut seen = std::collections::HashSet::new();
    let mut total: u64 = 0;
    for (name, _, size) in files {
        if !valid_pack_file_name(name) || !seen.insert(name.to_lowercase()) {
            return Err(ii());
        }
        total += size;
    }
    if files.is_empty() || total > 4 * 1024 * 1024 * 1024 {
        return Err(ii());
    }
    Ok(())
}

/// patch-merge helper: the file must exist unchanged in the current install;
/// hardlink (fallback copy) then verify.
fn copy_merge_source(current: &Option<FilterPack>, old_files: &std::collections::HashMap<String, String>, name: &str, sha: &str, dest: &Path) -> PR<()> {
    let cur = current.as_ref().ok_or_else(ii)?;
    if !old_files.get(name).map(|h| h.as_str() == sha).unwrap_or(false) {
        return Err(ii());
    }
    let src = j(&cur.root, name)?;
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::hard_link(&src, dest).is_err() {
        std::fs::copy(&src, dest).map_err(|e| io_p("copy", dest, &e))?;
    }
    if ta(dest).as_deref() != Some(sha) {
        return Err(P::new(
            "integrity",
            "本地滤镜包文件被改动过，无法增量合并。将自动改用完整包或请重新下载完整滤镜包。",
            "Tệp bộ lọc trên máy đã bị chỉnh sửa nên không thể vá lẻ. Hãy tải bản đầy đủ.",
        ));
    }
    Ok(())
}

/// `Jd.install` — full pack or incremental patch install: extract/merge into a
/// staging sibling, write pack.json via ZA, atomic swap with rollback copy.
/// `progress` receives (done, total) per file, matching Electron's onProgress.
/// Returns (version, edition, patch).
pub fn library_install(
    modules_dir: &Path,
    pack_path: &Path,
    move_source: bool,
    progress: &mut dyn FnMut(usize, usize),
) -> PR<(String, Option<String>, bool)> {
    if !pack_path.is_file() {
        return Err(ii());
    }
    let pack = super::modules::Sppack::open(pack_path).map_err(|_| ii())?;
    let h = &pack.header;
    if h.product == "sp-module" {
        return Err(P::new("unsupported", "这是显卡画质包，请在「软件更新」页导入。", "Đây là gói đồ họa GPU — hãy nhập trong mục Cập nhật."));
    }
    let is_patch = h.product == "sp-filters-patch";
    if (h.product != "sp-filters" && !is_patch) || h.id != ZI {
        return Err(ii());
    }
    let edition = if h.edition.as_deref() == Some("full") || h.edition.as_deref() == Some("presets") {
        h.edition.clone()
    } else {
        None
    };
    let entries: Vec<super::modules::PackEntryMeta> = pack.entries("filters").into_iter().cloned().collect();
    for e in &entries {
        if !valid_pack_file_name(&e.name) {
            return Err(ii());
        }
    }
    let entry_map: std::collections::HashMap<String, &super::modules::PackEntryMeta> = entries.iter().map(|e| (e.name.clone(), e)).collect();

    let current = if is_patch { library_read(modules_dir) } else { None };
    let target_files: Vec<(String, String, u64)> = if is_patch {
        let from = h.from.clone().unwrap_or_default();
        let cur = current.as_ref().ok_or_else(|| {
            P::new(
                "state",
                format!("这个增量补丁只能用于滤镜包 v{}（当前为 未安装）。请下载完整滤镜包。", from),
                format!("This patch applies to filter pack v{} only (here: none). Download the full filter pack.", from),
            )
        })?;
        if cur.source != "installed" || cur.version != from {
            return Err(P::new(
                "state",
                format!("这个增量补丁只能用于滤镜包 v{}（当前为 v{}）。请下载完整滤镜包。", from, cur.version),
                format!("This patch applies to filter pack v{} only (here: v{}). Download the full filter pack.", from, cur.version),
            ));
        }
        let tf = h.target_files.as_ref().filter(|tf| !tf.is_empty()).ok_or_else(ii)?;
        tf.iter().map(|t| (t.name.clone(), t.sha256.clone(), t.size)).collect()
    } else {
        entries.iter().map(|e| (e.name.clone(), e.sha256.clone(), e.size)).collect()
    };
    pd(&target_files)?;

    let _ = std::fs::create_dir_all(modules_dir);
    let tmp = modules_dir.join(format!(".{}.{}", ZI, &rand_hex(6)[..12]));
    let result = (|| -> PR<(String, Option<String>, bool)> {
        let files_dir = tmp.join("files");
        let old_files: std::collections::HashMap<String, String> = current.as_ref().map(|c| c.files.iter().cloned().collect()).unwrap_or_default();
        let total = target_files.len();
        let mut done = 0usize;
        for (name, sha, _size) in &target_files {
            let dest = j(&files_dir, name)?;
            match entry_map.get(name) {
                Some(entry) if entry.sha256 == *sha => {
                    pack.extract("filters", name, &dest)?;
                }
                _ if is_patch => {
                    copy_merge_source(&current, &old_files, name, sha, &dest)?;
                }
                _ => return Err(ii()),
            }
            done += 1;
            progress(done, total);
        }
        let merged_edition = edition.clone().or_else(|| current.as_ref().and_then(|c| c.edition.clone()));
        let mut pj = json!({"schemaVersion":1,"id":ZI,"version":h.version});
        if let Some(ed) = &merged_edition {
            objv(&mut pj).insert("edition".into(), json!(ed));
        }
        let files_json: Vec<Value> = target_files.iter().map(|(n2, sha2, sz)| json!({"name":n2,"sha256":sha2,"size":sz})).collect();
        objv(&mut pj).insert("files".into(), Value::Array(files_json));
        za(&tmp.join("pack.json"), &pj)?;

        let folder = library_folder(modules_dir);
        let old = modules_dir.join(format!(".{}.old-{}", ZI, &rand_hex(5)[..8]));
        let existed = folder.exists();
        if existed {
            std::fs::rename(&folder, &old).map_err(|e2| io_p("rename", &old, &e2))?;
        }
        if let Err(e2) = std::fs::rename(&tmp, &folder) {
            if existed {
                let _ = std::fs::rename(&old, &folder);
            }
            return Err(io_p("rename", &folder, &e2));
        }
        if existed {
            let _ = std::fs::remove_dir_all(&old);
        }
        if move_source {
            let _ = std::fs::remove_file(pack_path);
        }
        Ok((h.version.clone(), merged_edition, is_patch))
    })();
    if tmp.exists() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
}

/// `Jd.remove` — delete the installed filter library folder. The stage refusal
/// is a dev-build branch; the release layout never sources from stage.
pub fn library_remove(modules_dir: &Path) -> PR<()> {
    let folder = library_folder(modules_dir);
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(|e| io_p("rm", &folder, &e))?;
    }
    Ok(())
}

/// manifest helpers for the live-apply path.
pub fn manifest_files_insert(m: &mut Value, name: &str, sha: &str) {
    if let Some(f) = m.get_mut("files").and_then(|x| x.as_object_mut()) {
        f.insert(name.to_string(), json!(sha));
    }
}

pub fn manifest_set_preset(m: &mut Value, preset: &str) {
    objv(m).insert("preset".into(), json!(preset));
}

/// `de` — semver-ish numeric compare of x.y.z strings.
pub fn de(a: &str, b: &str) -> std::cmp::Ordering {
    let pa: Vec<u64> = a.split('.').filter_map(|x| x.parse().ok()).collect();
    let pb: Vec<u64> = b.split('.').filter_map(|x| x.parse().ok()).collect();
    pa.cmp(&pb)
}

/// `hQ.installBundled` — install the resources-bundled sppack when newer than
/// the installed one. Returns true when it installed.
pub fn install_bundled(sppack_path: &Path, modules_dir: &Path) -> bool {
    if !sppack_path.exists() {
        return false;
    }
    let version = match super::modules::Sppack::open(sppack_path) {
        Ok(p) => p.header.version.clone(),
        Err(_) => return false,
    };
    if let Some(cur) = library_read(modules_dir) {
        if de(&cur.version, &version) != std::cmp::Ordering::Less {
            return false;
        }
    }
    let mut noop = |_: usize, _: usize| {};
    library_install(modules_dir, sppack_path, false, &mut noop).is_ok()
}

/// `zE` — PresetPath value for a preset name.
fn ze(name: &str) -> String {
    format!(".\\{}\\Presets\\{}", FA, name.replace('/', "\\"))
}

/// `Oa` — true when the deploy manifest matches the pack exactly (version +
/// every pack file recorded, shaders/textures hash-equal, no extras).
pub fn oa(pack: &FilterPack, manifest: Option<&Value>) -> bool {
    let Some(m) = manifest else { return false };
    if m.get("version").and_then(|x| x.as_str()) != Some(pack.version.as_str()) {
        return false;
    }
    let files = m.get("files").and_then(|x| x.as_object()).cloned().unwrap_or_default();
    let mut pack_map = std::collections::HashMap::new();
    for (name, sha) in &pack.files {
        if !me_valid(name) {
            continue;
        }
        pack_map.insert(name.clone(), sha.clone());
        let rec = files.get(name).and_then(|x| x.as_str());
        match rec {
            None => return false,
            Some(r) if !name.starts_with("Presets/") && r != sha => return false,
            _ => {}
        }
    }
    for k in files.keys() {
        if (k.starts_with("Shaders/") || k.starts_with("Textures/")) && !pack_map.contains_key(k) {
            return false;
        }
    }
    true
}

/// `Us` — apply a preset: write PresetPath (+ default preset-switch keys when
/// absent) into ReShade.ini, ensure search paths, record in the manifest.
pub fn us(bin_dir: &Path, preset: &str) -> PR<()> {
    let e = bin_dir.join("ReShade.ini");
    if !e.exists() {
        return Err(P::new("not-installed", "游戏里还没有 ReShade DLSS5。请先在首页安装 ReShade DLSS5，再选滤镜。", "Chưa cài ReShade DLSS5 vào game. Hãy cài ở trang Chơi trước rồi mới chọn bộ lọc."));
    }
    let preset_file = j(&bin_dir.join(FA).join("Presets"), preset)?;
    if preset == JA_OFF && !preset_file.exists() {
        ma(&preset_file, "Techniques=\r\nTechniqueSorting=\r\n")?;
        let mut m = qe(bin_dir)?.unwrap_or_else(xs);
        if let Some(h) = ta(&preset_file) {
            objv(&mut m).get_mut("files").and_then(|x| x.as_object_mut()).unwrap().insert(format!("Presets/{}", JA_OFF), json!(h));
        }
        jt(bin_dir, &m)?;
    } else if !preset_file.exists() {
        return Err(P::new("state", "游戏里没有这个预设，请先同步滤镜。", "Cấu hình này chưa có trong game — hãy đồng bộ bộ lọc trước."));
    }
    let text = te(&e)?;
    let mut n = super::settings::ie(&text, "GENERAL", &[("PresetPath".to_string(), ze(preset))]);
    let mut keys: Vec<(String, String)> = Vec::new();
    if super::settings::ha(&n, "INPUT", "KeyNextPreset").is_none() {
        keys.push(("KeyNextPreset".to_string(), "221,1,0,0".to_string()));
    }
    if super::settings::ha(&n, "INPUT", "KeyPreviousPreset").is_none() {
        keys.push(("KeyPreviousPreset".to_string(), "219,1,0,0".to_string()));
    }
    if !keys.is_empty() {
        n = super::settings::ie(&n, "INPUT", &keys);
    }
    ma(&e, &n)?;
    ca(bin_dir, true)?;
    let mut m = qe(bin_dir)?.unwrap_or_else(xs);
    objv(&mut m).insert("preset".into(), json!(preset));
    jt(bin_dir, &m)?;
    Ok(())
}

pub struct FilterDeps<'a> {
    pub addon_src: Option<&'a Path>,
    pub modules_dir: &'a Path,
    pub user: &'a UserFiles,
}

/// `Qi` — display name: basename without the .ini suffix.
fn qi(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.strip_suffix(".ini").or_else(|| base.strip_suffix(".INI")).unwrap_or(base).to_string()
}

/// `packMeta` — parse the pack's filters.json (zod QQ in Electron; serde here —
/// invalid/missing yields None exactly like `.safeParse(...).data` + catch).
fn pack_meta(pack: &FilterPack) -> Option<Value> {
    if !pack.files.iter().any(|(n, _)| n == "filters.json") {
        return None;
    }
    let text = std::fs::read_to_string(pack.root.join("filters.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) {
        return None;
    }
    Some(v)
}

/// `hQ.label` — display label for a preset: Disabled special-case, pack-meta
/// title when present, otherwise the bare display name for both languages.
fn label(pack: Option<&FilterPack>, preset: &str) -> (String, String) {
    if preset == JA_OFF {
        return ("关闭滤镜".to_string(), "Off".to_string());
    }
    if !preset.starts_with("User/") {
        if let Some(p) = pack {
            if let Some(meta) = pack_meta(p) {
                if let Some(t) = meta.get("presets").and_then(|x| x.as_object()).and_then(|x| x.get(preset)).and_then(|x| x.get("title")) {
                    let zh = t.get("zh").and_then(|x| x.as_str()).unwrap_or_default();
                    let en = t.get("en").and_then(|x| x.as_str()).unwrap_or_default();
                    if !zh.is_empty() && !en.is_empty() {
                        return (zh.to_string(), en.to_string());
                    }
                }
            }
        }
    }
    let q = qi(preset);
    (q.clone(), q)
}

/// `hQ.followRenames` — verbatim: when the active or recorded preset was
/// renamed upstream (packMeta `from` lists), follow to the new name; an active
/// rename is reapplied and logged, a recorded-only rename only updates the
/// deploy manifest. `log` receives (zh, en) lines in emission order.
pub fn follow_renames(bin_dir: &Path, pack: Option<&FilterPack>, log: &mut dyn FnMut(String, String)) {
    let Some(p) = pack else { return };
    let Some(meta) = pack_meta(p) else { return };
    let Some(presets) = meta.get("presets").and_then(|x| x.as_object()) else { return };
    let n = bin_dir.join(FA).join("Presets");
    // `s(c)` — the rename target for preset `c`, when `c` exists, is not a user
    // preset, its file is gone from the game, and some pack preset lists it in `from`.
    let resolve = |c: Option<&String>| -> Option<String> {
        let c = c?;
        if c.starts_with("User/") {
            return None;
        }
        if j(&n, c).map(|f| f.exists()).unwrap_or(false) {
            return None;
        }
        let cl = c.to_lowercase();
        for (name, meta) in presets.iter() {
            let hit = meta.get("from").and_then(|x| x.as_array()).map(|arr| {
                arr.iter().filter_map(|x| x.as_str()).any(|f| f.to_lowercase() == cl)
            }).unwrap_or(false);
            if hit {
                return Some(name.clone());
            }
        }
        None
    };
    let active = fn_active(bin_dir);
    if let Some(target) = resolve(active.as_ref()) {
        if us(bin_dir, &target).is_ok() {
            let (lzh, _len) = label(pack, &target);
            log(
                format!("预设「{}」改名为「{}」（{}），游戏里继续使用它。", qi(active.as_deref().unwrap_or("")), qi(&target), lzh),
                format!("Cấu hình {} đã đổi tên thành {} và vẫn đang được game sử dụng.", qi(active.as_deref().unwrap_or("")), qi(&target)),
            );
        }
        return;
    }
    let manifest = qe(bin_dir).ok().flatten();
    if let Some(mut m) = manifest {
        let recorded = m.get("preset").and_then(|x| x.as_str()).map(|x| x.to_string());
        if let Some(target) = resolve(recorded.as_ref()) {
            objv(&mut m).insert("preset".into(), json!(target));
            let _ = jt(bin_dir, &m);
        }
    }
}

/// `hQ.syncIn` — verbatim ordering: nQ copy loop, progress reset, followRenames,
/// ja, the synced summary log, then the kept-presets log.
pub fn sync_in(bin_dir: &Path, pack: Option<&FilterPack>, deps: &FilterDeps, events: &super::orch::Events) -> PR<SyncOut> {
    let mut prog = |d: usize, tt: usize| {
        events.progress_module(d as u64, tt as u64, &format!("正在把滤镜复制到游戏（{} / {}）", d, tt), &format!("Đang chép bộ lọc vào game ({} / {})", d, tt));
    };
    let out = nq(bin_dir, pack, deps.user, &mut prog)?;
    events.progress_reset("module");
    {
        let mut lg = |zh: String, en: String| events.log(&zh, &en);
        follow_renames(bin_dir, pack, &mut lg);
    }
    let _ = ja(bin_dir, deps.addon_src).catch();
    if out.copied > 0 || out.removed > 0 {
        events.log(
            &format!("滤镜已同步到游戏：复制 {} 个文件，移除 {} 个。", out.copied, out.removed),
            &format!("Đã đồng bộ bộ lọc: chép {} tệp, gỡ {} tệp.", out.copied, out.removed),
        );
    }
    if !out.kept.is_empty() {
        let labels: Vec<(String, String)> = out.kept.iter().map(|k| label(pack, k)).collect();
        let zh = labels.iter().map(|l| l.0.clone()).collect::<Vec<_>>().join("、");
        let en = labels.iter().map(|l| l.1.clone()).collect::<Vec<_>>().join(", ");
        events.log(
            &format!("你在游戏里改过的预设已保留：{}。新版另存为「名字 (v版本号)」。", zh),
            &format!("Cấu hình bạn chỉnh trong game vẫn giữ nguyên: {}. Bản mới lưu riêng bên cạnh.", en),
        );
    }
    Ok(out)
}

/// `oQ` — verbatim: ensure search paths when the manifest tracks anything,
/// then reapply the recorded preset when it drifted from the live ini; returns
/// the preset name only when an actual reapply happened.
pub fn oq(bin_dir: &Path) -> Option<String> {
    let m = qe(bin_dir).ok().flatten()?;
    let has_files = m.get("files").and_then(|x| x.as_object()).map(|x| !x.is_empty()).unwrap_or(false);
    let has_user = m.get("user").and_then(|x| x.as_object()).map(|x| !x.is_empty()).unwrap_or(false);
    if has_files || has_user {
        let _ = ca(bin_dir, true);
    }
    let preset = m.get("preset").and_then(|x| x.as_str())?.to_string();
    if fn_active(bin_dir).as_deref() == Some(preset.as_str()) {
        return None;
    }
    if !bin_dir.join("ReShade.ini").exists() {
        return None;
    }
    if !j(&bin_dir.join(FA).join("Presets"), &preset).map(|f| f.exists()).unwrap_or(false) {
        return None;
    }
    us(bin_dir, &preset).ok()?;
    Some(preset)
}

/// `hQ.afterReShadeInstall` — verbatim: deploy the addon, sync the pack when
/// the deploy manifest is stale, restore the previous preset or default to
/// Disabled. Emits events in Electron's exact order; every step is caught
/// exactly where Electron catches.
pub fn after_reshade_install(bin_dir: &Path, deps: &FilterDeps, events: &super::orch::Events) {
    let _ = ja(bin_dir, deps.addon_src).catch();
    let pack = library_read(deps.modules_dir);
    let manifest = qe(bin_dir).ok().flatten();
    if let Some(p) = &pack {
        if !oa(p, manifest.as_ref()) {
            if let Err(e) = sync_in(bin_dir, Some(p), deps, events) {
                events.log(
                    &format!("滤镜包没能复制进游戏，可以稍后在「画面滤镜」页点「同步到游戏」：{}", e.zh),
                    &format!("Chưa chép được bộ lọc vào game (hãy nhấn Đồng bộ sau): {}", e.en),
                );
            }
        }
    }
    if let Some(preset) = oq(bin_dir) {
        let (lzh, len) = label(pack.as_ref(), &preset);
        events.log(
            &format!("已恢复之前选的滤镜「{}」。", lzh),
            &format!("Đã khôi phục bộ lọc đã chọn trước đó: “{}”.", len),
        );
    } else {
        let has_preset = qe(bin_dir).ok().flatten().and_then(|m| m.get("preset").cloned()).map(|x| !x.is_null()).unwrap_or(false);
        if pack.is_some() && !has_preset {
            let _ = us(bin_dir, JA_OFF);
        }
    }
}

trait CatchExt<T> {
    fn catch(self) -> T;
}
impl<T: Default> CatchExt<T> for PR<T> {
    fn catch(self) -> T {
        self.unwrap_or_default()
    }
}

/// `Fn` — the active preset from ReShade.ini's PresetPath.
pub fn fn_active(bin_dir: &Path) -> Option<String> {
    let p = bin_dir.join("ReShade.ini");
    if !p.exists() {
        return None;
    }
    let text = te(&p).ok()?;
    let v = super::settings::ha(&text, "GENERAL", "PresetPath")?;
    ye(bin_dir, &v)
}

/// `yE` — normalize a PresetPath value back to a preset name.
fn ye(_bin_dir: &Path, value: &str) -> Option<String> {
    let norm = value.replace('/', "\\");
    let prefix = format!(".\\{}\\Presets\\", FA);
    let lower = norm.to_lowercase();
    if !lower.starts_with(&prefix.to_lowercase()) {
        return None;
    }
    let rest = &norm[prefix.len()..];
    if rest.is_empty() {
        return None;
    }
    Some(rest.replace("\\", "/"))
}

/// `dQ.files` — scan the user preset store: Presets/Shaders/Textures recursive,
/// entries as (relative-name, sha256) with forward slashes.
pub fn scan_user_files(root: &Path) -> UserFiles {
    let mut files = Vec::new();
    for sub in ["Presets", "Shaders", "Textures"] {
        let base = root.join(sub);
        for f in pe(&base) {
            if let Ok(rel) = f.strip_prefix(&base) {
                let rels = rel.iter().map(|x| x.to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                let name = format!("{}/{}", sub, rels);
                if let Some(h) = ta(&f) {
                    files.push((name, h));
                }
            }
        }
    }
    UserFiles { root: root.to_path_buf(), files }
}
