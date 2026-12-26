//! MS-level orchestration: install/recover/restore + module operations,
//! 1:1 port of the Electron MS class methods (installLocked/restore/recover/
//! install/update/uninstall/selectGpuPack/downloadModule/importModule...).
//! The wh journal (dlss5.rs) is authoritative on disk; this layer adds the
//! game-running check, `.sp-toolbox-operation.lock`, signature ops behind
//! Host, memo/config bookkeeping, progress/log events, and module downloads.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{missing_payload_texts, Dirs, PackEntry, PackStore, Wh, P, PR};
use super::modules::{
    active_tier, download_offer, ga_module, ka_validate, module_file_name, ss_probe, ue_mb, vt_label, wa_tier, ModuleInfo,
    ModuleRegistry, Sppack, SppackStore,
};

pub const LOCK_FILE: &str = ".sp-toolbox-operation.lock";
pub const SIGNFIX_DIR: &str = ".sp-dlss5-signfix";

// ---------- paths (fS/pS construction) ----------

pub struct GfxPaths {
    pub modules_dir: PathBuf,   // <userData>/modules/silver
    pub data_dir: PathBuf,      // <userData>/silver
    pub resources_dir: PathBuf, // <resources>/silver
    pub runtime_dir: PathBuf,   // %LOCALAPPDATA%/DLSS5-NR/runtime/intel/xess-3.0.2
    pub streamline_dir: PathBuf,
    pub stage_dir: Option<PathBuf>,
}

impl GfxPaths {
    pub fn for_user_data(user_data: &Path) -> GfxPaths {
        let la = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let resources = crate::status::resources_dir().unwrap_or_default().join("silver");
        GfxPaths {
            modules_dir: user_data.join("modules").join("silver"),
            data_dir: user_data.join("silver"),
            stage_dir: Some(resources.join("stage").join("modules")),
            runtime_dir: Path::new(&la).join("DLSS5-NR").join("runtime").join("intel").join("xess-3.0.2"),
            streamline_dir: Path::new(&la).join("DLSS5-NR").join("runtime").join("streamline").join("2.14.16"),
            resources_dir: resources,
        }
    }

    pub fn registry(&self) -> ModuleRegistry {
        ModuleRegistry {
            dir: self.modules_dir.clone(),
            bundled_dir: Some(self.resources_dir.join("modules")),
            stage_dir: self.stage_dir.clone(),
        }
    }

    /// `<dataDir>/reshade/<sha256(root lowercase)[..24]>/` — savedReShadeIni.
    pub fn reshade_hash_dir(&self, root: &str) -> PathBuf {
        self.data_dir.join("reshade").join(de(&root.to_lowercase())[..24].to_string())
    }

    /// `uS` migration: legacy toolboxDir/modules -> modulesDir.
    pub fn migrate_legacy_modules(&self, user_data: &Path) {
        let legacy = user_data.join("silver").join("toolbox").join("modules");
        if canon_eq(&legacy, &self.modules_dir) || !legacy.is_dir() || self.modules_dir.exists() {
            return;
        }
        if let Some(par) = self.modules_dir.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        if copy_dir_all(&legacy, &self.modules_dir).is_ok() {
            let _ = std::fs::remove_dir_all(&legacy);
        }
    }
}

fn canon_eq(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
        == b.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for ent in std::fs::read_dir(src)? {
        let ent = ent?;
        let to = dst.join(ent.file_name());
        if ent.file_type()?.is_dir() {
            copy_dir_all(&ent.path(), &to)?;
        } else {
            std::fs::copy(ent.path(), &to)?;
        }
    }
    Ok(())
}

pub fn de(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes()).iter().map(|x| format!("{:02x}", x)).collect()
}

// ---------- config (od) ----------

/// silver/config.json access — schemaVersion 1 shape, passthrough.
pub struct MsConfig {
    pub path: PathBuf,
    pub data: Value,
}

impl MsConfig {
    pub fn load(data_dir: &Path) -> MsConfig {
        let path = data_dir.join("config.json");
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| json!({"schemaVersion":1,"gameExe":"","lang":"","games":{}}));
        MsConfig { path, data }
    }

    pub fn write_pub(&self) -> PR<()> {
        if let Some(p) = self.path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        super::dlss5::za(&self.path, &self.data)
    }

    pub fn gpu_pack(&self) -> Option<String> {
        self.data.get("gpuPack").and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    pub fn set_gpu_pack(&mut self, tier: &str) -> PR<()> {
        obj(&mut self.data).insert("gpuPack".into(), json!(tier));
        self.write_pub()
    }

    fn memo_key(bin_dir: &Path) -> String {
        de(&bin_dir.to_string_lossy().to_lowercase())[..24].to_string()
    }

    fn game_entry(&self, bin_dir: &Path) -> Option<Value> {
        self.data.get("games")?.as_object()?.get(&Self::memo_key(bin_dir)).cloned()
    }

    fn set_game_entry(&mut self, bin_dir: &Path, entry: Value) -> PR<()> {
        let g = obj(&mut self.data);
        if !g.contains_key("games") {
            g.insert("games".into(), json!({}));
        }
        g.get_mut("games").and_then(|v| v.as_object_mut()).unwrap().insert(Self::memo_key(bin_dir), entry);
        self.write_pub()
    }

    pub fn memo(&self, bin_dir: &Path) -> Value {
        self.game_entry(bin_dir).unwrap_or_else(|| json!({}))
    }

    pub fn memo_patch_pub(&mut self, bin_dir: &Path, key: &str, val: Value) -> PR<()> {
        let mut entry = self.memo(bin_dir);
        if !entry.is_object() {
            entry = json!({});
        }
        obj(&mut entry).insert(key.to_string(), val);
        self.set_game_entry(bin_dir, entry)
    }

    pub fn memo_remove_pub(&mut self, bin_dir: &Path, key: &str) -> PR<()> {
        let mut entry = self.memo(bin_dir);
        if let Some(o) = entry.as_object_mut() {
            o.remove(key);
        }
        self.set_game_entry(bin_dir, entry)
    }

    pub fn memo_frame_source(&self, bin_dir: &Path) -> Option<String> {
        self.memo(bin_dir).get("frameSource").and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    pub fn memo_reshade_proxy(&self, bin_dir: &Path) -> Option<String> {
        self.memo(bin_dir).get("reshadeProxy").and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    pub fn memo_preexisting(&self, bin_dir: &Path) -> Option<Vec<String>> {
        self.memo(bin_dir).get("preexisting").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
    }
}

fn obj(v: &mut Value) -> &mut Map<String, Value> {
    if !v.is_object() {
        *v = json!({});
    }
    v.as_object_mut().unwrap()
}

// ---------- lock (Go / LA) ----------

pub struct GameLock {
    path: PathBuf,
}

pub static HELD_LOCKS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn locked_errs(bin_dir: &Path, detail: Option<&str>) -> P {
    let a = bin_dir.display();
    match detail {
        Some("EPERM") | Some("EACCES") | Some("ERROR_ACCESS_DENIED") => P::new(
            "locked",
            format!("无法锁定游戏目录（{}）。其他安装程序可能正在运行，或游戏目录没有写入权限。如果游戏装在 Program Files，请用管理员权限启动，或在受控文件夹访问里放行。", detail.unwrap_or("")),
            format!("Không khóa được thư mục game ({}). Có thể trình cài đặt khác đang chạy hoặc thiếu quyền ghi. Nếu game nằm trong Program Files, hãy mở launcher bằng quyền Quản trị viên hoặc cấp phép trong Controlled Folder Access.", detail.unwrap_or("")),
        ),
        Some("ENOENT") => P::new(
            "locked",
            format!("找不到游戏目录：{}。请重新选择游戏根目录。", a),
            format!("Không tìm thấy thư mục game: {}. Hãy chọn lại đường dẫn game.", a),
        ),
        other => P::new(
            "locked",
            format!("无法锁定游戏目录（{}）。请关闭其他安装窗口并检查写入权限：{}", other.unwrap_or("unknown"), a),
            format!("Không khóa được thư mục game ({}). Hãy đóng các trình cài đặt khác và kiểm tra quyền ghi: {}", other.unwrap_or("không rõ"), a),
        ),
    }
}

impl GameLock {
    /// `Go.acquire` — exclusive create of `<binDir>/.sp-toolbox-operation.lock`.
    pub fn acquire(bin_dir: &Path) -> PR<GameLock> {
        let path = bin_dir.join(LOCK_FILE);
        let key = path.to_string_lossy().to_lowercase();
        {
            let held = HELD_LOCKS.lock().unwrap();
            if held.contains(&key) {
                return Err(P::new("locked", "正在修改游戏文件，请稍后重试。", "Tệp game đang được cập nhật. Vui lòng thử lại sau."));
            }
        }
        if !bin_dir.is_dir() {
            return Err(locked_errs(bin_dir, Some("ENOENT")));
        }
        let create = std::fs::OpenOptions::new().write(true).create_new(true).open(&path);
        match create {
            Ok(mut f) => {
                use std::io::Write;
                let _ = writeln!(f, "{}", std::process::id());
                HELD_LOCKS.lock().unwrap().push(key);
                Ok(GameLock { path })
            }
            Err(e) => {
                let raw = e.raw_os_error().unwrap_or(0);
                let detail = match raw {
                    5 => Some("EPERM"),
                    _ if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        // an existing lock file from a live holder: treat as the generic busy error
                        return Err(P::new("locked", "正在修改游戏文件，请稍后重试。", "Tệp game đang được cập nhật. Vui lòng thử lại sau."));
                    }
                    3 => Some("ENOENT"),
                    _ => None,
                };
                Err(locked_errs(bin_dir, detail))
            }
        }
    }

    pub fn release(self) {
        let key = self.path.to_string_lossy().to_lowercase();
        let _ = std::fs::remove_file(&self.path);
        HELD_LOCKS.lock().unwrap().retain(|k| k != &key);
    }
}

pub fn game_running_err() -> P {
    P::new("game-running", "请先完全退出《白银之城》，再修改这些文件。", "Hãy thoát hẳn Silver Palace trước khi sửa các tệp này.")
}

// ---------- deep-clean scan (st / OQ / ht) ----------

fn qt_files(root: &Path) -> Vec<PathBuf> {
    // recursive file list of `root` (Qt helper)
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                let p = ent.path();
                if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(p);
                } else {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn is_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_dir()).unwrap_or(false)
}
fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// `st` — every `.user-preserved-` file in the bin dir and the XeFG tree.
pub fn st_scan(bin_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(bin_dir) {
        for ent in rd.flatten() {
            if ent.file_type().map(|t| t.is_file()).unwrap_or(false) && ent.file_name().to_string_lossy().contains(".user-preserved-") {
                out.push(ent.path());
            }
        }
    }
    let xefg = bin_dir.join("DLSS5-XeFG-ReShade");
    if is_dir(&xefg) {
        out.extend(qt_files(&xefg).into_iter().filter(|p| p.to_string_lossy().contains(".user-preserved-")));
    }
    out
}

/// `ht` — `.sp-dlss5*` marker entries in the bin dir.
pub fn ht_scan(bin_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(bin_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with(".sp-dlss5") {
                out.push(name);
            }
        }
    }
    out
}

/// `OQ` — everything removable after restore when no longer referenced.
/// keep = paths the uninstaller already handled; protected = memo preexisting names.
pub fn oq_scan(bin_dir: &Path, keep: &[PathBuf], game_log_dirs: bool, protected: &[String]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let prot: Vec<String> = protected.iter().map(|s| s.to_lowercase()).collect();
    let ok = |name: &str| !prot.contains(&name.to_lowercase());
    for p in st_scan(bin_dir) {
        if !keep.iter().any(|k| k == &p) {
            out.push(p);
        }
    }
    if game_log_dirs {
        let log_re = regex::Regex::new(r"(?i)^(ReShade.*\.log\d*|ReShade\.log\..*|ReShadePreset\.ini|ReShade\.ini\..*backup.*|dlss5-nr-crash-.*\.txt|nr-.*\.log)$").unwrap();
        if let Ok(rd) = std::fs::read_dir(bin_dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if ent.file_type().map(|t| t.is_file()).unwrap_or(false) && log_re.is_match(&name) && ok(&name) {
                    out.push(ent.path());
                }
            }
        }
        let shots = bin_dir.join("DLSS5 Screenshots");
        if is_dir(&shots) && ok("DLSS5 Screenshots") {
            out.push(shots);
        }
    }
    let fgstats = bin_dir.join("fgstats");
    if is_dir(&fgstats) && ok("fgstats") {
        let files = qt_files(&fgstats);
        if files.iter().all(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase().ends_with(".csv")).unwrap_or(false)) {
            out.push(fgstats);
        }
    }
    let xefg = bin_dir.join("DLSS5-XeFG-ReShade");
    if is_dir(&xefg) && ok("DLSS5-XeFG-ReShade") {
        let files = qt_files(&xefg);
        if files.iter().all(|p| out.iter().any(|o| o == p)) {
            out.push(xefg);
        }
    }
    for name in [".sp-dlss5", ".sp-dlss5-signfix", ".sp-filters"] {
        let p = bin_dir.join(name);
        if is_dir(&p) && qt_files(&p).is_empty() {
            out.push(p);
        }
    }
    out
}

// ---------- reshade ini helpers (Pn / HA / ie / ZE / SB) ----------

/// parse one ini section into key->value map (Electron `Pn` — tolerant).
fn pn(text: &str, section: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let mut in_sec = false;
    let sec_head = format!("[{}]", section.to_lowercase());
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_sec = t.to_lowercase() == sec_head;
            continue;
        }
        if in_sec {
            if let Some(eq) = t.find('=') {
                let k = t[..eq].trim();
                let v = t[eq + 1..].trim();
                if !k.is_empty() {
                    out.insert(k.to_string(), json!(v));
                }
            }
        }
    }
    out
}

/// ini section-merge (Electron `ie`): values in `patch` override section.
fn ie_merge(text: &str, section: &str, patch: &Map<String, Value>) -> String {
    let sec_head = format!("[{}]", section.to_lowercase());
    let mut lines: Vec<String> = text.split("\r\n").flat_map(|l| l.split('\n')).map(|s| s.to_string()).collect();
    let mut result: Vec<String> = Vec::new();
    let mut in_sec = false;
    let mut remaining: Map<String, Value> = patch.clone();
    let mut inserted = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].clone();
        let t = line.trim();
        if t.starts_with('[') {
            if in_sec && !inserted {
                for (k, v) in remaining.iter() {
                    result.push(format!("{}={}", k, v.as_str().unwrap_or("")));
                }
                inserted = true;
            }
            in_sec = t.to_lowercase() == sec_head;
            if in_sec {
                inserted = false;
            }
        } else if in_sec {
            if let Some(eq) = t.find('=') {
                let k = t[..eq].trim().to_string();
                if let Some(v) = remaining.shift_remove(&k) {
                    result.push(format!("{}={}", k, v.as_str().unwrap_or("")));
                    i += 1;
                    continue;
                }
            }
        }
        result.push(line);
        i += 1;
    }
    if in_sec && !inserted {
        for (k, v) in remaining.iter() {
            result.push(format!("{}={}", k, v.as_str().unwrap_or("")));
        }
        inserted = true;
    }
    if !inserted && !remaining.is_empty() {
        result.push(format!("[{}]", section));
        for (k, v) in remaining.iter() {
            result.push(format!("{}={}", k, v.as_str().unwrap_or("")));
        }
    }
    result.join("\r\n")
}

fn ha_get(text: &str, section: &str, key: &str) -> Option<String> {
    pn(text, section).get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn ze_is_abs(p: &str) -> bool {
    regex::Regex::new(r"^(?:[a-zA-Z]:[\\/]|\\\\)").unwrap().is_match(p)
}

/// `SB` — merge user ini bits back after reinstall.
pub fn sb_merge_back(ini_path: &Path, saved_text: &str) -> PR<()> {
    let mut text = super::dlss5::te(ini_path).unwrap_or_default();
    for section in ["RenoDX.DLSS5", "FGStats", "INPUT"] {
        let patch = pn(saved_text, section);
        if !patch.is_empty() {
            text = ie_merge(&text, section, &patch);
        }
    }
    if let Some(preset) = ha_get(saved_text, "GENERAL", "PresetPath") {
        if !ze_is_abs(&preset) {
            text = ie_merge(&text, "GENERAL", &Map::from_iter([(String::from("PresetPath"), json!(preset))]));
        }
    }
    let mut final_text = text;
    if !final_text.ends_with("\r\n") && !final_text.is_empty() {
        final_text.push_str("\r\n");
    }
    super::dlss5::ma(ini_path, &final_text)
}

// ---------- signature fix behind Host (WE/Ot/cn) ----------

pub fn cn_signfix_installed(bin_dir: &Path) -> bool {
    exists(&bin_dir.join(SIGNFIX_DIR))
}

/// `Ot` — Restore-SignatureFix. No-op unless the fix state dir exists in the
/// bin dir. Real execution requires elevation + certificate handling and is
/// strictly host-mediated: in every non-production harness build this is
/// record-only. The recording host makes testing builds structurally unable
/// to touch certificates/registry/elevation — there is no code path in core
/// that spawns powershell directly; the only implementor that can spawn is
/// the tauri host, which is not wired in tests.
pub fn ot_restore_signfix(bin_dir: &Path, host: &dyn crate::host::Host) -> PR<()> {
    if !cn_signfix_installed(bin_dir) {
        return Ok(());
    }
    let req = crate::host::SpawnCaptureRequest {
        exe: "powershell.exe".into(),
        args: vec![
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-File".into(),
            "signature-fix.ps1".into(),
        ],
        env: vec![
            ("SP_MODE".into(), "Restore-SignatureFix".into()),
            ("SP_BIN_DIR".into(), bin_dir.to_string_lossy().to_string()),
        ],
        timeout_ms: 180_000,
    };
    match host.spawn_capture(&req) {
        Ok(_) => Ok(()),
        Err(e) => Err(P::new(
            "io",
            format!("无法撤销签名修复：{}", e),
            format!("Không thể hoàn tác sửa chữa chữ ký: {}", e),
        )),
    }
}

// ---------- memo proxy helpers ----------

/// `pinProxy` — record the currently installed proxy in the memo.
pub fn pin_proxy(cfg: &mut MsConfig, bin_dir: &Path, wh: &Wh, dirs: &Dirs) {
    if let Some(proxy) = wh.installed_proxy(bin_dir, dirs) {
        let _ = cfg.memo_patch_pub(bin_dir, "reshadeProxy", json!(proxy));
    } else {
        let _ = cfg.memo_remove_pub(bin_dir, "reshadeProxy");
    }
}

// ---------- Wh construction for the real environment ----------

pub struct EnvPackStore {
    pub reg: ModuleRegistry,
    pub runtime_dir: PathBuf,
    pub streamline_dir: PathBuf,
    pub module: Option<ModuleInfo>,
    pub pack: Option<Sppack>,
}

impl EnvPackStore {
    pub fn load(reg: ModuleRegistry, runtime_dir: PathBuf, streamline_dir: PathBuf, tier: &str) -> PR<EnvPackStore> {
        let id = ga_module(tier);
        let module = reg.locate(id);
        let pack = module.as_ref().and_then(|m| m.pack_path.as_ref()).and_then(|p| Sppack::open(p).ok());
        Ok(EnvPackStore { reg, runtime_dir, streamline_dir, module, pack })
    }
}

impl PackStore for EnvPackStore {
    /// The composite `dlss5` component: module-pack entries (game scope)
    /// plus runtime/streamline entries synthesized from the shared runtime
    /// directories (Electron xs/ls stores merged into one component view).
    fn entries(&self, _component: &str) -> Option<Vec<PackEntry>> {
        let mut out: Vec<PackEntry> = Vec::new();
        let mut have_module = false;
        if let Some(sp) = &self.module {
            if sp.source == "stage" {
                if let Some(root) = &sp.stage_path {
                    if let Some(es) = PackStore::entries(&super::dlss5::DirPackStore { root: root.clone() }, "dlss5") {
                        out.extend(es);
                        have_module = true;
                    }
                }
            }
        }
        if !have_module {
            if let Some(pack) = &self.pack {
                if let Some(es) = PackStore::entries(&SppackStore { pack }, "dlss5") {
                    out.extend(es);
                    have_module = true;
                }
            }
        }
        // drop pack-carried runtime entries: the runtime scope always comes
        // from the shared runtime dirs, like Electron's separate stores
        out.retain(|e| e.name.starts_with("game/"));
        let mut synth = |scope: &str, dir: &Path, names: &[&str]| {
            for n in names {
                let f = dir.join(n);
                if f.is_file() {
                    if let Some(h) = super::dlss5::ta(&f) {
                        let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
                        out.push(PackEntry { name: format!("{}/{}", scope, n), sha256: h, size });
                    }
                }
            }
        };
        synth("runtime", &self.runtime_dir, &["libxess_fg.dll", "libxell.dll", "LICENSE.txt", "third-party-programs.txt"]);
        synth("streamline", &self.streamline_dir, &["nvngx_dlssg.dll", "sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll"]);
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    fn extract(&self, _component: &str, name: &str, dest: &Path) -> PR<()> {
        if let Some(rest) = name.strip_prefix("runtime/") {
            let src = super::dlss5::j(&self.runtime_dir, rest)?;
            if !src.is_file() {
                let (zh, en) = missing_payload_texts("runtime");
                return Err(P::new("missing-payload", zh, en));
            }
            return super::dlss5::be(&src, dest, None);
        }
        if let Some(rest) = name.strip_prefix("streamline/") {
            let src = super::dlss5::j(&self.streamline_dir, rest)?;
            if !src.is_file() {
                let (zh, en) = missing_payload_texts("streamline");
                return Err(P::new("missing-payload", zh, en));
            }
            return super::dlss5::be(&src, dest, None);
        }
        if let Some(sp) = &self.module {
            if sp.source == "stage" {
                if let Some(root) = &sp.stage_path {
                    return PackStore::extract(&super::dlss5::DirPackStore { root: root.clone() }, "dlss5", name, dest);
                }
            }
        }
        if let Some(pack) = &self.pack {
            return PackStore::extract(&SppackStore { pack }, "dlss5", name, dest);
        }
        let (zh, en) = missing_payload_texts("dlss5");
        Err(P::new("missing-payload", zh, en))
    }
}

// ---------- events ----------

#[derive(Clone)]
pub struct Events {
    pub progress: std::sync::Arc<dyn Fn(Value) + Send + Sync>,
    pub log: std::sync::Arc<dyn Fn(Value) + Send + Sync>,
}

impl Events {
    pub fn noop() -> Events {
        Events { progress: std::sync::Arc::new(|_| {}), log: std::sync::Arc::new(|_| {}) }
    }
}

impl Events {
    pub fn progress_install(&self, done: usize, total: usize) {
        (self.progress)(json!({"task":"install","done":done,"total":total}));
    }
    pub fn progress_module(&self, done: u64, total: u64, zh: &str, en: &str) {
        (self.progress)(json!({"task":"module","done":done,"total":total,"label":{"zh":zh,"en":en}}));
    }
    pub fn progress_reset(&self, task: &str) {
        (self.progress)(json!({"task":task,"done":0,"total":0}));
    }
    pub fn log(&self, zh: &str, en: &str) {
        (self.log)(json!({"zh":zh,"en":en}));
    }
    pub fn log_fmt(&self, zh: String, en: String) {
        (self.log)(json!({"zh":zh,"en":en}));
    }
}

// ---------- module operations ----------

pub struct ModOpsCtx<'a> {
    pub paths: &'a GfxPaths,
    pub host: &'a dyn crate::host::Host,
    pub app_version: &'a str,
    pub game_bin_dir: Option<PathBuf>,
    pub game_running: bool,
}

pub static MODULE_CANCEL: std::sync::Mutex<Option<crate::net::CancelToken>> = std::sync::Mutex::new(None);

pub fn cancel_module_download() -> Value {
    let mut slot = MODULE_CANCEL.lock().unwrap();
    if let Some(tok) = slot.take() {
        tok.cancel();
    }
    json!({"ok": true})
}

fn netdisk_url_fallback() -> &'static str {
    "https://pan.quark.cn/s/cd3dd239f4df"
}

/// `bestModule` offer lookup from the catalog check result.
fn best_offer<'a>(offers: &'a Value, id: &str) -> Option<&'a Value> {
    offers.as_array()?.iter().find(|o| o.get("id").and_then(|v| v.as_str()) == Some(id))
}

/// `downloadModule` — best-offer download into `<dir>/.download`, then import.
pub fn download_module(ctx: &ModOpsCtx, id: &str, events: &Events) -> PR<String> {
    if !super::modules::MODULE_IDS.contains(&id) {
        return Err(P::new("unsupported", "未知的组件。", "Mục không hợp lệ."));
    }
    let catalog = crate::catalog::sp_catalog(ctx.app_version).map_err(|_| {
        P::new("network", "无法连接更新服务器或更新数据无效。请稍后重试。", "Could not reach the update server, or the update data is invalid. Try again later.")
    })?;
    let offer = catalog.modules.iter().find(|e| e.id == id).cloned().ok_or_else(|| {
        P::new(
            "unsupported",
            "更新服务器上还没有这个版本能用的画质包，可以从夸克网盘下载后导入。",
            "Máy chủ chưa có gói đồ họa cho phiên bản này. Hãy thử lại sau hoặc nhập tệp .sppack thủ công.",
        )
    })?;
    let base = crate::catalog::sp_base();
    ss_probe(&ctx.paths.modules_dir)?;
    let reg = ctx.paths.registry();
    reg.clean_temp();
    let (lzh, len) = vt_label(id);
    let tmp = ctx.paths.modules_dir.join(".download");
    let cancel = crate::net::CancelToken::new();
    *MODULE_CANCEL.lock().unwrap() = Some(cancel.clone());
    let evc = events.clone();
    let outcome = download_offer(&offer, &base, &tmp, true, &cancel, move |done, total| {
        let label_zh = format!("正在下载：{}（{} / {} MB）", lzh, ue_mb(done), ue_mb(total));
        let label_en = format!("Đang tải {} ({} / {} MB)", len, ue_mb(done), ue_mb(total));
        evc.progress_module(done, total, &label_zh, &label_en);
    });
    *MODULE_CANCEL.lock().unwrap() = None;
    events.progress_reset("module");
    let file = outcome?;
    let result = import_module_file(ctx, &file, events);
    let _ = std::fs::remove_file(&tmp);
    result.map(|_| id.to_string())
}

/// `importModuleFile` — import + post-install tier switching.
/// `reinstall` performs the installLocked flow when the tier switches while
/// the game already has dlss5 installed (item A wires the real closure).
pub fn import_module_file_with<F: FnMut(&Events) -> PR<()>>(
    ctx: &ModOpsCtx,
    src: &Path,
    events: &Events,
    mut reinstall: F,
) -> PR<String> {
    let cfg_before = MsConfig::load(&ctx.paths.data_dir);
    let reg = ctx.paths.registry();
    let detected = crate::status::gpu_detect().tier;
    let before = active_tier(&reg, cfg_before.gpu_pack().as_deref(), detected.as_deref());
    let id = reg.import_file(src, |done, total| {
        events.progress_module(done, total, "正在校验画质包…", "Đang kiểm tra gói đồ họa…");
    })?;
    events.progress_reset("module");
    let reg = ctx.paths.registry();
    let located = reg.locate(&id);
    let (lzh, len) = vt_label(&id);
    events.log_fmt(
        format!("已安装画质包：{} v{}", lzh, located.as_ref().map(|m| m.version.as_str()).unwrap_or("?")),
        format!("Đã cài gói đồ họa: {} v{}", len, located.as_ref().map(|m| m.version.as_str()).unwrap_or("?")),
    );
    let tier = wa_tier(&id);
    let tier_is_detected = Some(tier) == detected.as_deref();
    if before.is_none() || before == Some(tier) || tier_is_detected {
        let installed = ctx.game_bin_dir.as_ref().map(|b| wh_status_detached(b)).unwrap_or("none");
        if before.is_some() && before != Some(tier) && installed == "installed" {
            // switch packs with a live install: reinstall through the caller
            reinstall(events)?;
        } else {
            let mut cfg = MsConfig::load(&ctx.paths.data_dir);
            cfg.set_gpu_pack(tier)?;
        }
    }
    Ok(id)
}

pub fn import_module_file(ctx: &ModOpsCtx, src: &Path, events: &Events) -> PR<String> {
    import_module_file_with(ctx, src, events, |_ev| {
        Err(P::new("state", "重新安装尚未就绪。", "Chưa thể cài lại."))
    })
}

struct NullStore;
impl PackStore for NullStore {
    fn entries(&self, _component: &str) -> Option<Vec<PackEntry>> {
        None
    }
    fn extract(&self, _component: &str, _name: &str, _dest: &Path) -> PR<()> {
        Err(P::new("missing-payload", "", ""))
    }
}

pub fn wh_status_detached(bin_dir: &Path) -> &'static str {
    let store = NullStore;
    let wh = Wh { store: &store, profile: crate::writes::gfx::settings::pt(None), proxy: "dxgi.dll".into() };
    wh.status(bin_dir)
}

/// `removeModule`.
pub fn remove_module(ctx: &ModOpsCtx, id: &str, events: &Events) -> PR<()> {
    if ctx.game_running {
        return Err(P::new("game-running", "游戏正在运行，请退出后再删除画质包。", "Hãy thoát game trước khi gỡ gói đồ họa."));
    }
    let reg = ctx.paths.registry();
    if let Some(p) = reg.remove_path(id) {
        let _ = ctx.host.trash(&p);
    }
    // staged copies go too
    if let Some(sd) = &ctx.paths.stage_dir {
        let st = sd.join(id);
        if st.is_dir() {
            let _ = ctx.host.trash(&st);
        }
    }
    let (lzh, len) = vt_label(id);
    events.log_fmt(
        format!("已删除画质包：{}。已装进游戏的文件不受影响，仍可在「恢复与卸载」里还原。", lzh),
        format!("Đã gỡ gói đồ họa {}. Các tệp đã cài trong game vẫn giữ nguyên (dùng mục Khôi phục để gỡ hẳn).", len),
    );
    Ok(())
}

/// `selectGpuPack` — 1:1: auto-download when missing, set config, and when
/// the game already has dlss5 installed, reinstall inside the LA lock with
/// config rollback on failure.
pub fn select_gpu_pack_with<F: FnMut(&Events) -> PR<()>>(
    ctx: &ModOpsCtx,
    tier: &str,
    events: &Events,
    mut reinstall: F,
) -> PR<()> {
    if tier != "rtx50" && tier != "rtx2040" {
        return Err(P::new("validation", "invalid enum value", "invalid enum value"));
    }
    if ctx.game_running {
        return Err(P::new("game-running", "游戏正在运行，请退出后再切换显卡画质包。", "Hãy đóng game Silver Palace trước khi đổi gói đồ họa GPU."));
    }
    let have = super::modules::tiers(&ctx.paths.registry());
    if !have.contains(&tier) {
        let id = ga_module(tier);
        events.log_fmt(
            format!("未检测到所选显卡画质包，正在自动下载（{}）…", id),
            format!("Chưa có gói đồ họa đã chọn, đang tự động tải ({})…", id),
        );
        download_module(ctx, id, events)?;
    }
    let have = super::modules::tiers(&ctx.paths.registry());
    if !have.contains(&tier) {
        return Err(P::new(
            "missing-payload",
            "还没有这个显卡的画质包，请先在「软件更新」页下载。",
            "Chưa có gói đồ họa cho GPU này. Hãy kiểm tra kết nối mạng hoặc vào mục Cập nhật để tải.",
        ));
    }
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let prev = cfg.gpu_pack();
    cfg.set_gpu_pack(tier)?;
    let installed = ctx.game_bin_dir.as_ref().map(|b| wh_status_detached(b)).unwrap_or("none");
    if ctx.game_bin_dir.is_some() && installed == "installed" {
        if let Err(e) = reinstall(events) {
            // roll the config back so the tier matches what is in the game
            let mut cfg = MsConfig::load(&ctx.paths.data_dir);
            match &prev {
                Some(p) => {
                    let _ = cfg.set_gpu_pack(p);
                }
                None => {
                    if let Some(o) = cfg.data.as_object_mut() {
                        o.remove("gpuPack");
                        let _ = cfg.write_pub();
                    }
                }
            }
            return Err(e);
        }
    }
    let (mbzh, mben) = if tier == "rtx50" { ("RTX 50 系", "Dòng RTX 50") } else { ("RTX 20 / 30 / 40 系及其他显卡", "RTX 20, 30, 40 và các dòng khác") };
    events.log_fmt(format!("显卡画质包：{}", mbzh), format!("Gói đồ họa {}", mben));
    Ok(())
}

pub fn netdisk_link_for(offers: Option<&Value>, id: &str) -> String {
    offers
        .and_then(|o| best_offer(o, id))
        .and_then(|o| o.get("quark").and_then(|v| v.as_str()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| netdisk_url_fallback().to_string())
}

// ---------- Zs store validation wrapper ----------

pub fn validate_store(store: &dyn PackStore) -> PR<()> {
    let files = super::dlss5::zs(store)?;
    // zs already throws the corrupt text; Ka validates the component shape
    let entries = store.entries("dlss5").unwrap_or_default();
    ka_validate(&entries)?;
    let _ = files;
    Ok(())
}
