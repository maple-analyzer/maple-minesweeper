//! 무작위 판을 풀이기로 풀다 처음 막히는 순간: 지뢰가 몇 개 남았고 판이 얼마나 열렸나

use super::*;
use crate::game::layout::{play, random};
use crate::game::solver::{ENUM_BUDGET, Known};

#[test]
#[ignore]
fn where_it_gets_stuck() {
    let mut rng = fastrand::Rng::with_seed(11);
    let boards = 5000;
    for difficulty in Difficulty::ALL {
        let (cols, rows, mines) = difficulty.size();
        let total = cols * rows;
        for (name, first) in first_clicks(difficulty) {
            let mut left = Vec::new(); // 막힌 순간 확정되지 않은 지뢰 수
            let mut opened = Vec::new(); // 막힌 순간 연 칸 비율 (지뢰 아닌 칸 중, %)
            for _ in 0..boards {
                let mut mine = vec![false; total];
                for m in random(cols, rows, mines, first, &mut rng) {
                    mine[m] = true;
                }
                let played = play(cols, rows, &mine, first, ENUM_BUDGET);
                if played.solved {
                    continue;
                }
                let s = &played.solver;
                let flagged = (0..total).filter(|&i| s.known(i) == Known::Mine).count();
                left.push(mines - flagged);
                let open = (0..total).filter(|&i| s.is_open(i)).count();
                opened.push(100 * open / (total - mines));
            }
            left.sort();
            opened.sort();
            let share = |pred: &dyn Fn(usize) -> bool| 100.0 * left.iter().filter(|&&m| pred(m)).count() as f64 / left.len() as f64;
            println!(
                "{difficulty:?} {name}: 막힌 판 {:.1}% | 남은 지뢰 중간 {} · 10% {} · 90% {} | ≤5개 {:.0}% · ≤10개 {:.0}% · 20개 넘게 {:.0}% | 연 칸 중간 {}% · 10% {}%",
                100.0 * left.len() as f64 / boards as f64,
                quantile(&left, 0.5), quantile(&left, 0.1), quantile(&left, 0.9),
                share(&|m| m <= 5), share(&|m| m <= 10), share(&|m| m > 20),
                quantile(&opened, 0.5), quantile(&opened, 0.1),
            );
        }
    }
}

/// 초반에 막힌 판이 정말 막힌 건지, 풀이기와 별개로 무작정 세어서 확인한다.
/// 경계 칸(열린 숫자에 닿은 모르는 칸)이 16개 이하인 판만, 그 지뢰/안전 조합 2^k개(최대 6.5만)를 전부 보고, 남은 지뢰는 안쪽 칸이 받는다고 쳐서
/// 어느 칸이든 "지뢰인 경우"와 "안전한 경우"가 둘 다 있으면 정말로 찍어야 하는 상황이다.
#[test]
#[ignore]
fn early_stuck_is_real() {
    let mut rng = fastrand::Rng::with_seed(12);
    let difficulty = Difficulty::Expert;
    let (cols, rows, mines) = difficulty.size();
    let total = cols * rows;
    for (name, first) in first_clicks(difficulty) {
        let (mut checked, mut too_big, mut wrong, mut shown) = (0, 0, 0, 0);
        for _ in 0..3000 {
            let mut mine = vec![false; total];
            for m in random(cols, rows, mines, first, &mut rng) {
                mine[m] = true;
            }
            let played = play(cols, rows, &mine, first, ENUM_BUDGET);
            let s = &played.solver;
            let flagged = (0..total).filter(|&i| s.known(i) == Known::Mine).count();
            if played.solved || mines - flagged <= 20 {
                continue;
            }
            let number = |i: usize| neighbors(cols, rows, i).filter(|&n| mine[n]).count();
            let unknown = |i: usize| s.known(i) == Known::Unknown;
            let edge: Vec<usize> =
                (0..total).filter(|&i| unknown(i) && neighbors(cols, rows, i).any(|n| s.is_open(n))).collect();
            if edge.len() > 16 {
                too_big += 1;
                continue;
            }
            let inner = (0..total).filter(|&i| unknown(i)).count() - edge.len();
            let remaining = mines - flagged;
            // 경계 칸에 닿은 숫자만 보면 된다 (나머지 숫자는 경계 조합과 상관없음)
            let opened: Vec<usize> = (0..total).filter(|&i| s.is_open(i) && neighbors(cols, rows, i).any(|n| edge.contains(&n))).collect();
            let (mut can_mine, mut can_safe) = (vec![false; edge.len()], vec![false; edge.len()]);
            let mut assign = vec![false; total];
            for bits in 0u32..(1 << edge.len()) {
                let m = bits.count_ones() as usize;
                if m > remaining || remaining - m > inner {
                    continue;
                }
                for (k, &c) in edge.iter().enumerate() {
                    assign[c] = bits >> k & 1 == 1;
                }
                let fits = opened.iter().all(|&o| {
                    neighbors(cols, rows, o).filter(|&n| assign[n] || s.known(n) == Known::Mine).count() == number(o)
                });
                if fits {
                    for k in 0..edge.len() {
                        if bits >> k & 1 == 1 { can_mine[k] = true } else { can_safe[k] = true }
                    }
                }
            }
            checked += 1;
            if (0..edge.len()).any(|k| !(can_mine[k] && can_safe[k])) {
                wrong += 1; // 정해지는 칸이 있는데 풀이기가 놓침
            }
            if shown < 2 {
                shown += 1;
                println!("  {name} 예시 (o 열림 숫자, F 확정 지뢰, ? 경계, . 모름):");
                for y in 0..rows {
                    let row: String = (0..cols)
                        .map(|x| {
                            let i = y * cols + x;
                            if s.is_open(i) {
                                char::from(b'0' + number(i) as u8)
                            } else if s.known(i) == Known::Mine {
                                'F'
                            } else if edge.contains(&i) {
                                '?'
                            } else {
                                '.'
                            }
                        })
                        .collect();
                    println!("    {row}");
                }
            }
        }
        println!("Expert {name}: 초반에 막힌 판 {checked}개 직접 확인 → 풀이기가 놓친 판 {wrong}개 (경계가 커서 못 센 판 {too_big}개)");
    }
}
