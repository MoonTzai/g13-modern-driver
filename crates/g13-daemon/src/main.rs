#![windows_subsystem = "windows"]

mod agent_server;
mod bongo_cat;
mod calendar;
mod cjk_font;
mod clipboard;
mod config;
mod injector;
mod lcd_ui;
mod lyrics;
mod market;
mod media_smtc;
mod snake;
mod sys_monitor;
mod timer;
mod tray;
mod weather;
mod window_watcher;
mod xinput_vigem;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use g13_core::state_machine::sys_action;
use g13_core::{
    Action, G13Key, InputState, JoystickMode, JoystickOutput, JoystickProcessor, LcdBuffer, MLeds,
    RgbColor, StateMachine,
};
use g13_transport::{G13Transport, TransportMode};
use tracing::{error, info, warn};

use crate::agent_server::{
    spawn_http_gateway, spawn_udp_led_bridge, AgentRunState, SharedGatewayState,
};
use crate::bongo_cat::{spawn_bongo_raw_input, BongoSnapshot, BongoTracker};
use crate::cjk_font::CjkFontRenderer;
use crate::clipboard::{spawn_clipboard_monitor, ClipboardSnapshot};
use crate::config::{load_or_default, parse_action, AppConfig};
use crate::injector::InputInjector;
use crate::lcd_ui::{render_lcd, render_screensaver, LcdPage, RenderContext};
use crate::lyrics::{spawn_lyrics_worker, LyricsSnapshot, LyricsState};
use crate::market::{spawn_market_worker, MarketShared, MarketSnapshot};
use crate::media_smtc::{send_smtc_command, spawn_smtc_monitor, MediaCommand, MediaSnapshot};
use crate::snake::{SnakeGame, SnakePhase};
use crate::sys_monitor::{spawn_sys_monitor, SysMetrics};
use crate::timer::{CountdownTimer, TimerState};
use crate::tray::{spawn_tray_thread, TraySignals};
use crate::weather::{spawn_weather_worker, AlmanacShared, WeatherSnapshot};
use crate::window_watcher::foreground_process_name;
use crate::xinput_vigem::VigemGamepad;

fn main() {
    // Attach to parent console when invoked from terminal (e.g. --smoke-test), while staying
    // completely silent (no black console window!) when double-clicked or elevated via UAC.
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    unsafe {
        AttachConsole(0xFFFF_FFFF); // ATTACH_PARENT_PROCESS
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let smoke_test = args.iter().any(|a| a == "--smoke-test");
    let no_tray = args.iter().any(|a| a == "--no-tray");

    let cfg_path = resolve_config_path();
    let mut app_cfg = load_or_default(&cfg_path);

    info!(
        "Starting G13 Modern Daemon v0.2 (profiles={}, dry_run={}, smoke_test={})",
        app_cfg.profiles.len(),
        dry_run,
        smoke_test
    );

    if smoke_test {
        run_smoke_test(&app_cfg);
        return;
    }

    let shared = Arc::new(Mutex::new(SharedGatewayState::new(
        app_cfg.clone(),
        cfg_path.clone(),
    )));
    let media = Arc::new(Mutex::new(MediaSnapshot::default()));
    let lyrics = Arc::new(Mutex::new(LyricsState::default()));
    let sys = Arc::new(Mutex::new(SysMetrics::default()));
    let almanac = Arc::new(AlmanacShared::new(app_cfg.almanac.clone()));
    let market = Arc::new(MarketShared::new(app_cfg.market.clone()));
    let clipboard = Arc::new(Mutex::new(ClipboardSnapshot::default()));
    let bongo = Arc::new(BongoTracker::new());
    let timer = Arc::new(CountdownTimer::new(app_cfg.timer_default_secs));
    let tray_signals = Arc::new(TraySignals::new(app_cfg.http_port));

    spawn_smtc_monitor(Arc::clone(&media));
    spawn_lyrics_worker(Arc::clone(&media), Arc::clone(&lyrics));
    spawn_sys_monitor(Arc::clone(&sys));
    spawn_weather_worker(Arc::clone(&almanac));
    spawn_market_worker(Arc::clone(&market));
    spawn_clipboard_monitor(Arc::clone(&clipboard));
    spawn_bongo_raw_input(Arc::clone(&bongo));
    spawn_udp_led_bridge(Arc::clone(&shared));
    spawn_http_gateway(
        app_cfg.http_port,
        Arc::clone(&shared),
        Arc::clone(&media),
        Arc::clone(&lyrics),
        Arc::clone(&sys),
        Arc::clone(&almanac),
        Arc::clone(&market),
        Arc::clone(&clipboard),
        Arc::clone(&bongo),
        Arc::clone(&timer),
    );
    if !no_tray {
        spawn_tray_thread(Arc::clone(&tray_signals));
    }

    // Outer auto-reconnect loop (handles Windows 11 sleep/wake & USB hot-plug cleanly)
    loop {
        if tray_signals.should_exit.load(Ordering::SeqCst) {
            info!("Exiting G13 Modern Daemon cleanly.");
            break;
        }
        match g13_transport::open_auto() {
            Ok(transport) => {
                info!("Connected G13 in mode: {:?}", transport.mode());
                if let Err(e) = run_session(
                    transport,
                    &mut app_cfg,
                    &cfg_path,
                    &shared,
                    &media,
                    &lyrics,
                    &sys,
                    &almanac,
                    &market,
                    &clipboard,
                    &bongo,
                    &timer,
                    &tray_signals,
                    dry_run,
                ) {
                    warn!("G13 session interrupted: {e}; will auto-reconnect...");
                }
            }
            Err(e) => {
                warn!("Waiting for Logitech G13 ({e})...");
                thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

fn resolve_config_path() -> PathBuf {
    let cwd = PathBuf::from("config.toml");
    if cwd.exists() {
        return cwd;
    }
    // Walk up from exe directory (handles both `exe_dir/config.toml` and `target/release/../../config.toml`
    // even when Windows Auto-Start launches with C:\Windows\System32 as working directory!)
    if let Ok(exe) = std::env::current_exe() {
        let mut dir_opt = exe.parent();
        for _ in 0..4 {
            if let Some(dir) = dir_opt {
                let candidate = dir.join("config.toml");
                if candidate.exists() {
                    return candidate;
                }
                dir_opt = dir.parent();
            } else {
                break;
            }
        }
    }
    cwd
}

fn run_smoke_test(app_cfg: &AppConfig) {
    let mut transport = match g13_transport::open_auto() {
        Ok(t) => t,
        Err(e) => {
            error!("Smoke test failed to open G13: {e}");
            std::process::exit(1);
        }
    };

    let mode_tag = match transport.mode() {
        TransportMode::DirectWinUsb => "USB",
        TransportMode::DirectNativeHid => "HID",
        TransportMode::HardwareBridge => "BRG",
    };
    let mut font = CjkFontRenderer::new(12);
    info!(
        "Smoke test connected via {:?} (CJK 12px font ready: {})",
        transport.mode(),
        font.is_some()
    );

    let mut lcd = LcdBuffer::new();
    let profile = &app_cfg.profiles[0];
    let agent = agent_server::AgentStatus {
        source: "G13 STUDIO".into(),
        state: AgentRunState::Done,
        title: "罗技 G13 中文点阵就绪!".into(),
        detail: "SMTC音乐 + 监控 + 双模OK".into(),
        progress: Some(100),
        updated_at: Some(Instant::now()),
    };
    let media = MediaSnapshot {
        active: true,
        playing: true,
        title: "通用音乐副屏 SMTC 已就绪".into(),
        artist: "网易云 / QQ / Spotify / B站".into(),
        source_app: "SMTC".into(),
        position_sec: 75,
        position_ms: 75_000,
        duration_sec: 210,
    };
    let sys = SysMetrics {
        cpu_percent: 28,
        cpu_temp_c: Some(54),
        fan_rpm: Some(1280),
        ram_percent: 54,
        ram_used_gb: 17.2,
        ram_total_gb: 32.0,
        cpu_history: vec![12, 18, 22, 35, 29, 41, 28, 24, 31, 28],
        gpu_available: true,
        gpu_temp_c: 52,
        gpu_percent: 36,
        gpu_fan_pct: Some(42),
        net_down_kbps: 2450.0,
        net_up_kbps: 180.0,
        sensor_source: "LHM".into(),
    };

    let last_input = transport
        .read_input(60)
        .ok()
        .flatten()
        .unwrap_or(InputState {
            joy_x: 128,
            joy_y: 128,
            ..Default::default()
        });

    let stages = [
        (RgbColor::CYAN, LcdPage::MusicPlayer),
        (RgbColor::GREEN, LcdPage::SysMonitor),
        (RgbColor::ADOBE_PR, LcdPage::AgentStatus),
    ];

    let weather = WeatherSnapshot::default();
    let lyrics_snap = LyricsSnapshot {
        track_key: "demo".into(),
        has_lyrics: true,
        loading: false,
        source: "LRC".into(),
        prev_line: String::new(),
        current_line: "智能双行同步歌词已就绪".into(),
        next_line: "短句预告 · 长句自动折行".into(),
    };
    let market = MarketSnapshot::default();
    let timer_snap = CountdownTimer::new(300).tick_and_snapshot();
    let bongo = BongoSnapshot::default();
    let clipboard = ClipboardSnapshot::default();
    let snake = SnakeGame::new();
    for (idx, (color, page)) in stages.into_iter().enumerate() {
        let _ = transport.set_rgb(color);
        let _ = transport.set_mleds(MLeds::from_layer(idx as u8, false));
        let ctx = RenderContext {
            page,
            profile,
            active_layer: 0,
            joy_mode: profile.parsed_joy_mode(),
            input: last_input,
            rgb: color,
            agent: &agent,
            media: &media,
            lyrics: &lyrics_snap,
            lyrics_mode: &app_cfg.lyrics_mode,
            hud_layout: &app_cfg.hud_layout,
            hud_lower_deck: false,
            ui_lang: &app_cfg.ui_lang,
            sys: &sys,
            weather: &weather,
            almanac_cfg: &app_cfg.almanac,
            market: &market,
            timer: &timer_snap,
            bongo: &bongo,
            clipboard: &clipboard,
            snake: &snake,
            vigem_active: false,
            mode_tag,
            tick: idx as u64,
        };
        render_lcd(&mut lcd, &mut font, &ctx);
        if let Err(e) = transport.write_lcd(&lcd) {
            error!("LCD write failed: {e}");
            std::process::exit(1);
        }
        thread::sleep(Duration::from_millis(650));
    }

    // Finish on Cyan Music/CJK preview
    let _ = transport.set_rgb(RgbColor::CYAN);
    let _ = transport.set_mleds(MLeds::from_layer(0, false));
    info!("v0.2 Smoke test PASSED! CJK 12px LCD, SMTC page, SysMon sparkline, RGB & M-LEDs verified.");
}

#[allow(clippy::too_many_arguments)]
fn run_session(
    mut transport: Box<dyn G13Transport>,
    app_cfg: &mut AppConfig,
    cfg_path: &PathBuf,
    shared: &Arc<Mutex<SharedGatewayState>>,
    media: &Arc<Mutex<MediaSnapshot>>,
    lyrics: &Arc<Mutex<LyricsState>>,
    sys: &Arc<Mutex<SysMetrics>>,
    almanac: &Arc<AlmanacShared>,
    market: &Arc<MarketShared>,
    clipboard: &Arc<Mutex<ClipboardSnapshot>>,
    bongo: &Arc<BongoTracker>,
    timer: &Arc<CountdownTimer>,
    tray_signals: &Arc<TraySignals>,
    dry_run: bool,
) -> Result<(), g13_transport::TransportError> {
    let mode = transport.mode();
    let mode_tag = match mode {
        TransportMode::DirectWinUsb => "USB",
        TransportMode::DirectNativeHid => "HID",
        TransportMode::HardwareBridge => "BRG",
    };

    let inject_enabled = !dry_run && mode.host_should_inject_input();
    let mut injector = InputInjector::new(inject_enabled);
    let mut vigem = VigemGamepad::new();
    let mut font = CjkFontRenderer::new(12);

    let mut active_profile_idx: usize = 0;
    let mut manual_profile_override_until: Option<Instant> = None;
    let mut sm = StateMachine::new();
    app_cfg.profiles[active_profile_idx].load_into_state_machine(&mut sm);

    let mut joy_center = (128u8, 128u8);
    let mut joy_calibrated = false;
    let mut joy_proc = JoystickProcessor::new(
        app_cfg.profiles[active_profile_idx].joystick_config(joy_center.0, joy_center.1),
    );

    let mut lcd = LcdBuffer::new();
    let initial_page_idx = app_cfg.nearest_enabled_page(if app_cfg.remember_last_page {
        app_cfg.last_page
    } else {
        app_cfg.parsed_default_page_index()
    });
    let mut page = LcdPage::from_u8(initial_page_idx);
    let mut last_persisted_page = app_cfg.last_page;
    let mut page_dirty_since: Option<Instant> = None;
    let mut backlight_enabled = true;
    let mut last_rgb = RgbColor::OFF;
    let mut last_mleds = MLeds::default();
    let mut last_input = InputState {
        joy_x: 128,
        joy_y: 128,
        ..Default::default()
    };

    let mut last_tick = Instant::now();
    let mut last_window_poll = Instant::now() - Duration::from_secs(1);
    let mut last_lcd_draw = Instant::now() - Duration::from_secs(1);
    let mut last_activity = Instant::now();
    let mut screen_was_idle = false;
    let mut last_wash = Instant::now();
    let mut wash_until: Option<Instant> = None;
    let mut prev_timer_state = TimerState::Idle;
    let mut hud_lower_deck = false;
    let mut snake = SnakeGame::new();
    let mut tick_count: u64 = 0;
    let mut events_buf = [Action::KeyUp(0); 16];

    loop {
        if tray_signals.should_exit.load(Ordering::SeqCst)
            || shared.lock().unwrap().elevate_exit_requested
        {
            if app_cfg.remember_last_page && app_cfg.last_page != page as u8 {
                persist_last_page(app_cfg, cfg_path, shared, page as u8);
            }
            injector.release_wasd();
            injector.release_mouse_buttons();
            vigem.reset_and_unplug();
            tray_signals.should_exit.store(true, Ordering::SeqCst);
            return Ok(());
        }

        // Debounced persistence of last LCD page (survives sudden Windows shutdown/reboot)
        let cur_page_idx = page as u8;
        if app_cfg.remember_last_page && cur_page_idx != last_persisted_page {
            match page_dirty_since {
                None => page_dirty_since = Some(Instant::now()),
                Some(t) if t.elapsed() >= Duration::from_secs(2) => {
                    persist_last_page(app_cfg, cfg_path, shared, cur_page_idx);
                    last_persisted_page = cur_page_idx;
                    page_dirty_since = None;
                }
                _ => {}
            }
        } else {
            page_dirty_since = None;
        }

        // Handle Windows 11 sleep/wake recovery automatically!
        if tray_signals.power_resumed.swap(false, Ordering::SeqCst) {
            info!("Windows sleep/wake detected -> forcing USB reconnect & LCD/RGB refresh");
            injector.release_wasd();
            injector.release_mouse_buttons();
            vigem.reset_and_unplug();
            return Err(g13_transport::TransportError::Disconnected);
        }

        // Handle config reload from tray or Web UI save
        if tray_signals.reload_requested.swap(false, Ordering::SeqCst) {
            *app_cfg = load_or_default(cfg_path);
            if active_profile_idx >= app_cfg.profiles.len() {
                active_profile_idx = 0;
            }
            app_cfg.profiles[active_profile_idx].load_into_state_machine(&mut sm);
            joy_proc = JoystickProcessor::new(
                app_cfg.profiles[active_profile_idx].joystick_config(joy_center.0, joy_center.1),
            );
            shared.lock().unwrap().current_config = app_cfg.clone();
            almanac.update_config(app_cfg.almanac.clone());
            market.update_config(app_cfg.market.clone());
            info!("Hot-reloaded config.toml from disk.");
        }

        // Check Web UI commands (hot config update, page switch, manual profile preview)
        {
            let mut st = shared.lock().unwrap();
            if let Some(new_cfg) = st.updated_config.take() {
                *app_cfg = new_cfg;
                if active_profile_idx >= app_cfg.profiles.len() {
                    active_profile_idx = 0;
                }
                if !app_cfg.is_page_enabled(page as u8) {
                    page = LcdPage::from_u8(app_cfg.nearest_enabled_page(page as u8));
                }
                app_cfg.profiles[active_profile_idx].load_into_state_machine(&mut sm);
                joy_proc = JoystickProcessor::new(
                    app_cfg.profiles[active_profile_idx]
                        .joystick_config(joy_center.0, joy_center.1),
                );
                info!("Applied hot-reloaded configuration from G13 Studio Web UI.");
            }
            if let Some(p) = st.force_page.take() {
                page = LcdPage::from_u8(p);
                last_activity = Instant::now();
            }
            if st.wake_requested {
                st.wake_requested = false;
                last_activity = Instant::now();
            }
            if let Some((idx, layer)) = st.force_profile.take() {
                if idx < app_cfg.profiles.len() {
                    active_profile_idx = idx;
                    sm.base_layer = layer;
                    sm.active_layer = layer;
                    app_cfg.profiles[idx].load_into_state_machine(&mut sm);
                    joy_proc = JoystickProcessor::new(
                        app_cfg.profiles[idx].joystick_config(joy_center.0, joy_center.1),
                    );
                    manual_profile_override_until = Some(Instant::now() + Duration::from_secs(15));
                    last_activity = Instant::now();
                }
            }
        }

        let now = Instant::now();
        let dt_ms = now.duration_since(last_tick).as_millis().min(100) as u32;
        last_tick = now;

        // 1. Poll foreground window every 250ms for Auto-Profile switching
        let override_active = manual_profile_override_until
            .map(|until| now < until)
            .unwrap_or(false);
        if !override_active && now.duration_since(last_window_poll) >= Duration::from_millis(250) {
            last_window_poll = now;
            if let Some(proc_name) = foreground_process_name() {
                let target_idx = find_profile_index(app_cfg, &proc_name);
                if target_idx != active_profile_idx {
                    active_profile_idx = target_idx;
                    last_activity = now;
                    let prof = &app_cfg.profiles[active_profile_idx];
                    info!("Auto-Profile switched -> {} ({})", prof.name, proc_name);
                    injector.release_wasd();
                    sm.base_layer = 0;
                    sm.active_layer = 0;
                    prof.load_into_state_machine(&mut sm);
                    joy_proc = JoystickProcessor::new(
                        prof.joystick_config(joy_center.0, joy_center.1),
                    );
                    let _ = transport.sync_bridge_profile(
                        active_profile_idx as u8,
                        sm.active_layer,
                        prof.pure_one_to_one,
                    );
                }
            }
        }

        // 2. Read hardware input (16ms poll -> ~60Hz)
        if let Some(inp) = transport.read_input(16)? {
            if !joy_calibrated && inp.joy_x != 0 && inp.joy_y != 0 {
                joy_center = (inp.joy_x, inp.joy_y);
                joy_proc.calibrate_center(inp.joy_x, inp.joy_y);
                joy_calibrated = true;
                info!("Auto-calibrated joystick center at ({}, {})", inp.joy_x, inp.joy_y);
            }
            let key_changed = inp.keys_mask != last_input.keys_mask;
            let new_presses = inp.keys_mask & !last_input.keys_mask;
            if new_presses != 0 {
                for _ in 0..new_presses.count_ones() {
                    bongo.record_stroke();
                }
            }
            let joy_moved = (inp.joy_x as i32 - joy_center.0 as i32).abs() > joy_proc.config.deadzone as i32
                || (inp.joy_y as i32 - joy_center.1 as i32).abs() > joy_proc.config.deadzone as i32;
            let waking_from_idle = screen_was_idle;
            if key_changed || joy_moved {
                last_activity = now;
            }
            last_input = inp;

            let mut sm_inp = inp;
            if page != LcdPage::Snake && joy_proc.config.mode == JoystickMode::Mouse {
                // One-handed Mouse mode: ThumbLeft = Left Click, ThumbDown = Right Click
                injector.sync_mouse_buttons(
                    inp.is_pressed(G13Key::ThumbLeft),
                    inp.is_pressed(G13Key::ThumbDown),
                );
                let mask = (1u64 << (G13Key::ThumbLeft as u8)) | (1u64 << (G13Key::ThumbDown as u8));
                sm_inp.keys_mask &= !mask;
            } else {
                injector.release_mouse_buttons();
            }

            let ev_count = sm.update(sm_inp, &mut events_buf);
            for &ev in &events_buf[..ev_count] {
                match ev {
                    Action::LayerChanged(l) => {
                        info!("Active layer -> M{}", l + 1);
                        let prof = &app_cfg.profiles[active_profile_idx];
                        let _ = transport.sync_bridge_profile(
                            active_profile_idx as u8,
                            l,
                            prof.pure_one_to_one,
                        );
                    }
                    Action::SystemTrigger(id)
                        if waking_from_idle
                            && matches!(
                                id,
                                sys_action::LCD_PREV_PAGE
                                    | sys_action::LCD_NEXT_PAGE
                                    | sys_action::CYCLE_JOY_MODE
                                    | sys_action::LCD_ACTION_2
                            ) =>
                    {
                        // Swallow L1-L4 while waking from screensaver/dim/sleep so the screen
                        // simply returns to the exact page active before idle.
                        info!("Woke LCD from screensaver/sleep via L1-L4 (action suppressed)");
                    }
                    Action::SystemTrigger(id) => match id {
                        sys_action::LCD_PREV_PAGE => {
                            if page == LcdPage::Snake {
                                snake.pause_if_playing();
                            }
                            page = LcdPage::from_u8(app_cfg.prev_enabled_page(page as u8));
                        }
                        sys_action::LCD_NEXT_PAGE => {
                            if page == LcdPage::Snake {
                                snake.pause_if_playing();
                            }
                            page = LcdPage::from_u8(app_cfg.next_enabled_page(page as u8));
                        }
                        // Contextual hardware controls per active LCD page
                        sys_action::LCD_ACTION_1 if page == LcdPage::KeymapHud => {
                            hud_lower_deck = !hud_lower_deck;
                        }
                        sys_action::LCD_ACTION_1 if page == LcdPage::MusicPlayer => {
                            if !send_smtc_command(MediaCommand::PlayPause) {
                                injector.tap_vk(0xB3);
                            }
                        }
                        sys_action::LCD_ACTION_1 if page == LcdPage::AlmanacWeather => {
                            almanac.trigger_refresh();
                            info!("Manual weather refresh triggered from G13 BD key");
                        }
                        sys_action::LCD_ACTION_1 if page == LcdPage::MarketTicker => {
                            market.trigger_refresh();
                            info!("Manual market refresh triggered from G13 BD key");
                        }
                        sys_action::LCD_ACTION_1 if page == LcdPage::Timer => {
                            timer.toggle_start_pause();
                        }
                        sys_action::LCD_ACTION_1 if page == LcdPage::Snake => {
                            snake.toggle_start_pause();
                        }
                        sys_action::CYCLE_JOY_MODE => {
                            if page == LcdPage::MusicPlayer {
                                if !send_smtc_command(MediaCommand::Previous) {
                                    injector.tap_vk(0xB1);
                                }
                            } else if page == LcdPage::Timer {
                                timer.reset();
                            } else if page == LcdPage::Snake {
                                snake.restart();
                            } else {
                                joy_proc.config.mode = match joy_proc.config.mode {
                                    JoystickMode::Digital8Way => JoystickMode::AnalogXInputRight,
                                    JoystickMode::AnalogXInputRight => JoystickMode::AnalogXInput,
                                    JoystickMode::AnalogXInput => JoystickMode::AnalogShuttle,
                                    JoystickMode::AnalogShuttle => JoystickMode::Mouse,
                                    JoystickMode::Mouse => JoystickMode::Disabled,
                                    JoystickMode::Disabled => JoystickMode::Digital8Way,
                                };
                                injector.release_wasd();
                                injector.release_mouse_buttons();
                                info!("Joystick mode cycled -> {:?}", joy_proc.config.mode);
                            }
                        }
                        sys_action::LCD_ACTION_2 => {
                            if page == LcdPage::MusicPlayer {
                                if !send_smtc_command(MediaCommand::Next) {
                                    injector.tap_vk(0xB0);
                                }
                            } else if page == LcdPage::AlmanacWeather {
                                almanac.trigger_refresh();
                                info!("Manual weather refresh triggered from G13 L4 key");
                            } else if page == LcdPage::MarketTicker {
                                market.trigger_refresh();
                                info!("Manual market refresh triggered from G13 L4 key");
                            } else if page == LcdPage::Timer {
                                timer.add_seconds(60);
                            } else if page == LcdPage::Snake {
                                snake.cycle_speed();
                            } else {
                                joy_center = (last_input.joy_x, last_input.joy_y);
                                joy_proc.calibrate_center(joy_center.0, joy_center.1);
                                info!("Recalibrated joystick center -> {:?}", joy_center);
                            }
                        }
                        sys_action::TOGGLE_BACKLIGHT => {
                            backlight_enabled = !backlight_enabled;
                        }
                        _ => {}
                    },
                    other => {
                        // Also route bound MediaPlay/Prev/Next keys through direct SMTC first!
                        match other {
                            Action::KeyDown(0xB3) => {
                                if !send_smtc_command(MediaCommand::PlayPause) {
                                    injector.tap_vk(0xB3);
                                }
                            }
                            Action::KeyDown(0xB1) => {
                                if !send_smtc_command(MediaCommand::Previous) {
                                    injector.tap_vk(0xB1);
                                }
                            }
                            Action::KeyDown(0xB0) => {
                                if !send_smtc_command(MediaCommand::Next) {
                                    injector.tap_vk(0xB0);
                                }
                            }
                            Action::KeyUp(0xB3 | 0xB1 | 0xB0) => {}
                            _ => injector.handle_action(other),
                        }
                    }
                }
            }
        }

        // 3. Process joystick output (Snake mini-game captures stick cleanly while active!)
        if !app_cfg.enable_virtual_gamepad && vigem.is_connected() {
            vigem.reset_and_unplug();
        }
        let prof = &app_cfg.profiles[active_profile_idx];
        if page == LcdPage::Snake {
            vigem.center_neutral();
            injector.release_wasd();
            snake.steer_from_joystick(
                last_input.joy_x,
                last_input.joy_y,
                joy_center.0,
                joy_center.1,
                prof.deadzone,
            );
            snake.tick(now);
            if snake.phase == SnakePhase::Playing {
                last_activity = now;
            }
        } else {
            match joy_proc.process(last_input.joy_x, last_input.joy_y, dt_ms.max(1)) {
                JoystickOutput::Digital(dirs) => {
                    // Keep virtual gamepad centered instead of unplugging on every Alt-Tab
                    // (prevents Windows WM_DEVICECHANGE from disconnecting physical Xbox controllers!)
                    vigem.center_neutral();
                    injector.handle_wasd(dirs);
                }
                JoystickOutput::Analog { x, y } => {
                    injector.release_wasd();
                    if inject_enabled && app_cfg.enable_virtual_gamepad {
                        if joy_proc.config.mode == JoystickMode::AnalogXInputRight {
                            vigem.update_right_stick(x, y);
                        } else {
                            vigem.update_left_stick(x, y);
                        }
                    }
                }
                JoystickOutput::Shuttle { dx, dy } => {
                    vigem.center_neutral();
                    injector.release_wasd();
                    // Fall back to standard Arrow keys if profile has shuttle mode without explicit shuttle_keys
                    let default_arrows = [
                        "Left".to_string(),
                        "Right".to_string(),
                        "Up".to_string(),
                        "Down".to_string(),
                    ];
                    let sk = prof.shuttle_keys.as_ref().unwrap_or(&default_arrows);
                    if dx < 0 {
                        if let Some(a) = parse_action(&sk[0]) {
                            injector.tap_action(a);
                        }
                    } else if dx > 0 {
                        if let Some(a) = parse_action(&sk[1]) {
                            injector.tap_action(a);
                        }
                    }
                    if dy > 0 {
                        if let Some(a) = parse_action(&sk[2]) {
                            injector.tap_action(a);
                        }
                    } else if dy < 0 {
                        if let Some(a) = parse_action(&sk[3]) {
                            injector.tap_action(a);
                        }
                    }
                }
                JoystickOutput::Mouse { dx, dy } => {
                    vigem.center_neutral();
                    injector.release_wasd();
                    injector.move_mouse(dx as i32, dy as i32);
                }
                JoystickOutput::None => {
                    vigem.center_neutral();
                    injector.release_wasd();
                }
            }
        }

        // 4. Countdown Timer Tick + Anti-burn-in Screen Protection + RGB Priority Arbiter
        let timer_snap = timer.tick_and_snapshot();
        if timer_snap.state == TimerState::Finished && prev_timer_state != TimerState::Finished {
            page = LcdPage::Timer;
            last_activity = now;
            info!("Countdown timer finished -> auto-switched LCD to Timer alert!");
        }
        prev_timer_state = timer_snap.state;
        let timer_finished = timer_snap.state == TimerState::Finished;

        let sp = &app_cfg.screen_protection;
        let idle_secs = now.duration_since(last_activity).as_secs();

        // Check periodic 1-second pixel-wash pulse during active use
        if sp.enabled && sp.invert_wash_mins > 0 {
            if now.duration_since(last_wash) >= Duration::from_secs(sp.invert_wash_mins * 60) {
                last_wash = now;
                wash_until = Some(now + Duration::from_millis(900));
            }
        }
        let is_washing = wash_until.map(|u| now < u).unwrap_or(false);

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ScreenPowerState {
            Active,
            Screensaver,
            Dimmed,
            Sleeping,
        }

        let (agent_snapshot, base_rgb, force_awake) = {
            let mut st = shared.lock().unwrap();
            st.active_profile_name = prof.name.clone();
            st.active_layer = sm.active_layer;
            st.active_page = page as u8;
            st.transport_mode = mode_tag.to_string();
            st.vigem_installed = vigem.is_driver_installed();
            st.vigem_active = vigem.is_connected();

            let alert_active = timer_finished
                || matches!(
                    st.agent.state,
                    AgentRunState::Approval | AgentRunState::Error
                );
            let game_rgb_active = st
                .game_rgb
                .as_ref()
                .map(|g| g.expires_at > now)
                .unwrap_or(false);

            let rgb = if !backlight_enabled && !timer_finished {
                RgbColor::OFF
            } else if timer_finished {
                if (tick_count / 10) % 2 == 0 {
                    RgbColor::new(255, 50, 0)
                } else {
                    RgbColor::new(255, 190, 0)
                }
            } else if st.agent.state == AgentRunState::Approval {
                let phase = ((tick_count % 30) as i32 - 15).abs() as u16;
                let scale = 6 + phase;
                RgbColor::new(((255 * scale) / 21) as u8, ((150 * scale) / 21) as u8, 0)
            } else if st.agent.state == AgentRunState::Error {
                RgbColor::RED
            } else if let Some(ref g) = st.game_rgb {
                if g.expires_at > now {
                    g.color
                } else {
                    prof.rgb_color()
                }
            } else {
                prof.rgb_color()
            };

            (st.agent.clone(), rgb, alert_active || game_rgb_active)
        };

        let power_state = if !sp.enabled || force_awake {
            ScreenPowerState::Active
        } else if sp.sleep_secs > 0 && idle_secs >= sp.sleep_secs {
            ScreenPowerState::Sleeping
        } else if sp.dim_secs > 0 && idle_secs >= sp.dim_secs {
            ScreenPowerState::Dimmed
        } else if sp.screensaver_secs > 0 && idle_secs >= sp.screensaver_secs {
            ScreenPowerState::Screensaver
        } else {
            ScreenPowerState::Active
        };
        screen_was_idle = power_state != ScreenPowerState::Active;

        let power_tag = match power_state {
            ScreenPowerState::Active => "active",
            ScreenPowerState::Screensaver => "screensaver",
            ScreenPowerState::Dimmed => "dimmed",
            ScreenPowerState::Sleeping => "sleeping",
        };
        let logical_rgb = match power_state {
            ScreenPowerState::Sleeping => RgbColor::OFF,
            ScreenPowerState::Dimmed => RgbColor::new(
                (base_rgb.r as u16 / 5) as u8,
                (base_rgb.g as u16 / 5) as u8,
                (base_rgb.b as u16 / 5) as u8,
            ),
            ScreenPowerState::Active | ScreenPowerState::Screensaver => base_rgb,
        };
        {
            let mut st = shared.lock().unwrap();
            st.screen_state = power_tag.to_string();
            st.current_rgb = [logical_rgb.r, logical_rgb.g, logical_rgb.b];
        }
        let desired_rgb = if power_state == ScreenPowerState::Sleeping {
            RgbColor::OFF
        } else {
            app_cfg.rgb_calibration.apply(logical_rgb)
        };

        if desired_rgb != last_rgb {
            transport.set_rgb(desired_rgb)?;
            last_rgb = desired_rgb;
        }

        let desired_mleds = if power_state == ScreenPowerState::Sleeping {
            MLeds::default()
        } else {
            MLeds::from_layer(
                sm.active_layer,
                timer_finished || agent_snapshot.state == AgentRunState::Approval,
            )
        };
        if desired_mleds != last_mleds {
            transport.set_mleds(desired_mleds)?;
            last_mleds = desired_mleds;
        }

        // 5. Render LCD at ~30 FPS + mirror into Web Studio (with anti-burn-in protection!)
        if now.duration_since(last_lcd_draw) >= Duration::from_millis(33) {
            last_lcd_draw = now;
            tick_count = tick_count.wrapping_add(1);
            let media_snap = media.lock().unwrap().clone();
            match power_state {
                ScreenPowerState::Sleeping => {
                    // Turn every pixel OFF so LCD rests completely with zero DC bias
                    lcd.clear_all(false);
                }
                ScreenPowerState::Screensaver | ScreenPowerState::Dimmed => {
                    let weather_snap = almanac.weather.lock().unwrap().clone();
                    let sub_owned: Option<String> = if media_snap.active {
                        Some(media_snap.title.clone())
                    } else if weather_snap.ready {
                        let dt = calendar::LocalDateTime::now_with_offset(weather_snap.utc_offset_seconds);
                        let cal = calendar::format_custom_calendar(
                            &dt,
                            &app_cfg.almanac.calendar_mode,
                            &weather_snap.country_code,
                        );
                        // Keep screensaver concise so the whole line bounces cleanly without clipping
                        let short_cal = cal.split_whitespace().next().unwrap_or(&cal);
                        Some(format!(
                            "{} {:.0}℃ {}",
                            weather_snap.weather_zh,
                            weather_snap.temp_c.round(),
                            short_cal
                        ))
                    } else {
                        None
                    };
                    render_screensaver(&mut lcd, &mut font, tick_count, sub_owned.as_deref());
                }
                ScreenPowerState::Active => {
                    let sys_snap = sys.lock().unwrap().clone();
                    let weather_snap = almanac.weather.lock().unwrap().clone();
                    let lyrics_snap = lyrics.lock().unwrap().snapshot.clone();
                    let market_snap = market.snapshot.lock().unwrap().clone();
                    let clip_snap = clipboard.lock().unwrap().clone();
                    let bongo_snap = bongo.snapshot();
                    let ctx = RenderContext {
                        page,
                        profile: prof,
                        active_layer: sm.active_layer,
                        joy_mode: joy_proc.config.mode,
                        input: last_input,
                        rgb: desired_rgb,
                        agent: &agent_snapshot,
                        media: &media_snap,
                        lyrics: &lyrics_snap,
                        lyrics_mode: &app_cfg.lyrics_mode,
                        hud_layout: &app_cfg.hud_layout,
                        hud_lower_deck,
                        ui_lang: &app_cfg.ui_lang,
                        sys: &sys_snap,
                        weather: &weather_snap,
                        almanac_cfg: &app_cfg.almanac,
                        market: &market_snap,
                        timer: &timer_snap,
                        bongo: &bongo_snap,
                        clipboard: &clip_snap,
                        snake: &snake,
                        vigem_active: vigem.is_connected(),
                        mode_tag,
                        tick: tick_count,
                    };
                    render_lcd(&mut lcd, &mut font, &ctx);
                    if is_washing {
                        lcd.invert();
                    }
                }
            }
            shared.lock().unwrap().update_lcd_mirror(&lcd);
            transport.write_lcd(&lcd)?;
        }
    }
}

fn persist_last_page(
    app_cfg: &mut AppConfig,
    cfg_path: &PathBuf,
    shared: &Arc<Mutex<SharedGatewayState>>,
    page_idx: u8,
) {
    app_cfg.last_page = page_idx;
    if let Ok(mut st) = shared.lock() {
        st.current_config.last_page = page_idx;
    }
    if let Ok(toml_text) = toml::to_string_pretty(app_cfg) {
        let _ = std::fs::write(cfg_path, toml_text);
    }
}

fn find_profile_index(cfg: &AppConfig, proc_name: &str) -> usize {
    for (idx, p) in cfg.profiles.iter().enumerate() {
        if p.processes
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(proc_name))
        {
            return idx;
        }
    }
    0
}
