//! 键盘控制三角形的示例。

use glam::Vec2;
use winit::keyboard::KeyCode;

use crate::{
    ecs::{access::Access, component::Component, system::Phase},
    game::Game,
    input::{Binding, GamepadAxis, GamepadButton},
    string_id::StringId,
};

const SPEED: f32 = 0.6;

#[derive(Default)]
pub(crate) struct Position(pub Vec2);
impl Component for Position {}

/// 创建示例实体，并注册使用帧输入更新位置的系统。
pub(crate) fn install(game: &mut Game) {
    let [left, right, up, down] =
        ["move_left", "move_right", "move_up", "move_down"].map(StringId::new);
    {
        let mut input = game.input_mut();
        for (action, key, button, axis, positive) in [
            (
                left,
                KeyCode::ArrowLeft,
                GamepadButton::DPadLeft,
                GamepadAxis::LeftX,
                false,
            ),
            (
                right,
                KeyCode::ArrowRight,
                GamepadButton::DPadRight,
                GamepadAxis::LeftX,
                true,
            ),
            (
                up,
                KeyCode::ArrowUp,
                GamepadButton::DPadUp,
                GamepadAxis::LeftY,
                false,
            ),
            (
                down,
                KeyCode::ArrowDown,
                GamepadButton::DPadDown,
                GamepadAxis::LeftY,
                true,
            ),
        ] {
            input.bind(action, Binding::Key(key));
            input.bind(action, Binding::GamepadButton(button));
            input.bind(action, Binding::GamepadAxis { axis, positive });
        }
        for (action, key) in [
            (left, KeyCode::KeyA),
            (right, KeyCode::KeyD),
            (up, KeyCode::KeyW),
            (down, KeyCode::KeyS),
        ] {
            input.bind(action, Binding::Key(key));
        }
    }
    let entity = game.world_mut().spawn();
    game.world_mut().insert(entity, Position::default());

    let input = game.input_handle();
    let time = game.time_handle();
    let offset = game.triangle_offset();
    game.scheduler_mut().add_system::<&mut Position, _>(
        "triangle_movement",
        Phase::Update,
        Access::new(),
        move |mut query, _commands, _events| {
            let direction = input.borrow().get_vector(left, right, up, down, 0.2);
            let delta_time = time.borrow().game().delta().as_secs_f32();
            let mut render_offset = [0.0; 2];
            query.for_each(|position| {
                position.0 += direction * SPEED * delta_time;
                render_offset = position.0.to_array();
            });
            offset.set(render_offset);
        },
    );
}
