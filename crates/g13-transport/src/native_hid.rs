//! Zero-driver Windows native HID backend for Logitech G13 (VID 0x046D, PID 0xC21C).
//! Strictly filters to `VID_046D&PID_C21C` so Logitech G710 (`046D:C24D`) & LGS are never touched.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::ptr;

use g13_core::lcd::LCD_REPORT_LEN;
use g13_core::{G13_INPUT_LEN, G13_PID, G13_VID, InputState, LcdBuffer, MLeds, RgbColor};
use tracing::{debug, info};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_GetAttributes, HidD_GetHidGuid, HidD_SetFeature, HIDD_ATTRIBUTES,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE, ERROR_IO_PENDING,
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use crate::{G13Transport, TransportError, TransportMode};

pub struct NativeHidTransport {
    handle: HANDLE,
    read_event: HANDLE,
    write_event: HANDLE,
    read_buf: [u8; G13_INPUT_LEN],
    read_overlapped: Box<OVERLAPPED>,
    read_pending: bool,
    lcd_report_buf: [u8; LCD_REPORT_LEN],
    last_lcd_hash: Option<u64>,
    device_path: String,
}

// SAFETY: HANDLEs are owned exclusively by this struct and only accessed via `&mut self`.
unsafe impl Send for NativeHidTransport {}

impl NativeHidTransport {
    pub fn open() -> Result<Self, TransportError> {
        let path_wide = find_g13_device_path()?;
        let path_str = OsString::from_wide(&path_wide[..path_wide.len().saturating_sub(1)])
            .to_string_lossy()
            .into_owned();

        // Try exclusive access first (dwShareMode = 0) so LGS cannot hijack G13 if started later;
        // fall back cleanly to shared mode if LGS already holds an open handle.
        let mut exclusive = true;
        let mut handle = unsafe {
            CreateFileW(
                path_wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            exclusive = false;
            handle = unsafe {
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
        }
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let err = unsafe { GetLastError() };
            return Err(TransportError::Io {
                code: err,
                msg: format!("CreateFileW failed for {path_str}"),
            });
        }
        if exclusive {
            info!("Acquired EXCLUSIVE Native HID lock on G13 (LGS blocked from hijacking G13)");
        } else {
            tracing::warn!(
                "Opened G13 in SHARED Native HID mode (LGS may interfere). Bind 046D:C21C to WinUSB via Zadig for 100% permanent isolation."
            );
        }

        // Double-check exact VID/PID to guarantee we never open G710 (0xC24D) or any other device.
        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            VendorID: 0,
            ProductID: 0,
            VersionNumber: 0,
        };
        let ok = unsafe { HidD_GetAttributes(handle, &mut attrs) };
        if ok == 0 || attrs.VendorID != G13_VID || attrs.ProductID != G13_PID {
            unsafe { CloseHandle(handle) };
            return Err(TransportError::DeviceNotFound);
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
                CloseHandle(handle);
            }
            return Err(TransportError::Io {
                code: unsafe { GetLastError() },
                msg: "CreateEventW failed".into(),
            });
        }

        info!(
            "Opened Logitech G13 via Native Windows HID (VID=0x{:04X} PID=0x{:04X} Ver=0x{:04X})",
            attrs.VendorID, attrs.ProductID, attrs.VersionNumber
        );
        debug!("G13 HID path: {}", path_str);

        let mut ov: Box<OVERLAPPED> = Box::new(unsafe { std::mem::zeroed() });
        ov.hEvent = read_event;

        Ok(Self {
            handle,
            read_event,
            write_event,
            read_buf: [0u8; G13_INPUT_LEN],
            read_overlapped: ov,
            read_pending: false,
            lcd_report_buf: [0u8; LCD_REPORT_LEN],
            last_lcd_hash: None,
            device_path: path_str,
        })
    }

    pub fn device_path(&self) -> &str {
        &self.device_path
    }

    fn map_err(code: u32, ctx: &str) -> TransportError {
        if code == ERROR_DEVICE_NOT_CONNECTED || code == ERROR_GEN_FAILURE {
            TransportError::Disconnected
        } else {
            TransportError::Io {
                code,
                msg: ctx.to_string(),
            }
        }
    }

    fn send_feature(&self, report: &[u8]) -> Result<(), TransportError> {
        let mut buf = report.to_vec();
        let ok = unsafe {
            HidD_SetFeature(
                self.handle,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                buf.len() as u32,
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            Err(Self::map_err(err, "HidD_SetFeature failed"))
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
        let mut bytes_read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.handle,
                self.read_buf.as_mut_ptr(),
                self.read_buf.len() as u32,
                &mut bytes_read,
                &mut *self.read_overlapped,
            )
        };
        if ok != 0 {
            self.read_pending = false;
            return Ok(InputState::from_report(&self.read_buf[..bytes_read as usize]));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_IO_PENDING {
            self.read_pending = true;
            Ok(None)
        } else {
            Err(Self::map_err(err, "ReadFile start failed"))
        }
    }
}

impl G13Transport for NativeHidTransport {
    fn mode(&self) -> TransportMode {
        TransportMode::DirectNativeHid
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
                    GetOverlappedResult(
                        self.handle,
                        &*self.read_overlapped,
                        &mut transferred,
                        0,
                    )
                };
                self.read_pending = false;
                if ok == 0 {
                    let err = unsafe { GetLastError() };
                    return Err(Self::map_err(err, "GetOverlappedResult(read) failed"));
                }
                Ok(InputState::from_report(&self.read_buf[..transferred as usize]))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => {
                let err = unsafe { GetLastError() };
                Err(Self::map_err(err, "WaitForSingleObject failed"))
            }
        }
    }

    fn write_lcd(&mut self, lcd: &LcdBuffer) -> Result<(), TransportError> {
        // Fast FNV-1a dirty check: skip redundant USB transfers when framebuffer is unchanged
        let hash = fnv1a_64(&lcd.pixels);
        if self.last_lcd_hash == Some(hash) {
            return Ok(());
        }

        lcd.write_hid_report(&mut self.lcd_report_buf);

        unsafe { ResetEvent(self.write_event) };
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.write_event;
        let mut written: u32 = 0;

        let ok = unsafe {
            WriteFile(
                self.handle,
                self.lcd_report_buf.as_ptr(),
                self.lcd_report_buf.len() as u32,
                &mut written,
                &mut ov,
            )
        };

        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_IO_PENDING {
                let wait = unsafe { WaitForSingleObject(self.write_event, 200) };
                if wait != WAIT_OBJECT_0 {
                    unsafe { CancelIo(self.handle) };
                    return Err(TransportError::Io {
                        code: wait,
                        msg: "LCD WriteFile timed out".into(),
                    });
                }
                let ok2 = unsafe { GetOverlappedResult(self.handle, &ov, &mut written, 0) };
                if ok2 == 0 {
                    let err2 = unsafe { GetLastError() };
                    return Err(Self::map_err(err2, "GetOverlappedResult(write) failed"));
                }
            } else {
                return Err(Self::map_err(err, "LCD WriteFile failed"));
            }
        }

        self.last_lcd_hash = Some(hash);
        Ok(())
    }

    fn set_rgb(&mut self, color: RgbColor) -> Result<(), TransportError> {
        let rep = color.to_feature_report();
        self.send_feature(&rep)
    }

    fn set_mleds(&mut self, leds: MLeds) -> Result<(), TransportError> {
        let rep = leds.to_feature_report();
        self.send_feature(&rep)
    }
}

impl Drop for NativeHidTransport {
    fn drop(&mut self) {
        unsafe {
            if self.read_pending {
                CancelIo(self.handle);
            }
            CloseHandle(self.read_event);
            CloseHandle(self.write_event);
            CloseHandle(self.handle);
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

fn find_g13_device_path() -> Result<Vec<u16>, TransportError> {
    let mut hid_guid: GUID = unsafe { std::mem::zeroed() };
    unsafe { HidD_GetHidGuid(&mut hid_guid) };

    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            &hid_guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info == -1 || dev_info == 0 {
        return Err(TransportError::Io {
            code: unsafe { GetLastError() },
            msg: "SetupDiGetClassDevsW failed".into(),
        });
    }

    let mut idx: u32 = 0;
    let mut result: Option<Vec<u16>> = None;

    loop {
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
        iface.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(dev_info, ptr::null(), &hid_guid, idx, &mut iface)
        };
        if ok == 0 {
            break;
        }
        idx += 1;

        let mut req_size: u32 = 0;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface,
                ptr::null_mut(),
                0,
                &mut req_size,
                ptr::null_mut(),
            );
        }
        if req_size < 8 {
            continue;
        }

        let mut detail_buf = vec![0u8; req_size as usize];
        let cb_size: u32 = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };
        detail_buf[0..4].copy_from_slice(&cb_size.to_le_bytes());

        let ok2 = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface,
                detail_buf.as_mut_ptr() as *mut _,
                req_size,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if ok2 == 0 {
            continue;
        }

        // UTF-16 path starts at byte offset 4
        let wide_bytes = &detail_buf[4..];
        let mut wide: Vec<u16> = wide_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        if let Some(nul_pos) = wide.iter().position(|&c| c == 0) {
            wide.truncate(nul_pos + 1);
        }

        let path_lower = OsString::from_wide(&wide[..wide.len().saturating_sub(1)])
            .to_string_lossy()
            .to_ascii_lowercase();

        // Strictly match ONLY G13 (046d:c21c), never G710 (046d:c24d)
        if path_lower.contains("vid_046d&pid_c21c") {
            result = Some(wide);
            break;
        }
    }

    unsafe { SetupDiDestroyDeviceInfoList(dev_info) };
    result.ok_or(TransportError::DeviceNotFound)
}
