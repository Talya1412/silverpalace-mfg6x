//! GPU quality-pack module system — 1:1 port of the Electron module store
//! (Li `.sppack` reader, FQ registry, AQ updates client, and the MS-level
//! orchestration downloadModule/importModuleFile/removeModule/selectGpuPack).
//! Sources: silvernia-build/modules_extract{,2,3}.txt.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{be, missing_payload_texts, wa, P, PR};

pub const PACK_MAGIC: &[u8; 8] = b"SPPACK01";
pub const PACK_HEADER_CAP: u64 = 8 * 1024 * 1024;
pub const MODULE_IDS: [&str; 2] = ["quality-rtx50", "quality-rtx2040"];

/// `as(t)` — module file name in the registry dir.
pub fn module_file_name(id: &str) -> String {
    format!("{}.sppack", id)
}

/// `Wa` — module id → gpu tier.
pub fn wa_tier(id: &str) -> &'static str {
    if id == "quality-rtx50" {
        "rtx50"
    } else {
        "rtx2040"
    }
}

/// `Ga` — gpu tier → module id.
pub fn ga_module(tier: &str) -> &'static str {
    if tier == "rtx50" {
        "quality-rtx50"
    } else {
        "quality-rtx2040"
    }
}

pub fn vt_label(id: &str) -> (&'static str, &'static str) {
    if id == "quality-rtx50" {
        ("画质包 · RTX 50 系", "Gói đồ họa · RTX 50")
    } else {
        ("画质包 · RTX 20/30/40 及其他显卡", "Gói đồ họa · RTX 20/30/40 và các dòng khác")
    }
}

fn xe_err() -> P {
    P::new(
        "integrity",
        "这不是有效的工具箱组件包（.sppack），或者文件已损坏。请重新下载。",
        "Tệp không phải gói thành phần (.sppack) hợp lệ hoặc đã bị hỏng. Hãy tải lại.",
    )
}

fn sn_err() -> P {
    P::new(
        "integrity",
        "这不是有效的画质包，或者文件已损坏。请从「软件更新」页或夸克网盘重新下载。",
        "Đây không phải gói đồ họa hợp lệ hoặc tệp đã hỏng. Hãy tải lại trong mục Cập nhật.",
    )
}

// ---------- .sppack reader (Li) ----------

#[derive(Debug, Clone)]
pub struct PackEntryMeta {
    pub component: String,
    pub name: String,
    pub sha256: String,
    pub size: u64,
    pub offset: u64,
}

#[derive(Debug, Clone)]
pub struct PackHeader {
    pub product: String,
    pub id: String,
    pub version: String,
    pub edition: Option<String>,
    pub entries: Vec<PackEntryMeta>,
    pub from: Option<String>,
    pub target_files: Option<Vec<PackTargetFile>>,
}

#[derive(Debug, Clone)]
pub struct PackTargetFile {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

fn name_ok(name: &str) -> bool {
    // gE: no leading slash, no .. segments, no forbidden chars, 1-400
    if name.is_empty() || name.len() > 400 || name.starts_with('/') || name.starts_with('\\') {
        return false;
    }
    if name.chars().any(|c| "\\:*?\"<>|\0".contains(c)) {
        return false;
    }
    for seg in name.split('/') {
        if seg == "." || seg == ".." || seg.is_empty() {
            return false;
        }
    }
    true
}

fn parse_header(v: &Value) -> Option<PackHeader> {
    let obj = v.as_object()?;
    if obj.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) {
        return None;
    }
    let product = obj.get("product")?.as_str()?;
    if !["sp-module", "sp-filters", "sp-filters-patch"].contains(&product) {
        return None;
    }
    let id = obj.get("id")?.as_str()?;
    let idre = regex::Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").unwrap();
    if !idre.is_match(id) {
        return None;
    }
    let version = obj.get("version")?.as_str()?;
    if !regex::Regex::new(r"^\d{1,6}\.\d{1,6}\.\d{1,6}$").unwrap().is_match(version) {
        return None;
    }
    let entries_arr = obj.get("entries")?.as_array()?;
    if entries_arr.len() > 100_000 {
        return None;
    }
    let mut entries = Vec::new();
    for e in entries_arr {
        let eo = e.as_object()?;
        let component = eo.get("component")?.as_str()?;
        if !["dlss5", "filters"].contains(&component) {
            return None;
        }
        let name = eo.get("name")?.as_str()?;
        if !name_ok(name) {
            return None;
        }
        let sha256 = eo.get("sha256")?.as_str()?;
        if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
            return None;
        }
        let size = eo.get("size")?.as_u64()?;
        if size > 2 * 1024 * 1024 * 1024 {
            return None;
        }
        let offset = eo.get("offset")?.as_u64()?;
        entries.push(PackEntryMeta {
            component: component.to_string(),
            name: name.to_string(),
            sha256: sha256.to_string(),
            size,
            offset,
        });
    }
    // superRefine: non-patch products need at least 1 entry
    if product != "sp-filters-patch" && entries.is_empty() {
        return None;
    }
    // edition: presets/full optional (filter packs)
    let edition = match obj.get("edition") {
        None => None,
        Some(x) if x.as_str() == Some("presets") || x.as_str() == Some("full") => Some(x.as_str().unwrap().to_string()),
        Some(_) => return None,
    };
    // patch metadata: `from` version + targetFiles[] (sp-filters-patch only).
    let from = match obj.get("from") {
        None => None,
        Some(x) => {
            let f = x.as_str()?;
            if !regex::Regex::new(r"^\d{1,6}\.\d{1,6}\.\d{1,6}$").unwrap().is_match(f) {
                return None;
            }
            Some(f.to_string())
        }
    };
    let target_files = match obj.get("targetFiles") {
        None => None,
        Some(x) => {
            let arr = x.as_array()?;
            if arr.is_empty() || arr.len() > 20_000 {
                return None;
            }
            let mut out = Vec::new();
            for t in arr {
                let to = t.as_object()?;
                let name = to.get("name")?.as_str()?;
                let sha256 = to.get("sha256")?.as_str()?;
                if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
                    return None;
                }
                let size = to.get("size")?.as_u64()?;
                out.push(PackTargetFile { name: name.to_string(), sha256: sha256.to_string(), size });
            }
            Some(out)
        }
    };
    // superRefine: patches require from + targetFiles
    if product == "sp-filters-patch" && (from.is_none() || target_files.is_none()) {
        return None;
    }
    Some(PackHeader { product: product.to_string(), id: id.to_string(), version: version.to_string(), edition, entries, from, target_files })
}

pub struct Sppack {
    pub path: PathBuf,
    pub header: PackHeader,
    pub data_start: u64,
}

impl Sppack {
    pub fn open(path: &Path) -> PR<Sppack> {
        let data = std::fs::read(path).map_err(|_| xe_err())?;
        Self::parse(path, &data)
    }

    pub fn parse(path: &Path, data: &[u8]) -> PR<Sppack> {
        if data.len() < 12 || &data[..8] != PACK_MAGIC {
            return Err(xe_err());
        }
        let hlen = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as u64;
        if hlen < 2 || hlen > PACK_HEADER_CAP || 12 + hlen > data.len() as u64 {
            return Err(xe_err());
        }
        let htext = std::str::from_utf8(&data[12..12 + hlen as usize]).map_err(|_| xe_err())?;
        let hjson: Value = serde_json::from_str(htext).map_err(|_| xe_err())?;
        let header = parse_header(&hjson).ok_or_else(xe_err)?;
        let data_start = 12 + hlen;
        let mut seen = std::collections::HashSet::new();
        for e in &header.entries {
            let key = format!("{}/{}", e.component, e.name).to_lowercase();
            if !seen.insert(key) || data_start + e.offset + e.size > data.len() as u64 {
                return Err(xe_err());
            }
        }
        Ok(Sppack { path: path.to_path_buf(), header, data_start })
    }

    pub fn entries(&self, component: &str) -> Vec<&PackEntryMeta> {
        self.header.entries.iter().filter(|e| e.component == component).collect()
    }

    pub fn find(&self, component: &str, name: &str) -> Option<&PackEntryMeta> {
        self.header.entries.iter().find(|e| e.component == component && e.name == name)
    }

    fn entry_bytes(&self, e: &PackEntryMeta) -> PR<Vec<u8>> {
        let data = std::fs::read(&self.path).map_err(|_| xe_err())?;
        let start = (self.data_start + e.offset) as usize;
        let end = start + e.size as usize;
        if end > data.len() {
            return Err(xe_err());
        }
        Ok(data[start..end].to_vec())
    }

    pub fn hash_entry(&self, e: &PackEntryMeta) -> PR<String> {
        use sha2::Digest;
        let bytes = self.entry_bytes(e)?;
        Ok(sha2::Sha256::digest(&bytes).iter().map(|x| format!("{:02x}", x)).collect())
    }

    /// `verifyAll` — every entry hash must match; progress(done, total).
    pub fn verify_all(&self, mut progress: impl FnMut(u64, u64)) -> PR<()> {
        let total = self.header.entries.len() as u64;
        let mut done = 0u64;
        for e in &self.header.entries {
            if self.hash_entry(e)? != e.sha256 {
                return Err(xe_err());
            }
            done += 1;
            progress(done, total);
        }
        Ok(())
    }

    /// `extract` — copy one entry to dest atomically, hash-verified.
    pub fn extract(&self, component: &str, name: &str, dest: &Path) -> PR<()> {
        let e = self.find(component, name).ok_or_else(xe_err)?;
        let bytes = self.entry_bytes(e)?;
        if let Some(par) = dest.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        let tmp = dest.parent().unwrap_or(dest).join(format!(".sp-{}.tmp", uuid_hex()));
        let result = (|| -> PR<()> {
            std::fs::write(&tmp, &bytes).map_err(|e2| P::new("io", e2.to_string(), e2.to_string()))?;
            use sha2::Digest;
            let h: String = sha2::Sha256::digest(&bytes).iter().map(|x| format!("{:02x}", x)).collect();
            if h != e.sha256 {
                return Err(xe_err());
            }
            std::fs::rename(&tmp, dest).map_err(|e2| P::new("io", e2.to_string(), e2.to_string()))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }
}

fn uuid_hex() -> String {
    use sha2::Digest;
    use std::time::{SystemTime, UNIX_EPOCH};
    static CTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seed = format!("{}-{}-{}", t, CTR.fetch_add(1, std::sync::atomic::Ordering::Relaxed), std::process::id());
    let h = sha2::Sha256::digest(seed.as_bytes());
    h[..16].iter().map(|x| format!("{:02x}", x)).collect()
}

/// sppack writer for fixtures/tests.
pub fn write_sppack(path: &Path, product: &str, id: &str, version: &str, entries: &[(&str, &str, &[u8])]) {
    let mut metas = Vec::new();
    let mut blob = Vec::new();
    for (component, name, data) in entries {
        use sha2::Digest;
        let sha: String = sha2::Sha256::digest(data).iter().map(|x| format!("{:02x}", x)).collect();
        metas.push(json!({"component": component, "name": name, "sha256": sha, "size": data.len(), "offset": blob.len()}));
        blob.extend_from_slice(data);
    }
    let header = json!({"schemaVersion": 1, "product": product, "id": id, "version": version, "entries": metas});
    let hbytes = serde_json::to_string(&header).unwrap().into_bytes();
    let mut out = Vec::new();
    out.extend_from_slice(PACK_MAGIC);
    out.extend_from_slice(&(hbytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&hbytes);
    out.extend_from_slice(&blob);
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    std::fs::write(path, out).unwrap();
}

// ---------- quality-pack validation (Ka) ----------

/// `Ka` — dlss5 entries must exist, contain the required 4 files and exactly
/// one non-fg-stats addon64.
pub fn ka_validate(entries: &[super::dlss5::PackEntry]) -> PR<()> {
    if entries.is_empty() {
        return Err(sn_err());
    }
    let names: std::collections::HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    for req in ["game/dxgi.dll", "game/nvngx_dlssnr.dll", "game/fg-stats.addon64", "game/ReShade.ini"] {
        if !names.contains(req) {
            return Err(sn_err());
        }
    }
    let addon_re = regex::Regex::new(r"(?i)^game/[^/]+\.addon64$").unwrap();
    if entries.iter().filter(|e| addon_re.is_match(&e.name) && e.name != "game/fg-stats.addon64").count() != 1 {
        return Err(sn_err());
    }
    Ok(())
}

/// `Yr` — pack-file store over Sppack, implementing the wh PackStore trait.
pub struct SppackStore<'a> {
    pub pack: &'a Sppack,
}

impl super::dlss5::PackStore for SppackStore<'_> {
    fn entries(&self, component: &str) -> Option<Vec<super::dlss5::PackEntry>> {
        let es = self.pack.entries(component);
        if es.is_empty() {
            return None;
        }
        Some(es.iter().map(|e| super::dlss5::PackEntry { name: e.name.clone(), sha256: e.sha256.clone(), size: e.size }).collect())
    }

    fn extract(&self, component: &str, name: &str, dest: &Path) -> PR<()> {
        if self.pack.find(component, name).is_none() {
            let (zh, en) = missing_payload_texts(component);
            return Err(P::new("missing-payload", zh, en));
        }
        self.pack.extract(component, name, dest)
    }
}

// ---------- FQ registry ----------

pub struct ModuleInfo {
    pub id: String,
    pub version: String,
    pub source: &'static str, // installed | stage
    pub size: u64,
    /// path of the .sppack when source == installed
    pub pack_path: Option<PathBuf>,
    /// stage root when source == stage
    pub stage_path: Option<PathBuf>,
}

pub struct ModuleRegistry {
    pub dir: PathBuf,
    pub bundled_dir: Option<PathBuf>,
    pub stage_dir: Option<PathBuf>,
}

fn is_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_file()).unwrap_or(false)
}

impl ModuleRegistry {
    /// `openPack` — validate a .sppack for id; None when unreadable/invalid.
    pub fn open_pack(&self, path: &Path, id: &str) -> Option<(Sppack, u64)> {
        if !is_file(path) {
            return None;
        }
        let pack = Sppack::open(path).ok()?;
        if pack.header.product != "sp-module" || pack.header.id != id {
            return None;
        }
        // Ka validation over dlss5 entries
        let es: Vec<super::dlss5::PackEntry> = pack.entries("dlss5").iter().map(|e| super::dlss5::PackEntry { name: e.name.clone(), sha256: e.sha256.clone(), size: e.size }).collect();
        if ka_validate(&es).is_err() {
            return None;
        }
        let size = std::fs::metadata(path).ok()?.len();
        Some((pack, size))
    }

    /// `installed` — the newer of userData copy and bundled copy.
    pub fn installed(&self, id: &str) -> Option<ModuleInfo> {
        let user = self.open_pack(&self.dir.join(module_file_name(id)), id);
        let bundled = self.bundled_dir.as_ref().and_then(|bd| self.open_pack(&bd.join(module_file_name(id)), id));
        let pick = |pack: &Sppack, size: u64, path: &Path| ModuleInfo {
            id: id.to_string(),
            version: pack.header.version.clone(),
            source: "installed",
            size,
            pack_path: Some(path.to_path_buf()),
            stage_path: None,
        };
        match (user, bundled) {
            (Some((up, us)), Some((bp, bs))) => {
                if crate::catalog::semver_cmp(&bp.header.version, &up.header.version) > 0 {
                    Some(pick(&bp, bs, &self.bundled_dir.as_ref().unwrap().join(module_file_name(id))))
                } else {
                    Some(pick(&up, us, &self.dir.join(module_file_name(id))))
                }
            }
            (Some((up, us)), None) => Some(pick(&up, us, &self.dir.join(module_file_name(id)))),
            (None, Some((bp, bs))) => Some(pick(&bp, bs, &self.bundled_dir.as_ref().unwrap().join(module_file_name(id)))),
            (None, None) => None,
        }
    }

    /// `staged` — unpacked stage dir `<stageDir>/<id>` with module.json.
    pub fn staged(&self, id: &str) -> Option<ModuleInfo> {
        let sd = self.stage_dir.as_ref()?;
        let root = sd.join(id);
        if !root.is_dir() {
            return None;
        }
        let mtext = std::fs::read_to_string(root.join("module.json")).ok()?;
        let mv: Value = serde_json::from_str(&mtext).ok()?;
        if mv.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) || mv.get("id").and_then(|x| x.as_str()) != Some(id) {
            return None;
        }
        let version = mv.get("version")?.as_str()?.to_string();
        if !regex::Regex::new(r"^\d{1,6}\.\d{1,6}\.\d{1,6}$").unwrap().is_match(&version) {
            return None;
        }
        // validate the dlss5 component (Ka over the mQ dir store)
        let store = super::dlss5::DirPackStore { root: root.clone() };
        let entries = super::dlss5::PackStore::entries(&store, "dlss5")?;
        if ka_validate(&entries).is_err() {
            return None;
        }
        let size: u64 = entries.iter().map(|e| e.size).sum();
        Some(ModuleInfo { id: id.to_string(), version, source: "stage", size, pack_path: None, stage_path: Some(root) })
    }

    /// `locate` — installed first, then staged.
    pub fn locate(&self, id: &str) -> Option<ModuleInfo> {
        self.installed(id).or_else(|| self.staged(id))
    }

    /// `list` — every located module id.
    pub fn list(&self) -> Vec<ModuleInfo> {
        MODULE_IDS.iter().filter_map(|id| self.locate(id)).collect()
    }

    /// `importFile` — validate + verify + copy into dir atomically. Returns id.
    pub fn import_file(&self, src: &Path, mut progress: impl FnMut(u64, u64)) -> PR<String> {
        let pack = Sppack::open(src)?;
        if pack.header.product == "sp-filters" {
            return Err(P::new("unsupported", "这是滤镜包，请在「ReShade 滤镜」页导入。", "Đây là gói bộ lọc — hãy nhập ở mục Bộ lọc."));
        }
        if pack.header.product != "sp-module" || !MODULE_IDS.contains(&pack.header.id.as_str()) {
            return Err(sn_err());
        }
        let es: Vec<super::dlss5::PackEntry> = pack.entries("dlss5").iter().map(|e| super::dlss5::PackEntry { name: e.name.clone(), sha256: e.sha256.clone(), size: e.size }).collect();
        ka_validate(&es)?;
        pack.verify_all(&mut progress)?;
        let id = pack.header.id.clone();
        let dst = self.dir.join(module_file_name(&id));
        let part = self.dir.join(format!(".import-{}.part", &uuid_hex()[..8]));
        let _ = std::fs::create_dir_all(&self.dir);
        let result = (|| -> PR<()> {
            std::fs::copy(src, &part).map_err(|e| P::new("io", e.to_string(), e.to_string()))?;
            // verify the copy end-to-end before renaming into place
            Sppack::open(&part)?.verify_all(|_, _| {})?;
            std::fs::rename(&part, &dst).map_err(|e| P::new("io", e.to_string(), e.to_string()))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result.map(|_| id)
    }

    /// `remove` — delete the installed pack file (trash handled by caller).
    pub fn remove_path(&self, id: &str) -> Option<PathBuf> {
        let p = self.dir.join(module_file_name(id));
        if is_file(&p) {
            Some(p)
        } else {
            None
        }
    }

    /// `cleanTemp` — remove interrupted imports/downloads.
    pub fn clean_temp(&self) {
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            let re = regex::Regex::new(r"(?i)^\.import-[a-f0-9]{8}\.part$|\.download$").unwrap();
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if re.is_match(&name) {
                    if ent.path().is_dir() {
                        let _ = std::fs::remove_dir_all(ent.path());
                    } else {
                        let _ = std::fs::remove_file(ent.path());
                    }
                }
            }
        }
    }
}

// ---------- MS-level orchestration ----------

/// `tiers` — tiers of the currently located modules.
pub fn tiers(reg: &ModuleRegistry) -> Vec<&'static str> {
    reg.list().iter().map(|m| wa_tier(&m.id)).collect()
}

/// `activeTier` — config.gpuPack when downloaded, else gpu detection, else first.
pub fn active_tier(reg: &ModuleRegistry, config_gpu_pack: Option<&str>, detected: Option<&str>) -> Option<&'static str> {
    let have = tiers(reg);
    if let Some(c) = config_gpu_pack {
        let tier = if c == "rtx50" { "rtx50" } else { "rtx2040" };
        if have.contains(&tier) && (c == "rtx50" || c == "rtx2040") {
            return Some(tier);
        }
    }
    if let Some(d) = detected {
        let tier = if d == "rtx50" { "rtx50" } else { "rtx2040" };
        if have.contains(&tier) {
            return Some(tier);
        }
    }
    have.first().copied()
}

/// `SS` — writeability probe with verbatim error.
pub fn ss_probe(dir: &Path) -> PR<()> {
    let probe = dir.join(".write-probe");
    let ok = (|| {
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&probe, "").ok()?;
        std::fs::remove_file(&probe).ok()?;
        Some(())
    })();
    if ok.is_none() {
        return Err(P::new(
            "io",
            format!("工具箱目录不能写入（{}）。请把工具箱放到非系统目录（如 D:\\Games）后再下载。", dir.display()),
            format!("Không ghi được vào thư mục launcher ({}). Hãy chuyển launcher ra khỏi thư mục hệ thống (ví dụ D:\\Games) rồi tải lại.", dir.display()),
        ));
    }
    Ok(())
}

/// `ue` — MB formatting for progress labels.
pub fn ue_mb(bytes: u64) -> String {
    let mb = bytes as f64 / 1048576.0;
    if bytes < 10 * 1048576 {
        format!("{:.1}", mb)
    } else {
        format!("{:.0}", mb)
    }
}

pub struct DownloadOutcome {
    pub file: PathBuf,
    pub module_id: String,
}

/// `updates.download` — fetch offer.path into dest_file with size+sha256
/// verification (net.rs adds resume + retries on top of Electron's
/// single-shot stream — a declared robustness deviation).
pub fn download_offer(
    offer: &crate::catalog::CatalogEntry,
    base: &str,
    dest_file: &Path,
    _dest_is_file: bool,
    cancel: &crate::net::CancelToken,
    on_progress: impl FnMut(u64, u64) + Send + 'static,
) -> PR<PathBuf> {
    let dst = dest_file.to_path_buf();
    let url = resolve_offer_url(base, &offer.path)?;
    let mut opts = crate::net::DownloadOpts::new(url, &dst);
    opts.expected_size = offer.size.max(0) as u64;
    opts.expected_sha256 = if offer.sha256.is_empty() { None } else { Some(offer.sha256.clone()) };
    opts.cancel = cancel.clone();
    let total = offer.size.max(0) as u64;
    // net::download invokes the callback synchronously on the calling
    // thread; the Send bound on its progress type is an artifact of other
    // callers. This wrapper is sound here because the closure never crosses
    // a thread boundary in this call path.
    let cell = std::sync::Mutex::new(on_progress);
    opts.progress = Some(Box::new(move |done, _t| {
        if let Ok(mut f) = cell.lock() {
            (f)(done, total);
        }
    }));
    match crate::net::download(&opts) {
        Ok(_) => Ok(dst),
        Err(e) => {
            if cancel.is_cancelled() || e == "cancelled" {
                Err(P::new("cancelled", "下载已取消。", "Đã hủy tải."))
            } else if e.contains("sha256") || e.contains("hash") {
                Err(P::new("integrity", "下载的文件校验失败，请重试或从夸克网盘下载。", "Tệp tải về không qua được kiểm tra toàn vẹn. Hãy thử tải lại."))
            } else {
                Err(P::new("network", "下载中断，请检查网络后重试，或从夸克网盘下载。", "Quá trình tải bị gián đoạn. Hãy kiểm tra mạng và thử lại."))
            }
        }
    }
}

/// AQ.url() — offer paths resolve relative to base, same-host https enforced
/// (except loopback fixture hosts, which net.rs already allows only when
/// explicitly permitted).
pub fn resolve_offer_url(base: &str, path: &str) -> PR<String> {
    let joined = if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else {
        format!("{}{}", base, path.trim_start_matches('/'))
    };
    let va = || P::new("network", "无法连接更新服务器或更新数据无效。请稍后重试。", "Could not reach the update server, or the update data is invalid. Try again later.");
    let bu = urlsplit(base);
    let uu = urlsplit(&joined);
    match (bu, uu) {
        (Some((bscheme, bhost)), Some((uscheme, uhost))) => {
            let loopback = uhost.starts_with("127.0.0.1") || uhost == "localhost" || uhost.starts_with("[::1]");
            if uscheme != "https" && !loopback {
                return Err(va());
            }
            if uhost != bhost && !loopback {
                return Err(va());
            }
            Ok(joined)
        }
        _ => Err(va()),
    }
}

fn urlsplit(u: &str) -> Option<(String, String)> {
    let pos = u.find("://")?;
    let scheme = u[..pos].to_lowercase();
    let rest = &u[pos + 3..];
    let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    Some((scheme, host))
}

/// checkModules offer computation `_d` — reuse the read-side implementation
/// shape; state machine identical.
pub fn check_modules_offers(catalog: &crate::catalog::Catalog, installed: &[ModuleInfo], app_version: &str) -> Value {
    let inst: Vec<crate::catalog::InstalledModule> = installed.iter().map(|m| crate::catalog::InstalledModule { id: m.id.clone(), version: m.version.clone() }).collect();
    crate::catalog::module_offers(catalog, &inst, app_version, &MODULE_IDS)
}
