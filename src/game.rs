//! 지뢰찾기 규칙. 화면(Slint)과는 무관하게 칸 상태만 다룬다.
//!
//! - 지뢰는 첫 클릭 때 배치하며, 클릭한 칸과 주변 8칸은 비워 둔다.
//! - 좌클릭(`open`): 닫힌 칸은 열고, 열린 숫자 칸이면 chording.
//! - 우클릭(`cycle_mark`): 닫힘 → 깃발 → ? → 닫힘.

mod layout;
mod solver;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// 난이도 프리셋. minesweeper.toml에는 소문자 이름으로 저장된다 (`difficulty = "expert"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    #[default]
    Beginner,
    Intermediate,
    Expert,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Beginner, Difficulty::Intermediate, Difficulty::Expert];

    /// (가로 칸 수, 세로 칸 수, 지뢰 수)
    pub fn size(self) -> (usize, usize, usize) {
        match self {
            Difficulty::Beginner => (9, 9, 10),
            Difficulty::Intermediate => (16, 16, 40),
            Difficulty::Expert => (30, 16, 99),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    Flag,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 첫 클릭 전 (지뢰가 아직 없음)
    Ready,
    Playing,
    Won,
    Lost,
}

/// 화면에 보여 줄 칸 모습. 색상 규칙(roadmap.md)의 칸 상태와 1:1로 대응한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellView {
    Closed,
    Flag,
    Question,
    /// 열린 칸과 주변 지뢰 수 (0~8)
    Open(u8),
    /// 열어서 터진 지뢰
    Exploded,
    /// 게임이 끝나 공개된 나머지 지뢰
    Mine,
    /// 지뢰가 아닌데 깃발을 꽂은 칸 (패배 후에만)
    WrongFlag,
}

#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    mine: bool,
    open: bool,
    exploded: bool,
    mark: Mark,
    adjacent: u8,
}

pub struct Game {
    cols: usize,
    rows: usize,
    mines: usize,
    cells: Vec<Cell>,
    phase: Phase,
    /// 아직 안 열린 '지뢰 아닌 칸' 수. 0이 되면 승리.
    closed_safe: usize,
    /// 찍지 않고 풀 수 있는 판으로 만드는가 (첫 클릭 때). 기록을 어느 쪽에 남길지도 이걸로 정한다.
    no_guess: bool,
    rng: fastrand::Rng,
}

impl Game {
    pub fn new(difficulty: Difficulty, no_guess: bool) -> Self {
        let (cols, rows, mines) = difficulty.size();
        Self { no_guess, ..Self::with_rng(cols, rows, mines, fastrand::Rng::new()) }
    }

    fn with_rng(cols: usize, rows: usize, mines: usize, rng: fastrand::Rng) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let total = cols * rows;
        // 첫 클릭 칸은 늘 비워야 하므로 지뢰는 최대 (칸 수 - 1)개
        let mines = mines.min(total - 1);
        Self {
            cols,
            rows,
            mines,
            cells: vec![Cell::default(); total],
            phase: Phase::Ready,
            closed_safe: total - mines,
            no_guess: false,
            rng,
        }
    }

    pub fn no_guess(&self) -> bool {
        self.no_guess
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.phase, Phase::Won | Phase::Lost)
    }

    /// 남은 지뢰 = 지뢰 수 − 깃발 수. 깃발을 너무 많이 꽂으면 음수가 된다.
    pub fn mines_left(&self) -> i32 {
        let flags = self.cells.iter().filter(|c| c.mark == Mark::Flag).count();
        self.mines as i32 - flags as i32
    }

    pub fn view(&self, index: usize) -> CellView {
        let cell = self.cells[index];
        if cell.exploded {
            return CellView::Exploded;
        }
        if cell.open {
            return CellView::Open(cell.adjacent);
        }
        if self.phase == Phase::Lost {
            match (cell.mine, cell.mark) {
                (true, Mark::Flag) => return CellView::Flag,
                (true, _) => return CellView::Mine,
                (false, Mark::Flag) => return CellView::WrongFlag,
                _ => {}
            }
        }
        match cell.mark {
            Mark::None => CellView::Closed,
            Mark::Flag => CellView::Flag,
            Mark::Question => CellView::Question,
        }
    }

    /// 좌클릭. 닫힌 칸은 열고, 열린 숫자 칸이면 chording을 한다. 무언가 바뀌었으면 true.
    pub fn open(&mut self, index: usize) -> bool {
        if self.is_finished() || index >= self.cells.len() {
            return false;
        }
        let cell = self.cells[index];
        if cell.open {
            return self.chord(index);
        }
        if cell.mark == Mark::Flag {
            return false;
        }
        if self.phase == Phase::Ready {
            self.place_mines(index);
        }
        // (첫 클릭이면 방금 지뢰를 배치했으므로 복사본 `cell`이 아니라 지금 값을 본다)
        if self.cells[index].mine {
            self.lose(&[index]);
        } else {
            self.reveal(index);
            self.check_win();
        }
        true
    }

    /// 우클릭. 닫힌 칸의 표시를 닫힘 → 깃발 → ? → 닫힘 순으로 바꾼다. 바뀌었으면 true.
    pub fn cycle_mark(&mut self, index: usize) -> bool {
        if self.is_finished() || index >= self.cells.len() || self.cells[index].open {
            return false;
        }
        let cell = &mut self.cells[index];
        cell.mark = match cell.mark {
            Mark::None => Mark::Flag,
            Mark::Flag => Mark::Question,
            Mark::Question => Mark::None,
        };
        true
    }

    fn neighbors(&self, index: usize) -> impl Iterator<Item = usize> + use<> {
        neighbors(self.cols, self.rows, index)
    }

    /// 첫 클릭 칸과 주변 8칸을 비우고 지뢰를 놓는다.
    /// 찍기 없는 판이면 화면에 보여 주기 전에 여기서 가상으로 풀어 보고 고쳐서 판을 확정한다 (고급도 몇 ms).
    fn place_mines(&mut self, first: usize) {
        let (cols, rows, mines) = (self.cols, self.rows, self.mines);
        let layout = if self.no_guess {
            layout::no_guess(cols, rows, mines, first, &mut self.rng, layout::Limits::DEFAULT).0
        } else {
            layout::random(cols, rows, mines, first, &mut self.rng)
        };
        self.set_mines(&layout);
    }

    fn set_mines(&mut self, mines: &[usize]) {
        for &i in mines {
            self.cells[i].mine = true;
        }
        for i in 0..self.cells.len() {
            let count = self.neighbors(i).filter(|&n| self.cells[n].mine).count();
            self.cells[i].adjacent = count as u8;
        }
        self.mines = mines.len();
        self.closed_safe = self.cells.len() - mines.len();
        self.phase = Phase::Playing;
    }

    /// 지뢰가 아닌 칸 하나를 연다. 주변 지뢰가 0이면 이웃으로 번져 나간다 (BFS).
    /// 깃발 칸은 건너뛰고, ? 칸은 열린다.
    fn reveal(&mut self, start: usize) {
        let mut queue = VecDeque::from([start]);
        while let Some(i) = queue.pop_front() {
            let cell = &mut self.cells[i];
            if cell.open || cell.mine || cell.mark == Mark::Flag {
                continue;
            }
            cell.open = true;
            cell.mark = Mark::None;
            self.closed_safe -= 1;
            if cell.adjacent == 0 {
                queue.extend(self.neighbors(i));
            }
        }
    }

    /// 열린 숫자 칸: 주변 깃발 수가 숫자와 같으면 깃발 아닌 주변 칸을 모두 연다.
    /// 깃발을 잘못 꽂았다면 여기서 지뢰를 열어 진다.
    fn chord(&mut self, index: usize) -> bool {
        let need = self.cells[index].adjacent as usize;
        if need == 0 {
            return false;
        }
        let flags = self.neighbors(index).filter(|&n| self.cells[n].mark == Mark::Flag).count();
        if flags != need {
            return false;
        }
        let targets: Vec<usize> = self
            .neighbors(index)
            .filter(|&n| !self.cells[n].open && self.cells[n].mark != Mark::Flag)
            .collect();
        if targets.is_empty() {
            return false;
        }
        let hit: Vec<usize> = targets.iter().copied().filter(|&n| self.cells[n].mine).collect();
        if hit.is_empty() {
            for t in targets {
                self.reveal(t);
            }
            self.check_win();
        } else {
            self.lose(&hit);
        }
        true
    }

    fn lose(&mut self, hit: &[usize]) {
        for &i in hit {
            self.cells[i].exploded = true;
        }
        self.phase = Phase::Lost;
    }

    /// 진행 중인 판을 행마다 한 줄 글자로 (minesweeper-save.toml용). 대문자 = 지뢰.
    /// `.`/`*` 닫힘, `f`/`F` 깃발, `q`/`Q` 물음표, `o` 열림
    pub fn snapshot(&self) -> Vec<String> {
        self.cells
            .chunks(self.cols)
            .map(|row| {
                row.iter()
                    .map(|c| match (c.open, c.mark, c.mine) {
                        (true, _, _) => 'o',
                        (false, Mark::None, false) => '.',
                        (false, Mark::None, true) => '*',
                        (false, Mark::Flag, false) => 'f',
                        (false, Mark::Flag, true) => 'F',
                        (false, Mark::Question, false) => 'q',
                        (false, Mark::Question, true) => 'Q',
                    })
                    .collect()
            })
            .collect()
    }

    /// `snapshot`으로 저장한 판을 되살린다. 난이도와 맞지 않거나 이어 할 수 없는 판이면 None.
    pub fn restore(difficulty: Difficulty, board: &[String], no_guess: bool) -> Option<Self> {
        let (cols, rows, mines) = difficulty.size();
        if board.len() != rows || board.iter().any(|row| row.chars().count() != cols) {
            return None;
        }
        let codes: Vec<char> = board.iter().flat_map(|row| row.chars()).collect();
        let mine_at: Vec<usize> = (0..codes.len()).filter(|&i| matches!(codes[i], '*' | 'F' | 'Q')).collect();
        if mine_at.len() != mines || codes.iter().any(|c| !".*fFqQo".contains(*c)) {
            return None;
        }
        let mut game = Self { no_guess, ..Self::with_rng(cols, rows, mines, fastrand::Rng::new()) };
        game.set_mines(&mine_at);
        for (cell, code) in game.cells.iter_mut().zip(&codes) {
            match code {
                'o' => cell.open = true,
                'f' | 'F' => cell.mark = Mark::Flag,
                'q' | 'Q' => cell.mark = Mark::Question,
                _ => {}
            }
        }
        let opened = game.cells.iter().filter(|c| c.open).count();
        game.closed_safe -= opened;
        // 하나도 안 연 판(지뢰 배치 전)이나 이미 다 푼 판은 이어 할 게 없다
        (opened > 0 && game.closed_safe > 0).then_some(game)
    }

    /// 지뢰 아닌 칸을 모두 열면 승리. 남은 지뢰에는 깃발을 꽂아 준다.
    fn check_win(&mut self) {
        if self.closed_safe == 0 {
            self.phase = Phase::Won;
            for cell in self.cells.iter_mut().filter(|c| c.mine) {
                cell.mark = Mark::Flag;
            }
        }
    }
}

/// 가로 `cols`·세로 `rows` 판에서 `index` 칸의 이웃 (최대 8칸, 판 밖은 뺀다)
pub(crate) fn neighbors(cols: usize, rows: usize, index: usize) -> impl Iterator<Item = usize> + use<> {
    let (cols, rows) = (cols as isize, rows as isize);
    let (x, y) = (index as isize % cols, index as isize / cols);
    (-1..=1)
        .flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
        .filter(move |&(nx, ny)| (nx, ny) != (x, y) && (0..cols).contains(&nx) && (0..rows).contains(&ny))
        .map(move |(nx, ny)| (ny * cols + nx) as usize)
}

#[cfg(test)]
mod tests;

/// 찍기 없는 판 분석 (테스트 빌드에서만, `analysis.rs` 맨 위에 실행 방법)
#[cfg(test)]
mod analysis;
