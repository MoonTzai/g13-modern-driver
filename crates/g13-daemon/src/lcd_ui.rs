//! Multi-page 160x43 monochrome LCD renderer with razor-sharp 12px CJK pixel font!
//! Pages (cycled via L1/L2 or Web Studio):
//! - Page 0: Dynamic Keymap HUD (supports Chinese labels, OW2 1:1 badge, Sky 3x5 Piano)
//! - Page 1: Universal Music Player + Real-time 20-Band WASAPI Audio Spectrum!
//! - Page 2: Almanac & Local Weather (Date, Local Clock, Lunar/Regional Calendar, Live Weather + 14x14 Icon)
//! - Page 3: System Monitor (CPU %, RAM %, NVIDIA GPU Temp/%, Live Net Down/Up, 60s CPU Sparkline)
//! - Page 4: Custom Market Ticker (Stocks, Gold, FX auto-rotating quotes)
//! - Page 5: Countdown Timer (default 5:00, Web-configurable, BD Start/Pause, L3 Reset, L4 +1m)
//! - Page 6: Bongo Cat + Today's Keystroke Counter & Live KPM
//! - Page 7: Live Clipboard Text Preview (latest snippets)
//! - Page 8: Live Joystick & Key Telemetry (visual stick crosshair + mode + ViGEm status)
//! - Page 9: AI Agent Status Interface (Antigravity/Codex/DSH hook + approval alert)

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
use crate::bongo_cat::{BongoPaw, BongoSnapshot};
use crate::calendar::{format_custom_calendar, LocalDateTime};
use crate::cjk_font::CjkFontRenderer;
use crate::clipboard::ClipboardSnapshot;
use crate::config::{AlmanacConfig, ProfileConfig};
use crate::lyrics::LyricsSnapshot;
use crate::market::MarketSnapshot;
use crate::media_smtc::MediaSnapshot;
use crate::snake::{SnakeGame, SnakePhase};
use crate::sys_monitor::SysMetrics;
use crate::timer::{TimerSnapshot, TimerState};
use crate::weather::{WeatherKind, WeatherSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LcdPage {
    KeymapHud = 0,
    MusicPlayer = 1,
    AlmanacWeather = 2,
    SysMonitor = 3,
    MarketTicker = 4,
    Timer = 5,
    BongoCat = 6,
    Clipboard = 7,
    Telemetry = 8,
    AgentStatus = 9,
    Snake = 10,
}

impl LcdPage {
    pub const COUNT: u8 = 11;

    pub fn from_u8(v: u8) -> Self {
        match v % Self::COUNT {
            0 => Self::KeymapHud,
            1 => Self::MusicPlayer,
            2 => Self::AlmanacWeather,
            3 => Self::SysMonitor,
            4 => Self::MarketTicker,
            5 => Self::Timer,
            6 => Self::BongoCat,
            7 => Self::Clipboard,
            8 => Self::Telemetry,
            9 => Self::AgentStatus,
            _ => Self::Snake,
        }
    }

    #[allow(dead_code)]
    pub fn next(self) -> Self {
        Self::from_u8((self as u8 + 1) % Self::COUNT)
    }

    #[allow(dead_code)]
    pub fn prev(self) -> Self {
        Self::from_u8((self as u8 + Self::COUNT - 1) % Self::COUNT)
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
    pub lyrics: &'a LyricsSnapshot,
    pub lyrics_mode: &'a str,
    pub hud_layout: &'a str,
    pub hud_lower_deck: bool,
    pub ui_lang: &'a str,
    pub sys: &'a SysMetrics,
    pub weather: &'a WeatherSnapshot,
    pub almanac_cfg: &'a AlmanacConfig,
    pub market: &'a MarketSnapshot,
    pub timer: &'a TimerSnapshot,
    pub bongo: &'a BongoSnapshot,
    pub clipboard: &'a ClipboardSnapshot,
    pub snake: &'a SnakeGame,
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
        LcdPage::MarketTicker => render_market_page(lcd, font, ctx),
        LcdPage::Timer => render_timer_page(lcd, ctx),
        LcdPage::BongoCat => render_bongo_page(lcd, ctx),
        LcdPage::Clipboard => render_clipboard_page(lcd, font, ctx),
        LcdPage::Telemetry => render_telemetry_page(lcd, ctx),
        LcdPage::AgentStatus => render_agent_page(lcd, font, ctx),
        LcdPage::Snake => render_snake_page(lcd, ctx),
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

    let time_txt = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let sub_txt = match media_title {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        _ => {
            let wd = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
                .get(st.wDayOfWeek as usize)
                .copied()
                .unwrap_or("");
            format!("Logitech G13 · {wd}")
        }
    };

    let clock_w = (time_txt.len() as i32) * 6;
    let sub_w = if sub_txt.is_ascii() {
        (sub_txt.len() as i32) * 5
    } else if let Some(ref mut f) = font {
        f.measure_width(&sub_txt)
    } else {
        48
    };
    let needs_marquee = sub_w > 156;
    let block_w = sub_w.max(clock_w).clamp(48, 156);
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
        triangle_wave(step, (160 - clock_w).max(1))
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
        JoystickMode::Mouse => "MOUS",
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

    let deck_tag = if ctx.hud_lower_deck { " 2/2" } else { "" };
    let left = format!(
        "{} [M{}:{}]{}",
        ctx.profile.name,
        ctx.active_layer + 1,
        layer_name,
        deck_tag
    );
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

    let upper_rows: [[Option<G13Key>; 7]; 2] = [
        [
            Some(G13Key::G1), Some(G13Key::G2), Some(G13Key::G3), Some(G13Key::G4),
            Some(G13Key::G5), Some(G13Key::G6), Some(G13Key::G7),
        ],
        [
            Some(G13Key::G8), Some(G13Key::G9), Some(G13Key::G10), Some(G13Key::G11),
            Some(G13Key::G12), Some(G13Key::G13), Some(G13Key::G14),
        ],
    ];
    let lower_rows: [[Option<G13Key>; 7]; 2] = [
        [
            Some(G13Key::G15), Some(G13Key::G16), Some(G13Key::G17), Some(G13Key::G18),
            Some(G13Key::G19), Some(G13Key::ThumbLeft), Some(G13Key::StickClick),
        ],
        [
            None, Some(G13Key::G20), Some(G13Key::G21), Some(G13Key::G22),
            None, Some(G13Key::ThumbDown), None,
        ],
    ];
    let rows = if ctx.hud_lower_deck { &lower_rows } else { &upper_rows };

    let is_en = ctx.ui_lang.eq_ignore_ascii_case("en");
    let resolve_label = |gkey: G13Key| -> &str {
        let raw = layer_cfg
            .and_then(|l| {
                l.labels
                    .get(gkey.name())
                    .or_else(|| l.keys.get(gkey.name()))
            })
            .map(|s| s.as_str())
            .unwrap_or_else(|| match gkey {
                G13Key::ThumbLeft => "T-L",
                G13Key::ThumbDown => "T-D",
                G13Key::StickClick => "STK",
                _ => gkey.name(),
            });
        translate_hud_label(raw, is_en)
    };

    if ctx.hud_layout.eq_ignore_ascii_case("compact") {
        // Alternate full-bleed shared-border 7x2 grid (22px inner width -> 2 CJK chars unclipped)
        let _ = Line::new(Point::new(0, 11), Point::new(159, 11))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
            .draw(lcd);
        let _ = Line::new(Point::new(0, 26), Point::new(159, 26))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
            .draw(lcd);
        let _ = Line::new(Point::new(0, 41), Point::new(159, 41))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
            .draw(lcd);
        for c in 1..7 {
            let vx = (c as i32) * 23 - 1;
            let _ = Line::new(Point::new(vx, 11), Point::new(vx, 41))
                .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
                .draw(lcd);
        }

        for (r, row) in rows.iter().enumerate() {
            for (c, slot) in row.iter().enumerate() {
                let Some(gkey) = *slot else { continue };
                let x = (c as i32) * 23;
                let y = 12 + (r as i32) * 15;
                let pressed = ctx.input.is_pressed(gkey);

                if pressed {
                    let _ = Rectangle::new(Point::new(x, y), Size::new(22, 14))
                        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                        .draw(lcd);
                }

                let raw_label = resolve_label(gkey);
                if raw_label.is_ascii() {
                    let lbl = truncate_ascii(raw_label, 4);
                    let tx = x + ((22 - (lbl.len() as i32 * 5)) / 2).max(1);
                    let _ = Text::new(
                        &lbl,
                        Point::new(tx, y + 10),
                        if pressed { style_off } else { style_on },
                    )
                    .draw(lcd);
                } else if let Some(ref mut f) = font {
                    f.draw_compact_in_cell(lcd, raw_label, x, y + 1, 22, !pressed);
                }
            }
        }
        return;
    }

    // Default "boxed" layout: classic individual keycap boxes, with CJK labels shifted 2px left
    // (or centered for 1 char) so both edges trim symmetrically without losing keycap visual clarity!
    for (r, row) in rows.iter().enumerate() {
        for (c, slot) in row.iter().enumerate() {
            let Some(gkey) = *slot else { continue };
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

            let raw_label = resolve_label(gkey);
            if raw_label.is_ascii() {
                let lbl = truncate_ascii(raw_label, 3);
                let tx = x + ((21 - (lbl.len() as i32 * 5)) / 2).max(2);
                let _ = Text::new(
                    &lbl,
                    Point::new(tx, y + 9),
                    if pressed { style_off } else { style_on },
                )
                .draw(lcd);
            } else if let Some(ref mut f) = font {
                let tw = f.measure_width(raw_label);
                let start_x = if tw <= 19 {
                    x + 1 + (19 - tw) / 2
                } else {
                    // Shift 2px left from previous `x + 2` -> balanced left/right trim inside 19px inner box
                    x
                };
                f.draw_text_clipped(lcd, raw_label, start_x, y + 1, x + 1, 19, !pressed);
            }
        }
    }
}

fn render_music_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    if !ctx.media.active {
        draw_header(lcd, "MEDIA & LYRICS", "IDLE");
        if let Some(ref mut f) = font {
            f.draw_text_clipped(lcd, "未检测到播放中的媒体", 16, 15, 2, 156, true);
        } else {
            let _ = Text::new("No active media player", Point::new(14, 22), style).draw(lcd);
        }
        let _ = Text::new("BD:Play L3:Prev L4:Next", Point::new(14, 38), style).draw(lcd);
        return;
    }

    // Row 1 (y=0..11, 12px): Play/Pause icon + REAL Chinese/English Song Title + MM:SS/MM:SS
    let _ = Rectangle::new(Point::new(0, 0), Size::new(160, 12))
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(lcd);

    if ctx.media.playing {
        // Crisp 4px-wide play triangle optically centered inside y=0..11 (y=2..9)
        let _ = Line::new(Point::new(2, 2), Point::new(2, 9))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(lcd);
        let _ = Line::new(Point::new(3, 3), Point::new(3, 8))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(lcd);
        let _ = Line::new(Point::new(4, 4), Point::new(4, 7))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(lcd);
        let _ = Line::new(Point::new(5, 5), Point::new(5, 6))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(lcd);
    } else {
        let _ = Rectangle::new(Point::new(2, 2), Size::new(2, 8))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
            .draw(lcd);
        let _ = Rectangle::new(Point::new(5, 2), Size::new(2, 8))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
            .draw(lcd);
    }

    let (pos_str, time_x, title_max_w) = if ctx.media.duration_sec > 0 {
        (
            format!(
                "{:02}:{:02}/{:02}:{:02}",
                ctx.media.position_sec / 60,
                ctx.media.position_sec % 60,
                ctx.media.duration_sec / 60,
                ctx.media.duration_sec % 60
            ),
            104,
            92,
        )
    } else {
        (
            format!(
                "{:02}:{:02}",
                ctx.media.position_sec / 60,
                ctx.media.position_sec % 60
            ),
            133,
            120,
        )
    };
    let inv_style = MonoTextStyle::new(&FONT_5X7, BinaryColor::Off);
    let _ = Text::new(&pos_str, Point::new(time_x, 9), inv_style).draw(lcd);

    let title_str = if ctx.media.title.trim().is_empty() {
        "未知曲目"
    } else {
        ctx.media.title.trim()
    };
    if let Some(ref mut f) = font {
        f.draw_marquee(lcd, title_str, 10, 0, title_max_w, ctx.tick, false);
    } else {
        let _ = Text::new(
            &truncate_ascii(title_str, (title_max_w / 5) as usize),
            Point::new(10, 9),
            inv_style,
        )
        .draw(lcd);
    }

    // Adaptive 2-Line Lyrics Zone (y=14..38, 25px -> two crisp 12px CJK rows, zero unnecessary scrolling!)
    let prv_lrc = ctx.lyrics.prev_line.trim();
    let cur_lrc = ctx.lyrics.current_line.trim();
    let nxt_lrc = ctx.lyrics.next_line.trim();
    let prev_current_mode = ctx.lyrics_mode.eq_ignore_ascii_case("prev_current");

    if ctx.lyrics.has_lyrics && (!cur_lrc.is_empty() || !nxt_lrc.is_empty()) {
        if let Some(ref mut f) = font {
            if cur_lrc.is_empty() {
                // Intro before first lyric line: show artist on row 2 + upcoming first line on row 3
                let artist = if ctx.media.artist.trim().is_empty() {
                    ctx.media.source_app.as_str()
                } else {
                    ctx.media.artist.trim()
                };
                f.draw_text_clipped(lcd, artist, 2, 14, 2, 156, true);
                f.draw_text_clipped(lcd, nxt_lrc, 2, 27, 2, 156, true);
            } else if f.measure_width(cur_lrc) <= 150 {
                if prev_current_mode {
                    // Mode B: Row 2 = previous lyric (or artist on first line), Row 3 = arrow + active lyric
                    let top_txt = if !prv_lrc.is_empty() {
                        prv_lrc
                    } else if !ctx.media.artist.trim().is_empty() {
                        ctx.media.artist.trim()
                    } else {
                        ""
                    };
                    if !top_txt.is_empty() {
                        f.draw_text_clipped(lcd, top_txt, 8, 14, 8, 150, true);
                    }
                    draw_lyric_arrow(lcd, 33);
                    f.draw_text_clipped(lcd, cur_lrc, 8, 27, 8, 150, true);
                } else {
                    // Mode A (default): Row 2 = arrow + active lyric, Row 3 = next lyric preview
                    draw_lyric_arrow(lcd, 20);
                    f.draw_text_clipped(lcd, cur_lrc, 8, 14, 8, 150, true);
                    if !nxt_lrc.is_empty() {
                        f.draw_text_clipped(lcd, nxt_lrc, 8, 27, 8, 150, true);
                    }
                }
            } else {
                // Long line (>12-13 chars): wrap cleanly across Row 2 + Row 3 aligned at x=8
                draw_lyric_arrow(lcd, 20);
                let (l1, l2) = split_two_lines(f, cur_lrc, 150);
                f.draw_text_clipped(lcd, l1, 8, 14, 8, 150, true);
                if !l2.is_empty() {
                    if f.measure_width(l2) <= 150 {
                        f.draw_text_clipped(lcd, l2, 8, 27, 8, 150, true);
                    } else {
                        f.draw_marquee(lcd, l2, 8, 27, 150, ctx.tick, true);
                    }
                }
            }
        } else {
            let _ = Text::new(&truncate_ascii(cur_lrc, 30), Point::new(2, 22), style).draw(lcd);
            let _ = Text::new(&truncate_ascii(nxt_lrc, 30), Point::new(2, 34), style).draw(lcd);
        }
    } else {
        // Instrumental / loading / no synced lyrics found
        let row2 = if ctx.media.artist.trim().is_empty() {
            ctx.media.source_app.as_str()
        } else {
            ctx.media.artist.trim()
        };
        let row3 = if ctx.lyrics.loading {
            "正在匹配同步歌词...".to_string()
        } else if ctx.media.source_app.is_empty() {
            "纯音乐 / 暂无同步歌词".to_string()
        } else {
            format!("{} · 暂无同步歌词", ctx.media.source_app)
        };
        if let Some(ref mut f) = font {
            f.draw_marquee(lcd, row2, 2, 14, 156, ctx.tick, true);
            f.draw_text_clipped(lcd, &row3, 2, 27, 2, 156, true);
        } else {
            let _ = Text::new(&truncate_ascii(row2, 30), Point::new(2, 22), style).draw(lcd);
            let _ = Text::new("No synced lyrics", Point::new(2, 34), style).draw(lcd);
        }
    }

    // Bottom (y=40..42, 3px): Sleek full-width progress bar
    let _ = Rectangle::new(Point::new(2, 40), Size::new(156, 3))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);
    if let Some(pct) = ctx.media.progress_percent() {
        let fill = ((pct as u32) * 154) / 100;
        if fill > 0 {
            let _ = Line::new(Point::new(3, 41), Point::new(3 + fill as i32 - 1, 41))
                .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
                .draw(lcd);
        }
    }
}

/// Sharp 5px-tall, 1px-tip right-pointing arrow optically centered on `center_y`.
fn draw_lyric_arrow(lcd: &mut LcdBuffer, center_y: usize) {
    lcd.set_pixel(2, center_y - 2, true);
    lcd.set_pixel(2, center_y - 1, true);
    lcd.set_pixel(2, center_y, true);
    lcd.set_pixel(2, center_y + 1, true);
    lcd.set_pixel(2, center_y + 2, true);
    lcd.set_pixel(3, center_y - 1, true);
    lcd.set_pixel(3, center_y, true);
    lcd.set_pixel(3, center_y + 1, true);
    lcd.set_pixel(4, center_y, true);
}

/// Split a UTF-8 lyric string cleanly into `(line1, line2)` so `line1` fits within `max_w` pixels,
/// preferring natural word/punctuation boundaries in the second half of `line1`.
fn split_two_lines<'a>(f: &mut CjkFontRenderer, text: &'a str, max_w: i32) -> (&'a str, &'a str) {
    let mut width = 0i32;
    let mut hard_split = text.len();
    let mut nice_split: Option<usize> = None;

    for (idx, ch) in text.char_indices() {
        let cw = f.glyph(ch).width as i32;
        if width + cw > max_w {
            hard_split = idx;
            break;
        }
        width += cw;
        let next_idx = idx + ch.len_utf8();
        if width >= (max_w / 2)
            && matches!(ch, ' ' | '，' | '。' | '、' | ',' | '.' | ';' | '；' | '!' | '！' | '?' | '？' | '—' | '-')
        {
            nice_split = Some(next_idx);
        }
    }

    let split_at = nice_split.unwrap_or(hard_split);
    let (l1, l2) = text.split_at(split_at);
    (l1.trim_end(), l2.trim_start())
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
    let right = match (ctx.sys.cpu_temp_c, ctx.sys.gpu_available) {
        (Some(ct), true) => format!("C:{ct} G:{}", ctx.sys.gpu_temp_c),
        (Some(ct), false) => format!("CPU {ct}C"),
        (None, true) => format!("GPU {:2}C", ctx.sys.gpu_temp_c),
        (None, false) => format!("CPU {:2}%", ctx.sys.cpu_percent),
    };
    draw_header(lcd, "SYS / TEMP / FAN", &right);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    // Left panel (x=2..92): CPU %/Temp, GPU %/Temp (or RAM), RAM + Fan RPM/%
    if let Some(ct) = ctx.sys.cpu_temp_c {
        let cpu_txt = format!("CPU:{:2}% {:2}C", ctx.sys.cpu_percent, ct);
        let _ = Text::new(&cpu_txt, Point::new(2, 18), style).draw(lcd);
        draw_mini_bar(lcd, 60, 13, 32, 5, ctx.sys.cpu_percent);
    } else {
        let cpu_txt = format!("CPU:{:3}%", ctx.sys.cpu_percent);
        let _ = Text::new(&cpu_txt, Point::new(2, 18), style).draw(lcd);
        draw_mini_bar(lcd, 44, 13, 48, 5, ctx.sys.cpu_percent);
    }

    if ctx.sys.gpu_available {
        let gpu_txt = format!("GPU:{:2}% {:2}C", ctx.sys.gpu_percent, ctx.sys.gpu_temp_c);
        let _ = Text::new(&gpu_txt, Point::new(2, 26), style).draw(lcd);
        draw_mini_bar(lcd, 60, 21, 32, 5, ctx.sys.gpu_percent);
    } else {
        let ram_txt = format!("RAM:{:3}%", ctx.sys.ram_percent);
        let _ = Text::new(&ram_txt, Point::new(2, 26), style).draw(lcd);
        draw_mini_bar(lcd, 44, 21, 48, 5, ctx.sys.ram_percent);
    }

    let row3_txt = if let Some(rpm) = ctx.sys.fan_rpm {
        format!("RAM:{:2}% F:{}", ctx.sys.ram_percent, rpm)
    } else if let Some(gfan) = ctx.sys.gpu_fan_pct {
        format!("RAM:{:2}% FAN:{:2}%", ctx.sys.ram_percent, gfan)
    } else {
        format!(
            "RAM:{:2}% {:.0}/{:.0}G",
            ctx.sys.ram_percent, ctx.sys.ram_used_gb, ctx.sys.ram_total_gb
        )
    };
    let _ = Text::new(&truncate_ascii(&row3_txt, 18), Point::new(2, 34), style).draw(lcd);

    // Bottom full-width row: Live Network Speed + RAM GB summary
    let net_txt = format!(
        "D:{} U:{}",
        format_net_speed(ctx.sys.net_down_kbps),
        format_net_speed(ctx.sys.net_up_kbps)
    );
    let _ = Text::new(&truncate_ascii(&net_txt, 20), Point::new(2, 42), style).draw(lcd);
    let gb_txt = format!("{:.0}/{:.0}G", ctx.sys.ram_used_gb, ctx.sys.ram_total_gb);
    let x = (158 - (gb_txt.len() as i32 * 5)).max(106);
    let _ = Text::new(&gb_txt, Point::new(x, 42), style).draw(lcd);

    // Right panel: 60-second CPU sparkline graph (x=96..158, y=12..34)
    let gx = 96i32;
    let gy = 12i32;
    let gw = 62i32;
    let gh = 22i32;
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

fn format_net_speed(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1}M", kbps / 1024.0)
    } else if kbps >= 10.0 {
        format!("{:.0}K", kbps)
    } else {
        format!("{:.1}K", kbps)
    }
}

fn render_market_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let quotes = &ctx.market.quotes;
    let total_pages = (quotes.len() + 1) / 2;
    let cur_sub = if total_pages > 1 {
        ((ctx.tick / 120) as usize) % total_pages
    } else {
        0
    };
    let right = if total_pages > 1 {
        format!("{}/{} {}", cur_sub + 1, total_pages, truncate_ascii(&ctx.market.updated_at, 5))
    } else if !ctx.market.updated_at.is_empty() {
        ctx.market.updated_at.clone()
    } else {
        "SYNC...".into()
    };
    draw_header(lcd, "MARKET TICKER", &right);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    if quotes.is_empty() {
        if let Some(ref mut f) = font {
            f.draw_text_clipped(lcd, "正在拉取自选行情...", 18, 15, 2, 156, true);
        } else {
            let _ = Text::new("Loading market quotes...", Point::new(14, 22), style).draw(lcd);
        }
        let _ = Text::new("BD/L4:Refresh  Web:Edit", Point::new(18, 39), style).draw(lcd);
        return;
    }

    let start_idx = cur_sub * 2;
    for row in 0..2 {
        let Some(q) = quotes.get(start_idx + row) else {
            break;
        };
        let row_y = 12 + (row as i32) * 15;
        if let Some(ref mut f) = font {
            f.draw_text_clipped(lcd, &q.label, 2, row_y, 2, 58, true);
        } else {
            let _ = Text::new(&truncate_ascii(&q.label, 10), Point::new(2, row_y + 9), style).draw(lcd);
        }

        let val_txt = if q.ok {
            let p_str = if q.price >= 1000.0 {
                format!("{:.1}", q.price)
            } else if q.price >= 10.0 {
                format!("{:.2}", q.price)
            } else {
                format!("{:.3}", q.price)
            };
            format!("{:>8} {:+.2}%", p_str, q.change_pct)
        } else {
            "  ERR / RETRY".into()
        };
        let tx = (158 - (val_txt.len() as i32 * 5)).max(62);
        let _ = Text::new(&val_txt, Point::new(tx, row_y + 9), style).draw(lcd);
    }
}

fn render_timer_page(lcd: &mut LcdBuffer, ctx: &RenderContext<'_>) {
    let badge = match ctx.timer.state {
        TimerState::Idle => "IDLE",
        TimerState::Running => "RUN",
        TimerState::Paused => "PAUSE",
        TimerState::Finished => "DONE!",
    };
    draw_header(lcd, "COUNTDOWN TIMER", badge);

    let rem = ctx.timer.remaining_secs;
    let time_str = if rem >= 3600 {
        format!("{}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60)
    } else {
        format!("{:02}:{:02}", rem / 60, rem % 60)
    };

    // Render crisp 2x-scaled 5x7 digits centered (12px per char -> 5 chars = 60px wide, 14px tall)
    draw_big_digits_centered(lcd, &time_str, 12);

    // Progress bar (y=29..33)
    draw_mini_bar(lcd, 10, 29, 140, 5, ctx.timer.progress_percent);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    let hint = if ctx.timer.state == TimerState::Finished {
        "TIME'S UP!  BD:Dismiss"
    } else {
        "BD:Go/Stop L3:Rst L4:+1m"
    };
    let hx = ((160 - (hint.len() as i32 * 5)) / 2).max(2);
    let _ = Text::new(hint, Point::new(hx, 42), style).draw(lcd);

    if ctx.timer.state == TimerState::Finished && ((ctx.tick / 12) % 2 == 1) {
        lcd.invert();
    }
}

/// Crisp 2x-scaled 5x7 pixel font for digits `0-9` and `:` (10x14px per glyph, 12px stride).
fn draw_big_digits_centered(lcd: &mut LcdBuffer, text: &str, top_y: usize) {
    let stride = 12usize;
    let total_w = text.len() * stride;
    let start_x = (160usize.saturating_sub(total_w)) / 2;

    for (idx, ch) in text.chars().enumerate() {
        let rows: [&str; 7] = match ch {
            '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
            '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
            '2' => [".###.", "#...#", "....#", "..##.", ".#...", "#....", "#####"],
            '3' => [".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###."],
            '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
            '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
            '6' => [".###.", "#....", "####.", "#...#", "#...#", "#...#", ".###."],
            '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
            '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
            '9' => [".###.", "#...#", "#...#", ".####", "....#", "#...#", ".###."],
            ':' => [".....", "..#..", "..#..", ".....", "..#..", "..#..", "....."],
            _ =>   [".....", ".....", ".....", ".....", ".....", ".....", "....."],
        };
        let ox = start_x + idx * stride;
        for (ry, line) in rows.iter().enumerate() {
            for (rx, b) in line.bytes().enumerate() {
                if b == b'#' {
                    let px = ox + rx * 2;
                    let py = top_y + ry * 2;
                    lcd.set_pixel(px, py, true);
                    lcd.set_pixel(px + 1, py, true);
                    lcd.set_pixel(px, py + 1, true);
                    lcd.set_pixel(px + 1, py + 1, true);
                }
            }
        }
    }
}

fn render_bongo_page(lcd: &mut LcdBuffer, ctx: &RenderContext<'_>) {
    let right = format!("{} KPM", ctx.bongo.kpm);
    draw_header(lcd, "BONGO CAT", &right);

    draw_bongo_cat_sprite(lcd, 6, 13, ctx.bongo.paw);

    let style_big = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let style_sm = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);

    let today_txt = format!("KEYS: {}", ctx.bongo.today_count);
    let kpm_txt = format!("KPM : {}", ctx.bongo.kpm);
    let _ = Text::new(&today_txt, Point::new(66, 21), style_big).draw(lcd);
    let _ = Text::new(&kpm_txt, Point::new(66, 31), style_sm).draw(lcd);

    // Live typing speed bar (0..300 KPM)
    let pct = ((ctx.bongo.kpm.min(300) * 100) / 300) as u8;
    draw_mini_bar(lcd, 66, 35, 90, 6, pct);
}

/// Cute 52x28 monochrome pixel-art Bongo Cat with 3 live typing frames (Idle / Left / Right)!
fn draw_bongo_cat_sprite(lcd: &mut LcdBuffer, ox: usize, oy: usize, paw: BongoPaw) {
    let head_and_body: [&str; 26] = [
        "............##.............##.......................",
        "...........####...........####......................",
        "..........##..##.........##..##.....................",
        "..........#....###########....#.....................",
        ".........#.....................#....................",
        "........#.......................#...................",
        "........#....##...........##....#...................",
        ".......#.....##...........##.....#..................",
        ".......#.........................#..................",
        ".......#..........#...#..........#..................",
        ".......#...........#.#...........#..................",
        "......#...........................#.................",
        "......#...........................#.................",
        ".....#.............................#................",
        ".....#.............................#................",
        "....#...............................#...............",
        "....#...............................#...............",
        "....................................................",
        "....................................................",
        "....................................................",
        "####################################################",
        "##................................................##",
        "##......##############################............##",
        "##......#..#..#..#..#..#..#..#..#..#.#............##",
        "##......##############################............##",
        "####################################################",
    ];
    for (y, row) in head_and_body.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                lcd.set_pixel(ox + x, oy + y, true);
            }
        }
    }

    // Draw paws according to typing animation frame!
    let left_paw_up = paw == BongoPaw::Right;
    let right_paw_up = paw == BongoPaw::Left;

    // Left paw
    if left_paw_up {
        draw_paw_up(lcd, ox + 5, oy + 11);
    } else {
        draw_paw_down(lcd, ox + 7, oy + 17, paw == BongoPaw::Left);
    }

    // Right paw
    if right_paw_up {
        draw_paw_up(lcd, ox + 36, oy + 11);
    } else {
        draw_paw_down(lcd, ox + 34, oy + 17, paw == BongoPaw::Right);
    }
}

fn draw_paw_up(lcd: &mut LcdBuffer, ox: usize, oy: usize) {
    let pat = [
        "..####..",
        ".######.",
        ".##..##.",
        ".######.",
        "..####..",
    ];
    for (y, row) in pat.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                lcd.set_pixel(ox + x, oy + y, true);
            }
        }
    }
}

fn draw_paw_down(lcd: &mut LcdBuffer, ox: usize, oy: usize, slap: bool) {
    let pat = [
        ".######.",
        "########",
        "########",
        ".######.",
    ];
    for (y, row) in pat.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                lcd.set_pixel(ox + x, oy + y, true);
            }
        }
    }
    if slap {
        // Little energetic slap sparks!
        lcd.set_pixel(ox.saturating_sub(2), oy.saturating_sub(2), true);
        lcd.set_pixel(ox.saturating_sub(1), oy.saturating_sub(1), true);
        lcd.set_pixel(ox + 9, oy.saturating_sub(2), true);
        lcd.set_pixel(ox + 8, oy.saturating_sub(1), true);
    }
}

fn render_clipboard_page(
    lcd: &mut LcdBuffer,
    font: &mut Option<CjkFontRenderer>,
    ctx: &RenderContext<'_>,
) {
    let right = if let Some(top) = ctx.clipboard.items.first() {
        format!("{}c {}", top.char_count, truncate_ascii(&top.copied_at, 5))
    } else {
        "EMPTY".into()
    };
    draw_header(lcd, "CLIPBOARD", &right);

    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    if ctx.clipboard.items.is_empty() {
        if let Some(ref mut f) = font {
            f.draw_text_clipped(lcd, "剪贴板暂无文本内容", 22, 15, 2, 156, true);
        } else {
            let _ = Text::new("Clipboard is empty", Point::new(32, 22), style).draw(lcd);
        }
        let _ = Text::new("Copy any text to preview", Point::new(20, 38), style).draw(lcd);
        return;
    }

    let line1 = format!("1: {}", ctx.clipboard.items[0].preview);
    let line2 = if let Some(second) = ctx.clipboard.items.get(1) {
        format!("2: {}", second.preview)
    } else {
        format!(
            "复制于 {} · 共 {} 字",
            ctx.clipboard.items[0].copied_at, ctx.clipboard.items[0].char_count
        )
    };

    if let Some(ref mut f) = font {
        f.draw_marquee(lcd, &line1, 2, 12, 156, ctx.tick, true);
        f.draw_marquee(lcd, &line2, 2, 27, 156, ctx.tick, true);
    } else {
        let _ = Text::new(&truncate_ascii(&line1, 30), Point::new(2, 21), style).draw(lcd);
        let _ = Text::new(&truncate_ascii(&line2, 30), Point::new(2, 35), style).draw(lcd);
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

fn render_snake_page(lcd: &mut LcdBuffer, ctx: &RenderContext<'_>) {
    let g = ctx.snake;
    let left = format!("SNAKE [{}]", g.speed.label());
    let right = format!("S:{} HI:{}", g.score, g.high_score);
    draw_header(lcd, &left, &right);

    // Outer arena border (x=1..158, y=10..42 -> 52x10 grid of 3x3 cells inside x=2..157, y=11..40)
    let _ = Rectangle::new(Point::new(1, 10), Size::new(158, 32))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(lcd);

    // Draw blinking food as a hollow 3x3 plus/diamond so it pops against solid snake segments
    let fx = 2 + g.food.0 * 3;
    let fy = 11 + g.food.1 * 3;
    let blink_on = (ctx.tick / 5) % 2 == 0;
    if blink_on {
        lcd.set_pixel(fx + 1, fy, true);
        lcd.set_pixel(fx, fy + 1, true);
        lcd.set_pixel(fx + 2, fy + 1, true);
        lcd.set_pixel(fx + 1, fy + 2, true);
    } else {
        lcd.set_pixel(fx + 1, fy + 1, true);
    }

    // Draw snake body (solid 3x3 head, subtly notched 3x3 body segments for crisp retro readability)
    for (idx, &(gx, gy)) in g.body.iter().enumerate() {
        let px = 2 + gx * 3;
        let py = 11 + gy * 3;
        let _ = Rectangle::new(Point::new(px as i32, py as i32), Size::new(3, 3))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(lcd);
        if idx > 0 {
            // Subtle center hollow dot makes body segments easy to distinguish when coiled
            if idx % 2 == 1 {
                lcd.set_pixel(px + 1, py + 1, false);
            }
        }
    }

    // Overlay prompt for Idle / Paused / Game Over
    let style = MonoTextStyle::new(&FONT_5X7, BinaryColor::On);
    let banner = match g.phase {
        SnakePhase::Idle => Some("STICK:Move BD:Start L4:Spd"),
        SnakePhase::Paused => Some("PAUSED  BD:Resume L3:Reset"),
        SnakePhase::GameOver => Some("GAME OVER! BD:Retry L3:Rst"),
        SnakePhase::Playing => None,
    };
    if let Some(msg) = banner {
        let bw = (msg.len() as i32 * 5) + 8;
        let bx = ((160 - bw) / 2).max(4);
        let _ = Rectangle::new(Point::new(bx, 20), Size::new(bw as u32, 11))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
            .draw(lcd);
        let _ = Rectangle::new(Point::new(bx, 20), Size::new(bw as u32, 11))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
            .draw(lcd);
        let _ = Text::new(msg, Point::new(bx + 4, 28), style).draw(lcd);
    }
}

fn translate_hud_label(lbl: &str, is_en: bool) -> &str {
    if !is_en {
        return lbl;
    }
    match lbl {
        "剪贴" => "CLP",
        "查找" => "FND",
        "保存" => "SAV",
        "截图" => "SNP",
        "语音" => "VOC",
        "桌面" => "DSK",
        "全选" => "ALL",
        "复制" => "CPY",
        "粘贴" => "PST",
        "撤销" => "UND",
        "重做" => "RDO",
        "纯粘" => "TXT",
        "退格" => "BS",
        "刷新" => "REF",
        "新页" => "NEW",
        "恢复" => "REO",
        "左页" => "PRV",
        "右页" => "NXT",
        "缩小" => "Z-",
        "放大" => "Z+",
        "后退" => "BCK",
        "回顶" => "TOP",
        "前进" => "FWD",
        "最小" => "MIN",
        "左屏" => "SNL",
        "最大" => "MAX",
        "右屏" => "SNR",
        "关页" => "CLS",
        "锁屏" => "LCK",
        "音-" => "V-",
        "静音" => "MUT",
        "音+" => "V+",
        "上曲" => "PRV",
        "播放" => "PLY",
        "下曲" => "NXT",
        "任务" => "TSK",
        "文件" => "FIL",
        "设置" => "SET",
        other => other,
    }
}

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    s.chars()
        .map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' })
        .take(max_chars)
        .collect()
}
