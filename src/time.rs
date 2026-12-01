//! 游戏时钟、计时器与秒表。

pub mod clock;
pub mod timer;

pub use clock::{Clock, Time};
pub use timer::{Stopwatch, Timer, TimerMode};
