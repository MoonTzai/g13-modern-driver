//! Mode 2 (Hardware USB-to-USB Bridge) binary wire protocol shared between
//! PC host (`g13-transport`) and RP2040/Teensy firmware (`g13-bridge-fw`).
//!
//! Frame layout (little-endian):
//!   [0xA5, 0x5A, cmd: u8, len_lo: u8, len_hi: u8, payload: [u8; len], crc8: u8]

use crate::lcd::LCD_BYTES;
use crate::protocol::{MLeds, RgbColor};

pub const BRIDGE_SYNC: [u8; 2] = [0xA5, 0x5A];
pub const BRIDGE_HEADER_LEN: usize = 5;
pub const BRIDGE_MAX_PAYLOAD: usize = LCD_BYTES; // 960 bytes max (full LCD frame)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BridgeCommand {
    /// Host -> Bridge: ping / query firmware version & capabilities.
    Ping = 0x01,
    /// Bridge -> Host: pong + hardware mode status.
    Pong = 0x02,
    /// Host -> Bridge: push full 960-byte LCD framebuffer to G13.
    PushLcdFull = 0x10,
    /// Host -> Bridge: set G13 RGB backlight (3 bytes: R, G, B).
    SetRgb = 0x11,
    /// Host -> Bridge: set G13 M1/M2/M3/MR LEDs (1 byte bitmask).
    SetMLeds = 0x12,
    /// Host -> Bridge: switch active onboard profile/layer (2 bytes: profile_id, layer_id).
    SetActiveProfile = 0x20,
    /// Host -> Bridge: set Pure 1:1 security lock flag for current profile (1 byte: 0/1).
    SetPureLock = 0x21,
    /// Bridge -> Host: forward raw 8-byte G13 input state (for LCD OSD L1-L4 & live UI preview).
    InputReportNotify = 0x30,
}

impl BridgeCommand {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0x01 => Some(Self::Ping),
            0x02 => Some(Self::Pong),
            0x10 => Some(Self::PushLcdFull),
            0x11 => Some(Self::SetRgb),
            0x12 => Some(Self::SetMLeds),
            0x20 => Some(Self::SetActiveProfile),
            0x21 => Some(Self::SetPureLock),
            0x30 => Some(Self::InputReportNotify),
            _ => None,
        }
    }
}

/// Simple CRC-8 (polynomial 0x07) suitable for no_std MCUs.
pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

pub struct BridgeFrame;

impl BridgeFrame {
    /// Encode a command + payload into `out`. Returns total encoded length.
    pub fn encode(cmd: BridgeCommand, payload: &[u8], out: &mut [u8]) -> Option<usize> {
        let len = payload.len();
        let total = BRIDGE_HEADER_LEN + len + 1;
        if len > BRIDGE_MAX_PAYLOAD || out.len() < total {
            return None;
        }
        out[0] = BRIDGE_SYNC[0];
        out[1] = BRIDGE_SYNC[1];
        out[2] = cmd as u8;
        out[3] = (len & 0xFF) as u8;
        out[4] = ((len >> 8) & 0xFF) as u8;
        out[5..5 + len].copy_from_slice(payload);
        out[5 + len] = crc8(&out[2..5 + len]);
        Some(total)
    }

    pub fn encode_rgb(color: RgbColor, out: &mut [u8; 9]) -> usize {
        Self::encode(BridgeCommand::SetRgb, &[color.r, color.g, color.b], out).unwrap()
    }

    pub fn encode_mleds(leds: MLeds, out: &mut [u8; 7]) -> usize {
        Self::encode(BridgeCommand::SetMLeds, &[leds.bits()], out).unwrap()
    }

    /// Validate and parse a complete frame slice. Returns `(cmd, payload_slice)`.
    pub fn decode(frame: &[u8]) -> Option<(BridgeCommand, &[u8])> {
        if frame.len() < BRIDGE_HEADER_LEN + 1 {
            return None;
        }
        if frame[0] != BRIDGE_SYNC[0] || frame[1] != BRIDGE_SYNC[1] {
            return None;
        }
        let cmd = BridgeCommand::from_u8(frame[2])?;
        let len = (frame[3] as usize) | ((frame[4] as usize) << 8);
        if frame.len() < BRIDGE_HEADER_LEN + len + 1 {
            return None;
        }
        let expected_crc = crc8(&frame[2..5 + len]);
        if frame[5 + len] != expected_crc {
            return None;
        }
        Some((cmd, &frame[5..5 + len]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_rgb_frame() {
        let mut buf = [0u8; 9];
        let n = BridgeFrame::encode_rgb(RgbColor::AMBER, &mut buf);
        assert_eq!(n, 9);
        let (cmd, payload) = BridgeFrame::decode(&buf).unwrap();
        assert_eq!(cmd, BridgeCommand::SetRgb);
        assert_eq!(payload, &[255, 160, 0]);
    }
}
