//! 지뢰 배치. 첫 클릭 칸과 주변 8칸은 비운다 (판이 너무 작으면 첫 클릭 칸만).
//!
//! 찍기 없는 판(`no_guess`)은 첫 클릭 순간에 이 안에서 가상으로 풀어 보고 고쳐서 만든다.
//! 화면에 보여 주기 전에 끝나므로 사용자가 본 숫자는 바뀌지 않는다.

// 분석을 마치고 앱에 연결하기 전까지는 앱 빌드에서 쓰이지 않는다
#![cfg_attr(not(test), allow(dead_code))]

use super::neighbors;
use super::solver::{ENUM_BUDGET, Known, Solver};

/// 그냥 무작위. 비울 칸을 뺀 자리에서 모든 조합이 같은 확률로 나온다.
pub fn random(cols: usize, rows: usize, mines: usize, first: usize, rng: &mut fastrand::Rng) -> Vec<usize> {
    let total = cols * rows;
    let mut excluded = vec![false; total];
    excluded[first] = true;
    for n in neighbors(cols, rows, first) {
        excluded[n] = true;
    }
    let mut candidates: Vec<usize> = (0..total).filter(|&i| !excluded[i]).collect();
    if candidates.len() < mines {
        candidates = (0..total).filter(|&i| i != first).collect();
    }
    // 앞에서부터 mines개만 섞는 피셔-예이츠
    for k in 0..mines {
        let j = rng.usize(k..candidates.len());
        candidates.swap(k, j);
    }
    candidates.truncate(mines);
    candidates
}

/// 가상으로 풀어 본 결과
pub struct Played {
    pub solved: bool,
    /// 끝난(또는 막힌) 순간의 풀이기: 무엇을 알고 무엇을 모르는지
    pub solver: Solver,
}

/// `first`부터 열어서 찍지 않고 끝까지 풀어 본다.
/// 풀이기에는 지뢰 위치를 주지 않고, 풀이기가 안전하다고 한 칸의 숫자만 알려 준다.
pub fn play(cols: usize, rows: usize, mine: &[bool], first: usize, budget: usize) -> Played {
    let mines = mine.iter().filter(|&&m| m).count();
    let number = |i: usize| neighbors(cols, rows, i).filter(|&n| mine[n]).count() as u8;
    let mut solver = Solver::with_budget(cols, rows, mines, budget);
    let mut opened = 0;
    let mut todo = vec![first];
    loop {
        for i in todo {
            debug_assert!(!mine[i], "풀이기가 지뢰를 안전하다고 함");
            solver.reveal(i, number(i));
            opened += 1;
        }
        if opened == mine.len() - mines {
            return Played { solved: true, solver };
        }
        todo = solver.deduce();
        if todo.is_empty() {
            return Played { solved: false, solver };
        }
    }
}

pub fn solvable(cols: usize, rows: usize, mine_at: &[usize], first: usize) -> bool {
    play(cols, rows, &to_mask(cols * rows, mine_at), first, ENUM_BUDGET).solved
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// 처음부터 다시 배치해 볼 횟수 (N). 0이면 바로 고치기.
    pub attempts: usize,
    /// 고치기를 이만큼 해도 안 풀리면 새로 배치해서 다시 고친다
    pub fixes: usize,
    /// 풀이기 3번 추론의 갈래 수 한도
    pub budget: usize,
}

impl Limits {
    /// 기본값. 고급도 보통 6~10번 안에 통과하므로 100번이면 고치기는 약 2만 판에 1번만 쓰인다
    /// (고치기는 판을 조금 쉽게 만드는 편향이 있어서 비상구로만 쓴다).
    pub const DEFAULT: Limits = Limits { attempts: 100, fixes: 1000, budget: ENUM_BUDGET };
}

/// 만드는 데 든 일 (분석용)
#[derive(Clone, Copy, Debug, Default)]
pub struct Effort {
    /// 다시 배치한 횟수 (고치기 전 단계)
    pub attempts: usize,
    /// 고친 횟수
    pub fixes: usize,
    /// 고치다가 포기하고 새로 배치한 횟수
    pub restarts: usize,
}

/// 찍기 없는 판. 다시 배치를 `attempts`번 해 보고, 그래도 안 되면 막힌 곳을 고친다.
/// 찍어야 하는 판은 내보내지 않는다.
pub fn no_guess(
    cols: usize,
    rows: usize,
    mines: usize,
    first: usize,
    rng: &mut fastrand::Rng,
    limits: Limits,
) -> (Vec<usize>, Effort) {
    let total = cols * rows;
    let mut effort = Effort::default();
    let mut mine = vec![false; total];
    let mut state = None;
    for _ in 0..limits.attempts {
        effort.attempts += 1;
        mine = to_mask(total, &random(cols, rows, mines, first, rng));
        let played = play(cols, rows, &mine, first, limits.budget);
        if played.solved {
            return (from_mask(&mine), effort);
        }
        state = Some(played);
    }
    loop {
        // 다시 배치에서 막힌 판이 있으면 그걸 이어서 고친다
        let mut current = match state.take() {
            Some(s) => s,
            None => {
                mine = to_mask(total, &random(cols, rows, mines, first, rng));
                play(cols, rows, &mine, first, limits.budget)
            }
        };
        for _ in 0..limits.fixes {
            if current.solved {
                break;
            }
            fix(&mut mine, first, &current.solver, rng);
            effort.fixes += 1;
            current = play(cols, rows, &mine, first, limits.budget);
        }
        if current.solved {
            return (from_mask(&mine), effort);
        }
        effort.restarts += 1;
    }
}

/// 막힌 곳 고치기: 아직 모르는 경계 칸(열린 숫자에 닿은 칸) 하나를 골라, 그 칸과 주변의 모르는 칸을
/// 모두 안전하게 비운다. 빼낸 지뢰는 다른 칸으로 옮긴다 (경계에서 먼 모르는 칸 먼저).
/// 경계 칸이 없으면(지뢰에 둘러싸인 구석 등) 아무 모르는 칸이나 고른다.
/// 첫 클릭 주변은 늘 비워 둔다. 숫자가 바뀌므로 처음부터 다시 풀어 본다.
fn fix(mine: &mut [bool], first: usize, solver: &Solver, rng: &mut fastrand::Rng) {
    let total = mine.len();
    let (cols, rows) = solver.size();
    let unknown = |i: usize| solver.known(i) == Known::Unknown;
    let is_edge = |i: usize| unknown(i) && neighbors(cols, rows, i).any(|n| solver.is_open(n));
    let edge: Vec<usize> = (0..total).filter(|&i| is_edge(i)).collect();
    let pick = if edge.is_empty() { (0..total).filter(|&i| unknown(i)).collect() } else { edge };
    let Some(&c) = rng.choice(pick.iter()) else { return };
    let around: Vec<usize> = std::iter::once(c).chain(neighbors(cols, rows, c)).collect();
    let mut region = vec![false; total];
    for &i in around.iter().filter(|&&i| unknown(i)) {
        region[i] = true;
    }
    // 비울 지뢰가 없으면(확정된 지뢰에 둘러싸인 안쪽) 둘러싼 확정 지뢰까지 비워 벽을 튼다
    if !around.iter().any(|&i| region[i] && mine[i]) {
        for &i in &around {
            region[i] = true;
        }
    }
    let moving: Vec<usize> = (0..total).filter(|&i| region[i] && mine[i]).collect();
    // 옮길 자리: 모르는 칸 중 경계 밖 → 모르는 경계 칸 → 그래도 모자라면(막판) 이미 연·확정된 칸.
    // 첫 클릭과 그 주변은 늘 비워 둔다.
    let mut keep_clear = vec![false; total];
    for i in std::iter::once(first).chain(neighbors(cols, rows, first)) {
        keep_clear[i] = true;
    }
    let free = |tier: u8| -> Vec<usize> {
        (0..total)
            .filter(|&i| !region[i] && !mine[i] && !keep_clear[i])
            .filter(|&i| match tier {
                0 => unknown(i) && !is_edge(i),
                1 => is_edge(i),
                _ => !unknown(i),
            })
            .collect()
    };
    let mut spots = Vec::new();
    for tier in 0..3 {
        if spots.len() >= moving.len() {
            break;
        }
        let mut more = free(tier);
        rng.shuffle(&mut more);
        spots.extend(more);
    }
    for (&from, &to) in moving.iter().zip(&spots) {
        mine[from] = false;
        mine[to] = true;
    }
}

fn to_mask(total: usize, mine_at: &[usize]) -> Vec<bool> {
    let mut mine = vec![false; total];
    for &m in mine_at {
        mine[m] = true;
    }
    mine
}

fn from_mask(mine: &[bool]) -> Vec<usize> {
    (0..mine.len()).filter(|&i| mine[i]).collect()
}

#[cfg(test)]
mod tests;
