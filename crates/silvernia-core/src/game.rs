use crate::config::Config;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct GameLayout {
    pub root: PathBuf,
    pub exe: PathBuf,
    pub bin_dir: PathBuf,
    pub launcher: Option<PathBuf>,
}

impl GameLayout {
    pub fn shipping_exe(&self) -> PathBuf {
        self.bin_dir.join("SilverPalaceClient-Win64-Shipping.exe")
    }
}

pub fn resolve(user_data: &Path) -> Option<GameLayout> {
    let silver_dir = user_data.join("silver");
    let cfg = if silver_dir.join("config.json").exists() {
        Config::load(&silver_dir)
    } else {
        Config::load(user_data)
    };
    if let Some(exe) = cfg.game_exe() {
        let exe_path = PathBuf::from(&exe);
        if exe_path.exists() {
            return Some(layout_from_exe(&exe_path, &cfg));
        }
    }
    for (root, launcher) in cfg.launcher_entries() {
        let root_path = canonical_case(&PathBuf::from(&root));
        let candidate = root_path.join("SilverPalaceClient.exe");
        if candidate.exists() {
            let mut layout = layout_from_exe(&candidate, &cfg);
            if !launcher.is_empty() {
                let lp = PathBuf::from(launcher);
                if launcher_valid(&lp) {
                    layout.launcher = Some(lp);
                }
            }
            return Some(layout);
        }
    }
    None
}


// Electron keeps the resolved game (incl. the selection source label) in memory
// for the process lifetime; the status object reflects it until restart. This
// process-global mirrors that: writes that select the game record the source,
// status reads it back when the root matches.
pub static SESSION_GAME_SOURCE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

pub fn set_session_game_source(root: &Path, source: &str) {
    if let Ok(mut g) = SESSION_GAME_SOURCE.lock() {
        *g = Some((root.to_string_lossy().to_lowercase().replace('/', "\\"), source.to_string()));
    }
}

pub fn session_game_source(root: &Path) -> Option<String> {
    let key = root.to_string_lossy().to_lowercase().replace('/', "\\");
    SESSION_GAME_SOURCE.lock().ok().and_then(|g| {
        g.as_ref().and_then(|(r, s)| if *r == key { Some(s.clone()) } else { None })
    })
}

pub fn launcher_valid(exe: &Path) -> bool {
    // Port of Electron's yn/Ni structural validation: an official launcher install
    // carries app.conf.dat in its directory or one program subdirectory.
    // Contents (gamePath decryption) are not yet parsed; see docs/rust-v2.md.
    if !exe.is_file() {
        return false;
    }
    let Some(dir) = exe.parent() else { return false };
    if dir.join("app.conf.dat").is_file() {
        return true;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && p.join("app.conf.dat").is_file() {
                return true;
            }
        }
    }
    false
}

fn layout_from_exe(exe: &Path, cfg: &Config) -> GameLayout {
    let root = exe.parent().map(canonical_case).unwrap_or_default();
    let launcher = cfg
        .launcher_entries()
        .into_iter()
        .find(|(root_key, _)| paths_equal(Path::new(root_key), &root))
        .map(|(_, exe)| PathBuf::from(exe))
        .filter(|p| launcher_valid(p));
    GameLayout {
        bin_dir: root.join("SilverPalace").join("Binaries").join("Win64"),
        root,
        exe: exe.to_path_buf(),
        launcher,
    }
}

pub fn canonical_case(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => {
            let s = c.to_string_lossy().to_string();
            let stripped = s.strip_prefix("\\\\?\\").map(|x| x.to_string()).unwrap_or(s);
            PathBuf::from(stripped)
        }
        Err(_) => p.to_path_buf(),
    }
}

pub fn paths_equal(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn game_running() -> bool {
    crate::process::find_process("SilverPalaceClient-Win64-Shipping.exe")
}

/// `_E` in the 1.7.6.11 bundle: the bilibili CN client dir name.
pub const BILI_DIR_NAME: &str = "Silver Palace BiliBili";
