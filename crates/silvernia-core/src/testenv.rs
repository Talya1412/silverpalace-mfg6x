//! Test-only environment overrides. Every SILVERNIA_* / AZUR_* override that
//! exists for harness/fixture control is compiled out of release builds so a
//! release binary can never be redirected (signature key, host allowlist,
//! update base, resources) through the environment.
//!
//! Enabled in: unit tests (cfg test), debug builds (debug_assertions — the
//! harness always runs debug builds), or any build with `--features testing`
//! (the sp-helper copy injected into the Electron testbed).

#[cfg(any(test, debug_assertions, feature = "testing"))]
pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[cfg(not(any(test, debug_assertions, feature = "testing")))]
pub fn var(name: &str) -> Option<String> {
    let _ = name;
    None
}
