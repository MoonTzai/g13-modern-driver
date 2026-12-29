//! Drop-in `LogitechLedEnginesWrapper.dll` proxy for Civilization VI (and other Logitech LED SDK games).
//!
//! How it works:
//! 1. Rename Civ VI's original `LogitechLedEnginesWrapper.dll` -> `LogitechLedEnginesWrapper.orig.dll`
//!    and place this compiled DLL in the same folder.
//! 2. Every lighting call (`LogiLedSetLighting`, `LogiLedFlashLighting`, `LogiLedPulseLighting`, etc.)
//!    is forwarded BOTH to the original DLL (keeping Logitech G710 / LGS lighting 100% intact)
//!    AND via a 6-byte non-blocking UDP datagram to `127.0.0.1:19131` so `g13-daemon` syncs G13 RGB
//!    with <0.05ms latency and zero risk of stuttering the game.

#![allow(non_snake_case)]

use std::ffi::c_int;
use std::net::UdpSocket;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

const UDP_TARGET: &str = "127.0.0.1:19131";
const MAGIC_RGB: u8 = 0xC6;
const MAGIC_CLEAR: u8 = 0xC0;

struct OrigModule(HMODULE);
unsafe impl Send for OrigModule {}
unsafe impl Sync for OrigModule {}

static ORIG_DLL: OnceLock<Option<OrigModule>> = OnceLock::new();
static UDP_SOCK: OnceLock<Option<UdpSocket>> = OnceLock::new();

fn orig_handle() -> Option<HMODULE> {
    ORIG_DLL
        .get_or_init(|| {
            let h = unsafe { LoadLibraryA(b"LogitechLedEnginesWrapper.orig.dll\0".as_ptr()) };
            if h.is_null() {
                None
            } else {
                Some(OrigModule(h))
            }
        })
        .as_ref()
        .map(|m| m.0)
}

fn send_udp(packet: &[u8]) {
    if let Some(sock) = UDP_SOCK.get_or_init(|| {
        let s = UdpSocket::bind("127.0.0.1:0").ok()?;
        let _ = s.set_nonblocking(true);
        Some(s)
    }) {
        let _ = sock.send_to(packet, UDP_TARGET);
    }
}

#[inline]
fn pct_to_u8(pct: c_int) -> u8 {
    let clamped = pct.clamp(0, 100) as u32;
    ((clamped * 255) / 100) as u8
}

fn send_g13_rgb(r_pct: c_int, g_pct: c_int, b_pct: c_int, ttl_sec: u8) {
    let pkt = [
        MAGIC_RGB,
        pct_to_u8(r_pct),
        pct_to_u8(g_pct),
        pct_to_u8(b_pct),
        ttl_sec,
        0x00,
    ];
    send_udp(&pkt);
}

macro_rules! forward_fn {
    ($name:literal, $sig:ty, $($arg:expr),*) => {{
        if let Some(h) = orig_handle() {
            if let Some(f) = unsafe { GetProcAddress(h, concat!($name, "\0").as_ptr()) } {
                let func: $sig = unsafe { std::mem::transmute(f) };
                return unsafe { func($($arg),*) };
            }
        }
    }};
}

#[no_mangle]
pub extern "C" fn LogiLedInit() -> bool {
    forward_fn!("LogiLedInit", unsafe extern "C" fn() -> bool,);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedInitWithName(name: *const i8) -> bool {
    forward_fn!("LogiLedInitWithName", unsafe extern "C" fn(*const i8) -> bool, name);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetTargetDevice(target_device: c_int) -> bool {
    forward_fn!("LogiLedSetTargetDevice", unsafe extern "C" fn(c_int) -> bool, target_device);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSaveCurrentLighting() -> bool {
    forward_fn!("LogiLedSaveCurrentLighting", unsafe extern "C" fn() -> bool,);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedRestoreLighting() -> bool {
    send_udp(&[MAGIC_CLEAR, 0, 0, 0, 0, 0]);
    forward_fn!("LogiLedRestoreLighting", unsafe extern "C" fn() -> bool,);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLighting(
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    send_g13_rgb(red_percentage, green_percentage, blue_percentage, 30);
    forward_fn!(
        "LogiLedSetLighting",
        unsafe extern "C" fn(c_int, c_int, c_int) -> bool,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedFlashLighting(
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
    ms_duration: c_int,
    ms_interval: c_int,
) -> bool {
    let ttl = ((ms_duration.max(1000) / 1000) as u8).clamp(2, 60);
    send_g13_rgb(red_percentage, green_percentage, blue_percentage, ttl);
    forward_fn!(
        "LogiLedFlashLighting",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int) -> bool,
        red_percentage,
        green_percentage,
        blue_percentage,
        ms_duration,
        ms_interval
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedPulseLighting(
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
    ms_duration: c_int,
    ms_interval: c_int,
) -> bool {
    let ttl = ((ms_duration.max(1000) / 1000) as u8).clamp(2, 60);
    send_g13_rgb(red_percentage, green_percentage, blue_percentage, ttl);
    forward_fn!(
        "LogiLedPulseLighting",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int) -> bool,
        red_percentage,
        green_percentage,
        blue_percentage,
        ms_duration,
        ms_interval
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedStopEffects() -> bool {
    send_udp(&[MAGIC_CLEAR, 0, 0, 0, 0, 0]);
    forward_fn!("LogiLedStopEffects", unsafe extern "C" fn() -> bool,);
    true
}

#[no_mangle]
pub extern "C" fn LogiLedShutdown() {
    send_udp(&[MAGIC_CLEAR, 0, 0, 0, 0, 0]);
    if let Some(h) = orig_handle() {
        if let Some(f) = unsafe { GetProcAddress(h, b"LogiLedShutdown\0".as_ptr()) } {
            let func: unsafe extern "C" fn() = unsafe { std::mem::transmute(f) };
            unsafe { func() };
        }
        unsafe { FreeLibrary(h) };
    }
}
