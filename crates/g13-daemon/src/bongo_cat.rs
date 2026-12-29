//! Global Keystroke Counter & Bongo Cat Animation Engine using Windows Raw Input (`RIDEV_INPUTSINK`).
//!
//! Privacy & Anti-Cheat Safe:
//! - Uses passive Win32 Raw Input (no `WH_KEYBOARD_LL` global hook -> zero input lag & anti-cheat friendly).
//! - NEVER records which keys were pressed — ONLY counts keydown edges for today's total & live KPM!
//! - Also counts G13 keypad presses directly via `record_stroke()`.

use std::collections::VecDeque;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, WM_INPUT, WM_KEYDOWN, WM_SYSKEYDOWN, WNDCLASSW,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BongoPaw {
    Idle,
    Left,
    Right,
}

#[derive(Debug, Clone, Serialize)]
pub struct BongoSnapshot {
    pub today_count: u64,
    pub kpm: u32,
    pub paw: BongoPaw,
}

impl Default for BongoSnapshot {
    fn default() -> Self {
        Self {
            today_count: 0,
            kpm: 0,
            paw: BongoPaw::Idle,
        }
    }
}

struct BongoInner {
    today_count: u64,
    day_key: (i32, u32, u32),
    recent: VecDeque<Instant>,
    last_stroke: Option<Instant>,
    last_paw_left: bool,
}

pub struct BongoTracker {
    inner: Mutex<BongoInner>,
}

impl BongoTracker {
    pub fn new() -> Self {
        let dt = crate::calendar::LocalDateTime::now_with_offset(None);
        Self {
            inner: Mutex::new(BongoInner {
                today_count: 0,
                day_key: (dt.year, dt.month, dt.day),
                recent: VecDeque::with_capacity(128),
                last_stroke: None,
                last_paw_left: false,
            }),
        }
    }

    pub fn record_stroke(&self) {
        let now = Instant::now();
        if let Ok(mut g) = self.inner.lock() {
            let dt = crate::calendar::LocalDateTime::now_with_offset(None);
            let today = (dt.year, dt.month, dt.day);
            if g.day_key != today {
                g.day_key = today;
                g.today_count = 0;
            }
            g.today_count = g.today_count.saturating_add(1);
            g.last_paw_left = !g.last_paw_left;
            g.last_stroke = Some(now);
            g.recent.push_back(now);
            while let Some(&front) = g.recent.front() {
                if now.duration_since(front) > Duration::from_secs(10) {
                    g.recent.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn snapshot(&self) -> BongoSnapshot {
        let now = Instant::now();
        let mut g = self.inner.lock().unwrap();
        while let Some(&front) = g.recent.front() {
            if now.duration_since(front) > Duration::from_secs(10) {
                g.recent.pop_front();
            } else {
                break;
            }
        }
        // Rolling 10-second window extrapolated to keys-per-minute (KPM)
        let kpm = (g.recent.len() as u32) * 6;
        let paw = match g.last_stroke {
            Some(t) if now.duration_since(t) < Duration::from_millis(220) => {
                if g.last_paw_left {
                    BongoPaw::Left
                } else {
                    BongoPaw::Right
                }
            }
            _ => BongoPaw::Idle,
        };
        BongoSnapshot {
            today_count: g.today_count,
            kpm,
            paw,
        }
    }
}

static mut GLOBAL_BONGO: *const BongoTracker = ptr::null();

pub fn spawn_bongo_raw_input(tracker: Arc<BongoTracker>) {
    thread::spawn(move || {
        let raw = Arc::as_ptr(&tracker);
        unsafe {
            GLOBAL_BONGO = raw;
            run_raw_input_loop();
            GLOBAL_BONGO = ptr::null();
        }
        drop(tracker);
    });
}

unsafe fn run_raw_input_loop() {
    let hinst = GetModuleHandleW(ptr::null());
    let cls: Vec<u16> = "G13BongoRawInputCls\0".encode_utf16().collect();
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(raw_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: ptr::null_mut(),
        hCursor: ptr::null_mut(),
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: cls.as_ptr(),
    };
    RegisterClassW(&wc);

    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        cls.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        ptr::null_mut(),
        hinst,
        ptr::null(),
    );
    if hwnd.is_null() {
        return;
    }

    // Register passive background keyboard sink (UsagePage 0x01 Generic Desktop, Usage 0x06 Keyboard)
    let rid = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x06,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    RegisterRawInputDevices(&rid, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe extern "system" fn raw_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT && !GLOBAL_BONGO.is_null() {
        let mut size: u32 = 0;
        let hdr_sz = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        GetRawInputData(lparam as HRAWINPUT, RID_INPUT, ptr::null_mut(), &mut size, hdr_sz);
        if size > 0 && size <= 256 {
            let mut buf = [0u8; 256];
            if GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                buf.as_mut_ptr() as *mut _,
                &mut size,
                hdr_sz,
            ) == size
            {
                let raw = &*(buf.as_ptr() as *const RAWINPUT);
                if raw.header.dwType == RIM_TYPEKEYBOARD {
                    let kb_msg = raw.data.keyboard.Message;
                    if kb_msg == WM_KEYDOWN || kb_msg == WM_SYSKEYDOWN {
                        (*GLOBAL_BONGO).record_stroke();
                    }
                }
            }
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
