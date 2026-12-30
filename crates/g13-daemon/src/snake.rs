//! Playable Snake mini-game for the 160x43 Logitech G13 LCD, controlled by the thumb joystick!
//!
//! Grid: 52 columns x 10 rows (each cell = 3x3 pixels inside x=2..158, y=11..41).
//! Controls while viewing the Snake page:
//! - Thumb Joystick: Steer Up / Down / Left / Right (WASD/XInput output is suppressed while playing!)
//! - `BD`: Start / Pause / Restart
//! - `L3`: Reset / Restart immediately
//! - `L4`: Cycle speed (SLOW / NORM / FAST)

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const GRID_W: usize = 52;
pub const GRID_H: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn is_opposite(self, other: Dir) -> bool {
        matches!(
            (self, other),
            (Dir::Up, Dir::Down)
                | (Dir::Down, Dir::Up)
                | (Dir::Left, Dir::Right)
                | (Dir::Right, Dir::Left)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnakePhase {
    Idle,
    Playing,
    Paused,
    GameOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnakeSpeed {
    Slow,
    Normal,
    Fast,
}

impl SnakeSpeed {
    pub fn tick_ms(self) -> u64 {
        match self {
            Self::Slow => 190,
            Self::Normal => 125,
            Self::Fast => 80,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slow => "SLOW",
            Self::Normal => "NORM",
            Self::Fast => "FAST",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Slow => Self::Normal,
            Self::Normal => Self::Fast,
            Self::Fast => Self::Slow,
        }
    }
}

pub struct SnakeGame {
    pub phase: SnakePhase,
    pub speed: SnakeSpeed,
    pub body: VecDeque<(usize, usize)>,
    pub food: (usize, usize),
    pub score: u32,
    pub high_score: u32,
    dir: Dir,
    pending_dir: Dir,
    rng_state: u64,
    last_step: Instant,
}

impl Default for SnakeGame {
    fn default() -> Self {
        Self::new()
    }
}

impl SnakeGame {
    pub fn new() -> Self {
        let mut g = Self {
            phase: SnakePhase::Idle,
            speed: SnakeSpeed::Normal,
            body: VecDeque::new(),
            food: (GRID_W * 3 / 4, GRID_H / 2),
            score: 0,
            high_score: 0,
            dir: Dir::Right,
            pending_dir: Dir::Right,
            rng_state: 0x5EED_CAFE_1234_5678,
            last_step: Instant::now(),
        };
        g.reset_board();
        g
    }

    pub fn reset_board(&mut self) {
        self.body.clear();
        let cx = GRID_W / 4;
        let cy = GRID_H / 2;
        self.body.push_back((cx, cy));
        self.body.push_back((cx - 1, cy));
        self.body.push_back((cx - 2, cy));
        self.dir = Dir::Right;
        self.pending_dir = Dir::Right;
        self.score = 0;
        self.spawn_food();
        self.last_step = Instant::now();
    }

    pub fn toggle_start_pause(&mut self) {
        match self.phase {
            SnakePhase::Idle | SnakePhase::GameOver => {
                self.reset_board();
                self.phase = SnakePhase::Playing;
            }
            SnakePhase::Playing => {
                self.phase = SnakePhase::Paused;
            }
            SnakePhase::Paused => {
                self.last_step = Instant::now();
                self.phase = SnakePhase::Playing;
            }
        }
    }

    pub fn restart(&mut self) {
        self.reset_board();
        self.phase = SnakePhase::Playing;
    }

    pub fn pause_if_playing(&mut self) {
        if self.phase == SnakePhase::Playing {
            self.phase = SnakePhase::Paused;
        }
    }

    pub fn cycle_speed(&mut self) {
        self.speed = self.speed.cycle();
    }

    /// Steer from raw analog joystick coordinates centered at `(cx, cy)`.
    pub fn steer_from_joystick(&mut self, joy_x: u8, joy_y: u8, cx: u8, cy: u8, deadzone: u8) {
        let dx = joy_x as i32 - cx as i32;
        let dy = joy_y as i32 - cy as i32;
        let thresh = (deadzone as i32).max(24);
        if dx.abs() < thresh && dy.abs() < thresh {
            return;
        }
        let next = if dx.abs() >= dy.abs() {
            if dx > 0 { Dir::Right } else { Dir::Left }
        } else if dy > 0 {
            Dir::Down
        } else {
            Dir::Up
        };
        if !self.dir.is_opposite(next) {
            self.pending_dir = next;
        }
    }

    pub fn tick(&mut self, now: Instant) {
        if self.phase != SnakePhase::Playing {
            return;
        }
        if now.duration_since(self.last_step) < Duration::from_millis(self.speed.tick_ms()) {
            return;
        }
        self.last_step = now;
        self.step_once();
    }

    pub fn step_once(&mut self) {
        self.dir = self.pending_dir;
        let Some(&(hx, hy)) = self.body.front() else {
            return;
        };
        let (nx, ny) = match self.dir {
            Dir::Up => {
                if hy == 0 {
                    self.game_over();
                    return;
                }
                (hx, hy - 1)
            }
            Dir::Down => {
                if hy + 1 >= GRID_H {
                    self.game_over();
                    return;
                }
                (hx, hy + 1)
            }
            Dir::Left => {
                if hx == 0 {
                    self.game_over();
                    return;
                }
                (hx - 1, hy)
            }
            Dir::Right => {
                if hx + 1 >= GRID_W {
                    self.game_over();
                    return;
                }
                (hx + 1, hy)
            }
        };

        let eating = (nx, ny) == self.food;
        // Self-collision check (allow moving into tail tip when not eating)
        let check_len = if eating {
            self.body.len()
        } else {
            self.body.len().saturating_sub(1)
        };
        if self.body.iter().take(check_len).any(|&seg| seg == (nx, ny)) {
            self.game_over();
            return;
        }

        self.body.push_front((nx, ny));
        if eating {
            self.score = self.score.saturating_add(1);
            if self.score > self.high_score {
                self.high_score = self.score;
            }
            self.spawn_food();
        } else {
            self.body.pop_back();
        }
    }

    fn game_over(&mut self) {
        self.phase = SnakePhase::GameOver;
    }

    fn next_rand(&mut self) -> u64 {
        // Tiny zero-dependency xorshift64 PRNG mixed with current timestamp bits
        let mut x = self.rng_state ^ self.last_step.elapsed().as_nanos() as u64 ^ 0x9E37_79B9_7F4A_7C15;
        if x == 0 {
            x = 0x1234_5678_9ABC_DEF0;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn spawn_food(&mut self) {
        let total = GRID_W * GRID_H;
        if self.body.len() >= total {
            return;
        }
        let mut idx = (self.next_rand() as usize) % total;
        for _ in 0..total {
            let x = idx % GRID_W;
            let y = idx / GRID_W;
            if !self.body.contains(&(x, y)) {
                self.food = (x, y);
                return;
            }
            idx = (idx + 1) % total;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snake_moves_eats_and_blocks_reverse() {
        let mut g = SnakeGame::new();
        g.phase = SnakePhase::Playing;
        let head = *g.body.front().unwrap();
        // Opposite direction must be ignored
        g.steer_from_joystick(0, 128, 128, 128, 20);
        assert_eq!(g.pending_dir, Dir::Right);

        // Place food right ahead of snake head
        g.food = (head.0 + 1, head.1);
        g.step_once();
        assert_eq!(g.score, 1);
        assert_eq!(g.body.len(), 4);
    }

    #[test]
    fn snake_wall_collision_triggers_game_over() {
        let mut g = SnakeGame::new();
        g.phase = SnakePhase::Playing;
        g.body.clear();
        g.body.push_back((GRID_W - 1, 0));
        g.dir = Dir::Right;
        g.pending_dir = Dir::Right;
        g.step_once();
        assert_eq!(g.phase, SnakePhase::GameOver);
    }
}
