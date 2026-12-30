//! Zero-latency `LogitechLed.dll` transparent dual-forward proxy for Civilization VI
//! and all Logitech LED SDK games.
//!
//! Architecture (100% open-source, zero proprietary binaries bundled):
//! - Loaded via `HKLM\SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary`
//!   (or drop-in replacement with `LogitechLed.orig.dll` backup).
//! - Forwards EVERY `LogiLed*` call verbatim to the original Logitech Gaming Software DLL
//!   (`LogitechLed.orig.dll` or `C:\Program Files\Logitech Gaming Software\SDK\LED\x64\LogitechLed.dll`)
//!   so all other Logitech RGB mice/keyboards/headsets keep 100% native effects.
//! - Simultaneously mirrors lighting color via a 6-byte non-blocking UDP datagram to
//!   `127.0.0.1:19131` (<0.05ms latency, zero game stutter) so `g13-daemon` syncs G13 RGB live.

#![allow(non_snake_case)]

use std::ffi::c_int;
use std::net::UdpSocket;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleExA, GetProcAddress, LoadLibraryA, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};

const UDP_TARGET: &str = "127.0.0.1:19131";
const MAGIC_RGB: u8 = 0xC6;
const MAGIC_CLEAR: u8 = 0xC0;

struct OrigModule(HMODULE);
unsafe impl Send for OrigModule {}
unsafe impl Sync for OrigModule {}

static ORIG_DLL: OnceLock<Option<OrigModule>> = OnceLock::new();
static UDP_SOCK: OnceLock<Option<UdpSocket>> = OnceLock::new();

fn own_module_handle() -> HMODULE {
    let mut self_mod: HMODULE = std::ptr::null_mut();
    unsafe {
        GetModuleHandleExA(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            own_module_handle as *const u8,
            &mut self_mod,
        );
    }
    self_mod
}

fn try_load_other(path_nul: &[u8], self_mod: HMODULE) -> Option<HMODULE> {
    let h = unsafe { LoadLibraryA(path_nul.as_ptr()) };
    if h.is_null() {
        return None;
    }
    if h == self_mod {
        // Guard against infinite recursion if proxy was placed at the same path
        unsafe { FreeLibrary(h) };
        return None;
    }
    Some(h)
}

fn orig_handle() -> Option<HMODULE> {
    ORIG_DLL
        .get_or_init(|| {
            let self_mod = own_module_handle();
            // 1. Prefer explicit backup name `LogitechLed.orig.dll` (or legacy wrapper orig)
            // 2. Otherwise load untouched official LGS SDK DLL directly (zero file modification!)
            let candidates: [&[u8]; 3] = [
                b"LogitechLed.orig.dll\0",
                b"C:\\Program Files\\Logitech Gaming Software\\SDK\\LED\\x64\\LogitechLed.dll\0",
                b"LogitechLedEnginesWrapper.orig.dll\0",
            ];
            for path in candidates {
                if let Some(h) = try_load_other(path, self_mod) {
                    return Some(OrigModule(h));
                }
            }
            None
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
    forward_fn!(
        "LogiLedInitWithName",
        unsafe extern "C" fn(*const i8) -> bool,
        name
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedGetSdkVersion(
    major: *mut c_int,
    minor: *mut c_int,
    build: *mut c_int,
) -> bool {
    forward_fn!(
        "LogiLedGetSdkVersion",
        unsafe extern "C" fn(*mut c_int, *mut c_int, *mut c_int) -> bool,
        major,
        minor,
        build
    );
    unsafe {
        if !major.is_null() {
            *major = 9;
        }
        if !minor.is_null() {
            *minor = 0;
        }
        if !build.is_null() {
            *build = 0;
        }
    }
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetTargetDevice(target_device: c_int) -> bool {
    forward_fn!(
        "LogiLedSetTargetDevice",
        unsafe extern "C" fn(c_int) -> bool,
        target_device
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSaveCurrentLighting() -> bool {
    forward_fn!(
        "LogiLedSaveCurrentLighting",
        unsafe extern "C" fn() -> bool,
    );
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
pub extern "C" fn LogiLedSetLightingForTargetZone(
    device_type: c_int,
    zone: c_int,
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    send_g13_rgb(red_percentage, green_percentage, blue_percentage, 30);
    forward_fn!(
        "LogiLedSetLightingForTargetZone",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int) -> bool,
        device_type,
        zone,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLightingFromBitmap(bitmap: *const u8) -> bool {
    forward_fn!(
        "LogiLedSetLightingFromBitmap",
        unsafe extern "C" fn(*const u8) -> bool,
        bitmap
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLightingForKeyWithScanCode(
    key_code: c_int,
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    forward_fn!(
        "LogiLedSetLightingForKeyWithScanCode",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> bool,
        key_code,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLightingForKeyWithHidCode(
    key_code: c_int,
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    forward_fn!(
        "LogiLedSetLightingForKeyWithHidCode",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> bool,
        key_code,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLightingForKeyWithKeyName(
    key_name: c_int,
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    forward_fn!(
        "LogiLedSetLightingForKeyWithKeyName",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> bool,
        key_name,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedSetLightingForKeyWithQuartzCode(
    key_code: c_int,
    red_percentage: c_int,
    green_percentage: c_int,
    blue_percentage: c_int,
) -> bool {
    forward_fn!(
        "LogiLedSetLightingForKeyWithQuartzCode",
        unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> bool,
        key_code,
        red_percentage,
        green_percentage,
        blue_percentage
    );
    true
}

#[no_mangle]
pub extern "C" fn LogiLedExcludeKeysFromBitmap(key_list: *const c_int, list_count: c_int) -> bool {
    forward_fn!(
        "LogiLedExcludeKeysFromBitmap",
        unsafe extern "C" fn(*const c_int, c_int) -> bool,
        key_list,
        list_count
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
