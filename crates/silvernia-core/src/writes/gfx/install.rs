//! The MS installLocked/restore/recover orchestration — the outer state
//! machine around the wh journal engine. Ported 1:1 from the Electron MS
//! class; on-disk formats are byte-compatible, run_tx is not involved here:
//! wh performs its own per-step atomic writes and its journal is the single
//! authority (documented in docs/rust-v2.md).

use serde_json::json;
use std::path::PathBuf;

use super::dlss5::{Dirs, Wh, P, PR};
use super::modules::ga_module;
use super::orch::{
    game_running_err, oq_scan, ot_restore_signfix, pin_proxy, sb_merge_back, st_scan, validate_store, EnvPackStore, Events, GameLock,
    GfxPaths, MsConfig,
};
use crate::writes::gfx::settings::pt;

pub struct InstallCtx<'a> {
    pub paths: &'a GfxPaths,
    pub host: &'a dyn crate::host::Host,
    pub bin_dir: PathBuf,
    pub game_root: String,
    pub launcher_exe: Option<String>,
    pub game_running: bool,
}

fn env_store(ctx: &InstallCtx, tier: &str) -> PR<EnvPackStore> {
    EnvPackStore::load(ctx.paths.registry(), ctx.paths.runtime_dir.clone(), ctx.paths.streamline_dir.clone(), tier)
}

/// `_ensureQualityPack` — pick the active tier and auto-download the module
/// when it isn't installed.
pub fn ensure_quality_pack(
    ctx: &InstallCtx,
    events: &Events,
    app_version: &str,
    forced_tier: Option<&str>,
) -> PR<String> {
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    let detected = crate::status::gpu_detect().tier;
    let reg = ctx.paths.registry();
    let tier = forced_tier
        .map(|t| t.to_string())
        .or_else(|| super::modules::active_tier(&reg, cfg.gpu_pack().as_deref(), detected.as_deref()).map(|s| s.to_string()))
        .unwrap_or_else(|| "rtx2040".to_string());
    let id = ga_module(&tier);
    if reg.locate(id).is_some() {
        return Ok(tier);
    }
    let mctx = super::orch::ModOpsCtx {
        paths: ctx.paths,
        host: ctx.host,
        app_version,
        game_bin_dir: Some(ctx.bin_dir.clone()),
        game_running: ctx.game_running,
    };
    super::orch::download_module(&mctx, id, events)?;
    Ok(tier)
}

fn state_err() -> P {
    P::new(
        "state",
        "画质增强处于异常状态。请点「恢复」把它还原，然后再试一次。",
        "Tính năng đồ họa đang ở trạng thái bất thường. Hãy bấm Khôi phục rồi thử lại.",
    )
}

struct NullStore;
impl super::dlss5::PackStore for NullStore {
    fn entries(&self, _c: &str) -> Option<Vec<super::dlss5::PackEntry>> {
        None
    }
    fn extract(&self, _c: &str, _n: &str, _d: &std::path::Path) -> PR<()> {
        Err(P::new("missing-payload", "", ""))
    }
}

fn status_of(bin_dir: &std::path::Path) -> &'static str {
    let store = NullStore;
    let wh = Wh { store: &store, profile: pt(None), proxy: "dxgi.dll".into() };
    wh.status(bin_dir)
}

/// `installLocked` — the full install/update flow. Caller holds no lock.
pub fn install_locked(ctx: &InstallCtx, events: &Events, app_version: &str, force_tier: Option<&str>) -> PR<()> {
    let tier = ensure_quality_pack(ctx, events, app_version, force_tier)?;
    let store = env_store(ctx, &tier)?;
    let i = &ctx.bin_dir;
    let status = status_of(i);
    if status == "broken" || status == "uninstalling" {
        return Err(state_err());
    }
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let proxy = cfg.memo_reshade_proxy(i).unwrap_or_else(|| "dxgi.dll".to_string());
    let wh = Wh { store: &store, profile: pt(Some(&tier)), proxy: proxy.clone() };
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: i, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    if status == "interrupted" {
        wh.recover(&dirs, &mut |_| {})?;
        events.log("上次安装被中断，残留的半成品已清理。", "Đã dọn phần cài bị gián đoạn lần trước.");
    }
    let status = status_of(i);
    let result = (|| -> PR<()> {
        if status == "installed" {
            // update path
            let ini = i.join("ReShade.ini");
            let saved = super::dlss5::te(&ini).ok();
            validate_store(&store)?;
            let before = st_scan(i);
            ot_restore_signfix(i, ctx.host)?;
            wh.uninstall(&dirs, &mut |_| {})?;
            for p in st_scan(i) {
                if !before.iter().any(|b| b == &p) {
                    let _ = ctx.host.trash(&p);
                }
            }
            wh.install(&dirs, &mut |d, t| events.progress_install(d, t), &mut |_| {})?;
            if let Some(text) = saved {
                sb_merge_back(&ini, &text)?;
            }
            events.log("画质增强已更新到最新版本。", "Đã cập nhật tính năng đồ họa lên bản mới nhất.");
        } else {
            // fresh install: seed the preexisting memo on first sight
            let memo = cfg.memo(i);
            if memo.get("preexisting").is_none() {
                seed_memo(&mut cfg, i);
                if let Some(exe) = &ctx.launcher_exe {
                    let _ = cfg.memo_patch_pub(i, "launcherExe", json!(exe));
                }
            }
            let saved_dir = ctx.paths.reshade_hash_dir(&ctx.game_root);
            let saved_ini = saved_dir.join("ReShade.ini");
            let saved_text = super::dlss5::te(&saved_ini).ok();
            wh.install(&dirs, &mut |d, t| events.progress_install(d, t), &mut |_| {})?;
            if let Some(text) = saved_text {
                sb_merge_back(&i.join("ReShade.ini"), &text)?;
                let _ = std::fs::remove_file(&saved_ini);
            }
            pin_proxy(&mut cfg, i, &wh, &dirs);
            match cfg.memo_reshade_proxy(i).as_deref() {
                Some(p) if p != "dxgi.dll" => events.log_fmt(
                    format!("已启用画质增强（{} 代理）。如果之前装过 ReShade，原来的滤镜设置已保留。", p),
                    format!("Đã bật tính năng đồ họa (proxy {}). Thiết lập bộ lọc ReShade trước đây vẫn được giữ.", p),
                ),
                _ => events.log("已启用画质增强。", "Đã bật tính năng đồ họa."),
            }
        }
        Ok(())
    })();
    events.progress_reset("install");
    result
}

/// `restore` — full restore to the pre-install state.
pub fn restore_locked(ctx: &InstallCtx, events: &Events) -> PR<()> {
    let i = &ctx.bin_dir;
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let memo = cfg.memo(i);
    let protected: Vec<String> = memo
        .get("preexisting")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let tier = cfg.gpu_pack().unwrap_or_else(|| "rtx2040".to_string());
    let proxy = cfg.memo_reshade_proxy(i).unwrap_or_else(|| "dxgi.dll".to_string());
    let store = env_store(ctx, &tier).unwrap_or_else(|_| EnvPackStore {
        reg: ctx.paths.registry(),
        runtime_dir: ctx.paths.runtime_dir.clone(),
        streamline_dir: ctx.paths.streamline_dir.clone(),
        module: None,
        pack: None,
    });
    let wh = Wh { store: &store, profile: pt(Some(&tier)), proxy };
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: i, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    let status = status_of(i);
    let mut restored = false;
    if status != "none" {
        ot_restore_signfix(i, ctx.host)?;
        if status == "interrupted" {
            wh.recover(&dirs, &mut |_| {})?;
        }
        if status_of(i) != "none" {
            wh.uninstall(&dirs, &mut |_| {})?;
        }
        restored = true;
    }
    let keep: Vec<PathBuf> = Vec::new();
    for p in oq_scan(i, &keep, true, &protected) {
        trash_best_effort(ctx.host, &p);
    }
    let ini = i.join("ReShade.ini");
    if let Ok(text) = super::dlss5::te(&ini) {
        let dir = ctx.paths.reshade_hash_dir(&ctx.game_root);
        let _ = std::fs::create_dir_all(&dir);
        if super::dlss5::ma(&dir.join("ReShade.ini"), &text).is_ok() {
            trash_best_effort(ctx.host, &ini);
        }
    }
    for name in ["ReShadePreset.ini", "ReShade.log"] {
        let p = i.join(name);
        if p.exists() {
            trash_best_effort(ctx.host, &p);
        }
    }
    let _ = cfg.memo_remove_pub(i, "preexisting");
    let _ = cfg.memo_remove_pub(i, "frameSource");
    let _ = cfg.memo_remove_pub(i, "reshadeProxy");
    let _ = cfg.memo_remove_pub(i, "signatureRestored");
    if restored {
        events.log("已恢复到安装前的状态。", "Đã khôi phục về trạng thái trước khi cài.");
    }
    Ok(())
}

fn trash_best_effort(host: &dyn crate::host::Host, p: &std::path::Path) {
    if host.trash(p).is_err() {
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `recover` — public channel flow: journal recover + state report.
pub fn recover_locked(ctx: &InstallCtx, events: &Events) -> PR<serde_json::Value> {
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    let tier = cfg.gpu_pack().unwrap_or_else(|| "rtx2040".to_string());
    let proxy = cfg.memo_reshade_proxy(&ctx.bin_dir).unwrap_or_else(|| "dxgi.dll".to_string());
    let store = env_store(ctx, &tier).unwrap_or_else(|_| EnvPackStore {
        reg: ctx.paths.registry(),
        runtime_dir: ctx.paths.runtime_dir.clone(),
        streamline_dir: ctx.paths.streamline_dir.clone(),
        module: None,
        pack: None,
    });
    let wh = Wh { store: &store, profile: pt(Some(&tier)), proxy };
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: &ctx.bin_dir, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    let did = wh.recover(&dirs, &mut |_| {})?;
    if did {
        events.log("已清理上次中断的安装残留。", "Đã dọn phần cài bị gián đoạn lần trước.");
    }
    Ok(json!({"recovered": did, "state": status_of(&ctx.bin_dir)}))
}

/// `restore-signature` — manual signature restore channel.
pub fn restore_signature_locked(ctx: &InstallCtx) -> PR<()> {
    ot_restore_signfix(&ctx.bin_dir, ctx.host)
}

/// Channel-level wrapper performing the game-running check + LA lock.
pub fn with_lock<R>(ctx: &InstallCtx, f: impl FnOnce() -> PR<R>) -> PR<R> {
    if ctx.game_running {
        return Err(game_running_err());
    }
    let lock = GameLock::acquire(&ctx.bin_dir)?;
    let r = f();
    lock.release();
    r
}

/// Memo seeding helper — write the preexisting names the way installLocked
/// would on first install.
pub fn seed_memo(cfg: &mut MsConfig, bin_dir: &std::path::Path) {
    let names: Vec<String> = std::fs::read_dir(bin_dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n: &String| !n.starts_with(".sp-toolbox-")).collect())
        .unwrap_or_default();
    let _ = cfg.memo_patch_pub(bin_dir, "preexisting", json!(names));
}
