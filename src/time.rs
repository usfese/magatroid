//! 游戏帧时钟。

use std::time::Instant;

/// 使用单调时钟计算相邻帧之间的秒数。
#[derive(Default)]
pub struct FrameClock {
    previous: Option<Instant>,
}

impl FrameClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// 首帧返回零，后续帧返回自上一帧以来的秒数。
    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let elapsed = self.previous.map_or(0.0, |previous| now.duration_since(previous).as_secs_f32());
        self.previous = Some(now);
        elapsed
    }

    /// 重置后下一帧返回零。
    pub fn reset(&mut self) {
        self.previous = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_tick_and_reset_are_zero() {
        let mut clock = FrameClock::new();
        assert_eq!(clock.tick(), 0.0);
        clock.tick();
        clock.reset();
        assert_eq!(clock.tick(), 0.0);
    }
}
