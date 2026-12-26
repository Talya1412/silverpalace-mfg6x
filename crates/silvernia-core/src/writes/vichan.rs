//! sp:toolbox:vi-enable/disable/setup/open-app/config-set — verbatim port of the
//! Electron MS vi* methods: each delegates to sp-helper (`_runHelper`) and logs
//! the helper stdout with the verbatim zh/vi templates. The helper really runs:
//! vi-enable/disable only copy files inside the game dir when the vimod cache is
//! present; vi-setup/vi-open-app would shell-launch the vi-tools installer/app —
//! the helper itself records instead of launching when SLN_HELPER_RECORD is set
//! (test hook, symmetric on both sides since Electron runs the same binary).

use serde_json::{json, Value};
use std::path::Path;

use super::gfx::dlss5::{P, PR};
use crate::shots::run_helper;

fn helper_err(e: Value) -> P {
    let code: &'static str = match e.get("code").and_then(|v| v.as_str()).unwrap_or("helper-error") {
        "missing-payload" => "missing-payload",
        other => Box::leak(other.to_string().into_boxed_str()),
    };
    let zh = e.pointer("/message/zh").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let en = e.pointer("/message/en").and_then(|v| v.as_str()).unwrap_or("").to_string();
    P::new(code, zh, en)
}

/// MS.requireGame — the game object or invalid-path.
pub fn ms_require_game(game_root: Option<&Path>) -> PR<String> {
    match game_root {
        Some(r) => Ok(r.to_string_lossy().to_string()),
        None => Err(P::new(
            "invalid-path",
            "请先选择《白银之城》的游戏位置。",
            "Hãy chọn thư mục Silver Palace trước.",
        )),
    }
}

pub fn vi_enable(resources: &Path, game_root: &str) -> PR<String> {
    run_helper(resources, &["vi-enable", "--game-dir", game_root]).map_err(helper_err)
}

pub fn vi_disable(resources: &Path, game_root: &str) -> PR<String> {
    run_helper(resources, &["vi-disable", "--game-dir", game_root]).map_err(helper_err)
}

pub fn vi_setup(resources: &Path) -> PR<String> {
    run_helper(resources, &["vi-setup"]).map_err(helper_err)
}

pub fn vi_open_app(resources: &Path) -> PR<String> {
    run_helper(resources, &["vi-open-app"]).map_err(helper_err)
}

/// MS.viConfigGet — `vi-config-get` (+ --game-dir when a game is selected), JSON.parse.
pub fn vi_config_get(resources: &Path, game_root: Option<&str>) -> PR<Value> {
    let mut args: Vec<&str> = vec!["vi-config-get"];
    if let Some(g) = game_root {
        args.push("--game-dir");
        args.push(g);
    }
    let out = run_helper(resources, &args).map_err(helper_err)?;
    serde_json::from_str(&out).map_err(|e| P::new("helper-error", &format!("{}", e), &format!("{}", e)))
}

/// MS.viConfigSet — loose object (no zod), exact arg order/defaults.
pub fn vi_config_set_args(o: &Value) -> Vec<String> {
    let b = |k: &str| if o.get(k).and_then(|v| v.as_bool()).unwrap_or(false) { "1" } else { "0" };
    let s = |k: &str, def: &str| {
        o.get(k).and_then(|v| v.as_str().map(|x| x.to_string()).or_else(|| v.as_f64().map(|n| n.to_string()))).unwrap_or_else(|| def.to_string())
    };
    let num = |k: &str, def: i64| -> String {
        o.get(k).and_then(|v| v.as_f64()).map(|n| (n as i64).to_string()).filter(|_| o.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) != 0.0).unwrap_or_else(|| def.to_string())
    };
    vec![
        "vi-config-set".into(),
        "--uid-hide".into(), b("uidHide").into(),
        "--uid-replace".into(), b("uidReplace").into(),
        "--uid-text".into(), s("uidText", ""),
        "--font-kind".into(), s("fontKind", "stock"),
        "--font-id".into(), s("fontId", "be-vietnam-pro"),
        "--font-path".into(), s("fontPath", ""),
        "--font-size".into(), num("fontSizePct", 100),
    ]
}

pub fn vi_config_set(resources: &Path, game_root: &str, o: &Value) -> PR<String> {
    let mut args = vi_config_set_args(o);
    // exact electron order: vi-config-set --game-dir <root> --uid-hide ...
    let mut full: Vec<String> = vec!["vi-config-set".into(), "--game-dir".into(), game_root.to_string()];
    full.extend(args.drain(1..));
    let refs: Vec<&str> = full.iter().map(|x| x.as_str()).collect();
    run_helper(resources, &refs).map_err(helper_err)
}

pub fn log_text(zh: String, en: String) -> Value {
    json!({"zh": zh, "en": en})
}
