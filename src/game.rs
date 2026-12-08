//! 游戏模块。
//! 包含[`Game`]。
use std::{
    cell::{Ref, RefCell, RefMut},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    ecs::{scheduler::Scheduler, world::World},
    event::EventEmitter,
    input::{InputSystem, gamepad::GamepadBackend},
    render::{pass::PassChain, renderer::Renderer},
    time::Time,
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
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
    frame_interval: Option<Duration>,
    last_frame: Option<Instant>,
    passes: Option<PassChain>,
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
            frame_interval: None,
            last_frame: None,
            passes: Some(PassChain::new()),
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
            frame_interval: None,
            last_frame: None,
            passes: Some(PassChain::new()),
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

    pub fn input_handle(&self) -> Rc<RefCell<InputSystem>> {
        Rc::clone(&self.input)
    }

    pub fn time(&self) -> Ref<'_, Time> {
        self.time.borrow()
    }

    pub fn time_mut(&self) -> RefMut<'_, Time> {
        self.time.borrow_mut()
    }

    pub fn time_handle(&self) -> Rc<RefCell<Time>> {
        Rc::clone(&self.time)
    }

    /// 设置游戏帧率上限；`None` 表示不限帧。
    ///
    /// 帧率限制基于真实时间，不保证实际帧率达到目标值。
    ///
    /// # Panics
    ///
    /// 帧率为零或超过十亿时触发断言。
    pub fn set_frame_rate_limit(&mut self, fps: Option<u32>) {
        self.frame_interval = fps.map(|fps| {
            assert!((1..=1_000_000_000).contains(&fps), "帧率必须在 1 到 1000000000 之间");
            Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps)))
        });
    }

    fn next_frame_deadline(&self) -> Option<Instant> {
        Some(self.last_frame? + self.frame_interval?)
    }

    /// 设置渲染 pass 链；窗口创建后替换时会先等待设备空闲。
    pub fn set_passes(&mut self, passes: PassChain) {
        if let Some(renderer) = &mut self.renderer {
            renderer.set_passes(passes);
        } else {
            self.passes = Some(passes);
        }
    }
}

// 和winit库有关的代码
impl ApplicationHandler for Game {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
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

        renderer.set_passes(self.passes.take().unwrap_or_default());

        self.window = Some(window);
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
                let now = Instant::now();
                if self.next_frame_deadline().is_some_and(|deadline| now < deadline) {
                    return;
                }
                self.last_frame = Some(now);
                if let Some(gamepad) = &mut self.gamepad {
                    gamepad.poll(&mut self.input.borrow_mut(), self.focused);
                }
                self.time.borrow_mut().tick();
                self.scheduler.run(&mut self.world, &mut self.events);
                self.input.borrow_mut().end_frame();
                if let Some(renderer) = &mut self.renderer {
                    renderer.render();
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            match self.next_frame_deadline() {
                Some(deadline) if Instant::now() < deadline => {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
                }
                Some(_) => {
                    event_loop.set_control_flow(ControlFlow::Wait);
                    window.request_redraw();
                }
                None => {
                    event_loop.set_control_flow(ControlFlow::Poll);
                    window.request_redraw();
                }
            }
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
    fn frame_limit_tracks_deadlines_and_can_be_changed() {
        let mut game = Game::new("test");
        let start = Instant::now();
        game.last_frame = Some(start);
        assert_eq!(game.next_frame_deadline(), None);
        game.set_frame_rate_limit(Some(60));
        assert_eq!(game.next_frame_deadline(), Some(start + Duration::from_nanos(16_666_667)));
        game.set_frame_rate_limit(Some(30));
        assert_eq!(game.next_frame_deadline(), Some(start + Duration::from_nanos(33_333_334)));
        game.set_frame_rate_limit(None);
        assert_eq!(game.next_frame_deadline(), None);
    }

    #[test]
    #[should_panic(expected = "帧率必须在")]
    fn frame_limit_rejects_zero() {
        Game::new("test").set_frame_rate_limit(Some(0));
    }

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

}
