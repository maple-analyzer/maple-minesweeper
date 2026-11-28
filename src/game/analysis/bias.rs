//! 편향: 고치기(Q)가 내는 판의 분포가, 찍기 없는 판 전체에서 고르게 뽑은 분포(P)와 얼마나 다른가.
//!
//! - 작은 판(5×5 지뢰 5, 6×6 지뢰 7): 가능한 배치를 모두 풀어 보고 찍기 없는 판 집합 S를 정확히 구한다.
//!   P는 S 위의 균등 분포. Q로 판을 많이 만들어 총변동거리와 KL(Q‖P) = log|S| − H(Q)를 추정한다.
//!   같은 개수를 P에서 정확히 뽑아 같은 계산을 한 값(표본이 유한해서 생기는 바닥값)과 나란히 본다.
//! - 실제 난이도: 판 종류가 너무 많아 분포를 통째로 못 비교하므로, 칸별 지뢰 빈도와 3BV로 요약해
//!   무작위 / P(다시 배치) / Q(고치기만)를 비교한다.

use std::time::Instant;

use super::*;
use crate::game::layout::{Limits, no_guess, play, random};
use crate::game::solver::ENUM_BUDGET;

const FIX_ONLY: Limits = Limits { attempts: 0, fixes: 1000, budget: ENUM_BUDGET };
const REJECT_ONLY: Limits = Limits { attempts: usize::MAX, fixes: 0, budget: ENUM_BUDGET };

#[test]
#[ignore]
fn small_boards_exact() {
    let mut rng = fastrand::Rng::with_seed(3);
    for (cols, rows, mines) in [(5, 5, 5), (6, 6, 7)] {
        // 돌리고 뒤집으면 같은 위치는 한 번만: 왼쪽 위 1/8
        for y in 0..=(rows - 1) / 2 {
            for x in 0..=y {
                let first = y * cols + x;
                exact_one(cols, rows, mines, first, &mut rng);
            }
        }
    }
}

fn exact_one(cols: usize, rows: usize, mines: usize, first: usize, rng: &mut fastrand::Rng) {
    let total = cols * rows;
    let started = Instant::now();
    let mut keep_clear = vec![false; total];
    keep_clear[first] = true;
    for n in neighbors(cols, rows, first) {
        keep_clear[n] = true;
    }
    let spots: Vec<usize> = (0..total).filter(|&i| !keep_clear[i]).collect();

    // S: 찍기 없이 풀리는 배치 전부 (지뢰 칸 비트 묶음, 정렬)
    let mut all = 0usize;
    let mut solvable = Vec::new();
    let mut mine = vec![false; total];
    for_each_combination(spots.len(), mines, &mut |chosen| {
        all += 1;
        mine.fill(false);
        for &c in chosen {
            mine[spots[c]] = true;
        }
        if play(cols, rows, &mine, first, ENUM_BUDGET).solved {
            solvable.push(mask_of(&mine));
        }
    });
    solvable.sort_unstable();
    let s = solvable.len();
    let enumerated = started.elapsed();

    // 표본 수: |S|의 20배 (상한 300만)
    let n = (20 * s).min(3_000_000);
    let started = Instant::now();
    let mut q_counts = vec![0u32; s];
    for _ in 0..n {
        let (layout, _) = no_guess(cols, rows, mines, first, rng, FIX_ONLY);
        let mask = layout.iter().fold(0u64, |m, &i| m | 1 << i);
        let at = solvable.binary_search(&mask).expect("고치기가 찍기 없는 판이 아닌 걸 냄");
        q_counts[at] += 1;
    }
    let sampled = started.elapsed();
    let mut p_counts = vec![0u32; s];
    for _ in 0..n {
        p_counts[rng.usize(..s)] += 1;
    }

    let (q_tv, q_kl, q_unseen) = compare(&q_counts, n);
    let (p_tv, p_kl, p_unseen) = compare(&p_counts, n);
    println!(
        "{cols}×{rows} 지뢰 {mines}, 첫 클릭 ({}, {}): 배치 {all}개 중 찍기 없음 {s}개 ({:.1}%), 표본 {n} (|S|의 {:.0}배) \
         | 고치기 Q: 총변동 {q_tv:.4} · KL {q_kl:.4} · 안 나온 판 {:.2}% \
         | 바닥값(P에서 뽑음): 총변동 {p_tv:.4} · KL {p_kl:.4} · 안 나온 판 {:.2}% \
         | 세기 {:.1}s, 표본 {:.1}s",
        first % cols, first / cols,
        100.0 * s as f64 / all as f64,
        n as f64 / s as f64,
        100.0 * q_unseen, 100.0 * p_unseen,
        enumerated.as_secs_f64(), sampled.as_secs_f64(),
    );
}

/// 표본 횟수와 균등 분포 P(1/|S|)를 비교: (총변동거리, KL(표본‖P), 한 번도 안 나온 판 비율)
/// KL은 log|S| − H(표본)이고, H는 Miller–Madow 보정을 한다 (표본 엔트로피는 작게 나오는 쪽으로 치우치므로).
fn compare(counts: &[u32], n: usize) -> (f64, f64, f64) {
    let s = counts.len() as f64;
    let n_f = n as f64;
    let tv = 0.5 * counts.iter().map(|&c| (c as f64 / n_f - 1.0 / s).abs()).sum::<f64>();
    let seen = counts.iter().filter(|&&c| c > 0).count();
    let h = -counts.iter().filter(|&&c| c > 0).map(|&c| c as f64 / n_f * (c as f64 / n_f).ln()).sum::<f64>()
        + (seen as f64 - 1.0) / (2.0 * n_f);
    (tv, s.ln() - h, 1.0 - seen as f64 / s)
}

fn mask_of(mine: &[bool]) -> u64 {
    mine.iter().enumerate().filter(|(_, m)| **m).fold(0, |m, (i, _)| m | 1 << i)
}

/// 0..n에서 k개를 고르는 모든 조합
fn for_each_combination(n: usize, k: usize, f: &mut impl FnMut(&[usize])) {
    fn go(start: usize, n: usize, k: usize, chosen: &mut Vec<usize>, f: &mut impl FnMut(&[usize])) {
        if chosen.len() == k {
            f(chosen);
            return;
        }
        for i in start..=n - (k - chosen.len()) {
            chosen.push(i);
            go(i + 1, n, k, chosen, f);
            chosen.pop();
        }
    }
    go(0, n, k, &mut Vec::with_capacity(k), f);
}

#[test]
#[ignore]
fn real_boards_summary() {
    let mut rng = fastrand::Rng::with_seed(4);
    for difficulty in Difficulty::ALL {
        let (cols, rows, mines) = difficulty.size();
        let n = if difficulty == Difficulty::Expert { 10_000 } else { 20_000 };
        for (name, first) in first_clicks(difficulty) {
            let started = Instant::now();
            let mut sample = |make: &mut dyn FnMut(&mut fastrand::Rng) -> Vec<usize>| {
                let mut freq = vec![0u32; cols * rows];
                let mut bv = Vec::with_capacity(n);
                let mut mine = vec![false; cols * rows];
                for _ in 0..n {
                    mine.fill(false);
                    for m in make(&mut rng) {
                        mine[m] = true;
                        freq[m] += 1;
                    }
                    bv.push(three_bv(cols, rows, &mine) as f64);
                }
                (freq, bv)
            };
            let (r_freq, r_bv) = sample(&mut |rng| random(cols, rows, mines, first, rng));
            let (p_freq, p_bv) = sample(&mut |rng| no_guess(cols, rows, mines, first, rng, REJECT_ONLY).0);
            let (q_freq, q_bv) = sample(&mut |rng| no_guess(cols, rows, mines, first, rng, FIX_ONLY).0);

            println!("{difficulty:?} {name} (각 {n}판, {:.0}s)", started.elapsed().as_secs_f64());
            let (rm, rs) = mean_se(&r_bv);
            let (pm, ps) = mean_se(&p_bv);
            let (qm, qs) = mean_se(&q_bv);
            println!(
                "  3BV 평균: 무작위 {rm:.2}±{rs:.2} · 다시 배치(P) {pm:.2}±{ps:.2} · 고치기(Q) {qm:.2}±{qs:.2} \
                 → Q−P {:+.2} (표준오차의 {:+.1}배), P−무작위 {:+.2}",
                qm - pm, (qm - pm) / (ps * ps + qs * qs).sqrt(), pm - rm,
            );
            let grid_q = cell_diff("Q−P", &q_freq, &p_freq, n);
            cell_diff("P−무작위", &p_freq, &r_freq, n);
            if difficulty == Difficulty::Expert {
                println!("  Q−P 칸별 지도 (+/− 표준오차 2~3배, #/= 3배 넘게 많음/적음, 빈칸은 그 안):");
                for y in 0..rows {
                    let row: String = (0..cols).map(|x| grid_q[y * cols + x]).collect();
                    println!("    |{row}|");
                }
            }
        }
    }
}

fn mean_se(xs: &[f64]) -> (f64, f64) {
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (mean, (var / n).sqrt())
}

/// 칸별 지뢰 빈도 차이 a−b. 표준오차로 나눈 값(z)이 3을 넘는 칸 수와 가장 큰 차이를 출력하고, 칸별 기호를 돌려준다.
fn cell_diff(label: &str, a: &[u32], b: &[u32], n: usize) -> Vec<char> {
    let n_f = n as f64;
    let mut over3 = 0;
    let mut cells = 0;
    let mut max_diff: f64 = 0.0;
    let mut grid = vec![' '; a.len()];
    for i in 0..a.len() {
        let (pa, pb) = (a[i] as f64 / n_f, b[i] as f64 / n_f);
        let pooled = (pa + pb) / 2.0;
        if pooled == 0.0 {
            grid[i] = '.'; // 첫 클릭 주변 (늘 비어 있음)
            continue;
        }
        cells += 1;
        let z = (pa - pb) / (pooled * (1.0 - pooled) * 2.0 / n_f).sqrt();
        if z.abs() > 3.0 {
            over3 += 1;
        }
        max_diff = max_diff.max((pa - pb).abs());
        grid[i] = match z {
            z if z > 3.0 => '#',
            z if z > 2.0 => '+',
            z if z < -3.0 => '=',
            z if z < -2.0 => '-',
            _ => ' ',
        };
    }
    println!(
        "  칸별 빈도 {label}: 가장 큰 차이 {:.2}%p, 표준오차 3배 넘는 칸 {over3}/{cells} (우연이면 약 {:.1}개)",
        100.0 * max_diff, cells as f64 * 0.0027,
    );
    grid
}
