//! 可配置的键盘、鼠标和手柄动作输入。

use std::collections::{HashMap, HashSet};

use glam::Vec2;
use winit::{
    event::{ElementState, MouseButton},
    keyboard::KeyCode,
};

use crate::string_id::StringId;

pub mod gamepad;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum GamepadButton {
    South,
    East,
    West,
    North,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    LeftThumb,
    RightThumb,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum GamepadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Binding {
    Key(KeyCode),
    Mouse(MouseButton),
    GamepadButton(GamepadButton),
    /// 使用轴的正半轴或负半轴；强度始终为 0 到 1。
    GamepadAxis {
        axis: GamepadAxis,
        positive: bool,
    },
}

#[derive(Default)]
struct Action {
    bindings: Vec<Binding>,
    strengths: [f32; 3],
    strength: f32,
    pressed: bool,
    released: bool,
}

impl Action {
    fn strengths(
        &self,
        keys: &HashSet<KeyCode>,
        mouse: &HashSet<MouseButton>,
        buttons: &[bool; 14],
        axes: &[f32; 6],
    ) -> [f32; 3] {
        let mut strengths = [0.0_f32; 3];
        for binding in &self.bindings {
            let (device, strength) = match *binding {
                Binding::Key(key) => (0, keys.contains(&key) as u8 as f32),
                Binding::Mouse(button) => (1, mouse.contains(&button) as u8 as f32),
                Binding::GamepadButton(button) => (2, buttons[button as usize] as u8 as f32),
                Binding::GamepadAxis { axis, positive } => {
                    let value = axes[axis as usize];
                    (2, if positive { value.max(0.0) } else { (-value).max(0.0) })
                }
            };
            strengths[device] = strengths[device].max(strength);
        }
        strengths
    }

    fn update(
        &mut self,
        keys: &HashSet<KeyCode>,
        mouse: &HashSet<MouseButton>,
        buttons: &[bool; 14],
        axes: &[f32; 6],
    ) {
        let strengths = self.strengths(keys, mouse, buttons, axes);
        let strength = strengths.into_iter().fold(0.0_f32, f32::max);
        let was_held = self.strength > 0.5;
        let held = strength > 0.5;
        self.pressed |= !was_held && held;
        self.released |= was_held && !held;
        self.strength = strength;
        self.strengths = strengths;
    }
}

/// 多个绑定取最大强度，动作边沿保留到 `end_frame`。
#[derive(Default)]
pub struct InputSystem {
    actions: HashMap<StringId, Action>,
    keys: HashSet<KeyCode>,
    mouse: HashSet<MouseButton>,
    buttons: [bool; 14],
    axes: [f32; 6],
}

impl InputSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// 重复绑定相同的输入不会产生重复条目。
    pub fn bind(&mut self, action: StringId, binding: Binding) {
        let entry = self.actions.entry(action).or_default();
        if !entry.bindings.contains(&binding) {
            entry.bindings.push(binding);
            entry.update(&self.keys, &self.mouse, &self.buttons, &self.axes);
        }
    }

    /// 解除指定绑定，并根据剩余来源更新动作状态。
    pub fn unbind(&mut self, action: StringId, binding: Binding) {
        if let Some(entry) = self.actions.get_mut(&action) {
            if let Some(index) = entry.bindings.iter().position(|&item| item == binding) {
                entry.bindings.remove(index);
                entry.update(&self.keys, &self.mouse, &self.buttons, &self.axes);
            }
        }
    }

    /// 解除动作的所有绑定；已产生的边沿保留到帧结束。
    pub fn clear_bindings(&mut self, action: StringId) {
        if let Some(entry) = self.actions.get_mut(&action) {
            if !entry.bindings.is_empty() {
                entry.bindings.clear();
                entry.update(&self.keys, &self.mouse, &self.buttons, &self.axes);
            }
        }
    }

    pub fn key_event(&mut self, key: KeyCode, state: ElementState) {
        let changed = match state {
            ElementState::Pressed => self.keys.insert(key),
            ElementState::Released => self.keys.remove(&key),
        };
        if changed {
            self.update_actions();
        }
    }

    pub fn mouse_event(&mut self, button: MouseButton, state: ElementState) {
        let changed = match state {
            ElementState::Pressed => self.mouse.insert(button),
            ElementState::Released => self.mouse.remove(&button),
        };
        if changed {
            self.update_actions();
        }
    }

    pub fn gamepad_button(&mut self, button: GamepadButton, down: bool) {
        let current = &mut self.buttons[button as usize];
        if *current != down {
            *current = down;
            self.update_actions();
        }
    }

    /// 轴值限定在 -1 到 1；非有限值视为零。
    pub fn gamepad_axis(&mut self, axis: GamepadAxis, value: f32) {
        let value = if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let current = &mut self.axes[axis as usize];
        if *current != value {
            *current = value;
            self.update_actions();
        }
    }

    fn set_gamepad_state(&mut self, buttons: [bool; 14], axes: [f32; 6]) {
        let axes = axes.map(|value| {
            if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 }
        });
        if self.buttons != buttons || self.axes != axes {
            self.buttons = buttons;
            self.axes = axes;
            self.update_actions();
        }
    }

    /// 释放键盘来源，不影响其他输入来源。
    pub fn clear_keyboard(&mut self) {
        if !self.keys.is_empty() {
            self.keys.clear();
            self.update_actions();
        }
    }

    /// 释放鼠标来源，不影响其他输入来源。
    pub fn clear_mouse(&mut self) {
        if !self.mouse.is_empty() {
            self.mouse.clear();
            self.update_actions();
        }
    }

    /// 清除手柄来源，不影响其他输入来源。
    pub fn clear_gamepad(&mut self) {
        if self.buttons.iter().any(|&down| down) || self.axes.iter().any(|&value| value != 0.0) {
            self.buttons.fill(false);
            self.axes.fill(0.0);
            self.update_actions();
        }
    }

    fn update_actions(&mut self) {
        for action in self.actions.values_mut() {
            action.update(&self.keys, &self.mouse, &self.buttons, &self.axes);
        }
    }

    pub fn end_frame(&mut self) {
        for action in self.actions.values_mut() {
            action.pressed = false;
            action.released = false;
        }
    }

    pub fn pressed(&self, action: StringId) -> bool {
        self.actions
            .get(&action)
            .is_some_and(|action| action.pressed)
    }

    pub fn released(&self, action: StringId) -> bool {
        self.actions
            .get(&action)
            .is_some_and(|action| action.released)
    }

    pub fn held(&self, action: StringId) -> bool {
        self.strength(action) > 0.5
    }

    pub fn strength(&self, action: StringId) -> f32 {
        self.actions
            .get(&action)
            .map_or(0.0, |action| action.strength)
    }

    /// 各设备分别计算方向，取长度最大的方向；相同时优先键盘、鼠标、手柄。
    /// 返回右、下为正的方向，应用线性圆形死区并限制长度至 1。
    pub fn get_vector(
        &self,
        left: StringId,
        right: StringId,
        up: StringId,
        down: StringId,
        deadzone: f32,
    ) -> Vec2 {
        let strengths = |action: StringId| {
            self.actions.get(&action).map_or([0.0; 3], |action| action.strengths)
        };
        let [left, right, up, down] = [left, right, up, down].map(strengths);
        let mut vector = Vec2::ZERO;
        let mut max_length_squared = 0.0_f32;
        for device in 0..3 {
            let candidate = Vec2::new(right[device] - left[device], down[device] - up[device]);
            let length_squared = candidate.length_squared().min(1.0);
            if length_squared > max_length_squared {
                max_length_squared = length_squared;
                vector = candidate;
            }
        }
        let length = vector.length();
        let deadzone = if deadzone.is_finite() {
            deadzone.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if length <= deadzone || deadzone >= 1.0 {
            Vec2::ZERO
        } else {
            vector / length * ((length.min(1.0) - deadzone) / (1.0 - deadzone))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strongest_device_direction_does_not_mix_opposing_sources() {
        let mut input = InputSystem::new();
        let [left, right, up, down] = ["left", "right", "up", "down"].map(StringId::new);
        input.bind(right, Binding::Key(KeyCode::KeyD));
        input.bind(left, Binding::GamepadAxis { axis: GamepadAxis::LeftX, positive: false });
        input.key_event(KeyCode::KeyD, ElementState::Pressed);
        input.gamepad_axis(GamepadAxis::LeftX, -0.6);
        assert_eq!(input.get_vector(left, right, up, down, 0.0), Vec2::X);
        input.key_event(KeyCode::KeyD, ElementState::Released);
        assert!((input.get_vector(left, right, up, down, 0.0).x + 0.6).abs() < 1e-6);
        input.gamepad_axis(GamepadAxis::LeftX, -1.0);
        input.key_event(KeyCode::KeyD, ElementState::Pressed);
        assert_eq!(input.get_vector(left, right, up, down, 0.0), Vec2::X);
    }

    #[test]
    fn direction_uses_strongest_device_and_updates_after_rebinding() {
        let mut input = InputSystem::new();
        let [left, right, up, down] = ["left", "right", "up", "down"].map(StringId::new);
        input.bind(left, Binding::Mouse(MouseButton::Left));
        input.bind(right, Binding::GamepadAxis { axis: GamepadAxis::LeftX, positive: true });
        input.mouse_event(MouseButton::Left, ElementState::Pressed);
        input.gamepad_axis(GamepadAxis::LeftX, 0.7);
        assert_eq!(input.get_vector(left, right, up, down, 0.0), Vec2::NEG_X);
        input.unbind(left, Binding::Mouse(MouseButton::Left));
        assert!((input.get_vector(left, right, up, down, 0.0).x - 0.7).abs() < 1e-6);
    }

    #[test]
    fn replacing_gamepad_state_keeps_action_held_without_false_edges() {
        let mut input = InputSystem::new();
        let action = StringId::new("fire");
        input.bind(action, Binding::GamepadButton(GamepadButton::South));
        input.bind(action, Binding::GamepadAxis { axis: GamepadAxis::RightTrigger, positive: true });
        input.gamepad_button(GamepadButton::South, true);
        input.end_frame();
        let mut axes = [0.0; 6];
        axes[GamepadAxis::RightTrigger as usize] = 1.0;
        input.set_gamepad_state([false; 14], axes);
        assert!(input.held(action));
        assert!(!input.pressed(action));
        assert!(!input.released(action));
    }

    #[test]
    fn keyboard_bindings_aggregate_and_repeat_is_stable() {
        let mut input = InputSystem::new();
        let action = StringId::new("move");
        input.bind(action, Binding::Key(KeyCode::KeyA));
        input.bind(action, Binding::Key(KeyCode::ArrowLeft));
        input.bind(action, Binding::Key(KeyCode::KeyA));
        input.key_event(KeyCode::KeyA, ElementState::Pressed);
        assert!(input.pressed(action));
        input.end_frame();
        input.key_event(KeyCode::KeyA, ElementState::Pressed);
        input.key_event(KeyCode::ArrowLeft, ElementState::Pressed);
        input.key_event(KeyCode::KeyA, ElementState::Released);
        assert!(input.held(action));
        assert!(!input.pressed(action));
        assert!(!input.released(action));
        input.key_event(KeyCode::ArrowLeft, ElementState::Released);
        assert!(input.released(action));
    }

    #[test]
    fn cross_device_sources_release_only_after_last_source() {
        let mut input = InputSystem::new();
        let action = StringId::new("jump");
        input.bind(action, Binding::Key(KeyCode::Space));
        input.bind(action, Binding::GamepadButton(GamepadButton::South));
        input.key_event(KeyCode::Space, ElementState::Pressed);
        input.gamepad_button(GamepadButton::South, true);
        input.end_frame();
        input.key_event(KeyCode::Space, ElementState::Released);
        assert!(input.held(action));
        assert!(!input.released(action));
        input.gamepad_button(GamepadButton::South, false);
        assert!(input.released(action));
        assert!(!input.held(action));
    }

    #[test]
    fn fast_tap_keeps_both_edges_until_end_frame() {
        let mut input = InputSystem::new();
        let action = StringId::new("jump");
        input.bind(action, Binding::Key(KeyCode::Space));
        input.key_event(KeyCode::Space, ElementState::Pressed);
        input.key_event(KeyCode::Space, ElementState::Released);
        assert!(input.pressed(action) && input.released(action));
        assert!(!input.held(action));
        input.end_frame();
        assert!(!input.pressed(action) && !input.released(action));
        input.key_event(KeyCode::Space, ElementState::Pressed);
        input.end_frame();
        assert!(input.held(action) && !input.pressed(action));
    }

    #[test]
    fn axes_threshold_deadzone_and_vector_normalization() {
        let mut input = InputSystem::new();
        let [left, right, up, down] = ["left", "right", "up", "down"].map(StringId::new);
        input.bind(
            left,
            Binding::GamepadAxis {
                axis: GamepadAxis::LeftX,
                positive: false,
            },
        );
        input.bind(
            right,
            Binding::GamepadAxis {
                axis: GamepadAxis::LeftX,
                positive: true,
            },
        );
        input.bind(
            down,
            Binding::GamepadAxis {
                axis: GamepadAxis::LeftY,
                positive: true,
            },
        );
        input.gamepad_axis(GamepadAxis::LeftX, 0.5);
        assert!(!input.held(right));
        let vector = input.get_vector(left, right, up, down, 0.2);
        assert!((vector.x - 0.375).abs() < 1e-6);
        input.gamepad_axis(GamepadAxis::LeftX, 0.1);
        assert_eq!(input.get_vector(left, right, up, down, 0.2), Vec2::ZERO);
        input.gamepad_axis(GamepadAxis::LeftX, -1.0);
        input.gamepad_axis(GamepadAxis::LeftY, 1.0);
        let vector = input.get_vector(left, right, up, down, 0.2);
        assert!((vector.length() - 1.0).abs() < 1e-6);
        assert!(vector.x < 0.0 && vector.y > 0.0);
        assert_eq!(input.get_vector(left, right, up, down, 1.0), Vec2::ZERO);
    }

    #[test]
    fn unbinding_updates_edges_and_unknown_bindings_are_noops() {
        let mut input = InputSystem::new();
        let missing = StringId::new("missing");
        let action = StringId::new("move");
        input.unbind(missing, Binding::Key(KeyCode::KeyA));
        input.clear_bindings(missing);
        assert!(!input.pressed(missing) && !input.released(missing));

        input.bind(action, Binding::Key(KeyCode::KeyA));
        input.bind(action, Binding::Key(KeyCode::ArrowLeft));
        input.key_event(KeyCode::KeyA, ElementState::Pressed);
        input.key_event(KeyCode::ArrowLeft, ElementState::Pressed);
        input.end_frame();
        input.unbind(action, Binding::Key(KeyCode::KeyD));
        input.unbind(action, Binding::Key(KeyCode::KeyA));
        assert!(input.held(action) && !input.released(action));
        input.unbind(action, Binding::Key(KeyCode::ArrowLeft));
        assert!(!input.held(action) && input.released(action));
        input.end_frame();
        input.bind(action, Binding::Key(KeyCode::KeyA));
        assert!(input.held(action) && input.pressed(action));
        input.end_frame();
        input.clear_bindings(action);
        assert!(!input.held(action) && input.released(action));
        input.end_frame();
        input.clear_bindings(action);
        assert!(!input.released(action));
    }

    #[test]
    fn mouse_events_aggregate_with_keyboard_and_clear() {
        let mut input = InputSystem::new();
        let action = StringId::new("fire");
        input.bind(action, Binding::Mouse(MouseButton::Left));
        input.bind(action, Binding::Key(KeyCode::Space));
        input.mouse_event(MouseButton::Left, ElementState::Pressed);
        assert!(input.pressed(action) && input.held(action));
        input.key_event(KeyCode::Space, ElementState::Pressed);
        input.end_frame();
        input.clear_mouse();
        assert!(input.held(action) && !input.released(action));
        input.key_event(KeyCode::Space, ElementState::Released);
        assert!(input.released(action) && !input.held(action));
        input.end_frame();
        input.mouse_event(MouseButton::Left, ElementState::Pressed);
        input.mouse_event(MouseButton::Left, ElementState::Released);
        assert!(input.pressed(action) && input.released(action));
    }

    #[test]
    fn clearing_devices_preserves_other_sources_and_emits_edges() {
        let mut input = InputSystem::new();
        let action = StringId::new("move");
        input.bind(action, Binding::Key(KeyCode::KeyD));
        input.bind(
            action,
            Binding::GamepadAxis {
                axis: GamepadAxis::LeftX,
                positive: true,
            },
        );
        input.key_event(KeyCode::KeyD, ElementState::Pressed);
        input.gamepad_axis(GamepadAxis::LeftX, 0.8);
        input.end_frame();
        input.clear_keyboard();
        assert!(input.held(action) && !input.released(action));
        input.clear_gamepad();
        assert!(!input.held(action) && input.released(action));
        assert_eq!(input.strength(action), 0.0);
        input.end_frame();
        input.clear_gamepad();
        input.clear_keyboard();
        assert!(!input.released(action));
    }
}
