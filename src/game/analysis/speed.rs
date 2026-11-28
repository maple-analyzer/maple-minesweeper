//! 판 하나 만드는 시간: 다시 배치 N번 + 고치기 조합별

use std::time::{Duration, Instant};

use super::*;
use crate::game::layout::{Limits, no_guess};

#[test]
#[ignore]
fn generation_time() {
    let mut rng = fastrand::Rng::with_seed(2026);
    let boards = 300;
    for difficulty in Difficulty::ALL {
        let (cols, rows, mines) = difficulty.size();
        for (name, first) in first_clicks(difficulty) {
            let with = |attempts| Limits { attempts, ..Limits::DEFAULT };
            for (label, limits) in [("다시 배치만", with(usize::MAX)), ("기본 N=100", Limits::DEFAULT), ("고치기만 N=0", with(0))] {
                let mut times = Vec::with_capacity(boards);
                let (mut tries, mut fixes, mut restarts, mut fixed_boards) = (0, 0, 0, 0);
                for _ in 0..boards {
                    let start = Instant::now();
                    let (_, effort) = no_guess(cols, rows, mines, first, &mut rng, limits);
                    times.push(start.elapsed());
                    tries += effort.attempts;
                    fixes += effort.fixes;
                    restarts += effort.restarts;
                    fixed_boards += (effort.fixes > 0) as usize;
                }
                times.sort();
                let total: Duration = times.iter().sum();
                println!(
                    "{difficulty:?} {name} {label}: 평균 {:.2}ms · 중간 {:.2}ms · 99% {:.2}ms · 최대 {:.2}ms | \
                     판당 다시 배치 {:.1} · 고치기 {:.1} · 고친 판 {:.1}% · 포기 후 새로 {restarts}",
                    ms(total / boards as u32),
                    ms(quantile(&times, 0.5)),
                    ms(quantile(&times, 0.99)),
                    ms(times[boards - 1]),
                    tries as f64 / boards as f64,
                    fixes as f64 / boards as f64,
                    100.0 * fixed_boards as f64 / boards as f64,
                );
            }
        }
    }
}
