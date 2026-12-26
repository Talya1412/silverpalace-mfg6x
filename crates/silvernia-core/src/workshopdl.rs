use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn translate_base() -> String {
    crate::testenv::var("SILVERNIA_TRANSLATE_BASE").unwrap_or_else(|| "https://translate.googleapis.com/translate_a/single?client=gtx&tl=vi&dt=t".to_string())
}
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) SilverniaLauncher/1.7.6.2";

#[derive(Debug, Clone, Deserialize)]
pub struct TranslateReqItem {
    pub id: u64,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub name_en: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub desc_en: String,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub collection: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TranslatedEntry {
    pub sig: String,
    #[serde(rename = "nameVi")]
    pub name_vi: String,
    #[serde(rename = "descVi")]
    pub desc_vi: String,
    #[serde(rename = "variantVi", default)]
    pub variant_vi: String,
    #[serde(rename = "collectionVi", default)]
    pub collection_vi: String,
}

#[derive(Debug, Serialize)]
pub struct DownloadResult {
    pub ok: bool,
    #[serde(rename = "filePath")]
    pub file_path: String,
    #[serde(rename = "fileName")]
    pub file_name: String,
    #[serde(rename = "fileSize")]
    pub file_size: u64,
    #[serde(rename = "coverPath")]
    pub cover_path: Option<String>,
    #[serde(rename = "gbModId")]
    pub gb_mod_id: u64,
    #[serde(rename = "gbFile")]
    pub gb_file: String,
}

pub fn build_agent(timeout_secs: u64) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .user_agent(USER_AGENT)
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "%{:02X}", b);
            }
        }
    }
    out
}

fn detect_source_lang(s: &str) -> &'static str {
    if s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        "zh-CN"
    } else if s.chars().any(|c| !c.is_ascii() && !matches!(c, '–' | '—' | '’' | '‘' | '“' | '”' | '·' | '×' | '…')) {
        "auto"
    } else {
        "en"
    }
}

fn google_translate_vi(agent: &ureq::Agent, text: &str, sl: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let pre = if sl == "en" {
        pre_normalize_en_for_vi(trimmed)
    } else {
        trimmed.to_string()
    };
    let (protected, tokens) = protect_tokens(&pre);
    let url = format!("{}&sl={}&q={}", translate_base(), sl, percent_encode(&protected));
    let mut last_err = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(if attempt == 1 { 400 } else { 900 }));
        }
        match agent.get(&url).call() {
            Ok(mut resp) => {
                match resp.body_mut().read_json::<serde_json::Value>() {
                    Ok(val) => {
                        let mut acc = String::new();
                        if let Some(arr) = val.get(0).and_then(|v| v.as_array()) {
                            for seg in arr {
                                if let Some(s) = seg.get(0).and_then(|x| x.as_str()) {
                                    acc.push_str(s);
                                }
                            }
                        }
                        let restored = restore_tokens(&acc, &tokens);
                        return Ok(clean_vi_terms(&restored));
                    }
                    Err(e) => last_err = format!("Invalid translate JSON: {}", e),
                }
            }
            Err(e) => last_err = format!("Translate HTTP failed: {}", e),
        }
    }
    Err(last_err)
}

fn replace_case_insensitive_ascii(haystack: &str, needle: &str, repl: &str) -> String {
    let low_h = haystack.to_ascii_lowercase();
    let low_n = needle.to_ascii_lowercase();
    if !low_h.contains(&low_n) {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len() + repl.len());
    let mut pos = 0usize;
    while let Some(rel) = low_h[pos..].find(&low_n) {
        let start = pos + rel;
        let end = start + needle.len();
        out.push_str(&haystack[pos..start]);
        out.push_str(repl);
        pos = end;
    }
    out.push_str(&haystack[pos..]);
    out
}

fn pre_normalize_en_for_vi(s: &str) -> String {
    let mut out = s.to_string();
    // Collapse decorative underscores often used in GameBanana mod titles (e.g. Cinderella____Flora)
    while out.contains("____") {
        out = out.replace("____", " - ");
    }
    while out.contains("___") {
        out = out.replace("___", " - ");
    }
    for (from, to) in [
        ("Hot Spring", "onsen bath"),
        ("hot spring", "onsen bath"),
        ("Battle Damage", "battle-worn outfit"),
        ("battle damage", "battle-worn outfit"),
        ("Question Mark Menu", "menu key ?"),
        ("question mark menu", "menu key ?"),
        ("Tilde Menu", "menu key `"),
        ("tilde menu", "menu key `"),
        ("Removes skirt from", "Removes the skirt from"),
        ("Braless", "no bra"),
        ("Skirtless", "no skirt"),
        ("Ribbonless", "no ribbon"),
        ("Enhanced Body", "curvier proportions"),
        ("Enhanced Shape", "curvier proportions"),
        ("Bunny Suit", "bunny outfit"),
        ("Stockings", "thigh-high stockings"),
        ("Pantyhose", "tights"),
        ("Garter", "garter belt"),
        ("stock-bust", "default bust size"),
        ("Stock-bust", "default bust size"),
        ("Stock-Bust", "default bust size"),
        ("stock bust", "default bust size"),
        ("thicc-body", "curvier body"),
        ("Thicc-body", "curvier body"),
        ("Bedroom Eyes", "alluring sleepy eyes"),
        ("bedroom eyes", "alluring sleepy eyes"),
        ("Keybind Unlocker", "hotkey unlocker"),
        ("keybind unlocker", "hotkey unlocker"),
        ("Treasure Highlight", "treasure radar"),
        ("pure PAK", "standalone PAK file"),
        ("body mesh", "character 3D mesh"),
        ("triangles", "polygons"),
        ("retexture", "recolor textures"),
        ("Retexture", "Recolor textures"),
        ("minimap", "mini-map"),
        ("Minimap", "Mini-map"),
        ("semi-nude", "partially unclothed"),
        ("Semi-Nude", "partially unclothed"),
        ("Semi Nude", "partially unclothed"),
    ] {
        out = out.replace(from, to);
    }
    out
}

fn map_category_vi(cat: &str) -> &'static str {
    let c = cat.trim().to_ascii_lowercase();
    if c.starts_with("skin") {
        "Trang phục"
    } else if c == "gameplay" {
        "Lối chơi"
    } else if c == "ui" || c == "gui" || c == "hud" {
        "Giao diện"
    } else if c.starts_with("tool") || c == "utilities" {
        "Công cụ"
    } else if c.starts_with("char") {
        "Nhân vật"
    } else if c.starts_with("tex") {
        "Texture"
    } else if c == "audio" || c == "sound" || c == "music" {
        "Âm thanh"
    } else if c == "patches" || c == "fixes" {
        "Bản vá"
    } else if c == "presets" || c == "reshade" || c == "shaders" {
        "Cấu hình đồ họa"
    } else {
        "Khác"
    }
}

fn protect_tokens(s: &str) -> (String, Vec<String>) {
    let mut tokens: Vec<String> = Vec::new();
    let mut push_tok = |val: &str| -> String {
        let id = tokens.len();
        tokens.push(val.to_string());
        format!("SPTK{}X", id)
    };

    // Preserve structured metadata (never translate Author usernames; map Category deterministically)
    let mut pre = String::with_capacity(s.len());
    let mut rem = s;
    while !rem.is_empty() {
        let mut matched_meta = false;
        for (lbl, is_author) in [
            ("Author: ", true),
            ("Author:", true),
            ("Tác giả: ", true),
            ("Tác giả:", true),
            ("Category: ", false),
            ("Category:", false),
        ] {
            if rem.starts_with(lbl) {
                let after = &rem[lbl.len()..];
                let end = after.find(|c| c == '|' || c == '\n' || c == '\r').unwrap_or(after.len());
                let raw_val = &after[..end];
                let val = raw_val.trim();
                let trailing = if raw_val.ends_with(' ') { " " } else { "" };
                if is_author && !val.is_empty() {
                    pre.push_str("Tác giả: ");
                    pre.push_str(&push_tok(val));
                    pre.push_str(trailing);
                    rem = &after[end..];
                    matched_meta = true;
                    break;
                } else if !is_author && !val.is_empty() {
                    pre.push_str("Danh mục: ");
                    pre.push_str(&push_tok(map_category_vi(val)));
                    pre.push_str(trailing);
                    rem = &after[end..];
                    matched_meta = true;
                    break;
                }
            }
        }
        if !matched_meta {
            if rem.starts_with("Source: ") || rem.starts_with("Source:") {
                let len = if rem.starts_with("Source: ") { 8 } else { 7 };
                pre.push_str("Nguồn: ");
                rem = &rem[len..];
            } else {
                let ch = rem.chars().next().unwrap();
                pre.push(ch);
                rem = &rem[ch.len_utf8()..];
            }
        }
    }

    // Preserve URLs, filenames, inline code, hotkeys, and proper/framework names verbatim
    let mut out = String::with_capacity(pre.len());
    let chars: Vec<char> = pre.chars().collect();
    let mut i = 0usize;
    let protected_phrases = [
        "Silver Palace Graphics Toolbox",
        "Silver Palace",
        "SpLocalContent",
        "Emberlit Elegance",
        "Lilia Mare",
        "Midnight Thorns",
        "AutoReload",
        "FreeCamDither",
        "GameBanana",
        "Nexus Mods",
        "OptiScaler",
        "Everlight",
        "ReShade",
        "DLSS 5",
        "DLSS5",
        "MFG 6×",
        "MFG 6x",
        "UE4SS",
        "Aurora",
        "Cinderella",
        "Bentham",
        "Cordelia",
        "Morgane",
        "Ashley",
        "Gratia",
        "Munin",
        "Firtho",
        "Yidhari",
        "Flora",
        "Alf",
        "BC7",
    ];
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        // Skip URLs
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(|c: char| c.is_whitespace() || c == ')' || c == ']' || c == '"').unwrap_or(rest.len());
            let tok = &rest[..end];
            out.push_str(&push_tok(tok));
            i += tok.chars().count();
            continue;
        }
        // Skip backtick code spans
        if chars[i] == '`' {
            if let Some(close) = rest[1..].find('`') {
                let end = close + 2;
                if end <= 64 {
                    let tok = &rest[..end];
                    out.push_str(&push_tok(tok));
                    i += tok.chars().count();
                    continue;
                }
            }
        }
        // Skip known proper/framework phrases on word boundary
        let mut matched_phrase: Option<&str> = None;
        for ph in protected_phrases {
            if rest.starts_with(ph) {
                let prev_ok = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
                let next_char = rest[ph.len()..].chars().next();
                let next_ok = next_char.map(|c| !c.is_ascii_alphanumeric()).unwrap_or(true);
                if prev_ok && next_ok {
                    matched_phrase = Some(ph);
                    break;
                }
            }
        }
        if let Some(ph) = matched_phrase {
            out.push_str(&push_tok(ph));
            i += ph.chars().count();
            continue;
        }
        // Skip file names ending in mod extensions (e.g. foo_51_P.pak, freecam.ini)
        let prev_ok = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        if prev_ok && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
                .unwrap_or(rest.len());
            let word = &rest[..end];
            let wl = word.to_ascii_lowercase();
            let is_file = [".pak", ".ucas", ".utoc", ".ini", ".lua", ".asi", ".dll", ".exe", ".sav", ".json", ".dds"]
                .iter()
                .any(|ext| wl.ends_with(ext) && wl.len() > ext.len());
            let is_hotkey = (word.starts_with('F') || word.starts_with('f'))
                && (2..=3).contains(&word.len())
                && word[1..].parse::<u8>().map(|n| (1..=12).contains(&n)).unwrap_or(false);
            if is_file || is_hotkey {
                out.push_str(&push_tok(word));
                i += word.chars().count();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, tokens)
}

fn restore_tokens(s: &str, tokens: &[String]) -> String {
    let mut out = s.to_string();
    for (idx, val) in tokens.iter().enumerate() {
        let marker = format!("SPTK{}X", idx);
        out = replace_case_insensitive_ascii(&out, &marker, val);
    }
    out
}

fn clean_vi_terms(s: &str) -> String {
    let mut out = s.trim().to_string();
    // Preserve Silver Palace proper names, idiomatic Vietnamese mod wording & framework terms
    for (from, to) in [
        ("作者：", "Tác giả: "),
        ("原址：", "Nguồn gốc: "),
        ("Cô Bé Cinderella", "Cinderella"),
        ("Cô bé Cinderella", "Cinderella"),
        ("Cô bé Lọ Lem", "Cinderella"),
        ("Lọ Lem", "Cinderella"),
        ("Máy Nước Nóng", "Suối nước nóng"),
        ("máy nước nóng", "suối nước nóng"),
        ("tắm onsen", "suối nước nóng"),
        ("Tắm onsen", "Suối nước nóng"),
        ("Thiệt hại trong trận chiến", "Chiến tổn"),
        ("Thiệt hại chiến đấu", "Chiến tổn"),
        ("thiệt hại chiến đấu", "chiến tổn"),
        ("trang phục chiến đấu", "trang phục chiến tổn"),
        ("Hình cong", "Đường cong"),
        ("hình cong", "đường cong"),
        ("Hình nâng cao", "Tôn dáng"),
        ("hình nâng cao", "tôn dáng"),
        ("tỷ lệ đường cong hơn", "tôn dáng"),
        ("Menu dấu hỏi", "Menu phím ?"),
        ("menu dấu hỏi", "menu phím ?"),
        ("Cởi váy", "Bỏ váy"),
        ("cởi váy", "bỏ váy"),
        ("Hộp công cụ đồ họa Silver Palace", "Silver Palace Graphics Toolbox"),
        ("Silver Palace PAK mod ngoại hình:", "Mod ngoại hình Silver Palace:"),
        ("Bản mod ngoại hình Silver Palace PAK:", "Mod ngoại hình Silver Palace:"),
        ("Nữ chính -", "Munin -"),
        ("Nhân vật chính -", "Munin -"),
        ("Nội dung địa phương Sp", "SpLocalContent"),
        ("Hào quang Mod", "Aurora Mod"),
        ("Mod Hào quang", "Aurora Mod"),
        ("Danh mục: Da", "Danh mục: Trang phục"),
        ("Thể loại: Trò chơi", "Danh mục: Lối chơi"),
        ("Khác/Khác", "Khác"),
        ("Mắt phòng ngủ", "Mắt quyến rũ"),
        ("mắt phòng ngủ", "mắt quyến rũ"),
        ("trình mở khóa liên kết phím", "Mở khóa gán phím"),
        ("Trình mở khóa liên kết phím", "Mở khóa gán phím"),
        ("Hệ thực vật", "Flora"),
        ("hình tam giác", "đa giác"),
        ("lưới cơ thể", "mô hình cơ thể"),
        ("kết cấu và vật lý", "texture và vật lý"),
        ("bản đồ nhỏ", "minimap"),
        ("định dạng PAK thuần túy", "tệp PAK thuần"),
        ("không có áo ngực", "không áo lót"),
        ("Không có áo ngực", "Không áo lót"),
        ("Giá đỡ khởi động", "Ủng"),
        ("Đổi màu họa tiết", "Đổi màu texture"),
        ("đổi màu họa tiết", "đổi màu texture"),
        ("trên bộ điều khiển", "trên tay cầm"),
        ("bộ điều khiển", "tay cầm"),
        ("phím menu?", "menu phím ?"),
        ("Muning", "Munin"),
        ("- Bán thân", "- Ngực mặc định"),
        ("bộ đồ thỏ", "trang phục thỏ"),
        ("bộ công cụ", "launcher"),
        ("Bộ công cụ", "Launcher"),
        ("tập tin", "tệp"),
        ("Tập tin", "Tệp"),
        ("trò chơi", "game"),
    ] {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    for prefix in ["Đưa cho ", "Tặng "] {
        if let Some(rest) = out.strip_prefix(prefix) {
            out = format!("Thay cho {}", rest);
        }
    }
    out
}

fn has_vi_diacritics(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            'ă' | 'Ă' | 'â' | 'Â' | 'đ' | 'Đ' | 'ê' | 'Ê' | 'ô' | 'Ô' | 'ơ' | 'Ơ' | 'ư' | 'Ư'
                | 'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ'
                | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ'
                | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị'
                | 'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ'
                | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' | 'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ'
                | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ'
        )
    })
}

/// Skip translating strings that do not benefit from MT (proper nouns, short mod codenames,
/// acronyms, versions, URLs, filenames, or already-Vietnamese text).
fn should_skip_translate(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || has_vi_diacritics(t) {
        return true;
    }
    // Always translate Chinese text
    if t.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return false;
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return true;
    }
    // Short titles: skip if all tokens are proper names / versions / gaming loanwords
    let tokens: Vec<&str> = t
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .filter(|w| !w.is_empty())
        .collect();
    if tokens.is_empty() {
        return true;
    }
    let keep_words = [
        "munin", "cinderella", "bentham", "cordelia", "morgane", "ashley", "gratia", "firtho",
        "alf", "yidhari", "flora", "lilia", "mare", "bianxin", "morelikeaaa", "aurora",
        "silver", "palace", "reshade", "dlss", "dlss5", "mfg", "ue4ss", "freecam", "antidither",
        "bikini", "gothic", "valkyrie", "maid", "og", "mod", "mods", "pak", "ui", "hud", "fps",
        "uid", "hdr", "beta", "alpha", "pro", "hd", "4k", "v1", "v2", "v3", "v4", "v5", "fix",
        "dlc", "alt", "var", "og", "mesh", "lua", "asi", "ini", "dds", "bc7", "emberlit",
        "elegance", "midnight", "thorns", "full", "toggle", "slim", "curvy", "thicc",
    ];
    if tokens.len() <= 4
        && tokens.iter().all(|tok| {
            let wl = tok.to_ascii_lowercase();
            let is_ver = wl
                .trim_start_matches('v')
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.')
                && wl.chars().any(|c| c.is_ascii_digit());
            let is_acronym = tok.len() <= 5 && tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            is_ver || is_acronym || keep_words.contains(&wl.as_str())
        })
    {
        return true;
    }
    false
}

fn load_gemini_key(cache_path: &Path) -> Option<String> {
    if let Ok(k) = std::env::var("GEMINI_API_KEY") {
        let t = k.trim().to_string();
        if t.len() >= 16 {
            return Some(t);
        }
    }
    let key_file = cache_path.parent()?.join("gemini-api-key.txt");
    let raw = fs::read_to_string(key_file).ok()?;
    let t = raw.trim().to_string();
    if t.len() >= 16 && !t.chars().any(|c| c.is_whitespace()) {
        Some(t)
    } else {
        None
    }
}

/// Optional Gemini 2.5 Flash Lite batch translation for natural gaming-community Vietnamese.
fn gemini_translate_batch(agent: &ureq::Agent, key: &str, texts: &[String]) -> Option<Vec<String>> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-lite:generateContent?key={}",
        percent_encode(key)
    );
    let input_json = serde_json::to_string(texts).ok()?;
    let prompt = format!(
        "Dịch mảng JSON sau sang tiếng Việt tự nhiên, ngắn gọn chuẩn cộng đồng mod game Silver Palace. \
Giữ nguyên tên nhân vật, username sau 'Author:' (đổi thành 'Tác giả:'), URL, phím tắt (F1-F12, Alt+O, End...), \
tên tệp và thuật ngữ như Bikini, Gothic, PAK, ReShade, DLSS5, FreeCam, Anti-Dither, UI, HUD, FPS, UID. \
Ánh xạ Category: Skins -> Trang phục, Gameplay -> Lối chơi, Misc/Other -> Khác. \
Chỉ trả về mảng JSON thuần gồm đúng {} chuỗi, không giải thích:\n{}",
        texts.len(),
        input_json
    );
    let body = serde_json::json!({
        "contents": [{ "parts": [{ "text": prompt }] }],
        "generationConfig": { "temperature": 0.15, "responseMimeType": "application/json" }
    });
    let mut resp = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .send_json(body)
        .ok()?;
    let val: serde_json::Value = resp.body_mut().read_json().ok()?;
    let raw_txt = val
        .get("candidates")?
        .get(0)?
        .get("content")?
        .get("parts")?
        .get(0)?
        .get("text")?
        .as_str()?;
    let parsed: Vec<String> = serde_json::from_str(raw_txt.trim()).ok()?;
    if parsed.len() == texts.len() {
        Some(parsed.into_iter().map(|s| clean_vi_terms(&s)).collect())
    } else {
        None
    }
}

fn item_sig(it: &TranslateReqItem) -> String {
    format!("v4|{}|{}|{}", it.updated_at, it.name, it.name_en)
}

fn pick_src_title(it: &TranslateReqItem) -> String {
    let en = it.name_en.trim();
    if !en.is_empty() {
        en.to_string()
    } else {
        it.name.trim().to_string()
    }
}

fn pick_src_desc(it: &TranslateReqItem) -> String {
    let en = it.desc_en.trim();
    if !en.is_empty() {
        en.to_string()
    } else {
        it.desc.trim().to_string()
    }
}

/// Translate a single mod item cleanly (used as fallback if batch splitting mismatches).
fn translate_single_item(agent: &ureq::Agent, it: &TranslateReqItem) -> TranslatedEntry {
    let tr = |txt: &str| -> String {
        let t = txt.trim();
        if t.is_empty() {
            return String::new();
        }
        let sl = detect_source_lang(t);
        google_translate_vi(agent, t, sl).unwrap_or_else(|_| t.to_string())
    };
    TranslatedEntry {
        sig: item_sig(it),
        name_vi: tr(&pick_src_title(it)),
        desc_vi: tr(&pick_src_desc(it)),
        variant_vi: tr(&it.variant),
        collection_vi: tr(&it.collection),
    }
}

/// Batch-translate a list of same-language strings via numbered markers `[9001]`, `[9002]`, ...
fn translate_batch_lang(agent: &ureq::Agent, texts: &[String], sl: &str) -> Vec<String> {
    let mut out = texts.to_vec();
    let mut i = 0usize;
    while i < texts.len() {
        let mut end = i;
        let mut chars = 0usize;
        while end < texts.len() && (end - i) < 18 {
            let len = texts[end].len() + 12;
            if end > i && chars + len > 2800 {
                break;
            }
            chars += len;
            end += 1;
        }
        let slice = &texts[i..end];
        let mut payload = String::new();
        for (k, s) in slice.iter().enumerate() {
            if k > 0 {
                payload.push('\n');
            }
            payload.push_str(&format!("[{}]\n{}", 9001 + k, s));
        }
        let mut ok = false;
        if let Ok(joined) = google_translate_vi(agent, &payload, sl) {
            let mut pos: Vec<(usize, usize)> = Vec::with_capacity(slice.len());
            let mut cursor = 0usize;
            let mut all = true;
            for k in 0..slice.len() {
                let marker = format!("[{}]", 9001 + k);
                if let Some(rel) = joined[cursor..].find(&marker) {
                    let s_pos = cursor + rel;
                    let e_pos = s_pos + marker.len();
                    pos.push((s_pos, e_pos));
                    cursor = e_pos;
                } else {
                    all = false;
                    break;
                }
            }
            if all && pos.len() == slice.len() {
                for k in 0..slice.len() {
                    let vs = pos[k].1;
                    let ve = if k + 1 < pos.len() { pos[k + 1].0 } else { joined.len() };
                    out[i + k] = clean_vi_terms(joined[vs..ve].trim());
                }
                ok = true;
            }
        }
        if !ok {
            for k in 0..slice.len() {
                if let Ok(t) = google_translate_vi(agent, &slice[k], sl) {
                    out[i + k] = t;
                }
            }
        }
        i = end;
    }
    out
}

/// Batch-translate Workshop mod entries into Vietnamese with persistent disk caching.
pub fn translate_workshop(input_path: &Path, cache_path: &Path, force: bool) -> Result<String, String> {
    let raw_req = fs::read_to_string(input_path)
        .map_err(|e| format!("Failed reading translate input: {}", e))?;
    let items: Vec<TranslateReqItem> =
        serde_json::from_str(&raw_req).map_err(|e| format!("Invalid translate input JSON: {}", e))?;

    let mut cache: HashMap<String, TranslatedEntry> = if cache_path.is_file() {
        fs::read_to_string(cache_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    } else {
        HashMap::new()
    };

    let mut pending: Vec<&TranslateReqItem> = Vec::new();
    for it in &items {
        let key = it.id.to_string();
        let sig = item_sig(it);
        let hit = !force
            && cache
                .get(&key)
                .map(|c| c.sig == sig && !c.name_vi.is_empty())
                .unwrap_or(false);
        if !hit {
            pending.push(it);
        }
    }

    if !pending.is_empty() {
        let agent = build_agent(15);
        let gemini_key = load_gemini_key(cache_path);
        // Split non-empty fields strictly by source language (en vs zh-CN), skipping proper nouns / already-VI text
        let mut en_refs: Vec<(usize, u8)> = Vec::new();
        let mut en_texts: Vec<String> = Vec::new();
        let mut zh_refs: Vec<(usize, u8)> = Vec::new();
        let mut zh_texts: Vec<String> = Vec::new();
        let mut auto_refs: Vec<(usize, u8)> = Vec::new();
        let mut auto_texts: Vec<String> = Vec::new();
        let mut kept: Vec<(usize, u8, String)> = Vec::new();

        for (pi, it) in pending.iter().enumerate() {
            for (fk, txt) in [
                (0u8, pick_src_title(it)),
                (1u8, pick_src_desc(it)),
                (2u8, it.variant.trim().to_string()),
                (3u8, it.collection.trim().to_string()),
            ] {
                if txt.is_empty() {
                    continue;
                }
                if should_skip_translate(&txt) {
                    kept.push((pi, fk, clean_vi_terms(&txt)));
                    continue;
                }
                match detect_source_lang(&txt) {
                    "zh-CN" => {
                        zh_refs.push((pi, fk));
                        zh_texts.push(txt);
                    }
                    "auto" => {
                        auto_refs.push((pi, fk));
                        auto_texts.push(txt);
                    }
                    _ => {
                        en_refs.push((pi, fk));
                        en_texts.push(txt);
                    }
                }
            }
        }

        let translate_group = |texts: &[String], sl: &str| -> Vec<String> {
            if let Some(ref gk) = gemini_key {
                let mut out = Vec::with_capacity(texts.len());
                let mut all_ok = true;
                for chunk in texts.chunks(12) {
                    if let Some(res) = gemini_translate_batch(&agent, gk, chunk) {
                        out.extend(res);
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok && out.len() == texts.len() {
                    return out;
                }
            }
            translate_batch_lang(&agent, texts, sl)
        };

        let en_done = if !en_texts.is_empty() {
            translate_group(&en_texts, "en")
        } else {
            Vec::new()
        };
        let zh_done = if !zh_texts.is_empty() {
            translate_group(&zh_texts, "zh-CN")
        } else {
            Vec::new()
        };
        let auto_done = if !auto_texts.is_empty() {
            translate_group(&auto_texts, "auto")
        } else {
            Vec::new()
        };

        let mut entries: Vec<TranslatedEntry> = pending
            .iter()
            .map(|it| TranslatedEntry {
                sig: item_sig(it),
                ..Default::default()
            })
            .collect();

        for (pi, fk, val) in kept {
            match fk {
                0 => entries[pi].name_vi = val,
                1 => entries[pi].desc_vi = val,
                2 => entries[pi].variant_vi = val,
                _ => entries[pi].collection_vi = val,
            }
        }

        for ((pi, fk), val) in en_refs
            .into_iter()
            .zip(en_done.into_iter())
            .chain(zh_refs.into_iter().zip(zh_done.into_iter()))
            .chain(auto_refs.into_iter().zip(auto_done.into_iter()))
        {
            match fk {
                0 => entries[pi].name_vi = val,
                1 => entries[pi].desc_vi = val,
                2 => entries[pi].variant_vi = val,
                3 => entries[pi].collection_vi = val,
                _ => {}
            }
        }

        for (pi, it) in pending.iter().enumerate() {
            if entries[pi].name_vi.is_empty() {
                entries[pi] = translate_single_item(&agent, it);
            }
            let key = it.id.to_string();
            if entries[pi].name_vi.is_empty() {
                // Keep prior cached entry if network failed transiently
                continue;
            }
            if entries[pi].desc_vi.is_empty() {
                if let Some(prev) = cache.get(&key) {
                    if !prev.desc_vi.is_empty() {
                        entries[pi].desc_vi = prev.desc_vi.clone();
                    }
                }
            }
            cache.insert(key, entries[pi].clone());
        }

        // Persist cache atomically
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = cache_path.with_extension("json.tmp");
        if let Ok(serialized) = serde_json::to_string_pretty(&cache) {
            if fs::write(&tmp, serialized).is_ok() {
                let _ = fs::rename(&tmp, cache_path);
            }
        }
    }

    // Output subset matching requested items
    let mut out_map: HashMap<String, TranslatedEntry> = HashMap::new();
    for it in &items {
        let key = it.id.to_string();
        if let Some(entry) = cache.get(&key) {
            out_map.insert(key, entry.clone());
        }
    }
    serde_json::to_string(&out_map).map_err(|e| e.to_string())
}

pub fn extract_gamebanana_mod_id(url_or_text: &str) -> Option<u64> {
    let lower = url_or_text.to_ascii_lowercase();
    let idx = lower.find("gamebanana.com/mods/")?;
    let rest = &url_or_text[idx + "gamebanana.com/mods/".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c| c == '.' || c == ' ');
    let limited: String = trimmed.chars().take(72).collect();
    let final_s = limited.trim().trim_end_matches('.');
    if final_s.is_empty() {
        "SilverPalaceMod".to_string()
    } else {
        final_s.to_string()
    }
}

fn tokenize_ascii(s: &str) -> HashSet<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 2)
        .map(|w| w.to_string())
        .collect()
}

#[derive(Debug, Deserialize)]
pub struct GbFile {
    #[serde(rename = "_sFile", default)]
    file: String,
    #[serde(rename = "_nFilesize", default)]
    size: u64,
    #[serde(rename = "_sDownloadUrl", default)]
    url: String,
    #[serde(rename = "_sDescription", default)]
    desc: String,
    #[serde(rename = "_bIsArchived", default)]
    archived: bool,
    #[serde(rename = "_tsDateAdded", default)]
    added_ts: i64,
}

#[derive(Debug, Deserialize)]
pub struct GbProfile {
    #[serde(rename = "_aFiles", default)]
    files: Vec<GbFile>,
}

pub fn archive_ext(file_name: &str) -> Option<&'static str> {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        Some("zip")
    } else if lower.ends_with(".7z") {
        Some("7z")
    } else if lower.ends_with(".rar") {
        Some("rar")
    } else if lower.ends_with(".pak") {
        Some("pak")
    } else if lower.ends_with(".asi") {
        Some("asi")
    } else if lower.ends_with(".lua") {
        Some("lua")
    } else if lower.ends_with(".ini") {
        Some("ini")
    } else if lower.ends_with(".dll") {
        Some("dll")
    } else {
        None
    }
}

fn expand_variant_hints(raw: &str) -> (HashSet<String>, Vec<&'static str>) {
    let mut toks = tokenize_ascii(raw);
    let low = raw.to_ascii_lowercase();
    let mut avoid: Vec<&'static str> = Vec::new();

    let wants_no_toggle = low.contains("no toggle")
        || low.contains("notoggle")
        || raw.contains("无切换")
        || low.contains("không chuyển đổi");
    let wants_full_toggle = !wants_no_toggle
        && (low.contains("full")
            || low.contains("toggle")
            || raw.contains("完整")
            || raw.contains("切换")
            || low.contains("đầy đủ")
            || low.contains("chuyển đổi"));
    if wants_full_toggle {
        for k in ["full", "toggle"] {
            toks.insert(k.to_string());
        }
        avoid.push("no toggle");
        avoid.push("notoggle");
    } else if wants_no_toggle {
        toks.insert("notoggle".to_string());
        toks.insert("simple".to_string());
    }

    let wants_thicc = low.contains("thicc")
        || low.contains("curvy")
        || low.contains("busty")
        || raw.contains("丰满")
        || low.contains("đầy đặn");
    let wants_standard = !wants_thicc
        && (low.contains("standard")
            || low.contains("normal")
            || raw.contains("标准")
            || low.contains("chuẩn"));
    if wants_thicc {
        for k in ["thicc", "curvy", "busty"] {
            toks.insert(k.to_string());
        }
    } else if wants_standard {
        for k in ["standard", "normal"] {
            toks.insert(k.to_string());
        }
        avoid.push("thicc");
        avoid.push("curvy");
    }

    if raw.contains("已装框架") || low.contains("no splocal") {
        avoid.push("firstmod");
        avoid.push("withsplocalcontent");
    }
    if raw.contains("低配") || low.contains("200k") || low.contains("low") {
        for k in ["low", "200k", "lite"] {
            toks.insert(k.to_string());
        }
    }
    if raw.contains("高品质") || low.contains("400k") {
        for k in ["high", "400k"] {
            toks.insert(k.to_string());
        }
    }
    if raw.contains("120万") || low.contains("1.2m") {
        for k in ["120", "1200k", "full", "ultra"] {
            toks.insert(k.to_string());
        }
    }
    if raw.contains("无裙") || low.contains("no skirt") || low.contains("không váy") {
        toks.insert("noskirt".to_string());
        toks.insert("skirtless".to_string());
    }
    (toks, avoid)
}

pub fn pick_best_gb_file<'a>(
    files: &'a [GbFile],
    expected_size: u64,
    title: &str,
    variant: &str,
) -> Option<&'a GbFile> {
    let candidates: Vec<&GbFile> = files
        .iter()
        .filter(|f| !f.url.is_empty() && !f.archived && archive_ext(&f.file).is_some())
        .collect();
    if candidates.is_empty() {
        return files
            .iter()
            .find(|f| !f.url.is_empty() && archive_ext(&f.file).is_some());
    }
    if candidates.len() == 1 {
        return Some(candidates[0]);
    }

    let combined_hint = format!("{} {}", title, variant);
    let (hint_tokens, avoid_phrases) = expand_variant_hints(&combined_hint);
    let is_generic_pick = expected_size == 0 && variant.trim().is_empty();
    let max_ts = candidates.iter().map(|f| f.added_ts).max().unwrap_or(0);
    let min_ts = candidates.iter().map(|f| f.added_ts).min().unwrap_or(0);
    let has_distinct_ts = max_ts > 0 && max_ts > min_ts;
    let mut best = candidates[0];
    let mut best_score: i64 = i64::MIN;

    for (idx, f) in candidates.iter().enumerate() {
        let mut score: i64 = 0;
        // Prefer closest file size match to Modulus metadata (plus smooth ratio proximity when repacked)
        if expected_size > 0 && f.size > 0 {
            let diff = f.size.abs_diff(expected_size) as f64;
            let ratio = diff / (expected_size.max(1) as f64);
            if ratio <= 0.05 {
                score += 120;
            } else if ratio <= 0.15 {
                score += 80;
            } else if ratio <= 0.35 {
                score += 30;
            }
            let min_s = f.size.min(expected_size) as f64;
            let max_s = f.size.max(expected_size).max(1) as f64;
            score += ((min_s / max_s) * 25.0).round() as i64;
        }
        // Token overlap with filename + description
        let file_low = f.file.to_ascii_lowercase();
        let meta_low = format!("{} {}", f.file, f.desc).to_ascii_lowercase();
        let f_toks = tokenize_ascii(&meta_low);
        let overlap = hint_tokens.intersection(&f_toks).count() as i64;
        score += overlap * 18;
        // Explicit avoidance penalties (e.g. avoid "no toggle" when full/toggle requested, avoid "thicc" for standard)
        for bad in &avoid_phrases {
            if meta_low.contains(bad) {
                score -= 60;
            }
        }
        // Deprioritize non-mod auxiliary packages (media packs, readme-only zips, helper stubs, icons-only)
        let is_aux_media = file_low.contains("images_and_videos")
            || file_low.contains("screenshot")
            || file_low.contains("preview")
            || meta_low.contains("images and videos")
            || file_low.contains("readme")
            || meta_low.contains("readme file only")
            || meta_low.contains("source only");
        let is_helper_stub = (file_low == "splocalcontent.zip" || file_low.starts_with("splocalcontent"))
            && f.size > 0
            && f.size < 4096;
        if is_aux_media || is_helper_stub {
            score -= 95;
        }
        if file_low.contains("iconsonly")
            || meta_low.contains("icons-only")
            || meta_low.contains("icons only")
        {
            score -= 45;
        }
        // Deprioritize known-broken modular ASI builds (e.g. #756954 SP_SideKeys.asi, which
        // the author explicitly warned breaks game startup and recommends the original exe zip).
        if file_low.contains("sidekeys-asi")
            || file_low.contains("sidekeys_asi")
            || file_low.contains("sp_sidekeys")
        {
            score -= 120;
        }
        if is_generic_pick {
            // Prefer native PAK / Aurora / Everlight builds when no specific variant was requested
            // (do NOT blindly boost experimental "-asi" packages over working standalone tools).
            if f_toks.contains("aurora")
                || f_toks.contains("everlight")
                || f_toks.contains("pak")
            {
                score += 35;
            }
            // Prefer the most recently uploaded archive when no specific variant/size was requested
            if has_distinct_ts && f.added_ts == max_ts {
                score += 18;
            }
            if meta_low.contains("firstmod") || meta_low.contains("withsplocalcontent") {
                score -= 15;
            }
        }
        // Slight tie-breaker toward first (primary) file
        if idx == 0 {
            score += 2;
        }
        if score > best_score {
            best_score = score;
            best = f;
        }
    }
    Some(best)
}

fn stream_download(agent: &ureq::Agent, url: &str, dst: &Path) -> Result<u64, String> {
    // Routed through core::net::download: .part + Range/ETag resume, retries, allowlist,
    // size verification. The agent param is kept for signature compatibility with the
    // original helper; the download manager builds its own agent with the same UA/timeouts.
    let _ = agent;
    let mut opts = crate::net::DownloadOpts::new(url, dst);
    opts.extra_headers = Vec::new();
    crate::net::download(&opts)
}

pub fn download_workshop_mod(
    gb_url: &str,
    title: &str,
    variant: &str,
    expected_size: u64,
    image_url: Option<&str>,
    out_dir: &Path,
) -> Result<String, String> {
    let gb_id = extract_gamebanana_mod_id(gb_url)
        .ok_or_else(|| "No public GameBanana download link found for this mod.".to_string())?;

    let agent = build_agent(600);
    let gb_api = crate::testenv::var("SILVERNIA_GB_API_BASE").unwrap_or_else(|| "https://gamebanana.com/apiv11".to_string());
    let profile_url = format!("{}/Mod/{}/ProfilePage", gb_api, gb_id);
    let mut resp = agent
        .get(&profile_url)
        .call()
        .map_err(|e| format!("Failed reaching GameBanana API (mod {}): {}", gb_id, e))?;
    let profile: GbProfile = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid GameBanana API JSON: {}", e))?;

    let picked = pick_best_gb_file(&profile.files, expected_size, title, variant)
        .ok_or_else(|| format!("GameBanana mod {} has no downloadable archive file.", gb_id))?;
    let ext = archive_ext(&picked.file).unwrap_or("zip");

    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let stem = sanitize_filename(title);
    let file_name = format!("{}.{}", stem, ext);
    let dst = out_dir.join(&file_name);

    let size = stream_download(&agent, &picked.url, &dst)?;

    // Optional cover image download for Mod Library thumbnail
    let mut cover_path: Option<String> = None;
    if let Some(img) = image_url.filter(|s| s.starts_with("http://") || s.starts_with("https://")) {
        let img_ext = if img.to_ascii_lowercase().contains(".png") {
            "png"
        } else if img.to_ascii_lowercase().contains(".webp") {
            "webp"
        } else {
            "jpg"
        };
        let cover_dst: PathBuf = out_dir.join(format!("{}.cover.{}", stem, img_ext));
        if stream_download(&agent, img, &cover_dst).is_ok() {
            cover_path = Some(cover_dst.to_string_lossy().to_string());
        }
    }

    let result = DownloadResult {
        ok: true,
        file_path: dst.to_string_lossy().to_string(),
        file_name,
        file_size: size,
        cover_path,
        gb_mod_id: gb_id,
        gb_file: picked.file.clone(),
    };
    serde_json::to_string(&result).map_err(|e| e.to_string())
}

// === Multi-source Workshop Fetchers: GameBanana (gameId 24145) & Nexus Mods (silverpalace) ===

pub const GB_ID_OFFSET: u64 = 100_000_000;
pub const NEXUS_ID_OFFSET: u64 = 200_000_000;

fn infer_character_name(title: &str, cat: &str) -> String {
    let hay = format!("{} {}", title, cat).to_ascii_lowercase();
    for (needle, zh) in [
        ("munin", "女主"),
        ("protagonist", "女主"),
        ("female mc", "女主"),
        ("fmc", "女主"),
        ("cinderella", "灰姑娘"),
        ("gratia", "格拉蒂亚"),
        ("cordelia", "科迪莉亚"),
        ("bentham", "边沁"),
        ("cynthia", "辛西娅"),
        ("argos", "阿尔戈斯"),
        ("bunsen", "本森"),
        ("alf", "阿尔夫"),
        ("fes", "菲斯"),
        ("firtho", "菲尔托"),
        ("gameplay", "功能"),
        ("other/misc", "功能"),
        ("miscellaneous", "功能"),
        ("controller", "功能"),
        ("cursor", "功能"),
        ("font", "功能"),
        ("fps", "功能"),
        ("ui", "功能"),
        ("hud", "功能"),
        ("camera", "功能"),
        ("shader", "功能"),
    ] {
        if hay.contains(needle) {
            return zh.to_string();
        }
    }
    String::new()
}

fn unix_ts_to_iso(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S.000").to_string())
        .unwrap_or_default()
}

fn fetch_gamebanana_catalog() -> Result<Vec<serde_json::Value>, String> {
    let agent = build_agent(20);
    let gb_api = crate::testenv::var("SILVERNIA_GB_API_BASE").unwrap_or_else(|| "https://gamebanana.com/apiv11".to_string());
    let mut out: Vec<serde_json::Value> = Vec::new();
    for page in 1..=4 {
        let url = format!(
            "{}/Mod/Index?_nPerpage=50&_aFilters[Generic_Game]=24145&_sSort=Generic_Newest&_nPage={}",
            gb_api, page
        );
        let mut resp = agent
            .get(&url)
            .call()
            .map_err(|e| format!("GameBanana catalog page {} failed: {}", page, e))?;
        let j: serde_json::Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| format!("Invalid GameBanana JSON: {}", e))?;
        let Some(recs) = j.get("_aRecords").and_then(|v| v.as_array()) else {
            break;
        };
        for rec in recs {
            let gb_id = rec.get("_idRow").and_then(|v| v.as_u64()).unwrap_or(0);
            if gb_id == 0 {
                continue;
            }
            if rec.get("_bIsObsolete").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            }
            let name = rec
                .get("_sName")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let profile_url = rec
                .get("_sProfileUrl")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("https://gamebanana.com/mods/{}", gb_id));
            let author = rec
                .get("_aSubmitter")
                .and_then(|u| u.get("_sName"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let cat = rec
                .get("_aRootCategory")
                .and_then(|c| c.get("_sName"))
                .and_then(|v| v.as_str())
                .unwrap_or("Mod")
                .to_string();
            let version = rec
                .get("_sVersion")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("1.0")
                .to_string();
            let ts_mod = rec
                .get("_tsDateModified")
                .and_then(|v| v.as_i64())
                .filter(|&t| t > 0)
                .or_else(|| rec.get("_tsDateAdded").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            let updated_at = unix_ts_to_iso(ts_mod);
            let views = rec.get("_nViewCount").and_then(|v| v.as_u64()).unwrap_or(0);
            let has_files = rec.get("_bHasFiles").and_then(|v| v.as_bool()).unwrap_or(true);

            let mut images: Vec<String> = Vec::new();
            if let Some(arr) = rec
                .get("_aPreviewMedia")
                .and_then(|m| m.get("_aImages"))
                .and_then(|a| a.as_array())
            {
                for img in arr.iter().take(6) {
                    let base = img.get("_sBaseUrl").and_then(|v| v.as_str()).unwrap_or("");
                    let file = img
                        .get("_sFile530")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| img.get("_sFile").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    if !base.is_empty() && !file.is_empty() {
                        images.push(format!("{}/{}", base.trim_end_matches('/'), file));
                    }
                }
            }
            let image_url = images.first().cloned().unwrap_or_default();
            let character_name = infer_character_name(&name, &cat);
            let desc_en = format!(
                "Category: {} | Author: {} | Source: {}",
                cat,
                if author.is_empty() { "Community" } else { &author },
                profile_url
            );

            out.push(serde_json::json!({
                "id": GB_ID_OFFSET + gb_id,
                "kind": "pak",
                "gameId": "silver-palace",
                "catalogSource": "gamebanana",
                "gbModId": gb_id,
                "gbModUrl": if has_files { serde_json::Value::String(profile_url.clone()) } else { serde_json::Value::Null },
                "name": name,
                "nameEn": name,
                "characterName": character_name,
                "characterAliases": [],
                "author": author,
                "description": desc_en,
                "descriptionEn": desc_en,
                "version": version,
                "gameVersion": "v1.0",
                "imageUrl": image_url,
                "images": images,
                "tags": [{ "name": cat, "nameEn": cat }],
                "downloadCount": views,
                "updatedAt": updated_at,
                "fileSize": 0,
                "hasDirectInstall": has_files,
                "pageUrl": profile_url,
                "sources": [{ "id": "gamebanana", "label": "GameBanana", "url": profile_url }]
            }));
        }
        if recs.len() < 50 {
            break;
        }
    }
    Ok(out)
}

fn strip_bbcode_and_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(600));
    let mut in_tag = false;
    let mut tag_end = '>';
    for ch in s.chars() {
        if !in_tag && (ch == '<' || ch == '[') {
            in_tag = true;
            tag_end = if ch == '<' { '>' } else { ']' };
            continue;
        }
        if in_tag {
            if ch == tag_end {
                in_tag = false;
            }
            continue;
        }
        out.push(ch);
        if out.len() >= 520 {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fetch_nexus_catalog() -> Result<Vec<serde_json::Value>, String> {
    let agent = build_agent(20);
    let body = serde_json::json!({
        "query": "query { mods(filter: { gameDomainName: { value: \"silverpalace\", op: EQUALS } }, count: 80, sort: { updatedAt: { direction: DESC } }) { totalCount nodes { modId name summary description version author pictureUrl thumbnailUrl downloads updatedAt createdAt fileSize modCategory { name } } } }"
    });
    let mut resp = agent
        .post(&crate::testenv::var("SILVERNIA_NEXUS_GRAPHQL").unwrap_or_else(|| "https://api.nexusmods.com/v2/graphql".to_string()))
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|e| format!("Nexus GraphQL failed: {}", e))?;
    let j: serde_json::Value = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid Nexus JSON: {}", e))?;

    let mut out: Vec<serde_json::Value> = Vec::new();
    let Some(nodes) = j
        .get("data")
        .and_then(|d| d.get("mods"))
        .and_then(|m| m.get("nodes"))
        .and_then(|n| n.as_array())
    else {
        return Ok(out);
    };

    for m in nodes {
        let nexus_id = m.get("modId").and_then(|v| v.as_u64()).unwrap_or(0);
        if nexus_id == 0 {
            continue;
        }
        let name = m
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let summary = m
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let raw_desc = m.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let desc = if !summary.is_empty() {
            summary
        } else {
            strip_bbcode_and_html(raw_desc)
        };
        let author = m
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let version = m
            .get("version")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("1.0")
            .to_string();
        let cat = m
            .get("modCategory")
            .and_then(|c| c.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Mod")
            .to_string();
        let pic = m
            .get("pictureUrl")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| m.get("thumbnailUrl").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let images: Vec<String> = if pic.is_empty() { vec![] } else { vec![pic.clone()] };
        let downloads = m.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0);
        let file_size_kb = m.get("fileSize").and_then(|v| v.as_u64()).unwrap_or(0);
        let updated_raw = m
            .get("updatedAt")
            .and_then(|v| v.as_str())
            .or_else(|| m.get("createdAt").and_then(|v| v.as_str()))
            .unwrap_or("");
        let updated_at = updated_raw.replace('T', " ").trim_end_matches('Z').to_string();
        let page_url = format!(
            "https://www.nexusmods.com/silverpalace/mods/{}?tab=files",
            nexus_id
        );
        let character_name = infer_character_name(&name, &cat);

        out.push(serde_json::json!({
            "id": NEXUS_ID_OFFSET + nexus_id,
            "kind": "pak",
            "gameId": "silver-palace",
            "catalogSource": "nexus",
            "nexusModId": nexus_id,
            "name": name,
            "nameEn": name,
            "characterName": character_name,
            "characterAliases": [],
            "author": author,
            "description": desc,
            "descriptionEn": desc,
            "version": version,
            "gameVersion": "v1.0",
            "imageUrl": pic,
            "images": images,
            "tags": [{ "name": cat, "nameEn": cat }],
            "downloadCount": downloads,
            "updatedAt": updated_at,
            "fileSize": file_size_kb.saturating_mul(1024),
            "hasDirectInstall": false,
            "pageUrl": page_url,
            "sources": [{ "id": "nexus", "label": "Nexus Mods", "url": page_url }]
        }));
    }
    Ok(out)
}

/// Fetch GameBanana (24145) + Nexus Mods (silverpalace) catalogs in parallel and save local cache.
pub fn fetch_extra_catalogs(cache_path: &Path) -> Result<String, String> {
    let (gb_res, nx_res) = std::thread::scope(|s| {
        let h_gb = s.spawn(fetch_gamebanana_catalog);
        let h_nx = s.spawn(fetch_nexus_catalog);
        (
            h_gb.join().unwrap_or_else(|_| Err("GB thread panicked".into())),
            h_nx.join().unwrap_or_else(|_| Err("Nexus thread panicked".into())),
        )
    });

    // Preserve previous cached items per source if one remote source is temporarily unreachable
    let prev: serde_json::Value = if cache_path.is_file() {
        fs::read_to_string(cache_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    let gb_items = match gb_res {
        Ok(v) if !v.is_empty() => v,
        _ => prev
            .get("gamebanana")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
    };
    let nx_items = match nx_res {
        Ok(v) if !v.is_empty() => v,
        _ => prev
            .get("nexus")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default(),
    };

    let payload = serde_json::json!({
        "ok": true,
        "syncedAt": chrono::Utc::now().to_rfc3339(),
        "gamebanana": gb_items,
        "nexus": nx_items,
    });

    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = cache_path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string(&payload) {
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, cache_path);
        }
    }
    serde_json::to_string(&payload).map_err(|e| e.to_string())
}

/// Download a Nexus Mods archive using the user's own official Nexus Mods personal API key.
pub fn download_nexus_mod(
    nexus_mod_id: u64,
    api_key: &str,
    title: &str,
    image_url: Option<&str>,
    out_dir: &Path,
) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("NEXUS_KEY_REQUIRED".into());
    }
    let agent = build_agent(120);
    let nexus_api = crate::testenv::var("SILVERNIA_NEXUS_API_BASE").unwrap_or_else(|| "https://api.nexusmods.com/v1".to_string());
    let files_url = format!(
        "{}/games/silverpalace/mods/{}/files.json",
        nexus_api, nexus_mod_id
    );
    let mut f_resp = agent
        .get(&files_url)
        .header("apikey", key)
        .call()
        .map_err(|e| format!("Nexus API files error: {}", e))?;
    let fj: serde_json::Value = f_resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid Nexus files JSON: {}", e))?;
    let files = fj
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or("No files found on Nexus Mods.")?;

    let picked = files
        .iter()
        .filter(|f| {
            let fnm = f.get("file_name").and_then(|v| v.as_str()).unwrap_or("");
            archive_ext(fnm).is_some()
        })
        .max_by_key(|f| {
            let is_primary = f.get("is_primary").and_then(|v| v.as_bool()).unwrap_or(false) as u64;
            let cat_id = f.get("category_id").and_then(|v| v.as_u64()).unwrap_or(0);
            let is_main = (cat_id == 1) as u64;
            let ts = f.get("uploaded_timestamp").and_then(|v| v.as_u64()).unwrap_or(0);
            (is_primary, is_main, ts)
        })
        .ok_or("No downloadable archive found for this Nexus mod.")?;

    let file_id = picked
        .get("file_id")
        .and_then(|v| v.as_u64())
        .ok_or("Missing Nexus file_id.")?;
    let orig_name = picked
        .get("file_name")
        .and_then(|v| v.as_str())
        .unwrap_or("mod.zip");
    let ext = archive_ext(orig_name).unwrap_or("zip");

    let dl_api = format!(
        "{}/games/silverpalace/mods/{}/files/{}/download_link.json",
        nexus_api, nexus_mod_id, file_id
    );
    let mut dl_resp = agent
        .get(&dl_api)
        .header("apikey", key)
        .call()
        .map_err(|e| {
            let s = e.to_string();
            if s.contains("403") {
                "NEXUS_PREMIUM_REQUIRED".to_string()
            } else {
                format!("Nexus download_link failed: {}", s)
            }
        })?;
    let dl_arr: serde_json::Value = dl_resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid Nexus download_link JSON: {}", e))?;
    let direct_url = dl_arr
        .as_array()
        .and_then(|a| a.first())
        .and_then(|x| x.get("URI"))
        .and_then(|v| v.as_str())
        .ok_or("Nexus API returned no download URI.")?;

    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let stem = sanitize_filename(title);
    let file_name = format!("{}.{}", stem, ext);
    let dst = out_dir.join(&file_name);
    let size = stream_download(&agent, direct_url, &dst)?;

    let mut cover_path: Option<String> = None;
    if let Some(img) = image_url.filter(|s| s.starts_with("http://") || s.starts_with("https://")) {
        let img_ext = if img.to_ascii_lowercase().contains(".png") {
            "png"
        } else if img.to_ascii_lowercase().contains(".webp") {
            "webp"
        } else {
            "jpg"
        };
        let cover_dst: PathBuf = out_dir.join(format!("{}.cover.{}", stem, img_ext));
        if stream_download(&agent, img, &cover_dst).is_ok() {
            cover_path = Some(cover_dst.to_string_lossy().to_string());
        }
    }

    let result = DownloadResult {
        ok: true,
        file_path: dst.to_string_lossy().to_string(),
        file_name,
        file_size: size,
        cover_path,
        gb_mod_id: nexus_mod_id,
        gb_file: orig_name.to_string(),
    };
    serde_json::to_string(&result).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_gamebanana_id() {
        assert_eq!(
            extract_gamebanana_mod_id("原址：https://gamebanana.com/mods/760151\nhello"),
            Some(760151)
        );
        assert_eq!(extract_gamebanana_mod_id("https://pan.quark.cn/s/abc"), None);
    }

    #[test]
    fn sanitizes_filename_cleanly() {
        assert_eq!(
            sanitize_filename("Cinderella: Gothic / Thicc? *Body*..."),
            "Cinderella Gothic Thicc Body"
        );
    }

    #[test]
    fn picks_closest_size_and_variant_file() {
        let files = vec![
            GbFile {
                file: "gothic_standard.zip".into(),
                size: 10_000_000,
                url: "https://gamebanana.com/dl/1".into(),
                desc: "Standard body".into(),
                archived: false,
                added_ts: 100,
            },
            GbFile {
                file: "gothic_thicc.zip".into(),
                size: 12_300_000,
                url: "https://gamebanana.com/dl/2".into(),
                desc: "Thicc body".into(),
                archived: false,
                added_ts: 100,
            },
        ];
        let picked = pick_best_gb_file(&files, 12_299_852, "Cinderella Gothic", "Thicc Body").unwrap();
        assert_eq!(picked.file, "gothic_thicc.zip");
    }

    #[test]
    fn picks_full_toggle_and_standard_and_non_firstmod_variants() {
        let munin_files = vec![
            GbFile {
                file: "munin_black_nohat.zip".into(),
                size: 12_270_015,
                url: "https://gamebanana.com/dl/1942941".into(),
                desc: "no toggle".into(),
                archived: false,
                added_ts: 100,
            },
            GbFile {
                file: "muninv8_full.7z".into(),
                size: 24_971_601,
                url: "https://gamebanana.com/dl/1944904".into(),
                desc: String::new(),
                archived: false,
                added_ts: 200,
            },
        ];
        assert_eq!(
            pick_best_gb_file(
                &munin_files,
                87_921_195,
                "Munin - Tóc ngắn không mũ - Phiên bản chuyển đổi đầy đủ",
                "完整切换版"
            )
            .unwrap()
            .file,
            "muninv8_full.7z"
        );
        assert_eq!(
            pick_best_gb_file(&munin_files, 13_297_587, "Munin - Không mũ", "")
                .unwrap()
                .file,
            "munin_black_nohat.zip"
        );

        let aaa_files = vec![
            GbFile {
                file: "morelikeaaa_v1_0.zip".into(),
                size: 44_337,
                url: "https://gamebanana.com/dl/1944685".into(),
                desc: "Unzip in SilverPalace\\Mods\\SpLocalContent\\Content\\Paks\\WindowsClient".into(),
                archived: false,
                added_ts: 100,
            },
            GbFile {
                file: "morelikeaaa_firstmod_withsplocalcontent_v1_0.zip".into(),
                size: 44_717,
                url: "https://gamebanana.com/dl/1944686".into(),
                desc: "Unzip in SilverPalace".into(),
                archived: false,
                added_ts: 100,
            },
        ];
        assert_eq!(
            pick_best_gb_file(&aaa_files, 4_467_773, "MoreLikeAAA", "已装框架版")
                .unwrap()
                .file,
            "morelikeaaa_v1_0.zip"
        );
    }

    #[test]
    fn prefers_safe_working_files_and_avoids_broken_asi_and_aux_media() {
        // Mod 756954: Streamlined Sprinting and Dodging — prefer working original SideKeys.exe zip
        // over broken SP_SideKeys.asi modular build (author explicitly warned ASI breaks game launch)
        let sidekeys = vec![
            GbFile {
                file: "silverpalace-sidekeys.zip".into(),
                size: 55_133,
                url: "https://gamebanana.com/dl/1936245".into(),
                desc: String::new(),
                archived: false,
                added_ts: 1_797_299_662,
            },
            GbFile {
                file: "silverpalace-sidekeys-asi-v10.zip".into(),
                size: 8_675,
                url: "https://gamebanana.com/dl/1939955".into(),
                desc: String::new(),
                archived: false,
                added_ts: 1_797_504_501,
            },
        ];
        assert_eq!(
            pick_best_gb_file(&sidekeys, 0, "Chạy nước rút và né tránh", "")
                .unwrap()
                .file,
            "silverpalace-sidekeys.zip"
        );

        // Mod 759453: Avoid newer images_and_videos.zip media pack
        let loading = vec![
            GbFile {
                file: "myloadingscreens_20261219.zip".into(),
                size: 66_624_957,
                url: "https://gamebanana.com/dl/1".into(),
                desc: String::new(),
                archived: false,
                added_ts: 1_797_663_439,
            },
            GbFile {
                file: "images_and_videos.zip".into(),
                size: 68_830_200,
                url: "https://gamebanana.com/dl/2".into(),
                desc: "Images and videos in the mod".into(),
                archived: false,
                added_ts: 1_797_732_508,
            },
        ];
        assert_eq!(
            pick_best_gb_file(&loading, 0, "Cinderella Custom Loading Screens", "")
                .unwrap()
                .file,
            "myloadingscreens_20261219.zip"
        );

        // Mod 756981: Prefer newest full DualSense safe edition over older v13 & iconsonly stub
        let dualsense = vec![
            GbFile {
                file: "sp_dualsense_v13.zip".into(),
                size: 233_246,
                url: "https://gamebanana.com/dl/1".into(),
                desc: String::new(),
                archived: false,
                added_ts: 1_797_578_999,
            },
            GbFile {
                file: "sp_dualsense_v131_safe.zip".into(),
                size: 237_047,
                url: "https://gamebanana.com/dl/2".into(),
                desc: "Fixed PS5 button icons not appearing in Safe Edition".into(),
                archived: false,
                added_ts: 1_797_788_163,
            },
            GbFile {
                file: "sp_ps5_iconsonly_v131.zip".into(),
                size: 4_186,
                url: "https://gamebanana.com/dl/3".into(),
                desc: "Icons-Only".into(),
                archived: false,
                added_ts: 1_797_788_163,
            },
        ];
        assert_eq!(
            pick_best_gb_file(&dualsense, 0, "Native PS5/4 Controller", "")
                .unwrap()
                .file,
            "sp_dualsense_v131_safe.zip"
        );

        // Mod 758712: Avoid tiny splocalcontent.zip helper
        let anticensor = vec![
            GbFile {
                file: "anticensor_11.zip".into(),
                size: 1_801_947,
                url: "https://gamebanana.com/dl/1".into(),
                desc: "Main file".into(),
                archived: false,
                added_ts: 1_797_614_791,
            },
            GbFile {
                file: "splocalcontent.zip".into(),
                size: 307,
                url: "https://gamebanana.com/dl/2".into(),
                desc: "Only if you do not want to use a launcher".into(),
                archived: false,
                added_ts: 1_797_540_031,
            },
        ];
        assert_eq!(
            pick_best_gb_file(&anticensor, 0, "Anticensor", "")
                .unwrap()
                .file,
            "anticensor_11.zip"
        );
    }

    #[test]
    fn auto_translate_protects_tokens_and_cleans_vi_glossary() {
        let sample = "Silver Palace Bentham mod: press F7, edit freecam.ini, see https://example.com/mod?a=1 and `Alt+O`";
        let (protected, tokens) = protect_tokens(sample);
        assert!(!protected.contains("https://example.com"));
        assert!(!protected.contains("freecam.ini"));
        assert!(!protected.contains("F7"));
        assert!(!protected.contains("Bentham"));
        assert_eq!(restore_tokens(&protected.to_ascii_lowercase(), &tokens), sample);

        let pre = pre_normalize_en_for_vi("Cinderella - Hot Spring (Battle Damage, Braless)");
        assert!(pre.contains("onsen bath"));
        assert!(pre.contains("battle-worn outfit"));
        assert!(pre.contains("no bra"));

        assert_eq!(
            clean_vi_terms("Cô Bé Cinderella - Máy Nước Nóng"),
            "Cinderella - Suối nước nóng"
        );
        assert_eq!(
            clean_vi_terms("Đưa cho Munin bộ trang phục trong trò chơi và tập tin này"),
            "Thay cho Munin bộ trang phục trong game và tệp này"
        );
        assert_eq!(clean_vi_terms("Munin – Hình cong"), "Munin – Đường cong");
        assert_eq!(clean_vi_terms("Munin – Thiệt hại chiến đấu"), "Munin – Chiến tổn");
        let sample_meta = "Category: Skins | Author: DreamBreakup | Source: https://gamebanana.com/mods/756935";
        let (pm, tm) = protect_tokens(sample_meta);
        assert!(!pm.contains("DreamBreakup"), "Author username must be protected from MT");
        assert!(pm.contains("Danh mục: "));
        assert!(pm.contains("Nguồn: "));
        assert_eq!(
            restore_tokens(&pm, &tm),
            "Danh mục: Trang phục | Tác giả: DreamBreakup | Nguồn: https://gamebanana.com/mods/756935"
        );

        assert_eq!(clean_vi_terms("Danh mục: Da | Khác/Khác"), "Danh mục: Trang phục | Khác");
        assert_eq!(clean_vi_terms("Mắt phòng ngủ Munin"), "Mắt quyến rũ Munin");
        assert_eq!(clean_vi_terms("trình mở khóa liên kết phím"), "Mở khóa gán phím");
        assert_eq!(clean_vi_terms("Gratia - Chuyển đổi trang phục - Bán thân"), "Gratia - Chuyển đổi trang phục - Ngực mặc định");

        // Smart skip filter avoids mangling proper nouns, short codenames, acronyms & Vietnamese text
        assert!(should_skip_translate("Munin OG"));
        assert!(should_skip_translate("Gratia - Bikini"));
        assert!(should_skip_translate("Cinderella - Flora"));
        assert!(should_skip_translate("MoreLikeAAA"));
        assert!(should_skip_translate("Bianxin"));
        assert!(should_skip_translate("Áo dài trắng"));
        assert!(!should_skip_translate("Removes skirt and adds stockings for Morgane"));
        assert!(!should_skip_translate("女性角色清凉外观"));

        assert!(item_sig(&TranslateReqItem {
            id: 1,
            updated_at: "2026-12-22".into(),
            name: "Test".into(),
            name_en: "Test".into(),
            desc: String::new(),
            desc_en: String::new(),
            variant: String::new(),
            collection: String::new(),
        })
        .starts_with("v4|"));
    }
}
