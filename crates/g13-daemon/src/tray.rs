//! Native Windows System Tray icon, right-click menu, HKCU Run auto-start manager,
//! and `WM_POWERBROADCAST` sleep/wake detector (fixes LGS wake-up LCD freeze forever).

use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use tracing::{info, warn};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleBitmap, DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, PostQuitMessage,
    RegisterClassW, SetForegroundWindow, TrackPopupMenu, TranslateMessage, HICON, ICONINFO,
    IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, SW_HIDE, SW_SHOWNORMAL, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK, WM_POWERBROADCAST,
    WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const ID_OPEN_UI: usize = 1001;
const ID_TOGGLE_AUTOSTART: usize = 1002;
const ID_RELOAD_CFG: usize = 1003;
const ID_ELEVATE_ADMIN: usize = 1005;
const ID_EXIT: usize = 1004;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0";
const RUN_VALUE: &str = "G13ModernDaemon\0";

pub struct TraySignals {
    pub should_exit: AtomicBool,
    pub reload_requested: AtomicBool,
    pub power_resumed: AtomicBool,
    pub http_port: u16,
}

impl TraySignals {
    pub fn new(http_port: u16) -> Self {
        Self {
            should_exit: AtomicBool::new(false),
            reload_requested: AtomicBool::new(false),
            power_resumed: AtomicBool::new(false),
            http_port,
        }
    }
}

static mut GLOBAL_SIGNALS: *const TraySignals = ptr::null();

pub fn spawn_tray_thread(signals: Arc<TraySignals>) {
    thread::spawn(move || {
        // Keep Arc alive for the lifetime of the tray thread
        let raw = Arc::as_ptr(&signals);
        unsafe {
            GLOBAL_SIGNALS = raw;
            run_tray_loop();
            GLOBAL_SIGNALS = ptr::null();
        }
        drop(signals);
    });
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

const TASK_NAME: &str = "G13ModernDaemon";

fn is_schtask_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn is_autostart_enabled() -> bool {
    if is_schtask_enabled() {
        return true;
    }
    let subkey = to_wide(RUN_SUBKEY);
    let val = to_wide(RUN_VALUE);
    unsafe {
        let mut hkey: HKEY = ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let res = RegQueryValueExW(
            hkey,
            val.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        RegCloseKey(hkey);
        res == 0
    }
}

pub fn set_autostart(enable: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    // Clean up any existing Scheduled Task first
    let _ = std::process::Command::new("schtasks")
        .args(["/Delete", "/TN", TASK_NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    // When running as Administrator and enabling auto-start, create a HIGHEST-privilege
    // Windows Scheduled Task so rebooting auto-starts silently WITH Admin privileges (zero UAC popup!)
    if enable && is_running_as_admin() {
        let exe = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        let tr = format!("\"{exe}\"");
        let out = std::process::Command::new("schtasks")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            // Remove legacy non-admin HKCU Run entry so it doesn't launch twice
            let _ = set_hkcu_run(false);
            info!("Registered Admin Scheduled Task auto-start ({TASK_NAME}, RL=HIGHEST)");
            return Ok(());
        }
    }

    set_hkcu_run(enable)
}

fn set_hkcu_run(enable: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let val = to_wide(RUN_VALUE);
    unsafe {
        let mut hkey: HKEY = ptr::null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey);
        if rc != 0 {
            return Err(format!("RegOpenKeyExW failed: {rc}"));
        }
        let res = if enable {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_string();
            let cmd = format!("\"{exe}\" --tray\0");
            let wide = to_wide(&cmd);
            RegSetValueExW(
                hkey,
                val.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                (wide.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(hkey, val.as_ptr())
        };
        RegCloseKey(hkey);
        if res == 0 || (!enable && res == 2) {
            info!("Windows HKCU Run auto-start set to: {}", enable);
            Ok(())
        } else {
            Err(format!("Registry update failed: {res}"))
        }
    }
}

/// Check whether the current process is running with Administrator privileges (needed to send
/// keyboard input into elevated games like Sky: Children of the Light under Windows UIPI).
pub fn is_running_as_admin() -> bool {
    // Fast, dependency-free elevation check: try opening HKLM\SAM or check `IsUserAnAdmin` via shell32.
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

/// Relaunch `g13-daemon.exe` with Administrator UAC prompt (`runas`) so `SendInput` works inside elevated games.
pub fn relaunch_as_admin() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string(),
        Err(_) => return false,
    };
    let dir = std::env::current_dir()
        .map(|p| {
            p.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_string()
        })
        .unwrap_or_default();

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_coinit: u32) -> i32;
    }
    // Initialize STA COM for ShellExecuteW ("runas") on worker threads
    unsafe {
        CoInitializeEx(ptr::null_mut(), 0x2 | 0x4);
    }

    let verb = to_wide("runas\0");
    let file = to_wide(&format!("{exe}\0"));
    let cwd = to_wide(&format!("{dir}\0"));
    let h = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            cwd.as_ptr(),
            SW_HIDE,
        )
    };
    info!("relaunch_as_admin ShellExecuteW(runas) -> handle={:?}", h);
    (h as usize) > 32
}

pub fn open_web_ui(port: u16) {
    let url = to_wide(&format!("http://127.0.0.1:{port}/\0"));
    let verb = to_wide("open\0");
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn create_g13_cyan_icon() -> HICON {
    // Crisp 16x16 glowing cyan "G13" badge icon so it's immediately recognizable in Win11 taskbar tray
    let mut pixels = [0u32; 16 * 16];
    let bg: u32 = 0xFF0A1E2E;     // dark navy (ARGB)
    let border: u32 = 0xFF00C8FF; // Logitech G13 cyan
    let dot: u32 = 0xFF5CE1FF;    // bright key dots

    for y in 0..16 {
        for x in 0..16 {
            let is_border = x == 0 || x == 15 || y == 0 || y == 15 || x == 1 || x == 14 || y == 1 || y == 14;
            let is_lcd = (3..=12).contains(&x) && (3..=6).contains(&y);
            let is_key = (y == 9 || y == 12) && matches!(x, 3 | 6 | 9 | 12);
            pixels[y * 16 + x] = if is_border || is_lcd {
                border
            } else if is_key {
                dot
            } else {
                bg
            };
        }
    }

    let hbm_color = CreateBitmap(16, 16, 1, 32, pixels.as_ptr() as *const core::ffi::c_void);
    let hdc = GetDC(ptr::null_mut());
    let hbm_mask = CreateCompatibleBitmap(hdc, 16, 16);
    ReleaseDC(ptr::null_mut(), hdc);

    let ii = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&ii);
    if !hbm_color.is_null() {
        DeleteObject(hbm_color);
    }
    if !hbm_mask.is_null() {
        DeleteObject(hbm_mask);
    }
    if hicon.is_null() {
        LoadIconW(ptr::null_mut(), IDI_APPLICATION)
    } else {
        hicon
    }
}

unsafe fn run_tray_loop() {
    let hinst = GetModuleHandleW(ptr::null());
    let class_name = to_wide("G13ModernTrayClass\0");
    let custom_icon = create_g13_cyan_icon();

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(tray_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: custom_icon,
        hCursor: ptr::null_mut(),
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    RegisterClassW(&wc);

    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        class_name.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        ptr::null_mut(),
        ptr::null_mut(),
        hinst,
        ptr::null(),
    );
    if hwnd.is_null() {
        warn!("Failed to create tray message window");
        return;
    }

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = custom_icon;
    let tip = to_wide("Logitech G13 Modern Driver (双击打开控制台)\0");
    let copy_len = tip.len().min(nid.szTip.len());
    nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);

    let added = Shell_NotifyIconW(NIM_ADD, &nid);
    info!("System tray icon initialized (Shell_NotifyIconW={})", added);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    Shell_NotifyIconW(NIM_DELETE, &nid);
    DestroyIcon(custom_icon);
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            if wparam == PBT_APMRESUMEAUTOMATIC as usize || wparam == PBT_APMRESUMESUSPEND as usize {
                if !GLOBAL_SIGNALS.is_null() {
                    (*GLOBAL_SIGNALS).power_resumed.store(true, Ordering::SeqCst);
                }
            }
            1
        }
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK {
                if !GLOBAL_SIGNALS.is_null() {
                    open_web_ui((*GLOBAL_SIGNALS).http_port);
                }
            } else if ev == WM_RBUTTONUP {
                show_context_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            if !GLOBAL_SIGNALS.is_null() {
                let sig = &*GLOBAL_SIGNALS;
                match id {
                    ID_OPEN_UI => open_web_ui(sig.http_port),
                    ID_TOGGLE_AUTOSTART => {
                        let next = !is_autostart_enabled();
                        if let Err(e) = set_autostart(next) {
                            warn!("Toggle autostart error: {e}");
                        }
                    }
                    ID_RELOAD_CFG => sig.reload_requested.store(true, Ordering::SeqCst),
                    ID_ELEVATE_ADMIN => {
                        if relaunch_as_admin() {
                            sig.should_exit.store(true, Ordering::SeqCst);
                            PostQuitMessage(0);
                        }
                    }
                    ID_EXIT => {
                        sig.should_exit.store(true, Ordering::SeqCst);
                        PostQuitMessage(0);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let open_lbl = to_wide("打开 G13 Studio 控制面板\0");
    let admin_lbl = to_wide("以管理员身份重启 (解锁光遇/网游按键)\0");
    let auto_lbl = to_wide("开机自动启动\0");
    let reload_lbl = to_wide("重新加载 config.toml\0");
    let exit_lbl = to_wide("退出 G13 驱动\0");

    AppendMenuW(menu, MF_STRING, ID_OPEN_UI, open_lbl.as_ptr());
    if !is_running_as_admin() {
        AppendMenuW(menu, MF_STRING, ID_ELEVATE_ADMIN, admin_lbl.as_ptr());
    }
    let auto_flags = MF_STRING | if is_autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(menu, auto_flags, ID_TOGGLE_AUTOSTART, auto_lbl.as_ptr());
    AppendMenuW(menu, MF_STRING, ID_RELOAD_CFG, reload_lbl.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, ID_EXIT, exit_lbl.as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, ptr::null());
    DestroyMenu(menu);
}
