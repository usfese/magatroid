//! 键盘控制三角形的示例。

use glam::Vec2;
use winit::keyboard::KeyCode;

use crate::{
    ecs::{access::Access, component::Component, system::Phase},
    game::Game,
    input::{Binding, GamepadAxis, GamepadButton},
};

const SPEED: f32 = 0.6;

#[derive(Default)]
pub(crate) struct Position(pub Vec2);
impl Component for Position {}

/// 创建示例实体，并注册使用帧输入更新位置的系统。
pub(crate) fn install(game: &mut Game) {
    {
        let mut input = game.input_mut();
        for (action, key, button, axis, positive) in [
            ("move_left", KeyCode::ArrowLeft, GamepadButton::DPadLeft, GamepadAxis::LeftX, false),
            ("move_right", KeyCode::ArrowRight, GamepadButton::DPadRight, GamepadAxis::LeftX, true),
            ("move_up", KeyCode::ArrowUp, GamepadButton::DPadUp, GamepadAxis::LeftY, false),
            ("move_down", KeyCode::ArrowDown, GamepadButton::DPadDown, GamepadAxis::LeftY, true),
        ] {
            input.bind(action, Binding::Key(key));
            input.bind(action, Binding::GamepadButton(button));
            input.bind(action, Binding::GamepadAxis { axis, positive });
        }
        for (action, key) in [
            ("move_left", KeyCode::KeyA),
            ("move_right", KeyCode::KeyD),
            ("move_up", KeyCode::KeyW),
            ("move_down", KeyCode::KeyS),
        ] {
            input.bind(action, Binding::Key(key));
        }
    }
    let entity = game.world_mut().spawn();
    game.world_mut().insert(entity, Position::default());

    let input = game.input_handle();
    let frame_time = game.frame_time();
    let offset = game.triangle_offset();
    game.scheduler_mut().add_system::<&mut Position, _>(
        "triangle_movement",
        Phase::Update,
        Access::new(),
        move |mut query, _commands, _events| {
            let direction = input.borrow().get_vector("move_left", "move_right", "move_up", "move_down", 0.2);
            let mut render_offset = [0.0; 2];
            query.for_each(|position| {
                position.0 += direction * SPEED * frame_time.get();
                render_offset = position.0.to_array();
            });
            offset.set(render_offset);
        },
    );
}
