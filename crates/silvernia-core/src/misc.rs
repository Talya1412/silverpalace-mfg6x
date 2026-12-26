use serde_json::{json, Value};

pub const GH_STAR_REPO: &str = "Talya1412/silvernia-launcher";

fn read_enc_file(fp: &std::path::Path) -> String {
    let Ok(raw) = std::fs::read_to_string(fp) else { return String::new() };
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    if let Some(enc) = raw.strip_prefix("enc:") {
        return crate::dpapi::decrypt_base64(enc).map(|s| s.trim().to_string()).unwrap_or_default();
    }
    raw.to_string()
}

fn gh_cli_ok(args: &[&str], timeout_ms: u64) -> Result<(), i32> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let child = std::process::Command::new("gh")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => return Err(-1),
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                return if st.success() { Ok(()) } else { Err(st.code().unwrap_or(1)) };
            }
            Ok(None) => {
                if start.elapsed().as_millis() as u64 > timeout_ms {
                    let _ = child.kill();
                    return Err(-1);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return Err(-1),
        }
    }
}

fn gh_has_auth() -> bool {
    gh_cli_ok(&["auth", "status"], 4000).is_ok()
}

pub fn gh_star_status(ctx: &crate::readers::Ctx) -> Value {
    let state_file = ctx.user_data.join("silvernia-star.json");
    let local_starred = std::fs::read_to_string(&state_file)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("starred").and_then(|x| x.as_bool()))
        .unwrap_or(false);
    let pat = read_enc_file(&ctx.user_data.join("github-token.txt"));
    if !pat.is_empty() {
        let url = format!("https://api.github.com/user/starred/{}", GH_STAR_REPO);
        let agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_millis(8000))).build().new_agent();
        if let Ok(resp) = agent
            .get(&url)
            .header("Authorization", &format!("Bearer {}", pat))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", &format!("SilverniaLauncher/{}", crate::status::APP_VERSION))
            .call()
        {
            match resp.status().as_u16() {
                204 => return json!({"starred": true, "method": "pat", "canDirect": true}),
                404 => return json!({"starred": false, "method": "pat", "canDirect": true}),
                _ => {}
            }
        }
    }
    if gh_has_auth() {
        return match gh_cli_ok(&["api", &format!("user/starred/{}", GH_STAR_REPO)], 5000) {
            Ok(()) => json!({"starred": true, "method": "gh", "canDirect": true}),
            Err(code) => {
                let mut o = json!({"starred": false, "method": "gh", "canDirect": true});
                o["status"] = json!(if code > 0 { code } else { 404 });
                o
            }
        };
    }
    json!({"starred": local_starred, "method": "browser", "canDirect": false})
}

pub fn user_data_dir() -> std::path::PathBuf {
    #[cfg(debug_assertions)]
    if let Some(p) = crate::testenv::var("AZUR_USERDATA") {
        if !p.is_empty() {
            return std::path::PathBuf::from(p.replace('/', "\\"));
        }
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(base).join("SilverPalaceToolbox")
}
