//! `UQ` presets channel orchestration — the sp:presets:* write surface,
//! ported verbatim from 1.7.6.11. Helpers (ri/yq/hr/builtins/to_summary) live
//! in crate::presets (the read side); this module holds the mutations.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{io_p, ma, te, P, PR};
use super::filterops::FilterOpsCtx;
use super::orch::Events;

const QA: u64 = 4 * 1024 * 1024;

fn xe_keys() -> &'static [&'static str] {
    &["nruirenderer", "uilanguage", "uipanelsize", "uipanelx", "uipanely", "uidonotdisturb", "uiwelcomed", "uimode", "configversion"]
}

/// `Gr` — drop the UI/config keys from a dlss5 param map.
fn gr(t: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in t {
        if !xe_keys().contains(&k.to_lowercase().as_str()) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn zq_keys() -> Vec<String> {
    let mut v: Vec<String> = crate::presets::ve_keys().iter().map(|s| s.to_string()).collect();
    v.extend(xe_keys().iter().map(|s| s.to_string()));
    v.extend(["nrframegenhost", "nrframegen", "nrframegenengine", "nrframegenmultiplier", "nrxefg", "neuraluplift"].iter().map(|s| s.to_string()));
    v
}

/// `_a` — preset filename sanitizer.
pub fn sanitize_name(t: &str) -> String {
    let mut s = String::new();
    for c in t.trim().chars() {
        if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 {
            s.push('_');
        } else {
            s.push(c);
        }
    }
    // collapse runs of '_' produced by the char-class replace (electron: /[...]+/g)
    let mut collapsed = String::new();
    let mut last_us = false;
    for c in s.chars() {
        if c == '_' && last_us {
            continue;
        }
        last_us = c == '_';
        collapsed.push(c);
    }
    let mut trimmed = collapsed.trim_end_matches('.').to_string();
    // electron: replace(/\s+/g," ") — collapse whitespace runs
    let mut ws = String::new();
    let mut last_ws = false;
    for c in trimmed.chars() {
        if c.is_whitespace() {
            if !last_ws {
                ws.push(' ');
            }
            last_ws = true;
        } else {
            ws.push(c);
            last_ws = false;
        }
    }
    trimmed = ws.chars().take(60).collect::<String>().trim().to_string();
    if trimmed.is_empty() {
        "Preset".to_string()
    } else {
        trimmed
    }
}

/// `Xr` — the shared-presets .ini writer (CRLF, [RenoDX DLSS5 preset]).
pub fn xr(name: &str, params: &Map<String, Value>) -> String {
    let zq = zq_keys();
    let mut lines = vec!["[RenoDX DLSS5 preset]".to_string(), format!("Name={}", name), "Version=1".to_string()];
    for (k, v) in params {
        if zq.contains(&k.to_lowercase()) {
            continue;
        }
        if let Some(s) = v.as_str() {
            lines.push(format!("{}={}", k, s));
        }
    }
    format!("{}\r\n", lines.join("\r\n"))
}

fn kind_dir(user_dir: &Path, kind: &str) -> PathBuf {
    user_dir.join(if kind == "full" { "Full" } else { "DLSS5" })
}

fn ensure_user_dirs(user_dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(kind_dir(user_dir, "full"))?;
    std::fs::create_dir_all(kind_dir(user_dir, "dlss5"))
}

/// `uniqueFilePath` — `<dir>/<_a(name)>.<ext>`, falling to `<name> 2.<ext>` etc.
fn unique_file_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let base = sanitize_name(name);
    let mut cand = dir.join(format!("{}.{}", base, ext));
    let mut n = 2;
    while cand.exists() {
        cand = dir.join(format!("{} {}.{}", base, n, ext));
        n += 1;
    }
    cand
}

pub struct PresetOpsCtx<'a> {
    pub filters: &'a FilterOpsCtx<'a>,
    pub user_dir: PathBuf,
    pub shared_dir: PathBuf,
    pub engine: Option<String>,
    pub max_multiplier: i64,
}

pub fn iso_now() -> String {
    // electron: new Date().toISOString() — millisecond precision
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let secs = (now / 1000) as u64;
    let ms = now % 1000;
    let base = crate::presets::iso8601_pub(secs);
    base.replace(".000Z", &format!(".{:03}Z", ms))
}

fn preset_json_write(path: &Path, payload: &Value) -> PR<()> {
    ma(path, &format!("{}\n", serde_json::to_string_pretty(payload).unwrap_or_default()))
}

fn validate_payload(v: &Value) -> bool {
    // `vr` zod — schemaVersion 1, product silverpalace-preset, kind full|dlss5,
    // name 1-64, note ≤400 opt, author ≤48 opt, createdAt/updatedAt 1-64,
    // dlss5 record string 1-100 → string ≤200, filter {file 1-200, name 1-80, iniContent ≤512K opt} opt
    if v.get("schemaVersion").and_then(|x| x.as_i64()) != Some(1) {
        return false;
    }
    if v.get("product").and_then(|x| x.as_str()) != Some("silverpalace-preset") {
        return false;
    }
    match v.get("kind").and_then(|x| x.as_str()) {
        Some("full") | Some("dlss5") => {}
        _ => return false,
    }
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
    if name.trim().is_empty() || name.len() > 64 {
        return false;
    }
    if let Some(note) = v.get("note").and_then(|x| x.as_str()) {
        if note.len() > 400 {
            return false;
        }
    }
    if let Some(author) = v.get("author").and_then(|x| x.as_str()) {
        if author.len() > 48 {
            return false;
        }
    }
    for k in ["createdAt", "updatedAt"] {
        let s = v.get(k).and_then(|x| x.as_str()).unwrap_or("");
        if s.is_empty() || s.len() > 64 {
            return false;
        }
    }
    let Some(dlss5) = v.get("dlss5").and_then(|x| x.as_object()) else {
        return false;
    };
    for (k, val) in dlss5 {
        if k.is_empty() || k.len() > 100 {
            return false;
        }
        match val.as_str() {
            Some(s) if s.len() <= 200 => {}
            _ => return false,
        }
    }
    if let Some(f) = v.get("filter") {
        let file = f.get("file").and_then(|x| x.as_str()).unwrap_or("");
        let fname = f.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if file.is_empty() || file.len() > 200 || fname.is_empty() || fname.len() > 80 {
            return false;
        }
        if let Some(ic) = f.get("iniContent").and_then(|x| x.as_str()) {
            if ic.len() > 512 * 1024 {
                return false;
            }
        }
    }
    true
}

/// `resolveById` — builtin/full/dlss5/shared prefix resolution with verbatim errors.
pub fn resolve_by_id(ctx: &PresetOpsCtx, id: &str) -> PR<(Value, PathBuf, &'static str)> {
    let Some(pos) = id.find('/') else {
        return Err(P::new("invalid-path", "无效的预设编号。", "Mã cấu hình không hợp lệ."));
    };
    if pos == 0 {
        return Err(P::new("invalid-path", "无效的预设编号。", "Mã cấu hình không hợp lệ."));
    }
    let prefix = &id[..pos];
    let rest = &id[pos + 1..];
    if rest.is_empty() || rest.contains('/') || rest.contains('\\') {
        return Err(P::new("invalid-path", "无效的预设文件名。", "Tên tệp cấu hình không hợp lệ."));
    }
    if prefix == "builtin" {
        let Some(b) = crate::presets::builtins().into_iter().find(|b| b.id == id) else {
            return Err(P::new("not-installed", "找不到该内置预设。", "Không tìm thấy cấu hình mặc định."));
        };
        let params = crate::presets::builtin_dlss5_pub(b.passes);
        let payload = json!({
            "schemaVersion": 1, "product": "silverpalace-preset", "kind": "dlss5",
            "name": b.name, "note": b.note, "author": b.author,
            "createdAt": crate::presets::BUILTIN_CREATED, "updatedAt": crate::presets::BUILTIN_CREATED,
            "dlss5": params,
        });
        return Ok((payload, ctx.shared_dir.join(b.filename), "builtin"));
    }
    if prefix == "full" || prefix == "dlss5" {
        let dir = kind_dir(&ctx.user_dir, prefix);
        let path = dir.join(rest);
        if !path.exists() {
            return Err(P::new("not-installed", "找不到该预设文件，可能已被移动或删除。", "Không tìm thấy tệp cấu hình (có thể đã bị di chuyển hoặc xóa)."));
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > QA {
            return Err(P::new("not-installed", "找不到该预设文件，可能已被移动或删除。", "Không tìm thấy tệp cấu hình (có thể đã bị di chuyển hoặc xóa)."));
        }
        let txt = te(&path)?;
        let parsed: Value = serde_json::from_str(&txt).map_err(|_| io_p("parse", &path, &std::io::Error::new(std::io::ErrorKind::InvalidData, "parse")))?;
        if !validate_payload(&parsed) {
            return Err(P::new("not-installed", "找不到该预设文件，可能已被移动或删除。", "Không tìm thấy tệp cấu hình (có thể đã bị di chuyển hoặc xóa)."));
        }
        return Ok((parsed, path, "user"));
    }
    if prefix == "shared" {
        let path = ctx.shared_dir.join(rest);
        if !path.exists() {
            return Err(P::new("not-installed", "找不到该共享预设，可能已被移除。", "Không tìm thấy cấu hình dùng chung (có thể đã bị xóa)."));
        }
        let txt = te(&path)?;
        let fallback = rest.trim_end_matches(".ini").trim_end_matches(".INI");
        let Some((name, params)) = crate::presets::hr_pub(&txt, fallback) else {
            return Err(P::new("not-installed", "找不到该共享预设，可能已被移除。", "Không tìm thấy cấu hình dùng chung (có thể đã bị xóa)."));
        };
        let now = iso_now();
        let payload = json!({
            "schemaVersion": 1, "product": "silverpalace-preset", "kind": "dlss5",
            "name": name, "createdAt": now, "updatedAt": now, "dlss5": params,
        });
        return Ok((payload, path, "shared-renodx"));
    }
    Err(P::new("invalid-path", "无效的预设编号。", "Mã cấu hình không hợp lệ."))
}

fn summary(id: &str, path: &Path, payload: &Value, source: &str) -> Value {
    crate::presets::to_summary_pub(id, path, payload, source)
}

/// `saveCurrent` — capture the live ReShade.ini DLSS5 state into a user preset.
pub fn save_current(ctx: &PresetOpsCtx, ev: &Events, args: &Value) -> PR<Value> {
    let kind = args.get("kind").and_then(|x| x.as_str()).unwrap_or("dlss5");
    let name = args.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let note = args.get("note").and_then(|x| x.as_str());
    let author = args.get("author").and_then(|x| x.as_str());
    if name.trim().is_empty() || name.len() > 64 {
        return Err(P::new("invalid-path", "预设名称长度需在 1-64 个字符之间。", "Tên cấu hình cần dài 1-64 ký tự."));
    }
    let bin = ctx.filters.game_bin_dir.clone().ok_or_else(|| {
        P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.")
    })?;
    let ini_path = bin.join("ReShade.ini");
    if !ini_path.exists() {
        return Err(P::new("not-installed", "游戏里还没有 ReShade.ini，请先安装并启动一次游戏。", "Chưa có ReShade.ini trong game — hãy cài đặt và chạy game một lần trước."));
    }
    let ini_txt = te(&ini_path)?;
    let all = crate::ini::parse_all(&ini_txt);
    let mut sect = Map::new();
    for (k, v) in &all {
        if k.eq_ignore_ascii_case("RenoDX.DLSS5") {
            if let Value::Object(o) = v {
                sect = o.clone();
            }
        }
    }
    let cleaned = gr(&crate::presets::ri_pub(&sect));
    if cleaned.is_empty() {
        return Err(P::new("unsupported", "当前 ReShade.ini 中没有可保存的 DLSS5 参数。", "ReShade.ini hiện tại không có thông số DLSS5 nào để lưu."));
    }
    let mut filter = Map::new();
    if kind == "full" {
        let cur = crate::presets::current_filter_pub(&bin).unwrap_or_else(|| super::filters::JA_OFF.to_string());
        let mut ini_content: Option<String> = None;
        if cur != super::filters::JA_OFF {
            let pf = bin.join(super::filters::FA).join("Presets").join(&cur);
            if pf.exists() {
                if let Ok(txt) = te(&pf) {
                    if txt.len() <= 512 * 1024 {
                        ini_content = Some(txt);
                    }
                }
            }
        }
        filter.insert("file".into(), json!(cur));
        filter.insert(
            "name".into(),
            json!(if cur == super::filters::JA_OFF { "原画（无滤镜）".to_string() } else { cur.trim_end_matches(".ini").to_string() }),
        );
        if let Some(ic) = ini_content {
            filter.insert("iniContent".into(), json!(ic));
        }
    }
    ensure_user_dirs(&ctx.user_dir).map_err(|e| io_p("mkdir", &ctx.user_dir, &e))?;
    let now = iso_now();
    let mut payload = Map::new();
    payload.insert("schemaVersion".into(), json!(1));
    payload.insert("product".into(), json!("silverpalace-preset"));
    payload.insert("kind".into(), json!(kind));
    payload.insert("name".into(), json!(name));
    if let Some(n) = note {
        if !n.is_empty() {
            payload.insert("note".into(), json!(n));
        }
    }
    if let Some(a) = author {
        if !a.is_empty() {
            payload.insert("author".into(), json!(a));
        }
    }
    payload.insert("createdAt".into(), json!(now));
    payload.insert("updatedAt".into(), json!(now));
    payload.insert("dlss5".into(), Value::Object(cleaned));
    if kind == "full" {
        payload.insert("filter".into(), Value::Object(filter));
    }
    let path = unique_file_path(&kind_dir(&ctx.user_dir, kind), name, "sppreset.json");
    let payload_v = Value::Object(payload);
    preset_json_write(&path, &payload_v)?;
    let file_name = path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let id = format!("{}/{}", kind, file_name);
    ev.log(
        &format!(
            "已保存{}预设「{}」到用户文件夹。",
            if kind == "full" { "完整（滤镜+DLSS5）" } else { "单独 DLSS5" },
            name
        ),
        &format!(
            "Đã lưu cấu hình {} \"{}\" vào thư mục cá nhân.",
            if kind == "full" { "đầy đủ (Bộ lọc+DLSS5)" } else { "DLSS5" },
            name
        ),
    );
    Ok(json!({"preset": summary(&id, &path, &payload_v, "user"), "status": crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref())}))
}
fn gs(t: i64, max_multiplier: i64) -> i64 {
    std::cmp::max(2, std::cmp::min(t, max_multiplier))
}

fn me_str(t: i64, max_multiplier: i64) -> String {
    (gs(t, max_multiplier) - 2).to_string()
}

/// `apply` — merge the preset's dlss5 params into the game ReShade.ini under
/// the game lock, mirror the shared ini, then apply the embedded filter when
/// kind == "full".
pub fn apply(ctx: &PresetOpsCtx, ev: &Events, id: &str) -> PR<Value> {
    let bin = ctx.filters.game_bin_dir.clone().ok_or_else(|| {
        P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.")
    })?;
    let ini_path = bin.join("ReShade.ini");
    if !ini_path.exists() {
        return Err(P::new("not-installed", "请先安装 ReShade DLSS5，再应用预设。", "Hãy cài ReShade DLSS5 trước khi áp dụng cấu hình."));
    }
    let (payload, path, source) = resolve_by_id(ctx, id)?;
    let kind = payload.get("kind").and_then(|x| x.as_str()).unwrap_or("dlss5").to_string();
    let pname = payload.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let dlss5 = payload.get("dlss5").and_then(|x| x.as_object()).cloned().unwrap_or_default();
    let lock = super::orch::GameLock::acquire(&bin)?;
    let r = (|| -> PR<Value> {
        let cur = te(&ini_path)?;
        let mut c = gr(&crate::presets::ri_pub(&dlss5));
        let lookup = |m: &Map<String, Value>, key: &str| -> Option<String> {
            m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v.as_str().map(|s| s.to_string()))
        };
        let existing = lookup(&dlss5, "NRFrameGen");
        let ini_fg = {
            let all = crate::ini::parse_all(&cur);
            let mut v = None;
            for (k, sec) in &all {
                if k.eq_ignore_ascii_case("RenoDX.DLSS5") {
                    if let Value::Object(o) = sec {
                        v = o.iter().find(|(kk, _)| kk.eq_ignore_ascii_case("NRFrameGen")).and_then(|(_, vv)| vv.as_str().map(|s| s.to_string()));
                    }
                }
            }
            v
        };
        let game_fg_live = matches!(ini_fg.as_deref(), Some("1") | Some("2"));
        let drop_keys: Vec<String> = c
            .keys()
            .filter(|k| {
                let l = k.to_lowercase();
                l == "nrframegenengine" || l == "nrframegenhost" || l == "nrframegen"
            })
            .cloned()
            .collect();
        for k in drop_keys {
            c.remove(&k);
        }
        if let Some(eng) = &ctx.engine {
            c.insert("NRFrameGenEngine".into(), json!(eng));
        }
        if let Some(e) = existing {
            let on = matches!(e.as_str(), "1" | "2");
            c.insert("NRFrameGen".into(), json!(if on && game_fg_live { "1" } else { "0" }));
        }
        if let Some(mult) = lookup(&c.clone(), "NRFrameGenMultiplier") {
            if mult.len() == 1 && ('0'..='4').contains(&mult.chars().next().unwrap()) {
                let v = gs(mult.parse::<i64>().unwrap_or(0) + 2, ctx.max_multiplier);
                c.insert("NRFrameGenMultiplier".into(), json!(me_str(v, ctx.max_multiplier)));
            }
        }
        match lookup(&c.clone(), "NRFrameGen").as_deref() {
            Some("1") | Some("2") => {
                c.insert("NeuralUplift".into(), json!("1"));
            }
            Some("0") => {
                c.insert("NRFrameGenHost".into(), json!("0"));
            }
            _ => {}
        }
        let file_name = if source == "shared-renodx" {
            path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
        } else {
            format!("{}.ini", sanitize_name(&pname))
        };
        if source != "shared-renodx" {
            let _ = std::fs::create_dir_all(&ctx.shared_dir);
            let _ = ma(&ctx.shared_dir.join(&file_name), &xr(&pname, &c));
        }
        c.insert("LookPreset".into(), json!(pname));
        c.insert("LookPresetFile".into(), json!(file_name));
        let entries: Vec<(String, String)> = c.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect();
        let merged = super::settings::ie(&cur, "RenoDX.DLSS5", &entries);
        if merged != cur {
            ma(&ini_path, &merged)?;
        }
        if kind == "full" {
            if let Some(f) = payload.get("filter") {
                let ffile = f.get("file").and_then(|x| x.as_str()).unwrap_or("");
                if ffile == super::filters::JA_OFF {
                    let _ = super::filterops::apply(ctx.filters, ev, super::filters::JA_OFF);
                } else {
                    let fp = bin.join(super::filters::FA).join("Presets").join(ffile);
                    let disk = if fp.exists() { te(&fp).ok() } else { None };
                    let ic = f.get("iniContent").and_then(|x| x.as_str());
                    let need_custom = ic.is_some()
                        && (ffile.starts_with("User/")
                            || disk.as_deref().map(|d| d.replace("\r\n", "\n").trim().to_string())
                                != ic.map(|x| x.replace("\r\n", "\n").trim().to_string()));
                    if need_custom {
                        if let Some(content) = ic {
                            let custom = format!("User/{}.ini", sanitize_name(&pname));
                            let uroot = ctx.filters.user_root();
                            let _ = std::fs::create_dir_all(uroot.join("Presets"));
                            let _ = ma(&uroot.join("Presets").join(format!("{}.ini", sanitize_name(&pname))), content);
                            let _ = super::filterops::sync(ctx.filters, ev);
                            let _ = super::filterops::apply(ctx.filters, ev, &custom);
                        }
                    } else if disk.is_some() {
                        let _ = super::filterops::apply(ctx.filters, ev, ffile);
                    }
                }
            }
        }
        ev.log(
            &format!(
                "已应用{}预设「{}」，下次启动游戏生效。",
                if kind == "full" { "完整（滤镜+DLSS5）" } else { "单独 DLSS5" },
                pname
            ),
            &format!(
                "Đã áp dụng cấu hình {} \"{}\", có hiệu lực lần mở game tới.",
                if kind == "full" { "đầy đủ (Bộ lọc+DLSS5)" } else { "DLSS5" },
                pname
            ),
        );
        Ok(json!({"applied": summary(id, &path, &payload, source), "status": crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref())}))
    })();
    lock.release();
    r
}

/// `exportTo` — write the payload (updatedAt refreshed) to the chosen path.
pub fn export_to(ctx: &PresetOpsCtx, ev: &Events, id: &str, dest: &str) -> PR<Value> {
    let (payload, _path, _source) = resolve_by_id(ctx, id)?;
    let mut obj = payload.as_object().cloned().unwrap_or_default();
    obj.insert("updatedAt".into(), json!(iso_now()));
    let out_path = PathBuf::from(dest);
    preset_json_write(&out_path, &Value::Object(obj))?;
    ev.log(
        &format!("预设「{}」已导出至：{}", payload.get("name").and_then(|x| x.as_str()).unwrap_or(""), dest),
        &format!("Đã xuất cấu hình \"{}\" tới: {}", payload.get("name").and_then(|x| x.as_str()).unwrap_or(""), dest),
    );
    Ok(json!({"path": dest}))
}

/// `importFiles` — .sppreset.json or native DLSS5 .ini → user folder.
pub fn import_files(ctx: &PresetOpsCtx, ev: &Events, inputs: &[String]) -> PR<Value> {
    let _ = ensure_user_dirs(&ctx.user_dir);
    let mut imported: Vec<Value> = vec![];
    for input in inputs {
        let src = PathBuf::from(input);
        if !src.exists() {
            continue;
        }
        let size = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        if size > QA {
            return Err(P::new("unsupported", "预设文件过大（超过 4 MB）。", "Tệp cấu hình quá lớn (vượt quá 4 MB)."));
        }
        let low = input.to_lowercase();
        let payload: Value;
        if low.ends_with(".json") {
            let txt = te(&src)?;
            let parsed: Value = serde_json::from_str(&txt)
                .map_err(|_| P::new("integrity", "预设文件 JSON 格式无效。", "Định dạng JSON của cấu hình không hợp lệ."))?;
            if !validate_payload(&parsed) {
                return Err(P::new("integrity", "这不是有效的《白银之城》预设文件（.sppreset.json）。", "Không phải tệp cấu hình Silver Palace (.sppreset.json) hợp lệ."));
            }
            let mut obj = parsed.as_object().cloned().unwrap_or_default();
            let dl = obj.get("dlss5").and_then(|x| x.as_object()).cloned().unwrap_or_default();
            obj.insert("dlss5".into(), Value::Object(crate::presets::ri_pub(&dl)));
            obj.insert("updatedAt".into(), json!(iso_now()));
            payload = Value::Object(obj);
        } else if low.ends_with(".ini") {
            let txt = te(&src)?;
            let fallback = src.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            let Some((name, params)) = crate::presets::hr_pub(&txt, &fallback) else {
                return Err(P::new("unsupported", "该 .ini 文件中未包含有效的 [RenoDX.DLSS5] 参数。", "Không tìm thấy thông số [RenoDX.DLSS5] hợp lệ trong tệp .ini này."));
            };
            let now = iso_now();
            payload = json!({
                "schemaVersion": 1, "product": "silverpalace-preset", "kind": "dlss5",
                "name": name, "note": "从原生 ReShade DLSS5 预设导入",
                "createdAt": now, "updatedAt": now, "dlss5": params,
            });
        } else {
            return Err(P::new(
                "unsupported",
                "请选择 .sppreset.json 预设文件或原生 DLSS5 .ini 预设。",
                "Hãy chọn tệp cấu hình .sppreset.json hoặc .ini DLSS5 gốc.",
            ));
        }
        let kind = payload.get("kind").and_then(|x| x.as_str()).unwrap_or("dlss5");
        let pname = payload.get("name").and_then(|x| x.as_str()).unwrap_or("Preset");
        let dest = unique_file_path(&kind_dir(&ctx.user_dir, kind), pname, "sppreset.json");
        preset_json_write(&dest, &payload)?;
        let fname = dest.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        imported.push(summary(&format!("{}/{}", kind, fname), &dest, &payload, "user"));
    }
    if imported.is_empty() {
        return Err(P::new("unsupported", "未导入任何有效预设文件。", "Không có tệp cấu hình hợp lệ nào được nhập."));
    }
    ev.log(
        &format!("已导入 {} 个预设到用户文件夹。", imported.len()),
        &format!("Đã nhập {} cấu hình vào thư mục cá nhân.", imported.len()),
    );
    Ok(json!({"imported": imported, "status": crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref())}))
}

/// `remove` — user presets only; builtin/shared refused verbatim.
pub fn remove(ctx: &PresetOpsCtx, ev: &Events, id: &str) -> PR<Value> {
    let (payload, path, source) = resolve_by_id(ctx, id)?;
    if source == "builtin" {
        return Err(P::new("unsupported", "内置推荐预设不可删除。", "Không thể xóa cấu hình mặc định."));
    }
    if source == "shared-renodx" {
        return Err(P::new(
            "unsupported",
            "跨游戏共享预设可能正被其他游戏使用，请在「打开共享目录」中手动管理。",
            "Cấu hình dùng chung có thể đang được game khác sử dụng — hãy quản lý trực tiếp trong thư mục dùng chung.",
        ));
    }
    ctx.filters.host.trash(&path).map_err(|e| io_p("trash", &path, &std::io::Error::new(std::io::ErrorKind::Other, e.to_string())))?;
    let name = payload.get("name").and_then(|x| x.as_str()).unwrap_or("");
    ev.log(&format!("已删除用户预设「{}」。", name), &format!("Đã xóa cấu hình cá nhân \"{}\".", name));
    Ok(crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref()))
}

/// `syncToShared` — write `<shared>/<_a(name)>.ini` via Xr.
pub fn sync_to_shared(ctx: &PresetOpsCtx, ev: &Events, id: &str) -> PR<Value> {
    let (payload, _path, _source) = resolve_by_id(ctx, id)?;
    let _ = std::fs::create_dir_all(&ctx.shared_dir);
    let name = payload.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let dlss5 = payload.get("dlss5").and_then(|x| x.as_object()).cloned().unwrap_or_default();
    let dest = ctx.shared_dir.join(format!("{}.ini", sanitize_name(name)));
    ma(&dest, &xr(name, &crate::presets::ri_pub(&dlss5)))?;
    ev.log(
        &format!("已将「{}」的 DLSS5 参数同步到游戏内共享预设目录（RenoDX\\DLSS5\\Presets）。", name),
        &format!("Đã đồng bộ thông số DLSS5 của \"{}\" sang RenoDX\\DLSS5\\Presets.", name),
    );
    Ok(json!({"path": dest.to_string_lossy(), "status": crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref())}))
}

/// `adoptShared` — copy a shared preset into the user dlss5 folder.
pub fn adopt_shared(ctx: &PresetOpsCtx, ev: &Events, id: &str) -> PR<Value> {
    let (payload, _path, source) = resolve_by_id(ctx, id)?;
    if source != "shared-renodx" {
        return Err(P::new("unsupported", "该预设已在你的用户预设文件夹中。", "Cấu hình này đã có sẵn trong thư mục của bạn."));
    }
    let _ = ensure_user_dirs(&ctx.user_dir);
    let mut obj = payload.as_object().cloned().unwrap_or_default();
    obj.insert("kind".into(), json!("dlss5"));
    if obj.get("note").is_none() {
        obj.insert("note".into(), json!("从跨游戏共享 DLSS5 预设收藏"));
    }
    obj.insert("updatedAt".into(), json!(iso_now()));
    let out = Value::Object(obj);
    let name = out.get("name").and_then(|x| x.as_str()).unwrap_or("Preset");
    let dest = unique_file_path(&kind_dir(&ctx.user_dir, "dlss5"), name, "sppreset.json");
    preset_json_write(&dest, &out)?;
    let fname = dest.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    ev.log(
        &format!("已将跨游戏预设「{}」收藏到工具箱独立预设文件夹。", name),
        &format!("Đã lưu cấu hình dùng chung \"{}\" vào thư mục riêng.", name),
    );
    Ok(json!({"preset": summary(&format!("dlss5/{}", fname), &dest, &out, "user"), "status": crate::presets::presets_status_ctx(&ctx.user_dir, &ctx.shared_dir, ctx.filters.game_bin_dir.as_deref())}))
}
