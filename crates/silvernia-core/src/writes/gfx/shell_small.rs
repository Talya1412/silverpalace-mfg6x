//! silver:* shell channels ported from the 1.7.6.11 main-process wiring
//! (not the toolbox core class): launch-args, fps-osd, proxy-dll.
//! Electron throws plain Errors here; the port returns the __spInvokeError
//! sentinel with `Error: <text>` so the shim raises the same rejection string.
use super::settings::{ha, ie, se};
use crate::writes::engine::WriteEnv;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Electron's `qS` wrapper resolves handler errors as
/// `{ok:false,error:{code:"io",message:{zh:msg,en:msg}}}` — plain Errors carry
/// the same text in both languages.
fn invoke_err(msg: &str) -> Value {
    crate::writes::engine::err_envelope("io", msg, msg)
}

fn game_dir_or_err(env: &WriteEnv) -> Result<PathBuf, Value> {
    match &env.game {
        Some(g) => Ok(g.root.clone()),
        None => Err(invoke_err("Hãy chọn thư mục game trước.")),
    }
}

fn game_running() -> bool {
    crate::process::find_process("SilverPalaceClient-Win64-Shipping.exe") || crate::process::find_process("SilverPalaceClient.exe")
}

fn bin_dir(root: &Path) -> PathBuf {
    root.join("SilverPalace").join("Binaries").join("Win64")
}

// ---------- launch-args ----------

fn mgr_settings_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());
    PathBuf::from(base).join("SilverPalaceManager").join("settings.json")
}

fn ws_read_json(fp: &Path, def: Value) -> Value {
    match std::fs::read_to_string(fp) {
        Ok(s) => serde_json::from_str(&s).unwrap_or(def),
        Err(_) => def,
    }
}

/// Shared-app settings file: exists-but-unreadable/corrupt must refuse rather
/// than clobber the other app's keys with defaults (safer-than-Electron deviation).
fn ws_read_json_strict(fp: &Path, def: Value) -> Result<Value, ()> {
    if !fp.exists() {
        return Ok(def);
    }
    match std::fs::read_to_string(fp) {
        Ok(s) => serde_json::from_str(&s).map_err(|_| ()),
        Err(_) => Err(()),
    }
}

fn ws_write_json(fp: &Path, val: &Value) -> std::io::Result<()> {
    if let Some(p) = fp.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = fp.with_extension("json.tmp");
    let ser = serde_json::to_string_pretty(val).unwrap_or_default();
    std::fs::write(&tmp, ser)?;
    std::fs::rename(&tmp, fp)?;
    Ok(())
}

/// `_auSanitizeArgs`.
pub fn sanitize_args(raw: &str) -> String {
    let allow = regex::Regex::new(r"^[\-/][A-Za-z0-9_.:=\-]{1,64}$").unwrap();
    let deny = regex::Regex::new(r"(?i)^[-/](?:exec|cmd|run=|script|dll|inject|python|eval|consolecommand|fileopenlog|abslog|log=.*\.\.)").unwrap();
    let mut out: Vec<String> = vec![];
    for tok in raw.split_whitespace() {
        let t = tok.trim();
        if t.is_empty() || !allow.is_match(t) || t.contains("..") || deny.is_match(t) {
            continue;
        }
        out.push(t.to_string());
        if out.len() >= 16 {
            break;
        }
    }
    out.join(" ")
}

pub fn launch_args_get(_env: &WriteEnv) -> Value {
    let sp = mgr_settings_path();
    let raw = ws_read_json(&sp, json!({}));
    json!({"ok": true, "args": raw.get("launch_args").and_then(|v| v.as_str()).unwrap_or("").to_string()})
}

pub fn launch_args_set(_env: &WriteEnv, raw: &str) -> Value {
    // zod: string().max(300) — validated by the dispatch layer upstream;
    // here mirror the rejection for oversized input.
    if raw.chars().count() > 300 {
        return invoke_err(&format!("String must contain at most 300 character(s)"));
    }
    let clean = sanitize_args(raw);
    let sp = mgr_settings_path();
    let mut cur = match ws_read_json_strict(&sp, json!({"game_dir": "", "launcher_exe": "", "fast_launch": true, "lang": "en"})) {
        Ok(v) => v,
        Err(_) => return invoke_err("Không đọc được settings.json (tệp bị hỏng hoặc đang bị khóa)."),
    };
    cur["launch_args"] = json!(clean);
    if ws_write_json(&sp, &cur).is_err() {
        return invoke_err("Không ghi được settings.json");
    }
    json!({"ok": true, "args": clean})
}

// ---------- fps-osd ----------

fn fps_norm_key(spec: &str, fallback: &str) -> String {
    let s = spec.trim();
    if s.is_empty() {
        return "0,0,0,0".into();
    }
    if regex::Regex::new(r"^\d{1,3},[01],[01],[01]$").unwrap().is_match(s) {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

fn rgba_to_hex(val: Option<String>) -> (String, f64) {
    let parts: Vec<f64> = val
        .unwrap_or_default()
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .collect();
    if parts.len() < 3 {
        return ("#ffe29c".into(), 1.0);
    }
    let toh = |v: f64| format!("{:02x}", (v * 255.0).round().clamp(0.0, 255.0) as i64);
    let alpha = if parts.len() >= 4 { parts[3].clamp(0.3, 1.0) } else { 1.0 };
    (format!("#{}{}{}", toh(parts[0]), toh(parts[1]), toh(parts[2])), (alpha * 100.0).round() / 100.0)
}

fn hex_to_rgba(hex: &str, alpha: f64) -> String {
    let h = hex.trim().trim_start_matches('#');
    let parse = |a: usize, b: usize, d: f64| u32::from_str_radix(&h[a..b], 16).map(|v| v as f64 / 255.0).unwrap_or(d);
    let ok = h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit());
    let (r, g, b) = if ok {
        (parse(0, 2, 1.0), parse(2, 4, 0.886275), parse(4, 6, 0.611765))
    } else {
        (1.0, 0.886275, 0.611765)
    };
    let a = alpha.clamp(0.3, 1.0);
    format!("{:.6},{:.6},{:.6},{:.6}", r, g, b, a)
}

fn fps_read_state(ini_text: &str) -> Value {
    let g = |sec: &str, key: &str| ha(ini_text, sec, key);
    let (hex, alpha) = rgba_to_hex(g("STYLE", "ColFPSText"));
    let pos_raw = g("OVERLAY", "FPSPosition").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let scale_raw = g("STYLE", "FPSScale").and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0);
    let scale = if scale_raw.is_finite() { scale_raw.clamp(0.6, 2.5) } else { 1.0 };
    let scale = (scale * 100.0).round() / 100.0;
    json!({
        "available": true,
        "showFps": g("OVERLAY", "ShowFPS").as_deref() == Some("1"),
        "showFrameTime": g("OVERLAY", "ShowFrameTime").as_deref() == Some("1"),
        "showClock": g("OVERLAY", "ShowClock").as_deref() == Some("1"),
        "clockFormat": if g("OVERLAY", "ClockFormat").as_deref() == Some("1") { 1 } else { 0 },
        "position": pos_raw.clamp(0, 3),
        "noFontScaling": g("OVERLAY", "NoFontScaling").as_deref() == Some("1"),
        "showPresetName": g("OVERLAY", "ShowPresetName").as_deref() == Some("1"),
        "showPresetTransition": g("OVERLAY", "ShowPresetTransitionMessage").as_deref() == Some("1"),
        "showScreenshotMsg": g("OVERLAY", "ShowScreenshotMessage").as_deref() != Some("0"),
        "fpsScale": scale,
        "textColor": hex,
        "textAlpha": alpha,
        "keyFps": fps_norm_key(&g("INPUT", "KeyFPS").unwrap_or_default(), "0,0,0,0"),
        "keyFrametime": fps_norm_key(&g("INPUT", "KeyFrametime").unwrap_or_default(), "0,0,0,0"),
        "presetPath": g("GENERAL", "PresetPath").unwrap_or_default().rsplit(|c: char| c == '/' || c == '\u{5c}').next().unwrap_or("").to_string(),
    })
}

pub fn fps_osd_get(env: &WriteEnv) -> Value {
    let running = game_running();
    let root = match &env.game {
        Some(g) => g.root.clone(),
        None => return json!({"ok": true, "available": false, "running": running}),
    };
    let ini_path = bin_dir(&root).join("ReShade.ini");
    if !ini_path.is_file() {
        return json!({"ok": true, "available": false, "running": running});
    }
    let text = match crate::edittext::read_text_for_edit(&ini_path) {
        Ok(Some(et)) => et.text,
        _ => return json!({"ok": true, "available": false, "running": running}),
    };
    let mut out = fps_read_state(&text);
    out["ok"] = json!(true);
    out["running"] = json!(running);
    out
}

pub fn fps_osd_set(env: &WriteEnv, patch: &Value) -> Value {
    let root = match game_dir_or_err(env) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if game_running() {
        return invoke_err("Hãy thoát game trước khi lưu để ReShade không ghi đè ReShade.ini.");
    }
    let ini_path = bin_dir(&root).join("ReShade.ini");
    if !ini_path.is_file() {
        return invoke_err("Chưa thấy ReShade.ini. Hãy cài ReShade DLSS5 trước.");
    }
    let et = match crate::edittext::read_text_for_edit(&ini_path) {
        Ok(Some(et)) => et,
        Ok(None) => return invoke_err("Chưa thấy ReShade.ini. Hãy cài ReShade DLSS5 trước."),
        Err(e) => return invoke_err(&format!("Không đọc được ReShade.ini: {}", e)),
    };
    let p = patch;
    let cur = fps_read_state(&et.text);
    let bool_or = |k: &str| p.get(k).and_then(|v| v.as_bool()).unwrap_or_else(|| cur.get(k).and_then(|v| v.as_bool()).unwrap_or(false));
    let pos = if p.get("position").and_then(|v| v.as_i64()).is_some() {
        p["position"].as_i64().unwrap().clamp(0, 3)
    } else {
        cur["position"].as_i64().unwrap_or(0)
    };
    let clock_format = match p.get("clockFormat").and_then(|v| v.as_i64()) {
        Some(1) => 1,
        Some(0) => 0,
        _ => cur["clockFormat"].as_i64().unwrap_or(0),
    };
    let fps_scale = match p.get("fpsScale").and_then(|v| v.as_f64()) {
        Some(v) if v.is_finite() => ((v.clamp(0.6, 2.5)) * 100.0).round() / 100.0,
        _ => cur["fpsScale"].as_f64().unwrap_or(1.0),
    };
    let text_color = match p.get("textColor").and_then(|v| v.as_str()) {
        Some(c) if regex::Regex::new(r"(?i)^#?[0-9a-f]{6}$").unwrap().is_match(c) => {
            format!("#{}", c.trim_start_matches('#').to_lowercase())
        }
        _ => cur["textColor"].as_str().unwrap_or("#ffe29c").to_string(),
    };
    let text_alpha = match p.get("textAlpha").and_then(|v| v.as_f64()) {
        Some(v) if v.is_finite() => ((v.clamp(0.3, 1.0)) * 100.0).round() / 100.0,
        _ => cur["textAlpha"].as_f64().unwrap_or(1.0),
    };
    let key_fps = match p.get("keyFps").and_then(|v| v.as_str()) {
        Some(k) => fps_norm_key(k, cur["keyFps"].as_str().unwrap_or("0,0,0,0")),
        None => cur["keyFps"].as_str().unwrap_or("0,0,0,0").to_string(),
    };
    let key_frametime = match p.get("keyFrametime").and_then(|v| v.as_str()) {
        Some(k) => fps_norm_key(k, cur["keyFrametime"].as_str().unwrap_or("0,0,0,0")),
        None => cur["keyFrametime"].as_str().unwrap_or("0,0,0,0").to_string(),
    };
    let is_crlf = et.text.contains("\r\n");
    let mut text = ie(
        &et.text,
        "OVERLAY",
        &[
            ("ShowFPS".into(), if bool_or("showFps") { "1".into() } else { "0".into() }),
            ("ShowFrameTime".into(), if bool_or("showFrameTime") { "1".into() } else { "0".into() }),
            ("ShowClock".into(), if bool_or("showClock") { "1".into() } else { "0".into() }),
            ("ClockFormat".into(), clock_format.to_string()),
            ("FPSPosition".into(), pos.to_string()),
            ("NoFontScaling".into(), if bool_or("noFontScaling") { "1".into() } else { "0".into() }),
            ("ShowPresetName".into(), if bool_or("showPresetName") { "1".into() } else { "0".into() }),
            ("ShowPresetTransitionMessage".into(), if bool_or("showPresetTransition") { "1".into() } else { "0".into() }),
            ("ShowScreenshotMessage".into(), if bool_or("showScreenshotMsg") { "1".into() } else { "0".into() }),
        ],
    );
    text = ie(
        &text,
        "STYLE",
        &[
            ("FPSScale".into(), format!("{:.6}", fps_scale)),
            ("ColFPSText".into(), hex_to_rgba(&text_color, text_alpha)),
        ],
    );
    text = ie(&text, "INPUT", &[("KeyFPS".into(), key_fps.clone()), ("KeyFrametime".into(), key_frametime.clone())]);
    text = ie(&text, "FGStats", &[("Show".into(), "0".into())]);
    if is_crlf {
        text = regex::Regex::new(r"\r?\n").unwrap().replace_all(&text, "\r\n").to_string();
    }
    let bytes = et.encode(&text);
    if crate::writes::engine::atomic_write(&ini_path, &bytes).is_err() {
        return invoke_err("Không ghi được ReShade.ini.");
    }
    let mut out = json!({
        "ok": true,
        "running": false,
        "showFps": bool_or("showFps"),
        "showFrameTime": bool_or("showFrameTime"),
        "showClock": bool_or("showClock"),
        "clockFormat": clock_format,
        "position": pos,
        "noFontScaling": bool_or("noFontScaling"),
        "showPresetName": bool_or("showPresetName"),
        "showPresetTransition": bool_or("showPresetTransition"),
        "showScreenshotMsg": bool_or("showScreenshotMsg"),
        "fpsScale": fps_scale,
        "textColor": text_color,
        "textAlpha": text_alpha,
        "keyFps": key_fps,
        "keyFrametime": key_frametime,
    });
    out["presetPath"] = cur["presetPath"].clone();
    out
}

// ---------- proxy-dll ----------

/// `_auIdentifyProxy`.
pub fn identify_proxy(fp: &Path) -> Value {
    let meta = match std::fs::metadata(fp) {
        Ok(m) if m.is_file() => m,
        _ => return json!({"present": false, "size": 0, "owner": "empty"}),
    };
    let size = meta.len();
    let bytes = match std::fs::read(fp) {
        Ok(b) => b,
        Err(_) => return json!({"present": true, "size": size, "owner": "unknown"}),
    };
    let txt = if size <= 16_777_216 {
        String::from_utf8_lossy(&bytes).to_string()
    } else {
        let head = &bytes[..1_048_576.min(bytes.len())];
        let tail_start = bytes.len().saturating_sub(4_194_304);
        let mut s = String::from_utf8_lossy(head).to_string();
        s.push_str(&String::from_utf8_lossy(&bytes[tail_start..]));
        s
    };
    let owner = if regex::Regex::new(r"(?i)Everlight|AuroraTeam|Aurora's Engine").unwrap().is_match(&txt) {
        "everlight"
    } else if regex::Regex::new(r"(?i)UE4SS").unwrap().is_match(&txt) {
        "ue4ss"
    } else if regex::Regex::new(r"(?i)ViModLoader").unwrap().is_match(&txt) {
        "vimod"
    } else if regex::Regex::new(r"(?i)ReShade").unwrap().is_match(&txt) {
        "reshade"
    } else {
        "unknown"
    };
    json!({"present": true, "size": size, "owner": owner})
}

const PROXY_SLOTS: [&str; 6] = ["dbghelp.dll", "winmm.dll", "version.dll", "dwmapi.dll", "xinput1_4.dll", "d3d12.dll"];
const PROXY_PROTECTED: [&str; 3] = ["dwmapi.dll", "xinput1_4.dll", "d3d12.dll"];

pub fn proxy_dll_status(env: &WriteEnv) -> Value {
    let running = game_running();
    let root = match &env.game {
        Some(g) => g.root.clone(),
        None => return json!({"ok": true, "proxies": [], "activeEverlight": ""}),
    };
    let w64 = bin_dir(&root);
    let mut proxies = vec![];
    let mut active = String::new();
    for nm in PROXY_SLOTS {
        let info = identify_proxy(&w64.join(nm));
        if info.get("owner").and_then(|v| v.as_str()) == Some("everlight") && active.is_empty() {
            active = nm.trim_end_matches(".dll").to_string();
        }
        let mut o = json!({"name": nm});
        o["present"] = info["present"].clone();
        o["size"] = info["size"].clone();
        o["owner"] = info["owner"].clone();
        o["protected"] = json!(PROXY_PROTECTED.contains(&nm));
        proxies.push(o);
    }
    json!({"ok": true, "proxies": proxies, "activeEverlight": active, "running": running})
}

pub fn proxy_dll_set(env: &WriteEnv, mode: &str) -> Value {
    if !matches!(mode, "dbghelp" | "winmm" | "version") {
        return invoke_err("Invalid enum value. Expected 'dbghelp' | 'winmm' | 'version'");
    }
    let root = match game_dir_or_err(env) {
        Ok(r) => r,
        Err(e) => return e,
    };
    if game_running() {
        return invoke_err("Hãy thoát game trước khi đổi Proxy DLL.");
    }
    let w64 = bin_dir(&root);
    let allowed = ["dbghelp.dll", "winmm.dll", "version.dll"];
    let mut cur_path = PathBuf::new();
    let mut cur_name = String::new();
    for nm in allowed {
        let fp = w64.join(nm);
        let inf = identify_proxy(&fp);
        if inf.get("owner").and_then(|v| v.as_str()) == Some("everlight") {
            cur_path = fp;
            cur_name = nm.into();
            break;
        }
    }
    if cur_name.is_empty() {
        return invoke_err("Không tìm thấy Proxy DLL Everlight trong Binaries\\Win64.");
    }
    let dst_name = format!("{}.dll", mode);
    let dst_path = w64.join(&dst_name);
    if cur_name == dst_name {
        return json!({"ok": true, "activeEverlight": mode});
    }
    let dst_info = identify_proxy(&dst_path);
    if dst_info.get("present").and_then(|v| v.as_bool()).unwrap_or(false) && dst_info.get("owner").and_then(|v| v.as_str()) != Some("everlight") {
        return invoke_err(&format!(
            "Tệp {} đang thuộc thành phần khác ({}) — không ghi đè để tránh xung đột.",
            dst_name,
            dst_info.get("owner").and_then(|v| v.as_str()).unwrap_or("unknown")
        ));
    }
    if std::fs::rename(&cur_path, &dst_path).is_err() {
        return invoke_err(&format!("Không đổi được {}.", dst_name));
    }
    json!({"ok": true, "activeEverlight": mode})
}

// ---------- gemini-key / app-update-prefs (silver shell wiring, verbatim) ----------

fn sentinel_err(msg: &str) -> Value {
    // qS catches plain Errors and resolves with the io envelope (zh == en == message).
    json!({"ok": false, "error": {"code": "io", "message": {"zh": msg, "en": msg}}})
}

/// `silver:gemini-key-set`: plain-text key file in userData; empty clears.
pub fn gemini_key_set(env: &WriteEnv, raw: &Value) -> Value {
    let k = match raw {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        other => {
            // String(raw) JS coercion for non-strings: numbers/bools stringify.
            match other {
                Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            }
            .trim()
            .to_string()
        }
    };
    let fp = env.user_data.join("gemini-api-key.txt");
    if k.is_empty() {
        let _ = std::fs::remove_file(&fp);
        return json!({"ok": true, "hasKey": false});
    }
    let ws = k.chars().any(|c| c.is_whitespace());
    let len = k.encode_utf16().count();
    if ws || len < 16 || len > 200 {
        return sentinel_err("API key Gemini không hợp lệ.");
    }
    if let Some(parent) = fp.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&fp, k.as_bytes()).is_err() {
        return sentinel_err("API key Gemini không hợp lệ.");
    }
    json!({"ok": true, "hasKey": true})
}

fn su_read_prefs(user_data: &Path) -> (bool, bool) {
    let fp = user_data.join("silvernia-update.json");
    match std::fs::read_to_string(&fp) {
        Ok(text) => {
            let j: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let auto_check = j.get("autoCheck").map(|v| v.as_bool().unwrap_or(true)).unwrap_or(true);
            // `autoCheck !== false`: anything but explicit false stays true.
            let auto_check = match j.get("autoCheck") {
                Some(Value::Bool(false)) => false,
                _ => auto_check,
            };
            let auto_download = j.get("autoDownload").and_then(|v| v.as_bool()).unwrap_or(false);
            (auto_check, auto_download)
        }
        Err(_) => (true, false),
    }
}

/// `silver:app-update-prefs-set`: merge booleans, write `silvernia-update.json`
/// as JSON.stringify(next, null, 2) (no trailing newline), return next.
pub fn app_update_prefs_set(env: &WriteEnv, patch: &Value) -> Value {
    let (cur_check, cur_dl) = su_read_prefs(&env.user_data);
    let next_check = patch.get("autoCheck").and_then(|v| v.as_bool()).unwrap_or(cur_check);
    let next_dl = patch.get("autoDownload").and_then(|v| v.as_bool()).unwrap_or(cur_dl);
    let fp = env.user_data.join("silvernia-update.json");
    if let Some(parent) = fp.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ser = format!("{{\n  \"autoCheck\": {},\n  \"autoDownload\": {}\n}}", next_check, next_dl);
    let _ = std::fs::write(&fp, ser);
    json!({"autoCheck": next_check, "autoDownload": next_dl})
}

// ---------- gh-star-repo (silver shell wiring, verbatim) ----------

pub const GH_STAR_REPO: &str = "Talya1412/silvernia-launcher";

fn gh_sec_enc_read(fp: &Path) -> String {
    let raw = match std::fs::read_to_string(fp) {
        Ok(t) => t.trim().to_string(),
        Err(_) => return String::new(),
    };
    if raw.is_empty() {
        return String::new();
    }
    if let Some(rest) = raw.strip_prefix("enc:") {
        return crate::dpapi::decrypt_base64(rest).unwrap_or_default().trim().to_string();
    }
    raw
}

fn gh_write_state(user_data: &Path, body: String) {
    let fp = user_data.join("silvernia-star.json");
    if let Some(parent) = fp.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&fp, body);
}

fn gh_iso_now() -> String {
    crate::writes::gfx::presetops::iso_now()
}

/// `_ghHasGhAuth`: `gh auth status` exits clean. Recorded (and scriptable) in tests.
fn gh_has_auth(host: &dyn crate::host::Host) -> bool {
    let req = crate::host::SpawnRequest {
        exe: "gh".into(),
        args: vec!["auth".into(), "status".into()],
        elevated: false,
        wait: true,
    };
    matches!(host.spawn(&req), Ok(Some(0)))
}

/// `silver:gh-star-repo`. `put_star` performs the authenticated GitHub API PUT
/// and returns the HTTP status (None = network failure) — injected so tests
/// never touch the network.
pub fn gh_star_repo(
    env: &WriteEnv,
    host: &dyn crate::host::Host,
    put_star: &dyn Fn(&str) -> Option<u16>,
) -> Value {
    let token_fp = env.user_data.join("github-token.txt");
    let pat = gh_sec_enc_read(&token_fp);
    if !pat.is_empty() {
        if let Some(status) = put_star(&pat) {
            if status == 204 || status == 304 {
                gh_write_state(
                    &env.user_data,
                    format!("{{\"starred\":true,\"at\":\"{}\",\"method\":\"pat\"}}", gh_iso_now()),
                );
                return json!({"ok": true, "starred": true, "method": "pat"});
            }
        }
    }
    if gh_has_auth(host) {
        let req = crate::host::SpawnRequest {
            exe: "gh".into(),
            args: vec!["api".into(), "-X".into(), "PUT".into(), format!("user/starred/{}", GH_STAR_REPO)],
            elevated: false,
            wait: true,
        };
        if matches!(host.spawn(&req), Ok(Some(0))) {
            gh_write_state(
                &env.user_data,
                format!("{{\"starred\":true,\"at\":\"{}\",\"method\":\"gh\"}}", gh_iso_now()),
            );
            return json!({"ok": true, "starred": true, "method": "gh"});
        }
    }
    let _ = host.open_url(&format!("https://github.com/{}", GH_STAR_REPO));
    gh_write_state(
        &env.user_data,
        format!("{{\"starred\":false,\"openedAt\":\"{}\",\"method\":\"browser\"}}", gh_iso_now()),
    );
    json!({"ok": true, "starred": false, "method": "browser", "opened": true})
}
