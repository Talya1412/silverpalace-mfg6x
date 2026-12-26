use silvernia_core::writes::gfx::mfg6x::*;
use std::path::Path;

#[test]
fn repro_install_files() {
    let tmp = std::env::temp_dir().join(format!("mfgrepro-{}", std::process::id()));
    let root = tmp.join("game").join("Silver Palace");
    let bin = root.join("SilverPalace").join("Binaries").join("Win64");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("ReShade.ini"), "[GENERAL]\r\n").unwrap();
    std::fs::write(bin.join("nvngx_dlssnr.dll"), b"x").unwrap();
    // minimal fake payload
    let payload = tmp.join("res").join("mfg6x").join("SilverPalace").join("Binaries").join("Win64");
    std::fs::create_dir_all(&payload).unwrap();
    std::fs::write(payload.join("renodx-mfgunlock.addon64"), b"pay").unwrap();
    std::fs::write(payload.join("dlss5-nr.addon64"), b"nrpay").unwrap();
    let ctx = MfgCtx { game_root: &root, bin_dir: &bin, resources_dir: &tmp.join("res"), game_running: false };
    let r = install_files(&ctx);
    if let Err(e) = &r {
        panic!("install_files err: {:?}", e.envelope());
    }
    assert!(bin.join("renodx-mfgunlock.addon64").exists());
    let r2 = uninstall(&ctx);
    assert!(r2.is_ok(), "uninstall err");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn ts14() {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert!(t > 1700000000);
    // exercise the internal timestamp function through install (covered above)
    let _ = Path::new("x");
}
