//! The MS installLocked/restore/recover/restoreSignature orchestration —
//! 1:1 port of the Electron MS class methods, byte-compatible journal and
//! memo/config formats. run_tx is not involved: wh performs its own atomic
//! per-step writes and its journal is the single authority (docs/rust-v2.md).

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{Dirs, Wh, P, PR};
use super::modules::ga_module;
use super::orch::{
    cn_signfix_installed, game_running_err, oq_scan, ot_restore_signfix, pin_proxy, sb_merge_back, st_scan, validate_store, EnvPackStore,
    Events, GameLock, GfxPaths, MsConfig,
};
use crate::writes::gfx::settings::{le_defaults, pt, xd, yd};

pub struct InstallCtx<'a> {
    pub paths: &'a GfxPaths,
    pub host: &'a dyn crate::host::Host,
    pub bin_dir: PathBuf,
    pub game_root: String,
    pub launcher_exe: Option<String>,
    pub game_running: bool,
    pub lang: String,
}

fn env_store(ctx: &InstallCtx, tier: &str) -> PR<EnvPackStore> {
    EnvPackStore::load(ctx.paths.registry(), ctx.paths.runtime_dir.clone(), ctx.paths.streamline_dir.clone(), tier)
}

struct NullStore;
impl super::dlss5::PackStore for NullStore {
    fn entries(&self, _c: &str) -> Option<Vec<super::dlss5::PackEntry>> {
        None
    }
    fn extract(&self, _c: &str, _n: &str, _d: &Path) -> PR<()> {
        Err(P::new("missing-payload", "", ""))
    }
}

fn status_of(bin_dir: &Path) -> &'static str {
    let store = NullStore;
    let wh = Wh { store: &store, profile: pt(None), proxy: "dxgi.dll".into() };
    wh.status(bin_dir)
}

fn make_wh<'a>(store: &'a dyn super::dlss5::PackStore, tier: &str, cfg: &MsConfig, root: &str) -> Wh<'a> {
    // Electron: `so` default proxy is d3d12.dll
    let proxy = cfg.memo_reshade_proxy(root).unwrap_or_else(|| "d3d12.dll".to_string());
    Wh { store, profile: pt(Some(tier)), proxy }
}

/// `_ensureQualityPack` — activeTier or auto-download the detected tier pack.
pub fn ensure_quality_pack(ctx: &InstallCtx, events: &Events, app_version: &str) -> PR<String> {
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    let detected = crate::status::gpu_detect().tier;
    let reg = ctx.paths.registry();
    if let Some(tier) = super::modules::active_tier(&reg, cfg.gpu_pack().as_deref(), detected.as_deref()) {
        return Ok(tier.to_string());
    }
    let tier = detected.as_deref().unwrap_or("rtx2040");
    let id = ga_module(tier);
    events.log_fmt(
        format!("未检测到本机画质包，正在自动下载（{}）…", id),
        format!("Chưa có gói đồ họa cho GPU này, đang tự động tải ({})…", id),
    );
    let mctx = super::orch::ModOpsCtx {
        paths: ctx.paths,
        host: ctx.host,
        app_version,
        game_bin_dir: Some(ctx.bin_dir.clone()),
        game_running: ctx.game_running,
    };
    super::orch::download_module(&mctx, id, events)?;
    // re-resolve after download
    let reg = ctx.paths.registry();
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    super::modules::active_tier(&reg, cfg.gpu_pack().as_deref(), detected.as_deref())
        .map(|s| s.to_string())
        .ok_or_else(|| P::new("missing-payload", "还没有画质包，请先在「软件更新」页下载本机显卡的画质包。", "Chưa có gói đồ họa cho GPU này. Hãy kiểm tra kết nối mạng hoặc vào mục Cập nhật để tải gói đồ họa."))
}

/// `fh` — Install-SignatureFix behind Host (record-only in test builds; the
/// recording host makes certificate/registry/elevation structurally absent).
pub fn fh_install_signfix(bin_dir: &Path, host: &dyn crate::host::Host, reshade_hash: Option<&str>) -> PR<()> {
    let mut env = vec![
        ("SP_MODE".to_string(), "Install-SignatureFix".to_string()),
        ("SP_BIN_DIR".to_string(), bin_dir.to_string_lossy().to_string()),
    ];
    if let Some(h) = reshade_hash {
        env.push(("SP_RESHADE_HASH".to_string(), h.to_string()));
    }
    let req = crate::host::SpawnCaptureRequest {
        exe: "powershell.exe".into(),
        args: vec!["-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), "signature-fix.ps1".into()],
        env,
        timeout_ms: 180_000,
    };
    match host.spawn_capture(&req) {
        Ok(_) => Ok(()),
        Err(e) => Err(P::new("io", format!("签名修复失败：{:?}", e), format!("Signature fix failed: {:?}", e))),
    }
}

/// `signatureContext` — the pack's game/dxgi.dll hash when available.
fn signfix_hash(store: &dyn super::dlss5::PackStore) -> Option<String> {
    super::dlss5::PackStore::entries(store, "dlss5")?.iter().find(|e| e.name == "game/dxgi.dll").map(|e| e.sha256.clone())
}

/// `applyReShadeSignature` — post-install automatic signature fix.
/// Errors are caught and logged exactly like Electron (never fatal).
pub fn apply_reshade_signature(ctx: &InstallCtx, events: &Events, force: bool, tier: &str) {
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    let root = ctx.game_root.as_str();
    let memo_sig = cfg.memo_get(root, "signatureRestored").and_then(|v| v.as_bool()).unwrap_or(false);
    let frame_source = cfg.memo_frame_source(root);
    if !force && (!(frame_source == "dlss5") || memo_sig) {
        return;
    }
    if status_of(&ctx.bin_dir) != "installed" {
        return;
    }
    let store = match env_store(ctx, tier) {
        Ok(s) => s,
        Err(_) => return,
    };
    let wh = make_wh(&store, tier, &cfg, root);
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: &ctx.bin_dir, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    if wh.installed_proxy(&ctx.bin_dir, &dirs).as_deref() != Some("dxgi.dll") {
        return;
    }
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    if cn_signfix_installed(&ctx.bin_dir) {
        if force && memo_sig {
            let _ = cfg.set_memo(root, &Map::from_iter([(String::from("signatureRestored"), json!(false))]));
        }
        return;
    }
    events.progress_module(0, 0, "正在为 ReShade 签名。已有管理员权限时不会弹窗，如出现 Windows 授权提示，请点击「是」。", "Đang ký ReShade. Windows có thể yêu cầu xác nhận nếu ứng dụng chưa có quyền quản trị.");
    let hash = signfix_hash(&store);
    let result = fh_install_signfix(&ctx.bin_dir, ctx.host, hash.as_deref());
    events.progress_reset("install");
    match result {
        Ok(()) => {
            if memo_sig {
                let _ = cfg.set_memo(root, &Map::from_iter([(String::from("signatureRestored"), json!(false))]));
            }
            events.log("已自动完成本机 ReShade 签名修复。可在「恢复与卸载」里还原。", "Đã tự động sửa chữ ký ReShade trên máy này. Bạn có thể hoàn tác trong mục Khôi phục.");
        }
        Err(_) => {
            events.log("ReShade 签名未完成，请查看诊断日志。", "Chưa ký xong ReShade. Xem chi tiết trong mục Chẩn đoán.");
        }
    }
}

/// `is` final step — re-apply the current ini settings through Yd with the
/// LatinFont fixup and language. Errors swallowed exactly like Electron.
pub fn finalize_ini(ctx: &InstallCtx, tier: &str) {
    let ini_path = ctx.bin_dir.join("ReShade.ini");
    let text = match super::dlss5::te(&ini_path) {
        Ok(t) => t,
        Err(_) => return,
    };
    let settings = crate::status::nd_settings_pub(Some(&text));
    let defaults = le_defaults();
    if xd(&settings, &defaults).is_err() {
        return;
    }
    // LatinFont resolution identical to save-settings
    let mut latin: Option<String> = None;
    let existing = crate::writes::gfx::settings::ha(&text, "STYLE", "LatinFont");
    let use_existing = existing
        .as_ref()
        .map(|o| {
            !o.is_empty()
                && !o.eq_ignore_ascii_case("proggyclean.ttf")
                && {
                    let p = if o.len() >= 2 && o.as_bytes()[1] == b':' { PathBuf::from(o) } else { ctx.bin_dir.join(o) };
                    p.is_file()
                }
        })
        .unwrap_or(false);
    if !use_existing {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let seg = PathBuf::from(windir).join("Fonts").join("segoeui.ttf");
        if seg.is_file() {
            latin = Some(seg.to_string_lossy().to_string());
        }
    }
    let profile = pt(Some(tier));
    let merged = yd(&text, &settings, &ctx.lang, latin.as_deref(), &profile);
    if merged != text {
        let _ = crate::writes::gfx::settings::ma_write(&ini_path, &merged);
    }
}

/// `installLocked` — full install/update flow, verbatim texts and order.
pub fn install_locked(ctx: &InstallCtx, events: &Events, app_version: &str) -> PR<()> {
    let tier = ensure_quality_pack(ctx, events, app_version)?;
    let store = env_store(ctx, &tier)?;
    let i = ctx.bin_dir.clone();
    let root = ctx.game_root.clone();
    let status = status_of(&i);
    if status == "broken" {
        return Err(P::new(
            "state",
            "安装记录损坏，已停止。请保留 Binaries\\Win64\\.sp-dlss5 目录并联系我们。",
            "Bản ghi cài đặt bị hỏng. Hãy giữ nguyên Binaries\\Win64\\.sp-dlss5 để khôi phục.",
        ));
    }
    if status == "uninstalling" {
        return Err(P::new(
            "state",
            "存在未完成的卸载，请在「恢复与卸载」里完成恢复。",
            "Lần gỡ cài đặt trước chưa xong. Hãy hoàn tất trong mục Khôi phục.",
        ));
    }
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: &i, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    let wh = make_wh(&store, &tier, &cfg, &root);
    if status == "interrupted" {
        wh.recover(&dirs, &mut |m: &str| events.log(m, m))?;
        events.log("已回滚中断的安装。", "Đã hoàn tác lần cài đặt bị gián đoạn.");
    }
    let status = status_of(&i);
    if status == "installed" {
        pin_proxy(&mut cfg, &root, &wh, &i, &dirs);
    }
    let result = (|| -> PR<()> {
        if status == "installed" {
            let ini = i.join("ReShade.ini");
            let saved = if ini.is_file() { std::fs::read_to_string(&ini).unwrap_or_default() } else { String::new() };
            validate_store(&store)?;
            let before = st_scan(&i);
            ot_restore_signfix(&i, ctx.host)?;
            wh.uninstall(&dirs, &mut |m: &str| events.log(m, m))?;
            // new user-preserved files: trash propagates (Electron awaits)
            for r in st_scan(&i) {
                if !before.iter().any(|b| b == &r) {
                    ctx.host.trash(&r).map_err(|e| P::new("io", format!("无法移入回收站：{:?}", e), format!("Could not move to the recycle bin: {:?}", e)))?;
                }
            }
            wh.install(&dirs, &mut |d, t| events.progress_install(d, t), &mut |m: &str| events.log(m, m))?;
            if !saved.is_empty() {
                sb_merge_back(&ini, &saved)?;
            }
            events.log("已更新到新版，游戏内设置已保留。", "Đã cập nhật và giữ nguyên thiết lập trong game.");
        } else {
            let names: Vec<String> = std::fs::read_dir(&i)
                .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n: &String| !n.starts_with(".sp-toolbox-")).collect())
                .unwrap_or_default();
            if cfg.memo_preexisting(&root).is_none() {
                cfg.set_memo(&root, &Map::from_iter([(String::from("preexisting"), json!(names))]))?;
            }
            let count = wh.install(&dirs, &mut |d, t| events.progress_install(d, t), &mut |m: &str| events.log(m, m))?;
            let saved_ini = ctx.paths.reshade_hash_dir(&root).join("ReShade.ini");
            if saved_ini.is_file() {
                if let Ok(text) = std::fs::read_to_string(&saved_ini) {
                    sb_merge_back(&i.join("ReShade.ini"), &text)?;
                    let _ = std::fs::remove_file(&saved_ini);
                }
            }
            let proxy = cfg.memo_reshade_proxy(&root).unwrap_or_else(|| "d3d12.dll".to_string());
            events.log_fmt(
                format!("ReShade DLSS5 安装完成（Binaries\\Win64\\{}），已校验 {} 个文件。原文件均已备份。", proxy, count),
                format!("Đã cài ReShade DLSS5 (Binaries\\Win64\\{}), xác minh {} tệp. Các tệp gốc đã được sao lưu.", proxy, count),
            );
        }
        Ok(())
    })();
    events.progress_reset("install");
    result?;
    apply_reshade_signature(ctx, events, true, &tier);
    // `hQ.afterReShadeInstall` — verbatim hook position: after the signature
    // step, before the ini finalizer. Errors inside are caught per-step in the
    // engine exactly like Electron's `.catch(()=>{})`.
    {
        use super::filters;
        let user_root = ctx.paths.modules_dir.join("reshade-filters-user");
        let user = filters::scan_user_files(&user_root);
        // 1.7.6.11 constructs the filter subsystem with addon:"" — the addon
        // deploy is a no-op in this version.
        let fdeps = filters::FilterDeps { addon_src: None, modules_dir: &ctx.paths.modules_dir, user: &user };
        let mut prog = |d: usize, tt: usize| {
            events.progress_module(d as u64, tt as u64, &format!("正在把滤镜复制到游戏（{} / {}）", d, tt), &format!("Đang chép bộ lọc vào game ({} / {})", d, tt));
        };
        let logs = filters::after_reshade_install(&ctx.bin_dir, &fdeps, &mut prog);
        events.progress_reset("module");
        for (zh, en) in logs {
            events.log(&zh, &en);
        }
    }
    finalize_ini(ctx, &tier);
    Ok(())
}

// ---------- restore ----------

pub struct RestoreOpts {
    pub deep_clean: bool,
    pub remove_runtime: bool,
    pub perfect: bool,
}

/// `archiveGameLogs` — copy game/ReShade logs into toolboxRoot/logs/restored-<ts>.
pub fn archive_game_logs(ctx: &InstallCtx) -> Vec<String> {
    let stamp = {
        let now = chrono::Utc::now();
        now.format("%Y%m%dT%H%M%S").to_string().replace('T', "-")
    };
    // Electron: toolboxRoot() = deps.toolboxDir (= <exe_dir>/silver when packaged).
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| ctx.paths.data_dir.clone());
    let root = exe_dir.join("silver").join("logs").join(format!("restored-{}", stamp));
    let mut out = Vec::new();
    let mut copy = |src: &Path, rel: &str| {
        if !src.is_file() {
            return;
        }
        let dst = root.join(rel);
        if let Some(par) = dst.parent() {
            if std::fs::create_dir_all(par).is_ok() && std::fs::copy(src, &dst).is_ok() {
                out.push(rel.to_string());
            }
        }
    };
    let log_re = regex::Regex::new(r"(?i)^(ReShade.*\.log.*|dlss5-nr-crash-.*\.txt|nr-.*\.log|sp-dlss5-install\.json)$").unwrap();
    if let Ok(rd) = std::fs::read_dir(&ctx.bin_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if ent.file_type().map(|t| t.is_file()).unwrap_or(false) && log_re.is_match(&name) {
                copy(&ent.path(), &name);
            }
        }
    }
    let fg = ctx.bin_dir.join("fgstats");
    if fg.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&fg) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if ent.file_type().map(|t| t.is_file()).unwrap_or(false) && name.to_lowercase().ends_with(".csv") {
                    copy(&ent.path(), &format!("fgstats/{}", name));
                }
            }
        }
    }
    out
}

/// `qQ` — pattern-matched leftover scan for the perfect/damaged clean.
fn qq_scan(bin_dir: &Path, reshade_left: bool, protected_lock: &str) -> Vec<PathBuf> {
    let wq: &[&str] = &[
        r"(?i)^sp-filters\.addon64$",
        r"(?i)^sp-dlss5-install\.json$",
        r"(?i)^dlss5-nr-runtime.*$",
        r"(?i)^dlss5-nr-crash-.*\.txt$",
        r"(?i)^nr-.*\.log$",
        r"(?i)^fgstats$",
        r"(?i)\.user-preserved-",
        r"(?i)^\.sp-toolbox-.*\.tmp$",
    ];
    let kq: &[&str] = &[
        r"(?i)^ReShade.*\.log.*$",
        r"(?i)^ReShade\d*\.ini(\..+)?$",
        r"(?i)^ReShadePreset\.ini$",
        r"(?i)^dlss5-nr\.addon64$",
        r"(?i)^renodx-dlss5-.*\.addon64$",
        r"(?i)^fg-stats\.addon64$",
        r"(?i)^nvngx_dlssnr\.dll$",
        r"(?i)^DLSS5-XeFG-ReShade$",
        r"(?i)^DLSS5 Screenshots$",
    ];
    let dq: &[&str] = &[r"(?i)^\.sp-dlss5$", r"(?i)^\.sp-dlss5-signfix$", r"(?i)^\.sp-filters$"];
    let mut pats: Vec<regex::Regex> = wq.iter().map(|p| regex::Regex::new(p).unwrap()).collect();
    if !reshade_left {
        pats.extend(kq.iter().map(|p| regex::Regex::new(p).unwrap()));
    }
    let dirpats: Vec<regex::Regex> = dq.iter().map(|p| regex::Regex::new(p).unwrap()).collect();
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(bin_dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.to_lowercase() == protected_lock {
                continue;
            }
            let is_match = pats.iter().any(|p| p.is_match(&name));
            let is_empty_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false)
                && dirpats.iter().any(|p| p.is_match(&name))
                && qt_files(&ent.path()).is_empty();
            if is_match || is_empty_dir {
                out.push(ent.path());
            }
        }
    }
    out
}

fn qt_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                let p = ent.path();
                if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(p);
                } else {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// `jr` — remove shared-runtime files whose hash matches the pack, then prune
/// empty parent dirs (log-only files kept at the top level). Returns removed count.
pub fn jr_clean(runtime_root: &Path, entries: &[super::dlss5::ManifestFile], host: &dyn crate::host::Host) -> usize {
    let mut count = 0;
    for e in entries {
        let target = match super::dlss5::j(runtime_root, &e.name) {
            Ok(t) => t,
            Err(_) => continue,
        };
        if super::dlss5::ta(&target).as_deref() == Some(e.sha256.as_str()) {
            let _ = host.trash(&target);
            count += 1;
        }
    }
    // `jr` pruning verbatim: n = three levels up (the DLSS5-NR root); walk up while the
    // dir exists; at the boundary dir, stray *.log files are trashed first, then the dir
    // itself is removed when empty — the boundary IS included in pruning.
    let stop = runtime_root.parent().and_then(|p| p.parent()).and_then(|p| p.parent()).map(|p| p.to_path_buf());
    let mut cur = Some(runtime_root.to_path_buf());
    while let Some(dir) = cur {
        if let Some(stop_at) = &stop {
            if dir.as_os_str().len() < stop_at.as_os_str().len() || !dir.starts_with(stop_at) {
                break;
            }
        }
        if !dir.is_dir() {
            break;
        }
        let mut entries: Vec<_> = std::fs::read_dir(&dir).map(|rd| rd.flatten().collect()).unwrap_or_default();
        let at_stop = Some(&dir) == stop.as_ref();
        if at_stop && !entries.is_empty() && entries.iter().all(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false) && e.file_name().to_string_lossy().to_lowercase().ends_with(".log")) {
            for e in entries.iter() {
                let _ = host.trash(&e.path());
            }
            entries = Vec::new();
        }
        if !entries.is_empty() {
            break;
        }
        let _ = std::fs::remove_dir(&dir);
        cur = dir.parent().map(|p| p.to_path_buf());
    }
    count
}

/// `restore` — full restore with flags, verbatim from the Electron MS class.
pub fn restore_locked(ctx: &InstallCtx, events: &Events, opts: &RestoreOpts) -> PR<Vec<String>> {
    let i = ctx.bin_dir.clone();
    let root = ctx.game_root.clone();
    let mut problems: Vec<String> = Vec::new();
    let archived = archive_game_logs(ctx);
    if !archived.is_empty() {
        events.log_fmt(
            format!("已将 {} 个游戏/ReShade 日志归档至工具箱根目录 logs/，复原后仍可正常导出日志。", archived.len()),
            format!("Đã lưu trữ {} tệp nhật ký game/ReShade vào thư mục logs/ trước khi khôi phục.", archived.len()),
        );
    }
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let preserved_before = st_scan(&i);
    let has_signfix = cn_signfix_installed(&i);
    if has_signfix {
        events.progress_module(0, 0, "正在还原签名并移除本机证书。如出现 Windows 授权提示，请点击「是」。", "Đang khôi phục chữ ký và gỡ chứng chỉ cục bộ. Windows có thể yêu cầu xác nhận.");
    }
    match ot_restore_signfix(&i, ctx.host) {
        Ok(()) => {
            if has_signfix {
                let _ = cfg.set_memo(&root, &Map::from_iter([(String::from("signatureRestored"), json!(true))]));
            }
        }
        Err(e) => {
            problems.push(format!("签名修复：{}", e.zh));
            events.log_fmt(
                format!("签名修复还原遇到异常（已跳过并继续复原）：{}", e.zh),
                format!("Bỏ qua bước hoàn nguyên chữ ký ({}), tiếp tục khôi phục.", e.zh),
            );
        }
    }
    if has_signfix {
        events.progress_reset("restore");
    }
    let tier = cfg.gpu_pack().unwrap_or_else(|| "rtx2040".to_string());
    let store = env_store(ctx, &tier).unwrap_or_else(|_| EnvPackStore {
        reg: ctx.paths.registry(),
        runtime_dir: ctx.paths.runtime_dir.clone(),
        streamline_dir: ctx.paths.streamline_dir.clone(),
        module: None,
        pack: None,
    });
    let wh = make_wh(&store, &tier, &cfg, &root);
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: &i, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    let status = status_of(&i);
    let mut l = false; // all proxies clean / nothing left
    let mut d = false; // damaged
    if status == "installed" || status == "uninstalling" {
        // whether the only proxy file was added by us (no before backup)
        let rec = wh.read_record(&i, &dirs);
        match rec {
            Ok(rec) => {
                let proxies: Vec<_> = rec.files.iter().filter(|f| f.scope == "game" && ["dxgi.dll", "d3d12.dll"].contains(&f.name.as_str())).collect();
                l = proxies.len() == 1 && proxies[0].before.is_none();
                match wh.uninstall(&dirs, &mut |m: &str| events.log(m, m)) {
                    Ok(skipped) => {
                        problems.extend(skipped);
                        events.log("已按安装记录还原 ReShade DLSS5，被替换的原文件已放回。", "Đã hoàn tác các thay đổi của ReShade DLSS5 và khôi phục các tệp gốc.");
                    }
                    Err(e) => {
                        problems.push(format!("安装记录读取/卸载异常：{}", e.zh));
                        d = true;
                        l = true;
                    }
                }
            }
            Err(e) => {
                problems.push(format!("安装记录读取/卸载异常：{}", e.zh));
                d = true;
                l = true;
            }
        }
    } else if status == "interrupted" {
        match wh.recover(&dirs, &mut |m: &str| events.log(m, m)) {
            Ok(_) => {}
            Err(e) => {
                problems.push(format!("中断回滚缺少文件：{}", e.zh));
                d = true;
                l = true;
            }
        }
    } else if status == "none" {
        l = !["dxgi.dll", "d3d12.dll"].iter().any(|n| i.join(n).exists());
    } else {
        problems.push("安装记录缺失或损坏（sp-dlss5-install.json）".to_string());
        d = true;
        l = true;
    }
    // `this.filters?.removeFromGame(s)` — verbatim position: after the status
    // branches, before the deep-clean scan. Errors are caught and recorded as
    // problems exactly like Electron's `.catch(h=>(o.push(...),0))`.
    let mut cleaned: Vec<PathBuf> = Vec::new();
    match super::filters::remove_from_game(&i) {
        Ok(count) => {
            if count > 0 {
                let lang = cfg.data.get("lang").and_then(|v| v.as_str()).unwrap_or("en");
                let label = if lang == "vi" {
                    format!("Bộ lọc ReShade ({} tệp)", count)
                } else {
                    format!("ReShade 滤镜（{} 个文件）", count)
                };
                cleaned.push(PathBuf::from(label));
            }
        }
        Err(e) => {
            problems.push(format!("滤镜清理异常：{}", e.zh));
        }
    }
    if opts.deep_clean || d {
        let protected: Vec<String> = cfg.memo_preexisting(&root).unwrap_or_default();
        for h in super::orch::oq_scan(&i, &preserved_before, l, &protected) {
            // deviation (allowed): a failed trash is NOT counted as cleaned —
            // it is reported as remaining instead of disappearing silently.
            if ctx.host.trash(&h).is_ok() {
                cleaned.push(h);
            } else {
                problems.push(format!("无法移入回收站（仍在原处）：{}", h.to_string_lossy()));
            }
        }
    }
    if opts.perfect || d {
        if d {
            for n in ["dxgi.dll", "d3d12.dll"] {
                let u = i.join(n);
                if u.exists() {
                    if ctx.host.trash(&u).is_ok() {
                        cleaned.push(u);
                    } else {
                        problems.push(format!("无法移入回收站（仍在原处）：{}", u.to_string_lossy()));
                    }
                }
            }
        }
        let reshade_left = ["dxgi.dll", "d3d12.dll"].iter().any(|n| i.join(n).exists());
        for p in qq_scan(&i, reshade_left, ".sp-toolbox-operation.lock") {
            if !cleaned.iter().any(|c| c == &p) {
                if ctx.host.trash(&p).is_ok() {
                    cleaned.push(p);
                } else {
                    problems.push(format!("无法移入回收站（仍在原处）：{}", p.to_string_lossy()));
                }
            }
        }
        let _ = cfg.set_memo(&root, &Map::from_iter([(String::from("preexisting"), Value::Null)]));
        let saved_ini = ctx.paths.reshade_hash_dir(&root).join("ReShade.ini");
        let _ = std::fs::remove_file(&saved_ini);
    }
    if opts.remove_runtime {
        match super::dlss5::zs(&store) {
            Ok(files) => {
                let rt: Vec<_> = files.iter().filter(|f| f.scope == "runtime").cloned().collect();
                let n = jr_clean(&ctx.paths.runtime_dir, &rt, ctx.host);
                if n > 0 {
                    let lang = cfg.data.get("lang").and_then(|v| v.as_str()).unwrap_or("en");
                    let label = if lang == "vi" {
                        format!("Thư viện chạy Intel dùng chung ({} tệp)", n)
                    } else {
                        format!("共享 Intel 运行库（{} 个文件）", n)
                    };
                    cleaned.push(PathBuf::from(label));
                }
                let sl: Vec<_> = files.iter().filter(|f| f.scope == "streamline").cloned().collect();
                if !sl.is_empty() {
                    let n2 = jr_clean(&ctx.paths.streamline_dir, &sl, ctx.host);
                    if n2 > 0 {
                        let lang = cfg.data.get("lang").and_then(|v| v.as_str()).unwrap_or("en");
                        let label = if lang == "vi" {
                            format!("Thư viện chạy Streamline dùng chung ({} tệp)", n2)
                        } else {
                            format!("共享 Streamline 运行库（{} 个文件）", n2)
                        };
                        cleaned.push(PathBuf::from(label));
                    }
                }
            }
            Err(_) => {
                problems.push("画质包组件缺失（已跳过共享运行库校验，游戏目录复原不受影响）".to_string());
            }
        }
    }
    if !problems.is_empty() {
        events.log_fmt(
            format!("复原已完成（过程中检测到以下缺失/跳过项，未阻断复原）：{}", problems.join("；")),
            format!("Khôi phục hoàn tất (có vài mục thiếu đã bỏ qua): {}", problems.join("; ")),
        );
    }
    if !cleaned.is_empty() {
        events.log_fmt(
            format!("已移到回收站 / 清理：{} 项。", cleaned.len()),
            format!("Đã chuyển vào Thùng rác / dọn sạch {} mục.", cleaned.len()),
        );
    }
    Ok(cleaned.iter().map(|p| p.to_string_lossy().to_string()).collect())
}

/// `recover` — MS channel flow: Ot best-effort + journal recover + exact logs.
pub fn recover_locked(ctx: &InstallCtx, events: &Events) -> PR<()> {
    ot_restore_signfix(&ctx.bin_dir, ctx.host).unwrap_or(());
    let tier = MsConfig::load(&ctx.paths.data_dir).gpu_pack().unwrap_or_else(|| "rtx2040".to_string());
    let cfg = MsConfig::load(&ctx.paths.data_dir);
    let store = env_store(ctx, &tier).unwrap_or_else(|_| EnvPackStore {
        reg: ctx.paths.registry(),
        runtime_dir: ctx.paths.runtime_dir.clone(),
        streamline_dir: ctx.paths.streamline_dir.clone(),
        module: None,
        pack: None,
    });
    let wh = make_wh(&store, &tier, &cfg, &ctx.game_root);
    let runtime = ctx.paths.runtime_dir.clone();
    let streamline = ctx.paths.streamline_dir.clone();
    let dirs = Dirs { game_dir: &ctx.bin_dir, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
    let did = wh.recover(&dirs, &mut |m: &str| events.log(m, m))?;
    if did {
        events.log(
            "已回滚中断的安装，游戏文件已恢复到安装前，现在可以重新安装。",
            "Đã hoàn tác lần cài đặt bị gián đoạn và khôi phục tệp game. Bạn có thể cài lại ngay.",
        );
    } else {
        events.log("没有需要回滚的中断安装。", "Không có lần cài đặt nào bị gián đoạn cần hoàn tác.");
    }
    Ok(())
}

/// `restoreSignature` — only acts when the signfix state exists.
pub fn restore_signature_locked(ctx: &InstallCtx, events: &Events) -> PR<()> {
    if !cn_signfix_installed(&ctx.bin_dir) {
        return Ok(());
    }
    events.progress_module(0, 0, "正在还原签名并移除本机证书。如出现 Windows 授权提示，请点击「是」。", "Đang khôi phục chữ ký và gỡ chứng chỉ cục bộ. Windows có thể yêu cầu xác nhận.");
    let r = ot_restore_signfix(&ctx.bin_dir, ctx.host);
    events.progress_reset("restore");
    r?;
    let mut cfg = MsConfig::load(&ctx.paths.data_dir);
    let _ = cfg.set_memo(&ctx.game_root, &Map::from_iter([(String::from("signatureRestored"), json!(true))]));
    events.log(
        "已还原签名修复：原来的 ReShade 文件已放回，本机证书已移除。",
        "Đã khôi phục tệp ReShade gốc và gỡ chứng chỉ cục bộ.",
    );
    Ok(())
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

/// Memo seeding helper for tests/scenarios.
pub fn seed_memo(cfg: &mut MsConfig, root: &str, bin_dir: &Path) {
    let names: Vec<String> = std::fs::read_dir(bin_dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n: &String| !n.starts_with(".sp-toolbox-")).collect())
        .unwrap_or_default();
    let _ = cfg.set_memo(root, &Map::from_iter([(String::from("preexisting"), json!(names))]));
}
