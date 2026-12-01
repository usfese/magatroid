//! 真实时间与可暂停、可调速的游戏时钟。

use std::time::{Duration, Instant};

/// 由调用方推进的可调速时钟。
#[derive(Debug, Clone)]
pub struct Clock {
    delta: Duration,
    elapsed: Duration,
    scale: f64,
    paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self { delta: Duration::ZERO, elapsed: Duration::ZERO, scale: 1.0, paused: false }
    }
}

impl Clock {
    pub fn new() -> Self {
        Self::default()
    }

    /// 上次推进的游戏时间；暂停时推进为零。
    pub fn delta(&self) -> Duration {
        self.delta
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// 设置时间倍率。
    ///
    /// # Panics
    ///
    /// 倍率为负数或非有限值时触发断言。
    pub fn set_scale(&mut self, scale: f64) {
        assert!(scale.is_finite() && scale >= 0.0, "时间倍率必须为有限的非负数");
        self.scale = scale;
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.delta = Duration::ZERO;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// 按当前倍率推进；暂停时不累计时间。
    ///
    /// # Panics
    ///
    /// 倍率转换或累计时间超出 `Duration` 范围时触发 panic。
    pub fn advance(&mut self, delta: Duration) {
        let scaled = if self.paused || self.scale == 0.0 {
            Duration::ZERO
        } else if self.scale == 1.0 {
            // 避免浮点转换损失较大时间值的纳秒精度。
            delta
        } else {
            delta.mul_f64(self.scale)
        };
        let elapsed = self.elapsed.checked_add(scaled).expect("时钟累计时间溢出");
        self.delta = scaled;
        self.elapsed = elapsed;
    }
}

/// 基于单调时钟采样真实时间，并自动推进游戏时钟。
#[derive(Debug)]
pub struct Time {
    started: Instant,
    previous: Instant,
    game_previous: Option<Instant>,
    real_delta: Duration,
    real_elapsed: Duration,
    focused: bool,
    game: Clock,
}

impl Default for Time {
    fn default() -> Self {
        Self::new()
    }
}

impl Time {
    pub fn new() -> Self {
        Self::at(Instant::now())
    }

    fn at(now: Instant) -> Self {
        Self {
            started: now,
            previous: now,
            game_previous: None,
            real_delta: Duration::ZERO,
            real_elapsed: Duration::ZERO,
            focused: true,
            game: Clock::new(),
        }
    }

    /// 采样真实时间；游戏首帧和焦点恢复后的首帧不推进。
    pub fn tick(&mut self) {
        self.tick_at(Instant::now());
    }

    fn tick_at(&mut self, now: Instant) {
        let real_delta = now.checked_duration_since(self.previous).expect("时间采样必须单调递增");
        let real_elapsed = now.checked_duration_since(self.started).expect("时间采样早于创建时刻");
        let game_delta = if self.focused {
            self.game_previous.map_or(Duration::ZERO, |previous| {
                now.checked_duration_since(previous).expect("时间采样必须单调递增")
            })
        } else {
            Duration::ZERO
        };
        self.game.advance(game_delta);
        self.previous = now;
        self.real_delta = real_delta;
        self.real_elapsed = real_elapsed;
        self.game_previous = if self.focused { Some(now) } else { None };
    }

    /// 在窗口焦点事件中调用，即使失焦期间没有重绘也不会累计失焦间隔。
    /// 不改变游戏时钟的手动暂停状态。
    pub fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.game_previous = None;
            // 焦点变化后，不再暴露上一帧的游戏时间。
            self.game.advance(Duration::ZERO);
        }
    }

    pub fn real_delta(&self) -> Duration {
        self.real_delta
    }

    pub fn real_elapsed(&self) -> Duration {
        self.real_elapsed
    }

    pub fn game(&self) -> &Clock {
        &self.game
    }

    pub fn game_mut(&mut self) -> &mut Clock {
        &mut self.game
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_and_real_time_start_at_creation() {
        let start = Instant::now();
        let mut time = Time::at(start);
        time.tick_at(start + Duration::from_secs(2));
        assert_eq!(time.real_delta(), Duration::from_secs(2));
        assert_eq!(time.real_elapsed(), Duration::from_secs(2));
        assert_eq!(time.game().delta(), Duration::ZERO);
        time.tick_at(start + Duration::from_secs(5));
        assert_eq!(time.real_delta(), Duration::from_secs(3));
        assert_eq!(time.real_elapsed(), Duration::from_secs(5));
        assert_eq!(time.game().delta(), Duration::from_secs(3));
        assert_eq!(time.game().elapsed(), Duration::from_secs(3));
    }

    #[test]
    fn focus_transitions_without_redraw_skip_unfocused_interval() {
        let start = Instant::now();
        let mut time = Time::at(start);
        time.tick_at(start);
        time.tick_at(start + Duration::from_secs(1));
        time.set_focused(false);
        time.set_focused(true);
        time.tick_at(start + Duration::from_secs(11));
        assert_eq!(time.real_delta(), Duration::from_secs(10));
        assert_eq!(time.real_elapsed(), Duration::from_secs(11));
        assert_eq!(time.game().delta(), Duration::ZERO);
        assert_eq!(time.game().elapsed(), Duration::from_secs(1));
        time.tick_at(start + Duration::from_secs(12));
        assert_eq!(time.game().elapsed(), Duration::from_secs(2));
    }

    #[test]
    fn unfocused_redraw_and_manual_pause_are_independent() {
        let start = Instant::now();
        let mut time = Time::at(start);
        time.game_mut().set_scale(2.0);
        time.tick_at(start);
        time.set_focused(false);
        time.game_mut().pause();
        time.tick_at(start + Duration::from_secs(2));
        assert_eq!(time.game().delta(), Duration::ZERO);
        time.set_focused(true);
        time.tick_at(start + Duration::from_secs(3));
        time.tick_at(start + Duration::from_secs(4));
        assert!(time.game().is_paused());
        assert_eq!(time.game().scale(), 2.0);
        assert_eq!(time.game().elapsed(), Duration::ZERO);
        time.game_mut().resume();
        time.tick_at(start + Duration::from_secs(5));
        assert_eq!(time.game().delta(), Duration::from_secs(2));
        assert_eq!(time.game().elapsed(), Duration::from_secs(2));
        assert_eq!(time.real_elapsed(), Duration::from_secs(5));
    }

    #[test]
    fn scale_pause_and_manual_advance() {
        let mut clock = Clock::new();
        clock.set_scale(0.5);
        clock.advance(Duration::from_millis(3));
        assert_eq!(clock.delta(), Duration::from_micros(1500));
        clock.pause();
        clock.advance(Duration::from_secs(10));
        assert_eq!(clock.delta(), Duration::ZERO);
        clock.resume();
        clock.advance(Duration::from_secs(2));
        assert_eq!(clock.elapsed(), Duration::from_micros(1_001_500));
        clock.set_scale(0.0);
        clock.advance(Duration::MAX);
        assert_eq!(clock.delta(), Duration::ZERO);
    }

    #[test]
    fn long_accumulation_preserves_nanoseconds() {
        let mut clock = Clock::new();
        clock.advance(Duration::from_secs(1 << 40));
        for _ in 0..1000 {
            clock.advance(Duration::from_nanos(1));
        }
        assert_eq!(clock.elapsed(), Duration::new(1 << 40, 1000));
    }

    #[test]
    fn invalid_scales_panic() {
        for scale in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(std::panic::catch_unwind(|| Clock::new().set_scale(scale)).is_err());
        }
    }

    #[test]
    #[should_panic(expected = "时钟累计时间溢出")]
    fn accumulated_overflow_panics() {
        let mut clock = Clock::new();
        clock.advance(Duration::MAX);
        clock.advance(Duration::from_nanos(1));
    }

    #[test]
    #[should_panic]
    fn scaled_overflow_panics() {
        let mut clock = Clock::new();
        clock.set_scale(2.0);
        clock.advance(Duration::MAX);
    }
}
