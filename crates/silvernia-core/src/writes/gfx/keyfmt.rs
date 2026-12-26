//! `Nt`/`mt` — key-config parse + display-name formatting for the live-apply
//! refusal text. vk table covers the keys the defaults and common keys use.

/// `Nt` — first component of the comma-separated key config is the vk code.
pub fn parse_vk(value: &str) -> u32 {
    value.split(',').next().and_then(|x| x.trim().parse().ok()).unwrap_or(0)
}

pub fn key_name(vk: u32) -> String {
    let name = match vk {
        8 => "Backspace", 9 => "Tab", 13 => "Enter", 16 => "Shift", 17 => "Ctrl", 18 => "Alt",
        19 => "Pause", 20 => "CapsLock", 27 => "Esc", 32 => "Space", 33 => "PageUp", 34 => "PageDown",
        35 => "End", 36 => "Home", 37 => "←", 38 => "↑", 39 => "→", 40 => "↓",
        45 => "Insert", 46 => "Delete",
        48..=57 => return ((vk as u8 as char)).to_string(),
        65..=90 => return ((vk as u8 as char)).to_string(),
        96..=105 => return format!("Num{}", vk - 96),
        106 => "Num*", 107 => "Num+", 109 => "Num-", 110 => "Num.", 111 => "Num/",
        112..=123 => return format!("F{}", vk - 111),
        144 => "NumLock", 145 => "ScrollLock",
        186 => ";", 187 => "=", 188 => ",", 189 => "-", 190 => ".", 191 => "/",
        192 => "`", 219 => "[", 220 => "\\", 221 => "]", 222 => "'",
        _ => return vk.to_string(),
    };
    name.to_string()
}
