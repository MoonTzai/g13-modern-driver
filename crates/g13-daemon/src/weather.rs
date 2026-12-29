//! Zero-dependency Windows `winhttp.dll` HTTPS weather & location service.
//!
//! Privacy-first design:
//! - NEVER auto-locates silently in the background without user consent.
//! - Auto-locate (`locate_by_ip`) runs ONLY when the user explicitly clicks "自动获取位置".
//! - Manual city search uses Open-Meteo Geocoding API (free, no API key, global Chinese/English support).
//! - Weather refreshes automatically every 15 minutes using Open-Meteo Forecast API (free, no API key).
//! - Uses `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` so Windows system proxy / VPN works out of the box!

use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
};

use crate::config::AlmanacConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct WeatherSnapshot {
    pub ready: bool,
    pub city: String,
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub utc_offset_seconds: Option<i32>,
    pub temp_c: f32,
    pub apparent_c: f32,
    pub temp_min_c: f32,
    pub temp_max_c: f32,
    pub humidity: u8,
    pub wind_kmh: f32,
    pub weather_code: u16,
    pub weather_kind: WeatherKind,
    pub weather_zh: String,
    pub last_error: Option<String>,
    pub updated_at_str: String,
}

impl Default for WeatherSnapshot {
    fn default() -> Self {
        Self {
            ready: false,
            city: "未设置位置".into(),
            country_code: "CN".into(),
            latitude: 0.0,
            longitude: 0.0,
            utc_offset_seconds: None,
            temp_c: 0.0,
            apparent_c: 0.0,
            temp_min_c: 0.0,
            temp_max_c: 0.0,
            humidity: 0,
            wind_kmh: 0.0,
            weather_code: 0,
            weather_kind: WeatherKind::Unknown,
            weather_zh: "等待查询".into(),
            last_error: None,
            updated_at_str: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoCandidate {
    pub name: String,
    pub admin1: String,
    pub country: String,
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
}

pub struct AlmanacShared {
    pub config: Mutex<AlmanacConfig>,
    pub weather: Mutex<WeatherSnapshot>,
    pub refresh_now: AtomicBool,
}

impl AlmanacShared {
    pub fn new(cfg: AlmanacConfig) -> Self {
        let mut init = WeatherSnapshot::default();
        if cfg.configured {
            init.city = cfg.city.clone();
            init.country_code = cfg.country_code.clone();
            init.latitude = cfg.latitude;
            init.longitude = cfg.longitude;
        }
        Self {
            config: Mutex::new(cfg),
            weather: Mutex::new(init),
            refresh_now: AtomicBool::new(true),
        }
    }

    pub fn update_config(&self, cfg: AlmanacConfig) {
        {
            let mut g = self.config.lock().unwrap();
            *g = cfg;
        }
        self.refresh_now.store(true, Ordering::SeqCst);
    }

    pub fn trigger_refresh(&self) {
        self.refresh_now.store(true, Ordering::SeqCst);
    }
}

pub fn spawn_weather_worker(shared: Arc<AlmanacShared>) {
    thread::spawn(move || {
        let mut last_fetch: Option<Instant> = None;
        loop {
            let forced = shared.refresh_now.swap(false, Ordering::SeqCst);
            let cfg = shared.config.lock().unwrap().clone();
            let interval = Duration::from_secs((cfg.refresh_mins.max(5)) * 60);
            let due = last_fetch.map(|t| t.elapsed() >= interval).unwrap_or(true);

            if cfg.configured && (forced || due) {
                match fetch_open_meteo(&cfg) {
                    Ok(snap) => {
                        info!(
                            "Weather updated for {} ({:.2},{:.2}): {:.1}C {}",
                            snap.city, snap.latitude, snap.longitude, snap.temp_c, snap.weather_zh
                        );
                        *shared.weather.lock().unwrap() = snap;
                        last_fetch = Some(Instant::now());
                    }
                    Err(e) => {
                        warn!("Weather fetch failed: {e}");
                        let mut w = shared.weather.lock().unwrap();
                        w.city = cfg.city.clone();
                        w.country_code = cfg.country_code.clone();
                        w.last_error = Some(e);
                        // Retry after 60s instead of spinning
                        last_fetch = Some(Instant::now() - interval + Duration::from_secs(60));
                    }
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
    });
}

/// User-initiated city search via Open-Meteo Geocoding API (supports Chinese & English city names).
pub fn search_city(query: &str) -> Result<Vec<GeoCandidate>, String> {
    let q = url_encode(query.trim());
    if q.is_empty() {
        return Err("请输入城市名称".into());
    }
    let path = format!("/v1/search?name={q}&count=5&language=zh&format=json");
    let body = winhttp_get("geocoding-api.open-meteo.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    if let Some(arr) = v.get("results").and_then(|r| r.as_array()) {
        for item in arr {
            let name = item.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let admin1 = item.get("admin1").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let country = item.get("country").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let country_code = item
                .get("country_code")
                .and_then(|x| x.as_str())
                .unwrap_or("CN")
                .to_string();
            let latitude = item.get("latitude").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let longitude = item.get("longitude").and_then(|x| x.as_f64()).unwrap_or(0.0);
            if !name.is_empty() {
                out.push(GeoCandidate {
                    name,
                    admin1,
                    country,
                    country_code,
                    latitude,
                    longitude,
                });
            }
        }
    }
    Ok(out)
}

/// User-initiated IP geolocation fallback (ONLY called when user explicitly clicks auto-locate!).
pub fn locate_by_ip() -> Result<GeoCandidate, String> {
    // Primary: ipwho.is (free, HTTPS, no key, clean JSON)
    if let Ok(body) = winhttp_get("ipwho.is", "/") {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if v.get("success").and_then(|x| x.as_bool()).unwrap_or(false) {
                let city = v.get("city").and_then(|x| x.as_str()).unwrap_or("Unknown").to_string();
                let region = v.get("region").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let country = v.get("country").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let cc = v.get("country_code").and_then(|x| x.as_str()).unwrap_or("CN").to_string();
                let lat = v.get("latitude").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let lon = v.get("longitude").and_then(|x| x.as_f64()).unwrap_or(0.0);
                return Ok(GeoCandidate {
                    name: localize_city_if_needed(&city, lat, lon),
                    admin1: region,
                    country,
                    country_code: cc,
                    latitude: lat,
                    longitude: lon,
                });
            }
        }
    }

    // Fallback: ipapi.co
    let body = winhttp_get("ipapi.co", "/json/")?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let city = v.get("city").and_then(|x| x.as_str()).ok_or("无法解析城市")?;
    let lat = v.get("latitude").and_then(|x| x.as_f64()).ok_or("无法解析纬度")?;
    let lon = v.get("longitude").and_then(|x| x.as_f64()).ok_or("无法解析经度")?;
    Ok(GeoCandidate {
        name: localize_city_if_needed(city, lat, lon),
        admin1: v.get("region").and_then(|x| x.as_str()).unwrap_or("").into(),
        country: v.get("country_name").and_then(|x| x.as_str()).unwrap_or("").into(),
        country_code: v.get("country_code").and_then(|x| x.as_str()).unwrap_or("CN").into(),
        latitude: lat,
        longitude: lon,
    })
}

/// If IP lookup returned an English name (e.g. "Beijing"), query Open-Meteo `language=zh` for the Chinese name!
fn localize_city_if_needed(raw_city: &str, lat: f64, lon: f64) -> String {
    if !raw_city.is_ascii() {
        return raw_city.to_string();
    }
    if let Ok(list) = search_city(raw_city) {
        if let Some(best) = list.into_iter().min_by(|a, b| {
            let da = (a.latitude - lat).powi(2) + (a.longitude - lon).powi(2);
            let db = (b.latitude - lat).powi(2) + (b.longitude - lon).powi(2);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            let dist = (best.latitude - lat).abs() + (best.longitude - lon).abs();
            if dist < 2.5 && !best.name.is_empty() {
                return best.name;
            }
        }
    }
    raw_city.to_string()
}

fn fetch_open_meteo(cfg: &AlmanacConfig) -> Result<WeatherSnapshot, String> {
    let path = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1",
        cfg.latitude, cfg.longitude
    );
    let body = winhttp_get("api.open-meteo.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;

    let utc_offset_seconds = v
        .get("utc_offset_seconds")
        .and_then(|x| x.as_i64())
        .map(|x| x as i32);

    let cur = v.get("current").ok_or("missing current weather block")?;
    let temp_c = cur.get("temperature_2m").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let apparent_c = cur
        .get("apparent_temperature")
        .and_then(|x| x.as_f64())
        .unwrap_or(temp_c as f64) as f32;
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(|x| x.as_u64())
        .unwrap_or(0)
        .min(100) as u8;
    let wind_kmh = cur.get("wind_speed_10m").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let weather_code = cur.get("weather_code").and_then(|x| x.as_u64()).unwrap_or(0) as u16;

    let daily = v.get("daily");
    let temp_max_c = daily
        .and_then(|d| d.get("temperature_2m_max"))
        .and_then(|a| a.get(0))
        .and_then(|x| x.as_f64())
        .unwrap_or(temp_c as f64) as f32;
    let temp_min_c = daily
        .and_then(|d| d.get("temperature_2m_min"))
        .and_then(|a| a.get(0))
        .and_then(|x| x.as_f64())
        .unwrap_or(temp_c as f64) as f32;

    let (kind, zh) = decode_wmo_code(weather_code);
    let now_dt = crate::calendar::LocalDateTime::now_with_offset(utc_offset_seconds);

    Ok(WeatherSnapshot {
        ready: true,
        city: cfg.city.clone(),
        country_code: cfg.country_code.clone(),
        latitude: cfg.latitude,
        longitude: cfg.longitude,
        utc_offset_seconds,
        temp_c,
        apparent_c,
        temp_min_c,
        temp_max_c,
        humidity,
        wind_kmh,
        weather_code,
        weather_kind: kind,
        weather_zh: zh.into(),
        last_error: None,
        updated_at_str: now_dt.time_ascii(),
    })
}

pub fn decode_wmo_code(code: u16) -> (WeatherKind, &'static str) {
    match code {
        0 => (WeatherKind::Clear, "晴"),
        1 => (WeatherKind::PartlyCloudy, "晴间多云"),
        2 => (WeatherKind::PartlyCloudy, "多云"),
        3 => (WeatherKind::Cloudy, "阴"),
        45 | 48 => (WeatherKind::Fog, "雾"),
        51 | 53 | 55 => (WeatherKind::Rain, "毛毛雨"),
        56 | 57 => (WeatherKind::Rain, "冻雨"),
        61 => (WeatherKind::Rain, "小雨"),
        63 => (WeatherKind::Rain, "中雨"),
        65 => (WeatherKind::Rain, "大雨"),
        66 | 67 => (WeatherKind::Rain, "冻雨"),
        71 => (WeatherKind::Snow, "小雪"),
        73 => (WeatherKind::Snow, "中雪"),
        75 => (WeatherKind::Snow, "大雪"),
        77 => (WeatherKind::Snow, "雪粒"),
        80..=82 => (WeatherKind::Rain, "阵雨"),
        85 | 86 => (WeatherKind::Snow, "阵雪"),
        95..=99 => (WeatherKind::Storm, "雷阵雨"),
        _ => (WeatherKind::Unknown, "未知"),
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// Minimal HTTPS GET via Windows built-in `winhttp.dll` (automatically uses Windows system proxy & TLS!).
pub(crate) fn winhttp_get(host: &str, path: &str) -> Result<String, String> {
    let ua = to_wide_nul("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");
    let host_w = to_wide_nul(host);
    let path_w = to_wide_nul(path);
    let method_w = to_wide_nul("GET");

    unsafe {
        let session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        WinHttpSetTimeouts(session, 5000, 5000, 5000, 8000);

        let connect = WinHttpConnect(session, host_w.as_ptr(), 443, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err(format!("WinHttpConnect failed for {host}"));
        }

        let request = WinHttpOpenRequest(
            connect,
            method_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }

        let sent = WinHttpSendRequest(request, ptr::null(), 0, ptr::null(), 0, 0, 0);
        if sent == 0 || WinHttpReceiveResponse(request, ptr::null_mut()) == 0 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(format!("HTTPS request to {host} failed"));
        }

        let mut bytes = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut _,
                avail,
                &mut read,
            ) == 0
                || read == 0
            {
                break;
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
            if bytes.len() > 512 * 1024 {
                break;
            }
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);

        String::from_utf8(bytes).map_err(|e| e.to_string())
    }
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}
