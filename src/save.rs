//! 실행 파일과 같은 폴더의 `minesweeper-save.toml`: 진행 중인 판.
//! - 판이 진행 중일 때만 있다. 판이 끝나거나 새 판을 시작하면 지운다.
//! - 읽지 못하거나 이어 할 수 없는 파일이면 새 판으로 시작한다 (설정과 달리 잃어도 큰일이 아님).

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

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
        let game = Game::restore(saved.difficulty, &saved.board)?;
        Some((saved.difficulty, game, Duration::from_millis(saved.elapsed_ms)))
    }

    pub fn save(&self, difficulty: Difficulty, game: &Game, elapsed: Duration) -> std::io::Result<()> {
        let saved = SavedGame {
            difficulty,
            elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
            board: game.snapshot(),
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
    use crate::game::{CellView, Phase};

    fn temp_store(tag: &str) -> SaveStore {
        let dir = std::env::temp_dir().join(format!("mines-save-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        SaveStore::at(dir.join(FILE_NAME))
    }

    #[test]
    fn save_load_clear() {
        let store = temp_store("cycle");
        assert!(store.load().is_none());

        let mut game = Game::new(Difficulty::Intermediate);
        game.open(100);
        store.save(Difficulty::Intermediate, &game, Duration::from_millis(12_345)).unwrap();

        let (difficulty, restored, elapsed) = store.load().expect("saved game");
        assert_eq!(difficulty, Difficulty::Intermediate);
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
        let store = temp_store("broken");
        std::fs::write(&store.path, "board = [[[").unwrap();
        assert!(store.load().is_none());
        std::fs::write(&store.path, "difficulty = \"beginner\"\nelapsed_ms = 5\nboard = [\"...\"]").unwrap();
        assert!(store.load().is_none());
    }
}
