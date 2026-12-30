//! Synchronized LRC Lyrics Engine for Universal SMTC Music Player.
//!
//! Fetches timed `.lrc` lyrics automatically whenever the active track changes:
//! 1. **LRCLIB (`lrclib.net`)** — fast public API, great for international, JP, and Chinese tracks.
//! 2. **NetEase Cloud Music (`music.163.com`)** — public search & lyric fallback, strong Chinese catalog.
//!
//! Caches parsed timelines in memory (up to 64 tracks) and interpolates SMTC playback time
//! locally at millisecond precision so lyric lines flip smoothly even when a player only updates
//! SMTC position every 1–2 seconds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tracing::{info, warn};

use crate::media_smtc::MediaSnapshot;
use crate::weather::{url_encode, winhttp_get};

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LyricsSnapshot {
    pub track_key: String,
    pub has_lyrics: bool,
    pub loading: bool,
    pub source: String,
    pub prev_line: String,
    pub current_line: String,
    pub next_line: String,
}

struct CachedTrack {
    source: String,
    lines: Vec<LyricLine>,
}

pub struct LyricsState {
    pub snapshot: LyricsSnapshot,
    cache: HashMap<String, CachedTrack>,
    current_key: String,
    current_lines: Vec<LyricLine>,
    current_source: String,
    // Local smooth timeline interpolation state
    last_reported_ms: u64,
    last_reported_at: Instant,
    was_playing: bool,
}

impl Default for LyricsState {
    fn default() -> Self {
        Self {
            snapshot: LyricsSnapshot::default(),
            cache: HashMap::new(),
            current_key: String::new(),
            current_lines: Vec::new(),
            current_source: String::new(),
            last_reported_ms: 0,
            last_reported_at: Instant::now(),
            was_playing: false,
        }
    }
}

pub fn spawn_lyrics_worker(
    media: Arc<Mutex<MediaSnapshot>>,
    lyrics: Arc<Mutex<LyricsState>>,
) {
    thread::spawn(move || {
        let mut last_fetched_key = String::new();
        loop {
            let snap = media.lock().unwrap().clone();
            let key = if snap.active && !snap.title.trim().is_empty() {
                format!("{}||{}", snap.title.trim(), snap.artist.trim())
            } else {
                String::new()
            };

            if key.is_empty() {
                if !last_fetched_key.is_empty() {
                    last_fetched_key.clear();
                    if let Ok(mut st) = lyrics.lock() {
                        st.current_key.clear();
                        st.current_lines.clear();
                        st.current_source.clear();
                        st.snapshot = LyricsSnapshot::default();
                    }
                }
                thread::sleep(Duration::from_millis(250));
                continue;
            }

            if key != last_fetched_key {
                last_fetched_key = key.clone();
                let cached_hit = {
                    let mut st = lyrics.lock().unwrap();
                    st.current_key = key.clone();
                    st.last_reported_ms = snap.position_ms;
                    st.last_reported_at = Instant::now();
                    st.was_playing = snap.playing;
                    let cached = st
                        .cache
                        .get(&key)
                        .map(|c| (c.lines.clone(), c.source.clone()));
                    if let Some((lines, source)) = cached {
                        st.snapshot.has_lyrics = !lines.is_empty();
                        st.current_lines = lines;
                        st.current_source = source.clone();
                        st.snapshot.track_key = key.clone();
                        st.snapshot.loading = false;
                        st.snapshot.source = source;
                        true
                    } else {
                        st.current_lines.clear();
                        st.current_source.clear();
                        st.snapshot = LyricsSnapshot {
                            track_key: key.clone(),
                            has_lyrics: false,
                            loading: true,
                            source: String::new(),
                            prev_line: String::new(),
                            current_line: String::new(),
                            next_line: String::new(),
                        };
                        false
                    }
                };

                if !cached_hit {
                    let (title, artist, dur) =
                        (snap.title.trim().to_string(), snap.artist.trim().to_string(), snap.duration_sec);
                    let fetched = fetch_synced_lyrics(&title, &artist, dur);
                    let mut st = lyrics.lock().unwrap();
                    // Guard against rapid track skipping while HTTP was in flight
                    if st.current_key == key {
                        match fetched {
                            Some((src, lines)) if !lines.is_empty() => {
                                info!(
                                    "Lyrics loaded for '{}' ({} lines via {})",
                                    title,
                                    lines.len(),
                                    src
                                );
                                if st.cache.len() >= 64 {
                                    st.cache.clear();
                                }
                                st.cache.insert(
                                    key.clone(),
                                    CachedTrack {
                                        source: src.clone(),
                                        lines: lines.clone(),
                                    },
                                );
                                st.current_lines = lines;
                                st.current_source = src.clone();
                                st.snapshot.has_lyrics = true;
                                st.snapshot.source = src;
                            }
                            _ => {
                                warn!("No synced lyrics found for '{}' - '{}'", title, artist);
                                if st.cache.len() >= 64 {
                                    st.cache.clear();
                                }
                                st.cache.insert(
                                    key.clone(),
                                    CachedTrack {
                                        source: String::new(),
                                        lines: Vec::new(),
                                    },
                                );
                                st.current_lines.clear();
                                st.snapshot.has_lyrics = false;
                            }
                        }
                        st.snapshot.loading = false;
                    }
                }
            }

            // Smooth local playback position interpolation + active lyric line lookup
            {
                let mut st = lyrics.lock().unwrap();
                let now = Instant::now();
                let pos_changed = snap.position_ms != st.last_reported_ms;
                let play_changed = snap.playing != st.was_playing;

                let effective_ms = if pos_changed || play_changed {
                    st.last_reported_ms = snap.position_ms;
                    st.last_reported_at = now;
                    st.was_playing = snap.playing;
                    snap.position_ms
                } else if snap.playing {
                    st.last_reported_ms
                        .saturating_add(now.duration_since(st.last_reported_at).as_millis() as u64)
                } else {
                    st.last_reported_ms
                };

                if !st.current_lines.is_empty() {
                    let (prv, cur, nxt) = lookup_lines(&st.current_lines, effective_ms);
                    st.snapshot.prev_line = prv;
                    st.snapshot.current_line = cur;
                    st.snapshot.next_line = nxt;
                    st.snapshot.has_lyrics = true;
                } else {
                    st.snapshot.prev_line.clear();
                    st.snapshot.current_line.clear();
                    st.snapshot.next_line.clear();
                }
            }

            thread::sleep(Duration::from_millis(120));
        }
    });
}

fn lookup_lines(lines: &[LyricLine], pos_ms: u64) -> (String, String, String) {
    // Small lead compensation (+220ms) makes lyric switches feel crisp right on the beat
    let target = pos_ms.saturating_add(220);
    let mut idx_opt = None;
    for (i, line) in lines.iter().enumerate() {
        if line.time_ms <= target {
            idx_opt = Some(i);
        } else {
            break;
        }
    }
    match idx_opt {
        Some(i) => {
            let prv = if i > 0 {
                lines[i - 1].text.clone()
            } else {
                String::new()
            };
            let cur = lines[i].text.clone();
            let nxt = lines
                .get(i + 1)
                .map(|l| l.text.clone())
                .unwrap_or_default();
            (prv, cur, nxt)
        }
        None => (
            String::new(),
            String::new(),
            lines.first().map(|l| l.text.clone()).unwrap_or_default(),
        ),
    }
}

fn fetch_synced_lyrics(
    title: &str,
    artist: &str,
    duration_sec: u64,
) -> Option<(String, Vec<LyricLine>)> {
    // Clean common suffixes like "(Live)" / " - Remastered" only if needed for fallback
    if let Some(lines) = fetch_lrclib(title, artist, duration_sec) {
        return Some(("LRCLIB".into(), lines));
    }
    if let Some(lines) = fetch_netease(title, artist) {
        return Some(("网易云".into(), lines));
    }
    None
}

fn fetch_lrclib(title: &str, artist: &str, duration_sec: u64) -> Option<Vec<LyricLine>> {
    let qt = url_encode(title);
    let qa = url_encode(artist);
    let path = if duration_sec > 0 && !artist.is_empty() {
        format!("/api/get?track_name={qt}&artist_name={qa}&duration={duration_sec}")
    } else if !artist.is_empty() {
        format!("/api/get?track_name={qt}&artist_name={qa}")
    } else {
        format!("/api/search?track_name={qt}")
    };

    if let Ok(body) = winhttp_get("lrclib.net", &path) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Some(lrc) = v.get("syncedLyrics").and_then(|x| x.as_str()) {
                let parsed = parse_lrc(lrc);
                if !parsed.is_empty() {
                    return Some(parsed);
                }
            }
            if let Some(arr) = v.as_array() {
                for item in arr {
                    if let Some(lrc) = item.get("syncedLyrics").and_then(|x| x.as_str()) {
                        let parsed = parse_lrc(lrc);
                        if !parsed.is_empty() {
                            return Some(parsed);
                        }
                    }
                }
            }
        }
    }

    // Search fallback (without strict duration match)
    let search_path = if !artist.is_empty() {
        format!("/api/search?track_name={qt}&artist_name={qa}")
    } else {
        format!("/api/search?q={qt}")
    };
    let body = winhttp_get("lrclib.net", &search_path).ok()?;
    let arr: serde_json::Value = serde_json::from_str(&body).ok()?;
    for item in arr.as_array()? {
        if let Some(lrc) = item.get("syncedLyrics").and_then(|x| x.as_str()) {
            let parsed = parse_lrc(lrc);
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
    }
    None
}

fn fetch_netease(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
    let query = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{title} {artist}")
    };
    let enc = url_encode(&query);
    let search_path = format!("/api/search/get?s={enc}&type=1&limit=3");
    let body = winhttp_get("music.163.com", &search_path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let song_id = v
        .get("result")
        .and_then(|r| r.get("songs"))
        .and_then(|s| s.as_array())
        .and_then(|arr| arr.first())
        .and_then(|s0| s0.get("id"))
        .and_then(|id| id.as_u64())?;

    let lrc_path = format!("/api/song/lyric?id={song_id}&lv=1&tv=-1");
    let lrc_body = winhttp_get("music.163.com", &lrc_path).ok()?;
    let lv: serde_json::Value = serde_json::from_str(&lrc_body).ok()?;
    let raw = lv
        .get("lrc")
        .and_then(|l| l.get("lyric"))
        .and_then(|x| x.as_str())?;
    let parsed = parse_lrc(raw);
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

/// Parse standard `.lrc` text supporting `[mm:ss.xx]`, `[mm:ss.xxx]`, multi-tags per line, and `[offset:ms]`.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut offset_ms: i64 = 0;
    let mut out = Vec::new();

    for line in raw.lines() {
        let mut rest = line.trim();
        let mut tags = Vec::new();

        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..close_idx];
            rest = after_open[close_idx + 1..].trim_start();

            if let Some(off_str) = tag.strip_prefix("offset:") {
                if let Ok(v) = off_str.trim().parse::<i64>() {
                    offset_ms = v;
                }
                continue;
            }
            if let Some(ms) = parse_timestamp_ms(tag) {
                tags.push(ms);
            }
        }

        let text = rest.trim();
        if text.is_empty() || tags.is_empty() {
            continue;
        }
        for ms in tags {
            let adj = (ms as i64 - offset_ms).max(0) as u64;
            out.push(LyricLine {
                time_ms: adj,
                text: text.to_string(),
            });
        }
    }

    out.sort_by_key(|l| l.time_ms);
    out
}

fn parse_timestamp_ms(tag: &str) -> Option<u64> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: u64 = min_s.trim().parse().ok()?;
    let (whole_s, frac_ms) = if let Some((w, f)) = sec_s.split_once('.') {
        let whole: u64 = w.trim().parse().ok()?;
        let digits: String = f.chars().take(3).collect();
        let frac = match digits.len() {
            1 => digits.parse::<u64>().ok()? * 100,
            2 => digits.parse::<u64>().ok()? * 10,
            3 => digits.parse::<u64>().ok()?,
            _ => 0,
        };
        (whole, frac)
    } else {
        (sec_s.trim().parse().ok()?, 0)
    };
    Some((mins * 60 + whole_s) * 1000 + frac_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_handles_multiple_tags_and_lookup() {
        let sample = "\
[ti:Test Song]
[00:01.50]First line
[00:05.00][00:10.250]Chorus line
[00:12.00]Outro line
";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].time_ms, 1500);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[2].time_ms, 10250);
        assert_eq!(lines[2].text, "Chorus line");

        let (prv, cur, nxt) = lookup_lines(&lines, 5200);
        assert_eq!(prv, "First line");
        assert_eq!(cur, "Chorus line");
        assert_eq!(nxt, "Chorus line");
    }
}
