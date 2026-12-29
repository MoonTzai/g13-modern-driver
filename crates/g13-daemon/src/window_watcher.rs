//! Foreground window detector for millisecond Auto-Profile switching
//! (Adobe Photoshop/Premiere/AE, Civ VI, Overwatch 2, Sky: CotL, IDEs).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId,
};

pub fn foreground_process_name() -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    let hproc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if hproc.is_null() {
        return None;
    }

    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(hproc) };
    if ok == 0 || len == 0 {
        return None;
    }

    let full = OsString::from_wide(&buf[..len as usize])
        .to_string_lossy()
        .into_owned();
    Path::new(&full)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
}
