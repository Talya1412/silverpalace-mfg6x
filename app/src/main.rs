#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod events;
mod ipc;
mod writes_dispatch;
mod webtabs;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![
            ipc::ipc,
            webtabs::webtab_ensure,
            webtabs::webtab_bounds,
            webtabs::webtab_navigate,
            webtabs::webtab_destroy,
            webtabs::webtab_go,
            webtabs::webtab_eval,
            webtabs::webtab_can_go_back
        ])
        .setup(|app| {
            ipc::init(app.handle());
            // silver mod queue watcher (Electron `_wsEnsureQueueWatcher`): while the
            // queue file is non-empty, poll every 2.5 s; once the game is no longer
            // running flush it with reason "game-exit" and emit the applied summary.
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    use std::sync::atomic::Ordering;
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(2500));
                        if silvernia_core::writes::queue::QUEUE_APPLYING.load(Ordering::SeqCst)
                            || silvernia_core::writes::queue::QUEUE_RESTARTING.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        let user_data = ipc::user_data_dir();
                        let ctx = silvernia_core::readers::Ctx {
                            user_data: user_data.clone(),
                            game: silvernia_core::game::resolve(&user_data),
                        };
                        let q = silvernia_core::writes::queue::read_queue(&ctx);
                        if q.is_empty() {
                            continue;
                        }
                        if silvernia_core::game::game_running() {
                            continue;
                        }
                        silvernia_core::writes::queue::QUEUE_APPLYING.store(true, Ordering::SeqCst);
                        let host = silvernia_core::host::select_host();
                        let env = silvernia_core::writes::engine::WriteEnv::new(&ctx, host.as_ref());
                        let summary = silvernia_core::writes::engine::flush_queue(&env, "game-exit");
                        let applied = summary.get("applied").and_then(|v| v.as_u64()).unwrap_or(0);
                        let failed = summary.get("failed").and_then(|v| v.as_u64()).unwrap_or(0);
                        if applied > 0 || failed > 0 {
                            use tauri::Emitter;
                            // `_wsFlushQueue` completion log — same line the manual
                            // flush path emits (reason game-exit here).
                            let reason = summary.get("reason").and_then(|v| v.as_str()).unwrap_or("");
                            let vi_err = if failed > 0 { format!(", lỗi {}", failed) } else { String::new() };
                            let time = silvernia_core::writes::queue::iso_now();
                            let payload = serde_json::json!({"time": time, "text": {
                                "zh": format!("已自动应用排队 Mod 变更：成功 {}，失败 {}", applied, failed),
                                "en": format!("Đã tự động áp dụng hàng đợi mod ({}): thành công {}{}.", reason, applied, vi_err),
                            }});
                            let _ = handle.emit("sp:toolbox:on-log", &payload);
                            let _ = handle.emit("silver:mod-queue-applied", &summary);
                        }
                        silvernia_core::writes::queue::QUEUE_APPLYING.store(false, Ordering::SeqCst);
                    }
                });
            }
            app.manage(webtabs::WebTabs(std::sync::Mutex::new(std::collections::HashMap::new())));
            webtabs::setup_close_cleanup(app);
            let (work_w, work_h, work_x, work_y, scale) = app
                .primary_monitor()
                .ok()
                .flatten()
                .map(|m| {
                    let wa = m.work_area();
                    (
                        wa.size.width as f64,
                        wa.size.height as f64,
                        wa.position.x as f64,
                        wa.position.y as f64,
                        m.scale_factor(),
                    )
                })
                .unwrap_or((1920.0, 1040.0, 0.0, 0.0, 1.0));
            let scale = if scale > 0.0 { scale } else { 1.0 };
            let logical_work_w = work_w / scale;
            let logical_work_h = work_h / scale;
            let width = 1360.0f64.min(logical_work_w - 32.0).max(1080.0);
            let height = 840.0f64.min(logical_work_h - 32.0).max(680.0);
            let pos_x = (work_x / scale) + (logical_work_w - width) / 2.0;
            let pos_y = (work_y / scale) + (logical_work_h - height) / 2.0;
            let mut builder = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("Silvernia Launcher")
                .inner_size(width, height)
                .min_inner_size(1080.0, 680.0)
                .position(pos_x.max(0.0), pos_y.max(0.0))
                .decorations(false)
                .visible(false)
                .background_color(tauri::utils::config::Color(20, 16, 13, 255));
            builder = builder.on_page_load(|window, payload| {
                if payload.event() == tauri::webview::PageLoadEvent::Finished {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            });
            let win = builder.build()?;
            let fallback = win.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(6));
                if !fallback.is_visible().unwrap_or(true) {
                    let _ = fallback.show();
                    let _ = fallback.set_focus();
                }
            });
            let win_ev = win.clone();
            let last_maxed = std::sync::Arc::new(std::sync::Mutex::new(Option::<bool>::None));
            let lm = last_maxed.clone();
            win.on_window_event(move |ev| {
                if let tauri::WindowEvent::Resized(_) = ev {
                    let w = &win_ev;
                    let maxed = w.is_maximized().unwrap_or(false);
                    let mut guard = lm.lock().unwrap();
                    if *guard != Some(maxed) {
                        *guard = Some(maxed);
                        drop(guard);
                        for ch in ["sp:toolbox:on-window-state", "toolbox:on-window-state"] {
                            let _ = tauri::Emitter::emit(w, "ipc-event", serde_json::json!({
                                "channel": ch,
                                "payload": {"maximized": maxed}
                            }));
                        }
                    }
                }
            });
            {
                let win2 = win.clone();
                crate::events::set_emitter(Box::new(move |channel: &str, payload: serde_json::Value| {
                    let _ = tauri::Emitter::emit(&win2, "ipc-event", serde_json::json!({
                        "channel": channel,
                        "payload": payload
                    }));
                }));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
