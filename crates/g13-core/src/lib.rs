#![cfg_attr(not(feature = "std"), no_std)]

pub mod bridge_proto;
pub mod joystick;
pub mod lcd;
pub mod protocol;
pub mod state_machine;

pub use bridge_proto::{BridgeCommand, BridgeFrame, BRIDGE_SYNC};
pub use joystick::{JoystickConfig, JoystickMode, JoystickOutput, JoystickProcessor};
pub use lcd::{LcdBuffer, LCD_BYTES, LCD_HEIGHT, LCD_REPORT_LEN, LCD_WIDTH};
pub use protocol::{
    G13Key, InputState, MLeds, RgbColor, G13_INPUT_LEN, G13_PID, G13_VID,
};
pub use state_machine::{
    Action, KeyAction, LayerId, ProfileSecurityMode, StateMachine,
};
