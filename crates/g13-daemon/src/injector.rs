//! Windows input injection (`SendInput` with hardware scan codes).
//! Disabled automatically when running in `--dry-run` or Mode 2 (`HardwareBridge`).

use g13_core::joystick::DigitalDirs;
use g13_core::state_machine::mods;
use g13_core::Action;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
};

pub struct InputInjector {
    pub enabled: bool,
    pub uipi_blocked: bool,
    prev_wasd: DigitalDirs,
    prev_mouse_left: bool,
    prev_mouse_right: bool,
}

impl InputInjector {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            uipi_blocked: false,
            prev_wasd: DigitalDirs::default(),
            prev_mouse_left: false,
            prev_mouse_right: false,
        }
    }

    pub fn handle_action(&mut self, action: Action) {
        if !self.enabled {
            return;
        }
        let ok = match action {
            Action::KeyDown(vk) => send_vk(vk, true),
            Action::KeyUp(vk) => send_vk(vk, false),
            Action::ChordDown { modifiers, vk } => {
                let a = send_modifiers(modifiers, true);
                let b = send_vk(vk, true);
                a && b
            }
            Action::ChordUp { modifiers, vk } => {
                let a = send_vk(vk, false);
                let b = send_modifiers(modifiers, false);
                a && b
            }
            Action::LayerChanged(_) | Action::SystemTrigger(_) => true,
        };
        if !ok {
            self.uipi_blocked = true;
        }
    }

    pub fn handle_wasd(&mut self, dirs: DigitalDirs) {
        if !self.enabled {
            return;
        }
        sync_key(self.prev_wasd.up, dirs.up, 0x57); // W
        sync_key(self.prev_wasd.down, dirs.down, 0x53); // S
        sync_key(self.prev_wasd.left, dirs.left, 0x41); // A
        sync_key(self.prev_wasd.right, dirs.right, 0x44); // D
        self.prev_wasd = dirs;
    }

    pub fn release_wasd(&mut self) {
        self.handle_wasd(DigitalDirs::default());
    }

    pub fn move_mouse(&mut self, dx: i32, dy: i32) {
        if !self.enabled || (dx == 0 && dy == 0) {
            return;
        }
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn sync_mouse_buttons(&mut self, left: bool, right: bool) {
        if !self.enabled {
            self.prev_mouse_left = false;
            self.prev_mouse_right = false;
            return;
        }
        if left != self.prev_mouse_left {
            send_mouse_btn(if left { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP });
            self.prev_mouse_left = left;
        }
        if right != self.prev_mouse_right {
            send_mouse_btn(if right { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_RIGHTUP });
            self.prev_mouse_right = right;
        }
    }

    pub fn release_mouse_buttons(&mut self) {
        self.sync_mouse_buttons(false, false);
    }

    pub fn tap_vk(&mut self, vk: u16) {
        if !self.enabled {
            return;
        }
        send_vk(vk, true);
        send_vk(vk, false);
    }

    pub fn tap_action(&mut self, action: g13_core::KeyAction) {
        if !self.enabled {
            return;
        }
        match action {
            g13_core::KeyAction::Key(vk) => {
                send_vk(vk, true);
                send_vk(vk, false);
            }
            g13_core::KeyAction::Chord { modifiers, vk } => {
                send_modifiers(modifiers, true);
                send_vk(vk, true);
                send_vk(vk, false);
                send_modifiers(modifiers, false);
            }
            _ => {}
        }
    }
}

fn send_mouse_btn(flags: u32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

fn sync_key(prev: bool, curr: bool, vk: u16) {
    if prev != curr {
        send_vk(vk, curr);
    }
}

fn send_modifiers(mod_bits: u8, down: bool) -> bool {
    let mut ok = true;
    if (mod_bits & mods::CTRL) != 0 {
        ok &= send_vk(0xA2, down); // VK_LCONTROL
    }
    if (mod_bits & mods::SHIFT) != 0 {
        ok &= send_vk(0xA0, down); // VK_LSHIFT
    }
    if (mod_bits & mods::ALT) != 0 {
        ok &= send_vk(0xA4, down); // VK_LMENU
    }
    if (mod_bits & mods::WIN) != 0 {
        ok &= send_vk(0x5B, down); // VK_LWIN
    }
    ok
}

fn send_vk(vk: u16, down: bool) -> bool {
    // Multimedia & volume keys must use virtual-key codes with EXTENDEDKEY flag.
    let is_media_vk = matches!(vk, 0xAD..=0xB3);
    let scan = if is_media_vk {
        0
    } else {
        unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 }
    };
    let mut flags = 0u32;
    if scan != 0 {
        flags |= KEYEVENTF_SCANCODE;
    }
    if is_extended_vk(vk) || is_media_vk {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }

    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: if scan == 0 { vk } else { 0 },
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    sent > 0
}

fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0xA3 | 0xA5
    )
}
