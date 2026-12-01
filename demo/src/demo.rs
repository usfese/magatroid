//! 键盘控制三角形的示例。

use std::{cell::{Cell, RefCell}, rc::Rc};

use glam::Vec2;
use winit::keyboard::KeyCode;

use magatroid::{
    ecs::{access::Access, component::Component, scheduler::Scheduler, system::Phase},
    game::Game,
    input::{Binding, GamepadAxis, GamepadButton, InputSystem},
    string_id::StringId,
    time::Time,
};

const SPEED: f32 = 0.6;

#[derive(Default)]
pub(crate) struct Position(pub Vec2);
impl Component for Position {}

/// 创建示例实体，并注册使用帧输入更新位置的系统。
pub(crate) fn install(game: &mut Game, offset: Rc<Cell<[f32; 2]>>) {
    bind_input(&mut game.input_mut());
    let entity = game.world_mut().spawn();
    game.world_mut().insert(entity, Position::default());
    let input = game.input_handle();
    let time = game.time_handle();
    register_movement(game.scheduler_mut(), input, time, offset);
}

fn bind_input(input: &mut InputSystem) {
    let [left, right, up, down] = actions();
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

fn actions() -> [StringId; 4] {
    ["move_left", "move_right", "move_up", "move_down"].map(StringId::new)
}

fn register_movement(
    scheduler: &mut Scheduler,
    input: Rc<RefCell<InputSystem>>,
    time: Rc<RefCell<Time>>,
    offset: Rc<Cell<[f32; 2]>>,
) {
    let [left, right, up, down] = actions();
    scheduler.add_system::<&mut Position, _>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use magatroid::{ecs::world::World, event::EventEmitter};
    use winit::event::ElementState;

    struct Fixture {
        scheduler: Scheduler,
        world: World,
        events: EventEmitter,
        input: Rc<RefCell<InputSystem>>,
        time: Rc<RefCell<Time>>,
        offset: Rc<Cell<[f32; 2]>>,
    }

    impl Fixture {
        fn new() -> Self {
            let mut scheduler = Scheduler::new();
            let mut world = World::new();
            let entity = world.spawn();
            world.insert(entity, Position::default());
            let input = Rc::new(RefCell::new(InputSystem::new()));
            bind_input(&mut input.borrow_mut());
            let time = Rc::new(RefCell::new(Time::new()));
            let offset = Rc::new(Cell::new([0.0; 2]));
            register_movement(&mut scheduler, Rc::clone(&input), Rc::clone(&time), Rc::clone(&offset));
            Self { scheduler, world, events: EventEmitter::new(), input, time, offset }
        }

        fn run(&mut self) {
            self.scheduler.run(&mut self.world, &mut self.events);
        }

        fn position(&self) -> Vec2 {
            self.world.query::<&Position>().iter().next().unwrap().0
        }
    }

    #[test]
    fn movement_system_updates_render_offset_and_stops_on_release() {
        let mut fixture = Fixture::new();
        fixture.input.borrow_mut().key_event(KeyCode::ArrowRight, ElementState::Pressed);
        fixture.time.borrow_mut().game_mut().advance(Duration::from_millis(500));
        fixture.run();
        let position = fixture.position();
        assert!((position[0] - 0.3).abs() < 0.0001);
        assert_eq!(fixture.offset.get(), position.to_array());

        fixture.input.borrow_mut().key_event(KeyCode::ArrowRight, ElementState::Released);
        fixture.time.borrow_mut().game_mut().advance(Duration::from_secs(1));
        fixture.run();
        let stopped = fixture.position();
        assert_eq!(stopped, position);
        assert_eq!(fixture.offset.get(), stopped.to_array());
    }

    #[test]
    fn movement_uses_scaled_and_paused_game_time() {
        let mut fixture = Fixture::new();
        fixture.input.borrow_mut().key_event(KeyCode::ArrowRight, ElementState::Pressed);
        fixture.time.borrow_mut().game_mut().set_scale(0.5);
        fixture.time.borrow_mut().game_mut().advance(Duration::from_secs(1));
        fixture.run();
        assert!((fixture.offset.get()[0] - 0.3).abs() < 0.0001);

        fixture.time.borrow_mut().game_mut().pause();
        fixture.time.borrow_mut().game_mut().advance(Duration::from_secs(1));
        fixture.run();
        assert!((fixture.offset.get()[0] - 0.3).abs() < 0.0001);
    }

    #[test]
    fn movement_accepts_wasd_and_analog_stick() {
        let mut fixture = Fixture::new();
        fixture.time.borrow_mut().game_mut().advance(Duration::from_secs(1));
        fixture.input.borrow_mut().key_event(KeyCode::KeyA, ElementState::Pressed);
        fixture.run();
        assert!((fixture.offset.get()[0] + 0.6).abs() < 0.0001);

        fixture.input.borrow_mut().key_event(KeyCode::KeyA, ElementState::Released);
        fixture.input.borrow_mut().gamepad_axis(GamepadAxis::LeftX, 0.6);
        fixture.run();
        assert!((fixture.offset.get()[0] + 0.3).abs() < 0.0001);
    }
}
