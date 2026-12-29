//! Native Windows WinUSB (`winusb.dll`) backend for Logitech G13 (VID 0x046D, PID 0xC21C).
//!
//! Why WinUSB?
//! When Logitech Gaming Software (LGS, e.g. 9.02.65 for G710) is running simultaneously,
//! LGS fights over the native HID interface of G13. Binding ONLY `046D:C21C` to Microsoft's
//! built-in WinUSB driver (via Zadig) completely hides G13 from LGS — zero interference with
//! LCD, RGB, or keys — while leaving Logitech G710 (`046D:C24D`) 100% intact for LGS!
//!
//! Zero external DLL dependencies: links directly to system `winusb.dll` and `setupapi.dll`.

use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::ptr;

use g13_core::lcd::LCD_REPORT_LEN;
use g13_core::{G13_INPUT_LEN, G13_PID, G13_VID, InputState, LcdBuffer, MLeds, RgbColor};
use tracing::{debug, info};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_ALLCLASSES, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE,
    ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::OVERLAPPED;
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use crate::{G13Transport, TransportError, TransportMode};

type WinUsbHandle = *mut c_void;

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct WinUsbSetupPacket {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UsbInterfaceDescriptor {
    b_length: u8,
    b_descriptor_type: u8,
    b_interface_number: u8,
    b_alternate_setting: u8,
    b_num_endpoints: u8,
    b_interface_class: u8,
    b_interface_sub_class: u8,
    b_interface_protocol: u8,
    i_interface: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WinUsbPipeInformation {
    pipe_type: u32,
    pipe_id: u8,
    maximum_packet_size: u16,
    interval: u8,
}

#[link(name = "winusb")]
extern "system" {
    fn WinUsb_Initialize(device_handle: HANDLE, interface_handle: *mut WinUsbHandle) -> i32;
    fn WinUsb_Free(interface_handle: WinUsbHandle) -> i32;
    fn WinUsb_GetDescriptor(
        interface_handle: WinUsbHandle,
        descriptor_type: u8,
        index: u8,
        language_id: u16,
        buffer: *mut u8,
        buffer_length: u32,
        length_transferred: *mut u32,
    ) -> i32;
    fn WinUsb_QueryInterfaceSettings(
        interface_handle: WinUsbHandle,
        alt_setting_number: u8,
        usb_alt_interface_descriptor: *mut UsbInterfaceDescriptor,
    ) -> i32;
    fn WinUsb_QueryPipe(
        interface_handle: WinUsbHandle,
        alt_setting_number: u8,
        pipe_index: u8,
        pipe_information: *mut WinUsbPipeInformation,
    ) -> i32;
    fn WinUsb_ReadPipe(
        interface_handle: WinUsbHandle,
        pipe_id: u8,
        buffer: *mut u8,
        buffer_length: u32,
        length_transferred: *mut u32,
        overlapped: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_WritePipe(
        interface_handle: WinUsbHandle,
        pipe_id: u8,
        buffer: *const u8,
        buffer_length: u32,
        length_transferred: *mut u32,
        overlapped: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_ControlTransfer(
        interface_handle: WinUsbHandle,
        setup_packet: WinUsbSetupPacket,
        buffer: *mut u8,
        buffer_length: u32,
        length_transferred: *mut u32,
        overlapped: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_AbortPipe(interface_handle: WinUsbHandle, pipe_id: u8) -> i32;
    fn WinUsb_GetOverlappedResult(
        interface_handle: WinUsbHandle,
        overlapped: *mut OVERLAPPED,
        number_of_bytes_transferred: *mut u32,
        wait: i32,
    ) -> i32;
}

pub struct WinUsbTransport {
    dev_handle: HANDLE,
    usb_handle: WinUsbHandle,
    ep_in: u8,
    ep_out: u8,
    read_event: HANDLE,
    write_event: HANDLE,
    read_buf: [u8; G13_INPUT_LEN],
    read_overlapped: Box<OVERLAPPED>,
    read_pending: bool,
    lcd_report_buf: [u8; LCD_REPORT_LEN],
    last_lcd_hash: Option<u64>,
}

// SAFETY: Handles are owned exclusively by this struct and only accessed via `&mut self`.
unsafe impl Send for WinUsbTransport {}

impl WinUsbTransport {
    /// Attempt to open Logitech G13 (`046d:c21c`) via Windows WinUSB.
    /// Returns `DeviceNotFound` cleanly if the device is still bound to HidUsb.
    pub fn open() -> Result<Self, TransportError> {
        let candidates = find_g13_winusb_paths();
        for path_wide in candidates {
            if let Ok(t) = Self::try_open_path(&path_wide) {
                return Ok(t);
            }
        }
        Err(TransportError::DeviceNotFound)
    }

    fn try_open_path(path_wide: &[u16]) -> Result<Self, TransportError> {
        let path_str = OsString::from_wide(&path_wide[..path_wide.len().saturating_sub(1)])
            .to_string_lossy()
            .into_owned();

        let dev_handle = unsafe {
            CreateFileW(
                path_wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        if dev_handle == INVALID_HANDLE_VALUE || dev_handle.is_null() {
            return Err(TransportError::DeviceNotFound);
        }

        let mut usb_handle: WinUsbHandle = ptr::null_mut();
        let ok = unsafe { WinUsb_Initialize(dev_handle, &mut usb_handle) };
        if ok == 0 || usb_handle.is_null() {
            unsafe { CloseHandle(dev_handle) };
            return Err(TransportError::DeviceNotFound);
        }

        // Verify hardware USB Device Descriptor (18 bytes) matches ONLY G13 (0x046D:0xC21C)
        let mut dev_desc = [0u8; 18];
        let mut transferred: u32 = 0;
        let desc_ok = unsafe {
            WinUsb_GetDescriptor(
                usb_handle,
                0x01, // USB_DEVICE_DESCRIPTOR_TYPE
                0,
                0,
                dev_desc.as_mut_ptr(),
                dev_desc.len() as u32,
                &mut transferred,
            )
        };
        if desc_ok != 0 && transferred >= 12 {
            let vid = u16::from_le_bytes([dev_desc[8], dev_desc[9]]);
            let pid = u16::from_le_bytes([dev_desc[10], dev_desc[11]]);
            if vid != G13_VID || pid != G13_PID {
                unsafe {
                    WinUsb_Free(usb_handle);
                    CloseHandle(dev_handle);
                }
                return Err(TransportError::DeviceNotFound);
            }
        }

        // Discover Interrupt IN (typically 0x81) & OUT (typically 0x02) endpoints
        let mut ep_in: u8 = 0x81;
        let mut ep_out: u8 = 0x02;
        let mut iface_desc = UsbInterfaceDescriptor::default();
        if unsafe { WinUsb_QueryInterfaceSettings(usb_handle, 0, &mut iface_desc) } != 0 {
            for idx in 0..iface_desc.b_num_endpoints {
                let mut pipe = WinUsbPipeInformation::default();
                if unsafe { WinUsb_QueryPipe(usb_handle, 0, idx, &mut pipe) } != 0 {
                    if (pipe.pipe_id & 0x80) != 0 {
                        ep_in = pipe.pipe_id;
                    } else {
                        ep_out = pipe.pipe_id;
                    }
                }
            }
        }

        let read_event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        let write_event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if read_event.is_null() || write_event.is_null() {
            unsafe {
                if !read_event.is_null() {
                    CloseHandle(read_event);
                }
                if !write_event.is_null() {
                    CloseHandle(write_event);
                }
                WinUsb_Free(usb_handle);
                CloseHandle(dev_handle);
            }
            return Err(TransportError::Io {
                code: unsafe { GetLastError() },
                msg: "CreateEventW failed".into(),
            });
        }

        info!(
            "Opened Logitech G13 via WinUSB (LGS-isolated! EP_IN=0x{:02X} EP_OUT=0x{:02X})",
            ep_in, ep_out
        );
        debug!("G13 WinUSB path: {}", path_str);

        let mut ov: Box<OVERLAPPED> = Box::new(unsafe { std::mem::zeroed() });
        ov.hEvent = read_event;

        Ok(Self {
            dev_handle,
            usb_handle,
            ep_in,
            ep_out,
            read_event,
            write_event,
            read_buf: [0u8; G13_INPUT_LEN],
            read_overlapped: ov,
            read_pending: false,
            lcd_report_buf: [0u8; LCD_REPORT_LEN],
            last_lcd_hash: None,
        })
    }

    fn map_err(code: u32, ctx: &str) -> TransportError {
        if code == ERROR_DEVICE_NOT_CONNECTED
            || code == ERROR_GEN_FAILURE
            || code == ERROR_BAD_COMMAND
        {
            TransportError::Disconnected
        } else {
            TransportError::Io {
                code,
                msg: ctx.to_string(),
            }
        }
    }

    fn send_hid_feature_ctrl(&self, report_id: u8, payload: &[u8]) -> Result<(), TransportError> {
        let mut buf = payload.to_vec();
        let setup = WinUsbSetupPacket {
            request_type: 0x21, // Host-to-Device | Class | Interface
            request: 0x09,      // HID SET_REPORT
            value: (0x03u16 << 8) | (report_id as u16),
            index: 0x0000,
            length: buf.len() as u16,
        };
        let mut transferred: u32 = 0;
        let ok = unsafe {
            WinUsb_ControlTransfer(
                self.usb_handle,
                setup,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut transferred,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            Err(Self::map_err(err, "WinUsb_ControlTransfer SET_REPORT failed"))
        } else {
            Ok(())
        }
    }

    fn start_read(&mut self) -> Result<Option<InputState>, TransportError> {
        unsafe {
            ResetEvent(self.read_event);
            *self.read_overlapped = std::mem::zeroed();
            self.read_overlapped.hEvent = self.read_event;
        }
        let mut transferred: u32 = 0;
        let ok = unsafe {
            WinUsb_ReadPipe(
                self.usb_handle,
                self.ep_in,
                self.read_buf.as_mut_ptr(),
                self.read_buf.len() as u32,
                &mut transferred,
                &mut *self.read_overlapped,
            )
        };
        if ok != 0 {
            self.read_pending = false;
            return Ok(InputState::from_report(&self.read_buf[..transferred as usize]));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_IO_PENDING {
            self.read_pending = true;
            Ok(None)
        } else {
            Err(Self::map_err(err, "WinUsb_ReadPipe start failed"))
        }
    }
}

impl G13Transport for WinUsbTransport {
    fn mode(&self) -> TransportMode {
        TransportMode::DirectWinUsb
    }

    fn read_input(&mut self, timeout_ms: u32) -> Result<Option<InputState>, TransportError> {
        if !self.read_pending {
            if let Some(state) = self.start_read()? {
                return Ok(Some(state));
            }
        }

        let wait = unsafe { WaitForSingleObject(self.read_event, timeout_ms) };
        match wait {
            WAIT_OBJECT_0 => {
                let mut transferred: u32 = 0;
                let ok = unsafe {
                    WinUsb_GetOverlappedResult(
                        self.usb_handle,
                        &mut *self.read_overlapped,
                        &mut transferred,
                        0,
                    )
                };
                self.read_pending = false;
                if ok == 0 {
                    let err = unsafe { GetLastError() };
                    return Err(Self::map_err(err, "WinUsb_GetOverlappedResult(read) failed"));
                }
                Ok(InputState::from_report(&self.read_buf[..transferred as usize]))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(Self::map_err(unsafe { GetLastError() }, "WaitForSingleObject failed")),
        }
    }

    fn write_lcd(&mut self, lcd: &LcdBuffer) -> Result<(), TransportError> {
        let hash = fnv1a_64(&lcd.pixels);
        if self.last_lcd_hash == Some(hash) {
            return Ok(());
        }

        lcd.write_hid_report(&mut self.lcd_report_buf);

        unsafe { ResetEvent(self.write_event) };
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.write_event;
        let mut transferred: u32 = 0;

        let ok = unsafe {
            WinUsb_WritePipe(
                self.usb_handle,
                self.ep_out,
                self.lcd_report_buf.as_ptr(),
                self.lcd_report_buf.len() as u32,
                &mut transferred,
                &mut ov,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_IO_PENDING {
                let wait = unsafe { WaitForSingleObject(self.write_event, 250) };
                if wait != WAIT_OBJECT_0 {
                    unsafe { WinUsb_AbortPipe(self.usb_handle, self.ep_out) };
                    return Err(TransportError::Io {
                        code: wait,
                        msg: "WinUsb LCD write timed out".into(),
                    });
                }
                let ok2 = unsafe {
                    WinUsb_GetOverlappedResult(self.usb_handle, &mut ov, &mut transferred, 0)
                };
                if ok2 == 0 {
                    return Err(Self::map_err(
                        unsafe { GetLastError() },
                        "WinUsb_GetOverlappedResult(write) failed",
                    ));
                }
            } else {
                return Err(Self::map_err(err, "WinUsb_WritePipe LCD failed"));
            }
        }

        self.last_lcd_hash = Some(hash);
        Ok(())
    }

    fn set_rgb(&mut self, color: RgbColor) -> Result<(), TransportError> {
        let rep = color.to_feature_report();
        self.send_hid_feature_ctrl(rep[0], &rep)
    }

    fn set_mleds(&mut self, leds: MLeds) -> Result<(), TransportError> {
        let rep = leds.to_feature_report();
        self.send_hid_feature_ctrl(rep[0], &rep)
    }
}

impl Drop for WinUsbTransport {
    fn drop(&mut self) {
        unsafe {
            if self.read_pending {
                WinUsb_AbortPipe(self.usb_handle, self.ep_in);
            }
            CloseHandle(self.read_event);
            CloseHandle(self.write_event);
            WinUsb_Free(self.usb_handle);
            CloseHandle(self.dev_handle);
        }
    }
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Enumerate all active USB device interfaces (including Zadig's custom GUIDs and standard
/// GUID_DEVINTERFACE_USB_DEVICE) matching strictly `usb#vid_046d&pid_c21c`.
fn find_g13_winusb_paths() -> Vec<Vec<u16>> {
    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info == -1 || dev_info == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut idx: u32 = 0;

    // Also probe GUID_DEVINTERFACE_USB_DEVICE directly (preferred standard path)
    let usb_dev_guid = windows_sys::core::GUID {
        data1: 0xA5DCBF10,
        data2: 0x6530,
        data3: 0x11D2,
        data4: [0x90, 0x1F, 0x00, 0xC0, 0x4F, 0xB9, 0x51, 0xED],
    };

    loop {
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
        iface.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(dev_info, ptr::null(), &usb_dev_guid, idx, &mut iface)
        };
        if ok == 0 {
            break;
        }
        idx += 1;
        if let Some(path) = extract_interface_path(dev_info, &iface) {
            out.push(path);
        }
    }
    unsafe { SetupDiDestroyDeviceInfoList(dev_info) };

    // Also scan registry `DeviceInterfaceGUIDs` under `USB\VID_046D&PID_C21C` (Zadig's custom GUID)
    for guid in read_zadig_interface_guids() {
        let di = unsafe {
            SetupDiGetClassDevsW(
                &guid,
                ptr::null(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if di == -1 || di == 0 {
            continue;
        }
        let mut i = 0u32;
        loop {
            let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
            iface.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if unsafe { SetupDiEnumDeviceInterfaces(di, ptr::null(), &guid, i, &mut iface) } == 0 {
                break;
            }
            i += 1;
            if let Some(path) = extract_interface_path(di, &iface) {
                if !out.contains(&path) {
                    out.push(path);
                }
            }
        }
        unsafe { SetupDiDestroyDeviceInfoList(di) };
    }

    out
}

fn extract_interface_path(
    dev_info: isize,
    iface: &SP_DEVICE_INTERFACE_DATA,
) -> Option<Vec<u16>> {
    let mut req_size: u32 = 0;
    unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            dev_info,
            iface,
            ptr::null_mut(),
            0,
            &mut req_size,
            ptr::null_mut(),
        );
    }
    if req_size < 8 {
        return None;
    }
    let mut detail_buf = vec![0u8; req_size as usize];
    let cb_size: u32 = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };
    detail_buf[0..4].copy_from_slice(&cb_size.to_le_bytes());

    let ok = unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            dev_info,
            iface,
            detail_buf.as_mut_ptr() as *mut _,
            req_size,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }

    let mut wide: Vec<u16> = detail_buf[4..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    if let Some(nul) = wide.iter().position(|&c| c == 0) {
        wide.truncate(nul + 1);
    }
    let lower = OsString::from_wide(&wide[..wide.len().saturating_sub(1)])
        .to_string_lossy()
        .to_ascii_lowercase();

    // Strictly match ONLY USB G13 (`usb#vid_046d&pid_c21c`), never HID or G710 (`c24d`)
    if lower.contains("usb#vid_046d&pid_c21c") {
        Some(wide)
    } else {
        None
    }
}

/// Read Zadig-generated `DeviceInterfaceGUIDs` from `HKLM\SYSTEM\CurrentControlSet\Enum\USB\VID_046D&PID_C21C\*\Device Parameters`.
fn read_zadig_interface_guids() -> Vec<windows_sys::core::GUID> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
        KEY_READ,
    };

    let mut guids = Vec::new();
    let base: Vec<u16> = "SYSTEM\\CurrentControlSet\\Enum\\USB\\VID_046D&PID_C21C\0"
        .encode_utf16()
        .collect();
    let mut hbase: HKEY = ptr::null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, base.as_ptr(), 0, KEY_READ, &mut hbase) } != 0 {
        return guids;
    }

    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                hbase,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if rc != 0 {
            break;
        }
        idx += 1;

        let inst = OsString::from_wide(&name_buf[..name_len as usize])
            .to_string_lossy()
            .into_owned();
        let dp_path: Vec<u16> = format!("{inst}\\Device Parameters\0").encode_utf16().collect();
        let mut hdp: HKEY = ptr::null_mut();
        if unsafe { RegOpenKeyExW(hbase, dp_path.as_ptr(), 0, KEY_READ, &mut hdp) } != 0 {
            continue;
        }

        for val_name in ["DeviceInterfaceGUIDs\0", "DeviceInterfaceGUID\0"] {
            let vn: Vec<u16> = val_name.encode_utf16().collect();
            let mut buf = [0u8; 512];
            let mut buflen = buf.len() as u32;
            let mut ty = 0u32;
            if unsafe {
                RegQueryValueExW(
                    hdp,
                    vn.as_ptr(),
                    ptr::null_mut(),
                    &mut ty,
                    buf.as_mut_ptr(),
                    &mut buflen,
                )
            } == 0
                && buflen >= 76
            {
                let wide: Vec<u16> = buf[..buflen as usize]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                for part in wide.split(|&c| c == 0) {
                    if part.is_empty() {
                        continue;
                    }
                    let s = OsString::from_wide(part).to_string_lossy().into_owned();
                    if let Some(g) = parse_guid_str(&s) {
                        guids.push(g);
                    }
                }
            }
        }
        unsafe { RegCloseKey(hdp) };
    }
    unsafe { RegCloseKey(hbase) };
    guids
}

fn parse_guid_str(s: &str) -> Option<windows_sys::core::GUID> {
    let trimmed = s.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let p3 = u16::from_str_radix(parts[3], 16).ok()?;
    let p4 = u64::from_str_radix(parts[4], 16).ok()?;
    let data4 = [
        (p3 >> 8) as u8,
        (p3 & 0xFF) as u8,
        ((p4 >> 40) & 0xFF) as u8,
        ((p4 >> 32) & 0xFF) as u8,
        ((p4 >> 24) & 0xFF) as u8,
        ((p4 >> 16) & 0xFF) as u8,
        ((p4 >> 8) & 0xFF) as u8,
        (p4 & 0xFF) as u8,
    ];
    Some(windows_sys::core::GUID {
        data1,
        data2,
        data3,
        data4,
    })
}
