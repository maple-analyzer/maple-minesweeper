use super::*;
use crate::game::Difficulty;

#[test]
fn random_keeps_first_click_area_empty() {
    let mut rng = fastrand::Rng::with_seed(5);
    for first in [0, 40, 80] {
        let mines = random(9, 9, 10, first, &mut rng);
        assert_eq!(mines.len(), 10);
        assert!(!mines.contains(&first));
        assert!(neighbors(9, 9, first).all(|n| !mines.contains(&n)));
    }
}

#[test]
fn solvable_tells_open_boards_from_fifty_fifty() {
    // 지뢰 하나가 구석: 첫 클릭으로 번져서 숫자로 확정된다
    assert!(solvable(5, 5, &[24], 0));
    // 오른쪽 아래 2칸에 지뢰 하나가 있고 그 둘을 가르는 숫자가 없음 (2×3판, 위에서 클릭)
    assert!(!solvable(2, 3, &[4], 0));
}

#[test]
fn fixing_alone_makes_solvable_boards_and_keeps_the_rules() {
    let mut rng = fastrand::Rng::with_seed(9);
    let limits = Limits { attempts: 0, fixes: 500, budget: ENUM_BUDGET };
    for difficulty in Difficulty::ALL {
        let (cols, rows, mines) = difficulty.size();
        for first in [0, rows / 2 * cols + cols / 2, cols * rows - 1] {
            for _ in 0..5 {
                let (layout, _) = no_guess(cols, rows, mines, first, &mut rng, limits);
                assert_eq!(layout.len(), mines);
                assert!(!layout.contains(&first));
                assert!(neighbors(cols, rows, first).all(|n| !layout.contains(&n)));
                assert!(solvable(cols, rows, &layout, first), "{difficulty:?} 첫 클릭 {first}");
            }
        }
    }
}

