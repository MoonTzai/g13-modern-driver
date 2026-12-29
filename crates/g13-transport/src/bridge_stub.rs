//! Mode 2 Hardware Bridge transport (RP2040 / Teensy USB-to-USB converter) over Windows CDC Serial.
//!
//! Connects automatically when `G13_BRIDGE_PORT=COMx` is set (or when a compatible RP2040/Teensy
//! bridge answers `BridgeCommand::Ping` with `BridgeCommand::Pong`).
//! In Mode 2:
//! - Hardware outputs pure physical USB HID Keyboard + Mouse + XInput Gamepad (100% anti-cheat safe & BIOS-ready)
//! - PC daemon automatically disables `SendInput`/`ViGEmBus` and streams 60 FPS LCD frames, RGB colors,
//!   and Auto-Profile layer sync over CDC!

use std::ptr;

use g13_core::bridge_proto::{BridgeCommand, BridgeFrame, BRIDGE_HEADER_LEN, BRIDGE_SYNC};
use g13_core::{InputState, LcdBuffer, MLeds, RgbColor};
use tracing::info;

use crate::{G13Transport, TransportError, TransportMode};

#[cfg(windows)]
use windows_sys::Win32::Devices::Communication::{
    SetCommState, SetCommTimeouts, COMMTIMEOUTS, DCB,
};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, OPEN_EXISTING};

pub struct HardwareBridgeTransport {
    #[cfg(windows)]
    handle: HANDLE,
    port_name: String,
    frame_buf: Vec<u8>,
    rx_ring: Vec<u8>,
    last_lcd_hash: Option<u64>,
}

// SAFETY: Serial HANDLE is owned exclusively by this struct and accessed via `&mut self`.
unsafe impl Send for HardwareBridgeTransport {}

/// Auto-detect Mode 2 RP2040/Teensy hardware bridge.
/// Checks `G13_BRIDGE_PORT` env var (e.g. `COM5`); if unset, returns `DeviceNotFound` quickly so
/// Mode 1 Native HID opens in <5ms without probing unrelated serial devices.
pub fn try_open_bridge() -> Result<HardwareBridgeTransport, TransportError> {
    #[cfg(windows)]
    {
        let port = std::env::var("G13_BRIDGE_PORT").map_err(|_| TransportError::DeviceNotFound)?;
        let port = port.trim().to_string();
        if port.is_empty() {
            return Err(TransportError::DeviceNotFound);
        }
        HardwareBridgeTransport::open_com(&port)
    }
    #[cfg(not(windows))]
    Err(TransportError::Unsupported)
}

#[cfg(windows)]
impl HardwareBridgeTransport {
    pub fn open_com(port_name: &str) -> Result<Self, TransportError> {
        let win_path = format!("\\\\.\\{port_name}\0");
        let wide: Vec<u16> = win_path.encode_utf16().collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(TransportError::DeviceNotFound);
        }

        // Configure USB CDC virtual serial (baud is ignored by native USB CDC, 921600 nominal)
        let mut dcb: DCB = unsafe { std::mem::zeroed() };
        dcb.DCBlength = std::mem::size_of::<DCB>() as u32;
        dcb.BaudRate = 921_600;
        dcb.ByteSize = 8;
        dcb.Parity = 0;
        dcb.StopBits = 0;
        unsafe { SetCommState(handle, &dcb) };

        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: 2,
            ReadTotalTimeoutMultiplier: 0,
            ReadTotalTimeoutConstant: 12,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: 100,
        };
        unsafe { SetCommTimeouts(handle, &timeouts) };

        let bridge = Self {
            handle,
            port_name: port_name.to_string(),
            frame_buf: vec![0u8; 1024],
            rx_ring: Vec::with_capacity(256),
            last_lcd_hash: None,
        };

        // Handshake Ping -> Pong to verify this COM port is actually our G13 Bridge firmware
        let mut ping = [0u8; 8];
        let n = BridgeFrame::encode(BridgeCommand::Ping, &[], &mut ping).unwrap();
        bridge.write_raw(&ping[..n])?;

        let mut resp = [0u8; 32];
        let got = bridge.read_raw(&mut resp)?;
        if let Some((BridgeCommand::Pong, _)) = BridgeFrame::decode(&resp[..got]) {
            info!("Connected Mode 2 G13 Hardware Bridge on {}", bridge.port_name);
            Ok(bridge)
        } else {
            Err(TransportError::DeviceNotFound)
        }
    }

    fn write_raw(&self, data: &[u8]) -> Result<(), TransportError> {
        let mut written: u32 = 0;
        let ok = unsafe {
            WriteFile(
                self.handle,
                data.as_ptr(),
                data.len() as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(TransportError::Io {
                code: unsafe { GetLastError() },
                msg: format!("Bridge WriteFile failed on {}", self.port_name),
            })
        } else {
            Ok(())
        }
    }

    fn read_raw(&self, buf: &mut [u8]) -> Result<usize, TransportError> {
        let mut read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(TransportError::Disconnected)
        } else {
            Ok(read as usize)
        }
    }
}

#[cfg(windows)]
impl Drop for HardwareBridgeTransport {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

impl G13Transport for HardwareBridgeTransport {
    fn mode(&self) -> TransportMode {
        TransportMode::HardwareBridge
    }

    fn read_input(&mut self, _timeout_ms: u32) -> Result<Option<InputState>, TransportError> {
        #[cfg(windows)]
        {
            let mut tmp = [0u8; 64];
            let n = self.read_raw(&mut tmp)?;
            if n > 0 {
                self.rx_ring.extend_from_slice(&tmp[..n]);
            }
            // Scan rx_ring for SYNC [0xA5, 0x5A]
            while let Some(pos) = self.rx_ring.windows(2).position(|w| w == BRIDGE_SYNC) {
                if pos > 0 {
                    self.rx_ring.drain(..pos);
                }
                if self.rx_ring.len() < BRIDGE_HEADER_LEN + 1 {
                    break;
                }
                let payload_len =
                    (self.rx_ring[3] as usize) | ((self.rx_ring[4] as usize) << 8);
                let total = BRIDGE_HEADER_LEN + payload_len + 1;
                if self.rx_ring.len() < total {
                    break;
                }
                let frame: Vec<u8> = self.rx_ring.drain(..total).collect();
                if let Some((BridgeCommand::InputReportNotify, payload)) =
                    BridgeFrame::decode(&frame)
                {
                    if let Some(state) = InputState::from_report(payload) {
                        return Ok(Some(state));
                    }
                }
            }
            if self.rx_ring.len() > 256 {
                self.rx_ring.clear();
            }
            Ok(None)
        }
        #[cfg(not(windows))]
        Ok(None)
    }

    fn write_lcd(&mut self, lcd: &LcdBuffer) -> Result<(), TransportError> {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in &lcd.pixels {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        if self.last_lcd_hash == Some(h) {
            return Ok(());
        }

        self.frame_buf.resize(1024, 0);
        if let Some(len) =
            BridgeFrame::encode(BridgeCommand::PushLcdFull, &lcd.pixels, &mut self.frame_buf)
        {
            #[cfg(windows)]
            self.write_raw(&self.frame_buf[..len])?;
            self.last_lcd_hash = Some(h);
        }
        Ok(())
    }

    fn set_rgb(&mut self, color: RgbColor) -> Result<(), TransportError> {
        let mut buf = [0u8; 9];
        let len = BridgeFrame::encode_rgb(color, &mut buf);
        #[cfg(windows)]
        self.write_raw(&buf[..len])?;
        Ok(())
    }

    fn set_mleds(&mut self, leds: MLeds) -> Result<(), TransportError> {
        let mut buf = [0u8; 7];
        let len = BridgeFrame::encode_mleds(leds, &mut buf);
        #[cfg(windows)]
        self.write_raw(&buf[..len])?;
        Ok(())
    }

    fn sync_bridge_profile(
        &mut self,
        profile_id: u8,
        layer_id: u8,
        pure_lock: bool,
    ) -> Result<(), TransportError> {
        let mut buf = [0u8; 16];
        if let Some(len) = BridgeFrame::encode(
            BridgeCommand::SetActiveProfile,
            &[profile_id, layer_id],
            &mut buf,
        ) {
            #[cfg(windows)]
            self.write_raw(&buf[..len])?;
        }
        if let Some(len) = BridgeFrame::encode(
            BridgeCommand::SetPureLock,
            &[u8::from(pure_lock)],
            &mut buf,
        ) {
            #[cfg(windows)]
            self.write_raw(&buf[..len])?;
        }
        Ok(())
    }
}
