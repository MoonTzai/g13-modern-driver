use std::collections::HashMap;
use std::fs;
use std::path::Path;

use g13_core::state_machine::{mods, sys_action};
use g13_core::{
    G13Key, JoystickConfig, JoystickMode, KeyAction, ProfileSecurityMode, RgbColor, StateMachine,
};
use serde::{Deserialize, Serialize};

use crate::market::MarketConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenProtectionConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Seconds of inactivity before entering drifting anti-burn-in screensaver (0 = disable).
    #[serde(default = "default_screensaver_secs")]
    pub screensaver_secs: u64,
    /// Seconds of inactivity before dimming RGB backlight to 20% (0 = disable).
    #[serde(default = "default_dim_secs")]
    pub dim_secs: u64,
    /// Seconds of inactivity before clearing LCD pixels and turning backlight completely off (0 = disable).
    #[serde(default = "default_sleep_secs")]
    pub sleep_secs: u64,
    /// Periodic 1-second inverted pixel-wash interval in minutes during active use (0 = disable).
    #[serde(default = "default_wash_mins")]
    pub invert_wash_mins: u64,
}

fn default_true() -> bool { true }
fn default_screensaver_secs() -> u64 { 180 }
fn default_dim_secs() -> u64 { 300 }
fn default_sleep_secs() -> u64 { 900 }
fn default_wash_mins() -> u64 { 30 }

impl Default for ScreenProtectionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            screensaver_secs: default_screensaver_secs(),
            dim_secs: default_dim_secs(),
            sleep_secs: default_sleep_secs(),
            invert_wash_mins: default_wash_mins(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RgbCalibrationConfig {
    /// Perceptual gamma correction (default 2.2). Fixes washed-out/pastel midtones on G13 linear PWM LEDs.
    #[serde(default = "default_gamma")]
    pub gamma: f32,
    /// Per-channel white balance multipliers (0.0..=1.0). Tames G13's overly bright green/blue LEDs.
    #[serde(default = "default_scale_r")]
    pub scale_r: f32,
    #[serde(default = "default_scale_g")]
    pub scale_g: f32,
    #[serde(default = "default_scale_b")]
    pub scale_b: f32,
    /// Global brightness percentage (0..=100).
    #[serde(default = "default_brightness")]
    pub brightness: u8,
    /// Hardware channel order ("rgb", "rbg", "grb", "gbr", "brg", "bgr").
    #[serde(default = "default_channel_order")]
    pub channel_order: String,
}

fn default_gamma() -> f32 { 2.2 }
fn default_scale_r() -> f32 { 1.0 }
fn default_scale_g() -> f32 { 0.80 }
fn default_scale_b() -> f32 { 0.68 }
fn default_brightness() -> u8 { 100 }
fn default_channel_order() -> String { "rgb".into() }

impl Default for RgbCalibrationConfig {
    fn default() -> Self {
        Self {
            gamma: default_gamma(),
            scale_r: default_scale_r(),
            scale_g: default_scale_g(),
            scale_b: default_scale_b(),
            brightness: default_brightness(),
            channel_order: default_channel_order(),
        }
    }
}

impl RgbCalibrationConfig {
    pub fn apply(&self, c: RgbColor) -> RgbColor {
        if c == RgbColor::OFF || self.brightness == 0 {
            return RgbColor::OFF;
        }
        let gamma = self.gamma.clamp(0.5, 4.0);
        let br = (self.brightness.min(100) as f32) / 100.0;

        let map_ch = |v: u8, scale: f32| -> u8 {
            if v == 0 {
                return 0;
            }
            let norm = (v as f32) / 255.0;
            let corrected = norm.powf(gamma) * scale.clamp(0.0, 1.0) * br;
            (corrected * 255.0).round().clamp(0.0, 255.0) as u8
        };

        let r = map_ch(c.r, self.scale_r);
        let g = map_ch(c.g, self.scale_g);
        let b = map_ch(c.b, self.scale_b);

        match self.channel_order.to_ascii_lowercase().as_str() {
            "rbg" => RgbColor::new(r, b, g),
            "grb" => RgbColor::new(g, r, b),
            "gbr" => RgbColor::new(g, b, r),
            "brg" => RgbColor::new(b, r, g),
            "bgr" => RgbColor::new(b, g, r),
            _ => RgbColor::new(r, g, b),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlmanacConfig {
    /// False until user explicitly triggers auto-locate or manually sets a city/coordinates.
    #[serde(default)]
    pub configured: bool,
    #[serde(default = "default_city")]
    pub city: String,
    #[serde(default = "default_country_code")]
    pub country_code: String,
    #[serde(default)]
    pub latitude: f64,
    #[serde(default)]
    pub longitude: f64,
    /// "auto" | "chinese_lunar" | "japanese_wareki" | "islamic_hijri" | "thai_buddhist" | "western"
    #[serde(default = "default_cal_mode")]
    pub calendar_mode: String,
    /// Weather refresh interval in minutes (minimum 5, default 15).
    #[serde(default = "default_weather_refresh_mins")]
    pub refresh_mins: u64,
}

fn default_city() -> String { "未设置".into() }
fn default_country_code() -> String { "CN".into() }
fn default_cal_mode() -> String { "auto".into() }
fn default_weather_refresh_mins() -> u64 { 15 }

impl Default for AlmanacConfig {
    fn default() -> Self {
        Self {
            configured: false,
            city: default_city(),
            country_code: default_country_code(),
            latitude: 0.0,
            longitude: 0.0,
            calendar_mode: default_cal_mode(),
            refresh_mins: default_weather_refresh_mins(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_http_port")]
    pub http_port: u16,
    #[serde(default = "default_true")]
    pub enable_virtual_gamepad: bool,
    /// Default LCD home page shown on startup: "almanac" | "keymap" | "music" | "sys" | "market" | "timer" | "bongo" | "clipboard" | "telemetry" | "agent".
    #[serde(default = "default_lcd_page")]
    pub default_page: String,
    /// When true, remember and restore the last active LCD page across restarts/reboots.
    #[serde(default)]
    pub remember_last_page: bool,
    /// Persisted last active LCD page index (0..9) used when `remember_last_page = true`.
    #[serde(default = "default_last_page")]
    pub last_page: u8,
    /// Enabled LCD page indices (0..9). Disabled pages are skipped when pressing L1/L2 on G13.
    #[serde(default = "default_enabled_pages")]
    pub enabled_pages: Vec<u8>,
    /// Default countdown timer duration in seconds (default 300 = 5 minutes).
    #[serde(default = "default_timer_secs")]
    pub timer_default_secs: u64,
    /// Synced lyrics 2-row layout: "current_next" (default: current on row 2, preview on row 3)
    /// or "prev_current" (previous on row 2, active lyric on row 3).
    #[serde(default = "default_lyrics_mode")]
    pub lyrics_mode: String,
    /// Keymap HUD style: "boxed" (default: classic individual keycap boxes with balanced CJK centering)
    /// or "compact" (full-width shared-border 22px grid fitting 2 CJK chars unclipped).
    #[serde(default = "default_hud_layout")]
    pub hud_layout: String,
    /// UI & LCD display language: "zh" (default) or "en".
    #[serde(default = "default_ui_lang")]
    pub ui_lang: String,
    #[serde(default)]
    pub screen_protection: ScreenProtectionConfig,
    #[serde(default)]
    pub rgb_calibration: RgbCalibrationConfig,
    #[serde(default)]
    pub almanac: AlmanacConfig,
    #[serde(default)]
    pub market: MarketConfig,
    #[serde(default)]
    pub profiles: Vec<ProfileConfig>,
}

fn default_lcd_page() -> String {
    "almanac".into()
}

fn default_last_page() -> u8 {
    2 // Almanac & Weather
}

fn default_enabled_pages() -> Vec<u8> {
    (0..11).collect()
}

fn default_timer_secs() -> u64 {
    300 // 5 minutes
}

fn default_lyrics_mode() -> String {
    "current_next".into()
}

fn default_hud_layout() -> String {
    "boxed".into()
}

fn default_ui_lang() -> String {
    "zh".into()
}

impl AppConfig {
    pub fn is_page_enabled(&self, p: u8) -> bool {
        if self.enabled_pages.is_empty() {
            return true;
        }
        self.enabled_pages.contains(&(p % 11))
    }

    pub fn next_enabled_page(&self, current: u8) -> u8 {
        let cur = current % 11;
        for step in 1..=11 {
            let cand = (cur + step) % 11;
            if self.is_page_enabled(cand) {
                return cand;
            }
        }
        cur
    }

    pub fn prev_enabled_page(&self, current: u8) -> u8 {
        let cur = current % 11;
        for step in 1..=11 {
            let cand = (cur + 11 - step) % 11;
            if self.is_page_enabled(cand) {
                return cand;
            }
        }
        cur
    }

    pub fn nearest_enabled_page(&self, preferred: u8) -> u8 {
        let p = preferred % 11;
        if self.is_page_enabled(p) {
            p
        } else {
            self.next_enabled_page(p)
        }
    }

    pub fn parsed_default_page_index(&self) -> u8 {
        match self.default_page.trim().to_ascii_lowercase().as_str() {
            "keymap" | "hud" | "0" => 0,
            "music" | "media" | "1" => 1,
            "almanac" | "weather" | "calendar" | "2" => 2,
            "sys" | "monitor" | "3" => 3,
            "market" | "ticker" | "stock" | "4" => 4,
            "timer" | "countdown" | "5" => 5,
            "bongo" | "cat" | "6" => 6,
            "clipboard" | "clip" | "7" => 7,
            "telemetry" | "joy" | "8" => 8,
            "agent" | "ai" | "9" => 9,
            "snake" | "game" | "10" => 10,
            _ => 2, // Default home page: Almanac & Weather
        }
    }
}

fn default_http_port() -> u16 {
    19130
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileConfig {
    pub id: String,
    pub name: String,
    /// Match foreground executable names (case-insensitive, e.g. `["Photoshop.exe"]`). Empty = default fallback.
    #[serde(default)]
    pub processes: Vec<String>,
    /// RGB backlight theme [r, g, b].
    #[serde(default = "default_rgb")]
    pub rgb: [u8; 3],
    /// Hard-lock 1:1 key remap only (blocks chords/macros/momentary layers for OW2 Warden safety).
    #[serde(default)]
    pub pure_one_to_one: bool,
    /// Joystick mode: "wasd", "xinput", "shuttle", "disabled".
    #[serde(default = "default_joy_mode")]
    pub joystick_mode: String,
    #[serde(default = "default_deadzone")]
    pub deadzone: u8,
    /// Shuttle bindings when joystick_mode = "shuttle": [left, right, up, down].
    #[serde(default)]
    pub shuttle_keys: Option<[String; 4]>,
    /// Layers (index 0 = M1, 1 = M2, 2 = M3, 3+ = Momentary sub-layers).
    #[serde(default)]
    pub layers: Vec<LayerConfig>,
}

fn default_rgb() -> [u8; 3] {
    [0, 180, 255]
}
fn default_joy_mode() -> String {
    "wasd".into()
}
fn default_deadzone() -> u8 {
    20
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerConfig {
    pub name: String,
    /// Map of G13 key name (e.g. "G1", "ThumbLeft") -> action spec (e.g. "W", "Ctrl+Z", "LayerHold:1").
    #[serde(default)]
    pub keys: HashMap<String, String>,
    /// Optional short 3-4 char LCD HUD labels per G-key (e.g. "G1" -> "UNDO").
    #[serde(default)]
    pub labels: HashMap<String, String>,
}

impl ProfileConfig {
    pub fn rgb_color(&self) -> RgbColor {
        RgbColor::new(self.rgb[0], self.rgb[1], self.rgb[2])
    }

    pub fn parsed_joy_mode(&self) -> JoystickMode {
        match self.joystick_mode.to_ascii_lowercase().as_str() {
            "xinput_r" | "xinput_right" | "right_stick" => JoystickMode::AnalogXInputRight,
            "xinput" | "analog" => JoystickMode::AnalogXInput,
            "shuttle" | "adobe" | "arrows" => JoystickMode::AnalogShuttle,
            "mouse" | "cursor" => JoystickMode::Mouse,
            "disabled" | "off" => JoystickMode::Disabled,
            _ => JoystickMode::Digital8Way,
        }
    }

    pub fn joystick_config(&self, center_x: u8, center_y: u8) -> JoystickConfig {
        JoystickConfig {
            mode: self.parsed_joy_mode(),
            center_x,
            center_y,
            deadzone: self.deadzone,
            ..Default::default()
        }
    }

    pub fn load_into_state_machine(&self, sm: &mut StateMachine) {
        sm.clear_all_bindings();
        sm.security_mode = if self.pure_one_to_one {
            ProfileSecurityMode::PureOneToOne
        } else {
            ProfileSecurityMode::Standard
        };

        // Built-in hardware navigation defaults (can be overridden by profile)
        sm.bind(0, G13Key::M1, KeyAction::SetBaseLayer(0));
        sm.bind(0, G13Key::M2, KeyAction::SetBaseLayer(1));
        sm.bind(0, G13Key::M3, KeyAction::SetBaseLayer(2));
        sm.bind(0, G13Key::Bd, KeyAction::SystemAction(sys_action::LCD_ACTION_1));
        sm.bind(0, G13Key::L1, KeyAction::SystemAction(sys_action::LCD_PREV_PAGE));
        sm.bind(0, G13Key::L2, KeyAction::SystemAction(sys_action::LCD_NEXT_PAGE));
        sm.bind(0, G13Key::L3, KeyAction::SystemAction(sys_action::CYCLE_JOY_MODE));
        sm.bind(0, G13Key::L4, KeyAction::SystemAction(sys_action::LCD_ACTION_2));
        sm.bind(0, G13Key::Backlight, KeyAction::SystemAction(sys_action::TOGGLE_BACKLIGHT));

        for (layer_idx, layer) in self.layers.iter().enumerate() {
            if layer_idx >= g13_core::state_machine::MAX_LAYERS {
                break;
            }
            for (key_name, spec) in &layer.keys {
                if let (Some(gkey), Some(action)) = (G13Key::from_name(key_name), parse_action(spec))
                {
                    sm.bind(layer_idx as u8, gkey, action);
                }
            }
        }
    }
}

pub fn load_or_default(path: &Path) -> AppConfig {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(cfg) = toml::from_str::<AppConfig>(&text) {
            if !cfg.profiles.is_empty() {
                return cfg;
            }
        }
    }
    default_config()
}

/// Parse action string like "W", "Ctrl+Z", "Ctrl+Shift+S", "LayerHold:1", "Sys:AgentApprove".
pub fn parse_action(spec: &str) -> Option<KeyAction> {
    let s = spec.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Some(KeyAction::None);
    }
    if let Some(rest) = s.strip_prefix("LayerHold:") {
        let l: u8 = rest.trim().parse().ok()?;
        return Some(KeyAction::MomentaryLayer(l));
    }
    if let Some(rest) = s.strip_prefix("Layer:") {
        let l: u8 = rest.trim().parse().ok()?;
        return Some(KeyAction::SetBaseLayer(l));
    }
    if let Some(rest) = s.strip_prefix("Sys:") {
        let id = match rest.trim().to_ascii_lowercase().as_str() {
            "lcdprev" => sys_action::LCD_PREV_PAGE,
            "lcdnext" => sys_action::LCD_NEXT_PAGE,
            "cyclejoy" => sys_action::CYCLE_JOY_MODE,
            "agentapprove" => sys_action::AGENT_APPROVE,
            "agentreject" => sys_action::AGENT_REJECT,
            "agentfocus" => sys_action::AGENT_FOCUS,
            "togglebacklight" => sys_action::TOGGLE_BACKLIGHT,
            _ => return None,
        };
        return Some(KeyAction::SystemAction(id));
    }

    if s.contains('+') {
        let mut mod_bits = 0u8;
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        if parts.is_empty() {
            return None;
        }
        for &p in &parts[..parts.len() - 1] {
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mod_bits |= mods::CTRL,
                "shift" => mod_bits |= mods::SHIFT,
                "alt" => mod_bits |= mods::ALT,
                "win" | "meta" | "super" => mod_bits |= mods::WIN,
                _ => {}
            }
        }
        let vk = parse_vk(parts[parts.len() - 1])?;
        if mod_bits == 0 {
            Some(KeyAction::Key(vk))
        } else {
            Some(KeyAction::Chord {
                modifiers: mod_bits,
                vk,
            })
        }
    } else {
        parse_vk(s).map(KeyAction::Key)
    }
}

pub fn parse_vk(name: &str) -> Option<u16> {
    let u = name.trim().to_ascii_uppercase();
    if u.len() == 1 {
        let b = u.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(b as u16);
        }
    }
    match u.as_str() {
        "SPACE" => Some(0x20),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "TAB" => Some(0x09),
        "BACKSPACE" | "BS" => Some(0x08),
        "DELETE" | "DEL" => Some(0x2E),
        "SHIFT" | "LSHIFT" => Some(0xA0),
        "CTRL" | "LCTRL" => Some(0xA2),
        "ALT" | "LALT" => Some(0xA4),
        "WIN" | "LWIN" => Some(0x5B),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PGUP" => Some(0x21),
        "PGDN" => Some(0x22),
        "[" | "LBRACKET" => Some(0xDB),
        "]" | "RBRACKET" => Some(0xDD),
        ";" | "SEMICOLON" => Some(0xBA),
        "," | "COMMA" => Some(0xBC),
        "." | "PERIOD" => Some(0xBE),
        "/" | "SLASH" => Some(0xBF),
        "-" | "MINUS" => Some(0xBD),
        "=" | "EQUAL" | "PLUS" => Some(0xBB),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "MEDIAPLAY" | "PLAYPAUSE" => Some(0xB3),
        "MEDIANEXT" | "NEXTTRACK" => Some(0xB0),
        "MEDIAPREV" | "PREVTRACK" => Some(0xB1),
        "MEDIASTOP" => Some(0xB2),
        "VOLMUTE" | "MUTE" => Some(0xAD),
        "VOLDOWN" => Some(0xAE),
        "VOLUP" => Some(0xAF),
        _ => None,
    }
}

pub fn default_config() -> AppConfig {
    AppConfig {
        http_port: 19130,
        enable_virtual_gamepad: true,
        default_page: default_lcd_page(),
        remember_last_page: false,
        last_page: default_last_page(),
        enabled_pages: default_enabled_pages(),
        timer_default_secs: default_timer_secs(),
        lyrics_mode: default_lyrics_mode(),
        hud_layout: default_hud_layout(),
        ui_lang: default_ui_lang(),
        screen_protection: ScreenProtectionConfig::default(),
        rgb_calibration: RgbCalibrationConfig::default(),
        almanac: AlmanacConfig::default(),
        market: MarketConfig::default(),
        profiles: vec![
            ProfileConfig {
                id: "default".into(),
                name: "SYSTEM".into(),
                processes: vec![],
                rgb: [0, 180, 255],
                pure_one_to_one: false,
                joystick_mode: "shuttle".into(),
                deadzone: 20,
                shuttle_keys: Some(["Left".into(), "Right".into(), "Up".into(), "Down".into()]),
                layers: vec![
                    // M1: Safe high-frequency daily editing & system tools (centered golden zones)
                    LayerConfig {
                        name: "EDIT".into(),
                        keys: HashMap::from([
                            ("G1".into(), "Esc".into()),
                            ("G2".into(), "Win+V".into()),
                            ("G3".into(), "Ctrl+F".into()),
                            ("G4".into(), "Ctrl+S".into()),
                            ("G5".into(), "Win+Shift+S".into()),
                            ("G6".into(), "Win+H".into()),
                            ("G7".into(), "Win+D".into()),
                            ("G8".into(), "Tab".into()),
                            ("G9".into(), "Ctrl+A".into()),
                            ("G10".into(), "Ctrl+C".into()),
                            ("G11".into(), "Ctrl+V".into()),
                            ("G12".into(), "Ctrl+Z".into()),
                            ("G13".into(), "Ctrl+Shift+Z".into()),
                            ("G14".into(), "Ctrl+Shift+V".into()),
                            ("G15".into(), "Shift".into()),
                            ("G16".into(), "Backspace".into()),
                            ("G17".into(), "F5".into()),
                            ("G18".into(), "Ctrl+T".into()),
                            ("G19".into(), "Ctrl+Shift+T".into()),
                            ("G20".into(), "Ctrl".into()),
                            ("G21".into(), "Alt".into()),
                            ("G22".into(), "Space".into()),
                            ("ThumbLeft".into(), "Enter".into()),
                            ("ThumbDown".into(), "Alt+Tab".into()),
                            ("StickClick".into(), "Win+Tab".into()),
                        ]),
                        labels: HashMap::from([
                            ("G1".into(), "ESC".into()),
                            ("G2".into(), "剪贴".into()),
                            ("G3".into(), "查找".into()),
                            ("G4".into(), "保存".into()),
                            ("G5".into(), "截图".into()),
                            ("G6".into(), "语音".into()),
                            ("G7".into(), "桌面".into()),
                            ("G8".into(), "TAB".into()),
                            ("G9".into(), "全选".into()),
                            ("G10".into(), "复制".into()),
                            ("G11".into(), "粘贴".into()),
                            ("G12".into(), "撤销".into()),
                            ("G13".into(), "重做".into()),
                            ("G14".into(), "纯粘".into()),
                            ("G15".into(), "SHF".into()),
                            ("G16".into(), "退格".into()),
                            ("G17".into(), "刷新".into()),
                            ("G18".into(), "新页".into()),
                            ("G19".into(), "恢复".into()),
                        ]),
                    },
                    // M2: Browser navigation & Win11 window snapping (symmetric golden 3-key center)
                    LayerConfig {
                        name: "WEB".into(),
                        keys: HashMap::from([
                            ("G1".into(), "Esc".into()),
                            ("G3".into(), "Ctrl+Shift+Tab".into()),
                            ("G4".into(), "F5".into()),
                            ("G5".into(), "Ctrl+Tab".into()),
                            ("G6".into(), "Ctrl+-".into()),
                            ("G7".into(), "Ctrl+=".into()),
                            ("G10".into(), "Alt+Left".into()),
                            ("G11".into(), "Home".into()),
                            ("G12".into(), "Alt+Right".into()),
                            ("G15".into(), "Win+Down".into()),
                            ("G16".into(), "Win+Left".into()),
                            ("G17".into(), "Win+Up".into()),
                            ("G18".into(), "Win+Right".into()),
                            ("G19".into(), "Ctrl+W".into()),
                            ("G20".into(), "Ctrl+Win+Left".into()),
                            ("G22".into(), "Ctrl+Win+Right".into()),
                            ("ThumbLeft".into(), "Enter".into()),
                            ("ThumbDown".into(), "Alt+Tab".into()),
                            ("StickClick".into(), "Win+Tab".into()),
                        ]),
                        labels: HashMap::from([
                            ("G1".into(), "ESC".into()),
                            ("G3".into(), "左页".into()),
                            ("G4".into(), "刷新".into()),
                            ("G5".into(), "右页".into()),
                            ("G6".into(), "缩小".into()),
                            ("G7".into(), "放大".into()),
                            ("G10".into(), "后退".into()),
                            ("G11".into(), "回顶".into()),
                            ("G12".into(), "前进".into()),
                            ("G15".into(), "最小".into()),
                            ("G16".into(), "左屏".into()),
                            ("G17".into(), "最大".into()),
                            ("G18".into(), "右屏".into()),
                            ("G19".into(), "关页".into()),
                        ]),
                    },
                    // M3: Centered 3x2 Volume & Media deck + System utilities
                    LayerConfig {
                        name: "MEDIA".into(),
                        keys: HashMap::from([
                            ("G1".into(), "Win+L".into()),
                            ("G3".into(), "VolDown".into()),
                            ("G4".into(), "VolMute".into()),
                            ("G5".into(), "VolUp".into()),
                            ("G10".into(), "MediaPrev".into()),
                            ("G11".into(), "MediaPlay".into()),
                            ("G12".into(), "MediaNext".into()),
                            ("G16".into(), "Ctrl+Shift+Esc".into()),
                            ("G17".into(), "Win+E".into()),
                            ("G18".into(), "Win+I".into()),
                            ("ThumbLeft".into(), "Enter".into()),
                            ("ThumbDown".into(), "Alt+Tab".into()),
                            ("StickClick".into(), "Win+Tab".into()),
                        ]),
                        labels: HashMap::from([
                            ("G1".into(), "锁屏".into()),
                            ("G3".into(), "音-".into()),
                            ("G4".into(), "静音".into()),
                            ("G5".into(), "音+".into()),
                            ("G10".into(), "上曲".into()),
                            ("G11".into(), "播放".into()),
                            ("G12".into(), "下曲".into()),
                            ("G16".into(), "任务".into()),
                            ("G17".into(), "文件".into()),
                            ("G18".into(), "设置".into()),
                        ]),
                    },
                ],
            },
            ProfileConfig {
                id: "adobe_ps".into(),
                name: "ADOBE PS".into(),
                processes: vec!["Photoshop.exe".into()],
                rgb: [49, 168, 255],
                pure_one_to_one: false,
                joystick_mode: "shuttle".into(),
                deadzone: 18,
                shuttle_keys: Some(["[".into(), "]".into(), "Ctrl+=".into(), "Ctrl+-".into()]),
                layers: vec![
                    LayerConfig {
                        name: "DRAW".into(),
                        keys: HashMap::from([
                            ("G1".into(), "B".into()),
                            ("G2".into(), "E".into()),
                            ("G3".into(), "V".into()),
                            ("G4".into(), "M".into()),
                            ("G5".into(), "L".into()),
                            ("G6".into(), "Ctrl+Z".into()),
                            ("G7".into(), "Ctrl+Shift+Z".into()),
                            ("G15".into(), "Shift".into()),
                            ("G20".into(), "Ctrl".into()),
                            ("G22".into(), "Space".into()),
                            ("ThumbDown".into(), "LayerHold:1".into()),
                        ]),
                        labels: HashMap::from([
                            ("G1".into(), "BRSH".into()),
                            ("G2".into(), "ERAS".into()),
                            ("G3".into(), "MOVE".into()),
                            ("G4".into(), "MARQ".into()),
                            ("G5".into(), "LASO".into()),
                            ("G6".into(), "UNDO".into()),
                            ("G7".into(), "REDO".into()),
                        ]),
                    },
                    LayerConfig {
                        name: "LAYER".into(),
                        keys: HashMap::from([
                            ("G1".into(), "Ctrl+J".into()),
                            ("G2".into(), "Ctrl+G".into()),
                            ("G3".into(), "Ctrl+T".into()),
                            ("G4".into(), "Ctrl+D".into()),
                            ("G5".into(), "Ctrl+S".into()),
                        ]),
                        labels: HashMap::from([
                            ("G1".into(), "DUP".into()),
                            ("G2".into(), "GRP".into()),
                            ("G3".into(), "XFRM".into()),
                            ("G4".into(), "DSLC".into()),
                            ("G5".into(), "SAVE".into()),
                        ]),
                    },
                ],
            },
            ProfileConfig {
                id: "adobe_pr".into(),
                name: "ADOBE PR".into(),
                processes: vec!["Adobe Premiere Pro.exe".into(), "AfterFX.exe".into()],
                rgb: [153, 153, 255],
                pure_one_to_one: false,
                joystick_mode: "shuttle".into(),
                deadzone: 18,
                shuttle_keys: Some(["Left".into(), "Right".into(), "=".into(), "-".into()]),
                layers: vec![LayerConfig {
                    name: "EDIT".into(),
                    keys: HashMap::from([
                        ("G1".into(), "V".into()),
                        ("G2".into(), "C".into()),
                        ("G3".into(), "Ctrl+K".into()),
                        ("G4".into(), "I".into()),
                        ("G5".into(), "O".into()),
                        ("G6".into(), "Ctrl+Z".into()),
                        ("G7".into(), "Ctrl+S".into()),
                        ("G22".into(), "Space".into()),
                    ]),
                    labels: HashMap::from([
                        ("G1".into(), "SEL".into()),
                        ("G2".into(), "RAZR".into()),
                        ("G3".into(), "CUT".into()),
                        ("G4".into(), "IN".into()),
                        ("G5".into(), "OUT".into()),
                        ("G6".into(), "UNDO".into()),
                        ("G7".into(), "SAVE".into()),
                    ]),
                }],
            },
            ProfileConfig {
                id: "civ6".into(),
                name: "CIV VI".into(),
                processes: vec!["CivilizationVI.exe".into(), "CivilizationVI_DX12.exe".into()],
                rgb: [235, 175, 40],
                pure_one_to_one: false,
                joystick_mode: "wasd".into(),
                deadzone: 20,
                shuttle_keys: None,
                layers: vec![LayerConfig {
                    name: "TURN".into(),
                    keys: HashMap::from([
                        ("G1".into(), "F5".into()),
                        ("G2".into(), "T".into()),
                        ("G3".into(), "C".into()),
                        ("G4".into(), "E".into()),
                        ("G5".into(), "F".into()),
                        ("G6".into(), "Space".into()),
                        ("G7".into(), "Enter".into()),
                        ("G22".into(), "Enter".into()),
                    ]),
                    labels: HashMap::from([
                        ("G1".into(), "QSAV".into()),
                        ("G2".into(), "TECH".into()),
                        ("G3".into(), "CIVC".into()),
                        ("G4".into(), "EXPL".into()),
                        ("G5".into(), "FORT".into()),
                        ("G6".into(), "SKIP".into()),
                        ("G7".into(), "NEXT".into()),
                    ]),
                }],
            },
            ProfileConfig {
                id: "overwatch".into(),
                name: "OW2 1:1".into(),
                processes: vec!["Overwatch.exe".into()],
                rgb: [255, 120, 0],
                pure_one_to_one: true,
                joystick_mode: "wasd".into(),
                deadzone: 22,
                shuttle_keys: None,
                layers: vec![LayerConfig {
                    name: "PURE".into(),
                    keys: HashMap::from([
                        ("G1".into(), "Esc".into()),
                        ("G3".into(), "Q".into()),
                        ("G4".into(), "W".into()),
                        ("G5".into(), "E".into()),
                        ("G6".into(), "R".into()),
                        ("G10".into(), "A".into()),
                        ("G11".into(), "S".into()),
                        ("G12".into(), "D".into()),
                        ("G15".into(), "Shift".into()),
                        ("G20".into(), "Ctrl".into()),
                        ("G22".into(), "Space".into()),
                        ("ThumbLeft".into(), "V".into()),
                    ]),
                    labels: HashMap::from([
                        ("G3".into(), "ULT".into()),
                        ("G4".into(), "W".into()),
                        ("G5".into(), "E".into()),
                        ("G6".into(), "RLD".into()),
                        ("G10".into(), "A".into()),
                        ("G11".into(), "S".into()),
                        ("G12".into(), "D".into()),
                    ]),
                }],
            },
            ProfileConfig {
                id: "sky".into(),
                name: "SKY COTL".into(),
                processes: vec!["Sky.exe".into()],
                rgb: [120, 210, 255],
                pure_one_to_one: false,
                joystick_mode: "xinput_r".into(),
                deadzone: 18,
                shuttle_keys: None,
                layers: vec![
                    LayerConfig {
                        name: "FLY".into(),
                        keys: HashMap::from([
                            ("G4".into(), "W".into()),
                            ("G10".into(), "A".into()),
                            ("G11".into(), "S".into()),
                            ("G12".into(), "D".into()),
                            ("G15".into(), "Shift".into()),
                            ("G22".into(), "Space".into()),
                            ("G5".into(), "E".into()),
                            ("G6".into(), "F".into()),
                            ("G7".into(), "R".into()),
                        ]),
                        labels: HashMap::from([
                            ("G4".into(), "W".into()),
                            ("G5".into(), "ACT".into()),
                            ("G6".into(), "CALL".into()),
                            ("G7".into(), "GLID".into()),
                        ]),
                    },
                    LayerConfig {
                        name: "EMOTE".into(),
                        keys: HashMap::from([
                            ("G1".into(), "1".into()),
                            ("G2".into(), "2".into()),
                            ("G3".into(), "3".into()),
                            ("G4".into(), "4".into()),
                        ]),
                        labels: HashMap::new(),
                    },
                    // M3 = Centered 3x5 Sky 15-key Piano layout matching physical G13 columns!
                    // Row 1: G2..G6 | Row 2: G9..G13 | Row 3: G15..G19
                    LayerConfig {
                        name: "PIANO".into(),
                        keys: HashMap::from([
                            ("G1".into(), "Esc".into()),
                            ("G2".into(), "Y".into()),
                            ("G3".into(), "U".into()),
                            ("G4".into(), "I".into()),
                            ("G5".into(), "O".into()),
                            ("G6".into(), "P".into()),
                            ("G9".into(), "H".into()),
                            ("G10".into(), "J".into()),
                            ("G11".into(), "K".into()),
                            ("G12".into(), "L".into()),
                            ("G13".into(), ";".into()),
                            ("G15".into(), "N".into()),
                            ("G16".into(), "M".into()),
                            ("G17".into(), ",".into()),
                            ("G18".into(), ".".into()),
                            ("G19".into(), "/".into()),
                        ]),
                        labels: HashMap::from([
                            ("G2".into(), "1".into()),
                            ("G3".into(), "2".into()),
                            ("G4".into(), "3".into()),
                            ("G5".into(), "4".into()),
                            ("G6".into(), "5".into()),
                            ("G9".into(), "6".into()),
                            ("G10".into(), "7".into()),
                            ("G11".into(), "1+".into()),
                            ("G12".into(), "2+".into()),
                            ("G13".into(), "3+".into()),
                            ("G15".into(), "4+".into()),
                            ("G16".into(), "5+".into()),
                            ("G17".into(), "6+".into()),
                            ("G18".into(), "7+".into()),
                            ("G19".into(), "1++".into()),
                        ]),
                    },
                ],
            },
        ],
    }
}
