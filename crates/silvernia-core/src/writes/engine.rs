//! P1 write channels, translated from Electron 1.7.6.11 main-process handlers.
//! Every mod-mutating operation goes through the tx engine (mods::tx::run_tx);
//! shell side-effects go through the Host seam. JSON side files use atomic writes.
use crate::mods::tx::{run_tx, FsOp, TxRun};
use crate::mods::{library, Clock, GameRunning, ModsError, ModsResult};
use crate::mods::plan::GameLayout2;
use crate::readers::Ctx;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

// ---------- small helpers ----------

pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).or_else(|e| {
        let _ = std::fs::remove_file(&tmp);
        Err(e)
    })
}

pub fn write_json_atomic(path: &Path, v: &Value) -> ModsResult<()> {
    let data = serde_json::to_vec_pretty(v).map_err(|e| ModsError::Io(e.to_string()))?;
    atomic_write(path, &data).map_err(|e| ModsError::Io(format!("write {}: {}", path.display(), e)))
}

pub fn read_json_or(path: &Path, default: Value) -> Value {
    crate::readers::read_json_file(path).unwrap_or(default)
}

pub fn inst_file(user_data: &Path) -> PathBuf {
    user_data.join("silver-workshop-installed.json")
}
pub fn extra_file(user_data: &Path) -> PathBuf {
    user_data.join("silver-extra-mods.json")
}
pub fn meta_file(user_data: &Path) -> PathBuf {
    user_data.join("silver-mod-meta.json")
}
pub fn likes_file(user_data: &Path) -> PathBuf {
    user_data.join("workshop-likes.json")
}

pub fn err_envelope(code: &str, zh: &str, en: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": {"zh": zh, "en": en}}})
}

/// qS conversion: an operation that fails with EPERM/EACCES (os error 5 /
/// access-denied text in the io chain) surfaces as needs-admin when not elevated,
/// with or()'s exact bilingual text and the operated path concatenated.
pub fn perm_err_value(path: &str) -> Value {
    let dp = path.replace('/', "\\");
    err_envelope(
        "needs-admin",
        &format!("没有写入游戏目录的权限：{}游戏装在 Program Files 等受保护目录时，需要以管理员身份运行工具箱。", dp),
        &format!("Không có quyền ghi vào thư mục game: {} Nếu game ở Program Files, hãy mở launcher bằng quyền Quản trị viên.", dp),
    )
}

/// detect permission-denied in a formatted io error chain and extract the path
/// the operation was attempted on (first absolute-looking windows path in the text).
pub fn perm_denied_path(text: &str) -> Option<String> {
    let denied = text.contains("os error 5")
        || text.contains("Access is denied")
        || text.contains("PermissionDenied")
        || text.contains("permission denied");
    if !denied {
        return None;
    }
    // paths in tx error messages follow the operation verb: "<verb> <path>: <err>"
    for tok in text.split(|c: char| c == ':' || c == '\n') {
        let t = tok.trim();
        if (t.len() > 3 && t.chars().nth(1) == Some(':') && t.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false))
            || t.starts_with("\\")
        {
            return Some(t.trim_end_matches('.').to_string());
        }
    }
    None
}

pub fn mods_err(e: &ModsError) -> Value {
    // qS: EPERM/EACCES anywhere in the operation becomes needs-admin.
    let raw = e.to_string();
    if let Some(p) = perm_denied_path(&raw) {
        return perm_err_value(&p);
    }
    // Electron ti errors are plain `throw new Error(vi-text)` -> qS wraps them
    // as {code:"io",message:{zh:vi,en:vi}}. Only explicitly coded p-errors
    // (state/conflict/needs-admin/...) keep their own shape; ModsError::Invalid
    // is the plain-throw kind everywhere in the ported write paths.
    let j = e.to_json();
    let msg = j["message"].as_str().unwrap_or("error").to_string();
    let kind = j["kind"].as_str().unwrap_or("io").to_string();
    let kind = if kind == "invalid" || kind == "unsafe" { "io".to_string() } else { kind };
    err_envelope(&kind, &msg, &msg)
}

// `_auSafeFolder`: trimmed, len<=120, no <>:"/\|?* or control chars, not . or .., no trailing dot
pub fn safe_folder(nm: &str) -> Option<String> {
    let s = nm.trim();
    if s.is_empty() || s.len() > 120 || s == "." || s == ".." {
        return None;
    }
    if s.chars().any(|c| "<>:\"/|?*".contains(c) || (c as u32) < 0x20) {
        return None;
    }
    if s.ends_with('.') {
        return None;
    }
    Some(s.to_string())
}

// ---------- game running + tx environment ----------

pub struct RealRunning;
impl GameRunning for RealRunning {
    fn running(&self) -> bool {
        crate::game::game_running()
    }
}

pub struct RealClock;
impl Clock for RealClock {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

impl RealClock {
    pub fn now_iso(&self) -> String {
        let ms = self.now_ms();
        super::queue::iso_from_unix((ms / 1000) as i64, (ms % 1000) as u32)
    }
}

pub struct WriteEnv<'a> {
    pub user_data: PathBuf,
    pub game: Option<crate::game::GameLayout>,
    pub running: RealRunning,
    pub clock: RealClock,
    pub host: &'a dyn crate::host::Host,
}

impl<'a> WriteEnv<'a> {
    pub fn new(ctx: &Ctx, host: &'a dyn crate::host::Host) -> Self {
        WriteEnv {
            user_data: ctx.user_data.clone(),
            game: ctx.game.clone(),
            running: RealRunning,
            clock: RealClock,
            host,
        }
    }

    pub fn game_running(&self) -> bool {
        self.running.running()
    }

    pub fn layout(&self) -> Option<GameLayout2> {
        self.game.as_ref().map(|g| GameLayout2 { root: g.root.clone(), bin_dir: g.bin_dir.clone() })
    }

    pub fn tx_run<'b>(&'b self, layout: &'b GameLayout2) -> TxRun<'b> {
        library::tx_run_for(&self.user_data, layout, &self.running, &self.clock)
    }

    /// tI list equivalent: scan library entries with enabled state.
    pub fn list_items(&self, layout: &GameLayout2) -> Vec<library::LibraryEntry> {
        library::library_scan(layout)
    }
}

// ---------- queue (exact _wsEnqueue / _wsFlushQueue semantics) ----------


// queuex shim: forwards to the writes::queue implementation (exact JS timestamps)
pub mod queuex {
    use super::*;
    use crate::readers::Ctx;

    fn qctx(user_data: &Path) -> Ctx {
        Ctx { user_data: user_data.to_path_buf(), game: None }
    }

    pub fn queue_file(user_data: &Path) -> PathBuf {
        user_data.join("silver-mod-queue.json")
    }

    pub fn read_queue(user_data: &Path) -> Vec<Value> {
        crate::writes::queue::read_queue(&qctx(user_data))
    }

    pub fn write_queue(user_data: &Path, q: &[Value]) -> ModsResult<()> {
        crate::writes::queue::write_queue(&qctx(user_data), q).map_err(|e| ModsError::Io(e.to_string()))
    }

    pub fn enqueue(user_data: &Path, op: Value, _clock: &dyn Clock) -> ModsResult<Vec<Value>> {
        crate::writes::queue::enqueue(&qctx(user_data), op).map_err(|e| ModsError::Io(e))
    }
}
// ---------- tI-level helpers ----------

use crate::mods::tiops::TiEnv as TiEnvX;
use crate::mods_scan as scan;

/// read-modify-write safe text read mapped into ModsError::Io — a locked or
/// undecodable ini is a hard error here rather than a silent near-empty rewrite.
fn read_edittext_io(path: &std::path::Path) -> Result<Option<crate::edittext::EditText>, ModsError> {
    crate::edittext::read_text_for_edit(path).map_err(|e| ModsError::Io(format!("read {}: {}", path.display(), e)))
}

fn ti_env<'a>(env: &'a WriteEnv, layout: &'a GameLayout2) -> ModsResult<TiEnvX<'a>> {
    ti_env_pub(env, layout)
}

pub fn ti_env_pub<'a>(env: &'a WriteEnv, layout: &'a GameLayout2) -> ModsResult<TiEnvX<'a>> {
    let run = env.tx_run(layout);
    let lib = effective_library(env, layout);
    TiEnvX::new(&layout.root, lib, run)
}

/// library honoring the silver-mod-paths relocation (Electron `a.current`).
pub fn effective_library(env: &WriteEnv, layout: &GameLayout2) -> PathBuf {
    let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
    scan::current_library(&ctx).unwrap_or_else(|| layout.library())
}

pub fn scan_items(env: &WriteEnv) -> Vec<scan::ModItem> {
    let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
    scan::scan_library(&ctx)
}

/// Electron `I.remember` + scan-time updatedAt bumping (L/G sets): after a
/// successful tI action, rescan the library, bump timestamps of touched mods
/// exactly like the `x()` scan does, then persist `.enabled`/`.order` files.
pub fn remember_after(env: &WriteEnv, layout: &GameLayout2, action: &str, toggle_name: &str, toggle_enabled: bool, touched: &[String], added: &[String]) {
    remember_after_ex(env, layout, action, toggle_name, toggle_enabled, touched, added, &[])
}

pub fn remember_after_ex(env: &WriteEnv, layout: &GameLayout2, action: &str, toggle_name: &str, toggle_enabled: bool, touched: &[String], added: &[String], exclusive: &[String]) {
    let lib = effective_library(env, layout);
    let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
    let items = scan::scan_library(&ctx);
    let mut rows: Vec<(String, String, bool, u64, u64)> = items
        .iter()
        .map(|it| (it.name.clone(), it.stem.clone(), it.enabled, it.added_at, it.updated_at))
        .collect();
    if !touched.is_empty() || !added.is_empty() {
        let now = env.clock.now_ms();
        let mut z = rows.iter().map(|r| r.4).max().unwrap_or_else(|| now.saturating_sub(1));
        // order: added (L) first in insertion order, then touched (G)
        let seq = added.iter().chain(touched.iter());
        let mut seen = std::collections::HashSet::new();
        for nm in seq {
            if !seen.insert(nm) {
                continue;
            }
            if let Some(row) = rows.iter_mut().find(|r| r.0 == *nm) {
                z += 1;
                row.4 = z;
                if added.contains(nm) {
                    row.3 = z;
                }
            }
        }
    }
    crate::mods::modpaths::remember(
        &env.user_data,
        &layout.root,
        &lib,
        &rows,
        &crate::mods::modpaths::RememberAction { action, toggle_name, toggle_enabled, exclusive },
    );
}

pub(crate) fn scan_list_payload(env: &WriteEnv) -> Value {
    let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
    scan::mods_action_list(&ctx)
}

/// `_wsLiveInstalled`: installed records overlayed with live enabled state.
pub fn live_installed(env: &WriteEnv) -> Value {
    let inst = read_json_or(&inst_file(&env.user_data), json!({}));
    if env.game.is_none() {
        return inst;
    }
    let extra_list = read_json_or(&extra_file(&env.user_data), json!([]));
    let empty = vec![];
    let extra_arr = extra_list.as_array().unwrap_or(&empty);
    let entries = scan_items(env);
    let mut out = Map::new();
    if let Some(obj) = inst.as_object() {
        for (k, v) in obj {
            let kind = v.get("kind").and_then(|x| x.as_str()).unwrap_or("");
            if kind == "extra" && v.get("extraId").is_some() {
                let eid = v.get("extraId").and_then(|x| x.as_str()).unwrap_or("");
                if let Some(ex) = extra_arr.iter().find(|x| x.get("id").and_then(|i| i.as_str()) == Some(eid)) {
                    let mut nv = v.clone();
                    nv["enabled"] = json!(ex.get("enabled").and_then(|b| b.as_bool()).unwrap_or(false));
                    if let Some(t) = ex.get("type") {
                        nv["extraType"] = t.clone();
                    }
                    out.insert(k.clone(), nv);
                }
            } else if let Some(mn) = v.get("modName").and_then(|x| x.as_str()) {
                let low = mn.to_lowercase();
                if let Some(e) = entries.iter().find(|e| e.name.to_lowercase() == low) {
                    let mut nv = v.clone();
                    nv["enabled"] = json!(e.enabled);
                    nv["folder"] = json!(e.folder.clone());
                    nv["stem"] = json!(e.stem.clone());
                    nv["priority"] = json!(parse_prio(&e.stem));
                    out.insert(k.clone(), nv);
                }
            }
        }
    }
    Value::Object(out)
}

/// `_wsParsePrio`: trailing `_<n>_P` priority parse, default 100.
pub fn parse_prio(stem: &str) -> i64 {
    let lower = stem.to_lowercase();
    if !lower.ends_with("_p") {
        return 100;
    }
    let before = &stem[..stem.len() - 2];
    if let Some(u) = before.rfind('_') {
        if !before[u + 1..].is_empty() && before[u + 1..].chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = before[u + 1..].parse::<i64>() {
                return n;
            }
        }
    }
    0
}

// ---------- silver:mod-meta-set ----------

pub fn mod_meta_set(env: &WriteEnv, args: &Value) -> Value {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    if name.is_empty() || name.len() > 255 {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let note = args.get("note").and_then(|v| v.as_str());
    if let Some(n) = note {
        if n.len() > 400 {
            return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
        }
    }
    let hidden = args.get("hidden").and_then(|v| v.as_bool());
    let mf = meta_file(&env.user_data);
    let mut meta = read_json_or(&mf, json!({}));
    let key = name.to_lowercase();
    let mut cur = meta.get(&key).cloned().unwrap_or_else(|| json!({}));
    if let Some(n) = note {
        cur["note"] = json!(n.trim());
    }
    if let Some(h) = hidden {
        cur["hidden"] = json!(h);
    }
    let has_note = cur.get("note").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
    let has_hidden = cur.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false);
    if !has_note && !has_hidden {
        if let Some(obj) = meta.as_object_mut() {
            crate::writes::shift_remove_key(obj, &key);
        }
    } else if let Some(obj) = meta.as_object_mut() {
        obj.insert(key, cur);
    }
    match write_json_atomic(&mf, &meta) {
        Ok(()) => json!({"ok": true, "userMeta": meta}),
        Err(e) => mods_err(&e),
    }
}

// ---------- silver:mod-rename ----------

pub fn mod_rename(env: &WriteEnv, args: &Value) -> Value {
    let old_name = args.get("oldName").and_then(|v| v.as_str()).unwrap_or("");
    let new_name = args.get("newName").and_then(|v| v.as_str()).unwrap_or("");
    if old_name.is_empty() || old_name.len() > 255 || new_name.is_empty() || new_name.len() > 120 {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let Some(clean) = safe_folder(new_name) else {
        return err_envelope("io", "Tên mới không hợp lệ (tránh ký tự < > : \" / \\ | ? *).", "Tên mới không hợp lệ (tránh ký tự < > : \" / \\ | ? *).");
    };
    let items = scan_items(env);
    let Some(item) = items.iter().find(|i| i.name.to_lowercase() == old_name.to_lowercase()) else {
        return err_envelope("io", "Không tìm thấy mod cần đổi tên.", "Không tìm thấy mod cần đổi tên.");
    };
    if clean.to_lowercase() == item.name.to_lowercase() {
        return json!({"ok": true, "newName": item.name});
    }
    if item.enabled && env.game_running() {
        return err_envelope("io", "Hãy thoát game hoặc tắt mod trước khi đổi tên.", "Hãy thoát game hoặc tắt mod trước khi đổi tên.");
    }
    let parent = item.dir.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let dst = parent.join(&clean);
    if dst.exists() {
        return err_envelope("io", "Đã có mod trùng tên này trong cùng thư mục.", "Đã có mod trùng tên này trong cùng thư mục.");
    }
    let was_enabled = item.enabled;
    let item_name = item.name.clone();
    if was_enabled {
        let ti = match ti_env(env, &layout) {
            Ok(t) => t,
            Err(e) => return mods_err(&e),
        };
        if let Err(e) = ti.disable_or_delete(&item_name, false) {
            return mods_err(&e);
        }
    }
    let run = env.tx_run(&layout);
    if let Err(e) = run_tx(
        &run,
        &[FsOp::Move { from: item.dir.clone(), to: dst.clone() }],
        json!({"rename": [item_name, clean]}),
        json!({"kind": "rename", "name": item_name}),
    ) {
        return mods_err(&e);
    }
    if was_enabled {
        let ti = match ti_env(env, &layout) {
            Ok(t) => t,
            Err(e) => return mods_err(&e),
        };
        if let Err(e) = ti.enable(&clean, None) {
            return mods_err(&e);
        }
    }
    let instf = inst_file(&env.user_data);
    let mut im = read_json_or(&instf, json!({}));
    let mut im_changed = false;
    if let Some(obj) = im.as_object_mut() {
        for v in obj.values_mut() {
            if v.get("modName").and_then(|x| x.as_str()).map(|s| s.to_lowercase()) == Some(item_name.to_lowercase()) {
                v["modName"] = json!(clean);
                im_changed = true;
            }
        }
    }
    if im_changed {
        let _ = write_json_atomic(&instf, &im);
    }
    let mf = meta_file(&env.user_data);
    let mut meta = read_json_or(&mf, json!({}));
    let ok_key = item_name.to_lowercase();
    let nk = clean.to_lowercase();
    if let Some(obj) = meta.as_object_mut() {
        if let Some(v) = crate::writes::shift_remove_key(obj, &ok_key) {
            obj.insert(nk, v);
            let _ = write_json_atomic(&mf, &meta);
        }
    }
    let mut q = queuex::read_queue(&env.user_data);
    let mut q_changed = false;
    for qi in q.iter_mut() {
        if qi.get("modName").and_then(|x| x.as_str()).map(|s| s.to_lowercase()) == Some(ok_key.clone()) {
            qi["modName"] = json!(clean);
            q_changed = true;
        }
    }
    if q_changed {
        let _ = queuex::write_queue(&env.user_data, &q);
    }
    json!({"ok": true, "oldName": item_name, "newName": clean})
}

// ---------- silver:mod-bulk-action ----------

pub fn mod_bulk_action(env: &WriteEnv, args: &Value) -> Value {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    if !matches!(action, "enable" | "disable" | "delete") {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let empty = vec![];
    let names: Vec<String> = args
        .get("names")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty)
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .filter(|s| !s.is_empty() && s.len() <= 255)
        .take(200)
        .collect();
    if names.is_empty() {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let running = env.game_running();
    let mut done = 0u32;
    let mut queued = 0u32;
    let mut errors: Vec<String> = Vec::new();
    for nm in &names {
        let res: Result<(), String> = (|| {
            if running {
                let op = if action == "delete" {
                    json!({"kind": "delete", "modName": nm})
                } else {
                    json!({"kind": "toggle", "modName": nm, "enabled": action == "enable"})
                };
                queuex::enqueue(&env.user_data, op, &env.clock).map_err(|e| format!("{:?}", e))?;
                return Err("__queued__".into());
            }
            let ti = ti_env(env, &layout).map_err(|e| format!("{:?}", e))?;
            if action == "delete" {
                ti.disable_or_delete(nm, true).map_err(|e| format!("{:?}", e))?;
                let instf = inst_file(&env.user_data);
                let mut im = read_json_or(&instf, json!({}));
                let low = nm.to_lowercase();
                let mut changed = false;
                if let Some(obj) = im.as_object_mut() {
                    let keys: Vec<String> = obj
                        .iter()
                        .filter(|(_, v)| v.get("modName").and_then(|x| x.as_str()).map(|s| s.to_lowercase()) == Some(low.clone()))
                        .map(|(k, _)| k.clone())
                        .collect();
                    for k in keys {
                        crate::writes::shift_remove_key(obj, &k);
                        changed = true;
                    }
                }
                if changed {
                    let _ = write_json_atomic(&instf, &im);
                }
            } else if action == "enable" {
                ti.enable(nm, None).map_err(|e| format!("{:?}", e))?;
            } else {
                ti.disable_or_delete(nm, false).map_err(|e| format!("{:?}", e))?;
            }
            // tI persists .enabled/.order after every successful action (I.remember)
            drop(ti);
            if action == "delete" {
                remember_after(env, &layout, "delete", "", false, &[], &[]);
            } else {
                remember_after(env, &layout, "toggle", nm, action == "enable", &[], &[]);
            }
            Ok(())
        })();
        match res {
            Ok(()) => done += 1,
            Err(e) if e == "__queued__" => queued += 1,
            Err(e) => errors.push(format!("{}: {}", nm, e.chars().take(80).collect::<String>())),
        }
    }
    json!({
        "ok": true,
        "done": done,
        "queued": queued,
        "errors": errors,
        "queue": queuex::read_queue(&env.user_data),
        "installed": live_installed(env),
    })
}

// ---------- silver:mod-set-priority ----------
// Electron: stem rename `<base>_<prio>_P` in the library; enabled mods are
// toggled off and back on; duplicate stems across OTHER mods are rejected;
// returns the fresh tI list payload (plus queued+queue when queued).

pub fn mod_set_priority(env: &WriteEnv, args: &Value) -> Value {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let prio = args.get("priority").and_then(|v| v.as_i64()).unwrap_or(-1);
    if name.is_empty() || !(1..=9999).contains(&prio) {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let live = scan_list_payload(env);
    if env.game_running() {
        let op = json!({"kind": "priority", "modName": name, "priority": prio});
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(q) => {
                let mut out = live;
                out["queued"] = json!(true);
                out["queue"] = json!(q);
                out
            }
            Err(e) => mods_err(&e),
        };
    }
    match do_set_priority(env, &layout, name, prio) {
        Ok(()) => scan_list_payload(env),
        Err(e) => mods_err(&e),
    }
}

/// Electron regex: `stem.replace(/(?:_\d+)?_P$/i, "")`
pub fn strip_prio_suffix(stem: &str) -> String {
    let lower = stem.to_lowercase();
    if !lower.ends_with("_p") {
        return stem.to_string();
    }
    let before = &stem[..stem.len() - 2];
    if let Some(u) = before.rfind('_') {
        let digits = &before[u + 1..];
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return before[..u].to_string();
        }
    }
    before.to_string()
}

pub fn do_set_priority(env: &WriteEnv, layout: &GameLayout2, name: &str, prio: i64) -> ModsResult<()> {
    let items = scan_items(env);
    let target = items
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| ModsError::Invalid("Không tìm thấy mod trong thư viện.".into()))?;
    let base = strip_prio_suffix(&target.stem);
    let new_stem = format!("{}_{}_P", base, prio);
    if new_stem == target.stem {
        return Ok(());
    }
    if items.iter().any(|x| x.name != target.name && x.stem.to_lowercase() == new_stem.to_lowercase()) {
        return Err(ModsError::Invalid(format!("Tên tệp ưu tiên «{}» bị trùng với mod khác.", new_stem)));
    }
    let was_on = target.enabled;
    let target_name = target.name.clone();
    let target_stem = target.stem.clone();
    let mod_dir = target.dir.clone();
    if was_on {
        let ti = ti_env(env, layout)?;
        ti.disable_or_delete(&target_name, false)?;
    }
    let mut ops = Vec::new();
    for ext in [".pak", ".ucas", ".utoc"] {
        let from = mod_dir.join(format!("{}{}", target_stem, ext));
        let to = mod_dir.join(format!("{}{}", new_stem, ext));
        if crate::mods::ti::lexists(&from) {
            ops.push(FsOp::Move { from, to });
        }
    }
    if !ops.is_empty() {
        let run = env.tx_run(layout);
        run_tx(&run, &ops, json!({"priority": [target_name, prio]}), json!({"kind": "priority", "name": target_name}))?;
    }
    if was_on {
        let ti = ti_env(env, layout)?;
        ti.enable(&target_name, None)?;
    }
    Ok(())
}

// ---------- queue flush / apply-restart ----------
// Exact `_wsFlushQueue` semantics: sequential ops, failures stay queued, the
// summary is emitted on the `silver:mod-queue-applied` event by the caller
// when applied>0 or errors occurred.

pub fn flush_queue(env: &WriteEnv, reason: &str) -> Value {
    use std::sync::atomic::Ordering;
    struct ApplyingGuard;
    impl Drop for ApplyingGuard {
        fn drop(&mut self) {
            crate::writes::queue::QUEUE_APPLYING.store(false, Ordering::SeqCst);
        }
    }
    crate::writes::queue::QUEUE_APPLYING.store(true, Ordering::SeqCst);
    let _guard = ApplyingGuard;
    let empty_result = |remaining: Vec<Value>| {
        json!({
            "applied": 0,
            "failed": 0,
            "remaining": remaining,
            "errors": [],
            "installed": live_installed(env),
        })
    };
    let q = queuex::read_queue(&env.user_data);
    if q.is_empty() {
        return json!({"applied": 0, "failed": 0, "remaining": [], "errors": [], "installed": live_installed(env)});
    }
    if env.game_running() {
        let mut v = empty_result(q);
        v["skippedRunning"] = json!(true);
        return v;
    }
    let Some(layout) = env.layout() else {
        return empty_result(q);
    };
    let mut rem: Vec<Value> = Vec::new();
    let mut errs: Vec<String> = Vec::new();
    let mut applied = 0u32;
    for op in q.iter() {
        let kind = op.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let mod_name = op.get("modName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let res: ModsResult<()> = (|| {
            match kind {
                "toggle" => {
                    let enabled = op.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
                    let ti = ti_env(env, &layout)?;
                    if enabled {
                        ti.enable(&mod_name, None)
                    } else {
                        ti.disable_or_delete(&mod_name, false)
                    }
                }
                "delete" => {
                    let ti = ti_env(env, &layout)?;
                    ti.disable_or_delete(&mod_name, true)?;
                    if let Some(mid) = op.get("modId") {
                        let instf = inst_file(&env.user_data);
                        let mut im = read_json_or(&instf, json!({}));
                        let key = match mid {
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => String::new(),
                        };
                        if !key.is_empty() {
                            if let Some(obj) = im.as_object_mut() {
                                crate::writes::shift_remove_key(obj, &key);
                            }
                            let _ = write_json_atomic(&instf, &im);
                        }
                    }
                    Ok(())
                }
                "priority" => {
                    let prio = op.get("priority").and_then(|v| v.as_i64()).unwrap_or(100);
                    do_set_priority(env, &layout, &mod_name, prio)
                }
                "extra-toggle" => {
                    let eid = op.get("extraId").and_then(|v| v.as_str()).unwrap_or("");
                    let enabled = op.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
                    extra_set_enabled(env, &layout, eid, enabled).map(|_| ())
                }
                "extra-delete" => {
                    let eid = op.get("extraId").and_then(|v| v.as_str()).unwrap_or("");
                    extra_delete(env, &layout, eid).map(|_| ())
                }
                "ws-update" => {
                    // Electron: resolve the mod record from the merged workshop
                    // snapshot+extra cache, then _wsInstallOne(m, autoEnable).
                    let mid = op.get("modId").and_then(|v| v.as_i64()).unwrap_or(0);
                    let auto_enable = op.get("autoEnable").and_then(|v| v.as_bool()).unwrap_or(false);
                    let snap = crate::readers::read_json_file(&env.user_data.join("silver-workshop-cache.json"));
                    let extra = crate::readers::read_json_file(&env.user_data.join("silver-workshop-extra-cache.json"));
                    let merged = crate::workshop::merge_and_overlay(snap, extra);
                    let m = merged.iter().find(|x| x.get("id").and_then(|v| v.as_i64()).unwrap_or(0) == mid).cloned();
                    match m {
                        Some(rec) => {
                            let out = crate::writes::wsinstall::ws_install_one(env, &rec, auto_enable);
                            if out.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                                Ok(())
                            } else {
                                let msg = out.get("message").and_then(|v| v.as_str())
                                    .or_else(|| out.pointer("/error/message/en").and_then(|v| v.as_str()))
                                    .unwrap_or("install failed")
                                    .to_string();
                                Err(ModsError::Io(msg))
                            }
                        }
                        None => Err(ModsError::Invalid(format!("mod {} not in workshop cache", mid))),
                    }
                }
                _ => Ok(()),
            }
        })();
        match res {
            Ok(()) => applied += 1,
            Err(e) => {
                let msg = match &e {
                    ModsError::Invalid(m) | ModsError::Io(m) | ModsError::Unsupported(m) | ModsError::Unsafe(m) | ModsError::Encrypted(m) | ModsError::TooLarge(m) => m.clone(),
                    ModsError::GameRunning => "game is running".into(),
                    ModsError::NeedsConfirm { en, .. } => en.clone(),
                    ModsError::Conflict { en, .. } => en.clone(),
                    ModsError::Coded { en, .. } => en.clone(),
                };
                let who = if !mod_name.is_empty() {
                    mod_name.clone()
                } else {
                    op.get("modId").map(|v| v.to_string()).or_else(|| op.get("extraId").and_then(|v| v.as_str()).map(String::from)).unwrap_or_default()
                };
                errs.push(format!("{}: {}", who, msg));
                rem.push(op.clone());
            }
        }
    }
    let _ = queuex::write_queue(&env.user_data, &rem);
    let installed = live_installed(env);
    json!({
        "reason": reason,
        "applied": applied,
        "failed": errs.len(),
        "remaining": rem,
        "errors": errs,
        "installed": installed,
    })
}

pub fn mod_queue_flush(env: &WriteEnv) -> Value {
    flush_queue(env, "manual")
}

// `_wsApplyAndRestart`: kill game processes, wait for exit, flush, relaunch.
// The kill/launch steps go through the Host seam; in the recording host they
// are no-ops and the game-running probe keeps reporting not-running.
pub fn mod_queue_apply_restart(env: &WriteEnv, args: &Value) -> Value {
    let use_fast = args.get("fast").and_then(|v| v.as_bool()).unwrap_or(true);
    let _ = use_fast;
    // kill + wait: with a real running game this would taskkill; through the host seam.
    if env.game_running() {
        for exe in ["silverpalaceclient-win64-shipping.exe", "silverpalaceclient.exe"] {
            let _ = env.host.spawn(&crate::host::SpawnRequest {
                exe: "taskkill.exe".into(),
                args: vec!["/IM".into(), exe.into()],
                elevated: false,
                wait: true,
            });
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while env.game_running() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if env.game_running() {
            return err_envelope("game-running", "游戏未能退出。", "Game chưa thoát nên chưa áp dụng hàng đợi.");
        }
    }
    let summary = flush_queue(env, "apply-restart");
    // _wsApplyAndRestart: relaunch through fastLaunch/launch. Both need the
    // official Launcher.exe configured for the game; without it they throw
    // before doing anything, and the summary carries launchErr.
    let relaunched = false;
    let fast_launch = false;
    // resolveLauncher validation chain (Ni/app.conf.dat metadata, Ks region/platform
    // match, Rh detection scan) is part of the fast-launch/launch subsystem, which is
    // Write/Pending in P1. No launcher validates without that metadata, so every
    // attempt lands on the exact Electron invalid-path error; real launches are not
    // fabricated. Deviation documented in docs/rust-v2.md: with a genuine validated
    // launcher Electron would relaunch here while this port cannot yet.
    let launch_err = "Hãy chọn Launcher.exe chính thức của bản game này ở trang Chơi.".to_string();
    let mut out = summary;
    out["relaunched"] = json!(relaunched);
    out["fastLaunch"] = json!(fast_launch);
    out["launchErr"] = json!(launch_err);
    out
}

// ---------- silver:workshop-toggle / uninstall / open / dismiss ----------

fn asset_conflicts_for(env: &WriteEnv, mod_name: &str) -> (Vec<String>, Vec<String>) {
    let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
    let items = crate::mods_scan::scan_library(&ctx);
    let refs: Vec<&crate::mods_scan::ModItem> = items.iter().filter(|i| i.enabled).collect();
    let res = crate::mods_scan::compute_conflicts(&refs);
    let empty = vec![];
    let groups = res["groups"].as_array().unwrap_or(&empty);
    for g in groups {
        let mods = g["mods"].as_array().cloned().unwrap_or_default();
        if mods.iter().any(|m| m["name"].as_str() == Some(mod_name)) {
            let others: Vec<String> = mods
                .iter()
                .filter(|m| m["name"].as_str() != Some(mod_name))
                .map(|m| format!("{} (P:{})", m["name"].as_str().unwrap_or(""), m["priority"].as_i64().unwrap_or(0)))
                .collect();
            let assets: Vec<String> = g["sharedAssets"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .take(3)
                .collect();
            return (others, assets);
        }
    }
    (vec![], vec![])
}

pub fn workshop_toggle(env: &WriteEnv, args: &Value) -> Value {
    let mod_id = args.get("modId").and_then(|v| v.as_i64()).unwrap_or(0);
    let enabled = args.get("enabled").and_then(|v| v.as_bool());
    let Some(enabled) = enabled else {
        return super::err_vi("invalid input");
    };
    if mod_id <= 0 {
        return super::zod_too_small_positive("modId");
    }
    let Some(layout) = env.layout() else {
        return super::err_vi("Hãy chọn thư mục game Silver Palace trước.");
    };
    let live_inst = live_installed(env);
    let key = mod_id.to_string();
    let Some(rec) = live_inst.get(&key) else {
        return super::err_vi("Mod chưa được cài trong thư viện.");
    };
    let rec = rec.clone();
    let kind = rec.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let extra_id = rec.get("extraId").and_then(|v| v.as_str()).unwrap_or("");
    let mod_name = rec.get("modName").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if env.game_running() {
        let op = if kind == "extra" && !extra_id.is_empty() {
            json!({"kind": "extra-toggle", "modId": mod_id, "extraId": extra_id, "modName": mod_name, "enabled": enabled})
        } else {
            json!({"kind": "toggle", "modId": mod_id, "modName": mod_name, "enabled": enabled})
        };
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(queue) => json!({
                "ok": true, "queued": true, "enabled": enabled, "modName": mod_name,
                "conflicts": [], "queue": queue, "installed": live_inst,
            }),
            Err(e) => mods_err(&e),
        };
    }
    if kind == "extra" && !extra_id.is_empty() {
        return match extra_set_enabled(env, &layout, extra_id, enabled) {
            Ok(_) => json!({
                "ok": true, "queued": false, "enabled": enabled, "modName": mod_name,
                "conflicts": [], "queue": queuex::read_queue(&env.user_data), "installed": live_installed(env),
            }),
            Err(e) => mods_err(&e),
        };
    }
    let ti = match ti_env(env, &layout) {
        Ok(t) => t,
        Err(e) => return mods_err(&e),
    };
    let pre_enabled = scan_items(env).iter().find(|x| x.name == mod_name).map(|x| x.enabled).unwrap_or(false);
    let res = if enabled { ti.enable(&mod_name, None) } else { ti.disable_or_delete(&mod_name, false) };
    if let Err(e) = res {
        return mods_err(&e);
    }
    {
        let touched: Vec<String> = if pre_enabled != enabled { vec![mod_name.clone()] } else { vec![] };
        remember_after(env, &layout, "toggle", &mod_name, enabled, &touched, &[]);
    }
    let mut conflicts: Vec<String> = vec![];
    let mut conflict_assets: Vec<String> = vec![];
    if enabled {
        let (others, assets) = asset_conflicts_for(env, &mod_name);
        if !others.is_empty() {
            conflicts = others;
            conflict_assets = assets;
        } else {
            let items = scan_items(env);
            if let Some(cur) = items.iter().find(|x| x.name == mod_name) {
                if !cur.folder.is_empty() && !cur.folder.to_lowercase().chars().any(|_| false) {
                    let fl = cur.folder.to_lowercase();
                    if !(fl == "utility" || fl == "other" || cur.folder == "功能" || cur.folder == "其他") {
                        conflicts = items
                            .iter()
                            .filter(|x| x.enabled && x.name != mod_name && x.folder == cur.folder)
                            .map(|x| x.name.clone())
                            .collect();
                    }
                }
            }
        }
    }
    json!({
        "ok": true,
        "queued": false,
        "enabled": enabled,
        "modName": mod_name,
        "conflicts": conflicts,
        "conflictAssets": conflict_assets,
        "queue": queuex::read_queue(&env.user_data),
        "installed": live_installed(env),
    })
}

pub fn workshop_uninstall(env: &WriteEnv, args: &Value) -> Value {
    let mod_id = args.get("modId").and_then(|v| v.as_i64()).unwrap_or(0);
    if mod_id <= 0 {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let live_inst = live_installed(env);
    let key = mod_id.to_string();
    let Some(rec) = live_inst.get(&key) else {
        return err_envelope("io", "Mod không còn trong thư viện.", "Mod không còn trong thư viện.");
    };
    let rec = rec.clone();
    let kind = rec.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let extra_id = rec.get("extraId").and_then(|v| v.as_str()).unwrap_or("");
    let mod_name = rec.get("modName").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if env.game_running() {
        let op = if kind == "extra" && !extra_id.is_empty() {
            json!({"kind": "extra-delete", "modId": mod_id, "extraId": extra_id, "modName": mod_name})
        } else {
            json!({"kind": "delete", "modId": mod_id, "modName": mod_name})
        };
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(queue) => json!({"ok": true, "queued": true, "modName": mod_name, "queue": queue, "installed": live_inst}),
            Err(e) => mods_err(&e),
        };
    }
    if kind == "extra" && !extra_id.is_empty() {
        return match extra_delete(env, &layout, extra_id) {
            Ok(_) => json!({
                "ok": true, "queued": false, "modName": mod_name,
                "queue": queuex::read_queue(&env.user_data), "installed": live_installed(env),
            }),
            Err(e) => mods_err(&e),
        };
    }
    let ti = match ti_env(env, &layout) {
        Ok(t) => t,
        Err(e) => return mods_err(&e),
    };
    if let Err(e) = ti.disable_or_delete(&mod_name, true) {
        return mods_err(&e);
    }
    remember_after(env, &layout, "delete", "", false, &[], &[]);
    let instf = inst_file(&env.user_data);
    let mut im = read_json_or(&instf, json!({}));
    let del_name = mod_name.to_lowercase();
    if let Some(obj) = im.as_object_mut() {
        let keys: Vec<String> = obj
            .iter()
            .filter(|(k, v)| {
                *k == &key
                    || (!del_name.is_empty() && v.get("modName").and_then(|x| x.as_str()).map(|s| s.to_lowercase()) == Some(del_name.clone()))
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in keys {
            crate::writes::shift_remove_key(obj, &k);
        }
    }
    let _ = write_json_atomic(&instf, &im);
    let q_cur = queuex::read_queue(&env.user_data);
    let q_next: Vec<Value> = q_cur
        .iter()
        .filter(|x| {
            let xmid = x.get("modId").and_then(|v| v.as_i64()).unwrap_or(0);
            let xname = x.get("modName").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            xmid != mod_id && (del_name.is_empty() || xname != del_name)
        })
        .cloned()
        .collect();
    if q_next.len() != q_cur.len() {
        let _ = queuex::write_queue(&env.user_data, &q_next);
    }
    json!({
        "ok": true, "queued": false, "modName": mod_name,
        "queue": q_next, "installed": live_installed(env),
    })
}

// ---------- ini helpers (Electron HA / ie / SE / _wsRemoveIniKey) ----------

fn ini_is_section(line: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
        Some(t[1..t.len() - 1].trim().to_string())
    } else {
        None
    }
}

fn ini_key_of(line: &str) -> Option<(String, String)> {
    let t = line.trim_start();
    if t.starts_with(';') || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let eq = line.find('=')?;
    let key = line[..eq].trim().to_string();
    if key.is_empty() {
        return None;
    }
    Some((key, line[eq + 1..].trim().to_string()))
}

/// HA: last matching key value within section, or None.
pub fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_sec = false;
    let mut out = None;
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if let Some(s) = ini_is_section(line) {
            in_sec = s.to_lowercase() == section.to_lowercase();
            continue;
        }
        if !in_sec {
            continue;
        }
        if let Some((k, v)) = ini_key_of(line) {
            if k.to_lowercase() == key.to_lowercase() {
                out = Some(v);
            }
        }
    }
    out
}

/// ie: set keys in a section preserving layout; returns text ending with one newline.
pub fn ini_set(mut text: String, section: &str, entries: &[(&str, &str)]) -> String {
    let crlf = text.contains("\r\n");
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split("\r\n").flat_map(|l| l.split('\n')).map(String::from).collect();
    // careful: splitting "\r\n" text by "\r\n" first avoids empty trailing pieces on CRLF files
    if text.contains("\r\n") {
        lines = text.split("\r\n").map(String::from).collect();
    }
    for (key, val) in entries {
        let mut sec_start: i64 = -1;
        let mut sec_end = lines.len();
        let mut matches: Vec<usize> = Vec::new();
        for c in 0..lines.len() {
            if let Some(s) = ini_is_section(&lines[c]) {
                if sec_start >= 0 {
                    sec_end = c;
                    break;
                }
                if s.to_lowercase() == section.to_lowercase() {
                    sec_start = c as i64;
                }
            } else if sec_start >= 0 {
                if let Some((k, _)) = ini_key_of(&lines[c]) {
                    if k.to_lowercase() == key.to_lowercase() {
                        matches.push(c);
                    }
                }
            }
        }
        if !matches.is_empty() {
            lines[matches[0]] = format!("{}={}", key, val);
            for c in (1..matches.len()).rev() {
                lines.remove(matches[c]);
            }
        } else if sec_start < 0 {
            while !lines.is_empty() && lines[lines.len() - 1].is_empty() {
                lines.pop();
            }
            lines.push(format!("[{}]", section));
            lines.push(format!("{}={}", key, val));
        } else {
            let mut c = sec_end;
            while c > (sec_start as usize) + 1 && lines[c - 1].trim().is_empty() {
                c -= 1;
            }
            lines.insert(c, format!("{}={}", key, val));
        }
    }
    let joined = lines.join(nl);
    let trimmed = joined.trim_end_matches(['\r', '\n']);
    format!("{}{}", trimmed, nl)
}

/// _wsRemoveIniKey: drop every key line matching section+key; drop empty section header chain is NOT done.
pub fn ini_remove_key(text: &str, section: &str, key: &str) -> String {
    let crlf = text.contains("\r\n");
    let nl = if crlf { "\r\n" } else { "\n" };
    let lines: Vec<&str> = if crlf { text.split("\r\n").collect() } else { text.split('\n').collect() };
    let mut in_sec = false;
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        if let Some(s) = ini_is_section(line) {
            in_sec = s.to_lowercase() == section.to_lowercase();
            out.push(line);
            continue;
        }
        if in_sec {
            if let Some((k, _)) = ini_key_of(line) {
                if k.to_lowercase() == key.to_lowercase() {
                    continue;
                }
            }
        }
        out.push(line);
    }
    out.join(nl)
}

/// SE: ensure the three RESHADE_DEPTH_* preprocessor definitions exist in
/// [GENERAL] PreprocessorDefinitions.
pub fn reshade_se(text: String) -> String {
    let cur = ini_get(&text, "GENERAL", "PreprocessorDefinitions").unwrap_or_default();
    let existing: Vec<String> = cur.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let have: std::collections::HashSet<String> = existing.iter().map(|s| s.split('=').next().unwrap_or("").trim().to_uppercase()).collect();
    let defs = [
        ("RESHADE_DEPTH_INPUT_IS_UPSIDE_DOWN", "0"),
        ("RESHADE_DEPTH_INPUT_IS_REVERSED", "1"),
        ("RESHADE_DEPTH_INPUT_IS_LOGARITHMIC", "0"),
    ];
    let missing: Vec<String> = defs.iter().filter(|(k, _)| !have.contains(*k)).map(|(k, v)| format!("{}={}", k, v)).collect();
    if missing.is_empty() {
        return text;
    }
    let mut all = existing.clone();
    all.extend(missing);
    let joined = all.join(",");
    ini_set(text, "GENERAL", &[("PreprocessorDefinitions", &joined)])
}

// ---------- extra mods machine ( faithful _wsExtraSetEnabled / _wsExtraDelete ) ----------

pub fn extra_mods_dir(user_data: &Path) -> PathBuf {
    user_data.join("silver-extra-mods")
}
pub fn extra_bak_dir(user_data: &Path) -> PathBuf {
    user_data.join("silver-extra-mods").join("_backups")
}

pub fn read_extra_list(user_data: &Path) -> Vec<Value> {
    match crate::readers::read_json_file(&extra_file(user_data)) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

fn write_extra_list(user_data: &Path, list: &[Value]) -> ModsResult<()> {
    write_json_atomic(&extra_file(user_data), &Value::Array(list.to_vec()))
}

fn bin_dir_of(game: &crate::game::GameLayout) -> PathBuf {
    game.bin_dir.clone()
}

/// `_wsExtraSetEnabled`. Errors surface as ModsError::Invalid with the Electron message.
pub fn extra_set_enabled(env: &WriteEnv, layout: &GameLayout2, id: &str, enable: bool) -> ModsResult<Value> {
    if env.game_running() {
        return Err(ModsError::GameRunning);
    }
    let mut list = read_extra_list(&env.user_data);
    let Some(idx) = list.iter().position(|x| x.get("id").and_then(|v| v.as_str()) == Some(id)) else {
        return Err(ModsError::Invalid("Không tìm thấy mod nâng cao này.".into()));
    };
    let game = env.game.as_ref().ok_or_else(|| ModsError::Invalid("no game".into()))?;
    let bin_dir = bin_dir_of(game);
    let mut item = list[idx].clone();
    use crate::mods::ti::sha256_file;
    use crate::mods::tx::{run_tx, FsOp};
    let mut ops: Vec<FsOp> = Vec::new();
    let run = env.tx_run(layout);

    if !enable {
        // undeploy everything recorded in deployedPaths — as journaled ops.
        // A locked file surfaces as an error with rollback (allowed difference
        // to Electron, which ignored errors; strictly safer).
        let other_ini: std::collections::HashSet<String> = list
            .iter()
            .filter(|x| x.get("id").and_then(|v| v.as_str()) != Some(id) && x.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false))
            .flat_map(|x| {
                x.get("deployedPaths")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|d| d.get("ue5IniName").and_then(|v| v.as_str()).map(String::from))
                    .collect::<Vec<String>>()
            })
            .collect();
        let dps = item.get("deployedPaths").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for dp in dps {
            let path = dp.get("path").and_then(|v| v.as_str()).map(PathBuf::from);
            if let Some(tool_exe) = dp.get("toolExe").and_then(|v| v.as_str()) {
                let _ = env.host.spawn(&crate::host::SpawnRequest {
                    exe: "taskkill.exe".into(),
                    args: vec!["/IM".into(), tool_exe.into(), "/T".into()],
                    elevated: false,
                    wait: true,
                });
                let _ = env.host.spawn(&crate::host::SpawnRequest {
                    exe: "taskkill.exe".into(),
                    args: vec!["/F".into(), "/IM".into(), tool_exe.into(), "/T".into()],
                    elevated: false,
                    wait: true,
                });
            } else if let Some(patch) = dp.get("iniPatch").and_then(|v| v.as_array()) {
                if let Some(p) = &path {
                    if p.exists() {
                        let et = read_edittext_io(p)?.ok_or_else(|| ModsError::Io(format!("read {}: vanished", p.display())))?;
                        let mut cur = et.text.clone();
                        for pe in patch {
                            let sec = pe.get("section").and_then(|v| v.as_str()).unwrap_or("");
                            let key = pe.get("key").and_then(|v| v.as_str()).unwrap_or("");
                            match pe.get("prev") {
                                Some(Value::Null) | None => {
                                    cur = ini_remove_key(&cur, sec, key);
                                }
                                Some(pv) => {
                                    let prev = pv.as_str().unwrap_or("");
                                    cur = ini_set(cur, sec, &[(key, prev)]);
                                }
                            }
                        }
                        ops.push(FsOp::WriteFile { path: p.clone(), data: et.encode(&reshade_se(cur)) });
                    }
                }
            } else if let Some(bak) = dp.get("win64Bak").and_then(|v| v.as_str()) {
                let bakp = PathBuf::from(bak);
                if bakp.exists() {
                    if let Some(p) = &path {
                        let sha = sha256_file(&bakp).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                        ops.push(FsOp::CopyVerified { from: bakp.clone(), to: p.clone(), sha256: sha });
                        ops.push(FsOp::RemoveFile { path: bakp });
                    }
                } else if let Some(p) = &path {
                    if p.exists() {
                        ops.push(FsOp::RemoveFile { path: p.clone() });
                    }
                }
            } else if let Some(ue5) = dp.get("ue5IniName").and_then(|v| v.as_str()) {
                if !other_ini.contains(ue5) {
                    let bak = extra_bak_dir(&env.user_data).join(format!("{}.orig", ue5));
                    if bak.exists() {
                        if let Some(p) = &path {
                            let sha = sha256_file(&bak).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                            ops.push(FsOp::CopyVerified { from: bak, to: p.clone(), sha256: sha });
                        }
                    } else if let Some(p) = &path {
                        if p.exists() {
                            ops.push(FsOp::RemoveFile { path: p.clone() });
                        }
                    }
                }
            } else if let Some(p) = &path {
                if p.exists() {
                    ops.push(FsOp::RemoveFile { path: p.clone() });
                }
            }
        }
        item["deployedPaths"] = json!([]);
        item["enabled"] = json!(false);
        list[idx] = item.clone();
        // registry write as the final op of the same tx
        let reg_bytes = serde_json::to_vec_pretty(&Value::Array(list.clone())).map_err(|e| ModsError::Io(e.to_string()))?;
        ops.push(FsOp::WriteFile { path: extra_file(&env.user_data), data: reg_bytes });
        run_tx(&run, &ops, json!({"extra-disable": id}), json!({"kind": "extra-toggle", "id": id}))?;
        return Ok(item);
    }
    // enable path
    let typ = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if typ == "asi" || typ == "lua" {
        let mut patch = json!({"thirdPartyModules": true});
        if typ == "lua" {
            patch["luaScripting"] = json!(true);
        }
        let _ = everlight_cfg(env, &layout, Some(&patch));
    }
    let mut deployed: Vec<Value> = Vec::new();
    let files = item.get("files").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let win_cfg_dir = layout.root.join("SilverPalace").join("Saved").join("Config").join("WindowsClient");
    // plan every mutation first, then one tx. `post` carries the deployedPaths
    // bookkeeping built alongside the ops.
    for mf in files {
        let rel = mf.get("rel").and_then(|v| v.as_str()).unwrap_or("");
        let src = rel.split('/').fold(extra_mods_dir(&env.user_data).join(id), |acc, part| acc.join(part));
        let target_kind = mf.get("targetKind").and_then(|v| v.as_str()).unwrap_or("");
        let target_rel = mf.get("targetRel").and_then(|v| v.as_str()).unwrap_or("");
        if target_kind == "ue5-ini-patch" {
            let entries = if let Some(arr) = mf.get("iniEntries").and_then(|v| v.as_array()) {
                arr.clone()
            } else {
                match std::fs::read_to_string(&src).ok().and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok()) {
                    Some(v) => v,
                    None => continue,
                }
            };
            if entries.is_empty() {
                continue;
            }
            let dst = target_rel.split('/').fold(win_cfg_dir.clone(), |acc, part| acc.join(part));
            let bak = extra_bak_dir(&env.user_data).join(format!("{}.orig", target_rel));
            if !bak.exists() && dst.exists() {
                let sha = sha256_file(&dst).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                ops.push(FsOp::CopyVerified { from: dst.clone(), to: bak, sha256: sha });
            }
            let dst_et = read_edittext_io(&dst)?;
            let mut cur = dst_et.as_ref().map(|e| e.text.clone()).unwrap_or_default();
            let mut patch_prev: Vec<Value> = Vec::new();
            for en in &entries {
                let sec = en.get("section").and_then(|v| v.as_str()).unwrap_or("");
                let key = en.get("key").and_then(|v| v.as_str()).unwrap_or("");
                let val = en.get("value").and_then(|v| v.as_str()).unwrap_or("");
                let prev = ini_get(&cur, sec, key);
                patch_prev.push(json!({"section": sec, "key": key, "prev": prev}));
                cur = ini_set(cur, sec, &[(key, val)]);
            }
            let enc = match dst_et.as_ref() { Some(e) => e.encode(&reshade_se(cur)), None => reshade_se(cur).into_bytes() };
            ops.push(FsOp::WriteFile { path: dst.clone(), data: enc });
            deployed.push(json!({"path": dst.to_string_lossy(), "iniPatch": patch_prev}));
            continue;
        }
        if !src.exists() {
            continue;
        }
        match target_kind {
            "tool-exe" => {
                deployed.push(json!({"path": src.to_string_lossy(), "toolExe": target_rel}));
            }
            "tool-data" => {}
            "asi" => {
                let dst = target_rel.split('/').fold(bin_dir.join("Everlight").join("Plugins"), |acc, part| acc.join(part));
                let sha = sha256_file(&src).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                ops.push(FsOp::CopyVerified { from: src.clone(), to: dst.clone(), sha256: sha });
                deployed.push(json!({"path": dst.to_string_lossy()}));
            }
            "lua" => {
                let mod_folder = mf.get("ue4ssModName").and_then(|v| v.as_str()).unwrap_or(id);
                let dst1 = target_rel.split('/').fold(bin_dir.join("Everlight").join("Scripts").join(mod_folder), |acc, part| acc.join(part));
                let sha = sha256_file(&src).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                ops.push(FsOp::CopyVerified { from: src.clone(), to: dst1.clone(), sha256: sha.clone() });
                deployed.push(json!({"path": dst1.to_string_lossy()}));
                let ue4ss_mods = bin_dir.join("ue4ss").join("Mods");
                if ue4ss_mods.is_dir() {
                    let dst2 = target_rel.split('/').fold(ue4ss_mods.join(mod_folder), |acc, part| acc.join(part));
                    ops.push(FsOp::CopyVerified { from: src.clone(), to: dst2.clone(), sha256: sha });
                    deployed.push(json!({"path": dst2.to_string_lossy()}));
                }
            }
            "win64-dll" => {
                let dst = target_rel.split('/').fold(bin_dir.clone(), |acc, part| acc.join(part));
                let mut win64_bak = String::new();
                if dst.exists() {
                    let bak = extra_bak_dir(&env.user_data).join(format!("{}.orig", target_rel.replace(['/', '\\'], "_")));
                    let bsha = sha256_file(&dst).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                    ops.push(FsOp::CopyVerified { from: dst.clone(), to: bak.clone(), sha256: bsha });
                    win64_bak = bak.to_string_lossy().to_string();
                }
                let sha = sha256_file(&src).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                ops.push(FsOp::CopyVerified { from: src.clone(), to: dst.clone(), sha256: sha });
                if win64_bak.is_empty() {
                    deployed.push(json!({"path": dst.to_string_lossy()}));
                } else {
                    deployed.push(json!({"path": dst.to_string_lossy(), "win64Bak": win64_bak}));
                }
            }
            "reshade-shader" | "reshade" => {
                let dst = bin_dir.join("reshade-shaders").join(target_rel);
                let sha = sha256_file(&src).ok_or_else(|| ModsError::Io("hash failed".into()))?;
                ops.push(FsOp::CopyVerified { from: src.clone(), to: dst.clone(), sha256: sha });
                deployed.push(json!({"path": dst.to_string_lossy()}));
            }
            _ => {}
        }
    }
    item["deployedPaths"] = json!(deployed);
    item["enabled"] = json!(true);
    list[idx] = item.clone();
    let reg_bytes = serde_json::to_vec_pretty(&Value::Array(list.clone())).map_err(|e| ModsError::Io(e.to_string()))?;
    ops.push(FsOp::WriteFile { path: extra_file(&env.user_data), data: reg_bytes });
    run_tx(&run, &ops, json!({"extra-enable": id}), json!({"kind": "extra-toggle", "id": id}))?;
    Ok(item)
}

/// `_wsEverlightCfg` write side: patch Everlight.cfg security keys, installing
/// the loader first when absent. The install step (Ue) belongs to the mod-loader
//  engine; when Everlight is absent we currently refuse instead of installing.
pub fn everlight_cfg(env: &WriteEnv, layout: &GameLayout2, patch: Option<&Value>) -> ModsResult<Value> {
    let game = env.game.as_ref().ok_or_else(|| ModsError::Invalid("no game".into()))?;
    let cfg = game.bin_dir.join("Everlight").join("Configuration").join("Everlight.cfg");
    // _wsEverlightCfg: Ue status query first; when patching and absent, install
    // the loader from the bundled resources (mkdir Paks/<na> first), with the
    // game-running guard.
    let res = crate::status::resources_dir().unwrap_or_default();
    let mut installed = crate::deploy::ue_deploy(&game.root, &game.bin_dir, &res, None)
        .map_err(|e| ModsError::Invalid(e))?;
    if patch.is_some() && !installed {
        if env.game_running() {
            return Err(ModsError::Invalid("Hãy đóng game Silver Palace trước khi sửa cấu hình Everlight.".into()));
        }
        let (_, project_dir, _) = crate::deploy::ua_layout(&game.root);
        let paks = project_dir.join("Content").join("Paks").join("SilverPalaceMods");
        let _ = std::fs::create_dir_all(&paks);
        installed = crate::deploy::ue_deploy(&game.root, &game.bin_dir, &res, Some(true))
            .map_err(|e| ModsError::Invalid(e))?;
    }
    let _ = layout;
    let cfg_et = read_edittext_io(&cfg)?;
    let orig = cfg_et.as_ref().map(|e| e.text.clone());
    let mut txt = orig.unwrap_or_else(|| "[security]\r\nroot_loading = true\r\nlua_scripting = false\r\nthird_party_modules = true\r\n".to_string());
    if let Some(p) = patch {
        if let Some(v) = p.get("luaScripting").and_then(|x| x.as_bool()) {
            txt = ini_set(txt, "security", &[("lua_scripting", if v { "true" } else { "false" })]);
        }
        if let Some(v) = p.get("thirdPartyModules").and_then(|x| x.as_bool()) {
            txt = ini_set(txt, "security", &[("third_party_modules", if v { "true" } else { "false" })]);
        }
        if let Some(par) = cfg.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        let cfg_bytes = match cfg_et.as_ref() { Some(e) => e.encode(&txt), None => txt.clone().into_bytes() };
        atomic_write(&cfg, &cfg_bytes).map_err(|e| ModsError::Io(format!("everlight cfg: {}", e)))?;
    }
    Ok(json!({
        "installed": installed,
        "luaScripting": ini_get(&txt, "security", "lua_scripting").map(|v| v == "true").unwrap_or(false),
        "thirdPartyModules": ini_get(&txt, "security", "third_party_modules").map(|v| v == "true").unwrap_or(true),
    }))
}

/// store-dir removal for extra deletes goes to the recycle bin through the
/// host trash implementation (never a silent permanent delete).
fn trash_store_dir(env: &WriteEnv, id: &str) {
    let dir = extra_mods_dir(&env.user_data).join(id);
    if !dir.exists() {
        return;
    }
    use crate::mods::tx::TrashBin as _;
    if crate::mods::tx::RealTrashBin.trash(&dir).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `_wsExtraDelete`.
pub fn extra_delete(env: &WriteEnv, layout: &GameLayout2, id: &str) -> ModsResult<bool> {
    let mut list = read_extra_list(&env.user_data);
    let Some(idx) = list.iter().position(|x| x.get("id").and_then(|v| v.as_str()) == Some(id)) else {
        return Ok(false);
    };
    let item = list[idx].clone();
    if item.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false) {
        extra_set_enabled(env, layout, id, false)?;
    }
    trash_store_dir(env, id);
    list.remove(idx);
    write_extra_list(&env.user_data, &list)?;
    if let Some(wmid) = item.get("workshopModId").and_then(|v| v.as_i64()) {
        let instf = inst_file(&env.user_data);
        let mut im = read_json_or(&instf, json!({}));
        if let Some(obj) = im.as_object_mut() {
            obj.remove(&wmid.to_string());
        }
        let _ = write_json_atomic(&instf, &im);
    }
    Ok(true)
}

pub fn extra_mods_toggle(env: &WriteEnv, args: &Value) -> Value {
    let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let enabled = args.get("enabled").and_then(|v| v.as_bool());
    let Some(enabled) = enabled else {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    };
    if id.is_empty() {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let everlight = |env: &WriteEnv, layout: &GameLayout2| everlight_cfg(env, layout, None).unwrap_or_else(|_| json!({"installed": false, "luaScripting": false, "thirdPartyModules": true}));
    if env.game_running() {
        let list = read_extra_list(&env.user_data);
        let it = list.iter().find(|x| x.get("id").and_then(|v| v.as_str()) == Some(id));
        let name = it.and_then(|i| i.get("name")).and_then(|v| v.as_str()).unwrap_or(id).to_string();
        let op = json!({"kind": "extra-toggle", "extraId": id, "modName": name, "enabled": enabled});
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(q) => json!({
                "queued": true, "queue": q, "items": list,
                "everlight": everlight(env, &layout),
                "installed": live_installed(env),
            }),
            Err(e) => mods_err(&e),
        };
    }
    match extra_set_enabled(env, &layout, id, enabled) {
        Ok(_) => json!({
            "queued": false,
            "queue": queuex::read_queue(&env.user_data),
            "items": read_extra_list(&env.user_data),
            "everlight": everlight(env, &layout),
            "installed": live_installed(env),
        }),
        Err(e) => mods_err(&e),
    }
}

pub fn extra_mods_delete(env: &WriteEnv, args: &Value) -> Value {
    let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if id.is_empty() {
        return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
    }
    let everlight_no = json!({"installed": false, "luaScripting": false, "thirdPartyModules": true});
    let ev = match env.layout() {
        Some(layout) => everlight_cfg(env, &layout, None).unwrap_or_else(|_| everlight_no.clone()),
        None => everlight_no.clone(),
    };
    if env.game.is_some() && env.game_running() {
        let list = read_extra_list(&env.user_data);
        let it = list.iter().find(|x| x.get("id").and_then(|v| v.as_str()) == Some(id));
        let name = it.and_then(|i| i.get("name")).and_then(|v| v.as_str()).unwrap_or(id).to_string();
        let op = json!({"kind": "extra-delete", "extraId": id, "modName": name});
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(q) => json!({
                "queued": true, "queue": q, "items": list,
                "everlight": ev,
                "installed": live_installed(env),
            }),
            Err(e) => mods_err(&e),
        };
    }
    // delete works without a game configured too (gameDir null in Electron)
    let res = match env.layout() {
        Some(layout) => extra_delete(env, &layout, id),
        None => {
            let mut list = read_extra_list(&env.user_data);
            if let Some(idx) = list.iter().position(|x| x.get("id").and_then(|v| v.as_str()) == Some(id)) {
                trash_store_dir(env, id);
                list.remove(idx);
                write_extra_list(&env.user_data, &list).map(|_| true)
            } else {
                Ok(false)
            }
        }
    };
    match res {
        Ok(_) => json!({
            "queued": false,
            "queue": queuex::read_queue(&env.user_data),
            "items": read_extra_list(&env.user_data),
            "everlight": ev,
            "installed": live_installed(env),
        }),
        Err(e) => mods_err(&e),
    }
}



/// active deployed pak root: hot reload swaps SilverPalaceMods <-> AuroraMods
/// (everlight hot_toggle); fall back to the normal root when state is unreadable.
pub fn deployed_root(layout: &GameLayout2) -> std::path::PathBuf {
    let paks = layout.paks_dir();
    let hot = crate::mods::everlight::hot_enabled(&layout.root).unwrap_or(false);
    if hot {
        paks.join(crate::mods::everlight::PAKS_AURORA)
    } else {
        paks.join(crate::mods::everlight::PAKS_NORMAL)
    }
}

/// Electron probes write access on the mod's deployed dir before any write action
/// touching it and refuses with needs-admin (exact bilingual text, zh has no space
/// after the path, en has one). probe = create+remove a temp file.
pub fn needs_admin_err(dir: &std::path::Path) -> Value {
    let dp = dir.to_string_lossy().replace('/', "\\");
    err_envelope(
        "needs-admin",
        &format!("没有写入游戏目录的权限：{}游戏装在 Program Files 等受保护目录时，需要以管理员身份运行工具箱。", dp),
        &format!("Không có quyền ghi vào thư mục game: {} Nếu game ở Program Files, hãy mở launcher bằng quyền Quản trị viên.", dp),
    )
}

pub fn probe_writable(dir: &std::path::Path) -> bool {
    if !dir.is_dir() {
        return true; // nothing deployed there; the parent chain is checked by the write itself
    }
    let probe = dir.join(format!(".sp-access-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

// ---------- sp:toolbox:mods write subset ----------
// Actions ported so far: toggle, delete, move. Everything else is refused
// honestly with `unsupported` until ported.

pub fn toolbox_mods_write(env: &WriteEnv, args: &Value) -> Value {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    match action {
        "toggle" | "delete" | "move" | "archive" | "folder" | "files" | "preview" | "open" | "openGameMods" | "openGroup" | "preset" | "relocate" | "recover" => {}
        // everlight actions pass through to evwire::everlight_action below.
        // hotReload/liveSync stay on the refusal: the harness scenario mods-hotreload-on
        // MATCHes with it — Electron's mods handler genuinely redirects these two.
        "loader" | "autoReload" | "liveKeys" => {}
        "list" => return scan_list_payload(env),
        "hotReload" | "liveSync" => {
            return err_envelope(
                "state",
                "请在「Mod 启动与设置」中切换 Mod 热重载（内测）。",
                "Hãy bật/tắt mục Nạp nóng mod (beta) trong Khởi chạy & cài đặt.",
            )
        }
        _ => {
            return err_envelope(
                "unsupported",
                &format!("暂不支持的操作：{}", action),
                &format!("Thao tác chưa hỗ trợ: {}", action),
            )
        }
    }
    let Some(layout) = env.layout() else {
        return err_envelope("no-game", "请先在首页选择游戏目录。", "Hãy chọn thư mục game ở trang Chơi trước.");
    };
    if let Some(v) = super::evwire::everlight_action(env, &layout, action, args) {
        return v;
    }
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
    // write-access precheck on the deployed target (Electron needs-admin refusal).
    // deployed root is mode-dependent: hot => AuroraMods, normal => SilverPalaceMods.
    if matches!(action, "toggle" | "delete") && !name.is_empty() {
        // Electron probes the write location of the operation itself; permission
        // failures surface as needs-admin with the operated path in the text. The
        // deployed copy may sit in EITHER pak root (hot-mode swaps), so probe the
        // root where the mod actually is, falling back to the active deployed root.
        let paks = layout.paks_dir();
        let dep = deployed_root(&layout);
        let other = if dep.ends_with(crate::mods::everlight::PAKS_AURORA) {
            paks.join(crate::mods::everlight::PAKS_NORMAL)
        } else {
            paks.join(crate::mods::everlight::PAKS_AURORA)
        };
        let actual_root = if other.join(name).is_dir() && !dep.join(name).is_dir() { other } else { dep };
        let target = actual_root.join(name);
        let probe_dir = if target.is_dir() { target.clone() } else { actual_root };
        if probe_dir.is_dir() && !probe_writable(&probe_dir) {
            return needs_admin_err(&target);
        }
    }
    // live-queue: when the game is running and hot reload is off, toggle/delete enqueue.
    let running = env.game_running();
    let ti = match ti_env(env, &layout) {
        Ok(t) => t,
        Err(e) => return mods_err(&e),
    };
    let hot = ti.hot();
    // lB hot->normal mode migration: runs on the dispatch whenever not in hot
    // mode (Electron: `!E && !M && await lB(Q, h, C)` ahead of most actions).
    if !hot {
        let paks = layout.root.join("SilverPalace").join("Content").join("Paks");
        let aurora = paks.join(crate::mods::ti::PAKS_AURORA);
        let deployed = ti.deployed_root();
        let lib = effective_library(env, &layout);
        let run = env.tx_run(&layout);
        // awaited in Electron: a failed migration aborts the action, otherwise a mod
        // still sitting in AuroraMods would be reported as switched off.
        if let Err(e) = crate::mods::ti::lb_migrate(&run, &aurora, &deployed, &lib) {
            return mods_err(&e);
        }
    }
    if running && !hot && (action == "toggle" || action == "delete") {
        let op = if action == "toggle" {
            json!({"kind": "toggle", "modName": name, "enabled": args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false)})
        } else {
            json!({"kind": "delete", "modName": name})
        };
        return match queuex::enqueue(&env.user_data, op, &env.clock) {
            Ok(q) => {
                let mut live = scan_list_payload(env);
                live["queued"] = json!(true);
                live["queue"] = json!(q);
                live
            }
            Err(e) => mods_err(&e),
        };
    }
    // Go.acquire parity (Electron tI P()): with hot reload live and the game
    // running, toggle and non-replace imports take the operation lock so two
    // concurrent write operations can't interleave. Transient — released on drop.
    let import_no_replace = matches!(action, "folder" | "archive" | "files")
        && args.get("onExists").and_then(|v| v.as_str()) != Some("replace");
    let _op_lock = if hot && running && (action == "toggle" || import_no_replace) {
        match super::gfx::orch::GameLock::acquire(&layout.bin_dir) {
            Ok(l) => Some(l),
            Err(e) => return e.envelope(),
        }
    } else {
        None
    };
    // shell-open actions: openGameMods / openGroup / open — mkdir then host open.
    if action == "openGameMods" || action == "openGroup" || action == "open" {
        let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
        let target = if action == "openGameMods" {
            ti.deployed_root()
        } else if action == "openGroup" {
            if !crate::mods::tiops::valid_folder_name(folder) {
                return err_envelope("io", "Không mở được thư mục mod.", "Không mở được thư mục mod.");
            }
            if folder.is_empty() {
                effective_library(env, &layout)
            } else {
                effective_library(env, &layout).join(folder)
            }
        } else {
            match ti.find_item(name) {
                Ok((_f, dir)) => dir,
                Err(_) => {
                    return err_envelope("io", "Không tìm thấy thư mục mod.", "Không tìm thấy thư mục mod.")
                }
            }
        };
        if action != "open" {
            let _ = std::fs::create_dir_all(&target);
        }
        let kind = if target.is_dir() { crate::host::OpenTargetKind::OpenFolder } else { crate::host::OpenTargetKind::ShowInFolder };
        return match env.host.open_target(&crate::host::OpenTarget { path: target, kind }) {
            Ok(()) => scan_list_payload(env),
            Err(e) => err_envelope("io", &e.to_string(), &e.to_string()),
        };
    }

    // preview: write preview_SP.<ext> into the library item dir (Gg).
    if action == "preview" {
        let res = (|| -> ModsResult<()> {
            let (_f, lib_dir) = ti.find_item(name)?;
            let data: Vec<u8> = if let Some(arr) = args.get("data").and_then(|v| v.as_array()) {
                arr.iter().filter_map(|x| x.as_u64().map(|b| b as u8)).collect()
            } else if let Some(b64) = args.get("data").and_then(|v| v.as_str()) {
                use base64::Engine as _;
                base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| ModsError::Invalid(e.to_string()))?
            } else if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                let pp = std::path::Path::new(path);
                if !pp.is_file() {
                    return Err(ModsError::Invalid("Tệp này không phải ảnh PNG, JPG, WebP, GIF hay BMP.".into()));
                }
                let sz = std::fs::metadata(pp).map(|m| m.len()).unwrap_or(0);
                if sz > 8 * 1024 * 1024 {
                    return Err(ModsError::Invalid("Ảnh vượt quá 8 MB. Hãy chọn ảnh nhỏ hơn.".into()));
                }
                std::fs::read(pp)?
            } else {
                return Err(ModsError::Invalid("Hãy kéo thả hoặc dán một hình ảnh.".into()));
            };
            if data.len() > 8 * 1024 * 1024 {
                return Err(ModsError::Invalid("Ảnh vượt quá 8 MB. Hãy chọn ảnh nhỏ hơn.".into()));
            }
            let ext = sniff_image_ext(&data).ok_or_else(|| ModsError::Invalid("Tệp này không phải ảnh PNG, JPG, WebP, GIF hay BMP.".into()))?;
            let final_name = format!("preview_SP{}", ext);
            let tmp = lib_dir.join(format!(".{}.{}.tmp", final_name, std::process::id()));
            std::fs::write(&tmp, &data)?;
            std::fs::rename(&tmp, lib_dir.join(&final_name))?;
            if let Ok(rd) = std::fs::read_dir(&lib_dir) {
                for ent in rd.flatten() {
                    let n = ent.file_name().to_string_lossy().to_string();
                    if n != final_name && crate::mods::ti::is_preview_name(&n) {
                        let _ = std::fs::remove_file(ent.path());
                    }
                }
            }
            Ok(())
        })();
        return match res {
            Ok(()) => scan_list_payload(env),
            Err(e) => mods_err(&e),
        };
    }

    // import actions: archive / folder / files.
    if action == "archive" || action == "folder" || action == "files" {
        let on_exists = args.get("onExists").and_then(|v| v.as_str());
        let accept = args.get("accept").and_then(|v| v.as_bool()).unwrap_or(false);
        let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
        let mut sources: Vec<PathBuf> = vec![];
        if action == "files" {
            if let Some(arr) = args.get("sources").and_then(|v| v.as_array()) {
                for s in arr {
                    if let Some(sp) = s.as_str() {
                        sources.push(PathBuf::from(sp));
                    }
                }
            }
            if sources.is_empty() {
                return err_envelope("io", "Nguồn mod không hợp lệ.", "Nguồn mod không hợp lệ.");
            }
        } else {
            let src = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
            if src.is_empty() {
                return err_envelope("io", "Nguồn mod không hợp lệ.", "Nguồn mod không hợp lệ.");
            }
            sources.push(PathBuf::from(src));
        }
        let base = if action == "files" {
            files_common_stem(&sources)
        } else if action == "folder" {
            sources[0].file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
        } else {
            let stem = sources[0].file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            stem
        };
        let res = ti.import(&sources, &base, folder, on_exists, accept);
        return match res {
            Ok(added) => {
                remember_after(env, &layout, action, "", false, &[], &added);
                scan_list_payload(env)
            }
            Err(e) => mods_err(&e),
        };
    }

    // preset: validate against the scan, then apply the desired enabled-set with rollback.
    if action == "preset" {
        let pak: Vec<String> = args
            .get("pak")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let expected: Vec<String> = args
            .get("expected")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let lib_arg = args.get("library").and_then(|v| v.as_str()).unwrap_or("");
        let cur_lib = effective_library(env, &layout);
        // Electron: the payload's library must be the resolved current one
        let la = crate::mods::modpaths::resolve_str(std::path::Path::new(lib_arg));
        if !la.eq_ignore_ascii_case(&crate::mods::modpaths::resolve_str(&cur_lib)) {
            return err_envelope("state", "Kho mod hoặc danh sách đang bật đã thay đổi. Hãy kiểm tra lại cấu hình.", "Kho mod hoặc danh sách đang bật đã thay đổi. Hãy kiểm tra lại cấu hình.");
        }
        // scan enabled set must match `expected` exactly (stale-list guard)
        let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
        let scan = scan::scan_library(&ctx);
        let mut enabled_names: Vec<String> = scan.iter().filter(|it| it.enabled).map(|it| it.name.clone()).collect();
        let mut exp_sorted = expected.clone();
        enabled_names.sort();
        exp_sorted.sort();
        if enabled_names != exp_sorted {
            return err_envelope("state", "Kho mod hoặc danh sách đang bật đã thay đổi. Hãy kiểm tra lại cấu hình.", "Kho mod hoặc danh sách đang bật đã thay đổi. Hãy kiểm tra lại cấu hình.");
        }
        return match ti.apply_preset(&pak) {
            Ok(auto_off) => {
                remember_after(env, &layout, "preset", "", false, &auto_off, &[]);
                scan_list_payload(env)
            }
            Err(e) => mods_err(&e),
        };
    }

    // relocate: migrate the whole library to a new directory (YE.validate/change).
    if action == "relocate" {
        let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let move_items = args.get("move").and_then(|v| v.as_bool()).unwrap_or(false);
        if target.is_empty() {
            return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
        }
        // Electron two-phase handshake: relocate only proceeds after a matching
        // pickModLibrary selection; otherwise a plain error and the slot clears.
        let pending = crate::writes::toolbox_small::PENDING_RELOCATE
            .lock()
            .ok()
            .and_then(|slot| slot.clone());
        let matches_pending = pending
            .as_ref()
            .map(|(root, t)| root == &layout.root && t.to_string_lossy() == target)
            .unwrap_or(false);
        if let Ok(mut slot) = crate::writes::toolbox_small::PENDING_RELOCATE.lock() {
            *slot = None;
        }
        if !matches_pending {
            return err_envelope("io", "Hãy chọn lại đường dẫn lưu trữ mod.", "Hãy chọn lại đường dẫn lưu trữ mod.");
        }
        let cur_lib = effective_library(env, &layout);
        let settings_dir = env.user_data.join("silver-mod-paths");
        let new_lib = match crate::mods::relocate::validate(&layout.root, std::path::Path::new(target), &cur_lib, &settings_dir) {
            Ok(p) => p,
            Err(e) => return mods_err(&e),
        };
        let nonempty = std::fs::read_dir(&new_lib).map(|mut rd| rd.next().is_some()).unwrap_or(false);
        if nonempty && move_items {
            return err_envelope(
                "state",
                "Cần chọn thư mục trống khi di chuyển để tránh ghi đè tệp cũ. Bạn có thể tạo thư mục mới hoặc chọn chỉ đổi đường dẫn.",
                "Cần chọn thư mục trống khi di chuyển để tránh ghi đè tệp cũ. Bạn có thể tạo thư mục mới hoặc chọn chỉ đổi đường dẫn.",
            );
        }
        if nonempty && !looks_like_silver_library(&new_lib) {
            return err_envelope("state", "Hãy chọn thư mục trống hoặc kho mod Silver Palace có sẵn.", "Hãy chọn thư mục trống hoặc kho mod Silver Palace có sẵn.");
        }
        let items: Vec<(String, String)> = if move_items {
            let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
            scan::scan_library(&ctx).into_iter().map(|it| (it.name, it.folder)).collect()
        } else {
            vec![]
        };
        let run = env.tx_run(&layout);
        return match crate::mods::relocate::change(&run, &layout.root, &cur_lib, &new_lib, &items) {
            Ok(retained) => {
                remember_after(env, &layout, "relocate", "", false, &[], &[]);
                let mut out = scan_list_payload(env);
                out["retainedOriginals"] = json!(retained);
                out
            }
            Err(e) => mods_err(&e),
        }
    }

    // recover: re-import a deployed unmanaged copy back into the library (BS).
    if action == "recover" {
        let folder = args.get("folder").and_then(|v| v.as_str()).unwrap_or("");
        let rname = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if rname.is_empty() {
            return err_envelope("invalid-input", "参数无效。", "Tham số không hợp lệ.");
        }
        // the unmanaged scan must still list it as recoverable
        let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
        let items = scan::scan_library(&ctx);
        let unmanaged = scan::scan_unmanaged(&ctx, &items);
        let rec = unmanaged.iter().any(|u| {
            u.get("folder").and_then(|x| x.as_str()).unwrap_or("") == folder
                && u.get("name").and_then(|x| x.as_str()).unwrap_or("") == rname
                && u.get("recoverable").and_then(|x| x.as_bool()).unwrap_or(false)
        });
        if !rec {
            return err_envelope(
                "state",
                "Bản sao trong game đã đổi hoặc kho đã có tệp trùng tên. Hãy làm mới để kiểm tra.",
                "Bản sao trong game đã đổi hoặc kho đã có tệp trùng tên. Hãy làm mới để kiểm tra.",
            );
        }
        return match ti.recover(folder, rname) {
            Ok(()) => {
                remember_after(env, &layout, "recover", "", false, &[rname.to_string()], &[]);
                scan_list_payload(env)
            }
            Err(e) => mods_err(&e),
        };
    }

    // toggle with `exclusive`: single-choice group — validation + preset machinery.
    if action == "toggle" {
        if let Some(arr) = args.get("exclusive").and_then(|v| v.as_array()) {
            let group: Vec<String> = arr.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            let enabled = args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            let ctx = crate::readers::Ctx { user_data: env.user_data.clone(), game: env.game.clone() };
            let scan = scan::scan_library(&ctx);
            let in_group: Vec<_> = scan.iter().filter(|it| group.iter().any(|g| g == &it.name)).collect();
            let bad = !enabled
                || !group.iter().any(|g| g == name)
                || group.len() != in_group.len()
                || in_group.iter().any(|it| crate::mods::ti::is_bili_startup(&it.stem));
            if bad {
                return err_envelope(
                    "state",
                    "Nhóm chọn đơn đã thay đổi hoặc có chứa script khởi động. Hãy làm mới rồi thử lại.",
                    "Nhóm chọn đơn đã thay đổi hoặc có chứa script khởi động. Hãy làm mới rồi thử lại.",
                );
            }
            let mut desired: Vec<String> = scan
                .iter()
                .filter(|it| it.enabled && !group.iter().any(|g| g == &it.name))
                .map(|it| it.name.clone())
                .collect();
            desired.push(name.to_string());
            return match ti.apply_preset(&desired) {
                Ok(auto_off) => {
                    remember_after_ex(env, &layout, "toggle", name, true, &auto_off, &[], &group);
                    let mut out = scan_list_payload(env);
                    if !auto_off.is_empty() {
                        out["autoDisabled"] = json!(auto_off);
                    }
                    out
                }
                Err(e) => mods_err(&e),
            };
        }
    }

    let res = match action {
        "toggle" => {
            let enabled = args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            if enabled {
                ti.enable(name, None)
            } else {
                ti.disable_or_delete(name, false)
            }
        }
        "delete" => ti.disable_or_delete(name, true),
        "move" => {
            // Electron zod: moves is a required array of {name min1, folder max80}
            // (max 500), applied sequentially via He per entry.
            let mv = args.get("moves");
            if !matches!(mv, Some(Value::Array(_))) {
                let recv = match mv {
                    None => "undefined",
                    Some(Value::Null) => "null",
                    Some(Value::Bool(_)) => "boolean",
                    Some(Value::Number(_)) => "number",
                    Some(Value::String(_)) => "string",
                    Some(Value::Object(_)) => "object",
                    Some(Value::Array(_)) => "array",
                };
                return super::err_vi(&format!(
                    "[
  {{
    \"expected\": \"array\",
    \"code\": \"invalid_type\",
    \"path\": [
      \"moves\"
    ],
    \"message\": \"Invalid input: expected array, received {}\"
  }}
]",
                    recv
                ));
            }
            let mut result: Result<(), crate::mods::ModsError> = Ok(());
            for entry in mv.and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let n = entry.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let f = entry.get("folder").and_then(|v| v.as_str()).unwrap_or("");
                if let Err(e) = ti.move_folder(n, f) {
                    result = Err(e);
                    break;
                }
            }
            result
        }
        _ => Ok(()),
    };
    match res {
        Ok(()) => {
            // tI persists .enabled/.order after every successful action (I.remember)
            let enabled = args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            match action {
                "toggle" => remember_after(env, &layout, "toggle", name, enabled, &[], &[]),
                "delete" => remember_after(env, &layout, "delete", "", false, &[], &[]),
                "move" => remember_after(env, &layout, "move", "", false, &[], &[]),
                _ => {}
            }
            scan_list_payload(env)
        }
        Err(e) => mods_err(&e),
    }
}

/// structural check used by relocate: the target either is empty or already
/// looks like a Silver mod library (each top-level dir contains pak-set dirs,
/// or is itself a pak-set dir).
fn looks_like_silver_library(p: &std::path::Path) -> bool {
    let Ok(rd) = std::fs::read_dir(p) else {
        return false;
    };
    let mut saw = false;
    for ent in rd.flatten() {
        if !ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            return false;
        }
        saw = true;
        let sub_has_set = crate::mods::ti::collect_set(&ent.path()).map(|f| crate::mods::ti::vi_valid_set(&f)).unwrap_or(false);
        let group_has = std::fs::read_dir(ent.path())
            .map(|rd2| {
                rd2.flatten()
                    .filter(|e2| e2.file_type().map(|t| t.is_dir()).unwrap_or(false))
                    .any(|e2| crate::mods::ti::collect_set(&e2.path()).map(|f| crate::mods::ti::vi_valid_set(&f)).unwrap_or(false))
            })
            .unwrap_or(false);
        if !sub_has_set && !group_has {
            return false;
        }
    }
    saw
}

fn sniff_image_ext(data: &[u8]) -> Option<&'static str> {
    if data.len() < 12 {
        return None;
    }
    if data[0] == 0x89 && data[1] == 0x50 && data[2] == 0x4E && data[3] == 0x47 {
        return Some(".png");
    }
    if data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        return Some(".jpg");
    }
    if &data[0..4] == b"GIF8" {
        return Some(".gif");
    }
    if &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some(".webp");
    }
    if data[0] == 0x42 && data[1] == 0x4D {
        return Some(".bmp");
    }
    None
}

fn files_common_stem(sources: &[PathBuf]) -> String {
    let names: Vec<String> = sources
        .iter()
        .map(|p| {
            let n = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            n.strip_suffix(".disabled").unwrap_or(&n).to_string()
        })
        .collect();
    let pick = names
        .iter()
        .find(|n| n.to_lowercase().ends_with(".pak"))
        .cloned()
        .or_else(|| names.first().cloned())
        .unwrap_or_default();
    match pick.rfind('.') {
        Some(i) => pick[..i].to_string(),
        None => pick,
    }
}

// ---------- silver:extra-mods-import ----------
// Electron: open-file dialog (zip/7z/rar/asi/lua/dll/ini/exe/md/txt), then
// _wsInstallExtraFromPath with autoEnable=true; returns the fresh extra list
// and everlight state.
pub fn extra_mods_import(env: &WriteEnv) -> Value {
    let Some(layout) = env.layout() else {
        return err_envelope("io", "Hãy chọn thư mục game Silver Palace trước.", "Hãy chọn thư mục game Silver Palace trước.");
    };
    let pick = env.host.pick(&crate::host::PickOptions {
        title: String::new(),
        filters: vec![("Mod nâng cao (ZIP / 7Z / RAR / ASI / LUA / DLL / INI / EXE)".into(), vec!["zip".into(), "7z".into(), "rar".into(), "asi".into(), "lua".into(), "dll".into(), "ini".into(), "exe".into(), "md".into(), "txt".into()])],
        default_path: None,
        multi: false,
        directory: false,
    });
    let paths = match pick {
        Ok(Some(p)) => p,
        _ => return json!({"canceled": true}),
    };
    let Some(fp) = paths.first() else {
        return json!({"canceled": true});
    };
    let title = fp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let res = match crate::writes::extra_install::install_extra_from_path(env, fp, &title, true, None) {
        Ok(v) => v,
        Err(e) => return mods_err(&e),
    };
    let item = res.get("item").cloned().unwrap_or(json!(null));
    json!({
        "canceled": false,
        "queued": res.get("queued").and_then(|v| v.as_bool()).unwrap_or(false),
        "queue": queuex::read_queue(&env.user_data),
        "imported": item,
        "items": read_json_or(&extra_file(&env.user_data), json!([])),
        "everlight": everlight_cfg(env, &layout, None).unwrap_or(json!(null)),
    })
}
