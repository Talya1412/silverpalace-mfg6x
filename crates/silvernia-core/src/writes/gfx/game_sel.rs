//! select-game / browse-game / browse-launcher (+ the internal use-launcher) —
//! exact port of `ng`/`Vt`/`pa`/`LI`/`eg`/`ig`/`qr`/`useGame`/`useLauncher` from
//! the 1.7.6.11 core. Texts verbatim in both languages.
use crate::writes::engine::{err_envelope, WriteEnv};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const CLIENT_EXE: &str = "SilverPalaceClient.exe";
pub const SHIPPING_EXE: &str = "SilverPalaceClient-Win64-Shipping.exe";

/// `UA`: layout derivation from a game root.
pub struct UaLayout {
    pub root: PathBuf,
    pub exe: PathBuf,
    pub shipping: PathBuf,
    pub bin_dir: PathBuf,
    pub project_dir: PathBuf,
    pub saved_dir: PathBuf,
}

pub fn ua(root: &Path) -> UaLayout {
    let project = root.join("SilverPalace");
    let bin = project.join("Binaries").join("Win64");
    UaLayout {
        root: root.to_path_buf(),
        exe: root.join(CLIENT_EXE),
        shipping: bin.join(SHIPPING_EXE),
        saved_dir: project.join("Saved"),
        project_dir: project,
        bin_dir: bin,
    }
}

/// `Vt`: structural validation of a candidate game root.
pub fn vt(root: &Path) -> bool {
    let l = ua(root);
    l.exe.is_file() && l.shipping.is_file() && l.project_dir.join("Content").join("Paks").is_dir()
}

/// `ig`: case-canonicalize a path against the real on-disk casing.
pub fn ig(input: &Path) -> PathBuf {
    let canon = std::fs::canonicalize(input).unwrap_or_else(|_| input.to_path_buf());
    let s = canon.to_string_lossy().to_string();
    let stripped = s.strip_prefix("\\\\?\\").map(str::to_string).unwrap_or(s);
    PathBuf::from(stripped)
}

/// `YI`: first-line JSON-array-of-objects parse used for .dat config files.
pub fn yi(text: &str) -> serde_json::Map<String, Value> {
    let first = text.trim_start_matches('\u{feff}').lines().next().unwrap_or("").trim().to_string();
    let mut out = serde_json::Map::new();
    if !first.starts_with('[') {
        return out;
    }
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&first) {
        for item in arr {
            if let Value::Object(m) = item {
                for (k, v) in m {
                    out.insert(k, v);
                }
            }
        }
    }
    out
}

/// `Ag`: read + parse a small json-ish dat file; empty map when missing/too big.
pub fn ag(path: &Path) -> serde_json::Map<String, Value> {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 256 * 1024 => {}
        _ => return serde_json::Map::new(),
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    yi(&text)
}

fn or_region(v: Option<&str>) -> &'static str {
    let t = match v {
        Some(x) => x,
        None => return "unknown",
    };
    if t.len() >= 2 && t[..2].eq_ignore_ascii_case("cn") {
        return "cn";
    }
    let low = t.to_lowercase();
    if low.starts_with("glb") || low.starts_with("global") || low.starts_with("os") || low.starts_with("oversea") {
        return "global";
    }
    "unknown"
}

pub struct Identity {
    pub region: String,
    pub platform: Option<String>,
    pub version: Option<String>,
}

/// `_E` — the bilibili CN client dir name Electron compares against.
use crate::game::BILI_DIR_NAME as CN_DIR_NAME;

/// `pa`: region/platform/version detection.
pub fn pa(root: &Path) -> Identity {
    let a = ag(&root.join("SDKGamedata").join("Version").join("game.conf.dat"));
    let mut region = or_region(a.get("gamePackageRegion").and_then(|v| v.as_str())).to_string();
    if region == "unknown" {
        let env = std::fs::read_to_string(ua(root).saved_dir.join("Env").join("LaunchEnv.ini")).unwrap_or_default();
        let mut found: Option<String> = None;
        for line in env.lines() {
            let t = line.trim();
            if t.to_lowercase().starts_with("launchregion") {
                if let Some(eq) = t.find('=') {
                    found = Some(t[eq + 1..].split_whitespace().next().unwrap_or("").to_string());
                }
                break;
            }
        }
        region = or_region(found.as_deref()).to_string();
    }
    let mut platform = a
        .get("gamePackagePlatform")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let is_bili_named = platform
        .as_deref()
        .map(|p| {
            let low = p.to_lowercase().replace(['-', '_', ' '], "");
            low.starts_with("bili") || low == "bilibili"
        })
        .unwrap_or(false);
    let has_blplatform = ua(root).bin_dir.join("BLPlatform64").join("PCGamePlatform.exe").is_file();
    let name_match = root
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase() == CN_DIR_NAME.to_lowercase())
        .unwrap_or(false);
    let is_bili = name_match || has_blplatform;
    let platform_is_taptap = platform.as_deref().map(|p| p.to_lowercase() == "taptap").unwrap_or(false);
    if region != "global" && !platform_is_taptap && (is_bili_named || is_bili) {
        region = "cn".into();
        platform = Some("bilibili".into());
    }
    let version = a
        .get("gamePackageVersion")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    Identity { region, platform, version }
}

/// `LI`: bilingual identity label.
pub fn li(id: &Identity) -> (String, String) {
    if id.platform.as_deref() == Some("bilibili") {
        return ("国服 · B服".into(), "Trung Quốc · Bilibili".into());
    }
    let (azh, aen) = match id.region.as_str() {
        "cn" => ("国服", "Trung Quốc"),
        "global" => ("国际服", "Quốc tế"),
        _ => ("未知区服", "Không rõ khu vực"),
    };
    match id.platform.as_deref().map(|p| p.to_lowercase()) {
        Some(ref pl) if pl == "taptap" => (format!("{} · TapTap", azh), format!("{} · TapTap", aen)),
        Some(ref pl) if pl == "official" => (format!("{} · 官方", azh), format!("{} · Chính thức", aen)),
        Some(ref pl) => (format!("{} · {}", azh, pl), format!("{} · {}", aen, pl)),
        None => (azh.into(), aen.into()),
    }
}

/// `eg`: newest mtime (ms) of settings/logs/localcache under Saved.
pub fn eg(root: &Path) -> u64 {
    let saved = ua(root).saved_dir;
    let mut best = 0u64;
    fn probe(p: &Path, best: &mut u64) {
        if let Ok(m) = std::fs::metadata(p) {
            if let Ok(t) = m.modified() {
                if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                    *best = (*best).max(d.as_millis() as u64);
                }
            }
        }
    }
    probe(&saved.join("Config").join("WindowsClient").join("GameUserSettings.ini"), &mut best);
    for sub in ["Logs", "LocalCache"] {
        if let Ok(rd) = std::fs::read_dir(saved.join(sub)) {
            for e in rd.flatten() {
                probe(&e.path(), &mut best);
            }
        }
    }
    best
}

/// one validated game assembly produced by `qr`.
pub struct GameCandidate {
    pub dir: PathBuf,
    pub root: PathBuf,
    pub identity: Identity,
    pub label_zh: String,
    pub label_en: String,
    pub last_played: u64,
}

fn ws_label(source: &str) -> (String, String) {
    match source {
        "manual" => ("手动选择".into(), "Chọn thủ công".into()),
        "remembered" => ("上次使用".into(), "Dùng gần nhất".into()),
        "launcher" => ("官方启动器记录".into(), "Dữ liệu trình khởi chạy".into()),
        "uninstall" => ("系统已安装程序".into(), "Ứng dụng đã cài".into()),
        "history" => ("历史记录".into(), "Lịch sử".into()),
        "shortcut" => ("快捷方式".into(), "Lối tắt".into()),
        "taptap" => ("TapTap".into(), "TapTap".into()),
        _ => ("扫描".into(), "Quét".into()),
    }
}

/// `qr`: resolve a user-supplied path to a validated game root with identity.
pub fn qr(input: &str, source: &str) -> Option<GameCandidate> {
    let dir = ng(input)?;
    let root = ig(&dir);
    let identity = pa(&root);
    let (lzh, len) = li(&identity);
    let (szh, sen) = ws_label(source);
    Some(GameCandidate {
        last_played: eg(&dir),
        label_zh: format!("{} · {}", lzh, szh),
        label_en: format!("{} · {}", len, sen),
        root,
        dir,
        identity,
    })
}

/// `ng`: candidate path resolution — exe file, dir scan, walk up to 5 levels.
pub fn ng(input: &str) -> Option<PathBuf> {
    if input.is_empty() {
        return None;
    }
    let a = PathBuf::from(input);
    let mut candidates: Vec<PathBuf> = vec![];
    if a.is_file() {
        let base = a.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if base == CLIENT_EXE.to_lowercase() {
            if let Some(d) = a.parent() {
                candidates.push(d.to_path_buf());
            }
        } else if base == SHIPPING_EXE.to_lowercase() {
            if let Some(d) = a.parent().and_then(|p| p.parent()).and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(d.to_path_buf());
            }
        } else {
            let mut s = a.parent().map(|p| p.to_path_buf());
            for _ in 0..5 {
                let Some(cur) = s else { break };
                candidates.push(cur.clone());
                let parent = cur.parent().map(|p| p.to_path_buf());
                if parent.is_none() || parent.as_deref() == Some(cur.as_path()) {
                    break;
                }
                s = parent;
            }
        }
    } else if a.is_dir() {
        candidates.push(a.clone());
        if let Ok(rd) = std::fs::read_dir(&a) {
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    candidates.push(e.path());
                    if e.file_name().to_string_lossy().to_lowercase() == "game" {
                        if let Ok(rd2) = std::fs::read_dir(e.path()) {
                            for e2 in rd2.flatten() {
                                if e2.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                                    candidates.push(e2.path());
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut s = a.parent().map(|p| p.to_path_buf());
        for _ in 0..5 {
            let Some(cur) = s else { break };
            candidates.push(cur.clone());
            let parent = cur.parent().map(|p| p.to_path_buf());
            if parent.is_none() || parent.as_deref() == Some(cur.as_path()) {
                break;
            }
            s = parent;
        }
    } else {
        return None;
    }
    candidates.into_iter().find(|c| vt(c))
}

// ---------- config persistence (od class) ----------

/// config path: `<userData>/silver/config.json` (Electron `dataDir`).
pub fn config_path(user_data: &Path) -> PathBuf {
    user_data.join("silver").join("config.json")
}

/// `ZA` — JSON.stringify(obj, null, 4) + CRLF, written atomically.
fn za_write(path: &Path, v: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ser2 = serde_json::to_string_pretty(v).unwrap_or_default();
    // serde_json pretty is 2-space; Electron uses 4-space — re-indent.
    let mut ser = reindent(&ser2);
    ser.push_str("\r\n");
    let tmp = path.with_file_name(format!(
        "{}.sp-{}.tmp",
        path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        std::process::id()
    ));
    if std::fs::write(&tmp, ser.as_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn reindent(two: &str) -> String {
    let mut out = String::with_capacity(two.len() * 2);
    for line in two.lines() {
        let lead = line.len() - line.trim_start().len();
        let depth = lead / 2;
        for _ in 0..depth * 4 {
            out.push(' ');
        }
        out.push_str(line.trim_start());
        out.push('\n');
    }
    out.pop();
    out
}

fn load_config(user_data: &Path) -> serde_json::Map<String, Value> {
    let path = config_path(user_data);
    let parse = |s: String| {
        let t = s.trim_start_matches('\u{feff}');
        serde_json::from_str::<Value>(t).ok().and_then(|v| v.as_object().cloned())
    };
    match std::fs::read_to_string(&path) {
        Ok(s) => {
            if let Some(m) = parse(s) {
                return m;
            }
            // present but corrupt json: Electron's defined recovery is the
            // rolling config.lastgood.json backup — restore from it rather
            // than writing a stripped config over the corrupt one.
            if let Ok(lg) = std::fs::read_to_string(path.with_file_name("config.lastgood.json")) {
                if let Some(m) = parse(lg) {
                    return m;
                }
            }
            serde_json::Map::new()
        }
        // missing: fresh config. unreadable (io): empty here — the atomic
        // rename in za_write will fail against the locked file, so the user's
        // data is not silently destroyed.
        Err(_) => serde_json::Map::new(),
    }
}

/// `save()` — write config + rolling config.lastgood.json when gameExe set.
fn save_config(user_data: &Path, cfg: &Value) {
    let path = config_path(user_data);
    za_write(&path, cfg);
    let non_empty = cfg.get("gameExe").and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false);
    if non_empty {
        if let Some(dir) = path.parent() {
            za_write(&dir.join("config.lastgood.json"), cfg);
        }
    }
}

/// `od.key` — strip trailing slashes, lowercase.
pub fn cfg_key(root: &Path) -> String {
    root.to_string_lossy().trim_end_matches(['/', '\\']).to_lowercase()
}

/// `config.setGame`.
pub fn set_game_exe(user_data: &Path, exe: &str) {
    let mut m = load_config(user_data);
    if m.is_empty() {
        m.insert("schemaVersion".into(), json!(1));
        m.insert("gameExe".into(), json!(""));
        m.insert("lang".into(), json!(""));
        m.insert("games".into(), json!({}));
    }
    m.insert("gameExe".into(), json!(exe));
    save_config(user_data, &Value::Object(m));
}

/// `config.setMemo` — merge into games[key], dropping keys with null value.
pub fn set_memo(user_data: &Path, root: &Path, patch: &serde_json::Map<String, Value>) {
    let rk = cfg_key(root);
    let mut m = load_config(user_data);
    let games = m.entry("games".to_string()).or_insert_with(|| json!({}));
    if let Value::Object(g) = games {
        let mut merged = g.get(&rk).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        for (k, v) in patch {
            if v.is_null() {
                merged.remove(k);
            } else {
                merged.insert(k.clone(), v.clone());
            }
        }
        g.insert(rk, Value::Object(merged));
    }
    save_config(user_data, &Value::Object(m));
}

/// `config.memo` read.
pub fn memo_get(user_data: &Path, root: &Path) -> Value {
    let rk = cfg_key(root);
    std::fs::read_to_string(config_path(user_data))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("games").and_then(|g| g.get(&rk)).cloned())
        .unwrap_or_else(|| json!({}))
}

// ---------- channels ----------

pub fn select_game(env: &WriteEnv, input: &str) -> Value {
    let Some(cand) = qr(input, "manual") else {
        return err_envelope(
            "invalid-path",
            "这不是《白银之城》的游戏目录。请选择游戏目录里的 SilverPalaceClient.exe（国服/国际服均可）。",
            "Đây không phải thư mục Silver Palace. Hãy chọn SilverPalaceClient.exe (bản CN hoặc Global).",
        );
    };
    let layout = ua(&cand.root);
    set_game_exe(&env.user_data, &layout.exe.to_string_lossy());
    crate::game::set_session_game_source(&cand.root, "manual");
    crate::status::toolbox_status(
        &crate::readers::Ctx { user_data: env.user_data.clone(), game: crate::game::resolve(&env.user_data) },
        true,
    )
}

pub fn browse_game(env: &WriteEnv) -> Value {
    let pick = env.host.pick(&crate::host::PickOptions {
        title: "Chọn tệp khởi chạy SilverPalaceClient.exe của Silver Palace".into(),
        filters: vec![("SilverPalaceClient.exe".into(), vec!["exe".into()])],
        default_path: None,
        multi: false,
        directory: false,
    });
    match pick {
        Ok(Some(paths)) => match paths.first() {
            Some(p) => select_game(env, &p.to_string_lossy()),
            None => Value::Null,
        },
        _ => Value::Null,
    }
}

pub fn use_launcher(env: &WriteEnv, path: &str) -> Value {
    let Some(game) = env.game.clone() else {
        return err_envelope("no-game", "请先在首页选择游戏目录。", "Hãy chọn thư mục game ở trang Chơi trước.");
    };
    let a = PathBuf::from(path);
    let base = a.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if base == CLIENT_EXE.to_lowercase() || base == SHIPPING_EXE.to_lowercase() {
        return err_envelope("invalid-path", "这是游戏本体，不是官方启动器。", "Đây là tệp chạy game, không phải trình khởi chạy chính thức.");
    }
    if !base.ends_with(".exe") || !a.is_file() {
        return err_envelope("invalid-path", "请选择官方启动器的 exe。", "Hãy chọn tệp .exe của trình khởi chạy chính thức.");
    }
    if !crate::game::launcher_valid(&a) {
        return err_envelope(
            "invalid-path",
            "启动器与当前游戏不匹配。请选择启动器目录里的 Launcher.exe。",
            "Trình khởi chạy không khớp với bản game này. Hãy chọn đúng Launcher.exe.",
        );
    }
    let mut patch = serde_json::Map::new();
    patch.insert("launcherExe".into(), json!(a.to_string_lossy().to_string()));
    set_memo(&env.user_data, &game.root, &patch);
    json!({"ok": true})
}

pub fn browse_launcher(env: &WriteEnv) -> Value {
    if env.game.is_none() {
        return err_envelope("no-game", "请先在首页选择游戏目录。", "Hãy chọn thư mục game ở trang Chơi trước.");
    }
    let pick = env.host.pick(&crate::host::PickOptions {
        title: "Chọn Launcher.exe của trình khởi chạy chính thức".into(),
        filters: vec![("Launcher.exe".into(), vec!["exe".into()])],
        default_path: None,
        multi: false,
        directory: false,
    });
    match pick {
        Ok(Some(paths)) => match paths.first() {
            Some(p) => use_launcher(env, &p.to_string_lossy()),
            None => Value::Null,
        },
        _ => Value::Null,
    }
}
