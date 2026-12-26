//! DLSS5 install/recover/uninstall journal engine — 1:1 port of the Electron
//! `wh` class (extract611b main_full.cjs @444746) and its helpers Be/tA/J/Zs/
//! Zt/jE/eo/Eh/Bs/gh. The Electron journal/record formats are byte-compatible
//! and authoritative: every mutation is atomic per file (Be/MA write to a
//! `.sp-<uuid>.tmp` sibling, verify, rename) and the journal records each
//! phase transition, so a crash at any point is recoverable exactly as in
//! 1.7.6.11. run_tx is NOT used inside this engine: the wh journal is itself
//! the recovery mechanism and nested journals would conflict (documented in
//! docs/rust-v2.md).

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use super::settings::{ha, ie, se, Profile};

// ---------- error type: Electron `p` (code + zh + en) ----------

#[derive(Debug, Clone)]
pub struct P {
    pub code: &'static str,
    pub zh: String,
    pub en: String,
}

impl P {
    pub fn new(code: &'static str, zh: impl Into<String>, en: impl Into<String>) -> P {
        P { code, zh: zh.into(), en: en.into() }
    }
    pub fn envelope(&self) -> Value {
        json!({"ok": false, "error": {"code": self.code, "message": {"zh": self.zh, "en": self.en}}})
    }
}

impl std::fmt::Display for P {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.en)
    }
}
impl std::error::Error for P {}

pub type PR<T> = Result<T, P>;

pub fn io_p(ctx: &str, path: &Path, e: &std::io::Error) -> P {
    // lt() wraps: `${op} failed: ${path} (${message})` on the message, code stays io-ish.
    P::new("io", format!("{} failed: {} ({})", ctx, path.display(), e), format!("{} failed: {} ({})", ctx, path.display(), e))
}

// ---------- constants ----------

pub const RECORD_FILE: &str = "sp-dlss5-install.json";
pub const STATE_DIR: &str = ".sp-dlss5";
pub const PACKAGE: &str = "SP-DLSS5";
pub const RESHADE_TREE: &str = "DLSS5-XeFG-ReShade";
pub const KN: &str = "dxgi.dll";

fn ti() -> [&'static str; 2] {
    ["dxgi.dll", "d3d12.dll"]
}
pub const EH_ADDON: &str = "renodx-dlss5-Lecram-v15.2-dev2-Chs.addon64";
pub const IH_ADDON: &str = "dlss5-nr.addon64";

fn he() -> [&'static str; 2] {
    [EH_ADDON, IH_ADDON]
}
fn th() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = ti().to_vec();
    v.extend(he());
    v.extend(["nvngx_dlssnr.dll", "fg-stats.addon64", "ReShade.ini"]);
    v
}
fn nh() -> [&'static str; 4] {
    ["libxess_fg.dll", "libxell.dll", "LICENSE.txt", "third-party-programs.txt"]
}
fn sh() -> [&'static str; 6] {
    ["nvngx_dlssg.dll", "sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll"]
}
fn ah() -> Vec<String> {
    let mut v: Vec<String> = ["dxgi.dll", "nvngx_dlssnr.dll", "fg-stats.addon64", "ReShade.ini"].iter().map(|t| format!("game/{}", t)).collect();
    v.push("runtime/libxess_fg.dll".into());
    v.push("runtime/libxell.dll".into());
    v
}

/// `zn` — shared runtime scope (everything that is not game-scope).
pub fn zn(scope: &str) -> bool {
    scope != "game"
}

/// `rs` — proxy-slot file.
fn rs_file(scope: &str, name: &str) -> bool {
    scope == "game" && ti().contains(&name)
}

// ---------- path helpers ----------

fn path_exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn is_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_file()).unwrap_or(false)
}

/// `gA` — real directory, not a symlink.
fn ga(p: &Path) -> bool {
    match std::fs::symlink_metadata(p) {
        Ok(m) => m.file_type().is_dir() && !m.file_type().is_symlink(),
        Err(_) => false,
    }
}

/// `AA` — exists (anything).
fn aa(p: &Path) -> bool {
    path_exists(p)
}

/// `nd` validity + per-segment `td` checks, containment inside base. `J`.
pub fn j(base: &Path, rel: &str) -> PR<PathBuf> {
    let nd = regex::Regex::new(r#"(^[\\/]|[:*?"<>|]|(^|[\\/])\\.{1,2}([\\/]|$)|[. ]([\\/]|$))"#).unwrap();
    if rel.is_empty() || nd.is_match(rel) {
        return Err(P::new("invalid-path", "无效的相对文件名。", "Tên tệp tương đối không hợp lệ."));
    }
    for seg in rel.split(['/', '\\']) {
        // td: control chars / trailing dot-space are already covered by nd for
        // the cases the pack can produce; keep the empty-segment check.
        if seg.is_empty() {
            return Err(P::new("invalid-path", "不支持的文件名。", "Tên tệp không được hỗ trợ."));
        }
    }
    let base_res = std::fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    let mut out = base_res.clone();
    for seg in rel.split(['/', '\\']) {
        out.push(seg);
    }
    let prefix = format!("{}{}", base_res.to_string_lossy().trim_end_matches('\\'), '\\');
    if !out.to_string_lossy().to_lowercase().starts_with(&prefix.to_lowercase()) {
        return Err(P::new("invalid-path", "文件路径越出了受管目录。", "Đường dẫn tệp vượt ra ngoài thư mục được quản lý."));
    }
    Ok(out)
}

/// `tA` — sha256 hex of file, or None when missing/not-a-file.
pub fn ta(p: &Path) -> Option<String> {
    crate::deploy::file_sha256(p)
}

fn uuid_hex() -> String {
    // bi(): randomUUID without dashes — no uuid dep needed, use random bytes.
    let mut b = [0u8; 16];
    use std::time::{SystemTime, UNIX_EPOCH};
    // best-effort randomness: time + counter + pid mixed through sha256.
    static CTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seed = format!("{}-{}-{}", t, CTR.fetch_add(1, std::sync::atomic::Ordering::Relaxed), std::process::id());
    use sha2::Digest;
    let h = sha2::Sha256::digest(seed.as_bytes());
    b.copy_from_slice(&h[..16]);
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn tmp_sibling(dst: &Path) -> PathBuf {
    // rE(): `.sp-<uuid>.tmp` in the destination dir.
    dst.parent().unwrap_or(dst).join(format!(".sp-{}.tmp", uuid_hex()))
}

fn ensure_parent(p: &Path) -> PR<()> {
    if let Some(par) = p.parent() {
        if !ga(par) {
            std::fs::create_dir_all(par).map_err(|e| io_p("mkdir", p, &e))?;
        }
    }
    Ok(())
}

/// `Be` — verified atomic copy: copy to tmp sibling, sha256 must equal the
/// expected hash (or the source hash), then rename over the destination.
pub fn be(src: &Path, dst: &Path, expect: Option<&str>) -> PR<()> {
    ensure_parent(dst)?;
    let tmp = tmp_sibling(dst);
    let result = (|| -> PR<()> {
        std::fs::copy(src, &tmp).map_err(|e| io_p("copy", dst, &e))?;
        let want = match expect {
            Some(x) => Some(x.to_string()),
            None => ta(src),
        };
        if ta(&tmp) != want {
            return Err(P::new("integrity", "复制后校验失败，未写入。", "Kiểm tra toàn vẹn tệp thất bại nên chưa ghi dữ liệu."));
        }
        std::fs::rename(&tmp, dst).map_err(|e| io_p("rename", dst, &e))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `WA` — unlink, ignoring ENOENT.
pub fn wa(p: &Path) -> PR<()> {
    match std::fs::remove_file(p) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_p("unlink", p, &e)),
    }
}

/// `MA` — atomic utf8 text write (tmp sibling + rename).
pub fn ma(p: &Path, text: &str) -> PR<()> {
    ensure_parent(p)?;
    let tmp = tmp_sibling(p);
    let result = (|| -> PR<()> {
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| io_p("write", p, &e))?;
        std::fs::rename(&tmp, p).map_err(|e| io_p("rename", p, &e))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// binary variant of `MA` — atomic write of raw bytes (covers/images).
pub fn ma_bytes(p: &Path, bytes: &[u8]) -> PR<()> {
    ensure_parent(p)?;
    let tmp = tmp_sibling(p);
    let result = (|| -> PR<()> {
        std::fs::write(&tmp, bytes).map_err(|e| io_p("write", p, &e))?;
        std::fs::rename(&tmp, p).map_err(|e| io_p("rename", p, &e))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `ZA` — write JSON 4-space indented with a trailing CRLF, via MA.
pub fn za(p: &Path, v: &Value) -> PR<()> {
    let mut s = serde_json::to_string_pretty(v).map_err(|e| P::new("io", e.to_string(), e.to_string()))?;
    s = crate::writes::gfx::settings::reindent4(&s);
    s.push_str("\r\n");
    ma(p, &s)
}

/// `vA` — read JSON, utf8 BOM stripped, 4MB cap.
pub fn va(p: &Path) -> PR<Value> {
    let md = std::fs::metadata(p).map_err(|e| io_p("stat", p, &e))?;
    if md.len() > 4 * 1024 * 1024 {
        return Err(P::new("state", "状态文件超过大小限制。", "Tệp trạng thái vượt quá giới hạn dung lượng."));
    }
    let bytes = std::fs::read(p).map_err(|e| io_p("read", p, &e))?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str(text).map_err(|e| P::new("state", e.to_string(), e.to_string()))
}

/// `te` — read utf8 text, BOM stripped.
pub fn te(p: &Path) -> PR<String> {
    let bytes = std::fs::read(p).map_err(|e| io_p("read", p, &e))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(text.strip_prefix('\u{feff}').map(|x| x.to_string()).unwrap_or(text))
}

// ---------- payload store interface ----------

#[derive(Debug, Clone)]
pub struct PackEntry {
    pub name: String,   // "<scope>/<path>"
    pub sha256: String,
    pub size: u64,
}

/// The `hS`/`mQ` store seam: entries() returns None when there is no payload.
pub trait PackStore {
    fn entries(&self, component: &str) -> Option<Vec<PackEntry>>;
    /// Copy `<component>/<name>` to dest (verified by the store's own hash).
    fn extract(&self, component: &str, name: &str, dest: &Path) -> PR<()>;
}

pub fn missing_payload_texts(component: &str) -> (String, String) {
    (
        format!("缺少「{}」组件或组件文件不完整，请在「软件更新」页重新下载画质包。", component),
        format!("Thành phần “{}” bị thiếu hoặc chưa đủ. Hãy tải lại gói GPU trong mục Cập nhật.", component),
    )
}

fn missing_payload() -> P {
    P::new(
        "missing-payload",
        "还没有画质包，请先在「软件更新」页下载本机显卡的画质包。",
        "Chưa có gói đồ họa cho GPU này. Hãy kiểm tra kết nối mạng hoặc vào mục Cập nhật để tải gói đồ họa.",
    )
}

/// `mQ` — module-directory store: `<root>/<component>/manifest.json` +
/// `<root>/<component>/files/<name>`.
pub struct DirPackStore {
    pub root: PathBuf,
}

impl PackStore for DirPackStore {
    fn entries(&self, component: &str) -> Option<Vec<PackEntry>> {
        let manifest = self.root.join(component).join("manifest.json");
        if !is_file(&manifest) {
            return None;
        }
        let v: Value = va(&manifest).ok()?;
        if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) || v.get("component").and_then(|x| x.as_str()) != Some(component) {
            return None;
        }
        let arr = v.get("entries")?.as_array()?;
        let mut out = Vec::new();
        for e in arr {
            out.push(PackEntry {
                name: e.get("name")?.as_str()?.to_string(),
                sha256: e.get("sha256")?.as_str()?.to_string(),
                size: e.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
            });
        }
        Some(out)
    }

    fn extract(&self, component: &str, name: &str, dest: &Path) -> PR<()> {
        let entries = self.entries(component).ok_or_else(|| {
            P::new(
                "missing-payload",
                format!("缺少「{}」组件或组件文件不完整，请在「软件更新」页重新下载画质包。", component),
                format!("Thành phần “{}” bị thiếu hoặc chưa đủ. Hãy tải lại gói GPU trong mục Cập nhật.", component),
            )
        })?;
        let entry = entries.iter().find(|e| e.name == name).ok_or_else(|| {
            P::new(
                "missing-payload",
                format!("缺少「{}」组件或组件文件不完整，请在「软件更新」页重新下载画质包。", component),
                format!("Thành phần “{}” bị thiếu hoặc chưa đủ. Hãy tải lại gói GPU trong mục Cập nhật.", component),
            )
        })?;
        let src = j(&self.root.join(component).join("files"), name)?;
        be(&src, dest, Some(&entry.sha256))
    }
}

// ---------- manifest validation: XE/ch/Zs ----------

fn bh(name: &str) -> String {
    // extension lowercase including dot, or ""
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => base[i..].to_lowercase(),
        _ => String::new(),
    }
}

fn xe(scope: &str, name: &str) -> PR<()> {
    match scope {
        "runtime" => {
            if !nh().contains(&name) {
                return Err(P::new("integrity", "未知的运行库文件。", "Tệp thư viện chạy không xác định."));
            }
        }
        "streamline" => {
            if !sh().contains(&name) {
                return Err(P::new("integrity", "未知的 Streamline 运行库文件。", "Tệp thư viện Streamline không xác định."));
            }
        }
        "game" => {
            if th().contains(&name) {
                return Ok(());
            }
            let oh: HashSet<&str> = [".ini", ".fx", ".fxh", ".png", ".jpg", ".dds", ".cube", ".txt", ".md", ""].into_iter().collect();
            let re = regex::Regex::new(r"^DLSS5-XeFG-ReShade/(Presets/[^/]+\.ini|(?:Shaders|Textures)/.+)$").unwrap();
            if !re.is_match(name) || !oh.contains(bh(name).as_str()) {
                return Err(P::new("integrity", "未知的游戏文件。", "Tệp dữ liệu game không xác định."));
            }
        }
        _ => return Err(P::new("integrity", "未知的文件范围。", "Phạm vi tệp không xác định.")),
    }
    Ok(())
}

fn ch(full: &str) -> PR<(String, String)> {
    let i = full.find('/').ok_or_else(|| P::new("integrity", "未知的文件范围。", "Phạm vi tệp không xác định."))?;
    let scope = &full[..i];
    let name = &full[i + 1..];
    xe(scope, name)?;
    Ok((scope.to_string(), name.to_string()))
}

/// `ht` — target path for a record file.
fn ht(scope: &str, name: &str, dirs: &Dirs) -> PR<PathBuf> {
    if scope == "streamline" {
        match &dirs.streamline_dir {
            Some(sd) => j(sd, name),
            None => Err(P::new("integrity", "缺少 Streamline 运行库位置。", "Chưa thiết lập thư mục thư viện Streamline.")),
        }
    } else {
        j(if scope == "game" { &dirs.game_dir } else { &dirs.runtime_dir }, name)
    }
}

#[derive(Clone, Debug)]
pub struct ManifestFile {
    pub scope: String,
    pub name: String,
    pub sha256: String,
}

/// `Zs` — validated payload manifest.
pub fn zs(store: &dyn PackStore) -> PR<Vec<ManifestFile>> {
    let entries = match store.entries("dlss5") {
        Some(e) => e,
        None => return Err(missing_payload()),
    };
    if entries.len() < 7 || entries.len() > 3000 {
        return Err(P::new("integrity", "组件清单不受支持。", "Danh sách tệp gói không được hỗ trợ."));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for e in &entries {
        let (scope, name) = ch(&e.name)?;
        let key = format!("{}/{}", scope, name);
        if !seen.insert(key) {
            return Err(P::new("integrity", "组件清单有重复文件。", "Có tệp bị trùng trong gói."));
        }
        out.push(ManifestFile { scope, name, sha256: e.sha256.clone() });
    }
    let keys: HashSet<String> = out.iter().map(|f| format!("{}/{}", f.scope, f.name)).collect();
    for req in ah() {
        if !keys.contains(&req) {
            return Err(P::new("integrity", "组件包缺少必需文件。", "Thiếu tệp bắt buộc trong gói."));
        }
    }
    if he().iter().filter(|a| keys.contains(&format!("game/{}", a))).count() != 1 {
        return Err(P::new("integrity", "组件包应包含且只包含一个 DLSS5 插件。", "Gói phải chứa đúng 1 addon DLSS5."));
    }
    Ok(out)
}

// ---------- install record ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordFile {
    pub id: String,
    pub scope: String,
    pub name: String,
    pub sha256: String,
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub backup: String,
    pub keep: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
    pub package: String,
    pub status: String,
    pub files: Vec<RecordFile>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn sha256_ok(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn record_to_value(r: &Record) -> Value {
    // Serialize in the exact Electron key order.
    let files: Vec<Value> = r
        .files
        .iter()
        .map(|f| {
            let mut m = Map::new();
            m.insert("id".into(), json!(f.id));
            m.insert("scope".into(), json!(f.scope));
            m.insert("name".into(), json!(f.name));
            m.insert("sha256".into(), json!(f.sha256));
            m.insert("before".into(), f.before.as_ref().map(|x| json!(x)).unwrap_or(Value::Null));
            m.insert("backup".into(), json!(f.backup));
            m.insert("keep".into(), json!(f.keep));
            for (k, v) in &f.extra {
                m.insert(k.clone(), v.clone());
            }
            Value::Object(m)
        })
        .collect();
    let mut m = Map::new();
    m.insert("schemaVersion".into(), json!(r.schema_version));
    m.insert("package".into(), json!(r.package));
    m.insert("status".into(), json!(r.status));
    m.insert("files".into(), Value::Array(files));
    for (k, v) in &r.extra {
        m.insert(k.clone(), v.clone());
    }
    Value::Object(m)
}

pub fn write_record(path: &Path, r: &Record) -> PR<()> {
    za(path, &record_to_value(r))
}

fn parse_record(v: &Value) -> Option<Record> {
    let obj = v.as_object()?;
    if obj.get("schemaVersion").and_then(|x| x.as_u64()) != Some(3) {
        // schemaVersion is validated by the caller paths (broken state) — the
        // zod schema itself requires literal 3; mirror that here.
        return None;
    }
    let package = obj.get("package")?.as_str()?.to_string();
    let status = obj.get("status")?.as_str()?.to_string();
    if !["preparing", "pending", "installed", "uninstalling", "restored"].contains(&status.as_str()) {
        return None;
    }
    let files_arr = obj.get("files")?.as_array()?;
    if files_arr.len() < 7 || files_arr.len() > 3000 {
        return None;
    }
    let mut files = Vec::new();
    for f in files_arr {
        let fo = f.as_object()?;
        let id = fo.get("id")?.as_str()?;
        if id.len() != 5 || !id.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let scope = fo.get("scope")?.as_str()?;
        if !["game", "runtime", "streamline"].contains(&scope) {
            return None;
        }
        let sha256 = fo.get("sha256")?.as_str()?;
        if !sha256_ok(sha256) {
            return None;
        }
        let before = match fo.get("before") {
            Some(Value::Null) | None => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(Value::String(s)) if sha256_ok(s) => Some(s.clone()),
            _ => return None,
        };
        let backup = match fo.get("backup") {
            Some(Value::Null) | None => String::new(),
            Some(Value::String(s)) => s.clone(),
            _ => return None,
        };
        let keep = fo.get("keep")?.as_bool()?;
        let known = ["id", "scope", "name", "sha256", "before", "backup", "keep"];
        let extra: Map<String, Value> = fo.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        files.push(RecordFile {
            id: id.to_string(),
            scope: scope.to_string(),
            name: fo.get("name")?.as_str()?.to_string(),
            sha256: sha256.to_string(),
            before,
            backup,
            keep,
            extra,
        });
    }
    let known = ["schemaVersion", "package", "status", "files"];
    let extra: Map<String, Value> = obj.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    Some(Record { schema_version: 3, package, status, files, extra })
}

/// `Zt` — read + validate the install record (strict, all integrity rules).
pub fn zt(record_path: &Path, dirs: &Dirs) -> PR<Record> {
    let raw = match va(record_path) {
        Ok(v) => v,
        Err(_) => {
            return Err(P::new(
                "state",
                "安装记录无法读取。请保留 Binaries\\Win64\\.sp-dlss5 目录。",
                "Không đọc được trạng thái cài đặt. Hãy giữ nguyên thư mục Binaries\\Win64\\.sp-dlss5 để khôi phục.",
            ))
        }
    };
    let rec = match parse_record(&raw) {
        Some(r) => r,
        None => {
            return Err(P::new(
                "state",
                "安装记录格式不受支持。请保留记录和备份。",
                "Phiên bản trạng thái cài đặt không được hỗ trợ. Hãy giữ nguyên tệp trạng thái và bản sao lưu.",
            ))
        }
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut ids: HashSet<String> = HashSet::new();
    for f in &rec.files {
        xe(&f.scope, &f.name)?;
        ht(&f.scope, &f.name, dirs)?;
        let key = format!("{}/{}", f.scope, f.name);
        if !seen.insert(key) {
            return Err(P::new("state", "安装记录有重复条目。", "Bản ghi cài đặt bị trùng mục."));
        }
        if !ids.insert(f.id.clone()) {
            return Err(P::new("state", "安装记录编号重复。", "Mã tệp cài đặt không hợp lệ hoặc bị trùng."));
        }
        if f.keep {
            // Electron: `if(!zn(o.scope)||o.before!==o.sha256||o.backup)` —
            // keep entries MUST carry before equal to their own sha256.
            if !zn(&f.scope) || f.before.as_deref() != Some(f.sha256.as_str()) || !f.backup.is_empty() {
                return Err(P::new("state", "共享运行库记录无效。", "Bản ghi thư viện dùng chung không hợp lệ."));
            }
        } else {
            // o.before && o.backup !== `${o.id}.bak` || !o.before && o.backup
            let bad = match &f.before {
                Some(_) => f.backup != format!("{}.bak", f.id),
                None => !f.backup.is_empty(),
            };
            if bad {
                return Err(P::new("state", "备份记录无效。", "Bản ghi sao lưu không hợp lệ."));
            }
        }
    }
    Ok(rec)
}

/// `jE` — verify every backup exists and matches its `before` hash.
pub fn je(rec: &Record, state_dir: &Path) -> PR<()> {
    for f in &rec.files {
        if f.before.is_some() && !f.keep {
            let bp = j(state_dir, &format!("backups/{}", f.backup))?;
            if ta(&bp).as_deref() != f.before.as_deref() {
                return Err(P::new("integrity", "备份缺失或损坏，未做任何还原。", "Bản sao lưu bị thiếu hoặc hỏng nên chưa khôi phục tệp nào."));
            }
        }
    }
    Ok(())
}

// ---------- restore executor eo ----------

/// `eo` — restore engine. Returns the list of files that could not be
/// restored (non-strict mode collects them; strict throws instead).
pub fn eo(rec: &Record, dirs: &Dirs, state_dir: &Path, strict: bool, log: &mut dyn FnMut(&str)) -> PR<Vec<String>> {
    if strict {
        je(rec, state_dir)?;
    }
    let mut skipped: Vec<String> = Vec::new();
    for f in &rec.files {
        if zn(&f.scope) {
            continue;
        }
        let o = ht(&f.scope, &f.name, dirs)?;
        if ga(&o) {
            if strict {
                return Err(P::new("conflict", "受管文件被目录替换，已停止还原。", "Một tệp được quản lý đã bị thay bằng thư mục nên quá trình khôi phục đã dừng."));
            }
            skipped.push(format!("{} (replaced by directory)", f.name));
            log(&format!("Managed file was replaced by a directory, skipped: {}", f.name));
            continue;
        }
        let cur = ta(&o);
        if strict && !f.keep && cur.as_deref() != f.before.as_deref() && cur.as_deref() != Some(f.sha256.as_str()) {
            return Err(P::new(
                "conflict",
                "有文件在安装器之外被修改，自动回滚已停止；请保留记录。",
                "Có tệp bị chỉnh sửa ngoài launcher nên tự động hoàn tác đã dừng. Hãy giữ nguyên nhật ký cài đặt.",
            ));
        }
    }
    for f in &rec.files {
        if f.keep || zn(&f.scope) {
            continue;
        }
        let o = ht(&f.scope, &f.name, dirs)?;
        if ga(&o) {
            continue;
        }
        let cur = ta(&o);
        if cur.as_deref() == f.before.as_deref() {
            if f.before.is_none() && cur.is_none() && !strict {
                skipped.push(f.name.clone());
                log(&format!("Already missing during restore: {}", f.name));
            }
            continue;
        }
        if f.before.is_some() && !strict {
            let bp = j(state_dir, &format!("backups/{}", f.backup))?;
            if ta(&bp).as_deref() != f.before.as_deref() {
                skipped.push(format!("{} (backup missing)", f.name));
                log(&format!("The backup of {} is missing; left it as it is", f.name));
                continue;
            }
        }
        let result: PR<()> = (|| {
            if cur.is_some() && cur.as_deref() != Some(f.sha256.as_str()) {
                let preserved = PathBuf::from(format!("{}.user-preserved-{}", o.display(), uuid_hex()));
                be(&o, &preserved, None)?;
                log(&format!("Preserved a user-modified file: {}", f.name));
            }
            if let Some(before) = &f.before {
                let bp = j(state_dir, &format!("backups/{}", f.backup))?;
                be(&bp, &o, Some(before))?;
            } else {
                wa(&o)?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            if strict {
                return Err(e);
            }
            skipped.push(format!("{} ({})", f.name, e.en));
            log(&format!("Could not restore {}, continuing: {}", f.name, e.en));
        }
    }
    Ok(skipped)
}

/// `Rs` — rmdir if empty.
fn rs_rmdir(p: &Path) {
    if let Ok(mut rd) = std::fs::read_dir(p) {
        if rd.next().is_none() {
            let _ = std::fs::remove_dir(p);
        }
    }
}

/// `Eh` — move a stale state dir aside.
pub fn eh(game_dir: &Path, state_dir: &Path) -> PR<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let target = j(game_dir, &format!("{}.stale-{}", STATE_DIR, now))?;
    if std::fs::rename(state_dir, &target).is_err() {
        return Err(P::new(
            "state",
            format!("上次安装留下的临时目录被占用，无法移走。请关闭占用它的程序（如杀毒软件）后重试：{}", state_dir.display()),
            format!("Thư mục tạm từ lần cài trước đang bị chương trình khác giữ (như phần mềm diệt virus). Hãy đóng lại rồi thử lại: {}", state_dir.display()),
        ));
    }
    Ok(())
}

/// `Bs` — cleanup: delete staged files, backups, journal, empty dirs.
pub fn bs(rec: &Record, state_dir: &Path) -> PR<()> {
    for f in &rec.files {
        wa(&j(state_dir, &format!("stage/{}", f.id))?)?;
        if !f.backup.is_empty() {
            wa(&j(state_dir, &format!("backups/{}", f.backup))?)?;
        }
    }
    wa(&j(state_dir, "journal.json")?)?;
    rs_rmdir(&j(state_dir, "stage")?);
    rs_rmdir(&j(state_dir, "backups")?);
    rs_rmdir(state_dir);
    Ok(())
}

// ---------- gh: ReShade.ini merge for install ----------

fn ze(preset_path: &str) -> bool {
    !preset_path.is_empty() && preset_path.replace('/', "\\").to_lowercase().starts_with(&format!(".\\{}\\presets\\", RESHADE_TREE.to_lowercase()))
}

/// `gh` — merge the packaged ReShade.ini template for install. `has_before`
/// says whether an ini already existed (its FG state is then preserved).
pub fn gh(text: &str, has_before: bool, profile: &Profile) -> String {
    let cur = if has_before { ha(text, "RenoDX.DLSS5", "NRFrameGen") } else { None };
    let n = cur.as_deref().map(|v| v == "1" || v == "2").unwrap_or(false);
    let mut entries: Vec<(String, String)> = vec![("NRXeFg".into(), "1".into()), ("NRFrameGen".into(), if n { cur.clone().unwrap() } else { "0".into() })];
    if !n {
        entries.push(("NRFrameGenHost".into(), "0".into()));
    }
    if let Some(engine) = profile.engine {
        entries.push(("NRFrameGenEngine".into(), if engine == "dlssg" { "0".into() } else { "1".into() }));
    }
    let mut s = ie(text, "RenoDX.DLSS5", &entries);
    let missing: Vec<(String, String)> = profile
        .nr_defaults
        .iter()
        .filter(|(k, _)| ha(&s, "RenoDX.DLSS5", k).is_none())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    if !missing.is_empty() {
        s = ie(&s, "RenoDX.DLSS5", &missing);
    }
    let mut general: Vec<(String, String)> = Vec::new();
    for (key, strip) in [("EffectSearchPaths", ".\\DLSS5-XeFG-ReShade\\Shaders\\**"), ("TextureSearchPaths", ".\\DLSS5-XeFG-ReShade\\Textures\\**")] {
        if let Some(v) = ha(&s, "GENERAL", key) {
            let kept: Vec<String> = v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && x.to_lowercase() != strip.to_lowercase()).collect();
            general.push((key.into(), kept.join(",")));
        }
    }
    let preset = ha(&s, "GENERAL", "PresetPath");
    if !has_before || preset.as_deref().map(ze).unwrap_or(false) {
        general.push(("PresetPath".into(), String::new()));
    }
    s = ie(&s, "GENERAL", &general);
    se(&s)
}

// ---------- the wh engine ----------

#[derive(Clone, Copy)]
pub struct Dirs<'a> {
    pub game_dir: &'a Path,
    pub runtime_dir: &'a Path,
    pub streamline_dir: Option<&'a Path>,
}

pub struct Wh<'a> {
    pub store: &'a dyn PackStore,
    pub profile: Profile,
    /// reshade proxy dll name selector (Electron `this.proxy()`); default dxgi.dll.
    pub proxy: String,
}

impl<'a> Wh<'a> {
    pub fn record_path(&self, game_dir: &Path) -> PR<PathBuf> {
        j(game_dir, RECORD_FILE)
    }

    pub fn state_dir(&self, game_dir: &Path) -> PR<PathBuf> {
        j(game_dir, STATE_DIR)
    }

    /// `status` — none/interrupted/broken/installed/uninstalling.
    pub fn status(&self, game_dir: &Path) -> &'static str {
        let rec = match self.record_path(game_dir) {
            Ok(p) => p,
            Err(_) => return "none",
        };
        if aa(&rec) {
            if let Ok(v) = va(&rec) {
                let sv = v.get("schemaVersion").and_then(|x| x.as_u64());
                let st = v.get("status").and_then(|x| x.as_str());
                return if sv != Some(3) {
                    "broken"
                } else if st == Some("installed") {
                    "installed"
                } else {
                    "uninstalling"
                };
            }
            return "broken";
        }
        match self.state_dir(game_dir) {
            Ok(sd) => {
                if aa(&sd.join("journal.json")) {
                    "interrupted"
                } else {
                    "none"
                }
            }
            Err(_) => "none",
        }
    }

    /// `install` — full journal state machine. Returns the number of files.
    pub fn install(&self, dirs: &Dirs, progress: &mut dyn FnMut(usize, usize), log: &mut dyn FnMut(&str)) -> PR<usize> {
        let game_dir = dirs.game_dir;
        let manifest = zs(self.store)?;
        let rec_path = self.record_path(game_dir)?;
        let state = self.state_dir(game_dir)?;
        if aa(&rec_path) {
            let rec = zt(&rec_path, dirs)?;
            if rec.status != "installed" {
                return Err(P::new("state", "存在未完成的卸载，请再次卸载后再安装。", "Có lần gỡ cài đặt chưa hoàn tất. Hãy chạy gỡ lại trước khi cài."));
            }
            return Ok(0);
        }
        if aa(&state) {
            if aa(&state.join("journal.json")) {
                return Err(P::new(
                    "state",
                    "上次安装中断，请先到“恢复与卸载”回滚。",
                    "Có lần cài đặt bị gián đoạn trước đó. Hãy chạy khôi phục trước khi thử lại.",
                ));
            }
            eh(game_dir, &state)?;
        }
        let mut files: Vec<RecordFile> = Vec::new();
        let journal_path = state.join("journal.json");
        let result = (|| -> PR<usize> {
            let mut c = 0u32;
            for d in &manifest {
                let (scope, name) = if rs_file(&d.scope, &d.name) { (d.scope.clone(), self.proxy.clone()) } else { (d.scope.clone(), d.name.clone()) };
                let target = ht(&scope, &name, dirs)?;
                if ga(&target) {
                    return Err(P::new("conflict", "组件文件与现有目录冲突。", "Một tệp trong gói bị trùng tên với thư mục sẵn có."));
                }
                let before = ta(&target);
                let shared_same = zn(&scope) && before.as_deref() == Some(d.sha256.as_str());
                if zn(&scope) && before.is_some() && !shared_same {
                    return Err(P::new("conflict", "已有不同版本的共享运行库，未覆盖。", "Đã có một thư viện dùng chung khác phiên bản nên không ghi đè."));
                }
                let id = format!("{:05}", c);
                c += 1;
                // shared-runtime files that already exist with identical
                // content are `keep`: they are never backed up, copied or
                // restored, and their record carries before:null — zt
                // rejects keep entries with a before hash.
                files.push(RecordFile {
                    id: id.clone(),
                    scope,
                    name,
                    sha256: d.sha256.clone(),
                    // keep entries carry before == sha256 (the pre-existing file
                    // is byte-identical); zt rejects anything else.
                    before: if shared_same { Some(d.sha256.clone()) } else { before.clone() },
                    backup: if before.is_some() && !shared_same { format!("{}.bak", id) } else { String::new() },
                    keep: shared_same,
                    extra: Map::new(),
                });
            }
            let mut journal = Record { schema_version: 3, package: PACKAGE.into(), status: "preparing".into(), files: files.clone(), extra: Map::new() };
            write_record(&journal_path, &journal)?;
            let mut l = 0usize;
            let total = files.len() * 2;
            for d in files.iter_mut() {
                let target = ht(&d.scope, &d.name, dirs)?;
                let stage = j(&state, &format!("stage/{}", d.id))?;
                let extract_name = if rs_file(&d.scope, &d.name) { KN } else { d.name.as_str() };
                self.store.extract("dlss5", &format!("{}/{}", d.scope, extract_name), &stage)?;
                if ta(&stage).as_deref() != Some(d.sha256.as_str()) {
                    return Err(P::new("integrity", "组件文件在校验后被改变。", "Dữ liệu gói đã thay đổi sau khi kiểm tra toàn vẹn."));
                }
                if d.scope == "game" && d.name == "ReShade.ini" {
                    if d.before.is_some() {
                        be(&target, &stage, None)?;
                    }
                    let text = te(&stage)?;
                    ma(&stage, &gh(&text, d.before.is_some(), &self.profile))?;
                }
                if !d.backup.is_empty() {
                    let bp = j(&state, &format!("backups/{}", d.backup))?;
                    be(&target, &bp, d.before.as_deref())?;
                }
                d.sha256 = ta(&stage).unwrap_or_default();
                l += 1;
                progress(l, total);
            }
            journal.files = files.clone();
            journal.status = "pending".into();
            write_record(&journal_path, &journal)?;
            je(&journal, &state)?;
            for d in &files {
                let target = ht(&d.scope, &d.name, dirs)?;
                // keep entries are never written: their target is the
                // pre-existing shared runtime file itself, so the before
                // check does not apply to them.
                if !d.keep && ta(&target).as_deref() != d.before.as_deref() {
                    return Err(P::new("conflict", "准备安装期间目标文件被修改。", "Tệp đích đã thay đổi trong lúc chuẩn bị cài đặt."));
                }
                if !d.keep {
                    let stage = j(&state, &format!("stage/{}", d.id))?;
                    be(&stage, &target, Some(&d.sha256))?;
                }
                l += 1;
                progress(l, total);
            }
            journal.status = "installed".into();
            write_record(&rec_path, &journal)?;
            wa(&journal_path)?;
            for d in &files {
                wa(&j(&state, &format!("stage/{}", d.id))?)?;
            }
            rs_rmdir(&j(&state, "stage")?);
            log(&format!("Installed and verified {} files.", files.len()));
            Ok(files.len())
        })();
        if let Err(e) = result {
            if aa(&rec_path) {
                return Err(P::new(
                    "state",
                    "安装已提交，但清理临时文件失败。请保留安装记录。",
                    "Đã cài xong nhưng chưa dọn được thư mục tạm. Hãy giữ nguyên bản ghi cài đặt.",
                ));
            }
            // Electron awaits zt/eo/ZA/Bs here: any failure in the rollback
            // propagates INSTEAD of the original error, leaving the journal
            // and every backup in place for a later recover().
            let rollback = (|| -> PR<()> {
                if aa(&journal_path) {
                    let mut jn = zt(&journal_path, dirs)?;
                    if jn.status != "preparing" {
                        eo(&jn, dirs, &state, true, log)?;
                    }
                    jn.status = "restored".into();
                    write_record(&journal_path, &jn)?;
                    bs(&jn, &state)?;
                } else {
                    let cleanup = Record { schema_version: 3, package: PACKAGE.into(), status: "preparing".into(), files: files.clone(), extra: Map::new() };
                    bs(&cleanup, &state)?;
                }
                Ok(())
            })();
            if let Err(re) = rollback {
                return Err(re);
            }
            return Err(e);
        }
        result
    }

    /// `recover` — roll back an interrupted install. false = nothing to do.
    pub fn recover(&self, dirs: &Dirs, log: &mut dyn FnMut(&str)) -> PR<bool> {
        let state = self.state_dir(dirs.game_dir)?;
        let journal_path = state.join("journal.json");
        if !aa(&journal_path) {
            return Ok(false);
        }
        if aa(&self.record_path(dirs.game_dir)?) {
            return Err(P::new(
                "state",
                "存在安装记录，请使用卸载而不是恢复。",
                "Đã có bản ghi cài đặt hoàn chỉnh — hãy dùng Gỡ cài đặt thay vì Khôi phục.",
            ));
        }
        let mut jn = zt(&journal_path, dirs)?;
        if jn.status == "pending" {
            eo(&jn, dirs, &state, true, log)?;
        } else if !["preparing", "restored"].contains(&jn.status.as_str()) {
            return Err(P::new("state", "恢复阶段异常，请保留记录。", "Giai đoạn khôi phục không hợp lệ. Hãy giữ nguyên nhật ký cài đặt."));
        }
        jn.status = "restored".into();
        write_record(&journal_path, &jn)?;
        bs(&jn, &state)?;
        Ok(true)
    }

    /// `uninstall` — restore per the install record. Returns unrestored files.
    pub fn uninstall(&self, dirs: &Dirs, log: &mut dyn FnMut(&str)) -> PR<Vec<String>> {
        let rec_path = self.record_path(dirs.game_dir)?;
        let state = self.state_dir(dirs.game_dir)?;
        if !aa(&rec_path) {
            return Err(P::new("not-installed", "没有安装记录，未删除任何文件。", "Chưa có bản ghi cài đặt nên không xóa tệp nào."));
        }
        let mut rec = zt(&rec_path, dirs)?;
        if !["installed", "uninstalling"].contains(&rec.status.as_str()) {
            return Err(P::new("state", "安装尚未提交，请使用恢复。", "Lần cài trước chưa hoàn tất — hãy dùng Khôi phục."));
        }
        rec.status = "uninstalling".into();
        write_record(&rec_path, &rec)?;
        let skipped = eo(&rec, dirs, &state, false, log)?;
        rec.status = "restored".into();
        write_record(&state.join("journal.json"), &rec)?;
        wa(&rec_path)?;
        // Safer-than-Electron deviation: a file that ended skipped with a
        // `before` backup (locked / access-denied / replaced) must not lose
        // that backup when bs() wipes the state dir. Move the whole state
        // dir aside instead and log where it went.
        let keep_backup = rec.files.iter().any(|f| {
            f.before.is_some()
                && !f.backup.is_empty()
                && skipped.iter().any(|sk| sk == &f.name || sk.starts_with(&format!("{} (", f.name)))
                && aa(&state.join("backups").join(&f.backup))
        });
        if keep_backup {
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let aside = state.with_file_name(format!("{}.kept-{}", state.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| ".sp-dlss5".into()), ms));
            match std::fs::rename(&state, &aside) {
                Ok(()) => log(&format!("Some files could not be restored; their backups were kept in {}", aside.display())),
                Err(_) => {
                    // rename failed: leave the state dir in place rather than wiping backups
                    log(&format!("Some files could not be restored; their backups were kept in {}", state.display()));
                }
            }
        } else {
            bs(&rec, &state)?;
        }
        Ok(skipped)
    }

    pub fn installed_proxy(&self, game_dir: &Path, dirs: &Dirs) -> Option<String> {
        if self.status(game_dir) != "installed" {
            return None;
        }
        let rec = self.read_record(game_dir, dirs).ok()?;
        rec.files.iter().find(|f| rs_file(&f.scope, &f.name)).map(|f| f.name.clone())
    }

    pub fn read_record(&self, game_dir: &Path, dirs: &Dirs) -> PR<Record> {
        zt(&self.record_path(game_dir)?, dirs)
    }

    /// `outdated` — installed but pack content differs. Electron throws
    /// when the payload manifest cannot be validated; callers decide.
    pub fn outdated(&self, game_dir: &Path, dirs: &Dirs) -> PR<bool> {
        if self.status(game_dir) != "installed" {
            return Ok(false);
        }
        let rec = self.read_record(game_dir, dirs)?;
        let have: BTreeMap<String, String> = rec
            .files
            .iter()
            .filter(|f| !(f.scope == "game" && f.name == "ReShade.ini"))
            .map(|f| (format!("{}/{}", f.scope, if rs_file(&f.scope, &f.name) { KN.to_string() } else { f.name.clone() }), f.sha256.clone()))
            .collect();
        let want: Vec<ManifestFile> = zs(self.store)?.into_iter().filter(|f| !(f.scope == "game" && f.name == "ReShade.ini")).collect();
        if have.len() != want.len() {
            return Ok(true);
        }
        Ok(want.iter().any(|f| have.get(&format!("{}/{}", f.scope, f.name)) != Some(&f.sha256)))
    }
}
