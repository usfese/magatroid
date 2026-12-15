# Magatroid 用户指南

本文介绍现有接口。基本示例见 [`demo/basic/`](../demo/basic/)，运行方式为 `cargo run -p magatroid-demo`；纹理显示示例见 [`demo/texture/`](../demo/texture/)，运行方式为 `cargo run -p magatroid-texture-demo`。

## 输入

通过 `Game::input_mut()` 配置动作绑定。动作名使用 `StringId`，在初始化时创建并缓存 ID，而不是在每帧重复转换。以下代码中的 `game` 是 `Game` 实例：

```rust
use magatroid::{input::{Binding, GamepadButton}, string_id::StringId};
use winit::keyboard::KeyCode;

let jump = StringId::new("jump");
{
    let mut input = game.input_mut();
    input.bind(jump, Binding::Key(KeyCode::Space));
    input.bind(jump, Binding::GamepadButton(GamepadButton::South));
}
```

- `pressed(id)` / `released(id)`：本帧是否出现按下 / 释放边沿，`held(id)`：强度是否大于 `0.5`，`strength(id)`：当前强度。
- 多个来源绑定同一动作时取最大强度，重复绑定不会增加条目。使用 `unbind` 或 `clear_bindings` 解除绑定。
- `get_vector(left, right, up, down, deadzone)` 分别计算键盘、鼠标和手柄的方向，选长度最大的设备，长度相同时依次优先键盘、鼠标、手柄。同一设备的相反方向相抵，结果右、下为正，应用圆形死区并限制长度为 1。
- `Game` 在执行所有 system 后调用 `end_frame()`，清除本帧按下和释放边沿。失焦时清除设备输入。
- 手柄由 `gilrs` 提供，首个产生有效输入的手柄获得控制权，断开后等待其他手柄输入。Linux 编译需要 `libudev` 开发文件。

## 时间

通过 `Game::time()` / `time_mut()` 访问共享时间，在 system 闭包中可捕获 `game.time_handle()`。

可在运行事件循环前设置帧率上限：

```rust
game.set_frame_rate_limit(Some(60)); // 最多每秒 60 帧
game.set_frame_rate_limit(None);     // 不限帧（默认）
```

帧率必须在 1 到 1,000,000,000 之间。

```rust
// 正常速度的 0.5 倍，倍率必须是有限的非负数。
game.time_mut().game_mut().set_scale(0.5);

let time = game.time();
let game_delta_seconds = time.game().delta().as_secs_f32();
let real_elapsed_ms = time.real_elapsed().as_millis();
```

`real_delta()` / `real_elapsed()` 不受游戏倍率影响，真实时间包含窗口失焦时段。`game()` 的 `Clock` 支持倍率、`pause()` / `resume()` 和累计时间，游戏时间失焦时不推进，恢复焦点后的首帧不计入失焦间隔。

可创建独立 `Clock`，并用选定的时间增量手动调用 `advance(delta)`，例如以 `real_delta()` 推进不受游戏慢动作影响的 UI 时钟。时钟值使用 `std::time::Duration`，按需转换为秒、毫秒或纳秒。

`Timer` 由调用方提供时间增量，选择游戏时间或真实时间决定它是否受暂停和倍率影响：

```rust
use std::time::Duration;
use magatroid::time::{Timer, TimerMode};

let mut timer = Timer::new(Duration::from_secs(1), TimerMode::Repeating);
timer.set_scale(0.5); // 计时器自身倍率，叠加在传入的 delta 上。
// 在每次更新时传入选定时钟的 delta。
let completed = timer.tick(Duration::from_millis(250));
```

`TimerMode::Once` 到期一次后停止，`TimerMode::Repeating` 循环计时。`tick` 返回本次完成的周期数，因此长帧可以跨越多个周期。周期不能为零。`Timer` 的倍率默认为 1，必须是有限非负数，传入游戏时间时与游戏倍率叠加，`reset()` 保留倍率。`Stopwatch` 用于累加已过去的时间，计时器和秒表均支持暂停、恢复和重置。

## 资源

`ResourceManager` 同步加载已挂载来源中的文件。路径格式为 `挂载名:/相对路径`：

```rust,no_run
use magatroid::resource::{Blob, DirectorySource, ResourceManager, ZipSource};

let mut resources = ResourceManager::new();
resources.mount("game", DirectorySource::new("./assets")?)?;
resources.mount("pack", ZipSource::new("./assets.zip")?)?;
let data = resources.load::<Blob>("game:/shaders/example.spv")?;
let text = resources.load::<String>("pack:/config.txt")?;
resources.unmount("game"); // 已取得的句柄仍可使用
# Ok::<(), Box<dyn std::error::Error>>(())
```

来源通过 `ResourceSource` 实现，也可以由用户自定义。ZIP 来源支持未压缩和 Deflate 条目，加载时会将条目完整读入内存，适用于可信资源包。同一挂载点、规范化路径和资源类型共享缓存。`clear_unused()` 清理没有外部句柄或其他资源引用的缓存项，重新挂载同名来源不会复用旧缓存。路径不能通过 `..` 越过挂载根目录；目录中的符号链接仍可能指向外部，因此该接口不是安全沙箱。

自定义类型可实现 `Resource`，其 `load` 接收文件字节和 `LoadContext`。通过 `context.load_relative::<T>(path)` 加载相对于当前文件的依赖，依赖成环或加载失败会返回错误。

`resources.load::<Image>("game:/textures/player.png")` 可同步加载 PNG 或 JPEG，并缓存 CPU 图片。`Image::width()`、`height()` 返回像素尺寸，`pixels()` 返回按从上到下、从左到右排列的 RGBA8 字节。解码结果不保留颜色配置和方向等元数据，高位深图片会转换为 8 位；图片不指定 GPU 的 sRGB 或线性格式。

## ECS 与调度

游戏通过 `Game::world_mut()` 创建实体和添加组件，通过 `scheduler_mut()` 注册 system。每种组件都需要显式实现 `Component`。例如：

```rust
use magatroid::ecs::{
    access::Access,
    component::Component,
    system::Phase,
};

struct Position(f32);
impl Component for Position {}

let entity = game.world_mut().spawn();
game.world_mut().insert(entity, Position(0.0));

game.scheduler_mut().add_system::<&mut Position, _>(
    "move",
    Phase::Update,
    Access::new(),
    |mut query, _commands, _events| {
        query.for_each(|position| position.0 += 1.0);
    },
);
```

`World::query` 支持只读查询，`World::query_mut` 支持可变查询。可变查询持有对 `World` 的独占借用，存活期间不能增删实体或组件。需要在 system 内修改世界结构时，通过 `WorldCommands::push` 延迟执行。

`Game` 在重绘时按 `Input → Update → Physics → PostUpdate → Graphics` 的顺序执行阶段，每个 system 后应用它的 `WorldCommands`，每个阶段结束后分发事件。同一阶段内按注册顺序执行。通过 `events_mut()` 注册监听器和发送事件，不同事件类型之间的分发顺序不保证。

`Game::replace_world` 会清空待分发事件，但保留 system 和监听器。`EntityId` 属于创建它的 `World`，切换世界后，调用方必须更新 system 或监听器捕获的旧实体 ID，不能把它们用于新世界。
