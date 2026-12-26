//! Host seam: every side effect outside the fixture filesystem (dialogs,
//! process spawn / ShellExecute, registry, shortcuts, elevation, recycle bin,
//! app quit, network) goes through this one injectable trait, so differential
//! tests can record and compare side effects instead of executing them.
//!
//! The production implementation lives in the app crate (needs tauri for
//! dialogs). `RecordingHost` is the fake used in `testing` builds: it records
//! every call to a JSON-lines file and returns scripted answers.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HostCall {
    pub op: String,
    pub args: serde_json::Value,
}

#[derive(Debug, Clone)]
pub enum HostError {
    Failed(String),
    Cancelled,
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::Failed(m) => write!(f, "{}", m),
            HostError::Cancelled => write!(f, "cancelled"),
        }
    }
}

pub type HostResult<T> = Result<T, HostError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnRequest {
    pub exe: String,
    pub args: Vec<String>,
    pub elevated: bool,
    pub wait: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum OpenTargetKind {
    /// open a file or folder in the file manager, selecting the item
    ShowInFolder,
    /// open a folder as a folder window
    OpenFolder,
    /// open a file with its default application
    OpenFile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnCaptureRequest {
    pub exe: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenTarget {
    pub path: PathBuf,
    pub kind: OpenTargetKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PickOptions {
    pub title: String,
    pub filters: Vec<(String, Vec<String>)>,
    pub default_path: Option<PathBuf>,
    pub multi: bool,
    pub directory: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmOptions {
    pub title: String,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<String>,
    pub default_index: usize,
    pub cancel_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutSpec {
    /// full path of the .lnk to create
    pub link_path: PathBuf,
    pub target: PathBuf,
    pub args: String,
    pub working_dir: PathBuf,
    pub icon: Option<PathBuf>,
    pub description: String,
}

pub trait Host: Send + Sync {
    /// show item in file manager / open folder / open file.
    fn open_target(&self, target: &OpenTarget) -> HostResult<()>;
    /// open an https URL in the default browser (allowlist enforced by caller).
    fn open_url(&self, url: &str) -> HostResult<()>;
    /// file/folder picker dialog; None = cancelled.
    fn pick(&self, opts: &PickOptions) -> HostResult<Option<Vec<PathBuf>>>;
    /// modal confirm/message box; returns the pressed button index.
    fn confirm(&self, opts: &ConfirmOptions) -> HostResult<usize>;
    /// spawn a process. In tests this is never real.
    fn spawn(&self, req: &SpawnRequest) -> HostResult<Option<i32>>;
    /// spawn capturing stdout, with extra environment variables (Electron
    /// `execFile(..., {env})`). Default: unsupported — implementors that can
    /// spawn override it; the recording fake records and scripts it.
    fn spawn_capture(&self, req: &SpawnCaptureRequest) -> HostResult<String> {
        let _ = req;
        Err(HostError::Failed("spawn-capture-unsupported".into()))
    }
    /// read an HKCU registry value (registry writes are never silent: they go
    /// through spawn of reg.exe in Electron and are recorded here the same way).
    fn registry_read(&self, key: &str, value: &str) -> HostResult<Option<String>>;
    /// create a .lnk shortcut.
    fn create_shortcut(&self, spec: &ShortcutSpec) -> HostResult<()>;
    /// quit the application.
    fn quit(&self, exit_code: i32) -> HostResult<()>;
    /// move a path to the recycle bin.
    fn trash(&self, path: &Path) -> HostResult<()>;
    /// whether the process runs elevated (Electron `ya()`: fltmc succeeds).
    fn is_elevated(&self) -> bool;
}

/// Recording fake for testing builds. Records every call as a JSON line into
/// the file named by `SLN_HOST_LOG` (or memory only when unset). Answers are
/// scripted per-op through `script`.
pub struct RecordingHost {
    pub calls: Mutex<Vec<HostCall>>,
    /// op name -> scripted JSON answer
    pub script: Mutex<std::collections::HashMap<String, serde_json::Value>>,
}

impl RecordingHost {
    pub fn new() -> Self {
        let h = RecordingHost {
            calls: Mutex::new(Vec::new()),
            script: Mutex::new(std::collections::HashMap::new()),
        };
        // SLN_HOST_SCRIPT: json object mapping op -> scripted answer, used by the
        // differential harness to pin outcomes (e.g. spawn failures for probes).
        if let Ok(fp) = std::env::var("SLN_HOST_SCRIPT") {
            if let Ok(text) = std::fs::read_to_string(&fp) {
                if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&text) {
                    let mut guard = h.script.lock().unwrap();
                    for (k, v) in map {
                        guard.insert(k, v);
                    }
                }
            }
        }
        h
    }

    pub fn with_script(op: &str, answer: serde_json::Value) -> Self {
        let h = Self::new();
        h.script.lock().unwrap().insert(op.to_string(), answer);
        h
    }

    fn record(&self, op: &str, args: serde_json::Value) {
        let call = HostCall { op: op.to_string(), args };
        if let Ok(line) = serde_json::to_string(&call) {
            if let Ok(log) = std::env::var("SLN_HOST_LOG") {
                if !log.is_empty() {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
                        let _ = writeln!(f, "{}", line);
                    }
                }
            }
        }
        self.calls.lock().unwrap().push(call);
    }

    fn answer(&self, op: &str) -> Option<serde_json::Value> {
        self.script.lock().unwrap().get(op).cloned()
    }

    pub fn recorded(&self) -> Vec<HostCall> {
        self.calls.lock().unwrap().clone()
    }
}

impl Default for RecordingHost {
    fn default() -> Self {
        Self::new()
    }
}

impl Host for RecordingHost {
    fn open_target(&self, target: &OpenTarget) -> HostResult<()> {
        self.record("open_target", serde_json::to_value(target).unwrap());
        Ok(())
    }
    fn open_url(&self, url: &str) -> HostResult<()> {
        self.record("open_url", serde_json::json!({ "url": url }));
        Ok(())
    }
    fn pick(&self, opts: &PickOptions) -> HostResult<Option<Vec<PathBuf>>> {
        self.record("pick", serde_json::to_value(opts).unwrap());
        match self.answer("pick") {
            Some(serde_json::Value::Null) => Ok(None),
            Some(v) => {
                let paths: Vec<PathBuf> = v
                    .as_array()
                    .map(|a| a.iter().filter_map(|p| p.as_str().map(PathBuf::from)).collect())
                    .unwrap_or_default();
                if paths.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(paths))
                }
            }
            None => Ok(None),
        }
    }
    fn confirm(&self, opts: &ConfirmOptions) -> HostResult<usize> {
        self.record("confirm", serde_json::to_value(opts).unwrap());
        match self.answer("confirm").and_then(|v| v.as_u64()) {
            Some(i) => Ok(i as usize),
            None => Ok(opts.default_index),
        }
    }
    fn spawn(&self, req: &SpawnRequest) -> HostResult<Option<i32>> {
        self.record("spawn", serde_json::to_value(req).unwrap());
        match self.answer("spawn") {
            Some(serde_json::Value::Object(map)) => {
                let exe = req.exe.rsplit(['\\', '/']).next().unwrap_or(&req.exe).to_lowercase();
                if let Some(v) = map.get(&exe).or_else(|| map.get("*")) {
                    if v.is_null() {
                        return Err(HostError::Failed("spawn-failed".into()));
                    }
                    return Ok(v.as_i64().map(|c| c as i32).or(Some(0)));
                }
                Ok(Some(0))
            }
            Some(v) => match v.as_i64() {
                Some(c) => Ok(Some(c as i32)),
                None => Ok(Some(0)),
            },
            None => Ok(Some(0)),
        }
    }
    fn spawn_capture(&self, req: &SpawnCaptureRequest) -> HostResult<String> {
        self.record("spawn_capture", serde_json::to_value(req).unwrap());
        match self.answer("spawn_capture") {
            Some(v) => Ok(v.get("stdout").and_then(|s| s.as_str()).unwrap_or("").to_string()),
            None => Ok(String::new()),
        }
    }
    fn registry_read(&self, key: &str, value: &str) -> HostResult<Option<String>> {
        self.record("registry_read", serde_json::json!({ "key": key, "value": value }));
        match self.answer("registry_read").and_then(|v| v.as_str().map(|s| s.to_string())) {
            Some(s) => Ok(Some(s)),
            None => Ok(None),
        }
    }
    fn create_shortcut(&self, spec: &ShortcutSpec) -> HostResult<()> {
        self.record("create_shortcut", serde_json::to_value(spec).unwrap());
        Ok(())
    }
    fn quit(&self, exit_code: i32) -> HostResult<()> {
        self.record("quit", serde_json::json!({ "exit_code": exit_code }));
        Ok(())
    }
    fn trash(&self, path: &Path) -> HostResult<()> {
        self.record("trash", serde_json::json!({ "path": path.to_string_lossy() }));
        // the fake physically moves the file into a per-test bin so tree-diff
        // scenarios observe the same disappearance as the real recycle bin
        if path.exists() {
            let bin = std::env::temp_dir().join("sln-host-trash");
            let _ = std::fs::create_dir_all(&bin);
            let name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
            let mut target = bin.join(&name);
            let mut i = 0;
            while target.exists() {
                i += 1;
                target = bin.join(format!("{}-{}", i, name.to_string_lossy()));
            }
            std::fs::rename(path, &target).map_err(|e| HostError::Failed(e.to_string()))?;
        }
        Ok(())
    }
    fn is_elevated(&self) -> bool {
        self.record("is_elevated", serde_json::json!({}));
        self.answer("is_elevated").and_then(|v| v.as_bool()).unwrap_or(false)
    }
}


/// Real host: performs actual shell operations. Used in production builds.
pub struct RealHost;

impl Host for RealHost {
    fn open_target(&self, target: &OpenTarget) -> HostResult<()> {
        let path = target.path.to_string_lossy().to_string();
        let args = match target.kind {
            OpenTargetKind::ShowInFolder => vec![format!("/select,{}", path)],
            _ => vec![path],
        };
        std::process::Command::new("explorer.exe")
            .args(&args)
            .spawn()
            .map_err(|e| HostError::Failed(e.to_string()))?;
        Ok(())
    }
    fn open_url(&self, url: &str) -> HostResult<()> {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| HostError::Failed(e.to_string()))?;
        Ok(())
    }
    fn pick(&self, _opts: &PickOptions) -> HostResult<Option<Vec<PathBuf>>> {
        Ok(None)
    }
    fn confirm(&self, opts: &ConfirmOptions) -> HostResult<usize> {
        Ok(opts.default_index)
    }
    fn spawn(&self, req: &SpawnRequest) -> HostResult<Option<i32>> {
        let mut cmd = std::process::Command::new(&req.exe);
        cmd.args(&req.args);
        if req.wait {
            let st = cmd.status().map_err(|e| HostError::Failed(e.to_string()))?;
            Ok(st.code())
        } else {
            cmd.spawn().map_err(|e| HostError::Failed(e.to_string()))?;
            Ok(Some(0))
        }
    }
    fn spawn_capture(&self, req: &SpawnCaptureRequest) -> HostResult<String> {
        use std::io::Read;
        use std::process::Stdio;
        let mut cmd = std::process::Command::new(&req.exe);
        cmd.args(&req.args).envs(req.env.iter().cloned()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|e| HostError::Failed(e.to_string()))?;
        let mut stdout = child.stdout.take().ok_or_else(|| HostError::Failed("no stdout".into()))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(req.timeout_ms.max(1));
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            match stdout.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                break;
            }
        }
        let _ = child.wait();
        Ok(String::from_utf8_lossy(&buf).to_string())
    }
    fn registry_read(&self, key: &str, value: &str) -> HostResult<Option<String>> {
        let out = std::process::Command::new("reg.exe")
            .args(["query", key, "/v", value])
            .output()
            .map_err(|e| HostError::Failed(e.to_string()))?;
        if !out.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let t = line.trim();
            if t.to_lowercase().starts_with(&value.to_lowercase()) {
                if let Some(pos) = t.rfind("  ") {
                    let v = t[pos..].trim();
                    if !v.is_empty() {
                        return Ok(Some(v.to_string()));
                    }
                }
            }
        }
        Ok(None)
    }
    fn create_shortcut(&self, spec: &ShortcutSpec) -> HostResult<()> {
        let icon = spec.icon.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let esc = |s: &str| s.replace('\'', "''");
        let ps = format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='{}';$s.WorkingDirectory='{}';$s.IconLocation='{}';$s.Save()",
            esc(&spec.link_path.to_string_lossy()),
            esc(&spec.target.to_string_lossy()),
            esc(&spec.args),
            esc(&spec.working_dir.to_string_lossy()),
            esc(&icon),
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .status()
            .map_err(|e| HostError::Failed(e.to_string()))?;
        Ok(())
    }
    fn quit(&self, exit_code: i32) -> HostResult<()> {
        std::process::exit(exit_code);
    }
    fn trash(&self, path: &Path) -> HostResult<()> {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::Win32::UI::Shell::{SHFileOperationW, SHFILEOPSTRUCTW};
            let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            wide.push(0);
            wide.push(0);
            let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
            op.wFunc = 0x3; // FO_DELETE
            op.pFrom = windows::core::PCWSTR(wide.as_ptr());
            op.fFlags = 0x40 | 0x10 | 0x4; // ALLOWUNDO|NOCONFIRMATION|SILENT
            let rc = unsafe { SHFileOperationW(&mut op) };
            if rc != 0 {
                return Err(HostError::Failed(format!("recycle bin failed ({})", rc)));
            }
            return Ok(());
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = path;
            Err(HostError::Failed("trash unsupported".into()))
        }
    }
    fn is_elevated(&self) -> bool {
        // Electron ya(): `fltmc` requires admin; a clean exit means elevated.
        std::process::Command::new("fltmc")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|st| st.success())
            .unwrap_or(false)
    }
}

/// Pick the host for this process: recording fake when SLN_HOST_LOG is set,
/// real host otherwise.
pub fn select_host() -> Box<dyn Host> {
    if std::env::var("SLN_HOST_LOG").is_ok() {
        Box::new(RecordingHost::new())
    } else {
        Box::new(RealHost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_host_records_and_scripts() {
        let h = RecordingHost::with_script("confirm", serde_json::json!(1));
        let opts = ConfirmOptions {
            title: "t".into(),
            message: "m".into(),
            detail: String::new(),
            buttons: vec!["a".into(), "b".into()],
            default_index: 0,
            cancel_index: 1,
        };
        assert_eq!(h.confirm(&opts).unwrap(), 1);
        let rec = h.recorded();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].op, "confirm");
        assert_eq!(rec[0].args["title"], "t");
    }

    #[test]
    fn recording_host_trash_moves_file() {
        let dir = std::env::temp_dir().join(format!("sln-hosttest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.txt");
        std::fs::write(&f, b"x").unwrap();
        let h = RecordingHost::new();
        h.trash(&f).unwrap();
        assert!(!f.exists());
        let rec = h.recorded();
        assert_eq!(rec[0].op, "trash");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
