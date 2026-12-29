//! Countdown Timer (default 5 minutes = 300s, configurable from Web Studio & G13 hardware keys).
//!
//! Controls on the Timer LCD page:
//! - `BD`: Start / Pause (or dismiss Time's Up alert!)
//! - `L3`: Reset to configured duration
//! - `L4`: Quick +1 minute

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerState {
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Debug, Clone, Serialize)]
pub struct TimerSnapshot {
    pub state: TimerState,
    pub total_secs: u64,
    pub remaining_secs: u64,
    pub progress_percent: u8,
}

struct TimerInner {
    state: TimerState,
    configured_secs: u64,
    total_secs: u64,
    remaining: Duration,
    last_tick: Instant,
}

pub struct CountdownTimer {
    inner: Mutex<TimerInner>,
}

impl CountdownTimer {
    pub fn new(default_secs: u64) -> Self {
        let secs = default_secs.clamp(5, 24 * 3600);
        Self {
            inner: Mutex::new(TimerInner {
                state: TimerState::Idle,
                configured_secs: secs,
                total_secs: secs,
                remaining: Duration::from_secs(secs),
                last_tick: Instant::now(),
            }),
        }
    }

    pub fn set_duration(&self, secs: u64, auto_start: bool) {
        let secs = secs.clamp(5, 24 * 3600);
        let mut g = self.inner.lock().unwrap();
        g.configured_secs = secs;
        g.total_secs = secs;
        g.remaining = Duration::from_secs(secs);
        g.last_tick = Instant::now();
        g.state = if auto_start {
            TimerState::Running
        } else {
            TimerState::Idle
        };
    }

    pub fn toggle_start_pause(&self) {
        let mut g = self.inner.lock().unwrap();
        let now = Instant::now();
        match g.state {
            TimerState::Idle | TimerState::Paused => {
                if g.remaining.is_zero() {
                    g.remaining = Duration::from_secs(g.configured_secs);
                    g.total_secs = g.configured_secs;
                }
                g.last_tick = now;
                g.state = TimerState::Running;
            }
            TimerState::Running => {
                let elapsed = now.duration_since(g.last_tick);
                g.remaining = g.remaining.saturating_sub(elapsed);
                g.state = TimerState::Paused;
            }
            TimerState::Finished => {
                // Dismiss alert and reset to configured duration
                g.remaining = Duration::from_secs(g.configured_secs);
                g.total_secs = g.configured_secs;
                g.state = TimerState::Idle;
            }
        }
    }

    pub fn reset(&self) {
        let mut g = self.inner.lock().unwrap();
        g.total_secs = g.configured_secs;
        g.remaining = Duration::from_secs(g.configured_secs);
        g.state = TimerState::Idle;
        g.last_tick = Instant::now();
    }

    pub fn add_seconds(&self, delta: u64) {
        let mut g = self.inner.lock().unwrap();
        if g.state == TimerState::Finished {
            g.state = TimerState::Idle;
            g.remaining = Duration::from_secs(delta);
            g.total_secs = delta;
        } else {
            g.remaining = (g.remaining + Duration::from_secs(delta)).min(Duration::from_secs(24 * 3600));
            if g.remaining.as_secs() > g.total_secs {
                g.total_secs = g.remaining.as_secs();
            }
        }
    }

    pub fn tick_and_snapshot(&self) -> TimerSnapshot {
        let mut g = self.inner.lock().unwrap();
        let now = Instant::now();
        if g.state == TimerState::Running {
            let elapsed = now.duration_since(g.last_tick);
            g.last_tick = now;
            if elapsed >= g.remaining {
                g.remaining = Duration::ZERO;
                g.state = TimerState::Finished;
            } else {
                g.remaining -= elapsed;
            }
        }
        let rem_secs = if g.remaining.is_zero() {
            0
        } else {
            // Ceil to whole second for intuitive countdown display (5:00 -> 4:59 -> ... -> 0:01 -> 0:00)
            g.remaining.as_secs() + u64::from(g.remaining.subsec_millis() > 0)
        };
        let total = g.total_secs.max(1);
        let pct = (((total.saturating_sub(rem_secs)) * 100) / total).min(100) as u8;
        TimerSnapshot {
            state: g.state,
            total_secs: g.total_secs,
            remaining_secs: rem_secs,
            progress_percent: pct,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_timer_is_five_minutes() {
        let t = CountdownTimer::new(300);
        let snap = t.tick_and_snapshot();
        assert_eq!(snap.state, TimerState::Idle);
        assert_eq!(snap.remaining_secs, 300);
        assert_eq!(snap.total_secs, 300);
    }
}
