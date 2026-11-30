//! 游戏模块。
//! 包含[`Game`]。
use std::sync::Arc;

use crate::{
    ecs::{scheduler::Scheduler, world::World},
    event::EventEmitter,
    render::{
        pass::{PassChain, clear::ClearPass, triangle::TrianglePass},
        renderer::Renderer,
    },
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
                self.scheduler.run(&mut self.world, &mut self.events);
                if let Some(renderer) = &mut self.renderer {
                    renderer.render();
                }
            }

            WindowEvent::KeyboardInput { event, .. } => {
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

            WindowEvent::MouseInput { .. } => {}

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
}
