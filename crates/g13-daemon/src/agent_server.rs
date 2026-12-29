//! Local HTTP Control Panel + Agent/Game RGB Gateway (`127.0.0.1:19130`)
//! PLUS ultra-low-latency UDP RGB listener (`127.0.0.1:19131`) for the Civilization VI
//! `LogitechLedEnginesWrapper.dll` proxy.

use std::fs;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use g13_core::{LcdBuffer, RgbColor, LCD_BYTES};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::bongo_cat::BongoTracker;
use crate::calendar::{format_custom_calendar, LocalDateTime};
use crate::clipboard::ClipboardSnapshot;
use crate::config::AppConfig;
use crate::lyrics::LyricsState;
use crate::market::MarketShared;
use crate::media_smtc::{send_smtc_command, MediaCommand, MediaSnapshot};
use crate::sys_monitor::SysMetrics;
use crate::timer::CountdownTimer;
use crate::tray::{is_autostart_enabled, is_running_as_admin, relaunch_as_admin, set_autostart};
use crate::weather::{locate_by_ip, search_city, AlmanacShared};

const WEB_UI_HTML: &str = include_str!("web_ui.html");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRunState {
    Idle,
    Thinking,
    Tool,
    Approval,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatus {
    pub source: String,
    pub state: AgentRunState,
    pub title: String,
    pub detail: String,
    pub progress: Option<u8>,
    #[serde(skip)]
    pub updated_at: Option<Instant>,
}

impl Default for AgentStatus {
    fn default() -> Self {
        Self {
            source: "READY".into(),
            state: AgentRunState::Idle,
            title: "AGY / CODEX / DSH".into(),
            detail: "POST :19130/agent/status".into(),
            progress: None,
            updated_at: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameRgbOverride {
    pub source: String,
    pub color: RgbColor,
    pub expires_at: Instant,
}

#[derive(Debug, Clone)]
pub struct SharedGatewayState {
    pub agent: AgentStatus,
    pub game_rgb: Option<GameRgbOverride>,
    pub active_profile_name: String,
    pub active_layer: u8,
    pub active_page: u8,
    pub transport_mode: String,
    pub vigem_installed: bool,
    pub vigem_active: bool,
    pub is_admin: bool,
    pub elevate_exit_requested: bool,
    pub screen_state: String,
    pub current_rgb: [u8; 3],
    pub wake_requested: bool,
    pub force_page: Option<u8>,
    pub force_profile: Option<(usize, u8)>,
    pub updated_config: Option<AppConfig>,
    pub current_config: AppConfig,
    pub config_path: PathBuf,
    pub last_lcd_pixels: [u8; LCD_BYTES],
}

impl SharedGatewayState {
    pub fn new(config: AppConfig, config_path: PathBuf) -> Self {
        Self {
            agent: AgentStatus::default(),
            game_rgb: None,
            active_profile_name: config.profiles.first().map(|p| p.name.clone()).unwrap_or_default(),
            active_layer: 0,
            active_page: config.parsed_default_page_index(),
            transport_mode: "HID".into(),
            vigem_installed: false,
            vigem_active: false,
            is_admin: is_running_as_admin(),
            elevate_exit_requested: false,
            screen_state: "active".into(),
            current_rgb: [0, 180, 255],
            wake_requested: false,
            force_page: None,
            force_profile: None,
            updated_config: None,
            current_config: config,
            config_path,
            last_lcd_pixels: [0u8; LCD_BYTES],
        }
    }

    pub fn update_lcd_mirror(&mut self, lcd: &LcdBuffer) {
        self.last_lcd_pixels.copy_from_slice(&lcd.pixels);
    }
}

#[derive(Debug, Deserialize)]
struct AgentStatusPayload {
    #[serde(default = "default_source")]
    source: String,
    #[serde(default = "default_state")]
    state: AgentRunState,
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    progress: Option<u8>,
}

fn default_source() -> String {
    "AGENT".into()
}
fn default_state() -> AgentRunState {
    AgentRunState::Thinking
}

#[derive(Debug, Deserialize)]
struct GameRgbPayload {
    r: u8,
    g: u8,
    b: u8,
    #[serde(default = "default_ttl")]
    ttl_ms: u64,
    #[serde(default = "default_rgb_src")]
    source: String,
}

fn default_ttl() -> u64 {
    10_000
}
fn default_rgb_src() -> String {
    "civ6".into()
}

#[derive(Debug, Deserialize)]
struct PagePayload {
    page: u8,
}

#[derive(Debug, Deserialize)]
struct ProfileSelectPayload {
    profile_index: usize,
    #[serde(default)]
    layer: u8,
}

#[derive(Debug, Deserialize)]
struct AutostartPayload {
    enabled: bool,
}

#[derive(Debug, Deserialize)]
struct MediaCmdPayload {
    cmd: String,
}

#[derive(Debug, Deserialize)]
struct CitySearchPayload {
    query: String,
}

#[derive(Debug, Deserialize)]
struct LocatePayload {
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default)]
    city: Option<String>,
    #[serde(default)]
    country_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TimerCmdPayload {
    action: String,
    #[serde(default)]
    seconds: Option<u64>,
    #[serde(default)]
    auto_start: Option<bool>,
    #[serde(default)]
    save_default: Option<bool>,
}

/// Spawn ultra-fast UDP listener on `127.0.0.1:19131` for `LogitechLedEnginesWrapper.dll` (Civ 6).
/// Retries briefly on startup so seamless Admin relaunch handover never loses the port.
pub fn spawn_udp_led_bridge(shared: Arc<Mutex<SharedGatewayState>>) {
    thread::spawn(move || {
        let mut sock_opt = None;
        for _ in 0..30 {
            match UdpSocket::bind("127.0.0.1:19131") {
                Ok(s) => {
                    sock_opt = Some(s);
                    break;
                }
                Err(_) => thread::sleep(Duration::from_millis(150)),
            }
        }
        let sock = match sock_opt {
            Some(s) => s,
            None => {
                warn!("Failed to bind Civ6 LED UDP listener on 127.0.0.1:19131 after retries");
                return;
            }
        };
        info!("Civ6 Logitech LED UDP proxy listener ready on 127.0.0.1:19131");
        let mut buf = [0u8; 16];
        loop {
            if let Ok((n, _)) = sock.recv_from(&mut buf) {
                if n >= 5 && buf[0] == 0xC6 {
                    let color = RgbColor::new(buf[1], buf[2], buf[3]);
                    let ttl_sec = (buf[4] as u64).max(2);
                    if let Ok(mut st) = shared.lock() {
                        st.game_rgb = Some(GameRgbOverride {
                            source: "civ6-sdk".into(),
                            color,
                            expires_at: Instant::now() + Duration::from_secs(ttl_sec),
                        });
                    }
                } else if n >= 1 && buf[0] == 0xC0 {
                    if let Ok(mut st) = shared.lock() {
                        st.game_rgb = None;
                    }
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_http_gateway(
    port: u16,
    shared: Arc<Mutex<SharedGatewayState>>,
    media: Arc<Mutex<MediaSnapshot>>,
    lyrics: Arc<Mutex<LyricsState>>,
    sys: Arc<Mutex<SysMetrics>>,
    almanac: Arc<AlmanacShared>,
    market: Arc<MarketShared>,
    clipboard: Arc<Mutex<ClipboardSnapshot>>,
    bongo: Arc<BongoTracker>,
    timer: Arc<CountdownTimer>,
) {
    thread::spawn(move || {
        let addr = format!("127.0.0.1:{port}");
        let mut server_opt = None;
        for _ in 0..35 {
            match tiny_http::Server::http(&addr) {
                Ok(s) => {
                    server_opt = Some(s);
                    break;
                }
                Err(_) => thread::sleep(Duration::from_millis(150)),
            }
        }
        let server = match server_opt {
            Some(s) => s,
            None => {
                warn!("Failed to bind HTTP gateway on {addr} after retries");
                return;
            }
        };
        info!("G13 Studio Web UI & API ready at http://{addr}/");

        for mut req in server.incoming_requests() {
            let url = req.url().to_string();
            let method = req.method().as_str().to_string();

            if method == "GET" && (url == "/" || url == "/index.html") {
                let _ = req.respond(
                    tiny_http::Response::from_string(WEB_UI_HTML).with_header(html_header()),
                );
                continue;
            }

            if method == "GET" && url == "/api/lcd" {
                let data = {
                    let st = shared.lock().unwrap();
                    st.last_lcd_pixels.to_vec()
                };
                let _ = req.respond(
                    tiny_http::Response::from_data(data).with_header(bin_header()),
                );
                continue;
            }

            if method == "GET" && url == "/status" {
                let body = {
                    let st = shared.lock().unwrap();
                    let m = media.lock().unwrap().clone();
                    let lrc = lyrics.lock().unwrap().snapshot.clone();
                    let s = sys.lock().unwrap().clone();
                    let w = almanac.weather.lock().unwrap().clone();
                    let alm_cfg = almanac.config.lock().unwrap().clone();
                    let mkt = market.snapshot.lock().unwrap().clone();
                    let clip = clipboard.lock().unwrap().clone();
                    let bng = bongo.snapshot();
                    let tmr = timer.tick_and_snapshot();
                    let dt = LocalDateTime::now_with_offset(w.utc_offset_seconds);
                    let custom_cal = format_custom_calendar(
                        &dt,
                        &alm_cfg.calendar_mode,
                        if w.ready { &w.country_code } else { &alm_cfg.country_code },
                    );
                    let active_game_rgb = st
                        .game_rgb
                        .as_ref()
                        .filter(|g| g.expires_at > Instant::now())
                        .map(|g| g.source.as_str());
                    let agent_age_ms = st.agent.updated_at.map(|t| t.elapsed().as_millis() as u64);
                    serde_json::json!({
                        "transport_mode": st.transport_mode,
                        "profile": st.active_profile_name,
                        "layer": st.active_layer,
                        "page": st.active_page,
                        "vigem_installed": st.vigem_installed,
                        "vigem_active": st.vigem_active,
                        "is_admin": st.is_admin,
                        "screen_state": st.screen_state,
                        "rgb": st.current_rgb,
                        "agent": st.agent,
                        "agent_age_ms": agent_age_ms,
                        "game_rgb_source": active_game_rgb,
                        "media": m,
                        "lyrics": lrc,
                        "sys": s,
                        "market": mkt,
                        "clipboard": clip,
                        "bongo": bng,
                        "timer": tmr,
                        "almanac": {
                            "configured": alm_cfg.configured,
                            "calendar_mode": alm_cfg.calendar_mode,
                            "local_date": dt.date_ascii(),
                            "local_time": dt.time_ascii(),
                            "weekday_zh": dt.weekday_zh(),
                            "custom_calendar": custom_cal,
                            "weather": w,
                        }
                    })
                    .to_string()
                };
                let _ = req.respond(tiny_http::Response::from_string(body).with_header(json_header()));
                continue;
            }

            if method == "GET" && url == "/api/config" {
                let body = {
                    let st = shared.lock().unwrap();
                    serde_json::to_string(&st.current_config).unwrap_or_else(|_| "{}".into())
                };
                let _ = req.respond(tiny_http::Response::from_string(body).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/config" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                match serde_json::from_str::<AppConfig>(&body) {
                    Ok(new_cfg) => {
                        let toml_text = match toml::to_string_pretty(&new_cfg) {
                            Ok(t) => t,
                            Err(e) => {
                                let _ = req.respond(
                                    tiny_http::Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                        .with_status_code(500)
                                        .with_header(json_header()),
                                );
                                continue;
                            }
                        };
                        let mut st = shared.lock().unwrap();
                        if let Err(e) = fs::write(&st.config_path, toml_text) {
                            let _ = req.respond(
                                tiny_http::Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                    .with_status_code(500)
                                    .with_header(json_header()),
                            );
                            continue;
                        }
                        st.current_config = new_cfg.clone();
                        st.updated_config = Some(new_cfg.clone());
                        almanac.update_config(new_cfg.almanac);
                        market.update_config(new_cfg.market);
                        let _ = req.respond(
                            tiny_http::Response::from_string(r#"{"ok":true}"#)
                                .with_header(json_header()),
                        );
                    }
                    Err(e) => {
                        let _ = req.respond(
                            tiny_http::Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                .with_status_code(400)
                                .with_header(json_header()),
                        );
                    }
                }
                continue;
            }

            if method == "POST" && url == "/api/page" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                if let Ok(p) = serde_json::from_str::<PagePayload>(&body) {
                    let mut st = shared.lock().unwrap();
                    st.force_page = Some(p.page);
                    st.wake_requested = true;
                }
                let _ = req.respond(tiny_http::Response::from_string(r#"{"ok":true}"#).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/profile" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                if let Ok(p) = serde_json::from_str::<ProfileSelectPayload>(&body) {
                    let mut st = shared.lock().unwrap();
                    st.force_profile = Some((p.profile_index, p.layer));
                    st.wake_requested = true;
                }
                let _ = req.respond(tiny_http::Response::from_string(r#"{"ok":true}"#).with_header(json_header()));
                continue;
            }

            if method == "GET" && url == "/api/autostart" {
                let body = serde_json::json!({ "enabled": is_autostart_enabled() }).to_string();
                let _ = req.respond(tiny_http::Response::from_string(body).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/almanac/search" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let resp = match serde_json::from_str::<CitySearchPayload>(&body) {
                    Ok(p) => match search_city(&p.query) {
                        Ok(list) => serde_json::json!({ "ok": true, "results": list }).to_string(),
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    },
                    Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                };
                let _ = req.respond(tiny_http::Response::from_string(resp).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/almanac/locate" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let parsed = serde_json::from_str::<LocatePayload>(&body).ok();
                let resolved = match parsed {
                    Some(LocatePayload {
                        latitude: Some(lat),
                        longitude: Some(lon),
                        city,
                        country_code,
                    }) => {
                        let ip_hint = locate_by_ip().ok();
                        Ok(crate::weather::GeoCandidate {
                            name: city
                                .filter(|s| !s.trim().is_empty())
                                .or_else(|| ip_hint.as_ref().map(|h| h.name.clone()))
                                .unwrap_or_else(|| format!("{lat:.2},{lon:.2}")),
                            admin1: ip_hint.as_ref().map(|h| h.admin1.clone()).unwrap_or_default(),
                            country: ip_hint.as_ref().map(|h| h.country.clone()).unwrap_or_default(),
                            country_code: country_code
                                .filter(|s| !s.trim().is_empty())
                                .or_else(|| ip_hint.as_ref().map(|h| h.country_code.clone()))
                                .unwrap_or_else(|| "CN".into()),
                            latitude: lat,
                            longitude: lon,
                        })
                    }
                    _ => locate_by_ip(),
                };

                let resp = match resolved {
                    Ok(loc) => {
                        let mut st = shared.lock().unwrap();
                        st.current_config.almanac.configured = true;
                        st.current_config.almanac.city = loc.name.clone();
                        st.current_config.almanac.country_code = loc.country_code.clone();
                        st.current_config.almanac.latitude = loc.latitude;
                        st.current_config.almanac.longitude = loc.longitude;
                        let new_cfg = st.current_config.clone();
                        if let Ok(toml_text) = toml::to_string_pretty(&new_cfg) {
                            let _ = fs::write(&st.config_path, toml_text);
                        }
                        st.updated_config = Some(new_cfg.clone());
                        almanac.update_config(new_cfg.almanac);
                        serde_json::json!({ "ok": true, "location": loc }).to_string()
                    }
                    Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                };
                let _ = req.respond(tiny_http::Response::from_string(resp).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/almanac/refresh" {
                almanac.trigger_refresh();
                let _ = req.respond(
                    tiny_http::Response::from_string(r#"{"ok":true}"#).with_header(json_header()),
                );
                continue;
            }

            if method == "POST" && url == "/api/market/refresh" {
                market.trigger_refresh();
                let _ = req.respond(
                    tiny_http::Response::from_string(r#"{"ok":true}"#).with_header(json_header()),
                );
                continue;
            }

            if method == "POST" && url == "/api/timer" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let resp = match serde_json::from_str::<TimerCmdPayload>(&body) {
                    Ok(p) => {
                        match p.action.as_str() {
                            "toggle" => timer.toggle_start_pause(),
                            "reset" => timer.reset(),
                            "add" => timer.add_seconds(p.seconds.unwrap_or(60)),
                            "set" => {
                                let s = p.seconds.unwrap_or(300).clamp(5, 24 * 3600);
                                timer.set_duration(s, p.auto_start.unwrap_or(false));
                                if p.save_default.unwrap_or(true) {
                                    let mut st = shared.lock().unwrap();
                                    st.current_config.timer_default_secs = s;
                                    if let Ok(toml_text) = toml::to_string_pretty(&st.current_config) {
                                        let _ = fs::write(&st.config_path, toml_text);
                                    }
                                    st.updated_config = Some(st.current_config.clone());
                                }
                            }
                            _ => {}
                        }
                        {
                            let mut st = shared.lock().unwrap();
                            st.wake_requested = true;
                        }
                        let snap = timer.tick_and_snapshot();
                        serde_json::json!({ "ok": true, "timer": snap }).to_string()
                    }
                    Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
                };
                let _ = req.respond(tiny_http::Response::from_string(resp).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/api/media" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let ok = if let Ok(p) = serde_json::from_str::<MediaCmdPayload>(&body) {
                    match p.cmd.as_str() {
                        "play_pause" => send_smtc_command(MediaCommand::PlayPause),
                        "prev" => send_smtc_command(MediaCommand::Previous),
                        "next" => send_smtc_command(MediaCommand::Next),
                        _ => false,
                    }
                } else {
                    false
                };
                let _ = req.respond(
                    tiny_http::Response::from_string(format!(r#"{{"ok":{ok}}}"#))
                        .with_header(json_header()),
                );
                continue;
            }

            if method == "POST" && url == "/api/elevate" {
                let launched = relaunch_as_admin();
                if launched {
                    shared.lock().unwrap().elevate_exit_requested = true;
                }
                let _ = req.respond(
                    tiny_http::Response::from_string(format!(r#"{{"ok":{launched}}}"#))
                        .with_header(json_header()),
                );
                continue;
            }

            if method == "POST" && url == "/api/autostart" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                if let Ok(p) = serde_json::from_str::<AutostartPayload>(&body) {
                    let _ = set_autostart(p.enabled);
                }
                let _ = req.respond(tiny_http::Response::from_string(r#"{"ok":true}"#).with_header(json_header()));
                continue;
            }

            if method == "POST" && url == "/agent/status" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                match serde_json::from_str::<AgentStatusPayload>(&body) {
                    Ok(p) => {
                        let mut st = shared.lock().unwrap();
                        let needs_attention =
                            matches!(p.state, AgentRunState::Approval | AgentRunState::Error);
                        st.agent = AgentStatus {
                            source: p.source,
                            state: p.state,
                            title: p.title,
                            detail: p.detail,
                            progress: p.progress.map(|v| v.min(100)),
                            updated_at: Some(Instant::now()),
                        };
                        if needs_attention {
                            st.force_page = Some(9);
                        }
                        let _ = req.respond(
                            tiny_http::Response::from_string(r#"{"ok":true}"#)
                                .with_header(json_header()),
                        );
                    }
                    Err(e) => {
                        let _ = req.respond(
                            tiny_http::Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                .with_status_code(400)
                                .with_header(json_header()),
                        );
                    }
                }
                continue;
            }

            if method == "POST" && url == "/rgb/game" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                match serde_json::from_str::<GameRgbPayload>(&body) {
                    Ok(p) => {
                        let mut st = shared.lock().unwrap();
                        st.game_rgb = Some(GameRgbOverride {
                            source: p.source,
                            color: RgbColor::new(p.r, p.g, p.b),
                            expires_at: Instant::now() + Duration::from_millis(p.ttl_ms),
                        });
                        let _ = req.respond(
                            tiny_http::Response::from_string(r#"{"ok":true}"#)
                                .with_header(json_header()),
                        );
                    }
                    Err(e) => {
                        let _ = req.respond(
                            tiny_http::Response::from_string(format!(r#"{{"error":"{e}"}}"#))
                                .with_status_code(400)
                                .with_header(json_header()),
                        );
                    }
                }
                continue;
            }

            let _ = req.respond(
                tiny_http::Response::from_string(r#"{"error":"not found"}"#)
                    .with_status_code(404)
                    .with_header(json_header()),
            );
        }
    });
}

fn json_header() -> tiny_http::Header {
    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..])
        .unwrap()
}

fn html_header() -> tiny_http::Header {
    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap()
}

fn bin_header() -> tiny_http::Header {
    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/octet-stream"[..]).unwrap()
}
