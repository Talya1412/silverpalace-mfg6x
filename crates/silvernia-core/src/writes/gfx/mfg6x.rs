//! MFG 6x install/uninstall — verbatim port of MS installMfg6x/uninstallMfg6x
//! plus _applyLowLatencyFiles/_consolidateInGameOverlays from 1.7.6.11.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{ma, te, P, PR};
use super::orch::Events;
use super::settings::{ha, ie, se};

fn mfg_walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        let rel = if prefix.is_empty() { name.clone() } else { format!("{}/{}", prefix, name) };
        let p = ent.path();
        if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            mfg_walk(&p, &rel, out);
        } else if ent.file_type().map(|t| t.is_file()).unwrap_or(false) {
            out.push(rel);
        }
    }
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |acc, part| acc.join(part))
}

fn sha256_file(p: &Path) -> String {
    crate::status::sha256_file(p)
}

fn iso_ts14() -> String {
    // new Date().toISOString().replace(/[-:T]/g,"").slice(0,14) — UTC basic
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = now / 86400;
    let secs = now % 86400;
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    // civil-from-days: simple iterative conversion
    let leap = |y: i64| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mut y: i64 = 1970;
    let mut rem = days as i64;
    loop {
        let diy = if leap(y) { 366 } else { 365 };
        if rem >= diy {
            rem -= diy;
            y += 1;
        } else {
            break;
        }
    }
    let mdays: [i64; 12] = if leap(y) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    let mut m: i64 = 1;
    let mut d: i64 = rem + 1;
    for (i, &md) in mdays.iter().enumerate() {
        if rem >= md {
            rem -= md;
        } else {
            m = i as i64 + 1;
            d = rem + 1;
            break;
        }
    }
    format!("{:04}{:02}{:02}{:02}{:02}{:02}", y, m, d, hh, mm, ss)
}

fn file_exists(p: &Path) -> bool {
    p.is_file()
}

fn rm_force(p: &Path) {
    if p.exists() {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::MetadataExt;
            if let Ok(m) = std::fs::metadata(p) {
                if m.file_attributes() & 1 != 0 {
                    let mut perm = m.permissions();
                    perm.set_readonly(false);
                    let _ = std::fs::set_permissions(p, perm);
                }
            }
        }
        let _ = std::fs::remove_file(p);
    }
}

/// `_applyLowLatencyFiles(gameRoot, binDir, enable)` verbatim.
pub fn apply_low_latency_files(game_root: &Path, bin_dir: &Path, enable: bool) -> PR<()> {
    let reshade = bin_dir.join("ReShade.ini");
    if file_exists(&reshade) {
        let mut n = te(&reshade).unwrap_or_default();
        if enable {
            n = ie(
                &n,
                "RenoDX.DLSS5",
                &[
                    ("NRPasses".into(), "1".into()),
                    ("NRFollowInputRes".into(), "0".into()),
                    ("NRResolutionScale".into(), "0.50".into()),
                    ("NRVramBuffering".into(), "2".into()),
                    ("NROpticalFlowLevel".into(), "0".into()),
                    ("NROpticalFlowGrid".into(), "0".into()),
                    ("NROpticalFlowHalf".into(), "1".into()),
                ],
            );
            let cur_t = ha(&n, "RenoDX.MFGUnlock", "DynamicTargetFPS");
            let mut entries: Vec<(String, String)> = vec![
                ("ReflexModeOverride".into(), "3".into()),
                ("ReflexPacingMethod".into(), "0".into()),
                ("ReflexVrrHeadroomEnabled".into(), "1".into()),
                ("ReflexVrrHeadroomBasisPoints".into(), "300".into()),
            ];
            if !(cur_t.is_some() && cur_t.as_deref() != Some("0")) {
                entries.push(("DynamicTargetFPS".into(), "0".into()));
            }
            n = ie(&n, "RenoDX.MFGUnlock", &entries);
        } else {
            n = ie(
                &n,
                "RenoDX.DLSS5",
                &[
                    ("NRVramBuffering".into(), "0".into()),
                    ("NROpticalFlowLevel".into(), "1".into()),
                    ("NROpticalFlowGrid".into(), "1".into()),
                    ("NROpticalFlowHalf".into(), "0".into()),
                ],
            );
            n = ie(
                &n,
                "RenoDX.MFGUnlock",
                &[("ReflexModeOverride".into(), "0".into()), ("ReflexPacingMethod".into(), "0".into()), ("ReflexVrrHeadroomEnabled".into(), "0".into())],
            );
        }
        ma(&reshade, &se(&n))?;
    }
    let engine = game_root.join("SilverPalace").join("Saved").join("Config").join("WindowsClient").join("Engine.ini");
    if file_exists(&engine) || enable {
        if let Some(parent) = engine.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut o = if file_exists(&engine) { std::fs::read_to_string(&engine).unwrap_or_default() } else { "[/Script/Engine.RendererSettings]\r\n".to_string() };
        if enable {
            o = ie(
                &o,
                "/Script/Engine.RendererSettings",
                &[
                    ("r.Streamline.Reflex.Enable".into(), "1".into()),
                    ("r.Streamline.Reflex.Mode".into(), "3".into()),
                    ("r.D3D12.MaxFrameLatency".into(), "1".into()),
                    ("r.D3D12.AllowTearing".into(), "1".into()),
                    ("r.VSync".into(), "0".into()),
                    ("r.OneFrameThreadLag".into(), "0".into()),
                    ("r.GTSyncType".into(), "1".into()),
                    ("r.Streaming.LimitPoolSizeToVRAM".into(), "1".into()),
                    ("r.Streaming.PoolSize".into(), "2400".into()),
                    ("r.MotionBlurQuality".into(), "0".into()),
                    ("r.SceneColorFringeQuality".into(), "0".into()),
                ],
            );
        } else {
            let owned: Vec<String> = o
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
                .collect();
            let filtered: Vec<String> = owned
                .into_iter()
                .filter(|line| !low_latency_cvar(line.trim()))
                .collect();
            o = filtered.join("\r\n");
        }
        std::fs::write(&engine, se(&o)).map_err(|e| super::dlss5::io_p("write", &engine, &e))?;
    }
    Ok(())
}

fn low_latency_cvar(t: &str) -> bool {
    // /^r\.(?:Streamline\.Reflex\.(?:Enable|Mode)|D3D12\.(?:MaxFrameLatency|AllowTearing)|VSync|
    // OneFrameThreadLag|GTSyncType|Streaming\.(?:LimitPoolSizeToVRAM|PoolSize)|MotionBlurQuality|
    // SceneColorFringeQuality)\s*=/i
    let tl = t.to_lowercase();
    for prefix in [
        "r.streamline.reflex.enable",
        "r.streamline.reflex.mode",
        "r.d3d12.maxframelatency",
        "r.d3d12.allowtearing",
        "r.vsync",
        "r.oneframethreadlag",
        "r.gtsynctype",
        "r.streaming.limitpoolsizetovram",
        "r.streaming.poolsize",
        "r.motionblurquality",
        "r.scenecolorfringequality",
    ] {
        if let Some(rest) = tl.strip_prefix(prefix) {
            if rest.trim_start().starts_with('=') {
                return true;
            }
        }
    }
    false
}

/// `_consolidateInGameOverlays(binDir)` verbatim.
pub fn consolidate_ingame_overlays(bin_dir: &Path) {
    for junk in ["silvernia-hub.addon64", "sp-filters.addon64", "fg-stats.addon64", "ReShade2.ini"] {
        let jp = bin_dir.join(junk);
        if file_exists(&jp) {
            rm_force(&jp);
        }
    }
    let mfg_ini = bin_dir.join("MFGAdaUnlock.ini");
    if file_exists(&mfg_ini) {
        let orig = te(&mfg_ini).unwrap_or_default();
        let mut mt = orig.clone();
        mt = ie(&mt, "Panel", &[("Window".into(), "1".into())]);
        mt = ie(&mt, "Overlay", &[("PerfOverlay".into(), "0".into())]);
        let out = se(&mt);
        if out != orig {
            let _ = ma(&mfg_ini, &out);
        }
    }
    let rs_ini = bin_dir.join("ReShade.ini");
    if file_exists(&rs_ini) {
        let orig = te(&rs_ini).unwrap_or_default();
        let mut rt = orig.clone();
        if ha(&rt, "RenoDX.DLSS5", "NRUiRenderer").as_deref() == Some("0") {
            rt = ie(&rt, "RenoDX.DLSS5", &[("NRUiRenderer".into(), "1".into())]);
        }
        if ha(&rt, "FGStats", "Show").as_deref() != Some("0") {
            rt = ie(&rt, "FGStats", &[("Show".into(), "0".into())]);
        }
        if ha(&rt, "OVERLAY", "ShowFPS").is_none() {
            rt = ie(&rt, "OVERLAY", &[("ShowFPS".into(), "1".into()), ("FPSPosition".into(), "1".into())]);
        }
        let out = se(&rt);
        if out != orig {
            let _ = ma(&rs_ini, &out);
        }
    }
    let meta_p = bin_dir.join("sp-dlss5-install.json");
    if file_exists(&meta_p) {
        if let Ok(txt) = std::fs::read_to_string(&meta_p) {
            if let Ok(mut v) = serde_json::from_str::<Value>(&txt) {
                if let Some(files) = v.get("files").and_then(|f| f.as_array()).cloned() {
                    let filtered: Vec<Value> = files
                        .iter()
                        .filter(|f| {
                            let name = f.get("name").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
                            name != "fg-stats.addon64" && name != "silvernia-hub.addon64"
                        })
                        .cloned()
                        .collect();
                    if filtered.len() != files.len() {
                        v["files"] = json!(filtered);
                        let _ = std::fs::write(&meta_p, format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default()));
                    }
                }
            }
        }
    }
}

/// manifest write: JSON.stringify(v, null, 4) + "\n" — serde pretty is 2-space,
/// so hand-roll 4-space indentation.
pub fn json_stringify4(v: &Value) -> String {
    fn esc(s: &str) -> String {
        serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
    }
    fn go(v: &Value, ind: usize, out: &mut String) {
        let pad = " ".repeat(ind);
        let pad4 = " ".repeat(ind + 4);
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => {
                if let Some(f) = n.as_f64() {
                    if f.fract() == 0.0 && f.is_finite() && f.abs() < 1e15 {
                        out.push_str(&format!("{}", f as i64));
                        return;
                    }
                }
                out.push_str(&n.to_string());
            }
            Value::String(s) => out.push_str(&esc(s)),
            Value::Array(arr) => {
                if arr.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, item) in arr.iter().enumerate() {
                    out.push_str(&pad4);
                    go(item, ind + 4, out);
                    if i + 1 < arr.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&pad);
                out.push(']');
            }
            Value::Object(obj) => {
                if obj.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (i, (k, val)) in obj.iter().enumerate() {
                    out.push_str(&pad4);
                    out.push_str(&esc(k));
                    out.push_str(": ");
                    go(val, ind + 4, out);
                    if i + 1 < obj.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&pad);
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    go(v, 0, &mut out);
    out
}

pub struct MfgCtx<'a> {
    pub game_root: &'a Path,
    pub bin_dir: &'a Path,
    pub resources_dir: &'a Path,
    pub game_running: bool,
}

/// backup phase shared by install: returns (backedUp, addedFiles) or error.
fn backup_phase(game_root: &Path, payload: &[String], payload_src: &Path) -> PR<(PathBuf, Vec<String>, Vec<String>)> {
    let ts = iso_ts14();
    let backups = game_root.join("_Backups");
    let dir = backups.join(format!("Before-MFG6x-{}", ts));
    let mut backed_up: Vec<String> = vec![];
    let mut added: Vec<String> = vec![];
    std::fs::create_dir_all(&dir).map_err(|e| super::dlss5::io_p("mkdir", &dir, &e))?;
    for rel in payload {
        let target = join_rel(game_root, rel);
        if file_exists(&target) {
            let bk = join_rel(&dir, rel);
            if let Some(parent) = bk.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::copy(&target, &bk).map_err(|e| super::dlss5::io_p("copy", &bk, &e))?;
            backed_up.push(rel.clone());
        } else {
            added.push(rel.clone());
        }
    }
    let _ = payload_src;
    for extra in [
        "SilverPalace/Binaries/Win64/ReShade.ini",
        "SilverPalace/Binaries/Win64/sp-dlss5-install.json",
        "SilverPalace/Saved/Config/WindowsClient/Engine.ini",
    ] {
        let target = join_rel(game_root, extra);
        if file_exists(&target) {
            let bk = join_rel(&dir, extra);
            if let Some(parent) = bk.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::copy(&target, &bk).map_err(|e| super::dlss5::io_p("copy", &bk, &e))?;
            backed_up.push(extra.to_string());
        }
    }
    let manifest = json!({
        "timestamp": ts,
        "gameDir": game_root.to_string_lossy(),
        "backedUp": backed_up,
        "addedFiles": added,
    });
    // JSON.stringify(..., null, 2) — serde pretty matches 2-space
    std::fs::write(dir.join("backup-manifest.json"), serde_json::to_string_pretty(&manifest).unwrap_or_default())
        .map_err(|e| super::dlss5::io_p("write", &dir.join("backup-manifest.json"), &e))?;
    std::fs::write(backups.join("latest-mfg6x-backup.txt"), dir.to_string_lossy().as_bytes())
        .map_err(|e| super::dlss5::io_p("write", &backups.join("latest-mfg6x-backup.txt"), &e))?;
    Ok((dir, backed_up, added))
}

/// MS installMfg6x — the payload copy + ini surgery. Caller handles the
/// not-installed auto-install and the running/missing-payload guards order.
/// Returns after copying; events log emitted by caller (needs lang-independent verbatim).
pub fn install_files(ctx: &MfgCtx) -> PR<()> {
    let payload_dir = ctx.resources_dir.join("mfg6x");
    let mut files: Vec<String> = vec![];
    mfg_walk(&payload_dir, "", &mut files);
    let has_nr = file_exists(&ctx.bin_dir.join("nvngx_dlssnr.dll")) || file_exists(&ctx.bin_dir.join("dlss5-nr.addon64"));
    let files: Vec<String> = files.into_iter().filter(|v| has_nr || !v.to_lowercase().ends_with("dlss5-nr.addon64")).collect();
    let (_dir, _backed, _added) = backup_phase(ctx.game_root, &files, &payload_dir)?;
    for rel in &files {
        let src = join_rel(&payload_dir, rel);
        let dst = join_rel(ctx.game_root, rel);
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::copy(&src, &dst).map_err(|e| super::dlss5::io_p("copy", &dst, &e))?;
    }
    // ReShade.ini surgery
    let reshade = ctx.bin_dir.join("ReShade.ini");
    let mut x = if file_exists(&reshade) { te(&reshade).unwrap_or_default() } else { String::new() };
    let prev_tgt = ha(&x, "RenoDX.MFGUnlock", "DynamicTargetFPS");
    x = ie(
        &x,
        "RenoDX.DLSS5",
        &[
            ("NeuralUplift".into(), "1".into()),
            ("NRFrameGen".into(), "0".into()),
            ("NRHookPoint".into(), "0".into()),
            ("NRPasses".into(), "1".into()),
            ("NRFollowInputRes".into(), "0".into()),
            ("NRResolutionScale".into(), "0.50".into()),
            ("NRStyle".into(), "1".into()),
            ("NRIntensity".into(), "1".into()),
            ("NRVramBuffering".into(), "2".into()),
            ("NROpticalFlowLevel".into(), "0".into()),
            ("NROpticalFlowGrid".into(), "0".into()),
            ("NROpticalFlowHalf".into(), "1".into()),
            ("NRUiRenderer".into(), "1".into()),
        ],
    );
    let dyn_tgt = if prev_tgt.is_some() && prev_tgt.as_deref() != Some("0") { prev_tgt.clone().unwrap() } else { "0".to_string() };
    x = ie(
        &x,
        "RenoDX.MFGUnlock",
        &[
            ("Enabled".into(), "1".into()),
            ("ForceMultiplier".into(), "6".into()),
            ("MaxCount".into(), "6".into()),
            ("DynamicMaxMultiplier".into(), "6".into()),
            ("DynamicMFG".into(), "1".into()),
            ("DynamicTargetFPS".into(), dyn_tgt),
            ("RuntimeSelectionMode".into(), "1".into()),
            ("BlackwellFrameworkKernels".into(), "1".into()),
            ("TemporalFix".into(), "1".into()),
            ("AdaptiveQualityProfile".into(), "3".into()),
            ("BoundaryArtifactMitigationMode".into(), "1".into()),
            ("DlssFrameGenerationPreset".into(), "2".into()),
            ("ExperimentalAdaptiveQuality".into(), "1".into()),
            ("LatencyGuardMode".into(), "2".into()),
            ("ReflexModeOverride".into(), "3".into()),
            ("ReflexPacingMethod".into(), "0".into()),
            ("ReflexVrrHeadroomEnabled".into(), "1".into()),
            ("ReflexVrrHeadroomBasisPoints".into(), "300".into()),
        ],
    );
    ma(&reshade, &se(&x))?;
    apply_low_latency_files(ctx.game_root, ctx.bin_dir, true)?;
    consolidate_ingame_overlays(ctx.bin_dir);
    // update sp-dlss5-install.json hashes
    let y = ctx.bin_dir.join("sp-dlss5-install.json");
    if file_exists(&y) {
        if let Ok(txt) = std::fs::read_to_string(&y) {
            if let Ok(mut v) = serde_json::from_str::<Value>(&txt) {
                let mut changed = false;
                let streamline = ctx.game_root.join("Engine").join("Plugins").join("SilverPalace").join("StreamlineCore").join("Binaries").join("ThirdParty").join("Win64");
                if let Some(files) = v.get_mut("files").and_then(|f| f.as_array_mut()) {
                    for entry in files.iter_mut() {
                        let name = entry.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                        let scope = entry.get("scope").and_then(|n| n.as_str()).unwrap_or("");
                        let target = match scope {
                            "game" => Some(ctx.bin_dir.join(&name)),
                            "streamline" => Some(streamline.join(&name)),
                            _ => None,
                        };
                        if let Some(t) = target {
                            if file_exists(&t) {
                                let h = sha256_file(&t);
                                if entry.get("sha256").and_then(|x| x.as_str()) != Some(&h) {
                                    entry["sha256"] = json!(h);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                if changed {
                    let _ = std::fs::write(&y, format!("{}\n", json_stringify4(&v)));
                }
            }
        }
    }
    Ok(())
}

/// MS uninstallMfg6x verbatim.
pub fn uninstall(ctx: &MfgCtx) -> PR<()> {
    let backups = ctx.game_root.join("_Backups");
    let latest = backups.join("latest-mfg6x-backup.txt");
    let mut dir_str = String::new();
    if file_exists(&latest) {
        dir_str = te(&latest).unwrap_or_default().trim().to_string();
    }
    if dir_str.is_empty() || !Path::new(&dir_str).is_dir() {
        if let Ok(rd) = std::fs::read_dir(&backups) {
            let mut names: Vec<String> = rd
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("Before-MFG6x-"))
                .collect();
            names.sort();
            names.reverse();
            if let Some(first) = names.into_iter().next() {
                dir_str = backups.join(first).to_string_lossy().to_string();
            }
        }
    }
    let manifest_path = if dir_str.is_empty() { PathBuf::new() } else { Path::new(&dir_str).join("backup-manifest.json") };
    if !dir_str.is_empty() && file_exists(&manifest_path) {
        let txt = std::fs::read_to_string(&manifest_path).unwrap_or_default();
        let v: Value = serde_json::from_str(&txt).unwrap_or(Value::Null);
        if let Some(arr) = v.get("backedUp").and_then(|x| x.as_array()) {
            for h in arr.iter().filter_map(|x| x.as_str()) {
                let src = join_rel(Path::new(&dir_str), h);
                let dst = join_rel(ctx.game_root, h);
                if file_exists(&src) {
                    if let Some(parent) = dst.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| super::dlss5::io_p("mkdir", parent, &e))?;
                    }
                    std::fs::copy(&src, &dst).map_err(|e| super::dlss5::io_p("copy", &dst, &e))?;
                }
            }
        }
        if let Some(arr) = v.get("addedFiles").and_then(|x| x.as_array()) {
            for h in arr.iter().filter_map(|x| x.as_str()) {
                let dst = join_rel(ctx.game_root, h);
                rm_force(&dst);
            }
        }
        rm_force(&latest);
    } else {
        rm_force(&ctx.bin_dir.join("renodx-mfgunlock.addon64"));
        rm_force(&ctx.bin_dir.join("MFGAdaUnlock.ini"));
        let reshade = ctx.bin_dir.join("ReShade.ini");
        if file_exists(&reshade) {
            let content = te(&reshade).unwrap_or_default();
            let merged = ie(&content, "RenoDX.MFGUnlock", &[("Enabled".into(), "0".into())]);
            ma(&reshade, &se(&merged))?;
        }
    }
    Ok(())
}
