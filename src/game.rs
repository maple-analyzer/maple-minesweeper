//! 지뢰찾기 규칙. 화면(Slint)과는 무관하게 칸 상태만 다룬다.
//!
//! - 지뢰는 첫 클릭 때 배치하며, 클릭한 칸과 주변 8칸은 비워 둔다.
//! - 좌클릭(`open`): 닫힌 칸은 열고, 열린 숫자 칸이면 chording.
//! - 우클릭(`cycle_mark`): 닫힘 → 깃발 → ? → 닫힘.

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

    /// 화면 쪽 번호 (0 초급, 1 중급, 2 고급)
    pub fn index(self) -> i32 {
        Self::ALL.iter().position(|&d| d == self).unwrap_or(0) as i32
    }

    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index).ok().and_then(|i| Self::ALL.get(i).copied())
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
    rng: fastrand::Rng,
}

impl Game {
    pub fn new(difficulty: Difficulty) -> Self {
        let (cols, rows, mines) = difficulty.size();
        Self::with_rng(cols, rows, mines, fastrand::Rng::new())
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
            rng,
        }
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
        let (cols, rows) = (self.cols as isize, self.rows as isize);
        let (x, y) = ((index % self.cols) as isize, (index / self.cols) as isize);
        (-1..=1)
            .flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
            .filter(move |&(nx, ny)| (nx, ny) != (x, y) && (0..cols).contains(&nx) && (0..rows).contains(&ny))
            .map(move |(nx, ny)| (ny * cols + nx) as usize)
    }

    /// 첫 클릭 칸과 주변 8칸을 뺀 자리에서 지뢰 자리를 무작위로 고른다.
    /// (보드가 너무 작아 그 자리가 모자라면 첫 클릭 칸만 뺀다.)
    fn place_mines(&mut self, first: usize) {
        let mut excluded = vec![false; self.cells.len()];
        excluded[first] = true;
        for n in self.neighbors(first) {
            excluded[n] = true;
        }
        let mut candidates: Vec<usize> = (0..self.cells.len()).filter(|&i| !excluded[i]).collect();
        if candidates.len() < self.mines {
            candidates = (0..self.cells.len()).filter(|&i| i != first).collect();
        }
        // 앞에서부터 mines개만 섞는 피셔-예이츠: 모든 조합이 같은 확률로 나온다.
        for k in 0..self.mines {
            let j = self.rng.usize(k..candidates.len());
            candidates.swap(k, j);
        }
        candidates.truncate(self.mines);
        self.set_mines(&candidates);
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
    pub fn restore(difficulty: Difficulty, board: &[String]) -> Option<Self> {
        let (cols, rows, mines) = difficulty.size();
        if board.len() != rows || board.iter().any(|row| row.chars().count() != cols) {
            return None;
        }
        let codes: Vec<char> = board.iter().flat_map(|row| row.chars()).collect();
        let mine_at: Vec<usize> = (0..codes.len()).filter(|&i| matches!(codes[i], '*' | 'F' | 'Q')).collect();
        if mine_at.len() != mines || codes.iter().any(|c| !".*fFqQo".contains(*c)) {
            return None;
        }
        let mut game = Self::with_rng(cols, rows, mines, fastrand::Rng::new());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 지뢰 위치를 직접 정한 판 (첫 클릭 전 단계를 건너뛰고 바로 진행 중)
    fn layout(cols: usize, rows: usize, mines: &[usize]) -> Game {
        let mut game = Game::with_rng(cols, rows, mines.len(), fastrand::Rng::with_seed(0));
        game.set_mines(mines);
        game
    }

    fn mine_count(game: &Game) -> usize {
        game.cells.iter().filter(|c| c.mine).count()
    }

    #[test]
    fn first_click_and_its_neighbors_are_never_mines() {
        for seed in 0..300 {
            let mut game = Game::with_rng(9, 9, 10, fastrand::Rng::with_seed(seed));
            let first = (seed as usize * 7) % 81;
            assert!(game.open(first));
            assert_eq!(mine_count(&game), 10, "seed {seed}");
            assert!(!game.cells[first].mine);
            for n in game.neighbors(first) {
                assert!(!game.cells[n].mine, "seed {seed}: neighbor {n} of {first}");
            }
            // 첫 칸 주변이 비어 있으니 반드시 0이고, 넓게 열린다
            assert_eq!(game.view(first), CellView::Open(0));
            assert_ne!(game.phase(), Phase::Lost);
        }
    }

    #[test]
    fn expert_board_places_exact_mine_count() {
        let mut game = Game::with_rng(30, 16, 99, fastrand::Rng::with_seed(42));
        game.open(0);
        assert_eq!(mine_count(&game), 99);
        assert_eq!(game.mines_left(), 99);
    }

    #[test]
    fn tiny_board_still_keeps_first_click_safe() {
        // 3×3에 지뢰 8개: 주변 8칸을 비울 수 없으니 첫 칸만 비운다
        for seed in 0..20 {
            let mut game = Game::with_rng(3, 3, 8, fastrand::Rng::with_seed(seed));
            game.open(4);
            assert_eq!(mine_count(&game), 8);
            assert_eq!(game.view(4), CellView::Open(8));
            assert_eq!(game.phase(), Phase::Won);
        }
        // 지뢰 수가 칸 수 이상이면 (칸 수 - 1)개로 줄인다
        let game = Game::with_rng(2, 2, 10, fastrand::Rng::with_seed(0));
        assert_eq!(game.mines_left(), 3);
    }

    #[test]
    fn difficulty_presets_and_indices() {
        for (i, d) in Difficulty::ALL.into_iter().enumerate() {
            assert_eq!(d.index(), i as i32);
            assert_eq!(Difficulty::from_index(i as i32), Some(d));
        }
        assert_eq!(Difficulty::from_index(3), None);
        assert_eq!(Difficulty::from_index(-1), None);
        let game = Game::new(Difficulty::Expert);
        assert_eq!((game.cols(), game.rows(), game.mines_left()), (30, 16, 99));
    }

    #[test]
    fn adjacent_counts() {
        // . * .
        // . . .
        // * . *
        let game = layout(3, 3, &[1, 6, 8]);
        let counts: Vec<u8> = game.cells.iter().map(|c| c.adjacent).collect();
        assert_eq!(counts, vec![1, 0, 1, 2, 3, 2, 0, 2, 0]);
    }

    #[test]
    fn opening_zero_floods_until_numbers() {
        // 5×3, 지뢰는 오른쪽 위 하나
        // . . . 1 *
        // . . . 1 1
        // . . . . .
        let mut game = layout(5, 3, &[4]);
        assert!(game.open(0));
        for i in 0..15 {
            if i == 4 {
                // 한 번에 다 열려 승리 → 남은 지뢰에 자동 깃발
                assert_eq!(game.view(i), CellView::Flag);
            } else {
                assert!(matches!(game.view(i), CellView::Open(_)), "cell {i}");
            }
        }
        assert_eq!(game.view(3), CellView::Open(1));
        assert_eq!(game.phase(), Phase::Won);
    }

    #[test]
    fn flood_stops_at_numbers_and_skips_flags() {
        // 5×1: . . * . .
        let mut game = layout(5, 1, &[2]);
        game.open(0);
        assert_eq!(game.view(0), CellView::Open(0));
        assert_eq!(game.view(1), CellView::Open(1));
        assert_eq!(game.view(3), CellView::Closed);

        // 깃발 칸은 연쇄로 열리지 않는다
        let mut game = layout(4, 1, &[3]);
        game.cycle_mark(1);
        game.open(0);
        assert_eq!(game.view(0), CellView::Open(0));
        assert_eq!(game.view(1), CellView::Flag);
        assert_eq!(game.view(2), CellView::Closed);
        assert_eq!(game.phase(), Phase::Playing);
    }

    #[test]
    fn mark_cycle_and_what_marks_block() {
        let mut game = layout(3, 1, &[2]);
        assert!(game.cycle_mark(0));
        assert_eq!(game.view(0), CellView::Flag);
        assert_eq!(game.mines_left(), 0);
        // 깃발은 좌클릭으로 열리지 않는다
        assert!(!game.open(0));
        assert!(game.cycle_mark(0));
        assert_eq!(game.view(0), CellView::Question);
        assert_eq!(game.mines_left(), 1);
        assert!(game.cycle_mark(0));
        assert_eq!(game.view(0), CellView::Closed);

        // ? 칸은 열린다
        game.cycle_mark(1);
        game.cycle_mark(1);
        assert!(game.open(1));
        assert_eq!(game.view(1), CellView::Open(1));
        // 열린 칸에는 표시를 할 수 없다
        assert!(!game.cycle_mark(1));
    }

    #[test]
    fn mines_left_can_go_negative() {
        let mut game = layout(3, 1, &[2]);
        game.cycle_mark(0);
        game.cycle_mark(1);
        assert_eq!(game.mines_left(), -1);
    }

    #[test]
    fn chord_opens_rest_when_flags_match() {
        // 3×3, 지뢰 2개
        // * . .
        // . . .
        // . . *
        let mut game = layout(3, 3, &[0, 8]);
        game.open(4); // 가운데 = 2
        assert_eq!(game.view(4), CellView::Open(2));

        // 깃발이 하나뿐이면 아무 일도 없다
        game.cycle_mark(0);
        assert!(!game.open(4));
        assert_eq!(game.view(1), CellView::Closed);

        // 깃발 수가 맞으면 나머지를 모두 연다 → 승리
        game.cycle_mark(8);
        assert!(game.open(4));
        assert_eq!(game.phase(), Phase::Won);
    }

    #[test]
    fn chord_with_wrong_flag_loses() {
        let mut game = layout(3, 3, &[0, 8]);
        game.open(4);
        game.cycle_mark(0);
        game.cycle_mark(2); // 틀린 깃발 (8이 진짜 지뢰)
        assert!(game.open(4));
        assert_eq!(game.phase(), Phase::Lost);
        assert_eq!(game.view(8), CellView::Exploded);
        assert_eq!(game.view(0), CellView::Flag);
        assert_eq!(game.view(2), CellView::WrongFlag);
    }

    #[test]
    fn chord_needs_a_number_and_something_to_open() {
        // . . . * .   → 0 0 1 * 1
        let mut game = layout(5, 1, &[3]);
        game.open(0); // 0, 0, 1 이 열림
        assert_eq!(game.phase(), Phase::Playing);
        assert!(!game.open(0)); // 0 칸은 chording 안 함
        game.cycle_mark(3);
        // 2번 칸(1)의 주변: 깃발 1개로 숫자와 맞지만 더 열 칸이 없음
        assert!(!game.open(2));
        assert_eq!(game.view(4), CellView::Closed);
    }

    #[test]
    fn losing_reveals_mines_and_wrong_flags() {
        // * * . .
        let mut game = layout(4, 1, &[0, 1]);
        game.cycle_mark(1); // 맞는 깃발
        game.cycle_mark(3); // 틀린 깃발
        game.cycle_mark(2);
        game.cycle_mark(2); // ? 표시
        game.open(0);
        assert_eq!(game.phase(), Phase::Lost);
        assert_eq!(game.view(0), CellView::Exploded);
        assert_eq!(game.view(1), CellView::Flag);
        assert_eq!(game.view(2), CellView::Question);
        assert_eq!(game.view(3), CellView::WrongFlag);

        // 끝난 판은 더 이상 바뀌지 않는다
        assert!(!game.open(2));
        assert!(!game.cycle_mark(2));
    }

    #[test]
    fn hidden_mines_show_after_loss() {
        let mut game = layout(3, 1, &[0, 2]);
        game.open(0);
        assert_eq!(game.view(0), CellView::Exploded);
        assert_eq!(game.view(2), CellView::Mine);
        assert_eq!(game.view(1), CellView::Closed);
    }

    #[test]
    fn winning_flags_remaining_mines() {
        // . * .
        let mut game = layout(3, 1, &[1]);
        game.open(0);
        assert_eq!(game.phase(), Phase::Playing);
        game.open(2);
        assert_eq!(game.phase(), Phase::Won);
        assert_eq!(game.view(1), CellView::Flag);
        assert_eq!(game.mines_left(), 0);
        assert!(!game.open(1));
    }

    #[test]
    fn snapshot_round_trip_resumes_the_same_board() {
        let mut game = Game::with_rng(9, 9, 10, fastrand::Rng::with_seed(7));
        game.open(40);
        let closed: Vec<usize> = (0..81).filter(|&i| game.view(i) == CellView::Closed).collect();
        game.cycle_mark(closed[0]);
        game.cycle_mark(closed[1]);
        game.cycle_mark(closed[1]);
        let board = game.snapshot();
        assert_eq!(board.len(), 9);

        let restored = Game::restore(Difficulty::Beginner, &board).expect("restorable");
        assert_eq!(restored.phase(), Phase::Playing);
        assert_eq!(restored.mines_left(), game.mines_left());
        assert_eq!(restored.closed_safe, game.closed_safe);
        for i in 0..81 {
            assert_eq!(restored.view(i), game.view(i), "cell {i}");
            assert_eq!(restored.cells[i].mine, game.cells[i].mine);
        }
        assert_eq!(restored.snapshot(), board);
    }

    #[test]
    fn restore_rejects_boards_that_do_not_fit() {
        let mut game = Game::with_rng(9, 9, 10, fastrand::Rng::with_seed(3));
        game.open(0);
        let board = game.snapshot();
        // 다른 난이도
        assert!(Game::restore(Difficulty::Intermediate, &board).is_none());
        // 줄이 모자람 / 줄 길이가 다름 / 모르는 글자 / 지뢰 수가 다름
        assert!(Game::restore(Difficulty::Beginner, &board[1..]).is_none());
        let mut bad = board.clone();
        bad[0].push('.');
        assert!(Game::restore(Difficulty::Beginner, &bad).is_none());
        // 첫 번째 닫힌 안전 칸('.')을 다른 글자로
        let replace_first_dot = |with: &str| {
            let mut b = board.clone();
            let r = b.iter().position(|row| row.contains('.')).expect("a closed safe cell");
            b[r] = b[r].replacen('.', with, 1);
            b
        };
        assert!(Game::restore(Difficulty::Beginner, &replace_first_dot("x")).is_none());
        assert!(Game::restore(Difficulty::Beginner, &replace_first_dot("*")).is_none());
        // 아무것도 안 연 판
        let untouched: Vec<String> = board.iter().map(|r| r.replace('o', ".")).collect();
        assert!(Game::restore(Difficulty::Beginner, &untouched).is_none());
    }

    #[test]
    fn neighbors_at_edges() {
        let game = layout(3, 3, &[]);
        let mut corner: Vec<usize> = game.neighbors(0).collect();
        corner.sort();
        assert_eq!(corner, vec![1, 3, 4]);
        assert_eq!(game.neighbors(4).count(), 8);
        assert_eq!(game.neighbors(5).count(), 5);
    }
}
