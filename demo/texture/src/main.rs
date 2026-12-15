mod texture;

use magatroid::{
    game::Game,
    render::pass::{PassChain, clear::ClearPass},
    resource::{DirectorySource, Image, ResourceManager},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 使用项目目录挂载资源，不依赖启动时的工作目录。
    let mut resources = ResourceManager::new();
    let asset_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    resources.mount("demo", DirectorySource::new(asset_dir)?)?;
    let image = resources.load::<Image>("demo:/planet.png")?;

    let event_loop = winit::event_loop::EventLoop::new()?;
    let mut game = Game::new("Magatroid 纹理演示");
    let mut passes = PassChain::new();
    passes.push(ClearPass::new([0.025, 0.035, 0.07, 1.0]));
    passes.push(texture::TexturePass::new(image));
    game.set_passes(passes);
    event_loop.run_app(&mut game)?;
    Ok(())
}
