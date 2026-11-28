//! 게임 타이머. 첫 클릭에 시작하고 판이 끝나면 멈춘다.
//! (나중에 진행 중인 판을 저장할 때: 쌓인 시간만 저장하면 꺼져 있던 시간은 들어가지 않는다.)

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct Stopwatch {
    /// 멈춰 있는 동안까지 쌓인 시간
    banked: Duration,
    /// 돌아가는 중이면 마지막으로 시작한 시각
    since: Option<Instant>,
}

impl Stopwatch {
    /// 저장해 둔 시간부터 이어서 (멈춘 상태로 시작)
    pub fn resumed(banked: Duration) -> Self {
        Self { banked, since: None }
    }

    pub fn start(&mut self) {
        self.start_at(Instant::now());
    }

    pub fn stop(&mut self) {
        self.stop_at(Instant::now());
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    pub fn elapsed(&self) -> Duration {
        self.elapsed_at(Instant::now())
    }

    fn start_at(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    fn stop_at(&mut self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.banked += now.saturating_duration_since(since);
        }
    }

    fn elapsed_at(&self, now: Instant) -> Duration {
        self.banked + self.since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s))
    }
}

/// 저장용 밀리초 (넘치면 u64 최댓값)
pub fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// 초 단위로 버림해서 `m:ss` (한 시간이 넘으면 `h:mm:ss`).
pub fn format_clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_while_running() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let mut w = Stopwatch::default();
        assert_eq!(w.elapsed_at(at(5)), Duration::ZERO);
        w.start_at(at(10));
        w.start_at(at(12)); // 이미 돌아가는 중이면 무시
        assert_eq!(w.elapsed_at(at(13)), Duration::from_secs(3));
        w.stop_at(at(15));
        assert_eq!(w.elapsed_at(at(100)), Duration::from_secs(5));
        w.stop_at(at(200)); // 이미 멈춰 있으면 무시
        w.start_at(at(300));
        assert_eq!(w.elapsed_at(at(302)), Duration::from_secs(7));
    }

    #[test]
    fn clock_format() {
        assert_eq!(format_clock(Duration::from_millis(999)), "0:00");
        assert_eq!(format_clock(Duration::from_secs(83)), "1:23");
        assert_eq!(format_clock(Duration::from_secs(3599)), "59:59");
        assert_eq!(format_clock(Duration::from_secs(3723)), "1:02:03");
    }
}
