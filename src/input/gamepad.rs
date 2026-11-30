//! gilrs 手柄输入适配；同一时间只使用一个已连接的手柄。

use gilrs::{Axis, Button, EventType, Gamepad, GamepadId, Gilrs, GilrsBuilder};

use super::{GamepadAxis, GamepadButton, InputSystem};

const BUTTONS: &[(Button, GamepadButton)] = &[
    (Button::South, GamepadButton::South),
    (Button::East, GamepadButton::East),
    (Button::West, GamepadButton::West),
    (Button::North, GamepadButton::North),
    (Button::DPadUp, GamepadButton::DPadUp),
    (Button::DPadDown, GamepadButton::DPadDown),
    (Button::DPadLeft, GamepadButton::DPadLeft),
    (Button::DPadRight, GamepadButton::DPadRight),
    (Button::LeftTrigger, GamepadButton::LeftTrigger),
    (Button::RightTrigger, GamepadButton::RightTrigger),
    (Button::Select, GamepadButton::Select),
    (Button::Start, GamepadButton::Start),
    (Button::LeftThumb, GamepadButton::LeftThumb),
    (Button::RightThumb, GamepadButton::RightThumb),
];

const AXES: &[(Axis, GamepadAxis)] = &[
    (Axis::LeftStickX, GamepadAxis::LeftX),
    (Axis::LeftStickY, GamepadAxis::LeftY),
    (Axis::RightStickX, GamepadAxis::RightX),
    (Axis::RightStickY, GamepadAxis::RightY),
    (Axis::LeftZ, GamepadAxis::LeftTrigger),
    (Axis::RightZ, GamepadAxis::RightTrigger),
];

fn axis_value(axis: Axis, value: f32) -> f32 {
    // gilrs 的摇杆 Y 轴向上为正，输入系统使用屏幕坐标。
    match axis {
        Axis::LeftStickY | Axis::RightStickY => -value,
        _ => value,
    }
}

fn trigger_axis(button: Button) -> Option<GamepadAxis> {
    match button {
        Button::LeftTrigger2 => Some(GamepadAxis::LeftTrigger),
        Button::RightTrigger2 => Some(GamepadAxis::RightTrigger),
        _ => None,
    }
}

fn is_dpad(button: Button) -> bool {
    matches!(
        button,
        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight
    )
}

fn active_button(button: Button) -> bool {
    trigger_axis(button).is_some() || BUTTONS.iter().any(|(mapped, _)| *mapped == button)
}

fn active_axis(axis: Axis, value: f32) -> bool {
    value.abs() > 0.2
        && (matches!(axis, Axis::DPadX | Axis::DPadY)
            || AXES.iter().any(|(mapped, _)| *mapped == axis))
}

fn is_activity(event: EventType) -> bool {
    match event {
        EventType::ButtonPressed(button, _) => active_button(button),
        EventType::ButtonChanged(button, value, _) => {
            trigger_axis(button).is_some() && value > 0.2
        }
        EventType::AxisChanged(axis, value, _) => active_axis(axis, value),
        _ => false,
    }
}

fn sync_dpad(gamepad: &Gamepad<'_>, input: &mut InputSystem) {
    let x = gamepad.value(Axis::DPadX);
    let y = gamepad.value(Axis::DPadY);
    for (button, mapped, axis_down) in [
        (Button::DPadUp, GamepadButton::DPadUp, y > 0.5),
        (Button::DPadDown, GamepadButton::DPadDown, y < -0.5),
        (Button::DPadLeft, GamepadButton::DPadLeft, x < -0.5),
        (Button::DPadRight, GamepadButton::DPadRight, x > 0.5),
    ] {
        input.gamepad_button(mapped, gamepad.is_pressed(button) || axis_down);
    }
}

pub struct GamepadBackend {
    gilrs: Gilrs,
    selected: Option<GamepadId>,
    enabled: bool,
}

impl GamepadBackend {
    pub fn new() -> Result<Self, gilrs::Error> {
        Ok(Self {
            gilrs: GilrsBuilder::new().with_default_filters(false).build()?,
            selected: None,
            enabled: false,
        })
    }

    /// 失焦时继续消费事件，以便恢复时从 gilrs 缓存同步当前状态。
    pub fn poll(&mut self, input: &mut InputSystem, enabled: bool) {
        if !enabled {
            if self.enabled {
                input.clear_gamepad();
            }
            self.enabled = false;
            while self.gilrs.next_event().is_some() {}
            return;
        }

        if !self.enabled {
            self.enabled = true;
            if let Some(id) = self.selected {
                if let Some(gamepad) = self.gilrs.connected_gamepad(id) {
                    Self::sync_gamepad(&gamepad, input);
                } else {
                    self.selected = None;
                }
            }
        }
        self.select_if_needed(input);

        while let Some(event) = self.gilrs.next_event() {
            if self.selected != Some(event.id)
                && is_activity(event.event)
                && self.gilrs.connected_gamepad(event.id).is_some()
            {
                input.clear_gamepad();
                self.selected = Some(event.id);
                Self::sync_gamepad(&self.gilrs.gamepad(event.id), input);
            }
            if self.selected == Some(event.id) {
                match event.event {
                    EventType::Disconnected => {
                        input.clear_gamepad();
                        self.selected = None;
                    }
                    EventType::ButtonPressed(button, _) | EventType::ButtonReleased(button, _)
                        if is_dpad(button) =>
                    {
                        sync_dpad(&self.gilrs.gamepad(event.id), input);
                    }
                    EventType::ButtonPressed(button, _) => {
                        if let Some((_, mapped)) = BUTTONS.iter().find(|(b, _)| *b == button) {
                            input.gamepad_button(*mapped, true);
                        }
                    }
                    EventType::ButtonReleased(button, _) => {
                        if let Some((_, mapped)) = BUTTONS.iter().find(|(b, _)| *b == button) {
                            input.gamepad_button(*mapped, false);
                        }
                    }
                    EventType::ButtonChanged(button, value, _) => {
                        if let Some(axis) = trigger_axis(button) {
                            input.gamepad_axis(axis, value);
                        }
                    }
                    EventType::AxisChanged(Axis::DPadX | Axis::DPadY, _, _) => {
                        sync_dpad(&self.gilrs.gamepad(event.id), input);
                    }
                    EventType::AxisChanged(axis, value, _) => {
                        if let Some((_, mapped)) = AXES.iter().find(|(a, _)| *a == axis) {
                            input.gamepad_axis(*mapped, axis_value(axis, value));
                        }
                    }
                    _ => {}
                }
            }
            self.select_if_needed(input);
        }
    }

    fn select_if_needed(&mut self, input: &mut InputSystem) {
        if self.selected.is_some() {
            return;
        }
        let Some((id, gamepad)) = self.gilrs.gamepads().next() else {
            return;
        };
        self.selected = Some(id);
        Self::sync_gamepad(&gamepad, input);
    }

    fn sync_gamepad(gamepad: &Gamepad<'_>, input: &mut InputSystem) {
        for &(button, mapped) in BUTTONS {
            if !is_dpad(button) {
                input.gamepad_button(mapped, gamepad.is_pressed(button));
            }
        }
        sync_dpad(gamepad, input);
        for &(axis, mapped) in AXES {
            // SDL mappings usually expose analog triggers as buttons, not Z axes.
            let trigger = match axis {
                Axis::LeftZ => Some(Button::LeftTrigger2),
                Axis::RightZ => Some(Button::RightTrigger2),
                _ => None,
            };
            let value = trigger
                .and_then(|button| gamepad.button_data(button).map(|data| data.value()))
                .unwrap_or_else(|| axis_value(axis, gamepad.value(axis)));
            input.gamepad_axis(mapped, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_stick_y_to_screen_coordinates() {
        assert_eq!(axis_value(Axis::LeftStickY, 0.75), -0.75);
        assert_eq!(axis_value(Axis::RightStickY, -0.5), 0.5);
        assert_eq!(axis_value(Axis::LeftStickX, 0.75), 0.75);
    }

    #[test]
    fn recognizes_only_meaningful_mapped_activity() {
        assert!(active_button(Button::South));
        assert!(active_button(Button::LeftTrigger2));
        assert!(!active_button(Button::Unknown));
        assert!(!active_button(Button::Mode));
        assert!(active_axis(Axis::LeftStickX, -0.21));
        assert!(active_axis(Axis::DPadY, 1.0));
        assert!(!active_axis(Axis::RightStickY, 0.2));
        assert!(!active_axis(Axis::Unknown, 1.0));
    }
}
