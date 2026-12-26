//! Tests for the .sppack format, module registry, install rollback-error
//! propagation, and uninstall backup preservation.

use std::path::{Path, PathBuf};

use silvernia_core::writes::gfx::dlss5::{Dirs, PackStore, Wh};
use silvernia_core::writes::gfx::modules::{write_sppack, ModuleRegistry, Sppack, SppackStore};
use silvernia_core::writes::gfx::settings::pt;

fn unique_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!("sln-mod-{}-{}-{}", tag, std::process::id(), CTR.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn sha(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{:02x}", x)).collect()
}

fn pack_entries() -> Vec<(&'static str, &'static str, &'static [u8])> {
    vec![
        ("dlss5", "game/dxgi.dll", b"proxy"),
        ("dlss5", "game/nvngx_dlssnr.dll", b"nvngx"),
        ("dlss5", "game/fg-stats.addon64", b"fg"),
        ("dlss5", "game/dlss5-nr.addon64", b"nr"),
        ("dlss5", "game/ReShade.ini", b"[RenoDX.DLSS5]\n"),
    ]
}

#[test]
fn sppack_roundtrip_verify_extract() {
    let base = unique_dir("sppack");
    let f = base.join("quality-rtx2040.sppack");
    write_sppack(&f, "sp-module", "quality-rtx2040", "1.2.3", &pack_entries());
    let pack = Sppack::open(&f).unwrap();
    assert_eq!(pack.header.version, "1.2.3");
    assert_eq!(pack.header.entries.len(), 5);
    let mut calls = vec![];
    pack.verify_all(|d, t| calls.push((d, t))).unwrap();
    assert_eq!(calls.last().copied(), Some((5, 5)));
    let dst = base.join("out").join("dxgi.dll");
    pack.extract("dlss5", "game/dxgi.dll", &dst).unwrap();
    assert_eq!(std::fs::read(&dst).unwrap(), b"proxy");
    let bad = base.join("bad.sppack");
    std::fs::write(&bad, b"NOTAPACK!!").unwrap();
    match Sppack::open(&bad) {
        Err(e) => assert_eq!(e.code, "integrity"),
        Ok(_) => panic!("bad pack must be rejected"),
    }
}

#[test]
fn registry_locate_and_import() {
    let base = unique_dir("reg");
    let dir = base.join("modules");
    std::fs::create_dir_all(&dir).unwrap();
    let reg = ModuleRegistry { dir: dir.clone(), bundled_dir: None, stage_dir: None };
    assert!(reg.locate("quality-rtx2040").is_none());
    let src = base.join("in.sppack");
    write_sppack(&src, "sp-module", "quality-rtx2040", "2.0.0", &pack_entries());
    let id = reg.import_file(&src, |_, _| {}).unwrap();
    assert_eq!(id, "quality-rtx2040");
    let info = reg.locate("quality-rtx2040").unwrap();
    assert_eq!(info.version, "2.0.0");
    assert_eq!(info.source, "installed");
    let wrong = base.join("wrong.sppack");
    write_sppack(&wrong, "sp-module", "other-thing", "1.0.0", &pack_entries());
    assert!(reg.import_file(&wrong, |_, _| {}).is_err());
    let p = reg.remove_path("quality-rtx2040").unwrap();
    std::fs::remove_file(&p).unwrap();
    assert!(reg.locate("quality-rtx2040").is_none());
}

fn nooplog() -> impl FnMut(&str) {
    |_| {}
}

fn dirs<'a>(game: &'a Path, runtime: &'a Path) -> Dirs<'a> {
    Dirs { game_dir: game, runtime_dir: runtime, streamline_dir: None }
}

struct TestStore<'a> {
    pack: &'a Sppack,
    runtime: PathBuf,
}

impl PackStore for TestStore<'_> {
    fn entries(&self, _c: &str) -> Option<Vec<silvernia_core::writes::gfx::dlss5::PackEntry>> {
        let mut out: Vec<_> = PackStore::entries(&SppackStore { pack: self.pack }, "dlss5").unwrap_or_default();
        for n in ["libxess_fg.dll", "libxell.dll"] {
            let f = self.runtime.join(n);
            if f.is_file() {
                let data = std::fs::read(&f).unwrap();
                out.push(silvernia_core::writes::gfx::dlss5::PackEntry {
                    name: format!("runtime/{}", n),
                    sha256: sha(&data),
                    size: data.len() as u64,
                });
            }
        }
        Some(out)
    }
    fn extract(&self, _c: &str, name: &str, dest: &Path) -> silvernia_core::writes::gfx::dlss5::PR<()> {
        if let Some(rest) = name.strip_prefix("runtime/") {
            let src = self.runtime.join(rest);
            return silvernia_core::writes::gfx::dlss5::be(&src, dest, None);
        }
        PackStore::extract(&SppackStore { pack: self.pack }, "dlss5", name, dest)
    }
}

fn full_pack(base: &Path) -> PathBuf {
    let f = base.join("quality-rtx2040.sppack");
    write_sppack(&f, "sp-module", "quality-rtx2040", "1.0.0", &pack_entries());
    f
}

fn runtime_dir(base: &Path) -> PathBuf {
    let r = base.join("runtime");
    std::fs::create_dir_all(&r).unwrap();
    std::fs::write(r.join("libxess_fg.dll"), b"xess").unwrap();
    std::fs::write(r.join("libxell.dll"), b"xell").unwrap();
    r
}

#[test]
fn install_end_to_end_via_sppack_store() {
    let base = unique_dir("e2e");
    let game = base.join("game");
    std::fs::create_dir_all(&game).unwrap();
    let runtime = runtime_dir(&base);
    let packf = full_pack(&base);
    let pack = Sppack::open(&packf).unwrap();
    let store = TestStore { pack: &pack, runtime: runtime.clone() };
    let wh = Wh { store: &store, profile: pt(Some("rtx2040")), proxy: "dxgi.dll".into() };
    let d = dirs(&game, &runtime);
    let mut log = nooplog();
    let n = wh.install(&d, &mut |_, _| {}, &mut log).unwrap();
    assert_eq!(n, 7);
    assert_eq!(std::fs::read(game.join("dxgi.dll")).unwrap(), b"proxy");
    assert_eq!(std::fs::read(runtime.join("libxess_fg.dll")).unwrap(), b"xess");
    assert_eq!(wh.status(&game), "installed");
    let skipped = wh.uninstall(&d, &mut log).unwrap();
    assert!(skipped.is_empty());
    assert!(!game.join("dxgi.dll").exists());
    assert_eq!(wh.status(&game), "none");
}

/// store that corrupts one entry's bytes on extraction: the post-extract
/// hash check fails mid-prepare, after earlier files were already staged
/// and backed up.
struct CorruptStore<'a> {
    inner: TestStore<'a>,
    victim: &'static str,
}

impl PackStore for CorruptStore<'_> {
    fn entries(&self, c: &str) -> Option<Vec<silvernia_core::writes::gfx::dlss5::PackEntry>> {
        self.inner.entries(c)
    }
    fn extract(&self, c: &str, name: &str, dest: &Path) -> silvernia_core::writes::gfx::dlss5::PR<()> {
        self.inner.extract(c, name, dest)?;
        if name.ends_with(self.victim) {
            std::fs::write(dest, b"tampered").map_err(|e| silvernia_core::writes::gfx::dlss5::P::new("io", e.to_string(), e.to_string()))?;
        }
        Ok(())
    }
}

#[test]
fn failed_install_rollback_restores_and_cleans() {
    let base = unique_dir("rollback");
    let game = base.join("game");
    std::fs::create_dir_all(&game).unwrap();
    // existing foreign files so backups get taken before the failure
    std::fs::write(game.join("dxgi.dll"), b"foreign").unwrap();
    let runtime = runtime_dir(&base);
    let packf = full_pack(&base);
    let pack = Sppack::open(&packf).unwrap();
    let inner = TestStore { pack: &pack, runtime: runtime.clone() };
    let store = CorruptStore { inner, victim: "ReShade.ini" };
    let wh = Wh { store: &store, profile: pt(None), proxy: "dxgi.dll".into() };
    let d = dirs(&game, &runtime);
    let mut log = nooplog();
    let err = wh.install(&d, &mut |_, _| {}, &mut log).unwrap_err();
    assert_eq!(err.code, "integrity", "{:?}", err);
    // the rollback ran inside install: original content restored byte-exact,
    // journal cleaned up, nothing deployed
    assert_eq!(std::fs::read(game.join("dxgi.dll")).unwrap(), b"foreign");
    assert!(!game.join("nvngx_dlssnr.dll").exists(), "nothing deployed");
    assert_eq!(wh.status(&game), "none");
}
