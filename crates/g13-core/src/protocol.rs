//! Logitech G13 USB HID protocol definitions (VID 0x046D, PID 0xC21C).
//! Verified live on Windows 11 native HID (UsagePage 0xFF00, Usage 0x0000):
//! - Input report:  8 bytes (Report ID 0x01)
//! - Output report: 992 bytes (Report ID 0x03 + 31B header + 960B LCD)
//! - Feature reports: 5 bytes (0x05 M-LEDs, 0x07 RGB backlight)

pub const G13_VID: u16 = 0x046D;
pub const G13_PID: u16 = 0xC21C;

/// Never touch Logitech G710/G710+ (0x046D:0xC24D) so LGS remains untouched.
pub const G710_PID: u16 = 0xC24D;

pub const G13_INPUT_LEN: usize = 8;
pub const G13_FEATURE_LEN: usize = 5;

pub const REPORT_ID_INPUT: u8 = 0x01;
pub const REPORT_ID_LCD: u8 = 0x03;
pub const REPORT_ID_MLEDS: u8 = 0x05;
pub const REPORT_ID_RGB: u8 = 0x07;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum G13Key {
    // Byte 3 (G1..G8)
    G1 = 0,
    G2 = 1,
    G3 = 2,
    G4 = 3,
    G5 = 4,
    G6 = 5,
    G7 = 6,
    G8 = 7,
    // Byte 4 (G9..G16)
    G9 = 8,
    G10 = 9,
    G11 = 10,
    G12 = 11,
    G13 = 12,
    G14 = 13,
    G15 = 14,
    G16 = 15,
    // Byte 5 (G17..G22 + Light)
    G17 = 16,
    G18 = 17,
    G19 = 18,
    G20 = 19,
    G21 = 20,
    G22 = 21,
    // bit 22 unused
    Backlight = 23,
    // Byte 6 (BD, L1..L4, M1..M3)
    Bd = 24,
    L1 = 25,
    L2 = 26,
    L3 = 27,
    L4 = 28,
    M1 = 29,
    M2 = 30,
    M3 = 31,
    // Byte 7 (MR, Thumb buttons, Stick click)
    Mr = 32,
    ThumbLeft = 33,
    ThumbDown = 34,
    StickClick = 35,
}

impl G13Key {
    pub const ALL: [G13Key; 35] = [
        G13Key::G1, G13Key::G2, G13Key::G3, G13Key::G4, G13Key::G5, G13Key::G6, G13Key::G7, G13Key::G8,
        G13Key::G9, G13Key::G10, G13Key::G11, G13Key::G12, G13Key::G13, G13Key::G14, G13Key::G15, G13Key::G16,
        G13Key::G17, G13Key::G18, G13Key::G19, G13Key::G20, G13Key::G21, G13Key::G22,
        G13Key::Backlight,
        G13Key::Bd, G13Key::L1, G13Key::L2, G13Key::L3, G13Key::L4, G13Key::M1, G13Key::M2, G13Key::M3,
        G13Key::Mr, G13Key::ThumbLeft, G13Key::ThumbDown, G13Key::StickClick,
    ];

    pub const fn bit_index(self) -> u8 {
        self as u8
    }

    pub const fn mask(self) -> u64 {
        1u64 << (self as u8)
    }

    pub const fn name(self) -> &'static str {
        match self {
            G13Key::G1 => "G1", G13Key::G2 => "G2", G13Key::G3 => "G3", G13Key::G4 => "G4",
            G13Key::G5 => "G5", G13Key::G6 => "G6", G13Key::G7 => "G7", G13Key::G8 => "G8",
            G13Key::G9 => "G9", G13Key::G10 => "G10", G13Key::G11 => "G11", G13Key::G12 => "G12",
            G13Key::G13 => "G13", G13Key::G14 => "G14", G13Key::G15 => "G15", G13Key::G16 => "G16",
            G13Key::G17 => "G17", G13Key::G18 => "G18", G13Key::G19 => "G19", G13Key::G20 => "G20",
            G13Key::G21 => "G21", G13Key::G22 => "G22",
            G13Key::Backlight => "Backlight",
            G13Key::Bd => "BD", G13Key::L1 => "L1", G13Key::L2 => "L2", G13Key::L3 => "L3", G13Key::L4 => "L4",
            G13Key::M1 => "M1", G13Key::M2 => "M2", G13Key::M3 => "M3", G13Key::Mr => "MR",
            G13Key::ThumbLeft => "ThumbLeft", G13Key::ThumbDown => "ThumbDown", G13Key::StickClick => "StickClick",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        for k in Self::ALL {
            if k.name().eq_ignore_ascii_case(name) {
                return Some(k);
            }
        }
        None
    }
}

/// Decoded state from one 8-byte G13 HID input report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputState {
    pub joy_x: u8,
    pub joy_y: u8,
    /// Bitmask of pressed keys matching `G13Key::mask()`.
    /// Note: Byte 7 bit 7 (backlight hardware state) is separated into `backlight_on`.
    pub keys_mask: u64,
    pub backlight_on: bool,
}

impl InputState {
    pub fn from_report(buf: &[u8]) -> Option<Self> {
        if buf.len() < 7 {
            return None;
        }
        // Accept either 8-byte Report ID 0x01 or 7-byte raw payload without Report ID
        let (joy_x, joy_y, b3, b4, b5, b6, b7) = if buf.len() >= G13_INPUT_LEN && buf[0] == REPORT_ID_INPUT {
            (buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7])
        } else {
            (buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6])
        };

        // Live hardware verification on G13 (VID 046D PID C21C):
        // Byte 5 bit 7 (0x80) reflects hardware backlight ON/OFF state, not a momentary key press!
        let backlight_on = (b5 & 0x80) != 0 || (b7 & 0x80) != 0;
        let b5_keys = b5 & 0x3F; // G17..G22 only (bits 0..5)
        let b7_keys = b7 & 0x0F; // MR(0), ThumbLeft(1), ThumbDown(2), StickClick(3)

        let keys_mask = (b3 as u64)
            | ((b4 as u64) << 8)
            | ((b5_keys as u64) << 16)
            | ((b6 as u64) << 24)
            | ((b7_keys as u64) << 32);

        Some(Self {
            joy_x,
            joy_y,
            keys_mask,
            backlight_on,
        })
    }

    #[inline]
    pub const fn is_pressed(&self, key: G13Key) -> bool {
        (self.keys_mask & key.mask()) != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const CYAN: Self = Self::new(0, 180, 255);
    pub const AMBER: Self = Self::new(255, 160, 0);
    pub const RED: Self = Self::new(255, 32, 32);
    pub const GREEN: Self = Self::new(32, 220, 80);
    pub const ADOBE_PS: Self = Self::new(49, 168, 255);
    pub const ADOBE_PR: Self = Self::new(153, 153, 255);
    pub const ADOBE_AI: Self = Self::new(255, 154, 0);
    pub const OFF: Self = Self::new(0, 0, 0);

    pub const fn to_feature_report(self) -> [u8; G13_FEATURE_LEN] {
        [REPORT_ID_RGB, self.r, self.g, self.b, 0x00]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MLeds {
    pub m1: bool,
    pub m2: bool,
    pub m3: bool,
    pub mr: bool,
}

impl MLeds {
    pub const fn from_layer(layer: u8, mr: bool) -> Self {
        Self {
            m1: layer == 0,
            m2: layer == 1,
            m3: layer == 2,
            mr,
        }
    }

    pub const fn bits(self) -> u8 {
        (if self.m1 { 0x01 } else { 0 })
            | (if self.m2 { 0x02 } else { 0 })
            | (if self.m3 { 0x04 } else { 0 })
            | (if self.mr { 0x08 } else { 0 })
    }

    pub const fn to_feature_report(self) -> [u8; G13_FEATURE_LEN] {
        [REPORT_ID_MLEDS, self.bits(), 0x00, 0x00, 0x00]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_input_report_keys_and_joystick() {
        // G1 + G22 + M1 + MR + StickClick + backlight_on
        let report = [0x01, 0x7A, 0x7C, 0x01, 0x00, 0x20, 0x20, 0x89];
        let state = InputState::from_report(&report).unwrap();
        assert_eq!(state.joy_x, 0x7A);
        assert_eq!(state.joy_y, 0x7C);
        assert!(state.is_pressed(G13Key::G1));
        assert!(state.is_pressed(G13Key::G22));
        assert!(state.is_pressed(G13Key::M1));
        assert!(state.is_pressed(G13Key::Mr));
        assert!(state.is_pressed(G13Key::StickClick));
        assert!(!state.is_pressed(G13Key::ThumbLeft));
        assert!(state.backlight_on);
    }

    #[test]
    fn rgb_and_mleds_reports() {
        assert_eq!(RgbColor::CYAN.to_feature_report(), [0x07, 0, 180, 255, 0]);
        assert_eq!(MLeds::from_layer(1, true).to_feature_report(), [0x05, 0x0A, 0, 0, 0]);
    }
}
