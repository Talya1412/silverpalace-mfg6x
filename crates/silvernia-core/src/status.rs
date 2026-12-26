use crate::readers::Ctx;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const APP_VERSION: &str = "2.0.0";

fn path_exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}
pub fn file_exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.is_file()).unwrap_or(false)
}
pub fn read_text(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim_start_matches('\u{FEFF}').to_string())
}

pub fn ha(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_sec = false;
    let mut out = None;
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
            in_sec = t[1..t.len() - 1].trim().eq_ignore_ascii_case(section);
            continue;
        }
        if !in_sec {
            continue;
        }
        if let Some(eq) = line.find('=') {
            let k = line[..eq].trim();
            if k.is_empty() || k.starts_with(';') || k.starts_with('#') {
                continue;
            }
            if k.eq_ignore_ascii_case(key) {
                out = Some(line[eq + 1..].trim().to_string());
            }
        }
    }
    out
}

fn default_settings() -> Map<String, Value> {
    serde_json::from_str(r#"{"frameGen":false,"nr":true,"fgEngine":"xess","fgMultiplier":2,"fgDynamic":false,"mfgUnlock":false,"mfgMultiplier":6,"mfgDynamic":true,"osdShow":false,"osdStyle":0,"osdCorner":0,"osdSize":0,"csv":false,"panelKey":"36,0,0,0","reshadeMenuKey":"0,0,0,0","nrToggleKey":"35,0,0,0","fgToggleKey":"0,0,0,0","osdKey":"121,1,0,0","menuKey":"122,1,0,0","presetNextKey":"221,1,0,0","presetPrevKey":"219,1,0,0","compatPanel":false}"#).unwrap()
}

fn parse_reshade_key(v: &str) -> Option<String> {
    let parts: Vec<&str> = v.split(',').collect();
    if parts.len() < 4 {
        return None;
    }
    let mut nums = vec![];
    for p in parts.iter().take(4) {
        nums.push(p.trim().parse::<i64>().ok()?);
    }
    Some(nums.iter().take(4).map(|n| n.to_string()).collect::<Vec<_>>().join(","))
}

pub fn nd_settings_pub(text: Option<&str>) -> Map<String, Value> {
    nd_settings(text)
}

fn nd_settings(text: Option<&str>) -> Map<String, Value> {
    let mut a = default_settings();
    let Some(t) = text else { return a };
    let e = |s: &str, k: &str| ha(t, s, k);
    if let Some(i) = e("RenoDX.DLSS5", "NRFrameGen") {
        a.insert("frameGen".into(), json!(i == "1" || i == "2"));
    }
    if let Some(n) = e("RenoDX.DLSS5", "NeuralUplift") {
        a.insert("nr".into(), json!(n == "1"));
    }
    if let Some(s) = e("RenoDX.DLSS5", "NRFrameGenEngine") {
        a.insert("fgEngine".into(), json!(if s == "0" { "dlssg" } else { "xess" }));
    }
    if let Some(m) = e("RenoDX.DLSS5", "NRFrameGenMultiplier") {
        if m.len() == 1 && ('0'..='4').contains(&m.chars().next().unwrap()) {
            let v = (m.parse::<i64>().unwrap_or(0) + 2).min(4);
            a.insert("fgMultiplier".into(), json!(v));
        }
    }
    a.insert("fgDynamic".into(), json!(false));
    if let Some(o) = e("FGStats", "Show") {
        a.insert("osdShow".into(), json!(o == "1"));
    }
    for (src_key, out_key, max) in [("Style", "osdStyle", 2i64), ("Corner", "osdCorner", 3), ("Size", "osdSize", 4)] {
        if let Some(l) = e("FGStats", src_key) {
            if l.chars().all(|c| c.is_ascii_digit()) && !l.is_empty() {
                a.insert(out_key.into(), json!(l.parse::<i64>().unwrap_or(0).min(max)));
            }
        }
    }
    if let Some(mu) = e("RenoDX.MFGUnlock", "Enabled") {
        a.insert("mfgUnlock".into(), json!(mu == "1"));
    }
    if let Some(mm) = e("RenoDX.MFGUnlock", "ForceMultiplier").or_else(|| e("RenoDX.MFGUnlock", "MaxCount")) {
        if mm.len() == 1 && ('2'..='6').contains(&mm.chars().next().unwrap()) {
            a.insert("mfgMultiplier".into(), json!(mm.parse::<i64>().unwrap_or(6)));
        }
    }
    if let Some(md) = e("RenoDX.MFGUnlock", "DynamicMFG") {
        a.insert("mfgDynamic".into(), json!(md == "1"));
    }
    if let Some(csv) = e("FGStats", "Csv") {
        a.insert("csv".into(), json!(csv == "1"));
    }
    if let Some(k) = e("INPUT", "KeyOverlay").and_then(|v| parse_reshade_key(&v)) {
        a.insert("panelKey".into(), json!(k));
    }
    if let Some(k) = e("RenoDX.DLSS5", "NRReShadeMenuKey").and_then(|v| parse_reshade_key(&v)) {
        a.insert("reshadeMenuKey".into(), json!(k));
    }
    if let Some(k) = e("RenoDX.DLSS5", "NRToggleKey").and_then(|v| parse_reshade_key(&v)) {
        a.insert("nrToggleKey".into(), json!(k));
    }
    if let Some(k) = e("RenoDX.DLSS5", "NRFrameGenKey").and_then(|v| parse_reshade_key(&v)) {
        a.insert("fgToggleKey".into(), json!(k));
    }
    if let Some(k) = e("FGStats", "OsdKey").and_then(|v| parse_reshade_key(&v)) {
        a.insert("osdKey".into(), json!(k));
    }
    if let Some(k) = e("FGStats", "MenuKey").and_then(|v| parse_reshade_key(&v)) {
        a.insert("menuKey".into(), json!(k));
    }
    if let Some(k) = e("INPUT", "KeyNextPreset").and_then(|v| parse_reshade_key(&v)) {
        a.insert("presetNextKey".into(), json!(k));
    }
    if let Some(k) = e("INPUT", "KeyPreviousPreset").and_then(|v| parse_reshade_key(&v)) {
        a.insert("presetPrevKey".into(), json!(k));
    }
    a.insert("compatPanel".into(), json!(e("RenoDX.DLSS5", "NRUiRenderer").map(|v| v == "0").unwrap_or(false)));
    a
}

pub struct GpuInfo {
    pub gpu: String,
    pub name: Option<String>,
    pub tier: Option<String>,
}

pub fn gpu_detect() -> GpuInfo {
    let script = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name + '|' + $_.PNPDeviceID }";
    let out = crate::process::run_powershell_hidden(script, 15000);
    let mut adapters = vec![];
    if let Some(text) = out {
        for line in text.lines() {
            let Some((name, pnp)) = line.split_once('|') else { continue };
            if pnp.is_empty() {
                continue;
            }
            let ven = pnp_hex(pnp, "VEN_");
            let dev = pnp_hex(pnp, "DEV_");
            if let Some(v) = ven {
                adapters.push((v, dev, name.trim().to_string()));
            }
        }
    }
    gpu_classify(adapters)
}

fn pnp_hex(pnp: &str, prefix: &str) -> Option<u32> {
    let up = pnp.to_uppercase();
    let idx = up.find(prefix)?;
    let hex: String = up[idx + prefix.len()..].chars().take(4).collect();
    u32::from_str_radix(&hex, 16).ok()
}

fn gpu_classify(adapters: Vec<(u32, Option<u32>, String)>) -> GpuInfo {
    if adapters.is_empty() {
        return GpuInfo { gpu: "unknown".into(), name: None, tier: None };
    }
    let vendor = |v: u32| match v {
        4318 => "nvidia",
        4098 => "amd",
        32902 => "intel",
        _ => "unknown",
    };
    let prio = |v: u32| match vendor(v) {
        "nvidia" => 3,
        "amd" => 2,
        "intel" => 1,
        _ => 0,
    };
    let mut sorted = adapters.clone();
    sorted.sort_by_key(|(v, _, _)| -prio(*v));
    let primary = sorted[0].clone();
    let gpu = vendor(primary.0).to_string();
    let nvidia: Vec<&(u32, Option<u32>, String)> = adapters.iter().filter(|(v, _, _)| *v == 4318).collect();
    let tier_of = |dev: Option<u32>| -> Option<&'static str> {
        dev.and_then(|d| {
            if (11008..13312).contains(&d) {
                Some("rtx50")
            } else if (7680..11008).contains(&d) {
                Some("rtx2040")
            } else {
                None
            }
        })
    };
    let tiers: Vec<&str> = nvidia.iter().filter_map(|a| tier_of(a.1)).collect();
    let tier = if tiers.contains(&"rtx50") { Some("rtx50".to_string()) } else { tiers.first().map(|s| s.to_string()) };
    let name_dev = if tier.as_deref() == Some("rtx50") {
        nvidia.iter().find(|a| tier_of(a.1) == Some("rtx50")).map(|a| a.2.clone())
    } else {
        Some(primary.2.clone())
    };
    GpuInfo { gpu, name: name_dev.filter(|s| !s.is_empty()), tier }
}

fn profile_for(tier: Option<&str>) -> (Option<String>, i64) {
    match tier {
        Some("rtx50") => (Some("dlssg".into()), 4),
        Some("rtx2040") => (Some("dlssg".into()), 2),
        _ => (None, 2),
    }
}

pub fn dlss5_status(bin_dir: &Path) -> String {
    let record = bin_dir.join("sp-dlss5-install.json");
    if path_exists(&record) {
        if let Some(text) = read_text(&record) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(3) {
                    return "broken".into();
                }
                return if v.get("status").and_then(|x| x.as_str()) == Some("installed") { "installed".into() } else { "uninstalling".into() };
            }
        }
        return "broken".into();
    }
    if path_exists(&bin_dir.join(".sp-dlss5").join("journal.json")) {
        return "interrupted".into();
    }
    "none".into()
}

pub fn sha256_file(p: &Path) -> String {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(p) else { return String::new() };
    let mut ctx = Sha256Simple::new();
    let mut buf = [0u8; 65536];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => ctx.update(&buf[..n]),
            Err(_) => return String::new(),
        }
    }
    ctx.hex()
}

struct Sha256Simple {
    h: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}

impl Sha256Simple {
    fn new() -> Self {
        Sha256Simple { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: vec![], len: 0 }
    }
    fn update(&mut self, data: &[u8]) {
        self.len += data.len() as u64;
        self.buf.extend_from_slice(data);
        while self.buf.len() >= 64 {
            let block: Vec<u8> = self.buf.drain(..64).collect();
            self.compress(&block);
        }
    }
    fn compress(&mut self, block: &[u8]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
            0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
            0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
            0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
            0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
            0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }
    fn hex(mut self) -> String {
        let bitlen = self.len * 8;
        self.update(&[0x80]);
        while self.buf.len() % 64 != 56 {
            self.buf.push(0);
        }
        let mut finalblock = std::mem::take(&mut self.buf);
        finalblock.extend_from_slice(&bitlen.to_be_bytes());
        for chunk in finalblock.chunks(64) {
            self.compress(chunk);
        }
        self.h.iter().map(|x| format!("{:08x}", x)).collect()
    }
}

pub fn resources_dir() -> Option<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(p) = crate::testenv::var("SILVERNIA_RESOURCES") {
        if !p.is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let prod = dir.join("resources");
            if prod.join("silver").is_dir() || cfg!(not(debug_assertions)) {
                return Some(prod);
            }
            // dev worktree: target/<triple>/debug/silvernia.exe -> <repo>/app/resources
            #[cfg(debug_assertions)]
            for anc in dir.ancestors() {
                let cand = anc.join("app").join("resources");
                if cand.join("silver").is_dir() {
                    return Some(cand);
                }
            }
            return Some(prod);
        }
    }
    None
}

fn mfg_status(root: &Path, bin_dir: &Path) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = vec![];
    let mfg_addon = bin_dir.join("renodx-mfgunlock.addon64");
    let nr_addon = bin_dir.join("dlss5-nr.addon64");
    let addon_present = file_exists(&mfg_addon);
    let resources = resources_dir();
    let bundled = resources.as_ref().map(|r| file_exists(&r.join("silver").join("mfg6x").join("SilverPalace").join("Binaries").join("Win64").join("renodx-mfgunlock.addon64"))).unwrap_or(false);
    let has_backup = file_exists(&root.join("_Backups").join("latest-mfg6x-backup.txt"));
    let mut patched = false;
    if addon_present {
        let h = sha256_file(&mfg_addon);
        if h == "87a6141ca3d2f95a734f30c585a32a61b66d0e21f380b413a73807f4a96bf060" {
            if file_exists(&nr_addon) {
                patched = sha256_file(&nr_addon) == "dfb4f167e9fb7e56a3fa9a9637e2469c1fc7fdb08fa06484f8857c7fde06360b";
            } else {
                patched = true;
            }
        }
    }
    let mut ray_tracing = Value::Null;
    let gus = root.join("SilverPalace").join("Saved").join("Config").join("WindowsClient").join("GameUserSettings.ini");
    if file_exists(&gus) {
        if let Some(text) = read_text(&gus) {
            let mut rt = false;
            for line in text.lines() {
                let l = line.trim();
                if l.starts_with("r.RayTracing.EnableinGame") && l.contains("=True") {
                    rt = true;
                }
                if l.starts_with("sg.RayTracingQuality") {
                    if let Some(v) = l.split('=').nth(1) {
                        if v.trim().chars().next().map(|c| c.is_ascii_digit() && c != '0').unwrap_or(false) {
                            rt = true;
                        }
                    }
                }
            }
            ray_tracing = json!(rt);
        }
    }
    let ri = bin_dir.join("ReShade.ini");
    let ei = root.join("SilverPalace").join("Saved").join("Config").join("WindowsClient").join("Engine.ini");
    let g1 = if file_exists(&ri) { read_text(&ri).unwrap_or_default() } else { String::new() };
    let g2 = if file_exists(&ei) { read_text(&ei).unwrap_or_default() } else { String::new() };
    let mut low_latency = false;
    let mut fast_boot = false;
    if !g1.is_empty() && !g2.is_empty() {
        low_latency = ha(&g1, "RenoDX.MFGUnlock", "ReflexModeOverride").as_deref() == Some("3")
            && ha(&g1, "RenoDX.MFGUnlock", "ReflexVrrHeadroomEnabled").as_deref() == Some("1")
            && ha(&g1, "RenoDX.DLSS5", "NRVramBuffering").as_deref() == Some("2")
            && ini_line_is(&g2, "r.D3D12.MaxFrameLatency", "1")
            && ini_line_is(&g2, "r.OneFrameThreadLag", "0");
    }
    if !g2.is_empty() {
        fast_boot = ini_line_is(&g2, "r.ShaderPipelineCache.StartupMode", "3") && ini_line_is(&g2, "s.AsyncLoadingThreadEnabled", "1");
    }
    let helper = resources_dir().map(|r| r.join("silver").join("bin").join("sp-helper.exe"));
    let fast_launch_bundled = helper.map(|h| file_exists(&h)).unwrap_or(false);
    let vi_installed = file_exists(&bin_dir.join("pakchunk99999-ViMod-WindowsClient_99_P.pak")) && file_exists(&bin_dir.join("xinput1_4.dll"));
    let la = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let vi_cache = !la.is_empty()
        && (file_exists(&Path::new(&la).join("SilverPalaceViTools").join("mod_build").join("SilverPalace").join("Binaries").join("Win64").join("pakchunk99999-ViMod-WindowsClient_99_P.pak"))
            || file_exists(&Path::new(&la).join("SilverPalaceManager").join("vimod_stash").join("pakchunk99999-ViMod-WindowsClient_99_P.pak")));
    let vi_app = !la.is_empty() && file_exists(&Path::new(&la).join("Programs").join("SilverPalaceTools Viet Hoa").join("silverpalace-vi-tools.exe"));
    let mut vi_version = String::new();
    if !la.is_empty() {
        if let Some(text) = read_text(&Path::new(&la).join("SilverPalaceViTools").join("config.json")) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                vi_version = v.get("update").and_then(|u| u.get("translation_version")).and_then(|x| x.as_str()).unwrap_or("").to_string();
            }
        }
    }
    let unified = !file_exists(&bin_dir.join("silvernia-hub.addon64")) && !file_exists(&bin_dir.join("fg-stats.addon64"));
    out.push(("mfgAddon".into(), json!(addon_present)));
    out.push(("mfgPatched".into(), json!(patched)));
    out.push(("mfgBundled".into(), json!(bundled)));
    out.push(("mfgHasBackup".into(), json!(has_backup)));
    out.push(("rayTracing".into(), ray_tracing));
    out.push(("lowLatency".into(), json!(low_latency)));
    out.push(("fastBoot".into(), json!(fast_boot)));
    out.push(("fastLaunchBundled".into(), json!(fast_launch_bundled)));
    out.push(("viInstalled".into(), json!(vi_installed)));
    out.push(("viHasCache".into(), json!(vi_cache)));
    out.push(("viHasApp".into(), json!(vi_app)));
    out.push(("viVersion".into(), json!(vi_version)));
    out.push(("unifiedOverlay".into(), json!(unified)));
    out
}

fn ini_line_is(text: &str, key: &str, want: &str) -> bool {
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with(key) {
            if let Some(v) = l.split('=').nth(1) {
                return v.trim() == want;
            }
        }
    }
    false
}

fn freecam_dither(bin_dir: &Path) -> bool {
    let e = bin_dir.join("ue4ss").join("Mods").join("FreeCamDither");
    let mods_txt = bin_dir.join("ue4ss").join("Mods").join("mods.txt");
    let ok = file_exists(&bin_dir.join("dwmapi.dll"))
        && file_exists(&bin_dir.join("ue4ss").join("UE4SS.dll"))
        && file_exists(&e.join("spfc.dll"))
        && (file_exists(&e.join("Scripts").join("main.lua")) || file_exists(&e.join("main.lua")))
        && file_exists(&mods_txt);
    if !ok {
        return false;
    }
    let Some(text) = read_text(&mods_txt) else { return false };
    let mut enabled = false;
    for line in text.lines() {
        let l = line.trim().to_lowercase();
        if l.starts_with("freecamdither") && l.contains(':') {
            let val = l.split(':').nth(1).unwrap_or("").trim().chars().next().unwrap_or('0');
            enabled = val == '1';
        }
    }
    enabled
}

pub fn sp_pick(zh: &str, vi: &str, lang: &str) -> String {
    if lang == "vi" { vi.to_string() } else { zh.to_string() }
}

fn read_memo(ctx: &Ctx, root: &Path) -> Value {
    let cfg = crate::config::load_ctx(ctx);
    let key = root.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    cfg.get("games").and_then(|g| g.get(&key)).cloned().unwrap_or_else(|| json!({}))
}


/// `currentProfile` equivalent — the (engine, maxMultiplier) pair the preset
/// system consults, derived from gpu detection + the active quality tier.
pub fn current_profile(ctx: &Ctx) -> (Option<String>, i64) {
    let gpu = gpu_detect();
    let packs = installed_quality_packs(ctx);
    let tier = active_tier(ctx, gpu.tier.as_deref(), &packs);
    profile_for(tier.as_deref())
}

pub fn toolbox_status(ctx: &Ctx, silver: bool) -> Value {
    let gpu = gpu_detect();
    let cfg = crate::config::load_ctx(ctx);
    let packs = installed_quality_packs(ctx);
    let tier = active_tier(ctx, gpu.tier.as_deref(), &packs);
    let (engine, max_mult) = profile_for(tier.as_deref());
    let modules = list_modules(ctx);
    let mut a = Map::new();
    a.insert("version".into(), json!(APP_VERSION));
    if silver {
        a.insert("mockMode".into(), json!(false));
    }
    a.insert("running".into(), json!(false));
    a.insert("dlss5".into(), json!("none"));
    a.insert("outdated".into(), json!(false));
    a.insert("frameSource".into(), json!(if silver { "dlss5" } else { "optiscaler" }));
    if silver {
        a.insert("reshadeProxy".into(), json!("d3d12.dll"));
        a.insert("freeCamDither".into(), json!(false));
    }
    a.insert("signatureFix".into(), json!(false));
    a.insert("signatureSkipped".into(), json!(false));
    let mut settings = default_settings();
    settings.insert("fgMultiplier".into(), json!(2.min(max_mult)));
    a.insert("settings".into(), Value::Object(settings));
    let mut avail = Map::new();
    avail.insert("dlss5".into(), json!(dlss5_pack_available(ctx, gpu.tier.as_deref())));
    if !silver {
        avail.insert("deblur".into(), json!(false));
        avail.insert("opti".into(), json!(false));
    }
    a.insert("available".into(), Value::Object(avail));
    a.insert("modules".into(), json!(modules));
    a.insert("gpu".into(), json!(gpu.gpu));
    if let Some(n) = &gpu.name {
        a.insert("gpuName".into(), json!(n));
    }
    let mut pack = Map::new();
    if let Some(t) = &gpu.tier {
        pack.insert("detected".into(), json!(t));
    }
    if let Some(t) = &tier {
        pack.insert("active".into(), json!(t));
    }
    let packs_json: Vec<Value> = modules.iter().filter_map(|m| {
        let id = m.get("id")?.as_str()?;
        let t = tier_of_pack(id)?;
        let mut o = Map::new();
        o.insert("tier".into(), json!(t));
        if let Some(v) = m.get("version") {
            o.insert("version".into(), v.clone());
        }
        o.insert("source".into(), m.get("source").cloned().unwrap_or(json!("installed")));
        Some(Value::Object(o))
    }).collect();
    pack.insert("packs".into(), json!(packs_json));
    a.insert("gpuPack".into(), Value::Object(pack));
    if engine.is_none() {
        a.insert("dlss5Engine".into(), json!("xess"));
    } else {
        a.insert("dlss5Engine".into(), json!(engine.clone().unwrap()));
    }
    a.insert("dlss5MaxMultiplier".into(), json!(max_mult));
    let Some(game) = ctx.game.clone() else {
        if silver {
            a.insert("mfgAddon".into(), json!(false));
            a.insert("mfgPatched".into(), json!(false));
            a.insert("mfgBundled".into(), json!(false));
            a.insert("mfgHasBackup".into(), json!(false));
            a.insert("rayTracing".into(), Value::Null);
            a.insert("lowLatency".into(), json!(false));
            a.insert("fastBoot".into(), json!(false));
            a.insert("fastLaunchBundled".into(), json!(false));
            a.insert("viInstalled".into(), json!(false));
            a.insert("viHasCache".into(), json!(false));
            a.insert("viHasApp".into(), json!(false));
            a.insert("viVersion".into(), json!(""));
            a.insert("unifiedOverlay".into(), json!(false));
        }
        return Value::Object(a);
    };
    let root = game.root.clone();
    let bin = game.bin_dir.clone();
    let running = crate::game::game_running();
    let dlss5 = dlss5_status(&bin);
    let reshade_text = read_text(&bin.join("ReShade.ini"));
    let settings = nd_settings(reshade_text.as_deref());
    let mfg = mfg_status(&root, &bin);
    let memo = read_memo(ctx, &root);

    a.insert("running".into(), json!(running));
    a.insert("dlss5".into(), json!(dlss5.clone()));
    let mfg_patched = mfg.iter().find(|(k, _)| k == "mfgPatched").and_then(|(_, v)| v.as_bool()).unwrap_or(false);
    if silver && dlss5 == "installed" && !mfg_patched {
        // `outdated` — live comparison of the install record against the active
        // quality pack, exactly like Electron's status. Any pack/record error
        // means "cannot tell" -> false (Electron's read path catches the same).
        let paths = crate::writes::gfx::orch::GfxPaths::for_user_data(&ctx.user_data);
        let reg = paths.registry();
        let detected = gpu.tier.as_deref();
        let active = crate::writes::gfx::modules::active_tier(&reg, tier.as_deref(), detected).map(|s| s.to_string()).or_else(|| detected.map(|s| s.to_string()));
        if let Some(t) = active {
            if let Ok(store) = crate::writes::gfx::orch::EnvPackStore::load(reg, paths.runtime_dir.clone(), paths.streamline_dir.clone(), &t) {
                let memo_proxy = read_memo(ctx, &root).get("reshadeProxy").and_then(|v| v.as_str()).map(|s| s.to_string());
                let proxy = memo_proxy.unwrap_or_else(|| "d3d12.dll".into());
                let wh = crate::writes::gfx::dlss5::Wh {
                    store: &store,
                    profile: crate::writes::gfx::settings::pt(Some(&t)),
                    proxy,
                };
                let runtime = paths.runtime_dir.clone();
                let streamline = paths.streamline_dir.clone();
                let dirs = crate::writes::gfx::dlss5::Dirs { game_dir: &bin, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
                if let Ok(o) = wh.outdated(&bin, &dirs) {
                    a.insert("outdated".into(), json!(o));
                }
            }
        }
    }
    let frame_source = memo.get("frameSource").and_then(|v| v.as_str()).unwrap_or(if silver { "dlss5" } else { "optiscaler" }).to_string();
    a.insert("frameSource".into(), json!(frame_source));
    if silver {
        let proxy = memo.get("reshadeProxy").and_then(|v| v.as_str()).map(|s| s.to_string())
            .or_else(|| installed_proxy(&bin))
            .unwrap_or_else(|| "d3d12.dll".into());
        a.insert("reshadeProxy".into(), json!(proxy));
        a.insert("freeCamDither".into(), json!(freecam_dither(&bin)));
    }
    a.insert("signatureFix".into(), json!(path_exists(&bin.join(".sp-dlss5-signfix"))));
    a.insert("signatureSkipped".into(), json!(memo.get("signatureRestored").and_then(|v| v.as_bool()).unwrap_or(false)));
    for (k, v) in mfg {
        a.insert(k, v);
    }
    let st = settings;
    let ini_engine = st.get("fgEngine").and_then(|v| v.as_str()).map(|s| s.to_string());
    a.insert("dlss5Engine".into(), json!(engine.clone().or(ini_engine).unwrap_or_else(|| "xess".into())));
    let mut st = st;
    let fm = st.get("fgMultiplier").and_then(|v| v.as_i64()).unwrap_or(2);
    st.insert("fgMultiplier".into(), json!(fm.clamp(2, max_mult)));
    a.insert("settings".into(), Value::Object(st));
    let lang = cfg.get("lang").and_then(|v| v.as_str()).unwrap_or("vi");
    let mut gameobj = Map::new();
    gameobj.insert("exe".into(), json!(game.exe.to_string_lossy()));
    gameobj.insert("dir".into(), json!(root.to_string_lossy()));
    let src_manual = crate::game::session_game_source(&root).as_deref() == Some("manual");
    gameobj.insert("source".into(), json!(if src_manual {
        sp_pick("未知区服 · 手动选择", "Không rõ khu vực · Chọn thủ công", lang)
    } else {
        sp_pick("未知区服 · 上次使用", "Không rõ khu vực · Dùng gần nhất", lang)
    }));
    gameobj.insert("launchVia".into(), json!("launcher"));
    a.insert("game".into(), Value::Object(gameobj));
    if let Some(launcher) = &game.launcher {
        let mut lo = Map::new();
        lo.insert("exe".into(), json!(launcher.to_string_lossy()));
        lo.insert("source".into(), json!(sp_pick("手动选择", "Chọn thủ công", lang)));
        a.insert("launcher".into(), Value::Object(lo));
    }
    Value::Object(a)
}

pub struct SpPackHeader {
    pub id: String,
    pub version: String,
    pub entries: Vec<(String, String)>,
}

pub fn read_sppack_header(path: &Path) -> Option<SpPackHeader> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut magic = [0u8; 12];
    f.read_exact(&mut magic).ok()?;
    if &magic[..8] != b"SPPACK01" {
        return None;
    }
    let len = u32::from_le_bytes([magic[8], magic[9], magic[10], magic[11]]) as usize;
    if !(2..=4 * 1024 * 1024).contains(&len) {
        return None;
    }
    let total = f.metadata().ok()?.len() as usize;
    if 12 + len > total {
        return None;
    }
    f.seek(SeekFrom::Start(12)).ok()?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf).ok()?;
    let v: Value = serde_json::from_slice(&buf).ok()?;
    if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) {
        return None;
    }
    let id = v.get("id")?.as_str()?.to_string();
    let version = v.get("version")?.as_str()?.to_string();
    let mut entries = vec![];
    if let Some(list) = v.get("entries").and_then(|x| x.as_array()) {
        for e in list {
            if let (Some(c), Some(n)) = (e.get("component").and_then(|x| x.as_str()), e.get("name").and_then(|x| x.as_str())) {
                entries.push((c.to_string(), n.to_string()));
            }
        }
    }
    Some(SpPackHeader { id, version, entries })
}

pub fn quality_pack_ids() -> [&'static str; 2] {
    ["quality-rtx50", "quality-rtx2040"]
}

pub fn tier_of_pack(id: &str) -> Option<&'static str> {
    match id {
        "quality-rtx50" => Some("rtx50"),
        "quality-rtx2040" => Some("rtx2040"),
        _ => None,
    }
}

pub fn modules_dir(ctx: &Ctx) -> PathBuf {
    ctx.user_data.join("modules").join("silver")
}

pub fn installed_quality_packs(ctx: &Ctx) -> Vec<(String, String)> {
    let dir = modules_dir(ctx);
    let mut out = vec![];
    for id in quality_pack_ids() {
        let file = dir.join(format!("{}.sppack", id));
        if file_exists(&file) {
            if let Some(h) = read_sppack_header(&file) {
                if h.id == id {
                    out.push((id.to_string(), h.version));
                }
            }
        }
    }
    out
}

pub fn active_tier(ctx: &Ctx, detected: Option<&str>, packs: &[(String, String)]) -> Option<String> {
    let cfg = crate::config::load_ctx(ctx);
    let tiers: Vec<&str> = packs.iter().filter_map(|(id, _)| tier_of_pack(id)).collect();
    if let Some(want) = cfg.get("gpuPack").and_then(|v| v.as_str()) {
        if tiers.contains(&want) {
            return Some(want.to_string());
        }
    }
    if let Some(d) = detected {
        if tiers.contains(&d) {
            return Some(d.to_string());
        }
    }
    tiers.first().map(|s| s.to_string())
}

pub fn dlss5_pack_available(ctx: &Ctx, detected: Option<&str>) -> bool {
    let packs = installed_quality_packs(ctx);
    let Some(tier) = active_tier(ctx, detected, &packs) else { return false };
    let dir = modules_dir(ctx);
    for id in quality_pack_ids() {
        if tier_of_pack(id) == Some(tier.as_str()) {
            let file = dir.join(format!("{}.sppack", id));
            if let Some(h) = read_sppack_header(&file) {
                return h.entries.iter().any(|(c, _)| c == "dlss5");
            }
        }
    }
    false
}

pub fn installed_proxy(bin_dir: &Path) -> Option<String> {
    if dlss5_status(bin_dir) != "installed" {
        return None;
    }
    let text = read_text(&bin_dir.join("sp-dlss5-install.json"))?;
    let v: Value = serde_json::from_str(&text).ok()?;
    for f in v.get("files")?.as_array()? {
        let scope = f.get("scope").and_then(|x| x.as_str()).unwrap_or("");
        let name = f.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if scope == "game" && (name == "dxgi.dll" || name == "d3d12.dll") {
            return Some(name.to_string());
        }
    }
    None
}

fn list_modules(ctx: &Ctx) -> Vec<Value> {
    let dir = modules_dir(ctx);
    installed_quality_packs(ctx)
        .into_iter()
        .map(|(id, version)| {
            let size = std::fs::metadata(dir.join(format!("{}.sppack", id))).map(|m| m.len() as i64).unwrap_or(0);
            json!({"id": id, "version": version, "source": "installed", "size": size})
        })
        .collect()
}

fn classic_defaults() -> Map<String, Value> {
    serde_json::from_str(r#"{"frameGen":true,"nr":true,"fgEngine":"xess","fgMultiplier":2,"fgDynamic":false,"osdShow":false,"osdStyle":0,"osdCorner":0,"osdSize":0,"csv":false,"panelKey":"36,0,0,0","osdKey":"121,1,0,0","menuKey":"122,1,0,0","presetNextKey":"221,1,0,0","presetPrevKey":"219,1,0,0","compatPanel":false}"#).unwrap()
}

fn classic_opti_defaults() -> Map<String, Value> {
    serde_json::from_str(r#"{"frameGen":true,"multiplier":2,"upscaler":"ffx_12","hudFix":false,"hudFixExtended":false,"uiComposition":true,"neuralRendering":true,"nrAfterLoad":true,"showFps":false,"diagnosticLog":false,"menuKey":123,"proxy":"winmm.dll"}"#).unwrap()
}

pub fn classic_modules_dir(ctx: &Ctx) -> PathBuf {
    ctx.user_data.join("modules").join("silver")
}

pub fn classic_packs(ctx: &Ctx) -> Vec<(String, String)> {
    let dir = classic_modules_dir(ctx);
    let mut out = vec![];
    for id in ["quality-rtx50", "quality-rtx2040", "deblur"] {
        let file = dir.join(format!("{}.azpack", id));
        if file_exists(&file) {
            if let Some(h) = read_sppack_header(&file) {
                if h.id == id {
                    out.push((id.to_string(), h.version));
                }
            }
        }
    }
    out
}

fn classic_profile(tier: Option<&str>, pack_has_dlssg: bool) -> (String, i64) {
    match tier {
        Some("rtx50") => {
            if pack_has_dlssg { ("dlssg".into(), 4) } else { ("xess".into(), 2) }
        }
        Some("rtx2040") => ("dlssg".into(), 2),
        _ => ("xess".into(), 2),
    }
}

pub fn classic_status(ctx: &Ctx) -> Value {
    let gpu = gpu_detect();
    let root_cfg = std::fs::read_to_string(ctx.user_data.join("config.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({}));
    let packs = classic_packs(ctx);
    let tiers: Vec<&str> = packs.iter().filter_map(|(id, _)| tier_of_pack(id)).collect();
    let cfg_tier = root_cfg.get("gpuPack").and_then(|v| v.as_str());
    let tier = if let Some(want) = cfg_tier {
        if tiers.contains(&want) { Some(want.to_string()) } else if gpu.tier.as_ref().map(|t| tiers.contains(&t.as_str())).unwrap_or(false) { gpu.tier.clone() } else { tiers.first().map(|s| s.to_string()) }
    } else if gpu.tier.as_ref().map(|t| tiers.contains(&t.as_str())).unwrap_or(false) {
        gpu.tier.clone()
    } else {
        tiers.first().map(|s| s.to_string())
    };
    let pack_has_dlssg = if tier.as_deref() == Some("rtx50") {
        packs.iter().any(|(id, _)| id == "quality-rtx50") && {
            let file = classic_modules_dir(ctx).join("quality-rtx50.azpack");
            read_sppack_header(&file).map(|h| h.entries.iter().any(|(c, n)| c == "streamline" && n == "sl.dlss_g.dll")).unwrap_or(false)
        }
    } else {
        false
    };
    let (engine, max_mult) = classic_profile(tier.as_deref(), pack_has_dlssg);
    let tier_active_dlss5 = tier.as_ref().and_then(|t| {
        let id = match t.as_str() { "rtx50" => "quality-rtx50", "rtx2040" => "quality-rtx2040", _ => return None };
        let file = classic_modules_dir(ctx).join(format!("{}.azpack", id));
        read_sppack_header(&file)
    });
    let dlss5_avail = tier_active_dlss5.as_ref().map(|h| h.entries.iter().any(|(c, _)| c == "dlss5")).unwrap_or(false);
    let opti_avail = tier_active_dlss5.as_ref().map(|h| h.entries.iter().any(|(c, _)| c == "opti")).unwrap_or(false);
    let deblur_avail = packs.iter().any(|(id, _)| id == "deblur");
    let modules: Vec<Value> = packs.iter().map(|(id, version)| json!({"id": id, "version": version, "source": "installed"})).collect();
    let mut a = Map::new();
    a.insert("version".into(), json!(APP_VERSION));
    a.insert("running".into(), json!(false));
    a.insert("dlss5".into(), json!("none"));
    a.insert("outdated".into(), json!(false));
    a.insert("frameSource".into(), json!("optiscaler"));
    a.insert("opti".into(), json!({"installed": false, "recoveryPending": false}));
    a.insert("blur".into(), json!("none"));
    a.insert("signatureFix".into(), json!(false));
    a.insert("signatureSkipped".into(), json!(false));
    a.insert("settings".into(), Value::Object(classic_defaults()));
    a.insert("optiSettings".into(), Value::Object(classic_opti_defaults()));
    a.insert("optiHotkeys".into(), json!({"fps": 33, "fpsCycle": 34, "frameGen": 35, "nr": 120}));
    a.insert("available".into(), json!({"dlss5": dlss5_avail, "deblur": deblur_avail, "opti": opti_avail}));
    a.insert("modules".into(), json!(modules));
    a.insert("gpu".into(), json!(gpu.gpu));
    let mut pack = Map::new();
    if let Some(t) = &gpu.tier {
        pack.insert("detected".into(), json!(t));
    }
    let packs_json: Vec<Value> = packs.iter().filter_map(|(id, version)| {
        let t = tier_of_pack(id)?;
        Some(json!({"tier": t, "version": version, "source": "installed"}))
    }).collect();
    pack.insert("packs".into(), json!(packs_json));
    a.insert("gpuPack".into(), Value::Object(pack));
    a.insert("dlss5Engine".into(), json!(engine));
    a.insert("dlss5MaxMultiplier".into(), json!(max_mult));
    Value::Object(a)
}

pub fn sha256_file_strict(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("open {}: {}", p.display(), e))?;
    let mut ctx = Sha256Simple::new();
    let mut buf = [0u8; 65536];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => ctx.update(&buf[..n]),
            Err(e) => return Err(format!("read {}: {}", p.display(), e)),
        }
    }
    Ok(ctx.hex())
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut ctx = Sha256Simple::new();
    ctx.update(data);
    ctx.hex()
}
