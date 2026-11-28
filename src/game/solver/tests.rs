use super::*;

/// 지뢰 배치로 칸마다 주변 지뢰 수
fn numbers(cols: usize, rows: usize, mine: &[bool]) -> Vec<u8> {
    (0..cols * rows).map(|i| neighbors(cols, rows, i).filter(|&n| mine[n]).count() as u8).collect()
}

fn solver_with(cols: usize, rows: usize, mine_at: &[usize], revealed: &[usize]) -> Solver {
    let mut mine = vec![false; cols * rows];
    for &m in mine_at {
        mine[m] = true;
    }
    let nums = numbers(cols, rows, &mine);
    let mut solver = Solver::new(cols, rows, mine_at.len());
    for &i in revealed {
        solver.reveal(i, nums[i]);
    }
    solver
}

#[test]
fn one_two_one_finds_both_mines_and_the_middle() {
    // 1 2 1
    // * . *
    let mut solver = solver_with(3, 2, &[3, 5], &[0, 1, 2]);
    assert_eq!(solver.deduce(), vec![4]);
    assert_eq!(solver.known(3), Known::Mine);
    assert_eq!(solver.known(5), Known::Mine);
}

#[test]
fn pair_rule_handles_overlap_not_only_subsets() {
    // 닫힌 칸 a1~a5(1~5) 아래 "1 1 1 2 2": 셋째 1 = {2,3,4} 중 1개, 첫째 2 = {3,4,5} 중 2개
    let a = Constraint { cells: vec![2, 3, 4], mines: 1 };
    let b = Constraint { cells: vec![3, 4, 5], mines: 2 };
    let mut found = Vec::new();
    pair_rule(&a, &b, &mut found);
    found.sort_by_key(|&(i, _)| i);
    assert_eq!(found, vec![(2, Known::Safe), (5, Known::Mine)]);
}

#[test]
fn pair_rule_covers_subsets() {
    // {1,2} 중 1개, {1,2,3} 중 1개 → 3 안전
    let a = Constraint { cells: vec![1, 2], mines: 1 };
    let b = Constraint { cells: vec![1, 2, 3], mines: 1 };
    let mut found = Vec::new();
    pair_rule(&a, &b, &mut found);
    assert_eq!(found, vec![(3, Known::Safe)]);
}

#[test]
fn fifty_fifty_is_stuck() {
    // 0 0
    // 1 1
    // * .   (어느 쪽이든 말이 된다)
    let mut solver = solver_with(2, 3, &[4], &[0, 1, 2, 3]);
    assert!(solver.deduce().is_empty());
    assert_eq!(solver.known(4), Known::Unknown);
    assert_eq!(solver.known(5), Known::Unknown);
}

#[test]
fn mine_count_settles_cells_no_number_touches() {
    // 1 1 . .   지뢰 1개가 왼쪽 아래 둘 중 하나에 있으니 오른쪽 칸들은 지뢰 총수(1)로 안전
    // . . . .
    let mut solver = solver_with(4, 2, &[4], &[0, 1]);
    solver.settle();
    for i in [2, 3, 6, 7] {
        assert_eq!(solver.known(i), Known::Safe, "칸 {i}");
    }
    // 4와 5는 여전히 둘 중 하나
    assert_eq!(solver.known(4), Known::Unknown);
}

/// 작은 판에서 보이는 것과 맞는 배치를 모두 세어 본 정답과 풀이기를 비교한다.
/// 예산이 넉넉하면 정확히 같아야 하고, 예산이 모자라도 틀린 확정은 없어야 한다.
#[test]
fn matches_brute_force_on_small_boards() {
    let mut rng = fastrand::Rng::with_seed(1);
    let mut checked = 0;
    for _ in 0..400 {
        let (cols, rows) = if rng.bool() { (4, 4) } else { (5, 4) };
        let total = cols * rows;
        let mines = rng.usize(2..=6);
        let mut mine = vec![false; total];
        for i in rng.choose_multiple(0..total, mines) {
            mine[i] = true;
        }
        let nums = numbers(cols, rows, &mine);

        // 안전한 칸 몇 개를 연다 (0이면 실제 게임처럼 번진다)
        let mut open = vec![false; total];
        for _ in 0..rng.usize(1..=3) {
            let safe: Vec<usize> = (0..total).filter(|&i| !mine[i] && !open[i]).collect();
            let Some(&start) = rng.choice(safe.iter()) else { break };
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                if open[i] {
                    continue;
                }
                open[i] = true;
                if nums[i] == 0 {
                    stack.extend(neighbors(cols, rows, i));
                }
            }
        }

        // 정답: 보이는 숫자와 지뢰 총수에 맞는 모든 배치
        let mut always_mine = vec![true; total];
        let mut always_safe = vec![true; total];
        let mut layouts = 0;
        for_each_combination(total, mines, &mut |chosen| {
            let mut m = vec![false; total];
            for &c in chosen {
                m[c] = true;
            }
            let fits = (0..total)
                .filter(|&i| open[i])
                .all(|i| !m[i] && neighbors(cols, rows, i).filter(|&n| m[n]).count() as u8 == nums[i]);
            if fits {
                layouts += 1;
                for i in 0..total {
                    if m[i] { always_safe[i] = false } else { always_mine[i] = false }
                }
            }
        });
        assert!(layouts > 0);

        let reveal_all = |solver: &mut Solver| {
            for i in (0..total).filter(|&i| open[i]) {
                solver.reveal(i, nums[i]);
            }
        };
        let mut full = Solver::new(cols, rows, mines);
        reveal_all(&mut full);
        full.settle();
        let mut tight = Solver::with_budget(cols, rows, mines, 3);
        reveal_all(&mut tight);
        tight.settle();

        for i in (0..total).filter(|&i| !open[i]) {
            let truth = if always_safe[i] {
                Known::Safe
            } else if always_mine[i] {
                Known::Mine
            } else {
                Known::Unknown
            };
            assert_eq!(full.known(i), truth, "{cols}x{rows} 지뢰 {mines}, 칸 {i}");
            let t = tight.known(i);
            assert!(t == Known::Unknown || t == truth, "예산이 모자랄 때 틀린 확정: 칸 {i}");
        }
        checked += 1;
    }
    assert_eq!(checked, 400);
}

/// 0..n에서 k개를 고르는 모든 조합
fn for_each_combination(n: usize, k: usize, f: &mut impl FnMut(&[usize])) {
    fn go(start: usize, n: usize, k: usize, chosen: &mut Vec<usize>, f: &mut impl FnMut(&[usize])) {
        if chosen.len() == k {
            f(chosen);
            return;
        }
        for i in start..n {
            if n - i < k - chosen.len() {
                break;
            }
            chosen.push(i);
            go(i + 1, n, k, chosen, f);
            chosen.pop();
        }
    }
    go(0, n, k, &mut Vec::with_capacity(k), f);
}
