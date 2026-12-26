//! Orchestration-level tests for install_locked / restore_locked / recover_locked
//! against synthetic .sppack quality packs and a recording host.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use silvernia_core::host::RecordingHost;
use silvernia_core::writes::gfx::install::{install_locked, recover_locked, restore_locked, InstallCtx, RestoreOpts};
use silvernia_core::writes::gfx::modules::write_sppack;
use silvernia_core::writes::gfx::orch::{Events, GfxPaths, MsConfig};

fn unique_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!("sln-orch-{}-{}-{}", tag, std::process::id(), CTR.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn pack_entries() -> Vec<(&'static str, &'static str, &'static [u8])> {
    vec![
        ("dlss5", "game/dxgi.dll", b"proxy"),
        ("dlss5", "game/nvngx_dlssnr.dll", b"nvngx"),
        ("dlss5", "game/fg-stats.addon64", b"fg"),
        ("dlss5", "game/dlss5-nr.addon64", b"nr"),
        ("dlss5", "game/ReShade.ini", b"[GENERAL]\nEffectSearchPaths=.\\reshade-shaders\\Shaders\n\n[RenoDX.DLSS5]\nNRFrameGen=1\n\n[FGStats]\n\n[INPUT]\n"),
        ("dlss5", "runtime/libxess_fg.dll", b"xess"),
        ("dlss5", "runtime/libxell.dll", b"xell"),
    ]
}

struct Fixture {
    base: PathBuf,
    user_data: PathBuf,
    resources: PathBuf,
    bin_dir: PathBuf,
    game_root: PathBuf,
    paths: GfxPaths,
}

fn fixture(tag: &str) -> Fixture {
    let base = unique_dir(tag);
    let user_data = base.join("userData");
    let resources = base.join("resources").join("silver");
    let modules = user_data.join("modules").join("silver");
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::create_dir_all(&resources).unwrap();
    // install the quality pack into the registry
    let src = base.join("quality-rtx2040.sppack");
    write_sppack(&src, "sp-module", "quality-rtx2040", "1.0.0", &pack_entries());
    std::fs::copy(&src, modules.join("quality-rtx2040.sppack")).unwrap();
    // game tree
    let game_root = base.join("game-root");
    let bin_dir = game_root.join("Binaries").join("Win64");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let runtime = base.join("la").join("DLSS5-NR").join("runtime").join("intel").join("xess-3.0.2");
    let streamline = base.join("la").join("DLSS5-NR").join("runtime").join("streamline").join("2.14.16");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::create_dir_all(&streamline).unwrap();
    let paths = GfxPaths {
        modules_dir: modules,
        data_dir: user_data.join("silver"),
        resources_dir: resources.clone(),
        runtime_dir: runtime,
        streamline_dir: streamline,
        stage_dir: None,
    };
    Fixture { base, user_data, resources, bin_dir, game_root, paths }
}

fn ctx<'a>(f: &'a Fixture, host: &'a RecordingHost) -> InstallCtx<'a> {
    InstallCtx {
        paths: &f.paths,
        host,
        bin_dir: f.bin_dir.clone(),
        game_root: f.game_root.to_string_lossy().to_string(),
        launcher_exe: None,
        game_running: false,
        lang: "en".into(),
    }
}

fn events() -> (Events, std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>) {
    let sink = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let s1 = sink.clone();
    let s2 = sink.clone();
    (
        Events {
            progress: std::sync::Arc::new(move |v: Value| s1.lock().unwrap().push(("progress".into(), v.to_string()))),
            log: std::sync::Arc::new(move |v: Value| s2.lock().unwrap().push(("log".into(), v.to_string()))),
        },
        sink,
    )
}


fn seed_proxy(f: &Fixture, proxy: &str) {
    let mut cfg = MsConfig::load(&f.paths.data_dir);
    cfg.set_memo(
        &f.game_root.to_string_lossy(),
        &Map::from_iter([(String::from("reshadeProxy"), json!(proxy))]),
    )
    .unwrap();
}

fn restore_opts(deep_clean: bool, remove_runtime: bool, perfect: bool) -> RestoreOpts {
    RestoreOpts { deep_clean, remove_runtime, perfect }
}

fn tree(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                let p = ent.path();
                out.push(p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"));
                if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

#[test]
fn install_fresh_deploys_record_and_memo() {
    let f = fixture("fresh");
    seed_proxy(&f, "dxgi.dll");
    let host = RecordingHost::default();
    let (ev, _sink) = events();
    let ic = ctx(&f, &host);
    install_locked(&ic, &ev, "1.7.6.11").unwrap();
    // deployed
    assert_eq!(std::fs::read(f.bin_dir.join("dxgi.dll")).unwrap(), b"proxy");
    assert_eq!(std::fs::read(f.bin_dir.join("nvngx_dlssnr.dll")).unwrap(), b"nvngx");
    assert!(f.bin_dir.join("ReShade.ini").is_file());
    // journal cleaned, record written
    assert!(f.bin_dir.join("sp-dlss5-install.json").is_file());
    assert!(!f.bin_dir.join(".sp-dlss5").join("journal.json").exists());
    // runtime deployed
    assert!(f.paths.runtime_dir.join("libxess_fg.dll").is_file());
    // memo preexisting recorded
    let cfg = MsConfig::load(&f.paths.data_dir);
    let pre = cfg.memo_preexisting(&f.game_root.to_string_lossy()).expect("preexisting memo");
    assert!(pre.is_empty() || pre.iter().all(|n| !n.starts_with(".sp-toolbox-")));
    // signature fix went through host, not executed: recorded only
    let calls = host.recorded();
    assert!(calls.iter().any(|c| c.op == "spawn_capture"), "signfix recorded, calls: {:?}", calls.iter().map(|c| c.op.clone()).collect::<Vec<_>>());
}

#[test]
fn install_then_restore_roundtrips_clean_tree() {
    let f = fixture("roundtrip");
    let host = RecordingHost::default();
    let (ev, sink) = events();
    let before = tree(&f.bin_dir);
    {
        let ic = ctx(&f, &host);
        install_locked(&ic, &ev, "1.7.6.11").unwrap();
        // default proxy is d3d12.dll when nothing is pinned
        assert!(f.bin_dir.join("d3d12.dll").is_file(), "default proxy d3d12.dll");
    }
    {
        let ic = ctx(&f, &host);
        restore_locked(&ic, &ev, &restore_opts(false, false, false)).unwrap();
    }
    let after = tree(&f.bin_dir);
    // no pack files remain (only possible leftovers: empty dirs removed by qq on perfect only)
    for entry in &after {
        assert!(!entry.contains("dxgi.dll") && !entry.contains("d3d12.dll"), "proxy remains: {:?}", after);
        assert!(!entry.contains("nvngx"), "nvngx remains");
    }
    assert!(after.len() >= before.len());
    let _ = sink;
}

#[test]
fn install_backs_up_foreign_file_and_restore_returns_it() {
    let f = fixture("foreign");
    seed_proxy(&f, "dxgi.dll");
    std::fs::write(f.bin_dir.join("dxgi.dll"), b"foreign-reshade").unwrap();
    let host = RecordingHost::default();
    let (ev, _s) = events();
    {
        let ic = ctx(&f, &host);
        install_locked(&ic, &ev, "1.7.6.11").unwrap();
        assert_eq!(std::fs::read(f.bin_dir.join("dxgi.dll")).unwrap(), b"proxy");
    }
    {
        let ic = ctx(&f, &host);
        restore_locked(&ic, &ev, &restore_opts(false, false, false)).unwrap();
    }
    assert_eq!(std::fs::read(f.bin_dir.join("dxgi.dll")).unwrap(), b"foreign-reshade", "foreign file restored byte-exact");
}

#[test]
fn interrupted_install_recovers_via_recover_locked() {
    let f = fixture("interrupted");
    seed_proxy(&f, "dxgi.dll");
    let host = RecordingHost::default();
    let (ev, sink) = events();
    // craft an interrupted state: run install, then break it by simulating a
    // crash — write a partial journal manually using the wh engine
    {
        // install through the raw engine: a real crash mid-install never
        // reaches finalize_ini, so the deployed files match the journal hashes.
        let reg = f.paths.registry();
        let store = silvernia_core::writes::gfx::orch::EnvPackStore::load(reg, f.paths.runtime_dir.clone(), f.paths.streamline_dir.clone(), "rtx2040").unwrap();
        let wh = silvernia_core::writes::gfx::dlss5::Wh {
            store: &store,
            profile: silvernia_core::writes::gfx::settings::pt(Some("rtx2040")),
            proxy: "dxgi.dll".into(),
        };
        let runtime = f.paths.runtime_dir.clone();
        let streamline = f.paths.streamline_dir.clone();
        let d = silvernia_core::writes::gfx::dlss5::Dirs { game_dir: &f.bin_dir, runtime_dir: &runtime, streamline_dir: Some(&streamline) };
        wh.install(&d, &mut |_, _| {}, &mut |_| {}).unwrap();
    }
    // simulate a crash mid-install: turn the committed record back into a
    // pending journal (the byte format is identical — the journal IS the
    // record) and drop the record file.
    let state = f.bin_dir.join(".sp-dlss5");
    let rec = f.bin_dir.join("sp-dlss5-install.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&rec).unwrap()).unwrap();
    v["status"] = serde_json::json!("pending");
    std::fs::write(state.join("journal.json"), serde_json::to_string_pretty(&v).unwrap()).unwrap();
    std::fs::remove_file(&rec).unwrap();
    {
        let ic = ctx(&f, &host);
        recover_locked(&ic, &ev).unwrap();
    }
    // recover removed the pending file copy and cleaned the journal
    assert!(!state.join("journal.json").exists(), "journal consumed");
    assert!(!f.bin_dir.join("dxgi.dll").exists(), "pending deploy rolled back");
    let logs = sink.lock().unwrap();
    assert!(logs.iter().any(|(_, v)| v.contains("hoàn tác") || v.contains("回滚")), "rollback log present: {:?}", logs.iter().take(4).collect::<Vec<_>>());
}

#[test]
fn restore_not_installed_is_noop_clean() {
    let f = fixture("restore-empty");
    let host = RecordingHost::default();
    let (ev, _s) = events();
    let ic = ctx(&f, &host);
    // status none and no dxgi/d3d12 files -> l=true, nothing to do, must not error
    restore_locked(&ic, &ev, &restore_opts(true, false, false)).unwrap();
}

#[test]
fn install_refuses_when_game_running() {
    let f = fixture("running");
    let host = RecordingHost::default();
    let (ev, _s) = events();
    let mut ic = ctx(&f, &host);
    ic.game_running = true;
    let err = silvernia_core::writes::gfx::install::with_lock(&ic, || install_locked(&ic, &ev, "1.7.6.11")).unwrap_err();
    assert!(err.zh.contains("请先完全退出"), "running refusal: {}", err.zh);
}

#[test]
fn perfect_restore_cleans_leftovers() {
    let f = fixture("perfect");
    seed_proxy(&f, "dxgi.dll");
    let host = RecordingHost::default();
    let (ev, _s) = events();
    {
        let ic = ctx(&f, &host);
        install_locked(&ic, &ev, "1.7.6.11").unwrap();
    }
    // plant leftovers the perfect clean must remove
    std::fs::write(f.bin_dir.join("ReShade.log"), b"log").unwrap();
    std::fs::write(f.bin_dir.join("sp-dlss5-install.json.bak"), b"x").unwrap();
    {
        let ic = ctx(&f, &host);
        restore_locked(&ic, &ev, &restore_opts(true, true, true)).unwrap();
    }
    assert!(!f.bin_dir.join("ReShade.log").exists(), "wq/kq leftovers cleaned");
    // trash was used through host, recorded
    let calls = host.recorded();
    assert!(calls.iter().any(|c| c.op == "trash"), "trash recorded");
}

fn _unused(_: Map<String, Value>) {
    let _ = json!(null);
}
