//! 游戏模块。
//! 包含[`Game`]。
use std::{
    cell::{Cell, Ref, RefCell, RefMut},
    rc::Rc,
    sync::Arc,
};

use crate::{
    ecs::{scheduler::Scheduler, world::World},
    event::EventEmitter,
    input::{InputSystem, gamepad::GamepadBackend},
    render::{
        pass::{PassChain, clear::ClearPass, triangle::TrianglePass},
        renderer::Renderer,
    },
    time::Time,
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{KeyCode, PhysicalKey},
    window::{Fullscreen, Window, WindowId},
};

/// 表示游戏的struct。
pub struct Game {
    name: String,
    scheduler: Scheduler,
    world: World,
    events: EventEmitter,
    input: Rc<RefCell<InputSystem>>,
    gamepad: Option<GamepadBackend>,
    focused: bool,
    time: Rc<RefCell<Time>>,
    triangle_offset: Rc<Cell<[f32; 2]>>,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
}
impl Game {
    pub fn new(name: &str) -> Game {
        let s_name = String::from(name);
        Game {
            name: s_name,
            scheduler: Scheduler::new(),
            world: World::new(),
            events: EventEmitter::new(),
            input: Rc::new(RefCell::new(InputSystem::new())),
            gamepad: None,
            focused: true,
            time: Rc::new(RefCell::new(Time::new())),
            triangle_offset: Rc::new(Cell::new([0.0; 2])),
            window: None,
            renderer: None,
        }
    }

    pub fn new_with_world(name: &str, world: World) -> Game {
        let s_name = String::from(name);
        Game {
            name: s_name,
            scheduler: Scheduler::new(),
            world: world,
            events: EventEmitter::new(),
            input: Rc::new(RefCell::new(InputSystem::new())),
            gamepad: None,
            focused: true,
            time: Rc::new(RefCell::new(Time::new())),
            triangle_offset: Rc::new(Cell::new([0.0; 2])),
            window: None,
            renderer: None,
        }
    }

    pub fn replace_world(&mut self, world: World) -> World {
        self.events.clear_pending();
        std::mem::replace(&mut self.world, world)
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub fn scheduler_mut(&mut self) -> &mut Scheduler {
        &mut self.scheduler
    }

    pub fn events_mut(&mut self) -> &mut EventEmitter {
        &mut self.events
    }

    pub fn input_mut(&self) -> RefMut<'_, InputSystem> {
        self.input.borrow_mut()
    }

    pub(crate) fn input_handle(&self) -> Rc<RefCell<InputSystem>> {
        Rc::clone(&self.input)
    }

    pub fn time(&self) -> Ref<'_, Time> {
        self.time.borrow()
    }

    pub fn time_mut(&self) -> RefMut<'_, Time> {
        self.time.borrow_mut()
    }

    pub(crate) fn time_handle(&self) -> Rc<RefCell<Time>> {
        Rc::clone(&self.time)
    }

    pub(crate) fn triangle_offset(&self) -> Rc<Cell<[f32; 2]>> {
        Rc::clone(&self.triangle_offset)
    }
}

// 和winit库有关的代码
impl ApplicationHandler for Game {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title(self.name.as_str())
            .with_inner_size(winit::dpi::LogicalSize::new(
                f64::from(1920),
                f64::from(1080),
            ))
            .with_fullscreen(Some(Fullscreen::Borderless(None)));
        let window = Arc::new(event_loop.create_window(attributes).unwrap());

        self.gamepad = match GamepadBackend::new() {
            Ok(gamepad) => Some(gamepad),
            Err(error) => {
                eprintln!("手柄输入初始化失败：{error}");
                None
            }
        };

        let mut renderer = Renderer::new(&window).expect("Vulkan renderer");

        let mut passes = PassChain::new();
        passes.push(ClearPass::new([0.05, 0.07, 0.12, 1.0]));
        passes.push(TrianglePass::new());
        renderer.set_passes(passes);

        self.window = Some(Arc::clone(&window));
        self.renderer = Some(renderer);
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_none_or(|window| window.id() != window_id)
        {
            return;
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }

            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }

            WindowEvent::RedrawRequested => {
                if let Some(gamepad) = &mut self.gamepad {
                    gamepad.poll(&mut self.input.borrow_mut(), self.focused);
                }
                self.time.borrow_mut().tick();
                self.scheduler.run(&mut self.world, &mut self.events);
                self.input.borrow_mut().end_frame();
                if let Some(renderer) = &mut self.renderer {
                    renderer.render(self.triangle_offset.get());
                }
            }

            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.input.borrow_mut().key_event(key, event.state);
                }
                let toggle = event.state == ElementState::Pressed
                    && !event.repeat
                    && event.physical_key == PhysicalKey::Code(KeyCode::F11);

                if toggle {
                    if let Some(window) = &self.window {
                        let target = match window.fullscreen() {
                            Some(_) => None,
                            None => Some(Fullscreen::Borderless(window.current_monitor())),
                        };

                        window.set_fullscreen(target);
                    }
                }
            }

            WindowEvent::Focused(false) => {
                self.focused = false;
                self.input.borrow_mut().clear_keyboard();
                self.input.borrow_mut().clear_mouse();
                if let Some(gamepad) = &mut self.gamepad {
                    gamepad.poll(&mut self.input.borrow_mut(), false);
                }
                self.input.borrow_mut().clear_gamepad();
                self.time.borrow_mut().set_focused(false);
            }
            WindowEvent::Focused(true) => {
                self.focused = true;
                self.time.borrow_mut().set_focused(true);
            }

            WindowEvent::MouseInput { state, button, .. } => {
                self.input.borrow_mut().mouse_event(button, state);
            }

            WindowEvent::CursorMoved { .. } => {}

            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::component::Component;

    struct Counter(u32);
    impl Component for Counter {}

    struct Increment;

    #[test]
    fn replacing_world_discards_pending_events_but_keeps_listeners() {
        let mut game = Game::new("test");
        let old_entity = game.world_mut().spawn();
        let mut next = World::new();
        let new_entity = next.spawn();
        assert_eq!(old_entity, new_entity);
        next.insert(new_entity, Counter(0));

        game.events_mut().on::<Increment>(move |_, world| {
            world.get_mut::<Counter>(new_entity).unwrap().0 += 1;
        });
        game.events_mut().emit(Increment);
        game.replace_world(next);
        game.scheduler.run(&mut game.world, &mut game.events);
        assert_eq!(game.world().get::<Counter>(new_entity).unwrap().0, 0);

        game.events_mut().emit(Increment);
        game.scheduler.run(&mut game.world, &mut game.events);
        assert_eq!(game.world().get::<Counter>(new_entity).unwrap().0, 1);
    }

    #[test]
    fn movement_system_updates_render_offset_and_stops_on_release() {
        let mut game = Game::new("test");
        crate::demo::install(&mut game);

        game.input
            .borrow_mut()
            .key_event(KeyCode::ArrowRight, ElementState::Pressed);
        game.time_mut().game_mut().advance(std::time::Duration::from_millis(500));
        game.scheduler.run(&mut game.world, &mut game.events);
        let position = game
            .world
            .query::<&crate::demo::Position>()
            .iter()
            .next()
            .unwrap()
            .0;
        assert!((position[0] - 0.3).abs() < 0.0001);
        assert_eq!(game.triangle_offset.get(), position.to_array());

        game.input
            .borrow_mut()
            .key_event(KeyCode::ArrowRight, ElementState::Released);
        game.time_mut().game_mut().advance(std::time::Duration::from_secs(1));
        game.scheduler.run(&mut game.world, &mut game.events);
        let stopped = game
            .world
            .query::<&crate::demo::Position>()
            .iter()
            .next()
            .unwrap()
            .0;
        assert_eq!(stopped, position);
        assert_eq!(game.triangle_offset.get(), stopped.to_array());
    }

    #[test]
    fn movement_uses_scaled_and_paused_game_time() {
        let mut game = Game::new("test");
        crate::demo::install(&mut game);
        game.input_mut().key_event(KeyCode::ArrowRight, ElementState::Pressed);
        game.time_mut().game_mut().set_scale(0.5);
        game.time_mut().game_mut().advance(std::time::Duration::from_secs(1));
        game.scheduler.run(&mut game.world, &mut game.events);
        assert!((game.triangle_offset.get()[0] - 0.3).abs() < 0.0001);

        game.time_mut().game_mut().pause();
        game.time_mut().game_mut().advance(std::time::Duration::from_secs(1));
        game.scheduler.run(&mut game.world, &mut game.events);
        assert!((game.triangle_offset.get()[0] - 0.3).abs() < 0.0001);
    }

    #[test]
    fn movement_accepts_wasd_and_analog_stick() {
        use crate::input::GamepadAxis;

        let mut game = Game::new("test");
        crate::demo::install(&mut game);
        game.time_mut().game_mut().advance(std::time::Duration::from_secs(1));
        game.input_mut()
            .key_event(KeyCode::KeyA, ElementState::Pressed);
        game.scheduler.run(&mut game.world, &mut game.events);
        assert!((game.triangle_offset.get()[0] + 0.6).abs() < 0.0001);

        game.input_mut()
            .key_event(KeyCode::KeyA, ElementState::Released);
        game.input_mut().gamepad_axis(GamepadAxis::LeftX, 0.6);
        game.scheduler.run(&mut game.world, &mut game.events);
        assert!((game.triangle_offset.get()[0] + 0.3).abs() < 0.0001);
    }
}
