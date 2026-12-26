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

/// Returns Some(response) when the channel is a write channel we implement.
pub fn try_write(state: &IpcState, channel: &str, args: &[Value]) -> Option<Value> {
    let ctx = ctx_of(state);
    let host = silvernia_core::host::select_host();
    let host = host.as_ref();
    let a0 = args.first().cloned().unwrap_or(Value::Null);
    let env = env_for(&ctx, host);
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
    ) {
        return gfx_dispatch(&env, &ctx, host, channel, &a0);
    }
    let v = match channel {
        "silver:mod-meta-set" => engine::mod_meta_set(&env, &a0),
        "silver:mod-rename" => engine::mod_rename(&env, &a0),
        "silver:mod-bulk-action" => engine::mod_bulk_action(&env, &a0),
        "silver:mod-set-priority" => engine::mod_set_priority(&env, &a0),
        "silver:mod-queue-remove" => queue::queue_remove(&ctx, &a0),
        "silver:mod-queue-flush" => engine::mod_queue_flush(&env),
        "silver:mod-queue-apply-restart" => engine::mod_queue_apply_restart(&env, &a0),
        "silver:workshop-toggle" => engine::workshop_toggle(&env, &a0),
        "silver:workshop-install" => silvernia_core::writes::wsinstall::workshop_install(&env, &a0),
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
        "sp:toolbox:pick-mod-sources" => silvernia_core::writes::toolbox_small::pick_mod_sources(&env, &a0),
        "sp:toolbox:select-game" => {
            let input = a0.as_str().unwrap_or("");
            silvernia_core::writes::gfx::game_sel::select_game(&env, input)
        }
        "sp:toolbox:browse-game" => silvernia_core::writes::gfx::game_sel::browse_game(&env),
        "sp:toolbox:browse-launcher" => silvernia_core::writes::gfx::game_sel::browse_launcher(&env),
        "sp:toolbox:save-settings" => silvernia_core::writes::gfx::settings::save_settings(&env, &a0),
        "sp:toolbox:set-ray-tracing" => silvernia_core::writes::gfx::toggles::set_ray_tracing(&env, a0.as_bool().unwrap_or(false)),
        "sp:toolbox:set-fast-boot" => silvernia_core::writes::gfx::toggles::set_fast_boot(&env, a0.as_bool().unwrap_or(false)),
        "sp:toolbox:set-low-latency" => silvernia_core::writes::gfx::toggles::set_low_latency(&env, a0.as_bool().unwrap_or(false)),
        "sp:toolbox:consolidate-ingame" => silvernia_core::writes::gfx::toggles::consolidate_in_game(&env),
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
