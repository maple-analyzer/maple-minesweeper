//! 찍지 않고 풀 수 있는지 따지는 풀이기.
//!
//! 지뢰 위치는 모른다. 사람처럼 열린 칸의 숫자와 지뢰 총수만 보고 추론한다.
//! 지뢰 위치를 아는 쪽(배치기)이 "안전하다"고 나온 칸을 열어 숫자를 알려 주는 식으로 쓴다.
//!
//! 추론은 싼 것부터:
//! 1. 숫자 하나: 남은 지뢰가 0이면 나머지 안전, 닫힌 칸 수와 같으면 모두 지뢰
//! 2. 두 숫자: 한 숫자의 닫힌 칸이 다른 숫자의 닫힌 칸에 포함되면 그 차이로 1번 규칙
//! 3. 경계 전부: 숫자에 닿은 닫힌 칸의 지뢰 조합을 모두 세고(서로 안 닿는 덩어리는 따로),
//!    지뢰 총수까지 맞춰 봐서 어느 조합에서나 같은 칸을 확정
//!
//! 3번은 최악에 경우의 수가 폭발하므로 `budget`(따져 본 경우의 수)을 넘으면 그 회차는 아무것도
//! 확정하지 않는다. 덜 세고 결론을 내면 안전하지 않은 칸을 안전하다고 할 수 있어서다.

// 분석을 마치고 앱에 연결하기 전까지는 앱 빌드에서 쓰이지 않는다
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::VecDeque;

use super::neighbors;

/// 3번 추론 한 회차에 따져 볼 갈래 수 상한. 넘으면 사람이 머리로 따질 양이 아니라고 보고 막힌 것으로 친다.
/// (분석: 고급 통과율이 무제한 대비 0.2~0.5%p만 줄어듦)
pub const ENUM_BUDGET: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Unknown,
    Safe,
    Mine,
}

pub struct Solver {
    cols: usize,
    rows: usize,
    mines: usize,
    known: Vec<Known>,
    /// 열어 본 칸의 숫자
    number: Vec<Option<u8>>,
    budget: usize,
    /// 분석용: 3번 추론을 할 때마다 따져 본 갈래 수
    #[cfg(test)]
    pub nodes_log: Vec<usize>,
}

/// 열린 숫자 하나가 말해 주는 것: `cells` 중 정확히 `mines`개가 지뢰
struct Constraint {
    cells: Vec<usize>,
    mines: usize,
}

impl Solver {
    pub fn new(cols: usize, rows: usize, mines: usize) -> Self {
        Self::with_budget(cols, rows, mines, ENUM_BUDGET)
    }

    pub fn with_budget(cols: usize, rows: usize, mines: usize, budget: usize) -> Self {
        let total = cols * rows;
        Self {
            cols,
            rows,
            mines,
            known: vec![Known::Unknown; total],
            number: vec![None; total],
            budget,
            #[cfg(test)]
            nodes_log: Vec::new(),
        }
    }

    pub fn known(&self, index: usize) -> Known {
        self.known[index]
    }

    /// (가로 칸 수, 세로 칸 수)
    pub fn size(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// 열어서 숫자를 본 칸인가
    pub fn is_open(&self, index: usize) -> bool {
        self.number[index].is_some()
    }

    /// 칸을 열어 보니 `number`였다. 0이면 이웃은 모두 안전 (1번 규칙을 바로 적용).
    pub fn reveal(&mut self, index: usize, number: u8) {
        self.known[index] = Known::Safe;
        self.number[index] = Some(number);
        if number == 0 {
            for n in neighbors(self.cols, self.rows, index) {
                if self.known[n] == Known::Unknown {
                    self.known[n] = Known::Safe;
                }
            }
        }
    }

    /// 안전하다고 확정됐지만 아직 안 연 칸. 하나라도 나올 때까지 추론한다. 비어 있으면 막힌 것.
    pub fn deduce(&mut self) -> Vec<usize> {
        while !self.has_pending() && (self.simple() || self.enumerate()) {}
        self.pending()
    }

    /// 더 알아낼 게 없을 때까지 추론한다 (테스트용: 막힌 순간 무엇을 아는지 전부 보기).
    #[cfg(test)]
    fn settle(&mut self) {
        while self.simple() || self.enumerate() {}
    }

    fn has_pending(&self) -> bool {
        self.known.iter().zip(&self.number).any(|(&k, n)| k == Known::Safe && n.is_none())
    }

    fn pending(&self) -> Vec<usize> {
        (0..self.known.len()).filter(|&i| self.known[i] == Known::Safe && self.number[i].is_none()).collect()
    }

    fn constraints(&self) -> Vec<Constraint> {
        let mut out = Vec::new();
        for (i, number) in self.number.iter().enumerate() {
            let Some(number) = *number else { continue };
            let mut cells = Vec::new();
            let mut flagged = 0;
            for n in neighbors(self.cols, self.rows, i) {
                match self.known[n] {
                    Known::Unknown => cells.push(n),
                    Known::Mine => flagged += 1,
                    Known::Safe => {}
                }
            }
            if !cells.is_empty() {
                out.push(Constraint { cells, mines: (number as usize).saturating_sub(flagged) });
            }
        }
        out
    }

    /// 확정한 칸을 반영한다. 하나라도 새로 알게 됐으면 true.
    fn apply(&mut self, found: impl IntoIterator<Item = (usize, Known)>) -> bool {
        let mut changed = false;
        for (i, k) in found {
            if self.known[i] == Known::Unknown {
                self.known[i] = k;
                changed = true;
            }
        }
        changed
    }

    /// 싼 규칙: 지뢰 총수, 숫자 하나, 두 숫자
    fn simple(&mut self) -> bool {
        // 지뢰 총수: 남은 지뢰가 0이거나 닫힌 칸 수와 같으면 닫힌 칸이 모두 정해진다
        let unknown: Vec<usize> = (0..self.known.len()).filter(|&i| self.known[i] == Known::Unknown).collect();
        let mut found = Vec::new();
        settle_set(&unknown, self.remaining(), &mut found);
        if !found.is_empty() {
            return self.apply(found);
        }

        let cons = self.constraints();
        for c in &cons {
            settle_set(&c.cells, c.mines, &mut found);
        }
        if found.is_empty() {
            let cell_cons = cell_constraints(&cons, self.known.len());
            let mut seen = Vec::new();
            for (ai, a) in cons.iter().enumerate() {
                // 겹치는 b (같은 쌍은 한 번만)
                seen.clear();
                for &x in &a.cells {
                    for &bi in &cell_cons[x] {
                        if bi > ai && !seen.contains(&bi) {
                            seen.push(bi);
                            pair_rule(a, &cons[bi], &mut found);
                        }
                    }
                }
            }
        }
        self.apply(found)
    }

    /// 아직 확정되지 않은 지뢰 수
    fn remaining(&self) -> usize {
        self.mines - self.known.iter().filter(|&&k| k == Known::Mine).count()
    }

    /// 3번 규칙: 경계 덩어리마다 조합을 모두 세고 지뢰 총수로 맞춰 본다.
    fn enumerate(&mut self) -> bool {
        let cons = self.constraints();
        let total = self.known.len();
        let cell_cons = cell_constraints(&cons, total);
        let remaining = self.remaining();

        // 덩어리 나누기. 제약을 따라 BFS로 칸을 모으므로 한 제약의 칸들이 붙어 나와 일찍 가지치기된다.
        let mut in_frontier = vec![false; total];
        let mut comp_of = vec![usize::MAX; cons.len()];
        let mut comps: Vec<Vec<usize>> = Vec::new();
        for start in 0..cons.len() {
            if comp_of[start] != usize::MAX {
                continue;
            }
            let id = comps.len();
            let mut cells = Vec::new();
            let mut queue = VecDeque::from([start]);
            comp_of[start] = id;
            while let Some(ci) = queue.pop_front() {
                for &x in &cons[ci].cells {
                    if !in_frontier[x] {
                        in_frontier[x] = true;
                        cells.push(x);
                        for &cj in &cell_cons[x] {
                            if comp_of[cj] == usize::MAX {
                                comp_of[cj] = id;
                                queue.push_back(cj);
                            }
                        }
                    }
                }
            }
            comps.push(cells);
        }
        let interior: Vec<usize> =
            (0..total).filter(|&i| self.known[i] == Known::Unknown && !in_frontier[i]).collect();

        // 덩어리마다 지뢰 k개인 조합이 있는지, 그때 각 칸이 지뢰/안전인 조합이 있는지
        let mut nodes = 0;
        let mut results = Vec::with_capacity(comps.len());
        for cells in &comps {
            match Search::run(cells, &cons, &cell_cons, remaining, &mut nodes, self.budget) {
                Some(r) => results.push(r),
                None => break,
            }
        }
        #[cfg(test)]
        self.nodes_log.push(nodes);
        if results.len() < comps.len() {
            return false; // 다 세지 못했으면 아무것도 확정하지 않는다
        }

        // 다른 덩어리들 + 안쪽 칸이 남은 지뢰를 받아 줄 수 있는 k만 남긴다
        let reach: Vec<&[bool]> = results.iter().map(|r| r.reach.as_slice()).collect();
        let mut prefix = vec![only_zero(remaining)];
        for c in 0..reach.len() {
            prefix.push(add_sums(&prefix[c], reach[c], remaining));
        }
        let mut suffix = vec![only_zero(remaining); reach.len() + 1];
        for c in (0..reach.len()).rev() {
            suffix[c] = add_sums(&suffix[c + 1], reach[c], remaining);
        }
        let fits = |others: &[bool], k: usize| {
            // 다른 덩어리 합 s에 대해 안쪽 칸이 remaining - k - s개(0..=안쪽 칸 수)를 받을 수 있나
            (0..others.len()).any(|s| others[s] && k + s <= remaining && remaining - k - s <= interior.len())
        };

        let mut found = Vec::new();
        for (c, r) in results.iter().enumerate() {
            let others = add_sums(&prefix[c], &suffix[c + 1], remaining);
            let ks: Vec<usize> = (0..r.reach.len()).filter(|&k| r.reach[k] && fits(&others, k)).collect();
            if ks.is_empty() {
                continue; // 모순 (일어나지 않아야 함)
            }
            for (local, &cell) in comps[c].iter().enumerate() {
                let n = comps[c].len();
                if ks.iter().all(|&k| !r.mine_seen[k * n + local]) {
                    found.push((cell, Known::Safe));
                } else if ks.iter().all(|&k| !r.safe_seen[k * n + local]) {
                    found.push((cell, Known::Mine));
                }
            }
        }
        if !interior.is_empty() {
            let all = &prefix[reach.len()];
            let counts: Vec<usize> = (0..all.len())
                .filter(|&t| all[t] && remaining - t <= interior.len())
                .map(|t| remaining - t)
                .collect();
            if counts.iter().all(|&m| m == 0) && !counts.is_empty() {
                found.extend(interior.iter().map(|&i| (i, Known::Safe)));
            } else if counts.iter().all(|&m| m == interior.len()) && !counts.is_empty() {
                found.extend(interior.iter().map(|&i| (i, Known::Mine)));
            }
        }
        self.apply(found)
    }
}

/// `cells` 중 `mines`개가 지뢰일 때 확정되는 것 (1번 규칙)
fn settle_set(cells: &[usize], mines: usize, found: &mut Vec<(usize, Known)>) {
    if mines == 0 {
        found.extend(cells.iter().map(|&x| (x, Known::Safe)));
    } else if mines == cells.len() {
        found.extend(cells.iter().map(|&x| (x, Known::Mine)));
    }
}

/// 두 숫자 규칙. 겹치는 칸에 들어갈 지뢰 수 x의 범위를 양쪽 숫자로 좁히고,
/// 그 범위로 "a에만 있는 칸", "b에만 있는 칸", 겹치는 칸이 정해지는지 본다.
/// (포함 관계도 겹침의 한 경우: a에만 있는 칸이 없을 때)
///
/// 예: 닫힌 칸 a1~a5 아래 숫자 "1 1 1 2 2". 셋째 1은 {a2,a3,a4} 중 1개, 첫째 2는 {a3,a4,a5} 중 2개.
/// 겹치는 {a3,a4}에는 1개(첫째 2 때문에 최소 1, 셋째 1 때문에 최대 1) → a5 지뢰, a2 안전.
fn pair_rule(a: &Constraint, b: &Constraint, found: &mut Vec<(usize, Known)>) {
    let shared: Vec<usize> = a.cells.iter().copied().filter(|x| b.cells.contains(x)).collect();
    let only_a: Vec<usize> = a.cells.iter().copied().filter(|x| !shared.contains(x)).collect();
    let only_b: Vec<usize> = b.cells.iter().copied().filter(|x| !shared.contains(x)).collect();
    let lo = a.mines.saturating_sub(only_a.len()).max(b.mines.saturating_sub(only_b.len()));
    let hi = shared.len().min(a.mines).min(b.mines);
    if lo > hi {
        return; // 모순 (일어나지 않아야 함)
    }
    // 한쪽에만 있는 칸의 지뢰 수 = 그 숫자 − x. x가 lo..=hi 범위이므로 그 끝값으로 판정
    for (only, mines) in [(&only_a, a.mines), (&only_b, b.mines)] {
        if mines - lo == 0 {
            found.extend(only.iter().map(|&x| (x, Known::Safe)));
        } else if mines - hi == only.len() {
            found.extend(only.iter().map(|&x| (x, Known::Mine)));
        }
    }
    if hi == 0 {
        found.extend(shared.iter().map(|&x| (x, Known::Safe)));
    } else if lo == shared.len() {
        found.extend(shared.iter().map(|&x| (x, Known::Mine)));
    }
}

/// 칸 → 그 칸을 포함하는 제약 번호들
fn cell_constraints(cons: &[Constraint], total: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new(); total];
    for (ci, c) in cons.iter().enumerate() {
        for &x in &c.cells {
            out[x].push(ci);
        }
    }
    out
}

/// 합 집합 {0} (`out[s]` = 합 s가 가능한지, s ≤ cap)
fn only_zero(cap: usize) -> Vec<bool> {
    let mut out = vec![false; cap + 1];
    out[0] = true;
    out
}

/// 합 집합 a와 b를 더한 합 집합 (cap까지만)
fn add_sums(a: &[bool], b: &[bool], cap: usize) -> Vec<bool> {
    let mut out = vec![false; cap + 1];
    for i in (0..a.len()).filter(|&i| a[i]) {
        for j in (0..b.len()).filter(|&j| b[j]) {
            if i + j <= cap {
                out[i + j] = true;
            }
        }
    }
    out
}

/// 한 덩어리의 조합 세기 결과
struct Counted {
    /// reach[k]: 지뢰 k개인 조합이 있다
    reach: Vec<bool>,
    /// [k * n + 칸]: 지뢰 k개인 조합 중 그 칸이 지뢰인/안전인 것이 있다
    mine_seen: Vec<bool>,
    safe_seen: Vec<bool>,
}

/// 덩어리 하나를 되추적으로 센다. 칸을 하나씩 지뢰/안전으로 정하며, 어느 제약이든
/// 지뢰가 넘치거나 모자랄 게 확실해지면 그 가지는 버린다.
struct Search<'a> {
    cons: &'a [Constraint],
    /// 지역 칸 번호 → 제약 번호들
    cell_cons: Vec<&'a [usize]>,
    /// 제약마다: 지금까지 놓은 지뢰, 아직 안 정한 칸
    placed: Vec<usize>,
    left: Vec<usize>,
    mine: Vec<bool>,
    cap: usize,
    nodes: &'a mut usize,
    budget: usize,
    out: Counted,
}

impl<'a> Search<'a> {
    fn run(
        cells: &[usize],
        cons: &'a [Constraint],
        cell_cons: &'a [Vec<usize>],
        cap: usize,
        nodes: &'a mut usize,
        budget: usize,
    ) -> Option<Counted> {
        let n = cells.len();
        let mut search = Search {
            cons,
            cell_cons: cells.iter().map(|&x| cell_cons[x].as_slice()).collect(),
            placed: vec![0; cons.len()],
            left: cons.iter().map(|c| c.cells.len()).collect(),
            mine: vec![false; n],
            cap,
            nodes,
            budget,
            out: Counted { reach: vec![false; n + 1], mine_seen: vec![false; (n + 1) * n], safe_seen: vec![false; (n + 1) * n] },
        };
        search.step(0, 0).then_some(search.out)
    }

    /// pos번째 칸을 정한다 (`k` = 지금까지 놓은 지뢰). 예산을 넘으면 false.
    fn step(&mut self, pos: usize, k: usize) -> bool {
        *self.nodes += 1;
        if *self.nodes > self.budget {
            return false;
        }
        let n = self.mine.len();
        if pos == n {
            self.out.reach[k] = true;
            for (c, &m) in self.mine.iter().enumerate() {
                if m {
                    self.out.mine_seen[k * n + c] = true;
                } else {
                    self.out.safe_seen[k * n + c] = true;
                }
            }
            return true;
        }
        for is_mine in [false, true] {
            if is_mine && k + 1 > self.cap {
                continue;
            }
            let fits = self.cell_cons[pos].iter().all(|&ci| {
                let (placed, left, need) = (self.placed[ci], self.left[ci], self.cons[ci].mines);
                if is_mine { placed < need } else { placed + left - 1 >= need }
            });
            if !fits {
                continue;
            }
            for &ci in self.cell_cons[pos] {
                self.left[ci] -= 1;
                self.placed[ci] += is_mine as usize;
            }
            self.mine[pos] = is_mine;
            let ok = self.step(pos + 1, k + is_mine as usize);
            for &ci in self.cell_cons[pos] {
                self.left[ci] += 1;
                self.placed[ci] -= is_mine as usize;
            }
            if !ok {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
