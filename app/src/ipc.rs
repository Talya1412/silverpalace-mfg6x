use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Runtime};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Read,
    Write,
    System,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Ported,
    Pending,
}

pub struct Channel {
    pub name: &'static str,
    #[allow(dead_code)]
    pub kind: Kind,
    pub status: Status,
}

macro_rules! registry {
    ($($name:expr, $kind:ident, $status:ident);* $(;)?) => {
        pub static REGISTRY: &[Channel] = &[$(Channel { name: $name, kind: Kind::$kind, status: Status::$status }),*];
    };
}

registry!(
    "sp:toolbox:status", Read, Ported;
    "sp:toolbox:detect", Read, Ported;
    "sp:toolbox:access", Read, Ported;
    "sp:toolbox:check-modules", Read, Ported;
    "sp:toolbox:diagnostics", Read, Ported;
    "sp:toolbox:freecam-config", Read, Ported;
    "sp:toolbox:vi-config-get", Read, Ported;
    "sp:toolbox:vi-enable", Write, Ported;
    "sp:toolbox:vi-disable", Write, Ported;
    "sp:toolbox:vi-setup", Write, Ported;
    "sp:toolbox:vi-open-app", Write, Ported;
    "sp:toolbox:vi-config-set", Write, Ported;
    "sp:toolbox:vi-manifest", Read, Ported;
    "sp:toolbox:mods", Read, Ported;
    "sp:toolbox:fast-launch", Write, Pending;
    "sp:toolbox:select-game", Write, Ported;
    "sp:toolbox:browse-game", Write, Ported;
    "sp:toolbox:browse-launcher", Write, Ported;
    "sp:toolbox:save-settings", Write, Ported;
    "sp:toolbox:set-frame-source", Write, Pending;
    "sp:toolbox:set-reshade-proxy", Write, Pending;
    "sp:toolbox:set-freecam-dither", Write, Pending;
    "sp:toolbox:set-ray-tracing", Write, Ported;
    "sp:toolbox:set-low-latency", Write, Ported;
    "sp:toolbox:set-fast-boot", Write, Ported;
    "sp:toolbox:consolidate-ingame", Write, Ported;
    "sp:toolbox:save-freecam-config", Write, Pending;
    "sp:toolbox:install", Write, Ported;
    "sp:toolbox:recover", Write, Ported;
    "sp:toolbox:restore", Write, Ported;
    "sp:toolbox:restore-signature", Write, Ported;
    "sp:toolbox:install-mfg6x", Write, Pending;
    "sp:toolbox:uninstall-mfg6x", Write, Pending;
    "sp:toolbox:select-gpu-pack", Write, Ported;
    "sp:toolbox:download-module", Write, Ported;
    "sp:toolbox:import-module", Write, Ported;
    "sp:toolbox:browse-module", Write, Ported;
    "sp:toolbox:remove-module", Write, Ported;
    "sp:toolbox:cancel", Write, Ported;
    "sp:toolbox:open-module-netdisk", Write, Ported;
    "sp:toolbox:export-feedback", Write, Pending;
    "sp:toolbox:relaunch-admin", Write, Pending;
    "sp:filters:status", Read, Ported;
    "sp:filters:download", Write, Pending;
    "sp:filters:import-pack", Write, Ported;
    "sp:filters:browse-pack", Write, Ported;
    "sp:filters:remove-pack", Write, Ported;
    "sp:filters:sync", Write, Ported;
    "sp:filters:apply", Write, Ported;
    "sp:filters:import-presets", Write, Ported;
    "sp:filters:browse-presets", Write, Ported;
    "sp:filters:remove-user-preset", Write, Ported;
    "sp:filters:set-cover", Write, Ported;
    "sp:filters:open-folder", Write, Ported;
    "sp:filters:open-netdisk", Write, Ported;

    "sp:filters:check", Read, Ported;
    "sp:filters:previews", Read, Ported;
    "sp:filters:latest-screenshot", Read, Ported;
    "sp:presets:status", Read, Ported;
    "sp:presets:save-current", Write, Ported;
    "sp:presets:apply", Write, Ported;
    "sp:presets:export", Write, Ported;
    "sp:presets:import", Write, Ported;
    "sp:presets:remove", Write, Ported;
    "sp:presets:sync-to-shared", Write, Ported;
    "sp:presets:adopt-shared", Write, Ported;
    "silver:workshop", Read, Ported;
    "silver:workshop-detail", Read, Ported;
    "silver:workshop-comments", Read, Ported;
    "silver:workshop-installed", Read, Ported;
    "silver:workshop-auto-download", Read, Ported;
    "silver:workshop-has-nexus-key", Read, Ported;
    "silver:extra-mods-list", Read, Ported;
    "silver:everlight-config", Read, Ported;
    "silver:mod-queue-get", Read, Ported;
    "silver:mod-conflicts", Read, Ported;
    "silver:mod-meta-get", Read, Ported;
    "silver:backup-list", Read, Ported;
    "silver:screenshots-list", Read, Ported;
    "silver:screenshot-thumb", Read, Ported;
    "silver:proxy-dll-status", Read, Ported;
    "silver:launch-args-get", Read, Ported;
    "silver:fps-osd-get", Read, Ported;
    "silver:auto-repair-scan", Read, Ported;
    "silver:auto-repair-log", Read, Ported;
    "silver:security-status", Read, Ported;
    "silver:app-update-check", Read, Ported;
    "silver:app-update-prefs-get", Read, Ported;
    "silver:gh-star-status", Read, Ported;
    "silver:agent-bridge-status", Read, Ported;
    "silver:translate-text", Read, Ported;
    "silver:gemini-key-get", Read, Ported;
    "silver:event-log", Read, Ported;
    "silver:smart-detect-game", Read, Ported;
    "mods:workshop-cached", Read, Ported;
    "mods:workshop-liked", Read, Ported;
    "mods:workshop-updates", Read, Ported;
    "mods:status", Read, Pending;
    "mods:summary", Read, Pending;
    "mods:lua-status", Read, Pending;
    "filters:check", Read, Ported;
    "filters:status", Read, Pending;
    "toolbox:status", Read, Ported;
    "toolbox:detect", Read, Pending;
    "toolbox:check-modules", Read, Ported;
    "toolbox:diagnostics", Read, Ported;
    "workshop:account", Read, Ported;
    "workshop:center", Read, Pending;
    "sp:toolbox:mod-overlay", Read, Ported;
    "sp:toolbox:get-lang", System, Ported;
    "sp:toolbox:set-lang", Write, Ported;
    "toolbox:get-lang", System, Ported;
    "toolbox:set-lang", Write, Ported;
    "sp:toolbox:window", System, Ported;
    "toolbox:window", System, Ported;
    "silver:clipboard-write", System, Ported;
    "sp:toolbox:open-link", System, Ported;
    "toolbox:open-link", System, Ported;
    "sp:toolbox:open-path", System, Ported;
    "toolbox:open-path", System, Ported;
    "sp:toolbox:open-web-url", System, Ported;
    "silver:open-external", System, Ported;
    "silver:launch-args-set", Write, Ported;
    "silver:fps-osd-set", Write, Ported;
    "silver:proxy-dll-set", Write, Ported;
);

fn unsupported() -> Value {
    json!({"ok":false,"error":{"code":"unsupported","message":{"zh":"Rust 版尚未支持此功能。","en":"Bản Rust chưa hỗ trợ chức năng này."}}})
}

pub struct IpcState {
    pub lang: Mutex<String>,
    pub user_data: std::path::PathBuf,
}

pub fn user_data_dir() -> std::path::PathBuf {
    #[cfg(any(debug_assertions, feature = "testing"))]
    if let Ok(p) = std::env::var("AZUR_USERDATA") {
        if !p.is_empty() {
            return normalize_path(p);
        }
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(base).join("SilverPalaceToolbox")
}

#[cfg(target_os = "windows")]
#[allow(dead_code)] // only used in debug/testing builds (AZUR_USERDATA override)
fn normalize_path(p: String) -> std::path::PathBuf {
    std::path::PathBuf::from(p.replace('/', "\\"))
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
fn normalize_path(p: String) -> std::path::PathBuf {
    std::path::PathBuf::from(p)
}

impl IpcState {
    pub fn new() -> Self {
        let user_data = user_data_dir();
        let lang = std::fs::read_to_string(user_data.join("config.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("lang").and_then(|l| l.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| "en".into());
        IpcState { lang: Mutex::new(lang), user_data }
    }

    fn set_lang(&self, lang: &str) -> Result<(), String> {
        if !matches!(lang, "en" | "vi" | "zh") {
            return Err(format!("invalid lang: {}", lang));
        }
        let cfg = self.user_data.join("config.json");
        let mut v = match std::fs::read_to_string(&cfg) {
            Ok(s) => match serde_json::from_str::<Value>(&s) {
                Ok(v) => v,
                // corrupt json: recover from the rolling backup instead of
                // writing a stripped config over it (Electron's recovery).
                Err(_) => std::fs::read_to_string(cfg.with_file_name("config.lastgood.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .unwrap_or_else(|| json!({"schemaVersion": 1, "gameExe": "", "lang": "", "games": {}})),
            },
            Err(_) => json!({"schemaVersion": 1, "gameExe": "", "lang": "", "games": {}}),
        };
        v["lang"] = json!(lang);
        atomic_write_json(&cfg, &v).map_err(|e| e.to_string())?;
        if v.get("gameExe").and_then(|g| g.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false) {
            if let Some(dir) = cfg.parent() {
                let _ = atomic_write_json(&dir.join("config.lastgood.json"), &v);
            }
        }
        if let Ok(mut l) = self.lang.lock() {
            *l = lang.to_string();
        }
        Ok(())
    }
}

pub fn init(app: &AppHandle) {
    app.manage(IpcState::new());
    let user_data = user_data_dir();
    let game = silvernia_core::game::resolve(&user_data);
    {
        let toolbox_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_path_buf())).unwrap_or_default();
        let ctx_e = silvernia_core::readers::Ctx { user_data: user_data.clone(), game: game.clone() };
        silvernia_core::readers::write_startup_events(&ctx_e, &toolbox_dir, !cfg!(debug_assertions));
    }
    // Electron startup: `G.installBundled(resourcesDir/filters/<sppack>, false)`
    // — install the bundled filter pack when newer than the installed one.
    {
        let paths = silvernia_core::writes::gfx::orch::GfxPaths::for_user_data(&user_data);
        let bundled = paths.resources_dir.join("filters").join("reshade-filters-1.0.4.sppack");
        silvernia_core::writes::gfx::filters::install_bundled(&bundled, &paths.modules_dir);
    }
    let ctx = silvernia_core::readers::Ctx { user_data, game };
    silvernia_core::agentbridge::start(ctx);
}

fn is_raw_channel(channel: &str) -> bool {
    channel.ends_with(":get-lang") || channel.ends_with(":set-lang") || channel.ends_with(":window")
}

/// Electron qS semantics: a handler return value is wrapped {ok:true,value};
/// a thrown error becomes the outer {ok:false,error}. The writes engine
/// produces error envelopes in final thrown-shape ({ok:false,error}), while
/// every other value is a success payload that needs the wrap. Success
/// payloads never carry a top-level "error" key, so the shape is unambiguous.
fn qs_wrap(v: Value) -> Value {
    let is_err = v.get("ok").and_then(|x| x.as_bool()) == Some(false) && v.get("error").is_some();
    if is_err {
        v
    } else if v.is_null() {
        // qS parity: a handler returning undefined serialises as {ok:true} —
        // JSON drops undefined object values. Rust handlers use null for that.
        json!({"ok": true})
    } else {
        json!({"ok": true, "value": v})
    }
}

pub fn dispatch<R: Runtime>(app: &AppHandle<R>, channel: &str, args: Vec<Value>) -> Value {
    let known = REGISTRY.iter().find(|c| c.name == channel);
    match channel {
        "sp:toolbox:get-lang" | "toolbox:get-lang" => {
            let state = app.state::<IpcState>();
            let lang = state.lang.lock().map(|l| l.clone()).unwrap_or_else(|_| "en".into());
            return json!(lang);
        }
        "sp:toolbox:set-lang" | "toolbox:set-lang" => {
            let lang = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            let state = app.state::<IpcState>();
            return match state.set_lang(&lang) {
                Ok(()) => json!({}),
                Err(e) => json!({"ok":false,"error":{"code":"invalid-input","message":{"zh":e.clone(),"en":e}}}),
            };
        }
        "sp:toolbox:window" | "toolbox:window" => {
            let action = args.first().and_then(|v| v.as_str()).unwrap_or("");
            if let Some(w) = app.get_webview_window("main") {
                match action {
                    "minimize" => {
                        let _ = w.minimize();
                    }
                    "maximize" => {
                        let _ = if w.is_maximized().unwrap_or(false) { w.unmaximize() } else { w.maximize() };
                    }
                    "close" => {
                        let _ = w.close();
                    }
                    _ => {}
                }
            }
            return Value::Null;
        }
        "silver:clipboard-write" => {
            let text = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            return match silvernia_core::clip::write_clipboard(&text) {
                true => json!({"ok":true,"value":true}),
                false => json!({"ok":false,"error":{"code":"clipboard","message":{"zh":"剪贴板写入失败。","en":"Không ghi được clipboard."}}}),
            };
        }
        "sp:toolbox:open-path" | "toolbox:open-path" => {
            let target = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            let state = app.state::<IpcState>();
            return open_path_target(&state, &target);
        }
        "sp:toolbox:open-link" | "toolbox:open-link" => {
            let key = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            return open_link_key(&key);
        }
        "sp:toolbox:open-web-url" => {
            let url = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            return open_web_url(&url);
        }
        "silver:open-external" => {
            let raw = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            if raw.len() > 2000 {
                return invalid_input(&raw[..40]);
            }
            let parsed = match url::Url::parse(&raw) {
                Ok(u) => u,
                Err(_) => return invalid_input(&raw),
            };
            if parsed.scheme() != "https" && parsed.scheme() != "http" {
                return invalid_input(&raw);
            }
            return match shell_open_url(&raw) {
                Ok(()) => json!({"ok":true,"value":{"ok":true}}),
                Err(e) => io_fail(e),
            };
        }
        _ => {}
    }
    {
        let state = app.state::<IpcState>();
        if let Some(v) = crate::writes_dispatch::try_write(&state, channel, &args) {
            return qs_wrap(v);
        }
        if let Some(v) = try_core(&state, channel, &args) {
            return v;
        }
    }
    if known.is_none() {
        return unsupported();
    }
    let ch = known.unwrap();
    if ch.status == Status::Pending {
        if is_raw_channel(channel) {
            return Value::Null;
        }
        return unsupported();
    }
    unsupported()
}

fn atomic_write_json(path: &std::path::Path, v: &Value) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default())?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn shell_open_path(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn shell_show_item(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.to_string_lossy()))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn shell_open_url(url: &str) -> Result<(), String> {
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn io_fail(detail: String) -> Value {
    json!({"ok":false,"error":{"code":"io","message":{"zh":format!("无法打开：{}", detail),"en":format!("Không mở được: {}", detail)}}})
}

fn invalid_input(detail: &str) -> Value {
    json!({"ok":false,"error":{"code":"invalid-input","message":{"zh":format!("参数无效：{}", detail),"en":format!("Tham số không hợp lệ: {}", detail)}}})
}

fn open_path_target(state: &IpcState, target: &str) -> Value {
    match target {
        "data" => {
            let dir = state.user_data.clone();
            let _ = std::fs::create_dir_all(&dir);
            match shell_open_path(&dir) {
                Ok(()) => json!({"ok":true,"value":true}),
                Err(e) => io_fail(e),
            }
        }
        "game" => {
            let ctx = core_ctx(state);
            match ctx.game.as_ref() {
                Some(g) => match shell_open_path(&g.root) {
                    Ok(()) => json!({"ok":true,"value":true}),
                    Err(e) => io_fail(e),
                },
                None => io_fail("no game configured".into()),
            }
        }
        "log" => {
            let ctx = core_ctx(state);
            match ctx.game.as_ref() {
                Some(g) => {
                    let bin = g.bin_dir.clone();
                    let log = bin.join("ReShade.log");
                    let r = if log.exists() { shell_show_item(&log) } else { shell_open_path(&bin) };
                    match r {
                        Ok(()) => json!({"ok":true,"value":true}),
                        Err(e) => io_fail(e),
                    }
                }
                None => io_fail("no game configured".into()),
            }
        }
        other => invalid_input(other),
    }
}

fn open_link_key(key: &str) -> Value {
    let url = match key {
        "github" => "https://github.com/Talya1412/silvernia-launcher",
        "site" => "https://modulus.top",
        "workshop" => "https://gamebanana.com/games/24145",
        "mfg6x" => "https://github.com/Talya1412/silvernia-launcher",
        "viethoa" => "https://silverpalacetools.com/vi/viet-hoa",
        "sptools" => "https://silverpalacetools.com/vi",
        "wikivn" => "https://silverpalacewikivietnam.com/",
        "upstream" => "https://github.com/modulus-dot/silverpalace-toolbox",
        other => return invalid_input(other),
    };
    match shell_open_url(url) {
        Ok(()) => json!({"ok":true,"value":true}),
        Err(e) => io_fail(e),
    }
}

fn open_web_url(url: &str) -> Value {
    let parsed = match url::Url::parse(url) {
        Ok(u) => u,
        Err(_) => return invalid_input(url),
    };
    let h = parsed.host_str().unwrap_or("").to_lowercase();
    let allowed = parsed.scheme() == "https"
        && (h == "silverpalacetools.com"
            || h.ends_with(".silverpalacetools.com")
            || h == "silverpalacewikivietnam.com"
            || h.ends_with(".silverpalacewikivietnam.com"));
    if !allowed {
        return invalid_input(url);
    }
    match shell_open_url(url) {
        Ok(()) => json!({"ok":true,"value":true}),
        Err(e) => io_fail(e),
    }
}




fn core_ctx(state: &IpcState) -> silvernia_core::readers::Ctx {
    silvernia_core::readers::Ctx {
        user_data: state.user_data.clone(),
        game: silvernia_core::game::resolve(&state.user_data),
    }
}

fn envelope(value: Value) -> Value {
    json!({"ok": true, "value": value})
}

fn try_core(state: &IpcState, channel: &str, _args: &[Value]) -> Option<Value> {
    use silvernia_core::readers as r;
    let ctx = core_ctx(state);
    let inner = match channel {
        "silver:screenshots-list" => r::screenshots_list(&ctx),
        "silver:launch-args-get" => r::launch_args_get(&ctx),
        "silver:fps-osd-get" => r::fps_osd_get(&ctx),
        "silver:proxy-dll-status" => r::proxy_dll_status(&ctx),
        "silver:backup-list" => r::backup_list(&ctx),
        "silver:security-status" => return Some(envelope(r::security_status(&ctx))),
        "silver:gemini-key-get" => r::gemini_key_get(&ctx),
        "silver:app-update-prefs-get" => return Some(envelope(r::app_update_prefs_get(&ctx))),
        "silver:event-log" => return Some(envelope(r::event_log(&ctx))),
        "sp:toolbox:access" => return Some(envelope(r::access(&ctx))),
        "silver:mod-queue-get" => return Some(envelope(r::mod_queue_get(&ctx))),
        "silver:workshop-has-nexus-key" => return Some(envelope(r::workshop_has_nexus_key(&ctx))),
        "silver:workshop" => return Some(envelope(silvernia_core::workshop::workshop(&ctx, _args.first().and_then(|v| v.as_str()).unwrap_or("cached")))),
        "silver:workshop-installed" => return Some(envelope(silvernia_core::workshop::workshop_installed(&ctx))),
        "silver:everlight-config" => return Some(envelope(silvernia_core::workshop::everlight_config(&ctx))),
        "silver:extra-mods-list" => return Some(envelope(silvernia_core::workshop::extra_mods_list(&ctx))),
        "mods:workshop-cached" => return Some(envelope(silvernia_core::workshop::mods_workshop_cached(&ctx))),
        "mods:workshop-liked" => return Some(envelope(silvernia_core::workshop::mods_workshop_liked(&ctx))),
        "mods:workshop-updates" => return Some(envelope(silvernia_core::workshop::mods_workshop_updates(&ctx))),
        "workshop:account" => return Some(envelope(Value::Null)),
        "sp:toolbox:mods" => return Some(envelope(silvernia_core::mods_scan::mods_action_list(&ctx))),
        "silver:mod-meta-get" => return Some(envelope(silvernia_core::mods_scan::mod_meta_get(&ctx))),
        "silver:mod-conflicts" => return Some(envelope(silvernia_core::mods_scan::mod_conflicts(&ctx))),
        "sp:toolbox:freecam-config" => return Some(envelope(r::freecam_config(&ctx))),
        "silver:agent-bridge-status" => return Some(envelope(silvernia_core::agentbridge::status(&ctx))),
        "sp:toolbox:mod-overlay" => return Some(envelope(r::mod_overlay(_args))),
        "sp:toolbox:status" => return Some(envelope(silvernia_core::status::toolbox_status(&ctx, true))),
        "sp:toolbox:diagnostics" | "toolbox:diagnostics" => return Some(envelope(silvernia_core::diagnostics::toolbox_diagnostics(&ctx))),
        "silver:translate-text" => return Some(envelope(silvernia_core::translate::translate_text(&ctx, _args))),
        "sp:presets:status" => return Some(envelope(silvernia_core::presets::presets_status(&ctx))),
        "sp:toolbox:check-modules" => return Some(envelope(silvernia_core::catalog::check_modules_sp(&ctx, silvernia_core::status::APP_VERSION))),
        "toolbox:check-modules" => return Some(envelope(silvernia_core::catalog::check_modules_azur(&ctx, silvernia_core::status::APP_VERSION))),
        "sp:filters:check" => return Some(envelope(silvernia_core::catalog::filters_check(&ctx, silvernia_core::status::APP_VERSION, true))),
        "sp:filters:status" => return Some(envelope(silvernia_core::filters::filters_status(&ctx))),
        "silver:auto-repair-scan" => return Some(envelope(silvernia_core::repair::auto_repair_scan(&ctx))),
        "silver:auto-repair-log" => return Some(envelope(silvernia_core::repair::auto_repair_log(&ctx))),
        "sp:filters:previews" => return Some(envelope(silvernia_core::filters::filters_previews(&ctx))),
        "filters:check" => return Some(envelope(silvernia_core::catalog::filters_check(&ctx, silvernia_core::status::APP_VERSION, false))),
        "silver:workshop-auto-download" => {
            let a0 = _args.first().cloned().unwrap_or_else(|| serde_json::json!({}));
            let v = silvernia_core::workshop::workshop_auto_download(&ctx, &a0);
            if v.get("error").is_some() {
                return Some(v);
            }
            return Some(envelope(v));
        }

        "silver:workshop-detail" => {
            let a0 = _args.first().cloned().unwrap_or_else(|| serde_json::json!({}));
            let mod_id = a0.get("modId").and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|x| x as u64))).unwrap_or(0);
            let force = a0.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            return Some(match silvernia_core::detail::workshop_detail(&ctx, mod_id, force) {
                Ok(v) => envelope(v),
                Err(e) => serde_json::json!({"ok": false, "error": {"code": "workshop-detail", "message": {"zh": e.clone(), "en": e}}}),
            });
        }
        "silver:workshop-comments" => {
            let a0 = _args.first().cloned().unwrap_or_else(|| serde_json::json!({}));
            let mod_id = a0.get("modId").and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|x| x as u64))).unwrap_or(0);
            let page = a0.get("page").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 500);
            let origin = a0.get("origin").and_then(|v| v.as_bool()).unwrap_or(false);
            return Some(match silvernia_core::detail::workshop_comments(&ctx, mod_id, page, origin) {
                Ok(v) => envelope(v),
                Err(e) => serde_json::json!({"ok": false, "error": {"code": "workshop-comments", "message": {"zh": e.clone(), "en": e}}}),
            });
        }
        "silver:gh-star-status" => return Some(envelope(silvernia_core::misc::gh_star_status(&ctx))),
        "silver:app-update-check" => return Some(match silvernia_core::update::app_update_check(&ctx) {
            Ok(v) => envelope(v),
            Err(e) => serde_json::json!({"ok": false, "error": {"code": "update-check", "message": {"zh": e.clone(), "en": e}}}),
        }),

        "sp:toolbox:vi-config-get" => {
            let game = ctx.game.as_ref().map(|g| g.root.clone());
            return Some(envelope(silvernia_core::vietnam::read_vi_config(game.as_deref())));
        }
        "silver:smart-detect-game" => return Some(envelope(silvernia_core::smartdetect::smart_detect(&ctx.user_data))),
        "sp:toolbox:detect" => {
            let mut rem: Vec<String> = vec![];
            let cfg = silvernia_core::config::Config::load(&ctx.user_data);
            if let Some(exe) = cfg.game_exe() {
                rem.push(exe);
            }
            if let Some(g) = ctx.game.as_ref() {
                rem.push(g.exe.to_string_lossy().to_string());
            }
            return Some(envelope(silvernia_core::smartdetect::toolbox_detect(&ctx.user_data, &rem)));
        }
        "sp:filters:latest-screenshot" => return Some(envelope(silvernia_core::shots::latest_screenshot(&ctx))),
        "silver:screenshot-thumb" => {
            let name = _args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            return Some(envelope(silvernia_core::shots::screenshot_thumb(&ctx, &name)));
        }
        "sp:toolbox:vi-manifest" | "toolbox:vi-manifest" => {
            return Some(match silvernia_core::status::resources_dir() {
                Some(res) => match silvernia_core::shots::vi_manifest(&res) {
                    Ok(v) => envelope(v),
                    Err(e) => serde_json::json!({"ok": false, "error": e}),
                },
                None => serde_json::json!({"ok": false, "error": {"code": "missing-payload", "message": {"zh": "未找到内置 Rust 核心助手（sp-helper.exe）。", "en": "Không tìm thấy công cụ lõi Rust (sp-helper.exe) đi kèm."}}}),
            });
        }
        "toolbox:status" => return Some(envelope(silvernia_core::status::classic_status(&ctx))),
        _ => return None,
    };
    Some(envelope(inner))
}

#[tauri::command]
pub async fn ipc(app: AppHandle, channel: String, args: Vec<Value>) -> Value {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || dispatch(&app2, &channel, args))
        .await
        .unwrap_or_else(|_| json!({"ok":false,"error":{"code":"internal","message":{"zh":"内部错误。","en":"Lỗi nội bộ."}}}))
}
