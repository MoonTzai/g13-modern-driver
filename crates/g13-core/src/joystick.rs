//! Thumbstick calibration, deadzone, curve shaping, and multi-mode output
//! (8-way WASD, Analog XInput for Sky: CotL, Analog Shuttle for Adobe PR/AE/PS).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoystickMode {
    Disabled,
    /// 8-way digital directions (e.g. WASD or arrow keys).
    Digital8Way,
    /// True analog XInput left stick (-32768..32767) for movement.
    AnalogXInput,
    /// True analog XInput right stick (-32768..32767) for camera control (zero overlap with WASD).
    AnalogXInputRight,
    /// Variable-speed shuttle/scroll pulses proportional to stick deflection (Adobe timeline/brush).
    AnalogShuttle,
    /// Smooth analog mouse cursor control (quadratic precision curve + sub-pixel accumulator).
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoystickConfig {
    pub mode: JoystickMode,
    pub center_x: u8,
    pub center_y: u8,
    /// Deadzone radius in raw 0..127 units (default 18 to eliminate old stick drift).
    pub deadzone: u8,
    /// Digital activation threshold (0..127) for 8-way mode.
    pub digital_threshold: u8,
    /// Invert Y axis (raw G13 Y=0 is UP, Y=255 is DOWN).
    pub invert_y: bool,
    /// Response curve aggressiveness (100 = linear, 150 = smooth quadratic-like precision near center).
    pub curve_percent: u16,
}

impl Default for JoystickConfig {
    fn default() -> Self {
        Self {
            mode: JoystickMode::Digital8Way,
            center_x: 128,
            center_y: 128,
            deadzone: 20,
            digital_threshold: 42,
            invert_y: false,
            curve_percent: 135,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DigitalDirs {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoystickOutput {
    None,
    Digital(DigitalDirs),
    /// XInput style signed 16-bit axes: X (-32768 left .. +32767 right), Y (+32767 up .. -32768 down).
    Analog { x: i16, y: i16 },
    /// Shuttle step pulses emitted on this tick: dx (-1/0/+1), dy (-1/0/+1).
    Shuttle { dx: i8, dy: i8 },
    /// Relative mouse cursor movement in screen pixels (screen +Y = down).
    Mouse { dx: i16, dy: i16 },
}

#[derive(Debug, Clone)]
pub struct JoystickProcessor {
    pub config: JoystickConfig,
    shuttle_acc_x: i32,
    shuttle_acc_y: i32,
    mouse_acc_x: i32,
    mouse_acc_y: i32,
}

impl JoystickProcessor {
    pub const fn new(config: JoystickConfig) -> Self {
        Self {
            config,
            shuttle_acc_x: 0,
            shuttle_acc_y: 0,
            mouse_acc_x: 0,
            mouse_acc_y: 0,
        }
    }

    pub fn calibrate_center(&mut self, raw_x: u8, raw_y: u8) {
        self.config.center_x = raw_x;
        self.config.center_y = raw_y;
    }

    /// Process raw (0..255) joystick coordinates with elapsed `dt_ms`.
    pub fn process(&mut self, raw_x: u8, raw_y: u8, dt_ms: u32) -> JoystickOutput {
        let dx_raw = (raw_x as i32) - (self.config.center_x as i32);
        // Raw G13: Y=0 is UP, Y=255 is DOWN -> convert to standard +Y = UP
        let mut dy_raw = (self.config.center_y as i32) - (raw_y as i32);
        if self.config.invert_y {
            dy_raw = -dy_raw;
        }

        let dz = self.config.deadzone as i32;
        let dx = apply_deadzone(dx_raw, dz);
        let dy = apply_deadzone(dy_raw, dz);

        match self.config.mode {
            JoystickMode::Disabled => JoystickOutput::None,
            JoystickMode::Digital8Way => {
                let th = self.config.digital_threshold as i32;
                JoystickOutput::Digital(DigitalDirs {
                    left: dx_raw <= -th,
                    right: dx_raw >= th,
                    up: dy_raw >= th,
                    down: dy_raw <= -th,
                })
            }
            JoystickMode::AnalogXInput | JoystickMode::AnalogXInputRight => {
                let x = scale_to_i16(dx, 127 - dz, self.config.curve_percent);
                let y = scale_to_i16(dy, 127 - dz, self.config.curve_percent);
                JoystickOutput::Analog { x, y }
            }
            JoystickMode::AnalogShuttle => {
                // Proportional step accumulator: gentle tilt = slow fine ticks (~3/s), full tilt = fast (~35/s)
                let max_span = (127 - dz).max(1);
                let dt = dt_ms.min(100) as i32;

                let step_x = accumulate_shuttle(&mut self.shuttle_acc_x, dx, max_span, dt);
                let step_y = accumulate_shuttle(&mut self.shuttle_acc_y, dy, max_span, dt);
                JoystickOutput::Shuttle {
                    dx: step_x,
                    dy: step_y,
                }
            }
            JoystickMode::Mouse => {
                // Smooth perceptual quadratic cursor velocity: ~90 px/s near deadzone up to ~1050 px/s full tilt.
                // Screen +Y is downward, so invert +Y(up) -> -dy.
                let max_span = (127 - dz).max(1);
                let dt = dt_ms.min(100) as i32;
                let mx = accumulate_mouse(&mut self.mouse_acc_x, dx, max_span, dt);
                let my = accumulate_mouse(&mut self.mouse_acc_y, -dy, max_span, dt);
                JoystickOutput::Mouse { dx: mx, dy: my }
            }
        }
    }
}

#[inline]
fn apply_deadzone(val: i32, dz: i32) -> i32 {
    if val > dz {
        val - dz
    } else if val < -dz {
        val + dz
    } else {
        0
    }
}

/// Integer-only (no_std friendly) curve shaping to i16 (-32767..32767).
fn scale_to_i16(val: i32, max_span: i32, curve_percent: u16) -> i16 {
    if val == 0 || max_span <= 0 {
        return 0;
    }
    let sign = if val < 0 { -1 } else { 1 };
    let mag = val.unsigned_abs().min(max_span as u32);
    // Normalize to 0..1024 fixed-point
    let norm = (mag * 1024) / (max_span as u32);
    // Blend between linear (norm) and quadratic (norm^2 / 1024) based on curve_percent (100..200)
    let quad_weight = curve_percent.saturating_sub(100).min(100) as u32;
    let lin_weight = 100 - quad_weight;
    let quad = (norm * norm) / 1024;
    let shaped = (norm * lin_weight + quad * quad_weight) / 100;
    let out = ((shaped * 32767) / 1024).min(32767) as i32;
    (sign * out) as i16
}

fn accumulate_shuttle(acc: &mut i32, val: i32, max_span: i32, dt_ms: i32) -> i8 {
    if val == 0 {
        *acc = 0;
        return 0;
    }
    // Rate scaled from 3 steps/sec up to 36 steps/sec (threshold = 1000 units)
    let sign = if val < 0 { -1 } else { 1 };
    let mag = val.abs().min(max_span);
    // Non-linear feel: slow precision near deadzone, fast shuttle at full deflection
    let rate = 3 + ((mag * mag * 33) / (max_span * max_span));
    *acc += sign * rate * dt_ms;
    if *acc >= 1000 {
        *acc -= 1000;
        1
    } else if *acc <= -1000 {
        *acc += 1000;
        -1
    } else {
        0
    }
}

fn accumulate_mouse(acc: &mut i32, val: i32, max_span: i32, dt_ms: i32) -> i16 {
    if val == 0 {
        *acc = 0;
        return 0;
    }
    let sign = if val < 0 { -1 } else { 1 };
    let mag = val.abs().min(max_span);
    // Pixels/sec: smooth blend of 80 px/s precision base + quadratic ramp up to ~1080 px/s
    let px_per_sec = 80 + ((mag * mag * 1000) / (max_span * max_span));
    *acc += sign * px_per_sec * dt_ms;
    let whole = *acc / 1000;
    *acc -= whole * 1000;
    whole.clamp(-64, 64) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_mode_smooth_acceleration_and_deadzone() {
        let mut proc = JoystickProcessor::new(JoystickConfig {
            mode: JoystickMode::Mouse,
            deadzone: 20,
            ..Default::default()
        });
        assert_eq!(proc.process(135, 120, 16), JoystickOutput::Mouse { dx: 0, dy: 0 });
        // Full right (255), full up (0 -> negative screen dy)
        match proc.process(255, 0, 16) {
            JoystickOutput::Mouse { dx, dy } => {
                assert!(dx > 10);
                assert!(dy < -10);
            }
            other => panic!("expected Mouse output, got {other:?}"),
        }
    }

    #[test]
    fn deadzone_suppresses_center_drift() {
        let mut proc = JoystickProcessor::new(JoystickConfig {
            mode: JoystickMode::AnalogXInput,
            deadzone: 20,
            ..Default::default()
        });
        assert_eq!(proc.process(135, 120, 10), JoystickOutput::Analog { x: 0, y: 0 });
    }

    #[test]
    fn analog_full_deflection() {
        let mut proc = JoystickProcessor::new(JoystickConfig {
            mode: JoystickMode::AnalogXInput,
            deadzone: 20,
            ..Default::default()
        });
        // Full right (255), full up (0)
        assert_eq!(
            proc.process(255, 0, 10),
            JoystickOutput::Analog { x: 32767, y: 32767 }
        );
    }

    #[test]
    fn digital_8way_wasd() {
        let mut proc = JoystickProcessor::new(JoystickConfig::default());
        assert_eq!(
            proc.process(220, 20, 10),
            JoystickOutput::Digital(DigitalDirs {
                up: true,
                down: false,
                left: false,
                right: true,
            })
        );
    }
}
