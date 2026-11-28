//! 풀이기 3번 추론(경계 조합 전부)이 따지는 갈래 수의 분포, 한도별 통과율.
//!
//! 한도 B에서 판이 풀리는가 = 한도 없이 풀리고, 그 판에서 3번 추론 한 회차의 갈래 수가 모두 B 이하.
//! (B를 넘는 첫 회차에서 막히고, 그 전까지는 한도 없을 때와 똑같이 진행되므로)
//! 그래서 한도 없이 한 번만 풀어 보고 모든 B의 통과율을 계산한다.

use super::*;
use crate::game::layout::{play, random};

/// "한도 없음" 대신 쓰는 아주 큰 한도 (이걸 넘는 회차가 있으면 따로 센다)
const HUGE: usize = 50_000_000;

#[test]
#[ignore]
fn branch_counts() {
    let mut rng = fastrand::Rng::with_seed(7);
    let boards = 5000;
    let budgets = [100, 300, 500, 1_000, 10_000, 200_000, HUGE];
    for difficulty in Difficulty::ALL {
        let (cols, rows, mines) = difficulty.size();
        for (name, first) in first_clicks(difficulty) {
            let mut calls = Vec::new(); // 모든 회차의 갈래 수
            let mut board_max = Vec::with_capacity(boards); // 풀린 판마다 가장 큰 회차 (풀리지 않았으면 None)
            let mut with_enum = 0;
            for _ in 0..boards {
                let mut mine = vec![false; cols * rows];
                for m in random(cols, rows, mines, first, &mut rng) {
                    mine[m] = true;
                }
                let played = play(cols, rows, &mine, first, HUGE);
                let log = &played.solver.nodes_log;
                with_enum += !log.is_empty() as usize;
                calls.extend_from_slice(log);
                board_max.push(played.solved.then(|| log.iter().copied().max().unwrap_or(0)));
            }
            calls.sort();
            let over_huge = calls.iter().filter(|&&n| n > HUGE).count();
            println!("{difficulty:?} {name}: 무작위 {boards}판, 3번 추론을 쓴 판 {:.1}%, 회차 {}개 (판당 {:.2})",
                100.0 * with_enum as f64 / boards as f64, calls.len(), calls.len() as f64 / boards as f64);
            if !calls.is_empty() {
                println!(
                    "  회차당 갈래 수: 중간 {} · 90% {} · 99% {} · 99.9% {} · 최대 {} (한도 {HUGE} 초과 {over_huge}회)",
                    quantile(&calls, 0.5), quantile(&calls, 0.9), quantile(&calls, 0.99), quantile(&calls, 0.999),
                    calls[calls.len() - 1],
                );
                let buckets = [10, 100, 1_000, 10_000, 200_000, usize::MAX];
                let mut line = String::from("  분포:");
                let mut lo = 0;
                for hi in buckets {
                    let n = calls.iter().filter(|&&c| c > lo && c <= hi).count();
                    let label = if hi == usize::MAX { format!(">{lo}") } else { format!("≤{hi}") };
                    line += &format!(" {label} {:.2}%", 100.0 * n as f64 / calls.len() as f64);
                    lo = hi;
                }
                println!("{line}");
            }
            let mut line = String::from("  한도별 통과율:");
            for b in budgets {
                let pass = board_max.iter().filter(|m| m.is_some_and(|m| m <= b)).count();
                let label = if b == HUGE { "무제한".to_string() } else { b.to_string() };
                line += &format!(" {label} {:.2}%", 100.0 * pass as f64 / boards as f64);
            }
            println!("{line}");
        }
    }
}
