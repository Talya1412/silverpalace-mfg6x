//! Small sp:toolbox write channels ported from Electron 1.7.6.11:
//! `mod-preview` (wS), `pick-mod-library` (+YE.validate), `pick-mod-sources` (Hg),
//! `mod-shortcut` (WS/KS with the SilverKey PowerShell script).
use super::engine::{err_envelope, WriteEnv};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

// ---------- shared path helpers (Electron gn / J / Zn) ----------

fn gn_valid_folder(folder: &str) -> bool {
    // gn: empty allowed; no /\:*?"<>| ; not starting with '.'; not ending '.'/' '; len<=80
    if folder.is_empty() {
        return true;
    }
    if folder.len() > 80 {
        return false;
    }
    if folder.chars().any(|c| "/\\:*?\"<>|".contains(c)) {
        return false;
    }
    if folder.starts_with('.') {
        return false;
    }
    if folder.ends_with('.') || folder.ends_with(' ') {
        return false;
    }
    true
}

/// J(base, rel): join with validation, blocking traversal/absolute escapes.
fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') {
        return None;
    }
    let mut out = base.to_path_buf();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        if part.chars().any(|c| "<>\"|?*".contains(c)) {
            return None;
        }
        out.push(part);
    }
    let b = base.to_string_lossy().to_lowercase();
    let o = out.to_string_lossy().to_lowercase();
    if !o.starts_with(&b) {
        return None;
    }
    Some(out)
}

/// storage root: modpaths redirect when present, else `<gameDir>.ToolboxMods` (Zn).
fn storage_root(env: &WriteEnv, game_dir: &Path) -> PathBuf {
    let gf = crate::mods::modpaths::game_file(&env.user_data, game_dir);
    if let Some(v) = std::fs::read_to_string(&gf).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        if let Some(s) = v.as_str() {
            let p = PathBuf::from(s);
            if p.is_absolute() {
                return p;
            }
        }
    }
    let mut s = game_dir.to_string_lossy().to_string();
    s.push_str(".ToolboxMods");
    PathBuf::from(s)
}

// ---------- sp:toolbox:mod-preview (wS) ----------

fn sniff_image_ext(buf: &[u8]) -> Option<&'static str> {
    let at = |off: usize, bytes: &[u8]| -> bool { buf.len() >= off + bytes.len() && &buf[off..off + bytes.len()] == bytes };
    if at(0, &[137, 80, 78, 71]) {
        return Some(".png");
    }
    if at(0, &[255, 216, 255]) {
        return Some(".jpg");
    }
    if at(0, &[71, 73, 70, 56]) {
        return Some(".gif");
    }
    if at(0, &[82, 73, 70, 70]) && at(8, &[87, 69, 66, 80]) {
        return Some(".webp");
    }
    if at(0, &[66, 77]) {
        return Some(".bmp");
    }
    None
}

pub fn mod_preview(env: &WriteEnv, args: &Value) -> Value {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
    if name.is_empty() || name.contains('/') || name.contains('\\') || !gn_valid_folder(folder) {
        return err_envelope("invalid-path", "Đường dẫn mod không hợp lệ.", "Đường dẫn mod không hợp lệ.");
    }
    let Some(game) = env.game.clone() else {
        return err_envelope("no-game", "Hãy chọn đường dẫn game trước.", "Hãy chọn đường dẫn game trước.");
    };
    let root = storage_root(env, &game.root);
    let base = if folder.is_empty() {
        root.clone()
    } else {
        match safe_join(&root, folder) {
            Some(p) => p,
            None => return err_envelope("invalid-path", "Đường dẫn mod không hợp lệ.", "Đường dẫn mod không hợp lệ."),
        }
    };
    let Some(mod_dir) = safe_join(&base, name) else {
        return err_envelope("invalid-path", "Đường dẫn mod không hợp lệ.", "Đường dẫn mod không hợp lệ.");
    };
    let rd = match std::fs::read_dir(&mod_dir) {
        Ok(r) => r,
        Err(_) => return err_envelope("io", "Không tìm thấy ảnh xem trước.", "Không tìm thấy ảnh xem trước."),
    };
    let preview_re = regex::Regex::new(r"(?i)^preview_SP\.(png|jpe?g|webp|gif|bmp)$").unwrap();
    let mut found: Option<PathBuf> = None;
    for ent in rd.flatten() {
        if preview_re.is_match(&ent.file_name().to_string_lossy()) {
            found = Some(ent.path());
            break;
        }
    }
    let Some(p) = found else {
        return err_envelope("io", "Không tìm thấy ảnh xem trước.", "Không tìm thấy ảnh xem trước.");
    };
    let meta = match std::fs::metadata(&p) {
        Ok(m) => m,
        Err(_) => return err_envelope("io", "Ảnh xem trước không hợp lệ.", "Ảnh xem trước không hợp lệ."),
    };
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return err_envelope("io", "Ảnh xem trước không hợp lệ.", "Ảnh xem trước không hợp lệ.");
    }
    let buf = match std::fs::read(&p) {
        Ok(b) => b,
        Err(_) => return err_envelope("io", "Ảnh xem trước không hợp lệ.", "Ảnh xem trước không hợp lệ."),
    };
    let Some(ext) = sniff_image_ext(&buf) else {
        return err_envelope("io", "Ảnh xem trước không hợp lệ.", "Ảnh xem trước không hợp lệ.");
    };
    use base64::Engine;
    let mime = if ext == ".jpg" { "jpeg" } else { &ext[1..] };
    json!(format!("data:image/{};base64,{}", mime, base64::engine::general_purpose::STANDARD.encode(&buf)))
}

// ---------- sp:toolbox:pick-mod-sources (Hg) ----------

pub fn pick_mod_sources(env: &WriteEnv, args: &Value) -> Value {
    let kind = if let Some(arr) = args.as_array() {
        arr.first().and_then(|v| v.as_str()).unwrap_or("archive").to_string()
    } else {
        args.as_str().unwrap_or("archive").to_string()
    };
    let directory = kind == "folder";
    let pick = env.host.pick(&crate::host::PickOptions {
        title: String::new(),
        filters: vec![],
        default_path: None,
        multi: true,
        directory,
    });
    match pick {
        Ok(Some(paths)) => json!(paths.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>()),
        _ => json!([]),
    }
}

// ---------- sp:toolbox:pick-mod-library (+ YE.validate) ----------

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let al = a.to_string_lossy().to_lowercase();
    let bl = b.to_string_lossy().to_lowercase();
    let a2 = al.trim_end_matches('\\');
    let b2 = bl.trim_end_matches('\\');
    a2 == b2 || a2.starts_with(&format!("{}\\", b2)) || b2.starts_with(&format!("{}\\", a2))
}

/// Electron keeps a single module-level pending relocation (`o`): pickModLibrary
/// resets then sets it; the relocate action consumes it once.
pub static PENDING_RELOCATE: std::sync::Mutex<Option<(std::path::PathBuf, std::path::PathBuf)>> = std::sync::Mutex::new(None);

pub fn pick_mod_library(env: &WriteEnv) -> Value {
    if let Ok(mut slot) = PENDING_RELOCATE.lock() {
        *slot = None;
    }
    let Some(game) = env.game.clone() else {
        return err_envelope("no-game", "Hãy chọn đường dẫn game trước.", "Hãy chọn đường dẫn game trước.");
    };
    let pick = env.host.pick(&crate::host::PickOptions {
        title: String::new(),
        filters: vec![],
        default_path: None,
        multi: false,
        directory: true,
    });
    let picked = match pick {
        Ok(Some(paths)) => match paths.first() {
            Some(p) => p.clone(),
            None => return json!(null),
        },
        _ => return json!(null),
    };
    // YE.validate: absolute existing local dir; not the current root; must not
    // overlap the game dir, the current mod root or the modpath settings dir.
    if !picked.is_absolute() || !picked.is_dir() {
        return err_envelope("io", "Hãy chọn thư mục mod trên ổ đĩa cục bộ.", "Hãy chọn thư mục mod trên ổ đĩa cục bộ.");
    }
    let cur = storage_root(env, &game.root);
    if cur == picked {
        return err_envelope("io", "Bạn đang dùng sẵn đường dẫn mod này rồi.", "Bạn đang dùng sẵn đường dẫn mod này rồi.");
    }
    let settings = env.user_data.join("silver-mod-paths");
    for other in [&game.root, &cur, &settings] {
        if paths_overlap(other, &picked) {
            return err_envelope(
                "io",
                "Hãy chọn một thư mục riêng nằm ngoài thư mục game và kho mod hiện tại.",
                "Hãy chọn một thư mục riêng nằm ngoài thư mục game và kho mod hiện tại.",
            );
        }
    }
    if let Ok(mut slot) = PENDING_RELOCATE.lock() {
        *slot = Some((game.root.clone(), picked.clone()));
    }
    json!(picked.to_string_lossy().to_string())
}

// ---------- sp:toolbox:mod-shortcut (WS / KS) ----------

fn key_code(key: &str) -> Option<u32> {
    // jS: single alphanumeric -> uppercase char code; F1-F12 -> 111+n; punct map FB.
    if key.len() == 1 && key.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return Some(key.to_uppercase().chars().next().unwrap() as u32);
    }
    if key.len() >= 2 && key[..1].eq_ignore_ascii_case("f") {
        if let Ok(n) = key[1..].parse::<u32>() {
            if (1..=12).contains(&n) {
                return Some(111 + n);
            }
        }
    }
    match key {
        "." => Some(190),
        "," => Some(188),
        "/" => Some(191),
        ";" => Some(186),
        "'" => Some(222),
        "[" => Some(219),
        "]" => Some(221),
        "\\" => Some(220),
        "-" => Some(189),
        "=" => Some(187),
        "`" => Some(192),
        _ => None,
    }
}

fn parse_hotkeys(text: &str) -> Vec<(String, Option<u32>)> {
    // kB: lines "KEY: label" -> (key, jS(key)); keys come from before the colon.
    text.split('\n')
        .map(|l| l.trim().trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .map(|l| {
            let key = match l.find(['：', ':']) {
                Some(i) => l[..i].trim().to_string(),
                None => String::new(),
            };
            (key.clone(), if key.is_empty() { None } else { key_code(&key) })
        })
        .collect()
}

fn read_hotkeys_file(mod_dir: &Path) -> (Option<String>, Option<String>) {
    // cS: hotkeys_SP.json up to 32768 bytes, BOM stripped; value strings cap 3000.
    let Some(p) = safe_join(mod_dir, "hotkeys_SP.json") else {
        return (None, None);
    };
    let Ok(meta) = std::fs::metadata(&p) else {
        return (None, None);
    };
    if !meta.is_file() || meta.len() > 32768 {
        return (None, None);
    }
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return (None, None);
    };
    let txt = raw.trim_start_matches('\u{feff}');
    let Ok(v) = serde_json::from_str::<Value>(txt) else {
        return (None, None);
    };
    let pick = |k: &str| -> Option<String> {
        v.get(k).and_then(|x| x.as_str()).filter(|s| s.len() <= 3000).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    };
    (pick("hotkeys"), pick("hotkeysEn"))
}

const SILVER_KEY_PS: &str = include_str!("silverkey.ps1");

pub fn mod_shortcut(env: &WriteEnv, args: &Value) -> Value {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
    let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
    // zod strict: name 1-255, folder max 80, key 1-3.
    if name.is_empty() || name.len() > 255 || folder.len() > 80 || key.is_empty() || key.len() > 3 {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    // Deviation documented in docs/rust-v2.md: Electron also refuses while its own
    // window is unfocused or the mod-detail context is stale; the single-window
    // Tauri shell is foreground whenever the UI invokes this, and the PowerShell
    // script re-validates foreground ownership itself before sending anything.
    if env.game.is_none() || !env.game_running() {
        return err_envelope("state", "请先启动白银之城并进入游戏。", "Hãy mở Silver Palace và vào game trước.");
    }
    let game = env.game.clone().unwrap();
    // tI list row by (name, folder); WS requires the mod enabled.
    let rows = super::engine::scan_items(env);
    let item = rows.iter().find(|r| r.name == name && r.folder == folder);
    let Some(it) = item else {
        return err_envelope("state", "请先启用此 Mod。", "Hãy bật mod này trước.");
    };
    if !it.enabled {
        return err_envelope("state", "请先启用此 Mod。", "Hãy bật mod này trước.");
    }
    let (hk, hk_en) = read_hotkeys_file(&it.dir);
    let mut code: Option<u32> = None;
    for text in [hk, hk_en].into_iter().flatten() {
        for (k, c) in parse_hotkeys(&text) {
            if k == key && c.is_some() {
                code = c;
                break;
            }
        }
        if code.is_some() {
            break;
        }
    }
    let Some(code) = code else {
        return err_envelope("unsupported", "请刷新列表并核对快捷键。", "Hãy làm mới danh sách và kiểm tra lại phím tắt.");
    };
    // KS: powershell -EncodedCommand with SP_GAME_PATH / SP_TOOLBOX_PID / SP_KEY.
    let script_utf16: Vec<u8> = SILVER_KEY_PS.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    use base64::Engine;
    let enc = base64::engine::general_purpose::STANDARD.encode(&script_utf16);
    let ps_exe = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())
        + "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
    let verdict = env
        .host
        .spawn_capture(&crate::host::SpawnCaptureRequest {
            exe: ps_exe,
            args: vec!["-NoProfile".into(), "-NonInteractive".into(), "-EncodedCommand".into(), enc],
            env: vec![
                ("SP_GAME_PATH".into(), game.shipping_exe().to_string_lossy().to_string()),
                ("SP_TOOLBOX_PID".into(), std::process::id().to_string()),
                ("SP_KEY".into(), code.to_string()),
            ],
            timeout_ms: 8000,
        })
        .unwrap_or_else(|_| "blocked".into());
    match verdict.trim() {
        "sent" => json!(null),
        "missing" => err_envelope("state", "未找到当前游戏目录对应的白银之城窗口。", "Không tìm thấy cửa sổ Silver Palace của bản cài này."),
        "busy" => err_envelope("state", "请松开按键，在工具箱前台重试。", "Hãy thả các phím đang giữ rồi thử lại."),
        _ => err_envelope("state", "无法将按键发送到游戏，请切回游戏手动按键。", "Không gửi được phím. Hãy chuyển sang cửa sổ game và bấm thủ công."),
    }
}

// ---------- relaunch-admin (Electron Wg / XS / JB, verbatim) ----------

fn jb(t: &str) -> String {
    format!("'{}'", t.replace('\'', "''"))
}

fn xs(exe: &str, args: &[String]) -> String {
    let mapped: Vec<String> = args
        .iter()
        .map(|a| {
            let inner = if a.chars().any(|c| c.is_whitespace() || c == '"') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            };
            jb(&inner)
        })
        .collect();
    let mut out = format!("Start-Process -FilePath {} -Verb RunAs", jb(exe));
    if !mapped.is_empty() {
        out.push_str(&format!(" -ArgumentList @({})", mapped.join(",")));
    }
    out
}

fn utf16le_base64(text: &str) -> String {
    let mut bytes = Vec::new();
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    // standard base64 with padding
    const TBL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[(n >> 18) as usize & 63] as char);
        out.push(TBL[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TBL[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Electron `Wg`: relaunch the app elevated via powershell `Start-Process
/// -Verb RunAs`. Returns false when already elevated or the spawn failed.
/// In tests the host records the spawn/quit and answers success.
pub fn relaunch_admin(host: &dyn crate::host::Host, game: &str) -> bool {
    if host.is_elevated() {
        return false;
    }
    let mut args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("--game="))
        .collect();
    args.push(format!("--game={}", game));
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let cmdline = xs(&exe, &args);
    let encoded = utf16le_base64(&cmdline);
    let req = crate::host::SpawnRequest {
        exe: "powershell.exe".into(),
        args: vec![
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-EncodedCommand".into(),
            encoded,
        ],
        elevated: false,
        wait: true,
    };
    match host.spawn(&req) {
        Ok(Some(0)) | Ok(None) => {
            let _ = host.quit(0);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xs_verbatim() {
        // pin against the Electron string for exe `C:\app dir\Silvernia.exe`
        // args ["plain", "a b", `x"y`]
        let got = xs(
            "C:\\app dir\\Silvernia.exe",
            &["plain".to_string(), "a b".to_string(), "x\"y".to_string()],
        );
        let want = "Start-Process -FilePath 'C:\\app dir\\Silvernia.exe' -Verb RunAs -ArgumentList @('plain','\"a b\"','\"x\\\"y\"')";
        assert_eq!(got, want);
    }

    #[test]
    fn utf16le_b64() {
        // pin: Buffer.from("abc","utf16le").toString("base64")
        assert_eq!(utf16le_base64("abc"), "YQBiAGMA");
    }
}
