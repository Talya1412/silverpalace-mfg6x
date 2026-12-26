//! Write-channel implementations, translated from the Electron main process.
//! Every mutation of mod files goes through the transactional engine
//! (crate::mods::tx::run_tx); simple JSON state files use the same atomic
//! temp+rename write as Electron's _wsWriteJson.
pub mod queue;
pub mod engine;
pub mod evwire;
pub mod backup;
pub mod shots;
pub mod likes;
pub mod keys;
pub mod wsopen;
pub mod extra_install;
pub mod toolbox_small;
pub mod vichan;
pub mod wsinstall;
pub mod spf;
pub mod gfx;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn read_json(path: &Path, default: Value) -> Value {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).unwrap_or(default),
        Err(_) => default,
    }
}

/// Electron `_wsWriteJson`: mkdir -p, write tmp, rename. Atomic on the same volume.
pub fn write_json(path: &Path, val: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Electron `_wsWriteJson` uses `fp + ".tmp"` exactly
    let tmp = path_with_tmp_suffix(path);
    std::fs::write(&tmp, serde_json::to_string_pretty(val)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn path_with_tmp_suffix(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Electron error shape: thrown Error with a Vietnamese-only message becomes
/// {code:"io",message:{zh,en}} via qS; coded errors carry their own shape.
/// For write channels the thrown errors in the silver region are plain
/// vietnamese strings -> qS wraps them as io/{zh:n,en:n}.
pub fn err_vi(msg: &str) -> Value {
    json!({"ok":false,"error":{"code":"io","message":{"zh":msg,"en":msg}}})
}

pub fn okv(v: Value) -> Value {
    v
}

/// zod-style int positive parse; returns None when invalid (Electron throws
/// ZodError -> io error in qS; close enough for the negative path).
pub fn parse_positive_int(v: &Value) -> Option<i64> {
    v.as_i64().filter(|x| *x > 0)
}

pub fn game_running_check() -> bool {
    crate::game::game_running()
}

/// zod v4 issue JSON exactly as Electron's `g.z` produces it when a positive-int
/// parse fails (`too_small`); qS catch-all then wraps the ZodError message
/// (the pretty-printed issues array) into {code:"io",message:{zh,en}}.
pub fn zod_too_small_positive(field: &str) -> Value {
    let issues = format!(
        "[
  {{
    \"origin\": \"number\",
    \"code\": \"too_small\",
    \"minimum\": 0,
    \"inclusive\": false,
    \"path\": [
      \"{}\"
    ],
    \"message\": \"Too small: expected number to be >0\"
  }}
]",
        field
    );
    err_vi(&issues)
}

/// Electron zod validation errors reject the invoke promise; the shim turns the
/// sentinel back into a rejection with the exact `Error invoking remote method`
/// framing ipcRenderer produces. bare = the arg itself is the number (path []).
pub fn zod_invoke_error(issues_pretty: &str) -> Value {
    json!({"__spInvokeError": issues_pretty})
}

pub fn zod_bare_int_issue(code: &str, limit_key: &str, limit: i64, inclusive: bool, message: &str) -> String {
    format!(
        "[
  {{
    \"origin\": \"number\",
    \"code\": \"{}\",
    \"{}\": {},
    \"inclusive\": {},
    \"path\": [],
    \"message\": \"{}\"
  }}
]",
        code, limit_key, limit, inclusive, message
    )
}

/// serde_json preserve_order `Map::remove` is swap-remove (reorders keys);
/// Electron object deletion keeps insertion order — use shift_remove semantics.
pub fn shift_remove_key(obj: &mut serde_json::Map<String, Value>, key: &str) -> Option<Value> {
    #[allow(unused_mut)]
    {
        // serde_json exposes shift_remove on the Map when preserve_order is on.
        return obj.shift_remove(key);
    }
}
