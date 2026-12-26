//! Write-channel dispatch: routes P1 write channels into silvernia_core::writes.
use crate::ipc::IpcState;
use serde_json::{json, Value};
use silvernia_core::readers::Ctx;
use silvernia_core::writes::{backup, engine, keys, likes, queue, shots, wsopen};

fn ctx_of(state: &IpcState) -> Ctx {
    Ctx {
        user_data: state.user_data.clone(),
        game: silvernia_core::game::resolve(&state.user_data),
    }
}

struct UreqLikes;

impl likes::LikeFetch for UreqLikes {
    fn request(&self, method: &str, url: &str, body: Option<&str>) -> Result<Value, String> {
        let ct = "application/json";
        let result = match (method, body) {
            ("POST", Some(b)) => ureq::post(url).header("content-type", ct).send(b),
            ("DELETE", Some(_b)) => ureq::delete(url).header("content-type", ct).call(),
            ("POST", None) => ureq::post(url).header("content-type", ct).send(""),
            ("DELETE", None) => ureq::delete(url).header("content-type", ct).call(),
            _ => ureq::get(url).header("content-type", ct).call(),
        };
        match result {
            Ok(r) => r.into_body().read_json::<Value>().map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn env_for<'a>(ctx: &Ctx, host: &'a dyn silvernia_core::host::Host) -> engine::WriteEnv<'a> {
    engine::WriteEnv::new(ctx, host)
}


// ---------- gfx install/module orchestration wiring ----------

fn gfx_paths(ctx: &Ctx) -> silvernia_core::writes::gfx::orch::GfxPaths {
    let paths = silvernia_core::writes::gfx::orch::GfxPaths::for_user_data(&ctx.user_data);
    paths.migrate_legacy_modules(&ctx.user_data);
    paths
}

fn install_ctx<'a>(
    env: &engine::WriteEnv,
    paths: &'a silvernia_core::writes::gfx::orch::GfxPaths,
    host: &'a dyn silvernia_core::host::Host,
) -> Option<silvernia_core::writes::gfx::install::InstallCtx<'a>> {
    let game = env.game.as_ref()?;
    Some(silvernia_core::writes::gfx::install::InstallCtx {
        paths,
        host,
        bin_dir: game.bin_dir.clone(),
        game_root: game.root.to_string_lossy().to_string(),
        launcher_exe: game.launcher.clone().map(|p| p.to_string_lossy().to_string()),
        game_running: env.game_running(),
        lang: silvernia_core::writes::gfx::orch::MsConfig::load(&silvernia_core::writes::gfx::orch::GfxPaths::for_user_data(&env.user_data).data_dir)
            .data
            .get("lang")
            .and_then(|v| v.as_str())
            .unwrap_or("en")
            .to_string(),
    })
}

fn pr_value<T>(r: Result<T, silvernia_core::writes::gfx::dlss5::P>, ctx: &Ctx) -> Value {
    match r {
        Ok(_) => silvernia_core::status::toolbox_status(ctx, true),
        Err(e) => e.envelope(),
    }
}

fn no_game_err() -> silvernia_core::writes::gfx::dlss5::P {
    silvernia_core::writes::gfx::dlss5::P::new("state", "未选择游戏。", "Chưa chọn game.")
}

fn gfx_dispatch(env: &engine::WriteEnv, ctx: &Ctx, host: &dyn silvernia_core::host::Host, channel: &str, a0: &Value) -> Option<Value> {
    use silvernia_core::writes::gfx::{install, orch};
    let paths = gfx_paths(ctx);
    let app_version = env!("CARGO_PKG_VERSION");
    let mk_mctx = |game_running: bool| orch::ModOpsCtx {
        paths: &paths,
        host,
        app_version,
        game_bin_dir: env.game.as_ref().map(|g| g.bin_dir.clone()),
        game_running,
    };
    let v = match channel {
        "sp:toolbox:install" => {
            let ic = install_ctx(env, &paths, host)?;
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            pr_value(install::with_lock(&ic, || install::install_locked(&ic, &ev, app_version)), ctx)
        }
        "sp:toolbox:recover" => {
            let ic = install_ctx(env, &paths, host)?;
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            pr_value(install::with_lock(&ic, || install::recover_locked(&ic, &ev).map(|_| Value::Null)), ctx)
        }
        "sp:toolbox:restore" => {
            let ic = install_ctx(env, &paths, host)?;
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let opts = install::RestoreOpts {
                deep_clean: a0.get("deepClean").and_then(|v| v.as_bool()).unwrap_or(false),
                remove_runtime: a0.get("removeRuntime").and_then(|v| v.as_bool()).unwrap_or(false),
                perfect: a0.get("perfect").and_then(|v| v.as_bool()).unwrap_or(false),
            };
            match install::with_lock(&ic, || install::restore_locked(&ic, &ev, &opts)) {
                Ok(cleaned) => serde_json::json!({"status": silvernia_core::status::toolbox_status(ctx, true), "cleaned": cleaned}),
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:restore-signature" => {
            let ic = install_ctx(env, &paths, host)?;
            let mut progress = |v: Value| crate::events::emit("sp:toolbox:on-progress", v);
            let mut log = |v: Value| crate::events::emit("sp:toolbox:on-log", v);
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let _ = (&mut progress, &mut log);
            pr_value(install::with_lock(&ic, || install::restore_signature_locked(&ic, &ev)), ctx)
        }
        "sp:toolbox:select-gpu-pack" => {
            let tier = a0.as_str().unwrap_or("").to_string();
            let mctx = mk_mctx(env.game_running());
            let ic = install_ctx(env, &paths, host);
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let r = orch::select_gpu_pack_with(&mctx, &tier, &ev, |ev2| {
                let Some(ic) = ic.as_ref() else {
                    return Err(no_game_err());
                };
                install::with_lock(ic, || install::install_locked(ic, ev2, app_version))
            });
            pr_value(r, ctx)
        }
        "sp:toolbox:download-module" => {
            let id = a0.as_str().unwrap_or("");
            let mctx = mk_mctx(env.game_running());
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let r = orch::download_module(&mctx, id, &ev).map(|_| Value::Null);
            pr_value(r, ctx)
        }
        "sp:toolbox:import-module" => {
            let path = a0.as_str().unwrap_or("");
            if path.is_empty() {
                return Some(json!({"ok":false,"error":{"code":"validation","message":{"zh":"invalid string","en":"invalid string"}}}));
            }
            let mctx = mk_mctx(env.game_running());
            let ic = install_ctx(env, &paths, host);
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let r = orch::import_module_file_with(&mctx, std::path::Path::new(path), &ev, |ev2| {
                let Some(ic) = ic.as_ref() else {
                    return Err(no_game_err());
                };
                install::with_lock(ic, || install::install_locked(ic, ev2, app_version))
            });
            pr_value(r.map(|_| Value::Null), ctx)
        }
        "sp:toolbox:browse-module" => {
            let picked = host.pick(&silvernia_core::host::PickOptions {
                title: "选择画质包（.sppack）".into(),
                filters: vec![("Silver Palace pack".into(), vec!["sppack".into()])],
                default_path: None,
                multi: false,
                directory: false,
            });
            match picked {
                Ok(Some(picked_paths)) => {
                    let Some(first) = picked_paths.first() else { return Some(Value::Null) };
                    let mctx = mk_mctx(env.game_running());
                    let ic = install_ctx(env, &paths, host);
                    let ev = orch::Events {
                        progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                        log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
                    };
                    let r = orch::import_module_file_with(&mctx, first, &ev, |ev2| {
                        let Some(ic) = ic.as_ref() else {
                            return Err(no_game_err());
                        };
                        install::with_lock(ic, || install::install_locked(ic, ev2, app_version))
                    });
                    pr_value(r.map(|_| Value::Null), ctx)
                }
                _ => Value::Null,
            }
        }
        "sp:toolbox:remove-module" => {
            let id = a0.as_str().unwrap_or("");
            let mctx = mk_mctx(env.game_running());
            let ev = orch::Events {
                progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
            };
            let r = orch::remove_module(&mctx, id, &ev);
            pr_value(r, ctx)
        }
        "sp:toolbox:vi-enable" | "sp:toolbox:vi-disable" => {
            use silvernia_core::writes::vichan as vc;
            let enable = channel.ends_with("vi-enable");
            let root = match vc::ms_require_game(ctx.game.as_ref().map(|g| g.root.as_path())) {
                Ok(r) => r,
                Err(e) => return Some(e.envelope()),
            };
            let Some(res) = silvernia_core::status::resources_dir() else {
                return Some(silvernia_core::writes::gfx::dlss5::P::new("missing-payload", "未找到内置 Rust 核心助手（sp-helper.exe）。", "Không tìm thấy công cụ lõi Rust (sp-helper.exe) đi kèm.").envelope());
            };
            let r = if enable { vc::vi_enable(&res, &root) } else { vc::vi_disable(&res, &root) };
            match r {
                Ok(t) => {
                    if enable {
                        filter_events().log(&format!("越南语汉化：{}", t), &format!("Việt hóa game: {}", t));
                    } else {
                        filter_events().log(&format!("已关闭越南语汉化：{}", t), &format!("Đã tắt Việt hóa game: {}", t));
                    }
                    silvernia_core::status::toolbox_status(ctx, true)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:vi-setup" => {
            use silvernia_core::writes::vichan as vc;
            let Some(res) = silvernia_core::status::resources_dir() else {
                return Some(silvernia_core::writes::gfx::dlss5::P::new("missing-payload", "未找到内置 Rust 核心助手（sp-helper.exe）。", "Không tìm thấy công cụ lõi Rust (sp-helper.exe) đi kèm.").envelope());
            };
            match vc::vi_setup(&res) {
                Ok(t) => {
                    filter_events().log(&format!("已启动 SilverPalaceTools 越南语安装程序：{}", t), &format!("Đã tải và mở bộ cài SilverPalaceTools Việt hóa: {}", t));
                    silvernia_core::status::toolbox_status(ctx, true)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:vi-open-app" => {
            use silvernia_core::writes::vichan as vc;
            let Some(res) = silvernia_core::status::resources_dir() else {
                return Some(silvernia_core::writes::gfx::dlss5::P::new("missing-payload", "未找到内置 Rust 核心助手（sp-helper.exe）。", "Không tìm thấy công cụ lõi Rust (sp-helper.exe) đi kèm.").envelope());
            };
            match vc::vi_open_app(&res) {
                Ok(t) => {
                    filter_events().log(&format!("已打开 SilverPalaceTools：{}", t), "Đã mở ứng dụng SilverPalaceTools Việt hóa.");
                    json!({"ok": true})
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:vi-config-set" => {
            use silvernia_core::writes::vichan as vc;
            let root = match vc::ms_require_game(ctx.game.as_ref().map(|g| g.root.as_path())) {
                Ok(r) => r,
                Err(e) => return Some(e.envelope()),
            };
            let Some(res) = silvernia_core::status::resources_dir() else {
                return Some(silvernia_core::writes::gfx::dlss5::P::new("missing-payload", "未找到内置 Rust 核心助手（sp-helper.exe）。", "Không tìm thấy công cụ lõi Rust (sp-helper.exe) đi kèm.").envelope());
            };
            let obj = if a0.is_object() { a0.clone() } else { json!({}) };
            match vc::vi_config_set(&res, &root, &obj) {
                Ok(msg) => {
                    filter_events().log(&msg, &msg);
                    let cfg = vc::vi_config_get(&res, Some(&root)).unwrap_or(Value::Null);
                    let mut out = silvernia_core::status::toolbox_status(ctx, true);
                    // electron shape: {ok:!0, message, status, config} — status nested, not top-level
                    out = json!({"ok": true, "message": msg, "status": out, "config": cfg});
                    out
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:cancel" => orch::cancel_module_download(),
        "sp:toolbox:open-module-netdisk" => {
            let id = a0.as_str().unwrap_or("");
            let link = orch::netdisk_link_for(None, id);
            let _ = host.open_url(&link);
            json!({"ok": true})
        }
        _ => return None,
    };
    Some(v)
}


// `_wsFlushQueue` completion log (main_full): emitted when anything was applied
// or failed, inside flush — hence before the apply-restart line when both fire.
fn emit_queue_flush_log(summary: &serde_json::Value) {
    let applied = summary.get("applied").and_then(|v| v.as_u64()).unwrap_or(0);
    let failed = summary.get("failed").and_then(|v| v.as_u64()).unwrap_or(0);
    if applied == 0 && failed == 0 {
        return;
    }
    let reason = summary.get("reason").and_then(|v| v.as_str()).unwrap_or("");
    let vi_err = if failed > 0 { format!(", lỗi {}", failed) } else { String::new() };
    filter_events().log_fmt(
        format!("已自动应用排队 Mod 变更：成功 {}，失败 {}", applied, failed),
        format!("Đã tự động áp dụng hàng đợi mod ({}): thành công {}{}.", reason, applied, vi_err),
    );
}

fn filter_events() -> silvernia_core::writes::gfx::orch::Events {
    silvernia_core::writes::gfx::orch::Events {
        progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
        log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
    }
}

/// zod issue JSON, 2-space pretty — the exact text electron surfaces when a
/// facade zod parse fails (code "io", zh == en == the issues array dump).
fn zod_issues_error(issues: Vec<Value>) -> Value {
    let txt = serde_json::to_string_pretty(&Value::Array(issues)).unwrap_or_default();
    json!({"ok":false,"error":{"code":"io","message":{"zh":txt,"en":txt}}})
}

fn zed_too_small(min: u64) -> Value {
    json!({"origin":"string","code":"too_small","minimum":min,"inclusive":true,"path":[],"message":format!("Too small: expected string to have >={} characters", min)})
}

fn zed_too_big(max: u64) -> Value {
    json!({"origin":"string","code":"too_big","maximum":max,"inclusive":true,"path":[],"message":format!("Too big: expected string to have <={} characters", max)})
}

fn zed_regex(pattern: &str) -> Value {
    json!({"origin":"string","code":"invalid_format","format":"regex","pattern":pattern,"path":[],"message":format!("Invalid string: must match pattern {}", pattern)})
}

fn filter_dispatch(env: &engine::WriteEnv, ctx: &Ctx, host: &dyn silvernia_core::host::Host, channel: &str, args: &[Value]) -> Option<Value> {
    use silvernia_core::writes::gfx::filterops as fo;
    let paths = gfx_paths(ctx);
    let fctx = fo::FilterOpsCtx {
        paths: &paths,
        host,
        game_bin_dir: env.game.as_ref().map(|g| g.bin_dir.clone()),
        game_running: env.game_running(),
    };
    let ev = filter_events();
    let a0 = args.first().cloned().unwrap_or(Value::Null);
    let invalid = || json!({"ok":false,"error":{"code":"validation","message":{"zh":"invalid string","en":"invalid string"}}});
    // channels whose facade returns the post-op filters status
    let with_status = |r: silvernia_core::writes::gfx::dlss5::PR<Value>| -> Value {
        match r {
            Ok(_) => silvernia_core::filters::filters_status(ctx),
            Err(e) => e.envelope(),
        }
    };
    let v = match channel {
        "sp:filters:sync" => with_status(fo::sync(&fctx, &ev)),
        "sp:filters:apply" => {
            let Some(preset) = a0.as_str() else { return Some(invalid()) };
            let lower = preset.to_lowercase();
            let body = if lower.starts_with("user/") { &preset[5..] } else { preset };
            let regex_ok = !body.is_empty()
                && !body.contains('/')
                && !body.contains('\\')
                && !body.chars().any(|c| ":*?\"<>|".contains(c))
                && body.len() > 4
                && body.to_lowercase().ends_with(".ini");
            let mut issues = Vec::new();
            if preset.len() < 5 {
                issues.push(zed_too_small(5));
            }
            if preset.len() > 300 {
                issues.push(zed_too_big(300));
            }
            if !regex_ok {
                issues.push(zed_regex("/^(?:User\\/)?[^/\\\\:*?\"<>|]+\\.ini$/i"));
            }
            if !issues.is_empty() {
                return Some(zod_issues_error(issues));
            }
            with_status(fo::apply(&fctx, &ev, preset))
        }
        "sp:filters:import-pack" => {
            let Some(path) = a0.as_str() else { return Some(invalid()) };
            if path.is_empty() {
                return Some(invalid());
            }
            with_status(fo::import_pack(&fctx, &ev, path))
        }
        "sp:filters:browse-pack" => with_status(fo::browse_pack(&fctx, &ev)),
        "sp:filters:remove-pack" => with_status(fo::remove_pack(&fctx, &ev)),
        "sp:filters:import-presets" => {
            let Some(arr) = a0.as_array() else { return Some(invalid()) };
            if arr.is_empty() || arr.len() > 64 {
                return Some(invalid());
            }
            let inputs: Vec<String> = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
            if inputs.len() != arr.len() || inputs.iter().any(|x| x.is_empty() || x.len() > 1024) {
                return Some(invalid());
            }
            match fo::import_presets(&fctx, &ev, &inputs) {
                Ok(report) => json!({"report": report, "status": silvernia_core::filters::filters_status(ctx)}),
                Err(e) => e.envelope(),
            }
        }
        "sp:filters:browse-presets" => {
            let picked = host.pick(&silvernia_core::host::PickOptions {
                title: "选择 ReShade 预设（.ini）或带预设和着色器的压缩包".into(),
                filters: vec![("预设或压缩包".into(), vec!["ini".into(), "zip".into(), "7z".into(), "rar".into()])],
                default_path: None,
                multi: true,
                directory: false,
            });
            match picked {
                Ok(Some(paths)) if !paths.is_empty() => {
                    let inputs: Vec<String> = paths.iter().map(|p| p.to_string_lossy().to_string()).collect();
                    match fo::import_presets(&fctx, &ev, &inputs) {
                        Ok(report) => json!({"report": report, "status": silvernia_core::filters::filters_status(ctx)}),
                        Err(e) => e.envelope(),
                    }
                }
                _ => Value::Null,
            }
        }
        "sp:filters:remove-user-preset" => {
            let Some(name) = a0.as_str() else { return Some(invalid()) };
            if name.is_empty() {
                return Some(invalid());
            }
            with_status(fo::remove_user_preset(&fctx, &ev, name))
        }
        "sp:filters:set-cover" => {
            let Some(preset) = a0.as_str() else { return Some(invalid()) };
            if preset.is_empty() {
                return Some(invalid());
            }
            let data = args.get(1).map(|v| if v.is_null() { None } else { v.as_str() }).flatten();
            with_status(fo::set_cover(&fctx, preset, data))
        }
        "sp:filters:open-folder" => {
            let which = a0.as_str().unwrap_or("");
            if which != "presets" && which != "user" {
                return Some(invalid());
            }
            match fo::open_folder(&fctx, which) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:filters:open-netdisk" => match fo::open_netdisk(&fctx) {
            Ok(v) => v,
            Err(e) => e.envelope(),
        },
        _ => return None,
    };
    Some(v)
}

fn preset_dispatch(env: &engine::WriteEnv, ctx: &Ctx, host: &dyn silvernia_core::host::Host, channel: &str, args: &[Value]) -> Option<Value> {
    use silvernia_core::writes::gfx::filterops as fo;
    use silvernia_core::writes::gfx::presetops as po;
    let paths = gfx_paths(ctx);
    let fctx = fo::FilterOpsCtx {
        paths: &paths,
        host,
        game_bin_dir: env.game.as_ref().map(|g| g.bin_dir.clone()),
        game_running: env.game_running(),
    };
    let ev = filter_events();
    let (engine, max_mult) = silvernia_core::status::current_profile(ctx);
    let documents = silvernia_core::presets::documents_dir().unwrap_or_default();
    let user_dir = documents.join("SilverPalaceToolbox").join("Presets");
    let shared_dir = silvernia_core::presets::shared_dir().unwrap_or_default();
    let pctx = po::PresetOpsCtx { filters: &fctx, user_dir, shared_dir, engine, max_multiplier: max_mult };
    let a0 = args.first().cloned().unwrap_or(Value::Null);
    let invalid = || json!({"ok":false,"error":{"code":"validation","message":{"zh":"invalid string","en":"invalid string"}}});
    let v = match channel {
        "sp:presets:save-current" => match po::save_current(&pctx, &ev, &a0) {
            Ok(v) => v,
            Err(e) => e.envelope(),
        },
        "sp:presets:apply" => {
            let Some(id) = a0.as_str() else { return Some(invalid()) };
            match po::apply(&pctx, &ev, id) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:presets:export" => {
            let Some(id) = a0.as_str() else { return Some(invalid()) };
            let Some(dest) = args.get(1).and_then(|x| x.as_str()) else { return Some(invalid()) };
            match po::export_to(&pctx, &ev, id, dest) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:presets:import" => {
            let inputs: Vec<String> = if let Some(arr) = a0.as_array() {
                arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()
            } else if let Some(s) = a0.as_str() {
                vec![s.to_string()]
            } else {
                return Some(invalid());
            };
            match po::import_files(&pctx, &ev, &inputs) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:presets:remove" => {
            let Some(id) = a0.as_str() else { return Some(invalid()) };
            match po::remove(&pctx, &ev, id) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:presets:sync-to-shared" => {
            let Some(id) = a0.as_str() else { return Some(invalid()) };
            match po::sync_to_shared(&pctx, &ev, id) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        "sp:presets:adopt-shared" => {
            let Some(id) = a0.as_str() else { return Some(invalid()) };
            match po::adopt_shared(&pctx, &ev, id) {
                Ok(v) => v,
                Err(e) => e.envelope(),
            }
        }
        _ => return None,
    };
    Some(v)
}


/// Returns Some(response) when the channel is a write channel we implement.
pub fn try_write(state: &IpcState, channel: &str, args: &[Value]) -> Option<Value> {
    let ctx = ctx_of(state);
    let host = silvernia_core::host::select_host();
    let host = host.as_ref();
    let a0 = args.first().cloned().unwrap_or(Value::Null);
    let env = env_for(&ctx, host);
    if matches!(
        channel,
        "sp:filters:sync"
            | "sp:filters:apply"
            | "sp:filters:import-pack"
            | "sp:filters:browse-pack"
            | "sp:filters:remove-pack"
            | "sp:filters:import-presets"
            | "sp:filters:browse-presets"
            | "sp:filters:remove-user-preset"
            | "sp:filters:set-cover"
            | "sp:filters:open-folder"
            | "sp:filters:open-netdisk"
    ) {
        return filter_dispatch(&env, &ctx, host, channel, args);
    }
    if matches!(
        channel,
        "sp:presets:save-current"
            | "sp:presets:apply"
            | "sp:presets:export"
            | "sp:presets:import"
            | "sp:presets:remove"
            | "sp:presets:sync-to-shared"
            | "sp:presets:adopt-shared"
    ) {
        return preset_dispatch(&env, &ctx, host, channel, args);
    }
    if matches!(
        channel,
        "sp:toolbox:install"
            | "sp:toolbox:recover"
            | "sp:toolbox:restore"
            | "sp:toolbox:restore-signature"
            | "sp:toolbox:select-gpu-pack"
            | "sp:toolbox:download-module"
            | "sp:toolbox:import-module"
            | "sp:toolbox:browse-module"
            | "sp:toolbox:remove-module"
            | "sp:toolbox:cancel"
            | "sp:toolbox:open-module-netdisk"
            | "sp:toolbox:vi-enable"
            | "sp:toolbox:vi-disable"
            | "sp:toolbox:vi-setup"
            | "sp:toolbox:vi-open-app"
            | "sp:toolbox:vi-config-set"
    ) {
        return gfx_dispatch(&env, &ctx, host, channel, &a0);
    }
    let v = match channel {
        "silver:mod-meta-set" => engine::mod_meta_set(&env, &a0),
        "silver:mod-rename" => engine::mod_rename(&env, &a0),
        "silver:mod-bulk-action" => engine::mod_bulk_action(&env, &a0),
        "silver:mod-set-priority" => engine::mod_set_priority(&env, &a0),
        "silver:mod-queue-remove" => queue::queue_remove(&ctx, &a0),
        "silver:mod-queue-flush" => {
            let out = engine::mod_queue_flush(&env);
            if out.get("error").is_none() {
                emit_queue_flush_log(&out);
            }
            out
        }
        "silver:mod-queue-apply-restart" => {
            let out = engine::mod_queue_apply_restart(&env, &a0);
            if out.get("error").is_none() {
                // flush log first (it fires inside the flush), then the restart line.
                emit_queue_flush_log(&out);
                let applied = out.get("applied").and_then(|v| v.as_u64()).unwrap_or(0);
                let relaunched = out.get("relaunched").and_then(|v| v.as_bool()).unwrap_or(false);
                let fast = out.get("fastLaunch").and_then(|v| v.as_bool()).unwrap_or(false);
                let launch_err = out.get("launchErr").and_then(|v| v.as_str()).unwrap_or("");
                let zh_hint = if launch_err.is_empty() { String::new() } else { format!("，启动提示：{}", launch_err) };
                let vi_mid = if relaunched {
                    if fast { " và khởi động lại siêu nhanh (Rust FastLaunch)".to_string() } else { " và mở lại Silver Palace".to_string() }
                } else if !launch_err.is_empty() {
                    format!(" (chưa mở lại được game: {})", launch_err)
                } else {
                    String::new()
                };
                filter_events().log_fmt(
                    format!("已执行一键应用并重启游戏：应用 {} 项{}", applied, zh_hint),
                    format!("Đã áp dụng {} thay đổi mod{}.", applied, vi_mid),
                );
            }
            out
        }
        "silver:workshop-toggle" => engine::workshop_toggle(&env, &a0),
        "silver:workshop-install" => {
            let out = silvernia_core::writes::wsinstall::workshop_install(&env, &a0);
            // Electron's workshop install path logs a blank separator line
            // (observed verbatim: {zh:"",en:""} on success and failure alike).
            filter_events().log("", "");
            out
        }
        "silver:workshop-auto-download" => silvernia_core::writes::wsinstall::auto_download(&env, &a0),
        "silver:workshop-uninstall" => engine::workshop_uninstall(&env, &a0),
        "silver:workshop-open" => wsopen::workshop_open(&ctx, args, host),
        "silver:workshop-dismiss" => wsopen::workshop_dismiss(&ctx, &a0),
        "silver:workshop-nexus-key" => keys::workshop_nexus_key(&ctx, &a0),
        "silver:extra-mods-toggle" => engine::extra_mods_toggle(&env, &a0),
        "silver:extra-mods-import" => engine::extra_mods_import(&env),
        "sp:toolbox:mod-preview" => silvernia_core::writes::toolbox_small::mod_preview(&env, &a0),
        "sp:toolbox:mod-shortcut" => silvernia_core::writes::toolbox_small::mod_shortcut(&env, &a0),
        "sp:toolbox:pick-mod-library" => silvernia_core::writes::toolbox_small::pick_mod_library(&env),
        "sp:toolbox:relaunch-admin" => json!(silvernia_core::writes::toolbox_small::relaunch_admin(host, "silver")),
        "sp:toolbox:pick-mod-sources" => silvernia_core::writes::toolbox_small::pick_mod_sources(&env, &a0),
        "sp:toolbox:select-game" => {
            let input = a0.as_str().unwrap_or("");
            let cand = silvernia_core::writes::gfx::game_sel::qr(input, "manual");
            let out = silvernia_core::writes::gfx::game_sel::select_game(&env, input);
            // Electron's useGame logs the game-location line and the launcher
            // resolution line before returning status (main_full useGame).
            if out.get("error").is_none() {
                if let Some(c) = &cand {
                    let layout = silvernia_core::writes::gfx::game_sel::ua(&c.root);
                    let exe = layout.exe.to_string_lossy().to_string();
                    filter_events().log_fmt(
                        format!("游戏位置（{}）：{}", c.label_zh, exe),
                        format!("Thư mục game ({}): {}", c.label_en, exe),
                    );
                    let game_now = silvernia_core::game::resolve(&env.user_data);
                    let launcher = game_now.as_ref().and_then(|g| g.launcher.clone());
                    match launcher {
                        Some(lp) => {
                            let lps = lp.to_string_lossy().to_string();
                            filter_events().log_fmt(
                                format!("官方启动器：{}", lps),
                                format!("Trình khởi chạy chính thức: {}", lps),
                            );
                        }
                        None => filter_events().log(
                            "未找到匹配的官方启动器，请在首页选择启动器。",
                            "Chọn trình khởi chạy chính thức tương ứng ở trang chính.",
                        ),
                    }
                }
            }
            out
        }
        "sp:toolbox:browse-game" => silvernia_core::writes::gfx::game_sel::browse_game(&env),
        "sp:toolbox:browse-launcher" => silvernia_core::writes::gfx::game_sel::browse_launcher(&env),
        "sp:toolbox:save-settings" => {
            let out = silvernia_core::writes::gfx::settings::save_settings(&env, &a0);
            // Electron logs the completion line before returning status; the port
            // returns the status object on success and an error envelope otherwise.
            if out.get("error").is_none() {
                filter_events().log("DLSS5 设置已写入 ReShade.ini。", "Đã lưu thiết lập DLSS5 vào ReShade.ini.");
            }
            out
        }
        "sp:toolbox:set-ray-tracing" => {
            let on = a0.as_bool().unwrap_or(false);
            let out = silvernia_core::writes::gfx::toggles::set_ray_tracing(&env, on);
            if out.get("error").is_none() {
                if on {
                    filter_events().log("已开启游戏内光线追踪（Ray Tracing）。", "Đã bật Ray Tracing trong cấu hình game.");
                } else {
                    filter_events().log("已关闭游戏内光线追踪（推荐 8 GB 显存关闭以获得更高基础帧率）。", "Đã tắt Ray Tracing trong cấu hình game (khuyến nghị trên GPU 8 GB để tăng FPS nền).");
                }
            }
            out
        }
        "sp:toolbox:set-fast-boot" => {
            let on = a0.as_bool().unwrap_or(false);
            let out = silvernia_core::writes::gfx::toggles::set_fast_boot(&env, on);
            if out.get("error").is_none() {
                if on {
                    filter_events().log("Đã bật tăng tốc nạp game UE5 (FastBoot: async loading thread + background PSO cache).", "Đã bật tăng tốc nạp game UE5 (FastBoot: AsyncLoadingThread + PSO StartupMode=3 + tăng tốc streaming).");
                } else {
                    filter_events().log("Đã tắt tăng tốc nạp UE5 (khôi phục Engine.ini mặc định).", "Đã tắt tăng tốc nạp UE5 (gỡ các khóa FastBoot khỏi Engine.ini).");
                }
            }
            out
        }
        "sp:toolbox:set-low-latency" => {
            let on = a0.as_bool().unwrap_or(false);
            let out = silvernia_core::writes::gfx::toggles::set_low_latency(&env, on);
            if out.get("error").is_none() {
                if on {
                    filter_events().log("已开启低延迟优化（Reflex On+Boost、DXGI Waitable MaxFrameLatency=1、VRR Headroom、UE5 低延迟 CVar、DLSS5 NR 1 Pass 0.50×）。", "Đã bật chế độ Giảm độ trễ tối đa (Reflex On+Boost, DXGI Waitable MaxFrameLatency=1, VRR Headroom, UE5 low-latency CVars & DLSS5 NR 1 pass 0.50×).");
                } else {
                    filter_events().log("已恢复默认延迟/同步设置。", "Đã tắt chế độ giảm độ trễ tùy chỉnh và khôi phục mặc định.");
                }
            }
            out
        }
        "sp:toolbox:consolidate-ingame" => {
            let out = silvernia_core::writes::gfx::toggles::consolidate_in_game(&env);
            if out.get("error").is_none() {
                filter_events().log("Đã khôi phục 2 giao diện gốc đẹp (Home = DLSS5 NR, Alt+Home = MFG 6×) và dọn sạch addon thừa.", "Đã khôi phục 2 giao diện gốc đẹp & hoạt động live (Home = DLSS5 NR, Alt+Home = MFG 6×), giữ 1 thanh FPS và dọn sạch Silvernia Hub cũ, FGStats & addon thừa.");
            }
            out
        }
        "silver:extra-mods-delete" => engine::extra_mods_delete(&env, &a0),
        "silver:screenshots-delete" => {
            let name = a0.as_str().or_else(|| a0.get("name").and_then(|v| v.as_str())).unwrap_or("");
            shots::screenshots_delete(&ctx, name, host)
        }
        "silver:screenshots-open-dir" => {
            let name = a0.as_str().or_else(|| a0.get("name").and_then(|v| v.as_str())).map(String::from);
            shots::screenshots_open_dir(&ctx, name.as_deref(), host)
        }
        "silver:screenshot-set-cover" | "silver:screenshots-set-cover" => {
            let mod_name = a0.get("modName").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let scan_ctx = Ctx { user_data: ctx.user_data.clone(), game: ctx.game.clone() };
            let items = silvernia_core::mods_scan::scan_library(&scan_ctx);
            let dir = items.iter().find(|i| i.name.to_lowercase() == mod_name).map(|i| i.dir.clone());
            shots::screenshot_set_cover(&ctx, &a0, dir)
        }
        "silver:backup-create" => {
            let enabled: Vec<String> = silvernia_core::mods_scan::scan_library(&ctx)
                .iter()
                .filter(|i| i.enabled)
                .map(|i| i.name.clone())
                .collect();
            backup::backup_create(&ctx, &a0, enabled)
        }
        "silver:backup-delete" => backup::backup_delete(&ctx, &a0),
        "silver:backup-open-dir" => {
            let root = backup::backup_root(&ctx);
            let _ = std::fs::create_dir_all(&root);
            let _ = host.open_target(&silvernia_core::host::OpenTarget {
                kind: silvernia_core::host::OpenTargetKind::OpenFolder,
                path: root.clone(),
            });
            json!({"ok": true, "dir": root.to_string_lossy()})
        }
        "silver:launch-args-set" => silvernia_core::writes::gfx::shell_small::launch_args_set(&env, a0.as_str().unwrap_or("")),
        "silver:fps-osd-set" => silvernia_core::writes::gfx::shell_small::fps_osd_set(&env, &a0),
        "silver:gemini-key-set" => silvernia_core::writes::gfx::shell_small::gemini_key_set(&env, &a0),
        "silver:app-update-prefs-set" => silvernia_core::writes::gfx::shell_small::app_update_prefs_set(&env, &a0),
        "silver:gh-star-repo" => {
            let put_star = |token: &str| -> Option<u16> {
                let url = format!("https://api.github.com/user/starred/{}", silvernia_core::writes::gfx::shell_small::GH_STAR_REPO);
                let resp = ureq::put(&url)
                    .header("authorization", &format!("Bearer {}", token))
                    .header("accept", "application/vnd.github+json")
                    .header("user-agent", "SilverniaLauncher/2.0.0")
                    .send_empty();
                match resp {
                    Ok(r) => Some(r.status().as_u16()),
                    Err(ureq::Error::StatusCode(code)) => Some(code),
                    Err(_) => None,
                }
            };
            silvernia_core::writes::gfx::shell_small::gh_star_repo(&env, host, &put_star)
        }
                "sp:toolbox:set-freecam-dither" => {
            let enabled = a0.as_bool().unwrap_or(false);
            let Some(game) = env.game.as_ref() else {
                return silvernia_core::writes::gfx::dlss5::P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.").envelope().into();
            };
            let paths = gfx_paths(&ctx);
            let memo = silvernia_core::writes::gfx::game_sel::memo_get(&env.user_data, &game.root);
            let saved = memo.get("freeCamIni").and_then(|x| x.as_str()).map(|s| s.to_string());
            let ev = filter_events();
            match silvernia_core::writes::gfx::freecam::cm(&game.root, &paths.resources_dir, enabled, saved.as_deref(), &game.bin_dir) {
                Ok(out) => {
                    if !enabled {
                        if let Some(si) = out.get("savedIni").and_then(|x| x.as_str()) {
                            let mut patch = serde_json::Map::new();
                            patch.insert("freeCamIni".into(), json!(si));
                            silvernia_core::writes::gfx::game_sel::set_memo(&env.user_data, &game.root, &patch);
                        }
                    }
                    if enabled {
                        ev.log("已开启虚化自由视角，可在功能 Mod 中查看按键。", "Đã bật FreeCam & Chống mờ. Xem phím tắt chi tiết trong mục Mod chức năng.");
                    } else {
                        ev.log("已关闭虚化自由视角。", "Đã tắt FreeCam và Anti-Dither.");
                    }
                    silvernia_core::status::toolbox_status(&ctx, true)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:save-freecam-config" => {
            let Some(game) = env.game.as_ref() else {
                return silvernia_core::writes::gfx::dlss5::P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.").envelope().into();
            };
            let memo = silvernia_core::writes::gfx::game_sel::memo_get(&env.user_data, &game.root);
            let saved = memo.get("freeCamIni").and_then(|x| x.as_str()).map(|s| s.to_string());
            let ev = filter_events();
            match silvernia_core::writes::gfx::freecam::pm(&game.bin_dir, &a0, saved.as_deref()) {
                Ok(out) => {
                    if let Some(si) = out.get("savedIni").and_then(|x| x.as_str()) {
                        let mut patch = serde_json::Map::new();
                        patch.insert("freeCamIni".into(), json!(si));
                        silvernia_core::writes::gfx::game_sel::set_memo(&env.user_data, &game.root, &patch);
                    }
                    let installed = out.get("config").and_then(|c| c.get("installed")).and_then(|x| x.as_bool()).unwrap_or(false);
                    if installed {
                        ev.log("已保存虚化自由视角设置，游戏运行中约 0.2 秒内生效。", "Đã lưu thiết lập FreeCam và Anti-Dither. Trò chơi sẽ áp dụng sau khoảng 0,2 giây.");
                    } else {
                        ev.log("已保存虚化自由视角设置，开启后生效。", "Đã lưu thiết lập FreeCam và Anti-Dither. Các thay đổi sẽ có hiệu lực khi bạn bật tính năng này.");
                    }
                    out.get("config").cloned().unwrap_or(out)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:install-mfg6x" => {
            let Some(game) = env.game.as_ref() else {
                return silvernia_core::writes::gfx::dlss5::P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.").envelope().into();
            };
            let paths = gfx_paths(&ctx);
            use silvernia_core::writes::gfx::mfg6x;
            let payload = paths.resources_dir.join("mfg6x");
            if !payload.is_dir() {
                return silvernia_core::writes::gfx::dlss5::P::new("missing-payload", "未找到内置 MFG 6× 组件包（resources\\silver\\mfg6x）。", "Không tìm thấy gói MFG 6× trong resources\\silver\\mfg6x.").envelope().into();
            }
            if env.game_running() {
                return silvernia_core::writes::gfx::dlss5::P::new("running", "请先关闭《白银之城》游戏后再安装 MFG 6×。", "Hãy đóng game Silver Palace trước khi cài MFG 6×.").envelope().into();
            }
            if silvernia_core::writes::gfx::install::status_of(&game.bin_dir) != "installed" {
                let Some(ic) = install_ctx(&env, &paths, host) else {
                    return silvernia_core::writes::gfx::dlss5::P::new("state", "未选择游戏。", "Chưa chọn game.").envelope().into();
                };
                let ev2 = silvernia_core::writes::gfx::orch::Events {
                    progress: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-progress", v)),
                    log: std::sync::Arc::new(|v: Value| crate::events::emit("sp:toolbox:on-log", v)),
                };
                if let Err(e) = silvernia_core::writes::gfx::install::with_lock(&ic, || {
                    silvernia_core::writes::gfx::install::install_locked(&ic, &ev2, env!("CARGO_PKG_VERSION"))
                }) {
                    return e.envelope().into();
                }
            }
            let mc = mfg6x::MfgCtx {
                game_root: &game.root,
                bin_dir: &game.bin_dir,
                resources_dir: &paths.resources_dir,
                game_running: env.game_running(),
            };
            match mfg6x::install_files(&mc) {
                Ok(()) => {
                    let ev = filter_events();
                    ev.log(
                        "已安装 MFG 6× + DLSS 5 NR 显存解锁与低延迟优化（Streamline 2.14.16 / DLSS 310.9.16），原文件已备份至 _Backups。",
                        "Đã cài MFG 6× + bỏ giới hạn VRAM + tối ưu giảm độ trễ (Streamline 2.14.16 / DLSS 310.9.16). Tệp gốc đã được sao lưu trong _Backups.",
                    );
                    silvernia_core::status::toolbox_status(&ctx, true)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:uninstall-mfg6x" => {
            let Some(game) = env.game.as_ref() else {
                return silvernia_core::writes::gfx::dlss5::P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.").envelope().into();
            };
            if env.game_running() {
                return silvernia_core::writes::gfx::dlss5::P::new("running", "请先关闭《白银之城》游戏后再卸载 MFG 6×。", "Hãy đóng game Silver Palace trước khi gỡ MFG 6×.").envelope().into();
            }
            let paths = gfx_paths(&ctx);
            use silvernia_core::writes::gfx::mfg6x;
            let mc = mfg6x::MfgCtx {
                game_root: &game.root,
                bin_dir: &game.bin_dir,
                resources_dir: &paths.resources_dir,
                game_running: env.game_running(),
            };
            match mfg6x::uninstall(&mc) {
                Ok(()) => {
                    let ev = filter_events();
                    ev.log("已卸载 MFG 6× 并恢复原文件备份。", "Đã gỡ MFG 6× và khôi phục tệp gốc từ bản sao lưu.");
                    silvernia_core::status::toolbox_status(&ctx, true)
                }
                Err(e) => e.envelope(),
            }
        }
        "sp:toolbox:freecam-config" => {
            let Some(game) = env.game.as_ref() else {
                return silvernia_core::writes::gfx::dlss5::P::new("invalid-path", "请先在首页选择《白银之城》游戏位置。", "Hãy chọn thư mục Silver Palace ở trang Chơi trước.").envelope().into();
            };
            let memo = silvernia_core::writes::gfx::game_sel::memo_get(&env.user_data, &game.root);
            let saved = memo.get("freeCamIni").and_then(|x| x.as_str()).map(|s| s.to_string());
            silvernia_core::writes::gfx::freecam::um(&game.bin_dir, saved.as_deref())
        }
"silver:proxy-dll-set" => {
            let mode = a0.get("mode").and_then(|v| v.as_str()).unwrap_or("").to_string();
            silvernia_core::writes::gfx::shell_small::proxy_dll_set(&env, &mode)
        }
        "silver:spf-status" => silvernia_core::writes::spf::spf_status(&env),
        "silver:spf-install" => silvernia_core::writes::spf::spf_install(&env, &a0),
        "silver:spf-toggle" => silvernia_core::writes::spf::spf_toggle(&env, &a0),
        "silver:spf-remove" => silvernia_core::writes::spf::spf_remove(&env),
        "silver:backup-restore" => {
            let items: Vec<(String, bool)> = silvernia_core::mods_scan::scan_library(&ctx)
                .iter()
                .map(|i| (i.name.clone(), i.enabled))
                .collect();
            let running = silvernia_core::game::game_running();
            let env2 = env_for(&ctx, host);
            let layout = env2.layout();
            let toggle = move |name: &str, on: bool| {
                if let Some(l) = layout.as_ref() {
                    if let Ok(ti) = silvernia_core::mods::tiops::TiEnv::new(&l.root, engine::effective_library(&env2, l), env2.tx_run(l)) {
                        let _ = if on { ti.enable(name, None) } else { ti.disable_or_delete(name, false) };
                    }
                }
            };
            let ctx3 = Ctx { user_data: ctx.user_data.clone(), game: ctx.game.clone() };
            let safety = move || {
                silvernia_core::mods_scan::scan_library(&ctx3)
                    .iter()
                    .filter(|i| i.enabled)
                    .map(|i| i.name.clone())
                    .collect()
            };
            backup::backup_restore(&ctx, &a0, running, items, toggle, safety)
        }
        "mods:workshop-toggle-like" | "silver:workshop-toggle-like" => {
            likes::workshop_toggle_like(&ctx, &UreqLikes, &a0)
        }
        _ => {
            if channel == "sp:toolbox:mods" {
                let action = a0.get("action").and_then(|v| v.as_str()).unwrap_or("");
                if !action.is_empty() && action != "list" {
                    return Some(engine::toolbox_mods_write(&env, &a0));
                }
                return None;
            }
            return None;
        }
    };
    Some(v)
}
