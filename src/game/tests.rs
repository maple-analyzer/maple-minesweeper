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
fn difficulty_presets() {
    let game = Game::new(Difficulty::Expert, false);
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

    let restored = Game::restore(Difficulty::Beginner, &board, false).expect("restorable");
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
    assert!(Game::restore(Difficulty::Intermediate, &board, false).is_none());
    // 줄이 모자람 / 줄 길이가 다름 / 모르는 글자 / 지뢰 수가 다름
    assert!(Game::restore(Difficulty::Beginner, &board[1..], false).is_none());
    let mut bad = board.clone();
    bad[0].push('.');
    assert!(Game::restore(Difficulty::Beginner, &bad, false).is_none());
    // 첫 번째 닫힌 안전 칸('.')을 다른 글자로
    let replace_first_dot = |with: &str| {
        let mut b = board.clone();
        let r = b.iter().position(|row| row.contains('.')).expect("a closed safe cell");
        b[r] = b[r].replacen('.', with, 1);
        b
    };
    assert!(Game::restore(Difficulty::Beginner, &replace_first_dot("x"), false).is_none());
    assert!(Game::restore(Difficulty::Beginner, &replace_first_dot("*"), false).is_none());
    // 아무것도 안 연 판
    let untouched: Vec<String> = board.iter().map(|r| r.replace('o', ".")).collect();
    assert!(Game::restore(Difficulty::Beginner, &untouched, false).is_none());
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

#[test]
fn no_guess_game_can_be_solved_without_guessing() {
    for seed in 0..10 {
        let mut game = Game { no_guess: true, ..Game::with_rng(30, 16, 99, fastrand::Rng::with_seed(seed)) };
        let first = 8 * 30 + 15;
        assert!(game.open(first));
        let mines: Vec<usize> = (0..game.len()).filter(|&i| game.cells[i].mine).collect();
        assert_eq!(mines.len(), 99);
        assert!(super::layout::solvable(30, 16, &mines, first), "seed {seed}");
    }
}
