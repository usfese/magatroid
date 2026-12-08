//! 基于调用方提供的时间增量的计时器。

use std::time::Duration;

/// 计时器到期后的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    /// 到期一次后停止。
    Once,
    /// 到期后从头继续计时。
    Repeating,
}

/// 可暂停的单次或重复计时器。
#[derive(Debug, Clone)]
pub struct Timer {
    duration: Duration,
    elapsed: Duration,
    scale: f64,
    mode: TimerMode,
    finished: bool,
    paused: bool,
}

impl Timer {
    /// 创建指定周期和模式的计时器。
    ///
    /// # Panics
    ///
    /// 如果 `duration` 为零则 panic。
    pub fn new(duration: Duration, mode: TimerMode) -> Self {
        assert!(!duration.is_zero(), "计时器周期不能为零");
        Self {
            duration,
            elapsed: Duration::ZERO,
            scale: 1.0,
            mode,
            finished: false,
            paused: false,
        }
    }

    /// 按自身倍率推进计时器，返回此次跨越的周期数。暂停时不会推进。
    ///
    /// # Panics
    ///
    /// 缩放后的时间增量超出 `Duration` 范围时触发 panic。
    pub fn tick(&mut self, delta: Duration) -> u128 {
        if self.paused || (self.mode == TimerMode::Once && self.finished) {
            return 0;
        }
        let delta = if self.scale == 0.0 {
            Duration::ZERO
        } else if self.scale == 1.0 {
            delta
        } else {
            delta.mul_f64(self.scale)
        };

        // 两个 Duration 的纳秒数之和远小于 u128::MAX，避免 Duration 相加溢出。
        let total = self.elapsed.as_nanos() + delta.as_nanos();
        let period = self.duration.as_nanos();
        let cycles = total / period;
        match self.mode {
            TimerMode::Once if cycles > 0 => {
                self.elapsed = self.duration;
                self.finished = true;
                1
            }
            TimerMode::Once => {
                self.elapsed = duration_from_nanos(total);
                0
            }
            TimerMode::Repeating => {
                self.elapsed = duration_from_nanos(total % period);
                self.finished = cycles > 0;
                cycles
            }
        }
    }

    /// 返回已计时间；重复计时器返回当前周期内的余量。
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// 返回计时周期。
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// 返回计时器自身的时间倍率。
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// 设置计时器自身的时间倍率；与传入的时间增量叠加。
    ///
    /// # Panics
    ///
    /// 倍率为负数或非有限值时触发断言。
    pub fn set_scale(&mut self, scale: f64) {
        assert!(scale.is_finite() && scale >= 0.0, "时间倍率必须为有限的非负数");
        self.scale = scale;
    }

    /// 单次计时器到期后保持为真；重复计时器表示最近一次有效推进是否跨越周期。
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// 清除计时进度和完成状态，保留暂停状态。
    pub fn reset(&mut self) {
        self.elapsed = Duration::ZERO;
        self.finished = false;
    }

    /// 暂停计时。
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// 恢复计时。
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// 返回是否暂停。
    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

// 调用方保证纳秒数可表示为 Duration。
fn duration_from_nanos(nanos: u128) -> Duration {
    const NANOS_PER_SEC: u128 = 1_000_000_000;
    Duration::new((nanos / NANOS_PER_SEC) as u64, (nanos % NANOS_PER_SEC) as u32)
}

/// 可暂停的累计计时器；超过 Duration 的最大值时饱和。
#[derive(Debug, Clone, Default)]
pub struct Stopwatch {
    elapsed: Duration,
    paused: bool,
}

impl Stopwatch {
    /// 创建从零开始的秒表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 推进秒表，暂停时不会推进。
    pub fn tick(&mut self, delta: Duration) {
        if !self.paused {
            self.elapsed = self.elapsed.saturating_add(delta);
        }
    }

    /// 返回累计时间。
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// 清除累计时间，保留暂停状态。
    pub fn reset(&mut self) {
        self.elapsed = Duration::ZERO;
    }

    /// 暂停计时。
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// 恢复计时。
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// 返回是否暂停。
    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

#[cfg(test)]
mod tests {
    use super::{Stopwatch, Timer, TimerMode};
    use std::time::Duration;

    #[test]
    #[should_panic(expected = "计时器周期不能为零")]
    fn zero_period_panics() {
        Timer::new(Duration::ZERO, TimerMode::Repeating);
    }

    #[test]
    fn once_stops_at_boundary_and_can_reset() {
        let mut timer = Timer::new(Duration::from_secs(2), TimerMode::Once);
        assert_eq!(timer.duration(), Duration::from_secs(2));
        assert_eq!(timer.tick(Duration::ZERO), 0);
        assert_eq!(timer.tick(Duration::from_secs(1)), 0);
        assert!(!timer.finished());
        assert_eq!(timer.tick(Duration::from_secs(1)), 1);
        assert!(timer.finished());
        assert_eq!(timer.elapsed(), timer.duration());
        assert_eq!(timer.tick(Duration::MAX), 0);
        timer.reset();
        assert!(!timer.finished());
        assert_eq!(timer.elapsed(), Duration::ZERO);
        assert_eq!(timer.tick(Duration::MAX), 1);
        assert_eq!(timer.elapsed(), timer.duration());
    }

    #[test]
    fn repeating_counts_cycles_and_keeps_remainder() {
        let mut timer = Timer::new(Duration::from_millis(100), TimerMode::Repeating);
        assert_eq!(timer.tick(Duration::from_millis(350)), 3);
        assert_eq!(timer.elapsed(), Duration::from_millis(50));
        assert!(timer.finished());
        assert_eq!(timer.tick(Duration::ZERO), 0);
        assert!(!timer.finished());
        assert_eq!(timer.tick(Duration::from_millis(50)), 1);
        assert_eq!(timer.elapsed(), Duration::ZERO);
        assert!(timer.finished());
    }

    #[test]
    fn timer_pause_resume_and_reset_preserve_pause() {
        let mut timer = Timer::new(Duration::from_secs(1), TimerMode::Repeating);
        timer.tick(Duration::from_millis(500));
        timer.pause();
        assert!(timer.is_paused());
        assert_eq!(timer.tick(Duration::from_secs(10)), 0);
        assert_eq!(timer.elapsed(), Duration::from_millis(500));
        timer.reset();
        assert!(timer.is_paused());
        timer.resume();
        assert!(!timer.is_paused());
        assert_eq!(timer.tick(Duration::from_secs(1)), 1);
    }

    #[test]
    fn timer_scale_changes_progress_and_preserves_reset() {
        let mut timer = Timer::new(Duration::from_secs(1), TimerMode::Repeating);
        timer.set_scale(0.5);
        assert_eq!(timer.tick(Duration::from_millis(500)), 0);
        assert_eq!(timer.elapsed(), Duration::from_millis(250));
        timer.set_scale(2.0);
        assert_eq!(timer.tick(Duration::from_secs(1)), 2);
        assert_eq!(timer.elapsed(), Duration::from_millis(250));
        timer.reset();
        assert_eq!(timer.scale(), 2.0);
        assert_eq!(timer.tick(Duration::from_millis(500)), 1);
        timer.set_scale(0.0);
        assert_eq!(timer.tick(Duration::MAX), 0);
        assert!(!timer.finished());
        timer.pause();
        timer.set_scale(2.0);
        assert_eq!(timer.tick(Duration::MAX), 0);
    }

    #[test]
    fn timer_rejects_invalid_scales() {
        let mut timer = Timer::new(Duration::from_secs(1), TimerMode::Once);
        for scale in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                timer.set_scale(scale);
            })).is_err());
        }
    }

    #[test]
    fn repeating_handles_maximum_delta_and_accumulation() {
        let mut timer = Timer::new(Duration::from_nanos(2), TimerMode::Repeating);
        assert_eq!(timer.tick(Duration::from_nanos(1)), 0);
        let total = Duration::MAX.as_nanos() + 1;
        assert_eq!(timer.tick(Duration::MAX), total / 2);
        assert_eq!(timer.elapsed(), Duration::from_nanos((total % 2) as u64));

        let mut timer = Timer::new(Duration::MAX, TimerMode::Repeating);
        timer.tick(Duration::from_secs(1));
        assert_eq!(timer.tick(Duration::MAX), 1);
        assert_eq!(timer.elapsed(), Duration::from_secs(1));
    }

    #[test]
    fn stopwatch_pause_reset_and_saturation() {
        let mut watch = Stopwatch::new();
        assert_eq!(watch.elapsed(), Duration::ZERO);
        watch.tick(Duration::from_millis(25));
        watch.pause();
        assert!(watch.is_paused());
        watch.tick(Duration::from_secs(10));
        assert_eq!(watch.elapsed(), Duration::from_millis(25));
        watch.reset();
        assert!(watch.is_paused());
        watch.resume();
        assert!(!watch.is_paused());
        watch.tick(Duration::MAX);
        watch.tick(Duration::from_nanos(1));
        assert_eq!(watch.elapsed(), Duration::MAX);
        watch.reset();
        assert_eq!(watch.elapsed(), Duration::ZERO);
    }
}
