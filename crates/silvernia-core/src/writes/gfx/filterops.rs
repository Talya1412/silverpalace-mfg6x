//! `hQ`/`dQ` filter channel orchestration — the sp:filters:* write surface,
//! ported verbatim from 1.7.6.11. Layered over the engine primitives in
//! filters.rs (nq/us/ja/ca/qe/jt) and the Jd library.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use super::dlss5::{io_p, j, ma, ta, te, P, PR};
use super::filters::{self, FilterPack, SyncOut, UserFiles, FA, JA_OFF, KI, ZI};
use super::orch::{Events, GfxPaths};

pub const CQ: &str = "reshade-filters-user";
const RE: &str = ".azur-preset-request";
const UE: &str = ".azur-filters-live";

pub struct FilterOpsCtx<'a> {
    pub paths: &'a GfxPaths,
    pub host: &'a dyn crate::host::Host,
    pub game_bin_dir: Option<PathBuf>,
    pub game_running: bool,
}

impl<'a> FilterOpsCtx<'a> {
    pub fn user_root(&self) -> PathBuf {
        self.paths.modules_dir.join(CQ)
    }
    fn require_game(&self) -> PR<PathBuf> {
        self.game_bin_dir.clone().ok_or_else(|| {
            P::new("invalid-path", "请先在首页选择《白银之城》的游戏位置。", "Hãy chọn thư mục game Silver Palace ở trang Chơi trước.")
        })
    }
}

fn sync_value(out: &SyncOut) -> Value {
    json!({"copied": out.copied, "removed": out.removed, "kept": out.kept, "movedAside": out.moved_aside})
}

fn lock_err_or(f: impl FnOnce() -> PR<Value>, bin_dir: &Path) -> PR<Value> {
    let lock = super::orch::GameLock::acquire(bin_dir)?;
    let r = f();
    lock.release();
    r
}

/// `hQ.sync` — requireGame + LA + syncIn; returns the SyncOut object verbatim.
pub fn sync(ctx: &FilterOpsCtx, ev: &Events) -> PR<Value> {
    let bin = ctx.require_game()?;
    if ctx.game_running {
        return Err(super::orch::game_running_err());
    }
    lock_err_or(
        || {
            let user = filters::scan_user_files(&ctx.user_root());
            let pack = filters::library_read(&ctx.paths.modules_dir);
            let deps = filters::FilterDeps { addon_src: None, modules_dir: &ctx.paths.modules_dir, user: &user };
            let out = filters::sync_in(&bin, pack.as_ref(), &deps, ev)?;
            Ok(sync_value(&out))
        },
        &bin,
    )
}

/// `hQ.apply` — non-live path verbatim; running games take the live path which
/// refuses with the exact text when no live plugin is present (Ho undefined).
pub fn apply(ctx: &FilterOpsCtx, ev: &Events, preset: &str) -> PR<Value> {
    let bin = ctx.require_game()?;
    if ctx.game_running {
        return apply_live(ctx, ev, &bin, preset);
    }
    lock_err_or(
        || {
            let pack = filters::library_read(&ctx.paths.modules_dir);
            let manifest = filters::qe(&bin).ok().flatten();
            let ini_live = te(&bin.join("ReShade.ini")).map(|t| filters::tr(&t)).unwrap_or(false);
            let need_sync = match &pack {
                Some(p) => !filters::oa(p, manifest.as_ref()) || !ini_live,
                None => preset.starts_with("User/")
                    && manifest
                        .as_ref()
                        .and_then(|m| m.get("user"))
                        .and_then(|u| u.as_object())
                        .and_then(|u| u.get(&format!("Presets/{}", preset)))
                        .is_none(),
            };
            if need_sync {
                let user = filters::scan_user_files(&ctx.user_root());
                let deps = filters::FilterDeps { addon_src: None, modules_dir: &ctx.paths.modules_dir, user: &user };
                filters::sync_in(&bin, pack.as_ref(), &deps, ev)?;
            }
            filters::us(&bin, preset)?;
            Ok(Value::Null)
        },
        &bin,
    )?;
    let pack = filters::library_read(&ctx.paths.modules_dir);
    let lbl = label_pub(pack.as_ref(), preset);
    if preset == JA_OFF {
        ev.log("已关闭 ReShade 滤镜。", "Đã tắt bộ lọc ReShade.");
    } else {
        ev.log(
            &format!("已应用滤镜「{}」，下次启动游戏生效。", lbl.0),
            &format!("Đã áp dụng bộ lọc “{}” (có hiệu lực từ lần mở game tới).", lbl.1),
        );
    }
    Ok(Value::Null)
}

/// `zE` — the ini-relative preset path written to the request file.
fn ze_rel(preset: &str) -> String {
    format!(".\\{}\\Presets\\{}", FA, preset.replace("/", "\\"))
}

/// `Ho` — read the live marker; alive-pid checking is the platform probe.
fn ho(bin_dir: &Path) -> Option<(u32, Option<String>)> {
    let text = std::fs::read_to_string(bin_dir.join(FA).join(UE)).ok()?;
    let mut it = text.splitn(2, |c| c == '\r' || c == '\n');
    let pid: u32 = it.next()?.trim().parse().ok()?;
    if pid == 0 {
        return None;
    }
    let rest = it.next().unwrap_or("").trim_matches(|c| c == '\r' || c == '\n');
    let ye_like = |v: &str| -> Option<String> {
        let norm = v.replace('/', "\\");
        let prefix = format!(".\\{}\\Presets\\", FA);
        if !norm.to_lowercase().starts_with(&prefix.to_lowercase()) {
            return None;
        }
        Some(norm[prefix.len()..].replace("\\", "/"))
    };
    let preset = if rest.is_empty() { None } else { ye_like(rest) };
    Some((pid, preset))
}

fn apply_live(ctx: &FilterOpsCtx, ev: &Events, bin: &Path, preset: &str) -> PR<Value> {
    if ho(bin).is_none() {
        // verbatim refusal incl. the key names from nt()
        let ini = te(&bin.join("ReShade.ini")).unwrap_or_default();
        let key = |sec: &str, k: &str, def: &str| -> String {
            super::settings::ha(&ini, sec, k).unwrap_or_else(|| def.to_string())
        };
        let fmt = |v: &str| -> String {
            v.split(',').next().and_then(|x| x.trim().parse::<u32>().ok()).map(|vk| crate::writes::gfx::keyfmt::key_name(vk)).unwrap_or_else(|| "0".to_string())
        };
        let next = fmt(&key("INPUT", "KeyNextPreset", "221,1,0,0"));
        let prev = fmt(&key("INPUT", "KeyPreviousPreset", "219,1,0,0"));
        let panel = fmt(&key("INPUT", "KeyOverlay", "36,0,0,0"));
        let _ = ctx;
        return Err(P::new(
            "game-running",
            format!("这次游戏启动时还没有滤镜切换插件，所以不能在这里直接切换；重启一次游戏后就可以了。现在可以在游戏里按 {} / {} 切换下一个 / 上一个预设，或按 {} 打开 ReShade 面板从顶部列表选。", next, prev, panel),
            format!("Phiên chơi này mở trước khi cài plugin chuyển bộ lọc nên chưa đổi trực tiếp tại đây được. Tạm thời hãy bấm {} / {} trong game (hoặc mở ReShade bằng {}), rồi khởi động lại game một lần để dùng tính năng đổi nhanh.", next, prev, panel),
        ));
    }
    // live path with a real addon — not reachable in the harness (the marker is
    // only written by the in-game addon); implement the file-protocol portion.
    let preset_file = j(&bin.join(FA).join("Presets"), preset)?;
    if preset == JA_OFF && !preset_file.exists() {
        ma(&preset_file, "Techniques=\r\nTechniqueSorting=\r\n")?;
    } else if !preset_file.exists() {
        return Err(P::new("state", "游戏里还没有这个预设（游戏运行时不能复制滤镜）。退出游戏后点「同步到游戏」，再选它。", "Cấu hình này chưa có trong game (không chép được khi game đang chạy). Hãy thoát game, nhấn Đồng bộ rồi chọn lại."));
    }
    let stamp = format!("{}-{:x}", chrono::Utc::now().timestamp_millis(), std::process::id());
    ma(&bin.join(FA).join(RE), &format!("{} {}", stamp, ze_rel(preset)))?;
    if let Ok(Some(mut m)) = filters::qe(bin) {
        if preset == JA_OFF {
            if let Some(h) = ta(&preset_file) {
                super::filters::manifest_files_insert(&mut m, &format!("Presets/{}", JA_OFF), &h);
            }
        }
        super::filters::manifest_set_preset(&mut m, preset);
        filters::jt(bin, &m)?;
    }
    let pack = filters::library_read(&ctx.paths.modules_dir);
    let lbl = label_pub(pack.as_ref(), preset);
    ev.log(
        &format!("已发送到游戏：「{}」会在游戏画面刷新时切换（游戏最小化时要等回到游戏）。", lbl.0),
        &format!("Đã gửi lệnh: “{}” sẽ áp dụng ở khung hình kế tiếp.", lbl.1),
    );
    Ok(Value::Null)
}

/// expose label for other modules — mirrors the private label() in filters.rs.
pub fn label_pub(pack: Option<&FilterPack>, preset: &str) -> (String, String) {
    if preset == JA_OFF {
        return ("关闭滤镜".to_string(), "Off".to_string());
    }
    let base = preset.rsplit('/').next().unwrap_or(preset);
    let q = base.strip_suffix(".ini").or_else(|| base.strip_suffix(".INI")).unwrap_or(base).to_string();
    if !preset.starts_with("User/") {
        if let Some(p) = pack {
            if let Some(meta) = pack_meta_pub(p) {
                if let Some(t) = meta.get("presets").and_then(|x| x.as_object()).and_then(|x| x.get(preset)).and_then(|x| x.get("title")) {
                    let zh = t.get("zh").and_then(|x| x.as_str()).unwrap_or_default();
                    let en = t.get("en").and_then(|x| x.as_str()).unwrap_or_default();
                    if !zh.is_empty() && !en.is_empty() {
                        return (zh.to_string(), en.to_string());
                    }
                }
            }
        }
    }
    (q.clone(), q)
}

fn pack_meta_pub(pack: &FilterPack) -> Option<Value> {
    if !pack.files.iter().any(|(n, _)| n == "filters.json") {
        return None;
    }
    let text = std::fs::read_to_string(pack.root.join("filters.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) {
        return None;
    }
    Some(v)
}

/// `hQ.importPack` + `installFile` — verbatim ext check, library install with
/// progress, completion log, then syncIfStopped.
pub fn import_pack(ctx: &FilterOpsCtx, ev: &Events, path: &str) -> PR<Value> {
    let lower = path.to_lowercase();
    if !(lower.ends_with(".sppack") || lower.ends_with(".sppatch")) {
        return Err(P::new("invalid-path", "请选择滤镜包文件（.sppack 或 .sppatch）。", "Hãy chọn tệp gói bộ lọc (.sppack hoặc .sppatch)."));
    }
    install_file(ctx, ev, Path::new(path), false)
}

pub fn install_file(ctx: &FilterOpsCtx, ev: &Events, path: &Path, move_source: bool) -> PR<Value> {
    let r = {
        let mut prog = |d: usize, tt: usize| {
            ev.progress_module(d as u64, tt as u64, "正在校验并解压滤镜包…", "Đang kiểm tra và giải nén gói bộ lọc…");
        };
        filters::library_install(&ctx.paths.modules_dir, path, move_source, &mut prog)?
    };
    ev.progress_reset("module");
    let (version, edition, patch) = (r.0, r.1, r.2);
    let full_mark = if edition.as_deref() == Some("full") { "（完整版）" } else { "" };
    let full_mark_en = if edition.as_deref() == Some("full") { " (bản đầy đủ)" } else { "" };
    let patch_mark = if patch { "（增量补丁，仅下载变动文件）" } else { "" };
    let patch_mark_en = if patch { " (bản vá)" } else { "" };
    ev.log(
        &format!("已安装滤镜包 v{}{}{}。", version, full_mark, patch_mark),
        &format!("Đã cài gói bộ lọc v{}{}{}.", version, full_mark_en, patch_mark_en),
    );
    sync_if_stopped(ctx, ev)?;
    Ok(Value::Null)
}

/// `hQ.syncIfStopped` — when a game is chosen and not running, sync; when
/// running, log the verbatim hint and return.
pub fn sync_if_stopped(ctx: &FilterOpsCtx, ev: &Events) -> PR<()> {
    let Some(_) = ctx.game_bin_dir.clone() else { return Ok(()) };
    if ctx.game_running {
        ev.log("游戏正在运行，滤镜会在退出游戏后点「同步到游戏」时复制进去。", "Game đang chạy — thoát game rồi nhấn Đồng bộ để chép bộ lọc vào.");
        return Ok(());
    }
    sync(ctx, ev)?;
    Ok(())
}

/// `hQ.removePack` — remove the library pack; verbatim log.
pub fn remove_pack(ctx: &FilterOpsCtx, ev: &Events) -> PR<Value> {
    filters::library_remove(&ctx.paths.modules_dir)?;
    ev.log(
        "已删除工具箱里的滤镜包。已经同步进游戏的滤镜仍在，可在「恢复与卸载」里移除。",
        "Đã gỡ gói bộ lọc khỏi launcher (bộ lọc đã chép vào game vẫn giữ nguyên; dùng Khôi phục để gỡ hẳn).",
    );
    Ok(Value::Null)
}

// ---------- the `dQ` user store ----------

fn xt_valid(name: &str) -> bool {
    name.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && !seg.chars().any(|c| "<>:\"|?*\\".contains(c) || (c as u32) < 32)
            && seg.chars().count() <= 120
    })
}

fn ct_cover(name: &str) -> String {
    let stripped = name.strip_suffix(".ini").or_else(|| name.strip_suffix(".INI")).unwrap_or(name);
    stripped.replace('/', "__")
}

fn wa(p: &Path) -> PR<()> {
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_p("unlink", p, &e)),
    }
}

/// `dQ.removePreset` — delete the preset file and every cover variant.
pub fn user_remove_preset(user_root: &Path, name: &str) -> PR<()> {
    if !xt_valid(name) || name.contains('/') {
        return Err(P::new("invalid-path", "无效的预设名。", "Tên cấu hình không hợp lệ."));
    }
    let p = j(&user_root.join("Presets"), name)?;
    wa(&p)?;
    let stem = name.strip_suffix(".ini").or_else(|| name.strip_suffix(".INI")).unwrap_or(name);
    for variant in [name.to_string(), format!("{}.dlss5.ini", stem), format!("{}.orig.ini", stem), format!("{}.base_dlss5.ini", stem)] {
        let _ = user_set_cover(user_root, &format!("User/{}", variant), None);
    }
    Ok(())
}

const COVER_EXTS: [&str; 3] = [".webp", ".png", ".jpg"];
const LO_MAX: usize = 1024 * 1024;

/// `dQ.setCover` — remove all existing covers; when data is Some, validate the
/// data-url and write the new cover atomically.
pub fn user_set_cover(user_root: &Path, preset: &str, data: Option<&str>) -> PR<()> {
    if !xt_valid(&ct_cover(preset)) {
        return Err(P::new("invalid-path", "无效的预设名。", "Tên cấu hình không hợp lệ."));
    }
    let covers = user_root.join("Covers");
    for ext in COVER_EXTS {
        let _ = std::fs::remove_file(covers.join(format!("{}{}", ct_cover(preset), ext)));
    }
    let Some(data) = data else { return Ok(()) };
    let prefixes = [("data:image/webp;base64,", "webp"), ("data:image/png;base64,", "png"), ("data:image/jpeg;base64,", "jpeg")];
    let mut found: Option<(&str, &str)> = None;
    for (pfx, mime) in prefixes {
        if data.len() >= pfx.len() && data[..pfx.len()].eq_ignore_ascii_case(pfx) {
            found = Some((mime, &data[pfx.len()..]));
            break;
        }
    }
    let Some((mime, b64)) = found else {
        return Err(P::new("unsupported", "只支持 WebP、PNG 或 JPEG 图片。", "Chỉ hỗ trợ ảnh WebP, PNG hoặc JPEG."));
    };
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| P::new("unsupported", "只支持 WebP、PNG 或 JPEG 图片。", "Chỉ hỗ trợ ảnh WebP, PNG hoặc JPEG."))?;
    if bytes.len() > LO_MAX {
        return Err(P::new("unsupported", "图片太大了（超过 1 MB）。", "Ảnh quá lớn (vượt quá 1 MB)."));
    }
    let ext = if mime == "jpeg" { "jpg" } else { mime };
    let dest = covers.join(format!("{}.{}", ct_cover(preset), ext));
    let _ = std::fs::create_dir_all(&covers);
    crate::writes::gfx::dlss5::ma_bytes(&dest, &bytes)?;
    Ok(())
}

/// `hQ.removeUserPreset` — zod regex then dQ.removePreset + syncIfStopped.
pub fn remove_user_preset(ctx: &FilterOpsCtx, ev: &Events, arg: &str) -> PR<Value> {
    let ok = {
        let rest = if arg.len() >= 5 && arg[..5].eq_ignore_ascii_case("user/") { Some(&arg[5..]) } else { None };
        match rest {
            Some(r) => !r.contains('/') && r.len() > 4 && r.to_lowercase().ends_with(".ini"),
            None => false,
        }
    };
    if !ok {
        return Err(P::new("validation", "invalid string", "invalid string"));
    }
    let name = &arg[5..];
    user_remove_preset(&ctx.user_root(), name)?;
    let _ = sync_if_stopped(ctx, ev);
    Ok(Value::Null)
}

/// `hQ.setCover` — passthrough to dQ.
pub fn set_cover(ctx: &FilterOpsCtx, preset: &str, data: Option<&str>) -> PR<Value> {
    user_set_cover(&ctx.user_root(), preset, data)?;
    Ok(Value::Null)
}

/// `hQ.openFolder` — open the user or game presets folder via host.
pub fn open_folder(ctx: &FilterOpsCtx, which: &str) -> PR<Value> {
    let dir = if which == "user" { ctx.user_root() } else { ctx.require_game()?.join(FA).join("Presets") };
    let _ = std::fs::create_dir_all(&dir);
    ctx.host
        .open_target(&crate::host::OpenTarget { kind: crate::host::OpenTargetKind::OpenFolder, path: dir })
        .map_err(|e| P::new("io", format!("无法打开：{}", e), format!("Không mở được: {}", e)))?;
    Ok(Value::Null)
}

// ---------- dQ.import ----------

const SHADER_EXTS: [&str; 4] = [".fx", ".fxh", ".h", ".hlsl"];
const TEX_EXTS: [&str; 7] = [".png", ".jpg", ".jpeg", ".dds", ".bmp", ".tga", ".cube"];
const WQ_MAX: u64 = 2 * 1024 * 1024 * 1024;

pub struct ImportOut {
    pub presets: Vec<String>,
    pub shaders: usize,
    pub textures: usize,
    pub conflicts: Vec<String>,
    pub missing: Vec<String>,
}

/// `Vr` — verbatim: split the root-relative path into segments, find the LAST
/// occurrence of the anchor segment (case-insensitive, excluding the final
/// filename segment), return everything after it joined with '/'; None when the
/// anchor does not appear.
fn vr(file: &Path, root: &Path, anchor: &str) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?;
    let segs: Vec<String> = rel.iter().map(|x| x.to_string_lossy().into_owned()).collect();
    if segs.len() < 2 {
        return None;
    }
    let lower: Vec<String> = segs.iter().map(|x| x.to_lowercase()).collect();
    let anch = anchor.to_lowercase();
    let mut idx: Option<usize> = None;
    for i in 0..segs.len() - 1 {
        if lower[i] == anch {
            idx = Some(i);
        }
    }
    let n = idx?;
    let out = segs[n + 1..].join("/");
    if out.is_empty() { None } else { Some(out) }
}

fn shader_names(user_root: &Path) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for f in filters::pe(&user_root.join("Shaders")) {
        if let Some(n) = f.file_name() {
            out.insert(n.to_string_lossy().to_lowercase());
        }
    }
    out
}

fn copy_verified(src: &Path, dest: &Path) -> PR<()> {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = dest.with_file_name(format!(".{}.copy-tmp", dest.file_name().and_then(|x| x.to_str()).unwrap_or("f")));
    let r = (|| -> PR<()> {
        std::fs::copy(src, &tmp).map_err(|e| io_p("copy", dest, &e))?;
        let want = ta(src);
        if ta(&tmp) != want {
            return Err(P::new("integrity", "复制后校验失败，未写入。", "Kiểm tra toàn vẹn tệp thất bại nên chưa ghi dữ liệu."));
        }
        std::fs::rename(&tmp, dest).map_err(|e| io_p("rename", dest, &e))?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&tmp);
    r
}

/// `QE` — parse the Techniques= line into (name, file?) pairs.
pub fn qe_techniques(text: &str) -> Vec<(String, Option<String>)> {
    let text = text.trim_start_matches('\u{feff}');
    for line in text.split(|c| c == '\r' || c == '\n') {
        let t = line.trim();
        if t.starts_with('[') {
            break;
        }
        if t.len() > 10 && t[..10].eq_ignore_ascii_case("techniques") {
            let rest = &t[10..];
            if let Some(stripped) = rest.strip_prefix('=') {
                return stripped
                    .split(',')
                    .map(|x| x.trim())
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        if let Some(at) = x.rfind('@') {
                            if at > 0 {
                                return (x[..at].to_string(), Some(x[at + 1..].to_string()));
                            }
                        }
                        (x.to_string(), None)
                    })
                    .collect();
            }
        }
    }
    Vec::new()
}

fn extract_archive(archiver: &Path, archive: &Path, dest: &Path) -> PR<()> {
    let mut args: Vec<String> = vec!["x".into(), "-y".into(), "-bd".into(), "-bb0".into(), "-sccUTF-8".into(), format!("-o{}", dest.display())];
    if archive.to_string_lossy().to_lowercase().ends_with(".zip") {
        args.push("-mcp=936".into());
    }
    args.push("--".into());
    args.push(archive.to_string_lossy().to_string());
    let out = std::process::Command::new(archiver).args(&args).output().map_err(|e| io_p("exec", archiver, &e))?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let mut tail_lines: Vec<&str> = text.trim().lines().collect();
    let tail = tail_lines.split_off(tail_lines.len().saturating_sub(2)).join(" ");
    let tail: String = tail.chars().take(200).collect();
    let low = text.to_lowercase();
    let code = out.status.code().unwrap_or(-1);
    if low.contains("wrong password") || low.contains("encrypted") {
        Err(P::new("unsupported", "这个压缩包有密码，请先用 7-Zip 手动解压，再把解压出的文件夹拖进来。", "Tệp nén có đặt mật khẩu. Hãy giải nén bằng 7-Zip trước rồi kéo thư mục vào."))
    } else if low.contains("can not open") || low.contains("cannot open") || low.contains("can't open") || low.contains("is not archive") {
        Err(P::new("unsupported", "无法识别这个压缩包（可能已损坏或不是 zip / 7z / rar）。", "Không đọc được tệp nén (tệp hỏng hoặc không phải ZIP / 7Z / RAR)."))
    } else {
        Err(P::new("io", format!("解压失败（7-Zip 退出码 {}）：{}", code, tail), format!("Giải nén thất bại (mã lỗi 7-Zip {}): {}", code, tail)))
    }
}

/// `dQ.import` — import presets/shaders/textures from files or folders.
pub fn user_import(user_root: &Path, inputs: &[String], pack_shader_hashes: &Map<String, Value>, extract: Option<&Path>) -> PR<ImportOut> {
    let mut out = ImportOut { presets: Vec::new(), shaders: 0, textures: 0, conflicts: Vec::new(), missing: Vec::new() };
    let mut temp_dirs: Vec<PathBuf> = Vec::new();
    let result = (|| -> PR<()> {
        let mut sources: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for input in inputs {
            let p = Path::new(input);
            if p.is_dir() {
                sources.push((p.to_path_buf(), filters::pe(p)));
            } else if input.to_lowercase().ends_with(".zip") || input.to_lowercase().ends_with(".7z") || input.to_lowercase().ends_with(".rar") {
                let Some(arch) = extract else {
                    return Err(P::new("unsupported", "这里不能解压压缩包，请先解压再导入。", "Chưa hỗ trợ giải nén tại đây — hãy giải nén tệp trước rồi nhập thư mục."));
                };
                let tmp = std::env::temp_dir().join(format!("sp-filters-{}{:x}", std::process::id(), chrono::Utc::now().timestamp_millis()));
                let _ = std::fs::remove_dir_all(&tmp);
                std::fs::create_dir_all(&tmp).map_err(|e| io_p("mkdir", &tmp, &e))?;
                temp_dirs.push(tmp.clone());
                extract_archive(arch, p, &tmp)?;
                sources.push((tmp.clone(), filters::pe(&tmp)));
            } else if p.is_file() {
                let dir = p.parent().map(|x| x.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
                sources.push((dir, vec![p.to_path_buf()]));
            }
        }
        let mut total: u64 = 0;
        for (_, files) in &sources {
            for f in files {
                total += std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            }
        }
        if total > WQ_MAX {
            return Err(P::new("unsupported", "要导入的文件太大（超过 2 GB）。", "Dung lượng tệp nhập quá lớn (vượt quá 2 GB)."));
        }
        let mut preset_inis: Vec<(PathBuf, String)> = Vec::new();
        for (root, files) in &sources {
            for f in files {
                let ext = f.extension().and_then(|x| x.to_str()).map(|x| format!(".{}", x.to_lowercase())).unwrap_or_default();
                let base = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if ext == ".ini" {
                    if base.eq_ignore_ascii_case("reshade.ini") || std::fs::metadata(f).map(|m| m.len()).unwrap_or(0) > 1024 * 1024 {
                        continue;
                    }
                    let text = std::fs::read_to_string(f).map_err(|e| io_p("read", f, &e))?.trim_start_matches('\u{feff}').to_string();
                    let has_techniques = text.lines().any(|l| {
                        let lt = l.trim_start();
                        lt.len() >= 10 && lt[..10].eq_ignore_ascii_case("techniques") && lt[10..].trim_start().starts_with('=')
                    });
                    if has_techniques && xt_valid(&base) {
                        preset_inis.push((f.clone(), text));
                    }
                    continue;
                }
                if SHADER_EXTS.contains(&ext.as_str()) {
                    let rel = vr(f, root, "Shaders").or_else(|| if base.is_empty() { None } else { Some(base.clone()) });
                    let Some(rel) = rel.filter(|x| xt_valid(x)) else { continue };
                    let lower_base = base.to_lowercase();
                    if let Some(existing) = pack_shader_hashes.get(&lower_base).and_then(|x| x.as_str()) {
                        let fh = ta(f).unwrap_or_default();
                        if existing != fh && !out.conflicts.contains(&base) {
                            out.conflicts.push(base.clone());
                        }
                        continue;
                    }
                    let dest = j(&user_root.join("Shaders"), &rel)?;
                    copy_verified(f, &dest)?;
                    out.shaders += 1;
                    continue;
                }
                if TEX_EXTS.contains(&ext.as_str()) {
                    let Some(rel) = vr(f, root, "Textures").filter(|x| xt_valid(x)) else { continue };
                    let dest = j(&user_root.join("Textures"), &rel)?;
                    copy_verified(f, &dest)?;
                    out.textures += 1;
                    continue;
                }
            }
        }
        if preset_inis.is_empty() && out.shaders == 0 && out.textures == 0 {
            return Err(P::new("unsupported", "没有找到 ReShade 预设（带 Techniques= 的 .ini）或着色器。", "Không tìm thấy cấu hình ReShade (.ini có Techniques=) hoặc shader nào."));
        }
        let _ = std::fs::create_dir_all(user_root.join("Presets"));
        for (f, _) in &preset_inis {
            let base = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            let dest = j(&user_root.join("Presets"), &base)?;
            copy_verified(f, &dest)?;
            out.presets.push(base);
        }
        let user_shaders = shader_names(user_root);
        for (_, text) in &preset_inis {
            for (_, file) in qe_techniques(text) {
                if let Some(file) = file {
                    let fl = file.to_lowercase();
                    if pack_shader_hashes.get(&fl).is_none() && !user_shaders.contains(&fl) && !out.missing.contains(&file) {
                        out.missing.push(file);
                    }
                }
            }
        }
        Ok(())
    })();
    for t in &temp_dirs {
        let _ = std::fs::remove_dir_all(t);
    }
    result?;
    Ok(out)
}

/// `hQ.importPresets` — dQ.import + log + syncIfStopped; returns the counts object.
pub fn import_presets(ctx: &FilterOpsCtx, ev: &Events, inputs: &[String]) -> PR<Value> {
    let pack = filters::library_read(&ctx.paths.modules_dir);
    let mut shader_hashes = Map::new();
    if let Some(p) = &pack {
        for (n, h) in &p.files {
            if n.starts_with("Shaders/") {
                if let Some(base) = n.rsplit('/').next() {
                    shader_hashes.insert(base.to_lowercase(), json!(h));
                }
            }
        }
    }
    let archiver = archiver_path(ctx);
    let out = user_import(&ctx.user_root(), inputs, &shader_hashes, archiver.as_deref())?;
    ev.log(
        &format!("已导入 {} 个预设、{} 个着色器、{} 张纹理。", out.presets.len(), out.shaders, out.textures),
        &format!("Đã nhập {} cấu hình, {} shader và {} texture.", out.presets.len(), out.shaders, out.textures),
    );
    if let Err(e) = sync_if_stopped(ctx, ev) {
        ev.log(
            &format!("导入的滤镜还没同步进游戏：{}", e.zh),
            &format!("Bộ lọc vừa nhập chưa chép vào game: {}", e.en),
        );
    }
    Ok(json!({"presets": out.presets, "shaders": out.shaders, "textures": out.textures, "conflicts": out.conflicts, "missing": out.missing}))
}

fn archiver_path(ctx: &FilterOpsCtx) -> Option<PathBuf> {
    let cand = ctx.paths.resources_dir.join("archiver").join("7z.exe");
    if cand.exists() { Some(cand) } else { None }
}

/// `hQ.openNetdisk` — the quark share link, opened through the host.
pub fn open_netdisk(ctx: &FilterOpsCtx) -> PR<Value> {
    let link = filters_netdisk_link();
    let _ = ctx.host.open_url(&link);
    Ok(Value::Null)
}

/// `hQ.browsePack` — host picker then importPack.
pub fn browse_pack(ctx: &FilterOpsCtx, ev: &Events) -> PR<Value> {
    let picked = ctx
        .host
        .pick(&crate::host::PickOptions {
            title: "选择滤镜包（.sppack 或 .sppatch）".into(),
            filters: vec![("Silver Palace filter pack".into(), vec!["sppack".into(), "sppatch".into()])],
            default_path: None,
            multi: false,
            directory: false,
        })
        .map_err(|e| P::new("io", format!("{}", e), format!("{}", e)))?;
    let Some(paths) = picked else { return Ok(Value::Null) };
    let Some(first) = paths.first() else { return Ok(Value::Null) };
    import_pack(ctx, ev, &first.to_string_lossy())
}

/// filters netdisk link — catalog filters offers are only populated after a
/// check() call in-session; absent that both sides fall back to the shared
/// quark url (the only one in the binary).
fn filters_netdisk_link() -> String {
    "https://pan.quark.cn/s/cd3dd239f4df".to_string()
}
