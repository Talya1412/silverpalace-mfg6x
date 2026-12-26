use crate::readers::Ctx;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

fn br_params() -> Vec<(&'static str, &'static str)> {
    vec![
        ("NRStyle", "2"),
        ("NRIntensity", "1"),
        ("NRLocalTone", "1"),
        ("NRLocalStructure", "1"),
        ("NRSkinStructure", "1"),
        ("NRUICorrection", "0"),
        ("NRPasses", "2"),
        ("NRLookMode", "1"),
        ("NRLookStrength", "1.21"),
        ("NRLookBrighten", "0.46"),
        ("NRLookDarken", "0.99"),
        ("NRLookMaxBrighten", "0"),
        ("NRLookMaxDarken", "0"),
        ("NRLookColour", "1"),
        ("NRLookHue", "1"),
        ("NRLookMaxColour", "0"),
        ("NRLookShadows", "1"),
        ("NRLookMidtones", "1"),
        ("NRLookHighlights", "1"),
        ("NRLookTone", "1"),
        ("NRLookHalo", "0"),
        ("NRModelStyleOffset", "0"),
        ("NRModelToneOffset", "0"),
        ("NRModelStructureOffset", "0"),
        ("NRModelChromaDirection", "0"),
        ("NRModelLumaDirection", "0"),
        ("NRModelNoiseDirection", "0"),
        ("NRModelMidAttentionGain", "1"),
        ("NRModelLateAttentionGain", "1"),
        ("NRModelDecoderSkipGain", "1"),
        ("NRModelRgbHeadGain", "1"),
        ("NRModelStyleSensitivity", "1"),
        ("NRModelToneSensitivity", "1"),
        ("NRModelStructureSensitivity", "1"),
        ("NRModelSkinSensitivity", "1"),
        ("NRModelMaskSensitivity", "1"),
        ("NRModelEncoderShallowQGain", "1"),
        ("NRModelEncoderDeepQGain", "1"),
        ("NRModelGlobalAttentionQGain", "1"),
        ("NRModelDecoderBroadQGain", "1"),
        ("NRModelDecoderMediumQGain", "1"),
        ("NRModelDecoderEntryQGain", "1"),
        ("NRModelDecoderFineQGain", "1"),
        ("NRModelSkip512Gain", "1"),
        ("NRModelSkip256Gain", "1"),
        ("NRModelSkip128Gain", "1"),
        ("NRModelSkip64Gain", "1"),
        ("NRModelFullLowGain", "1"),
        ("NRModelFullSourceGain", "1"),
        ("NRModelHistoryHeadGain", "1"),
        ("NRModelVitFfnResidualGain", "1"),
        ("NRModelVitAttentionResidualGain", "1"),
        ("NRPass2Intensity", "1"),
        ("NRPass2Color", "1"),
        ("NRPass2FollowPass1", "0"),
        ("NRPass2Style", "2"),
        ("NRPass2LocalTone", "1"),
        ("NRPass2Structure", "1"),
        ("NRPass2Skin", "1"),
        ("NRPass3Intensity", "1"),
        ("NRPass3Color", "1"),
        ("NRPass3FollowPass1", "1"),
        ("NRPass3Style", "0"),
        ("NRPass3LocalTone", "1"),
        ("NRPass3Structure", "1"),
        ("NRPass3Skin", "-1"),
        ("NRPass4Intensity", "1"),
        ("NRPass4Color", "1"),
        ("NRPass4FollowPass1", "1"),
        ("NRPass4Style", "0"),
        ("NRPass4LocalTone", "1"),
        ("NRPass4Structure", "1"),
        ("NRPass4Skin", "-1"),
        ("NRLayerExposure", "0"),
        ("NRLayerTemperature", "6600"),
        ("NRLayerTint", "0.01"),
        ("NRLayerContrast", "-0"),
        ("NRLayerHighlights", "0"),
        ("NRLayerShadows", "0"),
        ("NRLayerWhites", "0"),
        ("NRLayerBlacks", "0"),
        ("NRLayerVibrance", "0"),
        ("NRLayerSaturation", "0.27"),
        ("NRLayerExposureStage", "0"),
        ("NRLayerTemperatureStage", "0"),
        ("NRLayerTintStage", "0"),
        ("NRLayerContrastStage", "0"),
        ("NRLayerHighlightsStage", "0"),
        ("NRLayerShadowsStage", "0"),
        ("NRLayerWhitesStage", "0"),
        ("NRLayerBlacksStage", "0"),
        ("NRLayerVibranceStage", "0"),
        ("NRLayerSaturationStage", "0"),
        ("NRLayersEnabled", "1"),
        ("NRModelLabEnabled", "1"),
        ("NRLookHaloRemoval", "0"),
        ("NRLookTexture", "1"),
        ("NRLookClarity", "1"),
        ("NRModelNoiseInput", "1"),
        ("NRModelGameInput", "1"),
        ("NRModelHistoryInput", "1"),
        ("NRModelKeepCap", "1"),
        ("NRModelBlock0Strength", "1"),
        ("NRModelBlock1Strength", "1"),
        ("NRModelBlock2Strength", "1"),
        ("NRModelBlock3Strength", "1"),
        ("NRModelBlock4Strength", "1"),
        ("NRModelBlock5Strength", "1"),
        ("NRModelBlock6Strength", "1"),
        ("NRModelBlock7Strength", "1"),
        ("NRModelBlock8Strength", "1"),
        ("NRModelBlock9Strength", "1"),
        ("NRModelBlock10Strength", "1"),
        ("NRModelBlock11Strength", "1"),
        ("NRModelBlock12Strength", "1"),
        ("NRModelBlock13Strength", "1"),
        ("NRModelBlock14Strength", "1"),
        ("NRModelBlock15Strength", "1"),
        ("NRModelBlock16Strength", "1"),
        ("NRModelBlock17Strength", "1"),
        ("NRModelBlock18Strength", "1"),
        ("NRModelBlock19Strength", "1"),
        ("NRModelBlock20Strength", "1"),
        ("NRModelBlock21Strength", "1"),
        ("NRModelBlock22Strength", "1"),
        ("NRModelBlock23Strength", "1"),
        ("NRModelBlock24Strength", "1"),
        ("NRModelBlock25Strength", "1"),
        ("NRModelBlock26Strength", "1"),
        ("NRModelBlock27Strength", "1"),
        ("NRModelBlock28Strength", "1"),
        ("NRModelBlock29Strength", "1"),
        ("NRModelBlock30Strength", "1"),
        ("NRModelBlock31Strength", "1"),
        ("NRModelBlock32Strength", "1"),
        ("NRModelBlock33Strength", "1"),
        ("NRModelBlock34Strength", "1"),
        ("NRModelBlock35Strength", "1"),
        ("NRModelBlock36Strength", "1"),
        ("NRModelBlock37Strength", "1"),
        ("NRModelBlock38Strength", "1"),
        ("NRModelBlock40Strength", "1"),
        ("NRModelBlock41Strength", "1"),
        ("NRModelBlock42Strength", "1"),
        ("NRModelBlock43Strength", "1"),
        ("NRModelBlock44Strength", "1"),
        ("NRModelBlock45Strength", "1"),
        ("NRModelBlock46Strength", "1"),
        ("NRModelBlock47Strength", "1"),
        ("NRModelBlock48Strength", "1"),
        ("NRModelBlock49Strength", "1"),
        ("NRModelBlock50Strength", "1"),
        ("NRModelBlock51Strength", "1"),
        ("NRModelBlock52Strength", "1"),
        ("NRModelBlock53Strength", "1"),
        ("NRModelBlock54Strength", "1"),
        ("NRModelBlock55Strength", "1"),
        ("NRModelBlock56Strength", "1"),
        ("NRModelBlock57Strength", "1"),
        ("NRModelBlock58Strength", "1"),
        ("NRModelBlock59Strength", "1"),
        ("NRModelBlock60Strength", "1"),
        ("NRModelBlock61Strength", "1"),
        ("NRModelBlock62Strength", "1"),
        ("NRModelBlock63Strength", "1"),
        ("NRModelBlock64Strength", "1"),
        ("NRModelBlock65Strength", "1"),
        ("NRModelBlock66Strength", "1"),
        ("NRModelBlock67Strength", "1"),
        ("NRModelBlock68Strength", "1"),
        ("NRModelBlock69Strength", "1"),
        ("NRModelBlock70Strength", "1"),
        ("NRModelBlock0PositionBias", "1"),
        ("NRModelBlock1PositionBias", "1"),
        ("NRModelBlock2PositionBias", "1"),
        ("NRModelBlock3PositionBias", "1"),
        ("NRModelBlock4PositionBias", "1"),
        ("NRModelBlock5PositionBias", "1"),
        ("NRModelBlock6PositionBias", "1"),
        ("NRModelBlock7PositionBias", "1"),
        ("NRModelBlock8PositionBias", "1"),
        ("NRModelBlock9PositionBias", "1"),
        ("NRModelBlock10PositionBias", "1"),
        ("NRModelBlock11PositionBias", "1"),
        ("NRModelBlock12PositionBias", "1"),
        ("NRModelBlock13PositionBias", "1"),
        ("NRModelBlock14PositionBias", "1"),
        ("NRModelBlock15PositionBias", "1"),
        ("NRModelBlock16PositionBias", "1"),
        ("NRModelBlock17PositionBias", "1"),
        ("NRModelBlock18PositionBias", "1"),
        ("NRModelBlock19PositionBias", "1"),
        ("NRModelBlock20PositionBias", "1"),
        ("NRModelBlock21PositionBias", "1"),
        ("NRModelBlock22PositionBias", "1"),
        ("NRModelBlock23PositionBias", "1"),
        ("NRModelBlock24PositionBias", "1"),
        ("NRModelBlock25PositionBias", "1"),
        ("NRModelBlock26PositionBias", "1"),
        ("NRModelBlock27PositionBias", "1"),
        ("NRModelBlock28PositionBias", "1"),
        ("NRModelBlock29PositionBias", "1"),
        ("NRModelBlock30PositionBias", "1"),
        ("NRModelBlock40PositionBias", "1"),
        ("NRModelBlock41PositionBias", "1"),
        ("NRModelBlock42PositionBias", "1"),
        ("NRModelBlock43PositionBias", "1"),
        ("NRModelBlock44PositionBias", "1"),
        ("NRModelBlock45PositionBias", "1"),
        ("NRModelBlock46PositionBias", "1"),
        ("NRModelBlock47PositionBias", "1"),
        ("NRModelBlock48PositionBias", "1"),
        ("NRModelBlock49PositionBias", "1"),
        ("NRModelBlock50PositionBias", "1"),
        ("NRModelBlock51PositionBias", "1"),
        ("NRModelBlock52PositionBias", "1"),
        ("NRModelBlock53PositionBias", "1"),
        ("NRModelBlock54PositionBias", "1"),
        ("NRModelBlock55PositionBias", "1"),
        ("NRModelBlock56PositionBias", "1"),
        ("NRModelBlock57PositionBias", "1"),
        ("NRModelBlock58PositionBias", "1"),
        ("NRModelBlock59PositionBias", "1"),
        ("NRModelBlock60PositionBias", "1"),
        ("NRModelBlock61PositionBias", "1"),
        ("NRModelBlock62PositionBias", "1"),
        ("NRModelBlock63PositionBias", "1"),
        ("NRModelBlock64PositionBias", "1"),
        ("NRModelBlock65PositionBias", "1"),
        ("NRModelBlock66PositionBias", "1"),
        ("NRModelBlock67PositionBias", "1"),
        ("NRModelBlock68PositionBias", "1"),
        ("NRModelBlock69PositionBias", "1"),
        ("NRModelBlock70PositionBias", "1"),
        ("NRModelBlock70Temperature", "1"),
        ("NRModelNewToneOffset", "0"),
        ("NRModelNewStructureOffset", "0"),
        ("NRModelNewChromaDirection", "0"),
        ("NRModelNewLumaDirection", "0"),
        ("NRModelNewNoiseDirection", "0"),
        ("NRModelNewMidAttentionGain", "1"),
        ("NRModelNewLateAttentionGain", "1"),
        ("NRModelNewDecoderSkipGain", "1"),
        ("NRModelNewRgbHeadGain", "1"),
        ("NRModelNewToneSensitivity", "1"),
        ("NRModelNewStructureSensitivity", "1"),
        ("NRModelNewSkinSensitivity", "1"),
        ("NRModelNewMaskSensitivity", "1"),
        ("NRModelNewEncoderShallowQGain", "1"),
        ("NRModelNewEncoderDeepQGain", "1"),
        ("NRModelNewGlobalAttentionQGain", "1"),
        ("NRModelNewDecoderBroadQGain", "1"),
        ("NRModelNewDecoderMediumQGain", "1"),
        ("NRModelNewDecoderEntryQGain", "1"),
        ("NRModelNewDecoderFineQGain", "1"),
        ("NRModelNewSkip512Gain", "1"),
        ("NRModelNewSkip256Gain", "1"),
        ("NRModelNewSkip128Gain", "1"),
        ("NRModelNewSkip64Gain", "1"),
        ("NRModelNewFullLowGain", "1"),
        ("NRModelNewFullSourceGain", "1"),
        ("NRModelNewHistoryHeadGain", "1"),
        ("NRModelNewVitFfnResidualGain", "1"),
        ("NRModelNewVitAttentionResidualGain", "1"),
        ("NRModelNewNoiseInput", "1"),
        ("NRModelNewGameInput", "1"),
        ("NRModelNewHistoryInput", "1"),
        ("NRModelNewKeepCap", "1"),
        ("NRModelNewBlock0Strength", "1"),
        ("NRModelNewBlock1Strength", "1"),
        ("NRModelNewBlock2Strength", "1"),
        ("NRModelNewBlock3Strength", "1"),
        ("NRModelNewBlock4Strength", "1"),
        ("NRModelNewBlock5Strength", "1"),
        ("NRModelNewBlock6Strength", "1"),
        ("NRModelNewBlock7Strength", "1"),
        ("NRModelNewBlock8Strength", "1"),
        ("NRModelNewBlock9Strength", "1"),
        ("NRModelNewBlock10Strength", "1"),
        ("NRModelNewBlock11Strength", "1"),
        ("NRModelNewBlock12Strength", "1"),
        ("NRModelNewBlock13Strength", "1"),
        ("NRModelNewBlock14Strength", "1"),
        ("NRModelNewBlock15Strength", "1"),
        ("NRModelNewBlock16Strength", "1"),
        ("NRModelNewBlock17Strength", "1"),
        ("NRModelNewBlock18Strength", "1"),
        ("NRModelNewBlock20Strength", "1"),
        ("NRModelNewBlock21Strength", "1"),
        ("NRModelNewBlock22Strength", "1"),
        ("NRModelNewBlock23Strength", "1"),
        ("NRModelNewBlock24Strength", "1"),
        ("NRModelNewBlock25Strength", "1"),
        ("NRModelNewBlock26Strength", "1"),
        ("NRModelNewBlock27Strength", "1"),
        ("NRModelNewBlock28Strength", "1"),
        ("NRModelNewBlock29Strength", "1"),
        ("NRModelNewBlock30Strength", "1"),
        ("NRModelNewBlock0PositionBias", "1"),
        ("NRModelNewBlock1PositionBias", "1"),
        ("NRModelNewBlock2PositionBias", "1"),
        ("NRModelNewBlock3PositionBias", "1"),
        ("NRModelNewBlock4PositionBias", "1"),
        ("NRModelNewBlock5PositionBias", "1"),
        ("NRModelNewBlock6PositionBias", "1"),
        ("NRModelNewBlock7PositionBias", "1"),
        ("NRModelNewBlock8PositionBias", "1"),
        ("NRModelNewBlock9PositionBias", "1"),
        ("NRModelNewBlock10PositionBias", "1"),
        ("NRModelNewBlock20PositionBias", "1"),
        ("NRModelNewBlock21PositionBias", "1"),
        ("NRModelNewBlock22PositionBias", "1"),
        ("NRModelNewBlock23PositionBias", "1"),
        ("NRModelNewBlock24PositionBias", "1"),
        ("NRModelNewBlock25PositionBias", "1"),
        ("NRModelNewBlock26PositionBias", "1"),
        ("NRModelNewBlock27PositionBias", "1"),
        ("NRModelNewBlock28PositionBias", "1"),
        ("NRModelNewBlock29PositionBias", "1"),
        ("NRModelNewBlock30PositionBias", "1"),
        ("NRModelNewBlock30Temperature", "1"),
    ]
}

const VE: &[&str] = &["nrscreenshotkey", "nrshotkey", "nrpanelkey", "nrreshademenukey", "nrtogglekey", "nrframegenkey", "nrallkey", "nrpresetkey", "lookpreset", "lookpresetfile"];

pub fn ri(input: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in input {
        let n = k.trim();
        if n.is_empty() || n.len() > 100 || VE.contains(&n.to_lowercase().as_str()) || n.contains('\r') || n.contains('\n') || n.contains('=') {
            continue;
        }
        if let Some(s) = v.as_str() {
            out.insert(n.to_string(), json!(s.trim().chars().take(200).collect::<String>()));
        }
    }
    out
}

fn yq(t: &Map<String, Value>) -> Map<String, Value> {
    let get = |k: &str| -> Option<String> {
        t.iter().find(|(key, _)| key.to_lowercase() == k.to_lowercase()).and_then(|(_, v)| v.as_str().map(|s| s.to_string()))
    };
    let e = get("NRFrameGen");
    let i = get("NeuralUplift");
    let n = get("NRFrameGenMultiplier");
    let s = get("NRPasses");
    let a = get("NRResolutionScale");
    let o = get("NRHookPoint");
    let ii = e.as_deref() == Some("1") || e.as_deref() == Some("2");
    let r = ii || i.as_deref() == Some("1") || (i.is_none() && !t.is_empty());
    let mut out = Map::new();
    out.insert("nr".into(), json!(r));
    out.insert("frameGen".into(), json!(ii));
    if let Some(nv) = &n {
        if nv.len() == 1 && nv.chars().next().unwrap().is_ascii_digit() && nv.as_str() <= "4" {
            let mult = (nv.parse::<i64>().unwrap_or(0) + 2).min(6);
            out.insert("multiplier".into(), json!(mult));
        }
    }
    if let Some(sv) = &s {
        if !sv.is_empty() && sv.chars().all(|c| c.is_ascii_digit()) {
            out.insert("passes".into(), json!(sv.parse::<i64>().unwrap_or(0)));
        }
    }
    if let Some(av) = &a {
        out.insert("resolutionScale".into(), json!(av));
    }
    if let Some(ov) = &o {
        if ov.len() == 1 && ('0'..='3').contains(&ov.chars().next().unwrap()) {
            out.insert("hookPoint".into(), json!(ov.parse::<i64>().unwrap_or(0)));
        }
    }
    out.insert("paramCount".into(), json!(t.len() as i64));
    out
}

pub struct BuiltinPreset {
    pub id: &'static str,
    pub filename: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
    pub note: &'static str,
    pub note_en: &'static str,
    pub author: &'static str,
    pub author_en: &'static str,
    pub passes: &'static str,
}

pub fn builtins() -> Vec<BuiltinPreset> {
    vec![
        BuiltinPreset {
            id: "builtin/2pass-balanced.sppreset.json",
            filename: "2层DLSS5白银之城均衡.ini",
            name: "2层DLSS5白银之城均衡",
            name_en: "Silver Palace Balanced (2-Pass DLSS5)",
            note: "适合配置较好的显卡（如 RTX 4070 Ti / 50 系），采用 2 层 DLSS5 神经渲染（模型 C + 柔和暖调与光影均衡），画面细节与质感更饱满。若游戏内帧率偏低或太卡，建议换用「1层DLSS5白银之城均衡」，或在游戏内通过快捷键打开面板，将「挂钩点」改为「放大之前」以大幅降低显卡开销。",
            note_en: "Recommended for high-end GPUs (e.g. RTX 4070 Ti / 50 series). Runs 2-pass DLSS5 neural rendering (Model C with balanced warmth and lighting) for richer detail and texture. If frame rate feels heavy, switch to \"Silver Palace Balanced (1-Pass DLSS5)\" or open the in-game panel via your hotkey and change \"Hook Point\" to \"Before Upscaling\" to cut GPU load.",
            author: "白银之城工具箱内置",
            author_en: "Silver Palace Toolbox Built-in",
            passes: "2",
        },
        BuiltinPreset {
            id: "builtin/1pass-balanced.sppreset.json",
            filename: "1层DLSS5白银之城均衡.ini",
            name: "1层DLSS5白银之城均衡",
            name_en: "Silver Palace Balanced (1-Pass DLSS5)",
            note: "适合主流配置或追求更高帧率的玩家，采用与 2 层版相同的白银之城均衡调色与模型 C 风格，改为 1 层 DLSS5 神经渲染以显著减轻性能开销。若仍感觉太卡，可在游戏内通过快捷键打开面板，将「挂钩点」改为「放大之前」进一步提帧；配置充裕时可切换「2层DLSS5白银之城均衡」。",
            note_en: "Recommended for mainstream GPUs or higher frame rates. Keeps the same Model C look and balanced Silver Palace grading with 1-pass DLSS5 neural rendering for much lighter overhead. If performance still dips, open the in-game panel via your hotkey and set \"Hook Point\" to \"Before Upscaling\"; switch to the 2-Pass preset when you have GPU headroom.",
            author: "白银之城工具箱内置",
            author_en: "Silver Palace Toolbox Built-in",
            passes: "1",
        },
    ]
}

pub fn builtin_dlss5(passes: &str) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in br_params() {
        out.insert(k.to_string(), json!(v));
    }
    out.insert("NRPasses".into(), json!(passes));
    ri(&out)
}

pub fn documents_dir() -> Option<PathBuf> {
    if let Some(d) = crate::testenv::var("SILVERNIA_DOCUMENTS_DIR") {
        return Some(PathBuf::from(d));
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        unsafe {
            let p = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok()?;
            Some(PathBuf::from(s))
        }
    }
    #[cfg(not(target_os = "windows"))]
    None
}

pub fn shared_dir() -> Option<PathBuf> {
    let la = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(la).join("RenoDX").join("DLSS5").join("Presets"))
}

fn ini_section(all: &Map<String, Value>, name: &str) -> Map<String, Value> {
    for (k, v) in all {
        if k.eq_ignore_ascii_case(name) {
            if let Value::Object(sec) = v {
                return sec.clone();
            }
        }
    }
    Map::new()
}

pub fn hr(text: &str, fallback_name: &str) -> Option<(String, Map<String, Value>)> {
    let all = crate::ini::parse_all(text);
    let preset_sec = ini_section(&all, "RenoDX DLSS5 preset");
    let name = preset_sec.iter().find(|(k, _)| k.eq_ignore_ascii_case("name")).and_then(|(_, v)| v.as_str().map(|s| s.trim().to_string()));
    let skip = regex::Regex::new("(?i)^(name|version|game|author|note)$").unwrap();
    let mut raw = Map::new();
    for (k, v) in &preset_sec {
        if skip.is_match(k) {
            continue;
        }
        raw.insert(k.clone(), v.clone());
    }
    let mut s = ri(&raw);
    if s.is_empty() {
        s = ri(&ini_section(&all, "RenoDX.DLSS5"));
    }
    if s.is_empty() {
        return None;
    }
    Some((name.filter(|n| !n.is_empty()).unwrap_or_else(|| fallback_name.to_string()), s))
}

fn valid_rel(filename: &str) -> bool {
    !filename.is_empty() && !filename.contains('/') && !filename.contains('\\') && !filename.contains("..") && !filename.contains(':')
}

fn read_user_preset(dir: &Path, filename: &str) -> Option<(Value, PathBuf)> {
    if !valid_rel(filename) {
        return None;
    }
    let path = dir.join(filename);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    if v.get("schemaVersion").and_then(|x| x.as_u64()) != Some(1) {
        return None;
    }
    if v.get("product").and_then(|x| x.as_str()) != Some("silverpalace-preset") {
        return None;
    }
    let kind = v.get("kind").and_then(|x| x.as_str())?;
    if kind != "full" && kind != "dlss5" {
        return None;
    }
    v.get("name").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty() && s.len() <= 64)?;
    v.get("createdAt").and_then(|x| x.as_str())?;
    v.get("updatedAt").and_then(|x| x.as_str())?;
    v.get("dlss5").and_then(|x| x.as_object())?;
    Some((v, path))
}

pub fn iso8601(secs: u64) -> String {
    let days = secs / 86400;
    let rem = secs % 86400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let mut y = 1970i64;
    let mut d = days as i64;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let dy = if leap { 366 } else { 365 };
        if d >= dy {
            d -= dy;
            y += 1;
        } else {
            break;
        }
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let months = [31i64, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut mo = 0i64;
    for (idx, &ml) in months.iter().enumerate() {
        if d < ml {
            mo = idx as i64 + 1;
            break;
        }
        d -= ml;
    }
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z", y, mo, d + 1, h, m, s)
}

fn read_shared_preset(shared: &Path, filename: &str) -> Option<(Value, PathBuf)> {
    if !valid_rel(filename) {
        return None;
    }
    let path = shared.join(filename);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return None;
    }
    let text = crate::status::read_text(&path)?;
    let base = filename.strip_suffix(".ini").unwrap_or(filename);
    let (name, dlss5) = hr(&text, base)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| iso8601(d.as_secs()))
        .unwrap_or_default();
    let payload = json!({
        "schemaVersion": 1,
        "product": "silverpalace-preset",
        "kind": "dlss5",
        "name": name,
        "createdAt": mtime,
        "updatedAt": mtime,
        "dlss5": dlss5,
    });
    Some((payload, path))
}

fn to_summary(id: &str, path: &Path, payload: &Value, source: &str, extra: Option<(&str, &str, &str)>) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("kind".into(), payload.get("kind").cloned().unwrap_or(json!("dlss5")));
    out.insert("source".into(), json!(source));
    out.insert("name".into(), payload.get("name").cloned().unwrap_or(json!("")));
    if let Some((ne, note_en, author_en)) = extra {
        if !ne.is_empty() {
            out.insert("nameEn".into(), json!(ne));
        }
        if payload.get("note").is_some() && !note_en.is_empty() {
            out.insert("noteEn".into(), json!(note_en));
        }
        if payload.get("author").is_some() && !author_en.is_empty() {
            out.insert("authorEn".into(), json!(author_en));
        }
    }
    if let Some(n) = payload.get("note") {
        out.insert("note".into(), n.clone());
    }
    if let Some(a) = payload.get("author") {
        out.insert("author".into(), a.clone());
    }
    if let Some(c) = payload.get("createdAt") {
        out.insert("createdAt".into(), c.clone());
    }
    if let Some(u) = payload.get("updatedAt") {
        out.insert("updatedAt".into(), u.clone());
    }
    out.insert("filePath".into(), json!(path.to_string_lossy()));
    if let Some(f) = payload.get("filter") {
        if let Some(file) = f.get("file").and_then(|x| x.as_str()) {
            out.insert("filterFile".into(), json!(file));
        }
        if let Some(name) = f.get("name").and_then(|x| x.as_str()) {
            out.insert("filterName".into(), json!(name));
        }
        out.insert("hasEmbeddedFilter".into(), json!(f.get("iniContent").and_then(|x| x.as_str()).is_some()));
    }
    let empty = Map::new();
    let dlss5 = payload.get("dlss5").and_then(|x| x.as_object()).unwrap_or(&empty);
    out.insert("dlss5Summary".into(), Value::Object(yq(dlss5)));
    Value::Object(out)
}

pub fn current_filter(bin_dir: &Path) -> Option<String> {
    let ini = bin_dir.join("ReShade.ini");
    let text = crate::status::read_text(&ini)?;
    let preset_path = crate::status::ha(&text, "GENERAL", "PresetPath")?;
    let e = preset_path.trim().replace('/', "\\");
    if e.is_empty() {
        return None;
    }
    let lower = e.to_lowercase();
    let n = bin_dir.to_string_lossy().replace('/', "\\");
    let n = n.trim_end_matches('\\');
    let prefixes = [
        ".\\DLSS5-XeFG-ReShade\\Presets\\".to_string(),
        "DLSS5-XeFG-ReShade\\Presets\\".to_string(),
        format!("{}\\DLSS5-XeFG-ReShade\\Presets\\", n),
    ];
    for p in &prefixes {
        if lower.starts_with(&p.to_lowercase()) {
            return Some(e[p.len()..].replace('\\', "/"));
        }
    }
    None
}


pub use self::iso8601 as iso8601_pub;
pub use self::hr as hr_pub;
pub use self::ri as ri_pub;
pub use self::builtin_dlss5 as builtin_dlss5_pub;
pub use self::current_filter as current_filter_pub;
pub const BUILTIN_CREATED: &str = "2026-12-15T00:00:00.000Z";

pub fn ve_keys() -> &'static [&'static str] {
    VE
}

pub fn to_summary_pub(id: &str, path: &std::path::Path, payload: &Value, source: &str) -> Value {
    to_summary(id, path, payload, source, None)
}

pub fn presets_status_ctx(user_dir: &std::path::Path, shared: &std::path::Path, bin_dir: Option<&std::path::Path>) -> Value {
    presets_status_impl(user_dir, shared, bin_dir)
}

pub fn presets_status(ctx: &Ctx) -> Value {
    let user_dir = documents_dir().unwrap_or_default().join("SilverPalaceToolbox").join("Presets");
    let shared = shared_dir().unwrap_or_default();
    let bin_hint: Option<std::path::PathBuf> = ctx.game.as_ref().map(|g| g.bin_dir.clone());
    presets_status_impl(&user_dir, &shared, bin_hint.as_deref())
}

fn presets_status_impl(user_dir: &std::path::Path, shared: &std::path::Path, bin_dir: Option<&std::path::Path>) -> Value {
    let _ = std::fs::create_dir_all(user_dir.join("DLSS5"));
    let _ = std::fs::create_dir_all(user_dir.join("Full"));

    let mut presets: Vec<Value> = vec![];
    for b in builtins() {
        let mut payload = Map::new();
        payload.insert("kind".into(), json!("dlss5"));
        payload.insert("name".into(), json!(b.name));
        payload.insert("note".into(), json!(b.note));
        payload.insert("author".into(), json!(b.author));
        payload.insert("createdAt".into(), json!("2026-12-15T00:00:00.000Z"));
        payload.insert("updatedAt".into(), json!("2026-12-15T00:00:00.000Z"));
        payload.insert("dlss5".into(), Value::Object(builtin_dlss5(b.passes)));
        let path = shared.join(b.filename);
        presets.push(to_summary(b.id, &path, &Value::Object(payload), "builtin", Some((b.name_en, b.note_en, b.author_en))));
    }
    for kind in ["full", "dlss5"] {
        let dir = user_dir.join(if kind == "full" { "Full" } else { "DLSS5" });
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    continue;
                }
                let fname = e.file_name().to_string_lossy().to_string();
                if !fname.to_lowercase().ends_with(".json") {
                    continue;
                }
                if let Some((payload, path)) = read_user_preset(&dir, &fname) {
                    presets.push(to_summary(&format!("{}/{}", kind, fname), &path, &payload, "user", None));
                }
            }
        }
    }
    if shared.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&shared) {
            for e in rd.flatten() {
                if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    continue;
                }
                let fname = e.file_name().to_string_lossy().to_string();
                if !fname.to_lowercase().ends_with(".ini") {
                    continue;
                }
                if let Some((payload, path)) = read_shared_preset(&shared, &fname) {
                    presets.push(to_summary(&format!("shared/{}", fname), &path, &payload, "shared-renodx", None));
                }
            }
        }
    }
    let rank = |v: &Value| -> i32 {
        match v.get("source").and_then(|x| x.as_str()) {
            Some("builtin") => 0,
            Some("user") => 1,
            _ => 2,
        }
    };
    let mut indexed: Vec<(usize, Value)> = presets.into_iter().enumerate().collect();
    indexed.sort_by(|(ia, a), (ib, b)| {
        let ra = rank(a);
        let rb = rank(b);
        if ra != rb {
            return ra.cmp(&rb);
        }
        if ra == 0 {
            return ia.cmp(ib);
        }
        let ua = a.get("updatedAt").and_then(|x| x.as_str()).unwrap_or("");
        let ub = b.get("updatedAt").and_then(|x| x.as_str()).unwrap_or("");
        ua.cmp(ub).then(ia.cmp(ib))
    });
    let presets: Vec<Value> = indexed.into_iter().map(|(_, v)| v).collect();

    let mut out = Map::new();
    out.insert("userDir".into(), json!(user_dir.to_string_lossy()));
    out.insert("sharedDir".into(), json!(shared.to_string_lossy()));
    let bin = bin_dir.map(|b| b.to_path_buf());
    out.insert("gameReady".into(), json!(bin.is_some()));
    let reshade_ready = bin.as_ref().map(|b| crate::status::file_exists(&b.join("ReShade.ini"))).unwrap_or(false);
    out.insert("reshadeReady".into(), json!(reshade_ready));
    let running = if bin.is_some() { crate::game::game_running() } else { false };
    out.insert("running".into(), json!(running));
    let mut param_count = 0i64;
    if reshade_ready {
        if let Some(b) = &bin {
            let text = crate::status::read_text(&b.join("ReShade.ini")).unwrap_or_default();
            let all = crate::ini::parse_all(&text);
            let sec = ini_section(&all, "RenoDX.DLSS5");
            param_count = ri(&sec).len() as i64;
            if let Some(cf) = current_filter(b) {
                out.insert("currentFilter".into(), json!(cf));
            }
        }
    }
    out.insert("currentDlss5ParamCount".into(), json!(param_count));
    out.insert("presets".into(), json!(presets));
    Value::Object(out)
}
