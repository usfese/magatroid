# magatroid

使用 Rust 开发的通用游戏引擎，包含 ECS、输入、时间和 Vulkan 渲染模块。

根目录是 `magatroid` 库 crate，`demo/` 是依赖该库的独立可执行 crate。检查整个工作区：

```sh
cargo check --workspace --all-targets
```

用户文档：[输入、时间与 ECS 使用指南](docs/user-guide.md)。

## TODO

### Demo

- [x] 记录方向键的按下、释放与持续按住状态
- [x] 计算帧间隔 `delta_time`
- [x] 通过 system 根据输入和帧间隔更新实体的 `Position`
- [x] 将实体位置传给 `TrianglePass`，用方向键控制三角形移动
- [x] 验证松键后停止移动，以及窗口尺寸变化后的渲染

运行 `cargo run -p magatroid-demo` 后使用方向键、WASD、手柄方向键或左摇杆移动三角形；F11 切换全屏。窗口失焦时释放输入。

### 输入

- [x] 键盘、鼠标按钮及单手柄输入
- [x] 动作绑定、解除绑定与多个输入源聚合
- [x] 二维方向向量、圆形死区和斜向归一化
- [ ] 输入映射配置持久化
- [ ] 多玩家设备分配

游戏通过 `Game::input_mut()` 配置动作；动作名用 `StringId::new` 转换一次并缓存，绑定和查询均使用 `StringId`。`get_vector` 分别计算键盘、鼠标和手柄的方向，取长度最大的设备；长度相同时依次优先键盘、鼠标、手柄。同一设备的相反方向相抵，应用圆形死区。手柄使用 `gilrs`：首个产生有效输入的手柄获得控制权，断开后等待其他手柄输入；Linux 编译需要 `libudev` 开发文件。

### 时间

`Game::time()` / `time_mut()` 访问共享时间：`real_delta`、`real_elapsed` 不受游戏倍率影响；`game()` 的 `Clock` 支持倍率、暂停及累计时间。独立 `Clock` 可用真实帧间隔手动推进。真实时间包含窗口失焦时段；游戏时间失焦暂停，恢复后的首帧不计入失焦间隔。

`Timer` 支持单次和循环，`tick(Duration)` 返回本次完成次数；`Stopwatch` 用于累计计时。时间值使用 `std::time::Duration`，可按需转换为秒、毫秒或纳秒。

### ECS

- [x] Entity系统
- [x] Component系统
- [x] System查询
- [x] System顺序运行与阶段末事件分发
- [x] 类型化事件队列、监听器与延迟分发
- [x] 延迟应用 `WorldCommands`
- [ ] System并行运行
- [ ] System自动拓扑排序

`Game` 在重绘时按阶段运行 system；每个 system 后应用 `WorldCommands`，每个阶段结束后分发事件。通过 `scheduler_mut()` 注册 system，通过 `events_mut()` 注册监听器和发送事件。替换 World 会清空待分发事件，但保留 system 和监听器；调用方须自行更新它们捕获的旧实体 ID。

### 渲染器

- [x] 渲染基本窗口
- [x] 动态渲染彩色三角形
- [x] 按注册顺序执行模块化 pass
- [ ] forward+模块化可插拔渲染器架构
- [ ] 帧图
- [ ] 无绑定纹理
- [ ] 管线布局生成和管线缓存
- [ ] GPU异步计算着色器接口
- [ ] 网格着色器
- [ ] 集群光照
- [ ] 稀疏资源支持的立方体纹理阴影
- [ ] 可变速率着色
- [ ] 体积雾
- [ ] MSAA和TAA模块实现
- [ ] 光追管线
- [ ] 全局光照
- [ ] 光追反射

三角形 shader 源码位于 `demo/src/shaders/`。修改后，用以下命令更新随程序内嵌的 SPIR-V：

```sh
glslc --target-env=vulkan1.3 demo/src/shaders/triangle.vert -o demo/src/shaders/triangle.vert.spv
glslc --target-env=vulkan1.3 demo/src/shaders/triangle.frag -o demo/src/shaders/triangle.frag.spv
```

### 底层技术支持

- [ ] 基础IO
- [ ] 资源定义
- [ ] 异步加载资源和并行写入命令缓冲区

## 参考资源

- [Mastering-Graphics-Programming-with-Vulkan](https://github.com/PacktPublishing/Mastering-Graphics-Programming-with-Vulkan)
- Gregory, Jason. *Game Engine Architecture (2nd Edition)*. A K Peters/CRC Press, 2014. [ISBN: 9781466560017](https://books.google.com/books?id=MCQbBAAAQBAJ).
- Graham Sellers, with contributions from John Kessenich. *Vulkan Programming Guide: The Official Guide to Learning Vulkan*. Addison-Wesley Professional, 2016. [ISBN: 9780134464688](https://www.informit.com/store/vulkan-programming-guide-the-official-guide-to-learning-9780134464688).
- Graham Sellers, Richard S. Wright Jr., and Nicholas Haemel. *OpenGL SuperBible: Comprehensive Tutorial and Reference (7th Edition)*. Addison-Wesley Professional, 2015. [ISBN: 9780672337475](https://www.informit.com/store/opengl-superbible-comprehensive-tutorial-and-reference-9780672337475).
