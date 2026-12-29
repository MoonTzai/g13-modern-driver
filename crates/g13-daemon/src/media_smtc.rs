//! Universal Windows Media Player monitor via Windows SMTC
//! (GlobalSystemMediaTransportControlsSessionManager).
//!
//! Works automatically across ALL modern Windows media apps & browsers:
//! NetEase Cloud Music (网易云音乐), QQ Music, Spotify, Apple Music,
//! Chrome/Edge (Bilibili, YouTube, YouTube Music), PotPlayer, VLC, foobar2000, etc.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

#[derive(Debug, Clone, Default, Serialize)]
pub struct MediaSnapshot {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub position_sec: u64,
    pub position_ms: u64,
    pub duration_sec: u64,
}

impl MediaSnapshot {
    pub fn progress_percent(&self) -> Option<u8> {
        if self.duration_sec == 0 {
            return None;
        }
        let pct = ((self.position_sec.min(self.duration_sec) * 100) / self.duration_sec) as u8;
        Some(pct.min(100))
    }
}

pub fn spawn_smtc_monitor(shared: Arc<Mutex<MediaSnapshot>>) {
    thread::spawn(move || {
        loop {
            let snap = poll_smtc_once().unwrap_or_default();
            if let Ok(mut guard) = shared.lock() {
                *guard = snap;
            }
            thread::sleep(Duration::from_millis(500));
        }
    });
}

fn poll_smtc_once() -> windows::core::Result<MediaSnapshot> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
    let session = match mgr.GetCurrentSession() {
        Ok(s) => s,
        Err(_) => return Ok(MediaSnapshot::default()),
    };

    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string_lossy();
    let artist = props.Artist()?.to_string_lossy();
    let source_app = session
        .SourceAppUserModelId()
        .map(|s| shorten_app_id(&s.to_string_lossy()))
        .unwrap_or_default();

    let playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (position_sec, position_ms, duration_sec) = session
        .GetTimelineProperties()
        .map(|tl| {
            // TimeSpan.Duration is in 100-nanosecond ticks (10_000 ticks = 1 ms, 10_000_000 ticks = 1 s)
            let pos_ms = tl.Position().map(|d| (d.Duration.max(0) / 10_000) as u64).unwrap_or(0);
            let end = tl.EndTime().map(|d| (d.Duration.max(0) / 10_000_000) as u64).unwrap_or(0);
            (pos_ms / 1000, pos_ms, end)
        })
        .unwrap_or((0, 0, 0));

    let active = !title.is_empty() || !artist.is_empty();
    Ok(MediaSnapshot {
        active,
        playing,
        title,
        artist,
        source_app,
        position_sec,
        position_ms,
        duration_sec,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Previous,
    Next,
}

/// Directly control the active Windows SMTC media session (QQ Music, NetEase, Spotify, Chrome/Bilibili, etc.).
/// Unlike `SendInput(VK_MEDIA_*)`, SMTC RPC works even when global hotkeys are disabled or across UIPI!
pub fn send_smtc_command(cmd: MediaCommand) -> bool {
    let res: windows::core::Result<bool> = (|| {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
        let session = mgr.GetCurrentSession()?;
        let ok = match cmd {
            MediaCommand::PlayPause => session.TryTogglePlayPauseAsync()?.get()?,
            MediaCommand::Previous => session.TrySkipPreviousAsync()?.get()?,
            MediaCommand::Next => session.TrySkipNextAsync()?.get()?,
        };
        Ok(ok)
    })();
    res.unwrap_or(false)
}

fn shorten_app_id(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("cloudmusic") {
        return "网易云".into();
    }
    if lower.contains("qqmusic") {
        return "QQ音乐".into();
    }
    if lower.contains("spotify") {
        return "Spotify".into();
    }
    if lower.contains("applemusic") {
        return "Apple".into();
    }
    if lower.contains("chrome") {
        return "Chrome".into();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".into();
    }
    if lower.contains("potplayer") {
        return "PotPlayer".into();
    }
    if lower.contains("foobar") {
        return "foobar".into();
    }
    raw.rsplit(['\\', '/', '.'])
        .find(|seg| !seg.is_empty() && !seg.eq_ignore_ascii_case("exe"))
        .unwrap_or("MEDIA")
        .chars()
        .take(10)
        .collect()
}
