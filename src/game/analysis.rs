//! 찍기 없는 판 분석. 테스트 빌드에서만 컴파일되므로 앱 exe에는 들어가지 않는다.
//!
//! 릴리스로 돌릴 것 (디버그는 10배 넘게 느리다):
//! cargo test --release analysis -- --ignored --nocapture --test-threads=1
//! 하나만: cargo test --release analysis::speed -- --ignored --nocapture

mod bias;
mod budget;
mod speed;
mod stuck;

use std::time::Duration;

use super::Difficulty;
use super::neighbors;

/// 분석에 쓰는 첫 클릭 위치: 가운데와 구석
fn first_clicks(difficulty: Difficulty) -> [(&'static str, usize); 2] {
    let (cols, rows, _) = difficulty.size();
    [("가운데", rows / 2 * cols + cols / 2), ("구석", 0)]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// 정렬된 값에서 q(0~1) 위치의 값
fn quantile<T: Copy>(sorted: &[T], q: f64) -> T {
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// 3BV: 이 판을 끝내는 데 필요한 최소 클릭 수 (깃발 없이).
/// 0인 칸이 이어진 덩어리는 한 번 눌러 주변까지 열리므로 1, 어느 0에도 닿지 않은 숫자 칸은 하나씩 1.
fn three_bv(cols: usize, rows: usize, mine: &[bool]) -> usize {
    let total = cols * rows;
    let number: Vec<usize> = (0..total).map(|i| neighbors(cols, rows, i).filter(|&n| mine[n]).count()).collect();
    let mut covered = vec![false; total];
    let mut clicks = 0;
    for start in 0..total {
        if mine[start] || number[start] != 0 || covered[start] {
            continue;
        }
        clicks += 1;
        let mut stack = vec![start];
        covered[start] = true;
        while let Some(i) = stack.pop() {
            if number[i] != 0 {
                continue;
            }
            for n in neighbors(cols, rows, i) {
                if !covered[n] {
                    covered[n] = true;
                    stack.push(n);
                }
            }
        }
    }
    clicks + (0..total).filter(|&i| !mine[i] && !covered[i]).count()
}

#[test]
fn three_bv_counts_openings_and_lone_numbers() {
    // 3×3, 가운데 지뢰: 숫자 8칸이 모두 따로 눌러야 함
    let mut mine = vec![false; 9];
    mine[4] = true;
    assert_eq!(three_bv(3, 3, &mine), 8);
    // 지뢰 없음: 한 번에 다 열림
    assert_eq!(three_bv(3, 3, &[false; 9]), 1);
    // 4×1, 오른쪽 끝 지뢰: [0 0 1 *] → 0 덩어리 하나가 1까지 연다
    assert_eq!(three_bv(4, 1, &[false, false, false, true]), 1);
}
