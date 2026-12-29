//! Lightweight Windows Hardware Monitor (100% Win11 HVCI & Anti-Cheat safe, zero kernel drivers):
//! - CPU % (`GetSystemTimes`) + 60s rolling sparkline history
//! - RAM % & GB (`GlobalMemoryStatusEx`)
//! - NVIDIA GPU Temperature (°C), Load (%), and Fan Speed (%) via dynamic `nvml.dll`
//! - CPU Temperature (°C) & Fan RPM via native Win32 COM WMI:
//!     1) `root\LibreHardwareMonitor` / `root\OpenHardwareMonitor` (if running -> exact CPU Package & Fan RPM)
//!     2) `root\WMI` (`MSAcpi_ThermalZoneTemperature`) built-in Windows ACPI thermal zone fallback
//!     3) `root\CIMV2` (`Win32_PerfFormattedData_Counters_ThermalZoneInformation` + `Win32_Fan`)
//! - Live Network Download / Upload throughput (KB/s) via `iphlpapi.dll` (`GetIfTable`)

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::core::{BSTR, PCWSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_AUTHN_LEVEL_DEFAULT,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows_sys::Win32::Foundation::{FILETIME, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SysMetrics {
    pub cpu_percent: u8,
    pub cpu_temp_c: Option<u8>,
    pub fan_rpm: Option<u32>,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub cpu_history: Vec<u8>,
    pub gpu_available: bool,
    pub gpu_temp_c: u8,
    pub gpu_percent: u8,
    pub gpu_fan_pct: Option<u8>,
    pub net_down_kbps: f32,
    pub net_up_kbps: f32,
    pub sensor_source: String,
}

pub fn spawn_sys_monitor(shared: Arc<Mutex<SysMetrics>>) {
    thread::spawn(move || {
        let mut prev_cpu = read_cpu_times();
        let mut prev_net = read_net_totals();
        let nvml = NvmlReader::try_load();
        let mut wmi = WmiSensorReader::new();
        let mut history: VecDeque<u8> = VecDeque::with_capacity(64);
        let mut tick: u64 = 0;
        let mut cached_cpu_temp: Option<u8> = None;
        let mut cached_fan_rpm: Option<u32> = None;
        let mut cached_src = String::new();

        loop {
            thread::sleep(Duration::from_secs(1));
            tick = tick.wrapping_add(1);

            let curr_cpu = read_cpu_times();
            let cpu = compute_cpu_pct(prev_cpu, curr_cpu);
            prev_cpu = curr_cpu;

            if history.len() >= 60 {
                history.pop_front();
            }
            history.push_back(cpu);

            let (ram_pct, used_gb, total_gb) = read_memory();

            let curr_net = read_net_totals();
            let down_kbps = curr_net.0.saturating_sub(prev_net.0) as f32 / 1024.0;
            let up_kbps = curr_net.1.saturating_sub(prev_net.1) as f32 / 1024.0;
            prev_net = curr_net;

            let (gpu_avail, gpu_temp, gpu_util, gpu_fan) = nvml
                .as_ref()
                .and_then(|n| n.sample())
                .map(|(t, u, f)| (true, t, u, f))
                .unwrap_or((false, 0, 0, None));

            // Poll WMI CPU temperature & fan RPM every 2 seconds (low overhead)
            if tick == 1 || tick % 2 == 0 {
                let (ct, rpm, src) = wmi.sample();
                cached_cpu_temp = ct;
                cached_fan_rpm = rpm;
                cached_src = src;
            }

            let source = if !cached_src.is_empty() {
                cached_src.clone()
            } else if gpu_avail {
                "NVML".to_string()
            } else {
                String::new()
            };

            if let Ok(mut st) = shared.lock() {
                st.cpu_percent = cpu;
                st.cpu_temp_c = cached_cpu_temp;
                st.fan_rpm = cached_fan_rpm;
                st.ram_percent = ram_pct;
                st.ram_used_gb = used_gb;
                st.ram_total_gb = total_gb;
                st.cpu_history = history.iter().copied().collect();
                st.gpu_available = gpu_avail;
                st.gpu_temp_c = gpu_temp;
                st.gpu_percent = gpu_util;
                st.gpu_fan_pct = gpu_fan;
                st.net_down_kbps = down_kbps;
                st.net_up_kbps = up_kbps;
                st.sensor_source = source;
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

// ---------------- Dynamic NVIDIA NVML Reader (`nvml.dll`) ----------------

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type FnNvmlInit = unsafe extern "C" fn() -> u32;
type FnNvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> u32;
type FnNvmlGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> u32;
type FnNvmlGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> u32;
type FnNvmlGetFan = unsafe extern "C" fn(*mut c_void, *mut u32) -> u32;

struct NvmlReader {
    _module: HMODULE,
    device: *mut c_void,
    get_temp: FnNvmlGetTemp,
    get_util: FnNvmlGetUtil,
    get_fan: Option<FnNvmlGetFan>,
}

impl NvmlReader {
    fn try_load() -> Option<Self> {
        unsafe {
            let mut h = LoadLibraryA(b"nvml.dll\0".as_ptr());
            if h.is_null() {
                h = LoadLibraryA(
                    b"C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll\0".as_ptr(),
                );
            }
            if h.is_null() {
                return None;
            }

            let init_f: FnNvmlInit =
                std::mem::transmute(GetProcAddress(h, b"nvmlInit_v2\0".as_ptr())?);
            let get_handle: FnNvmlGetHandle =
                std::mem::transmute(GetProcAddress(h, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr())?);
            let get_temp: FnNvmlGetTemp =
                std::mem::transmute(GetProcAddress(h, b"nvmlDeviceGetTemperature\0".as_ptr())?);
            let get_util: FnNvmlGetUtil =
                std::mem::transmute(GetProcAddress(h, b"nvmlDeviceGetUtilizationRates\0".as_ptr())?);
            let get_fan: Option<FnNvmlGetFan> = GetProcAddress(h, b"nvmlDeviceGetFanSpeed\0".as_ptr())
                .map(|p| std::mem::transmute(p));

            if init_f() != 0 {
                return None;
            }
            let mut dev: *mut c_void = std::ptr::null_mut();
            if get_handle(0, &mut dev) != 0 || dev.is_null() {
                return None;
            }
            Some(Self {
                _module: h,
                device: dev,
                get_temp,
                get_util,
                get_fan,
            })
        }
    }

    fn sample(&self) -> Option<(u8, u8, Option<u8>)> {
        unsafe {
            let mut temp = 0u32;
            let mut util = NvmlUtilization::default();
            let ok_t = (self.get_temp)(self.device, 0, &mut temp) == 0;
            let ok_u = (self.get_util)(self.device, &mut util) == 0;
            let fan = self.get_fan.and_then(|f| {
                let mut spd = 0u32;
                if f(self.device, &mut spd) == 0 && spd <= 100 {
                    Some(spd as u8)
                } else {
                    None
                }
            });
            if ok_t || ok_u {
                Some((temp.min(125) as u8, util.gpu.min(100) as u8, fan))
            } else {
                None
            }
        }
    }
}

// ---------------- Native Win32 COM WMI CPU Temp & Fan Speed Reader ----------------

struct WmiSensorReader {
    locator: Option<IWbemLocator>,
    lhm_svc: Option<(IWbemServices, &'static str)>,
    acpi_svc: Option<IWbemServices>,
    cimv2_svc: Option<IWbemServices>,
    last_lhm_probe: Option<Instant>,
}

impl WmiSensorReader {
    fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = CoInitializeSecurity(
                None,
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
                None,
            );
            let locator: Option<IWbemLocator> =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok();
            let acpi_svc = locator.as_ref().and_then(|l| connect_wmi(l, "root\\WMI"));
            let cimv2_svc = locator.as_ref().and_then(|l| connect_wmi(l, "root\\CIMV2"));
            Self {
                locator,
                lhm_svc: None,
                acpi_svc,
                cimv2_svc,
                last_lhm_probe: None,
            }
        }
    }

    fn ensure_lhm(&mut self) {
        if self.lhm_svc.is_some() {
            return;
        }
        if let Some(t) = self.last_lhm_probe {
            if t.elapsed() < Duration::from_secs(20) {
                return;
            }
        }
        self.last_lhm_probe = Some(Instant::now());
        if let Some(ref loc) = self.locator {
            if let Some(svc) = connect_wmi(loc, "root\\LibreHardwareMonitor") {
                self.lhm_svc = Some((svc, "LHM"));
            } else if let Some(svc) = connect_wmi(loc, "root\\OpenHardwareMonitor") {
                self.lhm_svc = Some((svc, "OHM"));
            }
        }
    }

    fn sample(&mut self) -> (Option<u8>, Option<u32>, String) {
        self.ensure_lhm();

        // 1. Prefer LibreHardwareMonitor / OpenHardwareMonitor (exact CPU Package & Motherboard Fan RPM)
        if let Some((ref svc, tag)) = self.lhm_svc {
            if let Some((ct, rpm)) = query_lhm_sensors(svc) {
                if ct.is_some() || rpm.is_some() {
                    return (ct, rpm, tag.to_string());
                }
            } else {
                // Service stopped/closed -> drop handle so it can reconnect later
                self.lhm_svc = None;
            }
        }

        let mut cpu_temp: Option<u8> = None;
        let mut fan_rpm: Option<u32> = None;
        let mut src = String::new();

        // 2. Windows built-in ACPI Thermal Zone (`root\WMI` -> `MSAcpi_ThermalZoneTemperature`)
        if let Some(ref svc) = self.acpi_svc {
            if let Some(t) = query_acpi_temp(svc) {
                cpu_temp = Some(t);
                src = "ACPI".into();
            }
        }

        // 3. `root\CIMV2` thermal counter & Win32_Fan fallback
        if let Some(ref svc) = self.cimv2_svc {
            if cpu_temp.is_none() {
                if let Some(t) = query_cimv2_thermal(svc) {
                    cpu_temp = Some(t);
                    src = "ACPI".into();
                }
            }
            if fan_rpm.is_none() {
                fan_rpm = query_win32_fan(svc);
            }
        }

        (cpu_temp, fan_rpm, src)
    }
}

fn connect_wmi(loc: &IWbemLocator, ns: &str) -> Option<IWbemServices> {
    unsafe {
        let svc = loc
            .ConnectServer(&BSTR::from(ns), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
            .ok()?;
        let _ = CoSetProxyBlanket(
            &svc,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(svc)
    }
}

fn wmi_get_f64(obj: &windows::Win32::System::Wmi::IWbemClassObject, prop: &[u16]) -> Option<f64> {
    unsafe {
        let mut var = VARIANT::default();
        obj.Get(PCWSTR(prop.as_ptr()), 0, &mut var, None, None).ok()?;
        f64::try_from(&var)
            .ok()
            .or_else(|| i32::try_from(&var).ok().map(f64::from))
            .or_else(|| u32::try_from(&var).ok().map(f64::from))
            .or_else(|| i64::try_from(&var).ok().map(|v| v as f64))
            .or_else(|| u64::try_from(&var).ok().map(|v| v as f64))
            .or_else(|| var.to_string().trim().parse::<f64>().ok())
    }
}

fn wmi_get_string(obj: &windows::Win32::System::Wmi::IWbemClassObject, prop: &[u16]) -> String {
    unsafe {
        let mut var = VARIANT::default();
        if obj.Get(PCWSTR(prop.as_ptr()), 0, &mut var, None, None).is_err() {
            return String::new();
        }
        var.to_string()
    }
}

fn wide_nul(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn query_lhm_sensors(svc: &IWbemServices) -> Option<(Option<u8>, Option<u32>)> {
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT Name, SensorType, Value FROM Sensor WHERE SensorType='Temperature' OR SensorType='Fan'"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;

        let p_name = wide_nul("Name");
        let p_type = wide_nul("SensorType");
        let p_val = wide_nul("Value");

        let mut best_cpu_temp: Option<(u8, u8)> = None; // (priority, temp)
        let mut best_fan: Option<(u8, u32)> = None; // (priority, rpm)

        loop {
            let mut objs = [None];
            let mut returned = 0u32;
            let hr = enum_obj.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if returned == 0 || hr.is_err() {
                break;
            }
            if let Some(ref obj) = objs[0] {
                let stype = wmi_get_string(obj, &p_type);
                let name = wmi_get_string(obj, &p_name);
                let nl = name.to_ascii_lowercase();
                if let Some(val) = wmi_get_f64(obj, &p_val) {
                    if stype.eq_ignore_ascii_case("Temperature") && (15.0..=115.0).contains(&val) {
                        let prio = if nl.contains("cpu package") || nl.contains("tctl") || nl.contains("tdie") {
                            4
                        } else if nl.contains("core max") || nl.contains("core average") {
                            3
                        } else if nl.contains("cpu") && !nl.contains("gpu") {
                            2
                        } else {
                            0
                        };
                        if prio > 0 && best_cpu_temp.map(|(p, _)| prio > p).unwrap_or(true) {
                            best_cpu_temp = Some((prio, val.round() as u8));
                        }
                    } else if stype.eq_ignore_ascii_case("Fan") && (100.0..=15000.0).contains(&val) {
                        let prio = if nl.contains("cpu") {
                            3
                        } else if nl.contains("fan #1") || nl.contains("system") || nl.contains("pump") {
                            2
                        } else if !nl.contains("gpu") {
                            1
                        } else {
                            0
                        };
                        if prio > 0 && best_fan.map(|(p, r)| prio > p || (prio == p && val as u32 > r)).unwrap_or(true) {
                            best_fan = Some((prio, val.round() as u32));
                        }
                    }
                }
            }
        }
        Some((best_cpu_temp.map(|x| x.1), best_fan.map(|x| x.1)))
    }
}

fn query_acpi_temp(svc: &IWbemServices) -> Option<u8> {
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let p_temp = wide_nul("CurrentTemperature");
        let mut best: Option<u8> = None;
        loop {
            let mut objs = [None];
            let mut returned = 0u32;
            let hr = enum_obj.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if returned == 0 || hr.is_err() {
                break;
            }
            if let Some(ref obj) = objs[0] {
                if let Some(raw) = wmi_get_f64(obj, &p_temp) {
                    let c = (raw / 10.0) - 273.15;
                    if (15.0..=115.0).contains(&c) {
                        let ci = c.round() as u8;
                        best = Some(best.map(|b| b.max(ci)).unwrap_or(ci));
                    }
                }
            }
        }
        best
    }
}

fn query_cimv2_thermal(svc: &IWbemServices) -> Option<u8> {
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT Temperature FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let p_temp = wide_nul("Temperature");
        let mut best: Option<u8> = None;
        loop {
            let mut objs = [None];
            let mut returned = 0u32;
            let hr = enum_obj.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if returned == 0 || hr.is_err() {
                break;
            }
            if let Some(ref obj) = objs[0] {
                if let Some(raw) = wmi_get_f64(obj, &p_temp) {
                    let c = raw - 273.15;
                    if (15.0..=115.0).contains(&c) {
                        let ci = c.round() as u8;
                        best = Some(best.map(|b| b.max(ci)).unwrap_or(ci));
                    }
                }
            }
        }
        best
    }
}

fn query_win32_fan(svc: &IWbemServices) -> Option<u32> {
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT DesiredSpeed FROM Win32_Fan"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let p_spd = wide_nul("DesiredSpeed");
        loop {
            let mut objs = [None];
            let mut returned = 0u32;
            let hr = enum_obj.Next(WBEM_INFINITE, &mut objs, &mut returned);
            if returned == 0 || hr.is_err() {
                break;
            }
            if let Some(ref obj) = objs[0] {
                if let Some(v) = wmi_get_f64(obj, &p_spd) {
                    if (100.0..=15000.0).contains(&v) {
                        return Some(v.round() as u32);
                    }
                }
            }
        }
        None
    }
}

// ---------------- Live Network Throughput via `iphlpapi.dll` (`GetIfTable`) ----------------

#[repr(C)]
struct MibIfRow {
    wsz_name: [u16; 256],
    dw_index: u32,
    dw_type: u32,
    dw_mtu: u32,
    dw_speed: u32,
    dw_phys_addr_len: u32,
    b_phys_addr: [u8; 8],
    dw_admin_status: u32,
    dw_oper_status: u32,
    dw_last_change: u32,
    dw_in_octets: u32,
    dw_in_ucast_pkts: u32,
    dw_in_nucast_pkts: u32,
    dw_in_discards: u32,
    dw_in_errors: u32,
    dw_in_unknown_protos: u32,
    dw_out_octets: u32,
    dw_out_ucast_pkts: u32,
    dw_out_nucast_pkts: u32,
    dw_out_discards: u32,
    dw_out_errors: u32,
    dw_out_qlen: u32,
    dw_descr_len: u32,
    b_descr: [u8; 256],
}

#[link(name = "iphlpapi")]
extern "system" {
    fn GetIfTable(p_if_table: *mut u8, pdw_size: *mut u32, b_order: i32) -> u32;
}

/// Returns total `(in_bytes, out_bytes)` across all non-loopback active network adapters.
fn read_net_totals() -> (u64, u64) {
    let mut size: u32 = 0;
    unsafe {
        GetIfTable(std::ptr::null_mut(), &mut size, 0);
    }
    if size < 4 || size > 4 * 1024 * 1024 {
        return (0, 0);
    }
    let mut buf = vec![0u8; size as usize];
    let rc = unsafe { GetIfTable(buf.as_mut_ptr(), &mut size, 0) };
    if rc != 0 {
        return (0, 0);
    }
    let num_entries = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let row_size = std::mem::size_of::<MibIfRow>();
    let mut total_in = 0u64;
    let mut total_out = 0u64;
    for i in 0..num_entries {
        let off = 4 + i * row_size;
        if off + row_size > buf.len() {
            break;
        }
        let row = unsafe { &*(buf.as_ptr().add(off) as *const MibIfRow) };
        // Exclude software loopback (type 24) and disconnected interfaces
        if row.dw_type != 24 && row.dw_oper_status >= 4 {
            total_in += row.dw_in_octets as u64;
            total_out += row.dw_out_octets as u64;
        }
    }
    (total_in, total_out)
}
