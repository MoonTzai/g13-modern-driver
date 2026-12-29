//! Zero-overhead Windows Clipboard text preview monitor.
//! Checks `GetClipboardSequenceNumber()` (single integer compare) and only opens the clipboard
//! when content actually changes, storing the latest 3 text snippets for the G13 LCD & Web Studio.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;

#[derive(Debug, Clone, Serialize)]
pub struct ClipEntry {
    pub preview: String,
    pub char_count: usize,
    pub copied_at: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ClipboardSnapshot {
    pub items: Vec<ClipEntry>,
}

pub fn spawn_clipboard_monitor(shared: Arc<Mutex<ClipboardSnapshot>>) {
    thread::spawn(move || {
        let mut last_seq: u32 = 0;
        let mut history: VecDeque<ClipEntry> = VecDeque::with_capacity(4);
        loop {
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != last_seq {
                last_seq = seq;
                if let Some(raw) = read_clipboard_text() {
                    let char_count = raw.chars().count();
                    let cleaned: String = raw
                        .replace(['\r', '\n', '\t'], " ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !cleaned.is_empty() {
                        let preview: String = cleaned.chars().take(64).collect();
                        let same_top = history
                            .front()
                            .map(|h| h.preview == preview)
                            .unwrap_or(false);
                        if !same_top {
                            let entry = ClipEntry {
                                preview,
                                char_count,
                                copied_at: crate::calendar::LocalDateTime::now_with_offset(None)
                                    .time_ascii(),
                            };
                            history.push_front(entry);
                            while history.len() > 3 {
                                history.pop_back();
                            }
                            if let Ok(mut st) = shared.lock() {
                                st.items = history.iter().cloned().collect();
                            }
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(350));
        }
    });
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let result = if !handle.is_null() {
            let ptr_u16 = GlobalLock(handle) as *const u16;
            if !ptr_u16.is_null() {
                let mut len = 0usize;
                // Cap read at 4096 UTF-16 code units so huge clipboard pastes never stall
                while len < 4096 && *ptr_u16.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr_u16, len);
                let s = OsString::from_wide(slice).to_string_lossy().into_owned();
                GlobalUnlock(handle);
                Some(s)
            } else {
                None
            }
        } else {
            None
        };
        CloseClipboard();
        result
    }
}
