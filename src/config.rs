//! 실행 파일과 같은 폴더의 `minesweeper.toml`.
//! - 파일이 없으면 기본값으로 시작하고, 처음 저장할 때 만든다.
//! - 파일을 읽지 못하면(문법 오류 등) 기본값으로 시작하되, 사용자의 파일을 덮어쓰지 않는다.
//! - 빠진 항목은 기본값으로 채운다 (나중에 항목이 늘어나도 예전 파일을 그대로 읽음).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::clock::millis;
use crate::game::Difficulty;

pub const FILE_NAME: &str = "minesweeper.toml";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// true면 세로 배치 (정보 구역이 보드 위), false면 가로 배치 (정보 구역이 보드 왼쪽)
    pub portrait: bool,
    /// 마지막 난이도
    pub difficulty: Difficulty,
    /// true면 찍지 않고 풀 수 있는 판만 낸다 (첫 클릭 때 풀이기로 확인). false면 그냥 무작위
    pub no_guess: bool,
    /// 난이도별 최고 기록 (밀리초). 무작위 판
    pub best_ms: BestTimes,
    /// 찍기 없는 판의 최고 기록 (무작위 판과 따로 센다)
    pub best_ms_no_guess: BestTimes,
    /// 마지막 창 배율 (1 = 기준 크기). 창 비율은 난이도·배치로 정해지므로 배율 하나면 크기가 정해진다.
    /// 없으면 1. 최소 배율·화면 크기에 맞추는 건 켤 때 main.rs가 한다.
    pub scale: Option<f32>,
    /// 예전 형식의 창 크기 (`[window]`). 읽기만 하고 저장하지 않는다 (배율이 없을 때 폭으로 배율을 구함).
    #[serde(rename = "window", skip_serializing)]
    pub legacy_window: Option<LegacyWindow>,
    /// 마지막 창 위치 (화면 물리 px, 창 왼쪽 위). 없으면 화면 오른쪽 아래.
    pub position: Option<WindowPos>,
    /// 승리/패배 효과음 크기 0~100 (0이면 소리 없음, 100이면 기본 크기).
    /// 앱을 끈 상태에서 고쳐야 한다 (실행 중에는 앱이 파일을 덮어씀)
    pub volume: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            portrait: false,
            difficulty: Difficulty::default(),
            no_guess: true,
            best_ms: BestTimes::default(),
            best_ms_no_guess: BestTimes::default(),
            scale: None,
            legacy_window: None,
            position: None,
            volume: 100,
        }
    }
}

/// 난이도별 가장 빠른 승리 시간 (밀리초). 아직 이긴 적이 없으면 비어 있다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BestTimes {
    pub beginner: Option<u64>,
    pub intermediate: Option<u64>,
    pub expert: Option<u64>,
}

impl BestTimes {
    fn slot(&mut self, difficulty: Difficulty) -> &mut Option<u64> {
        match difficulty {
            Difficulty::Beginner => &mut self.beginner,
            Difficulty::Intermediate => &mut self.intermediate,
            Difficulty::Expert => &mut self.expert,
        }
    }

    pub fn get(mut self, difficulty: Difficulty) -> Option<Duration> {
        self.slot(difficulty).map(Duration::from_millis)
    }

    /// 기록을 깼으면 새 기록으로 바꾸고 true.
    /// 첫 클릭에 바로 이기면 거의 0ms인데, 0은 읽을 때 말이 안 되는 값으로 버리므로 최소 1ms로 남긴다.
    pub fn record(&mut self, difficulty: Difficulty, time: Duration) -> bool {
        let ms = millis(time).max(1);
        let slot = self.slot(difficulty);
        if slot.is_none_or(|best| ms < best) {
            *slot = Some(ms);
            true
        } else {
            false
        }
    }

    /// 0 같은 말이 안 되는 기록은 버린다.
    fn sanitized(mut self) -> Self {
        for d in Difficulty::ALL {
            let slot = self.slot(d);
            *slot = slot.filter(|&ms| ms > 0);
        }
        self
    }
}

/// 예전 `[window]` 표. 폭만 쓴다 (높이는 비율로 정해짐).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct LegacyWindow {
    pub width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPos {
    pub x: i32,
    pub y: i32,
}

impl WindowPos {
    /// 말이 안 되는 값은 버린다. 화면 밖인지는 켤 때 모니터 기준으로 다시 맞춘다.
    fn sanitized(self) -> Option<Self> {
        let ok = |v: i32| v.abs() < 100_000;
        (ok(self.x) && ok(self.y)).then_some(self)
    }
}

impl Config {
    fn normalized(mut self) -> Self {
        // 말이 안 되는 배율·폭(NaN, 0 이하, 비정상적으로 큰 값)은 버린다
        self.scale = self.scale.filter(|s| s.is_finite() && *s > 0.0 && *s < 20.0);
        self.legacy_window = self.legacy_window.filter(|w| w.width.is_finite() && w.width > 0.0 && w.width < 20_000.0);
        self.position = self.position.and_then(WindowPos::sanitized);
        self.best_ms = self.best_ms.sanitized();
        self.best_ms_no_guess = self.best_ms_no_guess.sanitized();
        self.volume = self.volume.clamp(0, 100);
        self
    }

    /// 판 종류(찍기 없는 판인지)에 맞는 최고 기록
    pub fn best(&self, no_guess: bool) -> BestTimes {
        if no_guess { self.best_ms_no_guess } else { self.best_ms }
    }

    pub fn best_mut(&mut self, no_guess: bool) -> &mut BestTimes {
        if no_guess { &mut self.best_ms_no_guess } else { &mut self.best_ms }
    }

    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str::<Config>(text).map(Config::normalized)
    }
}

pub struct ConfigStore {
    path: PathBuf,
    pub config: Config,
    /// false면 저장하지 않는다 (읽기 실패한 파일 보호)
    writable: bool,
    /// 읽기 실패한 까닭 (있으면 저장하지 않는다). 안내 글은 화면 쪽(main.rs)이 만든다.
    pub problem: Option<Problem>,
}

/// 설정 파일을 읽지 못한 까닭
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// 문법 오류. 몇 번째 줄인지 알면 `line` (1부터)
    Syntax { line: Option<usize> },
    /// 파일은 있는데 읽을 수 없음 (권한 등)
    Unreadable,
}

impl ConfigStore {
    pub fn load_beside_exe() -> Self {
        Self::load(beside_exe(FILE_NAME))
    }

    pub fn load(path: PathBuf) -> Self {
        let failed = |path, problem| Self { path, config: Config::default(), writable: false, problem: Some(problem) };
        match std::fs::read_to_string(&path) {
            Ok(text) => match Config::parse(&text) {
                Ok(config) => Self { path, config, writable: true, problem: None },
                Err(e) => {
                    let line = e.span().map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
                    failed(path, Problem::Syntax { line })
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self { path, config: Config::default(), writable: true, problem: None }
            }
            Err(_) => failed(path, Problem::Unreadable),
        }
    }

    /// 임시 파일에 쓴 뒤 교체해서, 도중에 꺼져도 파일이 깨지지 않게 한다.
    pub fn save(&self) -> std::io::Result<()> {
        if !self.writable {
            return Ok(());
        }
        let text = toml::to_string_pretty(&self.config).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &text)
    }
}

/// 실행 파일과 같은 폴더의 파일 경로
pub fn beside_exe(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join(name)
}

/// 임시 파일에 쓴 뒤 교체해서, 도중에 꺼져도 파일이 깨지지 않게 한다.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// 테스트용 임시 폴더. `%TEMP%`가 아니라 테스트 실행 파일 옆(target 안)에 만들고, 테스트가 끝나면 지운다.
#[cfg(test)]
pub struct TestDir(PathBuf);

#[cfg(test)]
impl TestDir {
    pub fn new(tag: &str) -> Self {
        let dir = beside_exe(&format!("test-tmp-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_starts_with_defaults() {
        let dir = TestDir::new("config-missing");
        let store = ConfigStore::load(dir.file("nope.toml"));
        assert_eq!(store.config, Config::default());
        assert!(store.problem.is_none());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = TestDir::new("config-roundtrip");
        let path = dir.file(FILE_NAME);
        let mut store = ConfigStore::load(path.clone());
        store.config.scale = Some(1.25);
        store.config.position = Some(WindowPos { x: -1200, y: 300 });
        store.config.portrait = true;
        store.config.difficulty = Difficulty::Expert;
        store.config.best_ms.record(Difficulty::Intermediate, Duration::from_millis(83_412));
        store.save().unwrap();
        assert_eq!(ConfigStore::load(path).config, store.config);
    }

    #[test]
    fn broken_file_is_never_overwritten() {
        let dir = TestDir::new("config-broken");
        let path = dir.file(FILE_NAME);
        std::fs::write(&path, "portrait = true\n\nwindow = [[[").unwrap();
        let store = ConfigStore::load(path.clone());
        assert_eq!(store.problem, Some(Problem::Syntax { line: Some(3) }));
        store.save().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "portrait = true\n\nwindow = [[[");
    }

    #[test]
    fn nonsense_values_are_dropped_or_clamped() {
        let c = Config::parse("scale = -1.0\nposition = { x = 999999, y = 0 }").unwrap();
        assert_eq!(c.scale, None);
        assert_eq!(c.position, None);
        assert_eq!(Config::parse("scale = nan").unwrap().scale, None);
        assert_eq!(Config::parse("scale = 1.5").unwrap().scale, Some(1.5));
        let c = Config::parse("[best_ms]\nbeginner = 0\nexpert = 99000").unwrap();
        assert_eq!(c.best_ms.get(Difficulty::Beginner), None);
        assert_eq!(c.best_ms.get(Difficulty::Expert), Some(Duration::from_secs(99)));
    }

    #[test]
    fn old_window_table_is_read_but_not_written_back() {
        let c = Config::parse("[window]\nwidth = 626.0\nheight = 548.0").unwrap();
        assert_eq!(c.legacy_window, Some(LegacyWindow { width: 626.0 }));
        assert_eq!(c.scale, None);
        assert!(!toml::to_string(&c).unwrap().contains("window"));
    }

    #[test]
    fn old_file_without_new_fields_loads() {
        let c = Config::parse("portrait = true").unwrap();
        assert_eq!(c.best_ms, BestTimes::default());
        assert_eq!(c.volume, 100);
        // 찍기 없는 판은 예전 파일에서도 켜진 채로 시작하고, 예전 기록은 무작위 판 기록으로 남는다
        let c = Config::parse("[best_ms]\nexpert = 99000").unwrap();
        assert!(c.no_guess);
        assert_eq!(c.best(false).get(Difficulty::Expert), Some(Duration::from_secs(99)));
        assert_eq!(c.best(true).get(Difficulty::Expert), None);
        assert_eq!(Config::parse("volume = 0").unwrap().volume, 0);
        assert_eq!(Config::parse("volume = 250").unwrap().volume, 100);
        assert_eq!(Config::parse("volume = -5").unwrap().volume, 0);
    }

    #[test]
    fn best_time_only_improves() {
        let mut best = BestTimes::default();
        assert!(best.record(Difficulty::Beginner, Duration::from_millis(50_000)));
        assert!(!best.record(Difficulty::Beginner, Duration::from_millis(50_000)));
        assert!(!best.record(Difficulty::Beginner, Duration::from_millis(60_000)));
        assert!(best.record(Difficulty::Beginner, Duration::from_millis(49_999)));
        assert_eq!(best.get(Difficulty::Beginner), Some(Duration::from_millis(49_999)));
        assert_eq!(best.get(Difficulty::Expert), None);
        // 첫 클릭 승리(0ms)도 다시 읽을 때 사라지지 않게
        assert!(best.record(Difficulty::Expert, Duration::ZERO));
        assert_eq!(best.sanitized().get(Difficulty::Expert), Some(Duration::from_millis(1)));
    }
}
