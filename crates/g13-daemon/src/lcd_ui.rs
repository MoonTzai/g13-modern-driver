//! Multi-page 160x43 monochrome LCD renderer with razor-sharp 12px CJK pixel font!
//! Pages (cycled via L1/L2 or Web Studio):
//! - Page 0: Dynamic Keymap HUD (supports Chinese labels, OW2 1:1 badge, Sky 3x5 Piano)
//! - Page 1: Universal Music Player (Windows SMTC — NetEase/QQ/Spotify/Bilibili/Edge/PotPlayer!)
//! - Page 2: Almanac & Local Weather (Date, Local Clock, Lunar/Regional Calendar, Live Weather + 14x14 Icon)
//! - Page 3: System Monitor (CPU % + 60s rolling sparkline graph + RAM GB/%)
//! - Page 4: Live Joystick & Key Telemetry (visual stick crosshair + mode + ViGEm status)
//! - Page 5: AI Agent Status Interface (Antigravity/Codex/DSH hook + approval alert)

use embedded_graphics::{
    mono_font::{ascii::FONT_5X7, ascii::FONT_6X10, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Circle, Line, PrimitiveStyle, Rectangle},
    text::Text,
};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use g13_core::{G13Key, InputState, JoystickMode, LcdBuffer, RgbColor};

use crate::agent_server::{AgentRunState, AgentStatus};
use crate::calendar::{format_custom_calendar, LocalDateTime};
use crate::cjk_font::CjkFontRenderer;
use crate::config::{AlmanacConfig, ProfileConfig};
use crate::media_smtc::MediaSnapshot;
use crate::sys_monitor::SysMetrics;
use crate::weather::{WeatherKind, WeatherSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LcdPage {
    KeymapHud = 0,
    MusicPlayer = 1,
    AlmanacWeather = 2,
    SysMonitor = 3,
    Telemetry = 4,
    AgentStatus = 5,
}

impl LcdPage {
    pub fn from_u8(v: u8) -> Self {
        match v % 6 {
            0 => Self::KeymapHud,
            1 => Self::MusicPlayer,
            2 => Self::AlmanacWeather,
            3 => Self::SysMonitor,
            4 => Self::Telemetry,
            _ => Self::AgentStatus,
        }
    }

    pub fn next(self) -> Self {
        Self::from_u8((self as u8 + 1) % 6)
    }

    pub fn prev(self) -> Self {
        Self::from_u8((self as u8 + 5) % 6)
    }
}

pub struct RenderContext<'a> {
    pub page: LcdPage,
    pub profile: &'a ProfileConfig,
    pub active_layer: u8,
    pub joy_mode: JoystickMode,
    pub input: InputState,
    pub rgb: RgbColor,
    pub agent: &'a AgentStatus,
    pub media: &'a MediaSnapshot,
    pub sys: &'a SysMetrics,
    pub weather: &'a WeatherSnapshot,
    pub almanac_cfg: &'a AlmanacConfig,
    pub vigem_active: bool,
    pub mode_tag: &'a str,
    pub tick: u64,
}

pub fn render_lcd(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    lcd.clear_all(false);

    match ctx.page {
        LcdPage::KeymapHud => render_keymap_hud(lcd, font, ctx),
        LcdPage::MusicPlayer => render_music_page(lcd, font, ctx),
        LcdPage::AlmanacWeather => render_almanac_page(lcd, font, ctx),
        LcdPage::SysMonitor => render_sys_page(lcd, ctx),
        LcdPage::Telemetry => render_telemetry_page(lcd, ctx),
        LcdPage::AgentStatus => render_agent_page(lcd, font, ctx),
    }
}

/// Anti-burn-in drifting minimal clock screensaver (zero static borders or fixed pixels).
/// Gently bounces across the full 160x43 panel so every LCD pixel rests evenly,
/// rendering Chinese/Unicode song titles crisply via `CjkFontRenderer`.
pub fn render_screensaver(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    tick: u64,
    media_title: Option<&str>,
) {
    lcd.clear_all(false);
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };

    let time_txt = format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond);
    let sub_txt = match media_title {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        _ => format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay),
    };

    let sub_w = if sub_txt.is_ascii() {
        (sub_txt.len() as i32) * 5
    } else if let Some(ref mut f) = font {
        f.measure_width(&sub_txt)
    } else {
        48
    };
    let needs_marquee = sub_w > 156;
    let block_w = sub_w.clamp(48, 156);
    let block_h = if sub_txt.is_ascii() { 20 } else { 24 };

    // Smooth triangle-wave bounce across screen (moves ~1px every 6 ticks = 5px/s)
    let step = (tick / 6) as i32;
    let max_x = (160 - block_w).max(1);
    let max_y = (43 - block_h).max(1);
    let bx = if needs_marquee { 2 } else { triangle_wave(step, max_x) };
    let by = triangle_wave(step / 2, max_y);

    let big = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let small = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    let clock_x = if needs_marquee {
        triangle_wave(step, (160 - 50).max(1))
    } else {
        bx
    };
    let _ = Text::new(&time_txt, Point::new(clock_x, by + 9), big).draw(lcd);
    if sub_txt.is_ascii() {
        let _ = Text::new(&sub_txt, Point::new(bx, by + 19), small).draw(lcd);
    } else if let Some(ref mut f) = font {
        if needs_marquee {
            f.draw_marquee(lcd, &sub_txt, 2, by + 12, 156, tick, true);
        } else {
            f.draw_text_clipped(lcd, &sub_txt, bx, by + 12, 0, 160, true);
        }
    }
}

fn triangle_wave(step: i32, span: i32) -> i32 {
    let period = span * 2;
    let m = step.rem_euclid(period);
    if m <= span { m } else { period - m }
}

fn draw_header(lcd: &mut LcdBuffer, left: &str, right: &str) {
    let _ = Rectangle::new(Point::new(0, 0), Size::new(160, 10))
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(lcd);

    let inv_style = MonoTextStyle::new(&FONT_5X7, BinaryColor::Off);
    let _ = Text::new(&truncate_ascii(left, 22), Point::new(2, 7), inv_style).draw(lcd);

    let right_clean = truncate_ascii(right, 10);
    let right_x = (158i32 - (right_clean.len() as i32 * 5)).max(90);
    let _ = Text::new(&right_clean, Point::new(right_x, 7), inv_style).draw(lcd);
}

fn joy_tag(mode: JoystickMode) -> &'static str {
    match mode {
        JoystickMode::Digital8Way => "WASD",
        JoystickMode::AnalogXInput => "XINL",
        JoystickMode::AnalogXInputRight => "XINR",
        JoystickMode::AnalogShuttle => "SHTL",
        JoystickMode::Disabled => "OFF",
    }
}

fn render_keymap_hud(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let layer_name = ctx
        .profile
        .layers
        .get(ctx.active_layer as usize)
        .map(|l| l.name.as_str())
        .unwrap_or("BASE");

    let left = format!("{} [M{}:{}]", ctx.profile.name, ctx.active_layer + 1, layer_name);
    let right = if ctx.profile.pure_one_to_one {
        format!("1:1 {}", joy_tag(ctx.joy_mode))
    } else {
        format!("{} {}", ctx.mode_tag, joy_tag(ctx.joy_mode))
    };
    draw_header(lcd, &left, &right);

    let style_on = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    let style_off = MonoTextStyle::new(&FONT_5X7, BinaryColor::Off);

    let layer_cfg = ctx
        .profile
        .layers
        .get(ctx.active_layer as usize)
        .or_else(|| ctx.profile.layers.first());

    // Dedicated centered 3x5 Piano HUD (all 15 Sky instrument keys visible at once!)
    if layer_name.eq_ignore_ascii_case("PIANO") {
        let piano_rows: [[G13Key; 5]; 3] = [
            [G13Key::G2, G13Key::G3, G13Key::G4, G13Key::G5, G13Key::G6],
            [G13Key::G9, G13Key::G10, G13Key::G11, G13Key::G12, G13Key::G13],
            [G13Key::G15, G13Key::G16, G13Key::G17, G13Key::G18, G13Key::G19],
        ];
        for (r, row) in piano_rows.iter().enumerate() {
            for (c, &gkey) in row.iter().enumerate() {
                let x = 15 + (c as i32) * 26;
                let y = 11 + (r as i32) * 10;
                let pressed = ctx.input.is_pressed(gkey);
                let rect = Rectangle::new(Point::new(x, y), Size::new(24, 9));
                if pressed {
                    let _ = rect
                        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                        .draw(lcd);
                } else {
                    let _ = rect
                        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
                        .draw(lcd);
                }
                let raw_label = layer_cfg
                    .and_then(|l| l.labels.get(gkey.name()).or_else(|| l.keys.get(gkey.name())))
                    .map(|s| s.as_str())
                    .unwrap_or_else(|| gkey.name());
                let lbl = truncate_ascii(raw_label, 3);
                let tx = x + ((24 - (lbl.len() as i32 * 5)) / 2).max(2);
                let _ = Text::new(
                    &lbl,
                    Point::new(tx, y + 7),
                    if pressed { style_off } else { style_on },
                )
                .draw(lcd);
            }
        }
        return;
    }

    let row_keys: [[G13Key; 7]; 2] = [
        [
            G13Key::G1, G13Key::G2, G13Key::G3, G13Key::G4, G13Key::G5, G13Key::G6, G13Key::G7,
        ],
        [
            G13Key::G8, G13Key::G9, G13Key::G10, G13Key::G11, G13Key::G12, G13Key::G13, G13Key::G14,
        ],
    ];

    for (r, row) in row_keys.iter().enumerate() {
        for (c, &gkey) in row.iter().enumerate() {
            let x = 2 + (c as i32) * 22;
            let y = 13 + (r as i32) * 14;
            let pressed = ctx.input.is_pressed(gkey);

            let rect = Rectangle::new(Point::new(x, y), Size::new(21, 13));
            if pressed {
                let _ = rect
                    .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                    .draw(lcd);
            } else {
                let _ = rect
                    .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
                    .draw(lcd);
            }

            let raw_label = layer_cfg
                .and_then(|l| {
                    l.labels
                        .get(gkey.name())
                        .or_else(|| l.keys.get(gkey.name()))
                })
                .map(|s| s.as_str())
                .unwrap_or_else(|| gkey.name());

            if raw_label.is_ascii() {
                let lbl = truncate_ascii(raw_label, 3);
                let _ = Text::new(
                    &lbl,
                    Point::new(x + 2, y + 9),
                    if pressed { style_off } else { style_on },
                )
                .draw(lcd);
            } else if let Some(ref mut f) = font {
                // Draw up to 1-2 crisp Chinese characters inside the cell!
                f.draw_text_clipped(lcd, raw_label, x + 2, y + 1, x + 1, 19, !pressed);
            }
        }
    }
}

fn render_music_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let status_tag = if !ctx.media.active {
        "IDLE"
    } else if ctx.media.playing {
        "PLAY"
    } else {
        "PAUSE"
    };
    draw_header(lcd, "MEDIA SMTC", status_tag);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    if !ctx.media.active {
        if let Some(ref mut f) = font {
            f.draw_text_clipped(lcd, "未检测到播放中的媒体", 16, 15, 2, 156, true);
        } else {
            let _ = Text::new("No active media player", Point::new(14, 22), style).draw(lcd);
        }
        let _ = Text::new("BD:Play L3:Prev L4:Next", Point::new(14, 38), style).draw(lcd);
        return;
    }

    // Play/Pause icon on left (x=3..11, y=14..22)
    if ctx.media.playing {
        for i in 0..5 {
            let _ = Line::new(Point::new(3 + i, 14 + i), Point::new(3 + i, 22 - i))
                .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
                .draw(lcd);
        }
    } else {
        let _ = Rectangle::new(Point::new(3, 14), Size::new(2, 9))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(lcd);
        let _ = Rectangle::new(Point::new(7, 14), Size::new(2, 9))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(lcd);
    }

    // Song title (12px crisp CJK scrolling marquee!)
    if let Some(ref mut f) = font {
        f.draw_marquee(lcd, &ctx.media.title, 13, 12, 145, ctx.tick, true);
        let sub = if ctx.media.artist.is_empty() {
            ctx.media.source_app.clone()
        } else {
            format!("{} - {}", ctx.media.artist, ctx.media.source_app)
        };
        f.draw_marquee(lcd, &sub, 2, 24, 156, ctx.tick, true);
    } else {
        let _ = Text::new(&truncate_ascii(&ctx.media.title, 26), Point::new(13, 21), style).draw(lcd);
        let _ = Text::new(&truncate_ascii(&ctx.media.artist, 28), Point::new(2, 31), style).draw(lcd);
    }

    // Timeline progress bar + mm:ss at bottom (y=36..42)
    let time_str = format!(
        "{:02}:{:02}/{:02}:{:02}",
        ctx.media.position_sec / 60,
        ctx.media.position_sec % 60,
        ctx.media.duration_sec / 60,
        ctx.media.duration_sec % 60
    );
    let _ = Text::new(&time_str, Point::new(2, 42), style).draw(lcd);

    let bar_x = 64;
    let bar_w = 94u32;
    let _ = Rectangle::new(Point::new(bar_x, 37), Size::new(bar_w, 5))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);
    if let Some(pct) = ctx.media.progress_percent() {
        let fill = ((pct as u32) * (bar_w - 2)) / 100;
        if fill > 0 {
            let _ = Rectangle::new(Point::new(bar_x + 1, 38), Size::new(fill, 3))
                .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                .draw(lcd);
        }
    }
}

fn render_almanac_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let w = ctx.weather;
    let dt = LocalDateTime::now_with_offset(w.utc_offset_seconds);
    let header_left = dt.date_ascii();
    let header_right = if w.ready {
        format!(
            "{:.0}..{:.0}C {}%",
            w.temp_min_c.round(),
            w.temp_max_c.round(),
            w.humidity
        )
    } else if ctx.almanac_cfg.configured {
        "SYNCING...".into()
    } else {
        "SET LOC".into()
    };
    draw_header(lcd, &header_left, &header_right);

    // Clean vertical divider between Clock/Temp column (left) and City/Lunar column (right)
    let _ = Line::new(Point::new(54, 11), Point::new(54, 41))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);

    let big_style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let small_style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    // Left top: crisp local live clock HH:MM:SS
    let _ = Text::new(&dt.time_ascii(), Point::new(3, 21), big_style).draw(lcd);

    // Left bottom: 14x14 hand-crafted pixel weather icon + live temperature
    draw_weather_icon(lcd, 3, 26, w.weather_kind);
    let temp_str = if w.ready {
        format!("{:.0}C", w.temp_c.round())
    } else {
        "--C".into()
    };
    let _ = Text::new(&temp_str, Point::new(21, 36), big_style).draw(lcd);

    // Right column (x=57..158, 101px wide):
    // Line 1: City + Weather condition (or setup prompt)
    // Line 2: Lunar / Regional Custom Calendar (auto-adapted by country_code or user selection)
    let cal_line = format_custom_calendar(
        &dt,
        &ctx.almanac_cfg.calendar_mode,
        if w.ready {
            &w.country_code
        } else {
            &ctx.almanac_cfg.country_code
        },
    );

    let line1 = if w.ready {
        format!("{} · {} {:.0}℃", w.city, w.weather_zh, w.temp_c.round())
    } else if !ctx.almanac_cfg.configured {
        "未设位置(去网页定位)".into()
    } else if w.last_error.is_some() {
        format!("{} · 网络重试中", ctx.almanac_cfg.city)
    } else {
        format!("{} · 获取天气中", ctx.almanac_cfg.city)
    };

    if let Some(ref mut f) = font {
        f.draw_marquee(lcd, &line1, 57, 12, 101, ctx.tick, true);
        f.draw_marquee(lcd, &cal_line, 57, 27, 101, ctx.tick, true);
    } else {
        let _ = Text::new(&truncate_ascii(&line1, 19), Point::new(57, 21), small_style).draw(lcd);
        let _ = Text::new(&truncate_ascii(&cal_line, 19), Point::new(57, 35), small_style).draw(lcd);
    }
}

/// Crisp 14x14 monochrome pixel weather icons crafted for the 160x43 G13 LCD.
fn draw_weather_icon(lcd: &mut LcdBuffer, ox: usize, oy: usize, kind: WeatherKind) {
    let bitmap: [&str; 14] = match kind {
        WeatherKind::Clear => [
            "......#.......",
            ".#....#....#..",
            "..#.......#...",
            "....#####.....",
            "...#######....",
            "...#######....",
            "##.#######.##.",
            "...#######....",
            "...#######....",
            "....#####.....",
            "..#.......#...",
            ".#....#....#..",
            "......#.......",
            "..............",
        ],
        WeatherKind::PartlyCloudy => [
            "...#..........",
            ".#.###.#......",
            "..#####.......",
            "#.#####.......",
            "..###..####...",
            ".....#######..",
            "....#########.",
            "..###########.",
            ".############.",
            ".############.",
            "..##########..",
            "..............",
            "..............",
            "..............",
        ],
        WeatherKind::Cloudy => [
            "..............",
            "..............",
            ".....####.....",
            "...########...",
            "..##########..",
            ".############.",
            "##############",
            "##############",
            "##############",
            ".############.",
            "..............",
            "..............",
            "..............",
            "..............",
        ],
        WeatherKind::Fog => [
            "..............",
            "....#####.....",
            "..#########...",
            ".###########..",
            "..............",
            ".############.",
            "..............",
            "..###########.",
            "..............",
            ".###########..",
            "..............",
            "...########...",
            "..............",
            "..............",
        ],
        WeatherKind::Rain => [
            "....#####.....",
            "..#########...",
            ".###########..",
            "#############.",
            "#############.",
            ".###########..",
            "..............",
            "..#...#...#...",
            ".#...#...#....",
            "..............",
            "...#...#...#..",
            "..#...#...#...",
            "..............",
            "..............",
        ],
        WeatherKind::Snow => [
            "......#.......",
            "..#...#...#...",
            "...#..#..#....",
            "....#####.....",
            "..#########...",
            "####.###.####.",
            "....#####.....",
            "..#########...",
            "....#####.....",
            "...#..#..#....",
            "..#...#...#...",
            "......#.......",
            "..............",
            "..............",
        ],
        WeatherKind::Storm => [
            "....#####.....",
            "..#########...",
            ".###########..",
            "#############.",
            ".###########..",
            "......###.....",
            ".....###......",
            "....#####.....",
            ".......##.....",
            "......##......",
            ".....##.......",
            "....#.........",
            "..............",
            "..............",
        ],
        WeatherKind::Unknown => [
            "..............",
            "....#####.....",
            "...##...##....",
            "........##....",
            ".......##.....",
            "......##......",
            "......##......",
            "..............",
            "......##......",
            "......##......",
            "..............",
            "..............",
            "..............",
            "..............",
        ],
    };

    for (y, row) in bitmap.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                lcd.set_pixel(ox + x, oy + y, true);
            }
        }
    }
}

fn render_sys_page(lcd: &mut LcdBuffer, ctx: &RenderContext<'_>) {
    let right = format!("CPU {:2}%", ctx.sys.cpu_percent);
    draw_header(lcd, "SYSTEM MONITOR", &right);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    // Left panel: CPU & RAM bars
    let cpu_txt = format!("CPU:{:3}%", ctx.sys.cpu_percent);
    let ram_txt = format!("RAM:{:3}%", ctx.sys.ram_percent);
    let gb_txt = format!("{:.1}/{:.0}G", ctx.sys.ram_used_gb, ctx.sys.ram_total_gb);

    let _ = Text::new(&cpu_txt, Point::new(2, 19), style).draw(lcd);
    draw_mini_bar(lcd, 2, 21, 56, 4, ctx.sys.cpu_percent);

    let _ = Text::new(&ram_txt, Point::new(2, 33), style).draw(lcd);
    draw_mini_bar(lcd, 2, 35, 56, 4, ctx.sys.ram_percent);
    let _ = Text::new(&gb_txt, Point::new(62, 41), style).draw(lcd);

    // Right panel: 60-second CPU sparkline graph (x=64..157, y=13..34)
    let gx = 64i32;
    let gy = 13i32;
    let gw = 94i32;
    let gh = 21i32;
    let _ = Rectangle::new(Point::new(gx, gy), Size::new(gw as u32, gh as u32))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);

    let hist = &ctx.sys.cpu_history;
    if hist.len() >= 2 {
        let count = hist.len().min((gw - 2) as usize);
        let start = hist.len() - count;
        for i in 0..count {
            let val = hist[start + i] as i32;
            let bar_h = ((val * (gh - 3)) / 100).max(1);
            let px = gx + gw - 2 - (count - 1 - i) as i32;
            let _ = Line::new(
                Point::new(px, gy + gh - 2),
                Point::new(px, gy + gh - 2 - bar_h),
            )
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
            .draw(lcd);
        }
    }
}

fn draw_mini_bar(lcd: &mut LcdBuffer, x: i32, y: i32, w: u32, h: u32, pct: u8) {
    let _ = Rectangle::new(Point::new(x, y), Size::new(w, h))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);
    let fill = ((pct.min(100) as u32) * w.saturating_sub(2)) / 100;
    if fill > 0 {
        let _ = Rectangle::new(Point::new(x + 1, y + 1), Size::new(fill, h.saturating_sub(2)))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(lcd);
    }
}

fn render_telemetry_page(lcd: &mut LcdBuffer, ctx: &RenderContext<'_>) {
    let right = if ctx.vigem_active { "X360 ON" } else { ctx.mode_tag };
    draw_header(lcd, "G13 TELEMETRY", right);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    let box_x = 4;
    let box_y = 13;
    let _ = Rectangle::new(Point::new(box_x, box_y), Size::new(26, 26))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);
    let _ = Line::new(Point::new(box_x + 13, box_y), Point::new(box_x + 13, box_y + 25))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);
    let _ = Line::new(Point::new(box_x, box_y + 13), Point::new(box_x + 25, box_y + 13))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);

    let dot_x = box_x + 2 + ((ctx.input.joy_x as i32) * 20 / 255);
    let dot_y = box_y + 2 + ((ctx.input.joy_y as i32) * 20 / 255);
    let _ = Circle::new(Point::new(dot_x, dot_y), 3)
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(lcd);

    let joy_txt = format!(
        "JOY:{:3},{:3} [{}]",
        ctx.input.joy_x,
        ctx.input.joy_y,
        joy_tag(ctx.joy_mode)
    );
    let _ = Text::new(&joy_txt, Point::new(35, 20), style).draw(lcd);

    let mut pressed_names = Vec::new();
    for k in G13Key::ALL {
        if ctx.input.is_pressed(k) {
            pressed_names.push(k.name());
            if pressed_names.len() >= 4 {
                break;
            }
        }
    }
    let key_txt = if pressed_names.is_empty() {
        "KEY: (none)".to_string()
    } else {
        format!("KEY: {}", pressed_names.join("+"))
    };
    let _ = Text::new(&truncate_ascii(&key_txt, 24), Point::new(35, 30), style).draw(lcd);

    let rgb_txt = format!("RGB:{},{},{} L4:Calib", ctx.rgb.r, ctx.rgb.g, ctx.rgb.b);
    let _ = Text::new(&truncate_ascii(&rgb_txt, 24), Point::new(35, 40), style).draw(lcd);
}

fn render_agent_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let badge = match ctx.agent.state {
        AgentRunState::Idle => "IDLE",
        AgentRunState::Thinking => "THINK",
        AgentRunState::Tool => "TOOL",
        AgentRunState::Approval => "APPROVE!",
        AgentRunState::Done => "DONE",
        AgentRunState::Error => "ERROR!",
    };
    let header_l = format!("AI: {}", truncate_ascii(&ctx.agent.source, 12));
    draw_header(lcd, &header_l, badge);

    let body_style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    if let Some(ref mut f) = font {
        f.draw_marquee(lcd, &ctx.agent.title, 2, 12, 156, ctx.tick, true);
        f.draw_marquee(lcd, &ctx.agent.detail, 2, 24, 156, ctx.tick, true);
    } else {
        let _ = Text::new(&truncate_ascii(&ctx.agent.title, 30), Point::new(2, 21), body_style).draw(lcd);
        let _ = Text::new(&truncate_ascii(&ctx.agent.detail, 30), Point::new(2, 31), body_style).draw(lcd);
    }

    if let Some(pct) = ctx.agent.progress {
        draw_mini_bar(lcd, 2, 36, 156, 5, pct);
    } else {
        let _ = Text::new("API http://127.0.0.1:19130", Point::new(2, 41), body_style).draw(lcd);
    }

    if ctx.agent.state == AgentRunState::Approval && ((ctx.tick / 15) % 2 == 1) {
        lcd.invert();
    }
}

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    s.chars()
        .map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' })
        .take(max_chars)
        .collect()
}
