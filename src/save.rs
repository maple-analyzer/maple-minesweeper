//! 실행 파일과 같은 폴더의 `minesweeper-save.toml`: 진행 중인 판.
//! - 판이 진행 중일 때만 있다. 판이 끝나거나 새 판을 시작하면 지운다.
//! - 읽지 못하거나 이어 할 수 없는 파일이면 새 판으로 시작한다 (설정과 달리 잃어도 큰일이 아님).

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::clock::millis;
use crate::config::{beside_exe, write_atomic};
use crate::game::{Difficulty, Game};

pub const FILE_NAME: &str = "minesweeper-save.toml";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedGame {
    difficulty: Difficulty,
    /// 저장할 때까지 흐른 시간 (밀리초). 꺼져 있던 시간은 들어가지 않는다.
    elapsed_ms: u64,
    /// 행마다 한 줄 (글자 뜻은 `Game::snapshot` 참고)
    board: Vec<String>,
    /// 찍기 없는 판으로 만든 판인지 (기록을 어느 쪽에 남길지). 예전 파일엔 없으므로 무작위 판으로 본다.
    #[serde(default)]
    no_guess: bool,
}

pub struct SaveStore {
    path: PathBuf,
}

impl SaveStore {
    pub fn beside_exe() -> Self {
        Self { path: beside_exe(FILE_NAME) }
    }

    #[cfg(test)]
    fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// 이어 할 판과 그때까지 흐른 시간
    pub fn load(&self) -> Option<(Difficulty, Game, Duration)> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let saved: SavedGame = toml::from_str(&text).ok()?;
        let game = Game::restore(saved.difficulty, &saved.board, saved.no_guess)?;
        Some((saved.difficulty, game, Duration::from_millis(saved.elapsed_ms)))
    }

    pub fn save(&self, difficulty: Difficulty, game: &Game, elapsed: Duration) -> std::io::Result<()> {
        let saved = SavedGame {
            difficulty,
            elapsed_ms: millis(elapsed),
            board: game.snapshot(),
            no_guess: game.no_guess(),
        };
        let text = toml::to_string_pretty(&saved).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &text)
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TestDir;
    use crate::game::{CellView, Phase};

    /// 폴더(`TestDir`)를 살려 두는 동안만 쓸 수 있고, 테스트가 끝나면 폴더째 지워진다.
    fn temp_store(tag: &str) -> (TestDir, SaveStore) {
        let dir = TestDir::new(tag);
        let store = SaveStore::at(dir.file(FILE_NAME));
        (dir, store)
    }

    #[test]
    fn save_load_clear() {
        let (_dir, store) = temp_store("save-cycle");
        assert!(store.load().is_none());

        let mut game = Game::new(Difficulty::Intermediate, true);
        game.open(100);
        store.save(Difficulty::Intermediate, &game, Duration::from_millis(12_345)).unwrap();

        let (difficulty, restored, elapsed) = store.load().expect("saved game");
        assert_eq!(difficulty, Difficulty::Intermediate);
        assert!(restored.no_guess());
        assert_eq!(elapsed, Duration::from_millis(12_345));
        assert_eq!(restored.phase(), Phase::Playing);
        assert_eq!(restored.snapshot(), game.snapshot());
        assert!(matches!(restored.view(100), CellView::Open(_)));

        store.clear();
        assert!(store.load().is_none());
        store.clear(); // 없는 파일을 지워도 괜찮다
    }

    #[test]
    fn broken_file_starts_fresh() {
        let (_dir, store) = temp_store("save-broken");
        std::fs::write(&store.path, "board = [[[").unwrap();
        assert!(store.load().is_none());
        std::fs::write(&store.path, "difficulty = \"beginner\"\nelapsed_ms = 5\nboard = [\"...\"]").unwrap();
        assert!(store.load().is_none());
    }
}
