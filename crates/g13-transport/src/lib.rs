//! Dual-mode Hardware Abstraction Layer (HAL) for Logitech G13.
//!
//! Unifies:
//! - Mode 1 (`DirectNativeHid`): Zero-driver Windows native `hid.dll` access to `046d:c21c`
//!   (never touches G710 `046d:c24d` so LGS remains 100% intact).
//! - Mode 2 (`HardwareBridge`): External RP2040/Teensy USB-to-USB bridge over CDC/WebHID.
//!   In Mode 2, the PC daemon automatically disables software key/gamepad injection and only
//!   syncs profiles, LCD frames (up to 60 FPS), and RGB colors.

pub mod bridge_stub;
#[cfg(windows)]
pub mod native_hid;
#[cfg(windows)]
pub mod winusb;

use g13_core::{InputState, LcdBuffer, MLeds, RgbColor};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportMode {
    /// Mode 1A (Recommended alongside LGS): Direct WinUSB (`winusb.dll`) to `046d:c21c`.
    /// Completely isolates G13 from Logitech Gaming Software while leaving G710 untouched!
    DirectWinUsb,
    /// Mode 1B: Zero-driver Windows native `hid.dll` access to `046d:c21c`.
    DirectNativeHid,
    /// Mode 2: Connected through RP2040/Teensy USB-to-USB hardware bridge.
    /// Bridge handles physical HID keyboard/mouse/XInput directly; PC only drives LCD/RGB/Profile sync.
    HardwareBridge,
}

impl TransportMode {
    /// Returns true if the PC daemon should perform software input injection.
    /// In Mode 2 (Hardware Bridge), hardware outputs physical HID reports directly (anti-cheat safe).
    pub const fn host_should_inject_input(self) -> bool {
        matches!(self, TransportMode::DirectWinUsb | TransportMode::DirectNativeHid)
    }
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("Logitech G13 (VID 046D, PID C21C) not found")]
    DeviceNotFound,
    #[error("I/O error (code {code}): {msg}")]
    Io { code: u32, msg: String },
    #[error("device disconnected")]
    Disconnected,
    #[error("unsupported on this platform")]
    Unsupported,
}

pub trait G13Transport: Send {
    fn mode(&self) -> TransportMode;

    /// Non-blocking or short-timeout poll for the next 8-byte input report.
    fn read_input(&mut self, timeout_ms: u32) -> Result<Option<InputState>, TransportError>;

    /// Push a full 160x43 LCD framebuffer to the G13 screen.
    fn write_lcd(&mut self, lcd: &LcdBuffer) -> Result<(), TransportError>;

    /// Set the RGB backlight color of keys + LCD.
    fn set_rgb(&mut self, color: RgbColor) -> Result<(), TransportError>;

    /// Set M1 / M2 / M3 / MR indicator LEDs.
    fn set_mleds(&mut self, leds: MLeds) -> Result<(), TransportError>;

    /// Notify hardware bridge (Mode 2) of active profile/layer & Pure 1:1 security lock.
    /// No-op in Mode 1 since the PC daemon owns the state machine.
    fn sync_bridge_profile(&mut self, _profile_id: u8, _layer_id: u8, _pure_lock: bool) -> Result<(), TransportError> {
        Ok(())
    }
}

/// Auto-detect and open the best available G13 transport.
/// Priority:
/// 1. Mode 2 Hardware Bridge (if `G13_BRIDGE_PORT` is set & responds)
/// 2. Mode 1A WinUSB (`046d:c21c` bound via Zadig — 100% isolated from LGS!)
/// 3. Mode 1B Native Windows HID (`046d:c21c` — exclusive-first, shared fallback)
pub fn open_auto() -> Result<Box<dyn G13Transport>, TransportError> {
    if let Ok(bridge) = bridge_stub::try_open_bridge() {
        return Ok(Box::new(bridge));
    }

    #[cfg(windows)]
    {
        if let Ok(wusb) = winusb::WinUsbTransport::open() {
            return Ok(Box::new(wusb));
        }
        let hid = native_hid::NativeHidTransport::open()?;
        return Ok(Box::new(hid));
    }

    #[cfg(not(windows))]
    Err(TransportError::Unsupported)
}
