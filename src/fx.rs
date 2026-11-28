//! 판이 끝났을 때·새 판을 깔 때의 짧은 효과 타이밍 (UI와 무관한 계산만).
//! 칸마다 "효과가 시작되는 시각"(ms, 효과 시작 기준)을 정하고, 화면(ui/app.slint)은 그 시각을 기준으로
//! 칸의 빛남·나타남을 그린다. 화면 쪽 시간 상수(FxTiming)는 main.rs가 켤 때 여기 상수로 채운다.
//! 원칙: 모든 효과는 1초 안에 끝나고 반복하지 않는다 (메이플과 같이 돌아가니 CPU를 계속 쓰지 않게).

/// 효과 종류. 숫자는 ui/app.slint의 fx-kind와 같아야 한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 승리: 마지막으로 연 칸에서 초록빛 물결
    Win = 1,
    /// 패배: 터진 칸 번쩍임 + 빨간 고리가 퍼지며, 고리가 닿는 지뢰부터 공개
    Lose = 2,
    /// 새 게임: 닫힌 칸이 위에서 아래로 다시 깔림
    Deal = 3,
}

/// 승리: 칸 하나가 빛나는 시간
pub const GLOW_MS: f32 = 320.0;
/// 패배: 터진 칸이 번쩍이는 시간, 공개되는 지뢰가 반짝이는 시간
pub const FLASH_MS: f32 = 300.0;
pub const POP_MS: f32 = 180.0;
/// 새 게임: 칸 하나가 나타나는 시간
pub const APPEAR_MS: f32 = 80.0;

/// 물결이 번지는 속도의 상한 (칸 하나 거리당 ms). 큰 보드는 더 빨리 번져서 전체 시간을 맞춘다.
const RIPPLE_STEP_MS: f32 = 35.0;
/// 물결이 가장 먼 칸까지 닿는 데 걸리는 시간의 상한
const RIPPLE_SPAN_MS: f32 = 550.0;
/// 패배: 빨간 고리가 한 칸을 지나가는 시간의 절반.
/// 고리는 그 칸의 시작 시각을 가운데로 앞뒤 RING_HALF_MS 동안 빛난다.
pub const RING_HALF_MS: f32 = 90.0;
/// 패배: 고리가 번지는 속도의 상한과, 가장 먼 칸까지 닿는 시간의 상한 (승리 물결보다 빠르고 날카롭게)
const RING_STEP_MS: f32 = 28.0;
const RING_SPAN_MS: f32 = 600.0;
/// 새 게임: 맨 윗줄부터 맨 아랫줄까지 걸리는 시간
const DEAL_SPAN_MS: f32 = 120.0;

/// 칸마다 효과 시작 시각과, 효과 전체가 끝나는 시각
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub kind: Kind,
    pub delays: Vec<f32>,
    pub end_ms: f32,
}

fn distance(cols: usize, a: usize, b: usize) -> f32 {
    let dx = (a % cols) as f32 - (b % cols) as f32;
    let dy = (a / cols) as f32 - (b / cols) as f32;
    (dx * dx + dy * dy).sqrt()
}

/// `sources`에서 둥글게 퍼지는 물결: 칸마다 가장 가까운 출발 칸까지의 거리 × 속도.
/// 속도는 칸 하나당 `step_ms` 이하이고, 가장 먼 칸까지 `span_ms` 안에 닿도록 큰 보드에서는 빨라진다.
/// 칸마다 닿는 시각과, 가장 먼 칸에 닿는 시각을 돌려준다. 출발 칸이 없으면 모두 0.
fn spread(cols: usize, rows: usize, sources: &[usize], step_ms: f32, span_ms: f32) -> (Vec<f32>, f32) {
    let mut dist: Vec<f32> = (0..cols * rows)
        .map(|i| sources.iter().map(|&s| distance(cols, s, i)).fold(f32::INFINITY, f32::min))
        .map(|d| if d.is_finite() { d } else { 0.0 })
        .collect();
    let far = dist.iter().copied().fold(0.0, f32::max);
    let step = if far > 0.0 { step_ms.min(span_ms / far) } else { 0.0 };
    for d in &mut dist {
        *d *= step;
    }
    (dist, far * step)
}

/// 승리: `origin`에서 둥글게 퍼지는 물결. 모든 칸이 한 번씩 빛난다.
pub fn win(cols: usize, rows: usize, origin: usize) -> Plan {
    let (delays, last) = spread(cols, rows, &[origin], RIPPLE_STEP_MS, RIPPLE_SPAN_MS);
    Plan { kind: Kind::Win, delays, end_ms: last + GLOW_MS }
}

/// 패배: 터진 칸(`exploded`)이 번쩍이고, 거기서 빨간 고리가 둥글게 퍼진다 (chording으로 여럿 터지면 가까운 쪽 기준).
/// 지뢰·틀린 깃발은 고리가 닿는 순간 공개된다 (공개는 main.rs가 같은 시각을 보고 한다).
/// 터진 칸이 없으면 효과 없음 (`end_ms` 0: main.rs가 효과를 시작하지 않는다).
pub fn lose(cols: usize, rows: usize, exploded: &[usize]) -> Plan {
    if exploded.is_empty() {
        return Plan { kind: Kind::Lose, delays: vec![0.0; cols * rows], end_ms: 0.0 };
    }
    let (delays, last) = spread(cols, rows, exploded, RING_STEP_MS, RING_SPAN_MS);
    Plan { kind: Kind::Lose, delays, end_ms: (last + POP_MS.max(RING_HALF_MS)).max(FLASH_MS) }
}

/// 새 게임: 줄마다 조금씩 늦게 나타난다 (위 → 아래).
pub fn deal(cols: usize, rows: usize) -> Plan {
    let step = if rows > 1 { DEAL_SPAN_MS / (rows - 1) as f32 } else { 0.0 };
    let delays = (0..cols * rows).map(|i| (i / cols) as f32 * step).collect();
    Plan { kind: Kind::Deal, delays, end_ms: DEAL_SPAN_MS + APPEAR_MS }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(usize, usize); 4] = [(9, 9), (16, 16), (30, 16), (1, 1)];

    #[test]
    fn every_effect_ends_within_a_second() {
        for (cols, rows) in SIZES {
            let len = cols * rows;
            for origin in [0, len / 2, len - 1] {
                assert!(win(cols, rows, origin).end_ms <= 1000.0);
            }
            assert!(deal(cols, rows).end_ms <= 1000.0);
            assert!(lose(cols, rows, &[0]).end_ms <= 1000.0);
            assert!(lose(cols, rows, &[len / 2]).end_ms <= 1000.0);
        }
    }

    #[test]
    fn delays_never_outlast_the_effect() {
        let plans = [win(30, 16, 0), lose(30, 16, &[0]), lose(30, 16, &[0, 479]), deal(30, 16)];
        for p in plans {
            assert_eq!(p.delays.len(), 480);
            for &d in &p.delays {
                assert!(d < p.end_ms, "{:?}: delay {d} >= end {}", p.kind, p.end_ms);
            }
        }
    }

    #[test]
    fn ripple_starts_at_origin_and_spreads_outward() {
        let p = win(9, 9, 40); // 가운데
        assert_eq!(p.delays[40], 0.0);
        assert!(p.delays[41] < p.delays[42]);
        assert_eq!(p.delays[0], p.delays[80]); // 대칭
    }

    #[test]
    fn lose_ring_spreads_from_nearest_explosion() {
        // 10×1 보드에서 0번이 터짐: 가까운 칸부터 고리가 닿는다
        let p = lose(10, 1, &[0]);
        assert_eq!(p.delays[0], 0.0);
        assert!(p.delays[2] < p.delays[9]);
        // chording으로 둘이 터지면 더 가까운 쪽 기준
        let p = lose(10, 1, &[0, 8]);
        assert_eq!(p.delays[8], 0.0);
        // 터진 칸이 없으면 효과 없음
        assert_eq!(lose(10, 1, &[]).end_ms, 0.0);
        assert!(p.delays[9] < p.delays[2]);
        // 원형: 대각선 방향도 같은 거리면 같은 시각
        let p = lose(9, 9, &[40]);
        assert_eq!(p.delays[0], p.delays[8]);
        assert_eq!(p.delays[4], p.delays[36]);
    }

    #[test]
    fn deal_goes_top_to_bottom() {
        let p = deal(9, 9);
        assert_eq!(p.delays[0], 0.0);
        assert_eq!(p.delays[8], 0.0);
        assert!(p.delays[9] > 0.0);
        assert_eq!(p.delays[80], DEAL_SPAN_MS);
    }
}
