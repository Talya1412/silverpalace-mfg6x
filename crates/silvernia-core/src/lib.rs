pub mod config;
pub mod edittext;
pub mod game;
pub mod ini;
pub mod process;
pub mod presets;
pub mod readers;
pub mod mods_scan;
pub mod dpapi;
pub mod translate;
pub mod update;
pub mod misc;
pub mod status;
pub mod vietnam;
pub mod workshop;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub mod catalog;
pub mod filters;
pub mod repair;
pub mod agentbridge;
pub mod detail;
pub mod clip;
pub mod deploy;
pub mod diagnostics;
pub mod smartdetect;
pub mod shots;

pub mod mods;
pub mod host;
pub mod writes;
pub mod net;
pub mod workshopdl;

pub mod syncextra;

pub fn test_offline() -> bool {
    match std::env::var("SP_TEST_OFFLINE") {
        Ok(p) if !p.is_empty() => std::path::Path::new(&p).exists(),
        _ => false,
    }
}

#[cfg(test)]
pub mod testutil {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);

    /// collision-proof temp dir across parallel tests in one process
    pub fn unique_dir(tag: &str) -> PathBuf {
        let n = CTR.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!("sln-{}-{}-{}-{}", tag, std::process::id(), nanos, n));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
pub mod testenv;
