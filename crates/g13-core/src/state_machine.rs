//! no_std key mapping state machine supporting:
//! - Multiple layers (M1/M2/M3 + Momentary Hold layers for Adobe/Sky Piano)
//! - Pure 1:1 Security Mode (Overwatch 2 Warden anti-cheat hard lock)
//! - Clean press/release edge event generation

use crate::protocol::{G13Key, InputState};

pub type LayerId = u8;

/// Security guard for competitive anti-cheat games (e.g. Overwatch 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileSecurityMode {
    /// Full features: combos, multi-key chords, macros, shuttle, momentary layers.
    Standard,
    /// Hard-locked 1:1 single key remap only. Blocks macros, chords, and auto-repeat.
    PureOneToOne,
}

/// Logical key action assigned to a physical G13 key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    None,
    /// Single USB HID / Windows Virtual Key code (allowed in PureOneToOne).
    Key(u16),
    /// Modifier + Key chord (blocked in PureOneToOne; e.g. Ctrl+Z, Ctrl+Shift+S).
    Chord { modifiers: u8, vk: u16 },
    /// Temporarily switch to `layer` while held (useful for Adobe sub-layers).
    MomentaryLayer(LayerId),
    /// Toggle/switch base layer (typically M1/M2/M3).
    SetBaseLayer(LayerId),
    /// Trigger an internal daemon/UI action (LCD page switch, Agent approve, Voice dictate, etc.).
    SystemAction(u16),
}

/// Modifier bitmask for `KeyAction::Chord`.
pub mod mods {
    pub const CTRL: u8 = 0x01;
    pub const SHIFT: u8 = 0x02;
    pub const ALT: u8 = 0x04;
    pub const WIN: u8 = 0x08;
}

/// Well-known internal system action IDs.
pub mod sys_action {
    pub const LCD_PREV_PAGE: u16 = 1;
    pub const LCD_NEXT_PAGE: u16 = 2;
    pub const LCD_ACTION_1: u16 = 3;
    pub const LCD_ACTION_2: u16 = 4;
    pub const CYCLE_JOY_MODE: u16 = 10;
    pub const AGENT_APPROVE: u16 = 20;
    pub const AGENT_REJECT: u16 = 21;
    pub const AGENT_FOCUS: u16 = 22;
    pub const TOGGLE_BACKLIGHT: u16 = 30;
}

/// Output event emitted by `StateMachine::update()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    KeyDown(u16),
    KeyUp(u16),
    ChordDown { modifiers: u8, vk: u16 },
    ChordUp { modifiers: u8, vk: u16 },
    LayerChanged(LayerId),
    SystemTrigger(u16),
}

pub const MAX_LAYERS: usize = 6;
pub const KEY_COUNT: usize = 36;

/// Fixed-size no_std keymap & state machine (can live directly on RP2040 SRAM!).
pub struct StateMachine {
    pub security_mode: ProfileSecurityMode,
    pub base_layer: LayerId,
    pub active_layer: LayerId,
    momentary_layer: Option<(G13Key, LayerId)>,
    prev_mask: u64,
    /// Action table: `layers[layer][key_bit_index]`.
    pub layers: [[KeyAction; KEY_COUNT]; MAX_LAYERS],
    /// Tracks which action was triggered when a key went down, so release always matches
    /// even if the layer changed while the key was held (prevents stuck keys!).
    active_on_down: [KeyAction; KEY_COUNT],
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachine {
    pub const fn new() -> Self {
        Self {
            security_mode: ProfileSecurityMode::Standard,
            base_layer: 0,
            active_layer: 0,
            momentary_layer: None,
            prev_mask: 0,
            layers: [[KeyAction::None; KEY_COUNT]; MAX_LAYERS],
            active_on_down: [KeyAction::None; KEY_COUNT],
        }
    }

    pub fn bind(&mut self, layer: LayerId, key: G13Key, action: KeyAction) {
        let l = layer as usize;
        let idx = key.bit_index() as usize;
        if l < MAX_LAYERS && idx < KEY_COUNT {
            self.layers[l][idx] = action;
        }
    }

    pub fn clear_all_bindings(&mut self) {
        self.layers = [[KeyAction::None; KEY_COUNT]; MAX_LAYERS];
    }

    /// Process a new `InputState`, appending emitted events into `out` and returning count.
    pub fn update(&mut self, input: InputState, out: &mut [Action]) -> usize {
        let mut n = 0usize;
        let changed = input.keys_mask ^ self.prev_mask;
        if changed == 0 {
            return 0;
        }

        for key in G13Key::ALL {
            let mask = key.mask();
            if (changed & mask) == 0 {
                continue;
            }
            let idx = key.bit_index() as usize;
            let pressed = (input.keys_mask & mask) != 0;

            if pressed {
                let raw_action = self.resolve_action(idx);
                let action = self.enforce_security(raw_action);
                self.active_on_down[idx] = action;
                self.emit_press(key, action, out, &mut n);
            } else {
                let down_action = self.active_on_down[idx];
                self.active_on_down[idx] = KeyAction::None;
                self.emit_release(key, down_action, out, &mut n);
            }
        }

        self.prev_mask = input.keys_mask;
        n
    }

    fn resolve_action(&self, idx: usize) -> KeyAction {
        let active = (self.active_layer as usize).min(MAX_LAYERS - 1);
        let act = self.layers[active][idx];
        if act != KeyAction::None || active == 0 {
            act
        } else {
            // Fall through to base layer 0 for unbound keys (like QMK KC_TRNS)
            self.layers[0][idx]
        }
    }

    fn enforce_security(&self, action: KeyAction) -> KeyAction {
        match self.security_mode {
            ProfileSecurityMode::Standard => action,
            ProfileSecurityMode::PureOneToOne => match action {
                KeyAction::Key(vk) => KeyAction::Key(vk),
                KeyAction::SetBaseLayer(l) => KeyAction::SetBaseLayer(l),
                KeyAction::SystemAction(s) => KeyAction::SystemAction(s),
                // Explicitly block chords/macros/momentary tricks in Pure 1:1 mode
                KeyAction::Chord { .. } | KeyAction::MomentaryLayer(_) | KeyAction::None => {
                    KeyAction::None
                }
            },
        }
    }

    fn push_event(out: &mut [Action], n: &mut usize, ev: Action) {
        if *n < out.len() {
            out[*n] = ev;
            *n += 1;
        }
    }

    fn emit_press(&mut self, key: G13Key, action: KeyAction, out: &mut [Action], n: &mut usize) {
        match action {
            KeyAction::None => {}
            KeyAction::Key(vk) => Self::push_event(out, n, Action::KeyDown(vk)),
            KeyAction::Chord { modifiers, vk } => {
                Self::push_event(out, n, Action::ChordDown { modifiers, vk });
            }
            KeyAction::SetBaseLayer(l) => {
                let target = l.min((MAX_LAYERS - 1) as u8);
                self.base_layer = target;
                if self.momentary_layer.is_none() && self.active_layer != target {
                    self.active_layer = target;
                    Self::push_event(out, n, Action::LayerChanged(target));
                }
            }
            KeyAction::MomentaryLayer(l) => {
                let target = l.min((MAX_LAYERS - 1) as u8);
                self.momentary_layer = Some((key, target));
                if self.active_layer != target {
                    self.active_layer = target;
                    Self::push_event(out, n, Action::LayerChanged(target));
                }
            }
            KeyAction::SystemAction(id) => {
                Self::push_event(out, n, Action::SystemTrigger(id));
            }
        }
    }

    fn emit_release(&mut self, key: G13Key, action: KeyAction, out: &mut [Action], n: &mut usize) {
        match action {
            KeyAction::None | KeyAction::SetBaseLayer(_) | KeyAction::SystemAction(_) => {}
            KeyAction::Key(vk) => Self::push_event(out, n, Action::KeyUp(vk)),
            KeyAction::Chord { modifiers, vk } => {
                Self::push_event(out, n, Action::ChordUp { modifiers, vk });
            }
            KeyAction::MomentaryLayer(_) => {
                if let Some((held_key, _)) = self.momentary_layer {
                    if held_key == key {
                        self.momentary_layer = None;
                        if self.active_layer != self.base_layer {
                            self.active_layer = self.base_layer;
                            Self::push_event(out, n, Action::LayerChanged(self.base_layer));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_one_to_one_blocks_chords_but_allows_single_keys() {
        let mut sm = StateMachine::new();
        sm.security_mode = ProfileSecurityMode::PureOneToOne;
        sm.bind(0, G13Key::G1, KeyAction::Key(0x57)); // 'W'
        sm.bind(
            0,
            G13Key::G2,
            KeyAction::Chord {
                modifiers: mods::CTRL,
                vk: 0x5A,
            },
        );

        let mut events = [Action::KeyUp(0); 8];
        let input = InputState {
            keys_mask: G13Key::G1.mask() | G13Key::G2.mask(),
            ..Default::default()
        };
        let count = sm.update(input, &mut events);
        assert_eq!(count, 1);
        assert_eq!(events[0], Action::KeyDown(0x57));
    }

    #[test]
    fn momentary_layer_releases_original_key_cleanly() {
        let mut sm = StateMachine::new();
        sm.bind(0, G13Key::ThumbDown, KeyAction::MomentaryLayer(1));
        sm.bind(0, G13Key::G1, KeyAction::Key(0x41)); // 'A'
        sm.bind(1, G13Key::G1, KeyAction::Key(0x42)); // 'B'

        let mut ev = [Action::KeyUp(0); 8];
        // Hold ThumbDown -> enters layer 1
        let c1 = sm.update(
            InputState {
                keys_mask: G13Key::ThumbDown.mask(),
                ..Default::default()
            },
            &mut ev,
        );
        assert_eq!(&ev[..c1], &[Action::LayerChanged(1)]);

        // Press G1 on layer 1 -> KeyDown('B')
        let c2 = sm.update(
            InputState {
                keys_mask: G13Key::ThumbDown.mask() | G13Key::G1.mask(),
                ..Default::default()
            },
            &mut ev,
        );
        assert_eq!(&ev[..c2], &[Action::KeyDown(0x42)]);

        // Release ThumbDown first (back to layer 0), then release G1 -> must still emit KeyUp('B')!
        let _ = sm.update(
            InputState {
                keys_mask: G13Key::G1.mask(),
                ..Default::default()
            },
            &mut ev,
        );
        let c4 = sm.update(InputState::default(), &mut ev);
        assert_eq!(&ev[..c4], &[Action::KeyUp(0x42)]);
    }
}
