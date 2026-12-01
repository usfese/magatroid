mod demo;
mod triangle;

use std::{cell::Cell, rc::Rc};

use magatroid::{
    game::Game,
    render::pass::{PassChain, clear::ClearPass},
};
use triangle::TrianglePass;

fn main() {
    let event_loop = winit::event_loop::EventLoop::new().expect("event loop");
    let mut game = Game::new("Magatroid Demo");
    let offset = Rc::new(Cell::new([0.0; 2]));
    demo::install(&mut game, Rc::clone(&offset));
    let mut passes = PassChain::new();
    passes.push(ClearPass::new([0.05, 0.07, 0.12, 1.0]));
    passes.push(TrianglePass::new(offset));
    game.set_passes(passes);
    event_loop.run_app(&mut game).expect("run app");
}
