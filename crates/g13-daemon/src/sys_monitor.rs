//! Lightweight Windows CPU & RAM usage monitor (Win32 `GetSystemTimes` + `GlobalMemoryStatusEx`)
//! with a 60-sample rolling sparkline buffer for the 160x43 LCD.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SysMetrics {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub cpu_history: Vec<u8>,
}

pub fn spawn_sys_monitor(shared: Arc<Mutex<SysMetrics>>) {
    thread::spawn(move || {
        let mut prev = read_cpu_times();
        let mut history: VecDeque<u8> = VecDeque::with_capacity(64);
        loop {
            thread::sleep(Duration::from_secs(1));
            let curr = read_cpu_times();
            let cpu = compute_cpu_pct(prev, curr);
            prev = curr;

            if history.len() >= 60 {
                history.pop_front();
            }
            history.push_back(cpu);

            let (ram_pct, used_gb, total_gb) = read_memory();
            if let Ok(mut st) = shared.lock() {
                st.cpu_percent = cpu;
                st.ram_percent = ram_pct;
                st.ram_used_gb = used_gb;
                st.ram_total_gb = total_gb;
                st.cpu_history = history.iter().copied().collect();
            }
        }
    });
}

#[inline]
fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> (u64, u64, u64) {
    let mut idle = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe {
        GetSystemTimes(&mut idle, &mut kernel, &mut user);
    }
    (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user))
}

fn compute_cpu_pct(prev: (u64, u64, u64), curr: (u64, u64, u64)) -> u8 {
    let d_idle = curr.0.saturating_sub(prev.0);
    let d_kernel = curr.1.saturating_sub(prev.1);
    let d_user = curr.2.saturating_sub(prev.2);
    let total = d_kernel.saturating_add(d_user);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(d_idle);
    ((busy * 100) / total).min(100) as u8
}

fn read_memory() -> (u8, f32, f32) {
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut mem) };
    if ok == 0 {
        return (0, 0.0, 0.0);
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total = (mem.ullTotalPhys as f64 / gb) as f32;
    let used = ((mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys)) as f64 / gb) as f32;
    (mem.dwMemoryLoad.min(100) as u8, used, total)
}
