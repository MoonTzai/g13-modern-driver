//! Virtual Xbox 360 (XInput) controller backend via ViGEmBus for Sky: Children of the Light.
//!
//! Lazily connects only when an XInput profile is active, and degrades gracefully if ViGEmBus
//! is not yet installed (can be installed anytime via `winget install Nefarius.ViGEmBus`).

use tracing::{info, warn};
use vigem_client::{Client, TargetId, XGamepad, Xbox360Wired};

pub struct VigemGamepad {
    target: Option<Xbox360Wired<Client>>,
    driver_installed: bool,
    unavailable_warned: bool,
    last_sticks: (i16, i16, i16, i16),
}

impl VigemGamepad {
    pub fn new() -> Self {
        let installed = Client::connect().is_ok();
        if installed {
            info!("ViGEmBus driver detected (XInput ready on standby for Sky: CotL)");
        }
        Self {
            target: None,
            driver_installed: installed,
            unavailable_warned: false,
            last_sticks: (0, 0, 0, 0),
        }
    }

    pub fn is_driver_installed(&self) -> bool {
        self.driver_installed
    }

    pub fn is_connected(&self) -> bool {
        self.target.is_some()
    }

    /// Ensure the virtual Xbox 360 gamepad is plugged in.
    pub fn ensure_plugged_in(&mut self) -> bool {
        if self.target.is_some() {
            return true;
        }
        if self.unavailable_warned {
            return false;
        }
        match Client::connect() {
            Ok(client) => {
                let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                if let Err(e) = target.plugin() {
                    warn!("ViGEmBus plugin failed: {e}");
                    self.unavailable_warned = true;
                    return false;
                }
                if let Err(e) = target.wait_ready() {
                    warn!("ViGEmBus wait_ready failed: {e}");
                    self.unavailable_warned = true;
                    return false;
                }
                info!("ViGEmBus virtual Xbox 360 controller plugged in (XInput active for Sky)");
                self.driver_installed = true;
                self.target = Some(target);
                true
            }
            Err(e) => {
                warn!(
                    "ViGEmBus driver not detected ({e:?}). Install via `winget install -e --id ViGEm.ViGEmBus` for true analog XInput in Sky."
                );
                self.unavailable_warned = true;
                false
            }
        }
    }

    pub fn update_left_stick(&mut self, x: i16, y: i16) {
        self.update_sticks(x, y, 0, 0);
    }

    pub fn update_right_stick(&mut self, x: i16, y: i16) {
        self.update_sticks(0, 0, x, y);
    }

    fn update_sticks(&mut self, lx: i16, ly: i16, rx: i16, ry: i16) {
        if !self.ensure_plugged_in() {
            return;
        }
        let next = (lx, ly, rx, ry);
        if self.last_sticks == next {
            return;
        }
        if let Some(ref mut target) = self.target {
            let report = XGamepad {
                thumb_lx: lx,
                thumb_ly: ly,
                thumb_rx: rx,
                thumb_ry: ry,
                ..Default::default()
            };
            if target.update(&report).is_ok() {
                self.last_sticks = next;
            }
        }
    }

    /// Neutralize both sticks to (0, 0) WITHOUT unplugging the virtual controller.
    /// Avoids spamming Windows `WM_DEVICECHANGE` on Alt-Tab (which resets real Xbox controllers!).
    pub fn center_neutral(&mut self) {
        if self.target.is_some() && self.last_sticks != (0, 0, 0, 0) {
            if let Some(ref mut target) = self.target {
                let _ = target.update(&XGamepad::default());
                self.last_sticks = (0, 0, 0, 0);
            }
        }
    }

    pub fn reset_and_unplug(&mut self) {
        if let Some(mut target) = self.target.take() {
            let _ = target.update(&XGamepad::default());
            let _ = target.unplug();
            self.last_sticks = (0, 0, 0, 0);
            info!("ViGEmBus virtual Xbox 360 controller unplugged");
        }
    }
}
