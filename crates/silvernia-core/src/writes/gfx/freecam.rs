//! FreeCamDither ue4ss mod — `CM`/`pM`/`uM` ported verbatim from 1.7.6.11.
//! set-freecam-dither / save-freecam-config / freecam-config channels.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{ma, te, P, PR};
use super::orch::{Events, GameLock};

pub const YE: &str = "FreeCamDither";
pub const QO: &str = ".sp-toolbox-freecam.json";
pub const MT: &[&str] = &["dwmapi.dll", "ue4ss/UE4SS.dll", "ue4ss/UE4SS-settings.ini", "ue4ss/UE4SS_SDK_Backends/UE4SS.json", "ue4ss/LICENSE"];
pub const IB: &[&str] = &["spfc.dll", "Scripts/main.lua"];

fn zi_lines(t: &str) -> Vec<String> {
    let stripped = t.strip_prefix('\u{feff}').unwrap_or(t);
    let mut lines: Vec<String> = stripped.split("\r\n").flat_map(|l| l.split('\n')).map(|s| s.to_string()).collect();
    // split(/\r?\n/) — rebuild exactly: split on \n then strip trailing \r
    lines = stripped
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines
}

fn dg_test(line: &str) -> bool {
    // /^\s*FreeCamDither\s*:/i
    let t = line.trim_start().to_lowercase();
    if !t.starts_with("freecamdither") {
        return false;
    }
    t[13..].trim_start().starts_with(':')
}

fn mm_exec(line: &str) -> Option<bool> {
    // /^\s*FreeCamDither\s*:\s*([01])\s*(?:[;#].*)?$/i — full-line match
    let t = line.trim_start().to_lowercase();
    if !t.starts_with("freecamdither") {
        return None;
    }
    let rest = t[13..].trim_start();
    let rest = rest.strip_prefix(':')?;
    let rest = rest.trim_start();
    let val = rest.chars().next()?;
    if val != '0' && val != '1' {
        return None;
    }
    let tail = rest[1..].trim_end();
    if tail.is_empty() || tail.starts_with(';') || tail.starts_with('#') {
        // trailing whitespace then optional comment — but the regex requires
        // \s*(?:[;#].*)?$ i.e. only spaces before the comment
        let after = &rest[1..];
        let stripped = after.trim_end_matches(|c: char| c.is_whitespace());
        if stripped.is_empty() || after.chars().all(|c| c.is_whitespace() || c == ';' || c == '#' || true) {
            // accept: any whitespace then optional ;/# comment
            let mut chars = after.chars().peekable();
            while chars.peek().map(|c| c.is_whitespace()).unwrap_or(false) {
                chars.next();
            }
            match chars.next() {
                None => return Some(val == '1'),
                Some(';') | Some('#') => return Some(val == '1'),
                _ => return None,
            }
        }
        let _ = tail;
    }
    None
}

fn sm(text: &str) -> bool {
    let mut out = false;
    for line in zi_lines(text) {
        if let Some(v) = mm_exec(&line) {
            out = v;
        }
    }
    out
}

/// `tB` — rewrite mods.txt adding/removing the FreeCamDither entry.
pub fn tb(text: Option<&str>, enabled: bool) -> String {
    let lines: Vec<String> = text.map(zi_lines).unwrap_or_default();
    let mut out: Vec<String> = vec![];
    let mut done = false;
    for l in lines {
        if dg_test(&l) {
            if enabled && !done {
                out.push(format!("{} : 1", YE));
                done = true;
            }
            continue;
        }
        out.push(l);
    }
    if enabled && !done {
        out.push(format!("{} : 1", YE));
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("{}\r\n", out.join("\r\n"))
    }
}

fn dm(text: &str) -> bool {
    zi_lines(text).iter().any(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') && !dg_test(l)
    })
}

fn fm(mods_dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(mods_dir) else { return false };
    for e in rd.flatten() {
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with(".sp-") && name.to_lowercase() != YE.to_lowercase() {
                return true;
            }
        }
    }
    false
}

struct NbState {
    added_base: Vec<String>,
}

fn nb(ue4ss_dir: &Path) -> Option<NbState> {
    let p = ue4ss_dir.join(QO);
    if !p.exists() {
        return None;
    }
    let v: Value = serde_json::from_str(&te(&p).ok()?).ok()?;
    let arr = v.get("addedBase")?.as_array()?;
    Some(NbState { added_base: arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect() })
}

fn payload_at(resources: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(resources.join("freecam-dither"), |acc, part| acc.join(part))
}

fn sha_of(p: &Path) -> Option<String> {
    if !p.is_file() {
        return None;
    }
    Some(crate::status::sha256_file(p))
}

fn clear_readonly(p: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(p) {
            if m.file_attributes() & 1 != 0 {
                let mut perm = m.permissions();
                perm.set_readonly(false);
                let _ = std::fs::set_permissions(p, perm);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = p;
}

fn rm_file(p: &Path) {
    if p.exists() {
        clear_readonly(p);
        let _ = std::fs::remove_file(p);
    }
}

fn rmdir_if_empty(p: &Path) {
    let _ = std::fs::remove_dir(p);
}

/// `CM` — install (enabled=true) or uninstall the FreeCamDither ue4ss mod.
pub fn cm(
    root: &Path,
    resources: &Path,
    enabled: bool,
    saved_ini: Option<&str>,
    bin_dir: &Path,
) -> PR<Value> {
    // caller (channel layer) validates the game dir + requires resourcesDir
    let ue4ss = bin_dir.join("ue4ss");
    let mods = ue4ss.join("Mods");
    let mod_dir = mods.join(YE);
    let mods_txt = mods.join("mods.txt");
    let lock = GameLock::acquire(bin_dir)?;
    let r = (|| -> PR<Value> {
        if !enabled {
            let ini_path = mod_dir.join("freecam.ini");
            let captured: Option<String> = if ini_path.exists() { te(&ini_path).ok() } else { saved_ini.map(|s| s.to_string()) };
            if mod_dir.exists() {
                let _ = std::fs::remove_dir_all(&mod_dir);
            }
            let cur = if mods_txt.exists() { te(&mods_txt).unwrap_or_default() } else { String::new() };
            let rewritten = tb(Some(&cur), false);
            if fm(&mods) || dm(&rewritten) {
                if mods_txt.exists() {
                    ma(&mods_txt, &rewritten)?;
                }
            } else {
                // no other mods: remove base ue4ss files verified by hash or addedBase
                let state = nb(&ue4ss);
                let added: std::collections::HashSet<String> = state.map(|s| s.added_base.into_iter().collect()).unwrap_or_default();
                let mut removed_ue4ss_dll = false;
                for rel in MT {
                    let target = rel.split('/').fold(bin_dir.to_path_buf(), |acc, part| acc.join(part));
                    if !target.exists() {
                        continue;
                    }
                    let mut verified = added.contains(*rel);
                    if !verified {
                        let src = payload_at(resources, rel);
                        match (sha_of(&target), sha_of(&src)) {
                            (Some(a), Some(b)) if a == b => verified = true,
                            _ => {}
                        }
                    }
                    if verified {
                        rm_file(&target);
                        if *rel == "ue4ss/UE4SS.dll" {
                            removed_ue4ss_dll = true;
                        }
                    }
                }
                if mods_txt.exists() {
                    rm_file(&mods_txt);
                }
                rm_file(&ue4ss.join(QO));
                if removed_ue4ss_dll {
                    rm_file(&ue4ss.join("UE4SS.log"));
                }
                rmdir_if_empty(&mods);
                rmdir_if_empty(&ue4ss.join("UE4SS_SDK_Backends"));
                rmdir_if_empty(&ue4ss);
            }
            let mut out = json!({"enabled": false});
            if let Some(c) = captured {
                out["savedIni"] = json!(c);
            }
            return Ok(out);
        }
        // enabled: verify payload first
        let mut need: Vec<String> = MT.iter().map(|s| s.to_string()).collect();
        for f in IB {
            need.push(format!("ue4ss/Mods/{}/{}", YE, f));
        }
        need.push(format!("ue4ss/Mods/{}/freecam.ini", YE));
        for rel in &need {
            if !payload_at(resources, rel).exists() {
                return Err(P::new(
                    "missing-payload",
                    &format!("缺少内置虚化自由视角文件：{}", rel),
                    &format!("Thiếu tệp FreeCamDither đi kèm: {}", rel),
                ));
            }
        }
        let _ = std::fs::create_dir_all(&mods);
        let state = nb(&ue4ss);
        let mut added: Vec<String> = state.map(|s| s.added_base).unwrap_or_default();
        let mut copied: Vec<PathBuf> = vec![];
        let base_result: PR<()> = (|| {
            for rel in MT {
                let target = rel.split('/').fold(bin_dir.to_path_buf(), |acc, part| acc.join(part));
                if target.exists() {
                    continue;
                }
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::copy(payload_at(resources, rel), &target).map_err(|e| super::dlss5::io_p("copy", &target, &e))?;
                if !added.iter().any(|x| x == rel) {
                    added.push(rel.to_string());
                }
                copied.push(target);
            }
            let state_json = json!({"schemaVersion": 1, "addedBase": added});
            super::dlss5::za(&ue4ss.join(QO), &state_json)?;
            Ok(())
        })();
        if let Err(e) = base_result {
            for f in copied.iter().rev() {
                rm_file(f);
            }
            return Err(e);
        }
        // freecam.ini: existing file or savedIni or payload default
        let ini_target = mod_dir.join("freecam.ini");
        let existing_ini: Option<String> = if ini_target.exists() { te(&ini_target).ok() } else { saved_ini.map(|s| s.to_string()) };
        // copy mod files into a temp sibling, verify hashes, then atomic-ish swap
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let tmp = mods.join(format!(".sp-freecam-{}{}", std::process::id(), stamp));
        let backup = mods.join(format!(".sp-freecam-old-{}-{}", std::process::id(), stamp));
        let mut swapped = false;
        let r2: PR<()> = (|| {
            for f in IB {
                let src = payload_at(resources, &format!("ue4ss/Mods/{}/{}", YE, f));
                let dst = f.split('/').fold(tmp.clone(), |acc, part| acc.join(part));
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::copy(&src, &dst).map_err(|e| super::dlss5::io_p("copy", &dst, &e))?;
                match (sha_of(&src), sha_of(&dst)) {
                    (Some(a), Some(b)) if a == b => {}
                    _ => {
                        return Err(P::new(
                            "integrity",
                            &format!("虚化自由视角文件校验失败：{}", f),
                            &format!("Kiểm tra tệp FreeCamDither thất bại: {}", f),
                        ))
                    }
                }
            }
            let ini_tmp = tmp.join("freecam.ini");
            if let Some(ini_text) = &existing_ini {
                ma(&ini_tmp, ini_text)?;
            } else {
                std::fs::copy(payload_at(resources, &format!("ue4ss/Mods/{}/freecam.ini", YE)), &ini_tmp)
                    .map_err(|e| super::dlss5::io_p("copy", &ini_tmp, &e))?;
            }
            if mod_dir.exists() {
                std::fs::rename(&mod_dir, &backup).map_err(|e| super::dlss5::io_p("rename", &backup, &e))?;
                swapped = true;
            }
            std::fs::rename(&tmp, &mod_dir).map_err(|e| super::dlss5::io_p("rename", &mod_dir, &e))?;
            if swapped {
                let _ = std::fs::remove_dir_all(&backup);
            }
            Ok(())
        })();
        if let Err(e) = r2 {
            let _ = std::fs::remove_dir_all(&tmp);
            if swapped && !mod_dir.exists() && backup.exists() {
                let _ = std::fs::rename(&backup, &mod_dir);
            }
            return Err(e);
        }
        let cur = if mods_txt.exists() { Some(te(&mods_txt).unwrap_or_default()) } else { None };
        ma(&mods_txt, &tb(cur.as_deref(), true))?;
        Ok(json!({"enabled": true}))
    })();
    lock.release();
    r
}

fn lg_exec(line: &str) -> Option<(String, String, String, String, String)> {
    // ^(\s*)([A-Za-z_]+)(\s*=\s*)([^#;\r\n]*?)(\s*(?:[#;].*)?)$
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let lead = &line[..i];
    let start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        i += 1;
    }
    if i == start {
        return None;
    }
    let key = &line[start..i];
    let estart = i;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'=' {
        return None;
    }
    i += 1;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let eq = &line[estart..i];
    let vstart = i;
    while i < bytes.len() && bytes[i] != b'#' && bytes[i] != b';' {
        i += 1;
    }
    // value is non-greedy: trailing whitespace belongs to the tail group
    let raw_val = &line[vstart..i];
    let val = raw_val.trim_end();
    let tail = &line[vstart + val.len()..];
    Some((lead.to_string(), key.to_string(), eq.to_string(), val.to_string(), tail.to_string()))
}

const WM: &[&str] = &["key_toggle", "key_dither", "key_lock", "key_forward", "key_back", "key_left", "key_right", "key_up", "key_down", "key_fast"];

fn wg(key: &str) -> bool {
    const EM: &[&str] = &[
        "SPACE", "TAB", "ENTER", "ESC", "CTRL", "LCTRL", "RCTRL", "SHIFT", "LSHIFT", "RSHIFT", "ALT", "LALT", "RALT", "INSERT", "DELETE", "HOME", "END",
        "PGUP", "PGDN", "UP", "DOWN", "LEFT", "RIGHT",
    ];
    if key.len() == 1 && key.chars().next().unwrap().is_ascii_alphanumeric() {
        return true;
    }
    if let Some(f) = key.strip_prefix('F') {
        if let Ok(n) = f.parse::<u32>() {
            if (1..=12).contains(&n) && f.len() <= 2 {
                return true;
            }
        }
    }
    if let Some(np) = key.strip_prefix("NUMPAD") {
        if np.len() == 1 && np.chars().next().unwrap().is_ascii_digit() {
            return true;
        }
    }
    if EM.contains(&key) {
        return true;
    }
    // numeric range [1-9]\d?|1\d\d|2[0-4]\d|25[0-4]
    if let Ok(n) = key.parse::<u32>() {
        if n >= 1 && n <= 254 && key.len() <= 3 && !key.starts_with('0') {
            return true;
        }
    }
    false
}

fn lm_defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("key_toggle".into(), json!("F9"));
    m.insert("key_dither".into(), json!("F8"));
    m.insert("key_lock".into(), json!("F11"));
    m.insert("key_forward".into(), json!("UP"));
    m.insert("key_back".into(), json!("DOWN"));
    m.insert("key_left".into(), json!("LEFT"));
    m.insert("key_right".into(), json!("RIGHT"));
    m.insert("key_up".into(), json!("SPACE"));
    m.insert("key_down".into(), json!("LCTRL"));
    m.insert("key_fast".into(), json!("SHIFT"));
    m.insert("sensitivity".into(), json!(0.1));
    m.insert("speed".into(), json!(600));
    m.insert("fast".into(), json!(4));
    m.insert("anti_dither".into(), json!(true));
    m.insert("keyboard_hook".into(), json!(true));
    m
}

/// `$o` — parse a freecam.ini text into typed values over the defaults.
pub fn parse_ini_values(text: Option<&str>) -> Map<String, Value> {
    let mut raw: Map<String, Value> = Map::new();
    if let Some(t) = text {
        for line in t.strip_prefix('\u{feff}').unwrap_or(t).split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let lt = line.trim_start();
            if lt.starts_with('#') || lt.starts_with(';') {
                continue;
            }
            if let Some((_lead, key, _eq, val, _tail)) = lg_exec(line) {
                raw.insert(key.to_lowercase(), json!(val.trim()));
            }
        }
    }
    let mut out = lm_defaults();
    for n in WM {
        if let Some(v) = raw.get(*n).and_then(|x| x.as_str()) {
            let up = v.to_uppercase();
            if !up.is_empty() && wg(&up) {
                out.insert(n.to_string(), json!(up));
            }
        }
    }
    for n in ["sensitivity", "speed", "fast"] {
        if let Some(v) = raw.get(n).and_then(|x| x.as_str()) {
            if v.is_empty() {
                continue;
            }
            if let Ok(num) = v.parse::<f64>() {
                let ok = match n {
                    "sensitivity" => num >= 0.01 && num <= 1.0,
                    "speed" => num.fract() == 0.0 && num >= 50.0 && num <= 10000.0,
                    "fast" => num >= 1.0 && num <= 20.0,
                    _ => false,
                };
                if ok {
                    if n == "speed" {
                        out.insert(n.into(), json!(num as i64));
                    } else {
                        out.insert(n.into(), json!(num));
                    }
                }
            }
        }
    }
    for n in ["anti_dither", "keyboard_hook"] {
        if let Some(v) = raw.get(n).and_then(|x| x.as_str()) {
            if v == "0" || v == "1" {
                out.insert(n.into(), json!(v == "1"));
            }
        }
    }
    out
}

fn dm_ser(v: &Value) -> String {
    match v {
        Value::Bool(b) => {
            if *b {
                "1".into()
            } else {
                "0".into()
            }
        }
        // JS String(number): integral values print without a fraction part
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() && f.abs() < 1e15 {
                    return format!("{}", f as i64);
                }
            }
            n.to_string()
        }
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

/// `QM` — merge values into an existing ini text, preserving comments/layout.
pub fn qm_merge(text: Option<&str>, values: &Map<String, Value>) -> String {
    let mut lines: Vec<String> = match text {
        Some(t) => {
            let stripped = t.strip_prefix('\u{feff}').unwrap_or(t);
            stripped.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
        }
        None => vec![],
    };
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    let mut remaining: Map<String, Value> = values.clone();
    let mut out: Vec<String> = vec![];
    for line in lines {
        let lt = line.trim_start();
        if lt.starts_with('#') || lt.starts_with(';') {
            out.push(line);
            continue;
        }
        if let Some((lead, key, eq, _val, tail)) = lg_exec(&line) {
            let lk = key.to_lowercase();
            if remaining.contains_key(&lk) {
                let v = dm_ser(remaining.get(&lk).unwrap());
                remaining.remove(&lk);
                out.push(format!("{}{}{}{}{}", lead, key, eq, v, tail));
                continue;
            }
        }
        out.push(line);
    }
    for (k, v) in &remaining {
        out.push(format!("{}={}", k, dm_ser(v)));
    }
    format!("{}\r\n", out.join("\r\n"))
}

/// `Sg` — the live anti-dither state file written by the running mod.
pub fn sg(bin_dir: &Path) -> Option<bool> {
    let p = bin_dir.join("ue4ss").join("Mods").join(YE).join("dither_state.txt");
    let meta = std::fs::metadata(&p).ok()?;
    if !meta.is_file() || meta.len() > 3 {
        return None;
    }
    let txt = te(&p).ok()?;
    let t = txt.trim_end_matches(['\r', '\n']);
    if t == "1" {
        Some(true)
    } else if t == "0" {
        Some(false)
    } else {
        None
    }
}

/// `Qg` — installed detection: all payload files present + mods.txt enabled.
pub fn qg(bin_dir: &Path) -> bool {
    let mod_dir = bin_dir.join("ue4ss").join("Mods").join(YE);
    let mods_txt = bin_dir.join("ue4ss").join("Mods").join("mods.txt");
    if !bin_dir.join("dwmapi.dll").exists() || !bin_dir.join("ue4ss").join("UE4SS.dll").exists() {
        return false;
    }
    if !mod_dir.join("spfc.dll").exists() {
        return false;
    }
    if !mod_dir.join("Scripts").join("main.lua").exists() && !mod_dir.join("main.lua").exists() {
        return false;
    }
    if !mods_txt.exists() {
        return false;
    }
    let txt = te(&mods_txt).unwrap_or_default();
    sm(&txt)
}

fn hg(bin_dir: &Path) -> PathBuf {
    bin_dir.join("ue4ss").join("Mods").join(YE).join("freecam.ini")
}

/// `uM` — freecam-config read: current values + installed + live anti-dither.
pub fn um(bin_dir: &Path, saved_ini: Option<&str>) -> Value {
    let installed = qg(bin_dir);
    let ini_path = hg(bin_dir);
    let text: Option<String> = if ini_path.exists() {
        te(&ini_path).ok()
    } else {
        saved_ini.map(|s| s.to_string())
    };
    let values = parse_ini_values(text.as_deref());
    let mut out = Map::new();
    out.insert("installed".into(), json!(installed));
    out.insert("values".into(), Value::Object(values));
    if installed {
        if let Some(v) = sg(bin_dir) {
            out.insert("lastAntiDither".into(), json!(v));
        }
    }
    Value::Object(out)
}

fn js_typename(v: Option<&Value>) -> &'static str {
    match v {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn zissue_invalid_type(expected: &str, key: &str, recv: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("expected".into(), json!(expected));
    if expected == "int" {
        m.insert("format".into(), json!("safeint"));
    }
    m.insert("code".into(), json!("invalid_type"));
    m.insert("path".into(), if key.is_empty() { json!([]) } else { json!([key]) });
    m.insert("message".into(), json!(format!("Invalid input: expected {}, received {}", expected, recv)));
    m
}

fn zissue_range(small: bool, limit: f64, key: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("origin".into(), json!("number"));
    m.insert("code".into(), json!(if small { "too_small" } else { "too_big" }));
    let limv = if limit.fract() == 0.0 { json!(limit as i64) } else { json!(limit) };
    m.insert(if small { "minimum" } else { "maximum" }.into(), limv);
    m.insert("inclusive".into(), json!(true));
    m.insert("path".into(), json!([key]));
    let lim = if limit.fract() == 0.0 { format!("{}", limit as i64) } else { format!("{}", limit) };
    m.insert(
        "message".into(),
        json!(format!("Too {}: expected number to be {}{}", if small { "small" } else { "big" }, if small { ">=" } else { "<=" }, lim)),
    );
    m
}

/// `jI` strict zod object, exact v4 issue serialization.
fn validate_values(v: &Value) -> Result<Map<String, Value>, Vec<Map<String, Value>>> {
    const KEYS: &[&str] = &[
        "key_toggle", "key_dither", "key_lock", "key_forward", "key_back", "key_left", "key_right", "key_up", "key_down", "key_fast",
    ];
    let mut issues: Vec<Map<String, Value>> = vec![];
    let obj = match v.as_object() {
        Some(o) => o.clone(),
        None => {
            return Err(vec![zissue_invalid_type("object", "", js_typename(Some(v)))]);
        }
    };
    let mut out: Map<String, Value> = Map::new();
    for k in KEYS {
        let val = obj.get(*k);
        match val {
            Some(Value::String(st)) => {
                let up = st.trim().to_uppercase();
                if wg(&up) {
                    out.insert(k.to_string(), json!(up));
                } else {
                    let mut m = Map::new();
                    m.insert("code".into(), json!("custom"));
                    m.insert("path".into(), json!([k]));
                    m.insert("message".into(), json!("Unsupported key name"));
                    issues.push(m);
                }
            }
            other => issues.push(zissue_invalid_type("string", k, js_typename(other))),
        }
    }
    {
        let k = "sensitivity";
        match obj.get(k) {
            Some(Value::Number(n)) => {
                let f = n.as_f64().unwrap_or(f64::NAN);
                if f < 0.01 {
                    issues.push(zissue_range(true, 0.01, k));
                } else if f > 1.0 {
                    issues.push(zissue_range(false, 1.0, k));
                } else {
                    out.insert(k.into(), json!(f));
                }
            }
            other => issues.push(zissue_invalid_type("number", k, js_typename(other))),
        }
    }
    {
        let k = "speed";
        match obj.get(k) {
            Some(Value::Number(n)) => {
                let f = n.as_f64().unwrap_or(f64::NAN);
                if f.fract() != 0.0 || !f.is_finite() {
                    issues.push(zissue_invalid_type("int", k, "number"));
                } else if f < 50.0 {
                    issues.push(zissue_range(true, 50.0, k));
                } else if f > 10000.0 {
                    issues.push(zissue_range(false, 10000.0, k));
                } else {
                    out.insert(k.into(), json!(f as i64));
                }
            }
            other => issues.push(zissue_invalid_type("number", k, js_typename(other))),
        }
    }
    {
        let k = "fast";
        match obj.get(k) {
            Some(Value::Number(n)) => {
                let f = n.as_f64().unwrap_or(f64::NAN);
                if f < 1.0 {
                    issues.push(zissue_range(true, 1.0, k));
                } else if f > 20.0 {
                    issues.push(zissue_range(false, 20.0, k));
                } else {
                    out.insert(k.into(), json!(f));
                }
            }
            other => issues.push(zissue_invalid_type("number", k, js_typename(other))),
        }
    }
    for k in ["anti_dither", "keyboard_hook"] {
        match obj.get(k) {
            Some(Value::Bool(b)) => {
                out.insert(k.into(), json!(b));
            }
            other => issues.push(zissue_invalid_type("boolean", k, js_typename(other))),
        }
    }
    let allowed: &[&str] = &[
        "key_toggle", "key_dither", "key_lock", "key_forward", "key_back", "key_left", "key_right", "key_up", "key_down", "key_fast", "sensitivity", "speed",
        "fast", "anti_dither", "keyboard_hook",
    ];
    let extra: Vec<String> = obj.keys().filter(|k| !allowed.contains(&k.as_str())).cloned().collect();
    if !extra.is_empty() {
        let mut m = Map::new();
        m.insert("code".into(), json!("unrecognized_keys"));
        m.insert("keys".into(), json!(extra));
        m.insert("path".into(), Value::Array(vec![]));
        let quoted: Vec<String> = extra.iter().map(|k| format!("\"{}\"", k)).collect();
        let msg = if extra.len() == 1 {
            format!("Unrecognized key: {}", quoted.join(", "))
        } else {
            format!("Unrecognized keys: {}", quoted.join(", "))
        };
        m.insert("message".into(), json!(msg));
        issues.push(m);
    }
    if issues.is_empty() {
        Ok(out)
    } else {
        Err(issues)
    }
}

fn zod_envelope(issues: &[Map<String, Value>]) -> P {
    // JSON.stringify(issues, null, 2) — both languages identical
    let arr = Value::Array(issues.iter().cloned().map(Value::Object).collect());
    let txt = serde_json::to_string_pretty(&arr).unwrap_or_default();
    P::new("io", &txt, &txt)
}

/// `pM` — save-freecam-config: merge validated values into the live ini (or
/// return them as savedIni when the mod is not installed).
pub fn pm(bin_dir: &Path, input: &Value, saved_ini: Option<&str>) -> PR<Value> {
    let values = validate_values(input).map_err(|issues| zod_envelope(&issues))?;
    let installed = qg(bin_dir);
    let ini_path = hg(bin_dir);
    let text: Option<String> = if ini_path.exists() {
        te(&ini_path).ok()
    } else {
        saved_ini.map(|s| s.to_string())
    };
    let merged = qm_merge(text.as_deref(), &values);
    let parsed = parse_ini_values(Some(&merged));
    let mut config = Map::new();
    config.insert("installed".into(), json!(installed));
    config.insert("values".into(), Value::Object(parsed));
    if ini_path.exists() {
        ma(&ini_path, &merged)?;
        let mut out = Map::new();
        out.insert("config".into(), Value::Object(config));
        return Ok(Value::Object(out));
    }
    let mut out = Map::new();
    out.insert("config".into(), Value::Object(config));
    out.insert("savedIni".into(), json!(merged));
    Ok(Value::Object(out))
}
