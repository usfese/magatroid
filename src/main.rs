mod demo;
mod ecs;
mod event;
mod game;
mod input;
mod render;
mod string_id;
mod time;

use crate::game::Game;

fn main() {
    let event_loop = winit::event_loop::EventLoop::new().expect("event loop");
    let mut game = Game::new("RGame");
    demo::install(&mut game);
    event_loop.run_app(&mut game).expect("run app");
}
