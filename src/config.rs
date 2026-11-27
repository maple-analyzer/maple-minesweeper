//! 실행 파일과 같은 폴더의 `config.toml`.
//! - 파일이 없으면 기본값으로 시작하고, 처음 저장할 때 만든다.
//! - 파일을 읽지 못하면(문법 오류 등) 기본값으로 시작하되, 사용자의 파일을 덮어쓰지 않는다.
//! - 빠진 항목은 기본값으로 채운다 (나중에 항목이 늘어나도 예전 파일을 그대로 읽음).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::game::Difficulty;

pub const FILE_NAME: &str = "config.toml";

/// 저장된 창 크기의 하한 (논리 px). 실제 최소 크기는 배치(가로/세로)마다 main.rs에서 정한다.
pub const MIN_WINDOW: (f32, f32) = (150.0, 150.0);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// true면 세로 배치 (정보 구역이 보드 위), false면 가로 배치 (정보 구역이 보드 왼쪽)
    pub portrait: bool,
    /// 마지막 난이도
    pub difficulty: Difficulty,
    /// 마지막 창 크기 (논리 px). 없으면 기본 크기.
    pub window: Option<WindowSize>,
    /// 마지막 창 위치 (화면 물리 px, 창 왼쪽 위). 없으면 화면 오른쪽 아래.
    pub position: Option<WindowPos>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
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

impl WindowSize {
    /// 최소 크기 이상으로. 말이 안 되는 값(NaN, 음수, 비정상적으로 큰 값)은 버린다.
    fn sanitized(self) -> Option<Self> {
        let ok = |v: f32| v.is_finite() && v > 0.0 && v < 20_000.0;
        (ok(self.width) && ok(self.height)).then(|| Self {
            width: self.width.max(MIN_WINDOW.0).round(),
            height: self.height.max(MIN_WINDOW.1).round(),
        })
    }

    pub fn new(width: f32, height: f32) -> Option<Self> {
        Self { width, height }.sanitized()
    }
}

impl Config {
    fn normalized(mut self) -> Self {
        self.window = self.window.and_then(WindowSize::sanitized);
        self.position = self.position.and_then(WindowPos::sanitized);
        self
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
    /// 읽기 실패 시 사용자에게 보여줄 짧은 안내
    pub problem: Option<String>,
}

impl ConfigStore {
    pub fn load_beside_exe() -> Self {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::load(dir.join(FILE_NAME))
    }

    pub fn load(path: PathBuf) -> Self {
        let failed = |path, what: &str| Self {
            path,
            config: Config::default(),
            writable: false,
            problem: Some(format!("{FILE_NAME} {what} · 기본값 사용")),
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match Config::parse(&text) {
                Ok(config) => Self { path, config, writable: true, problem: None },
                Err(_) => failed(path, "오류"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self { path, config: Config::default(), writable: true, problem: None }
            }
            Err(_) => failed(path, "읽기 실패"),
        }
    }

    /// 임시 파일에 쓴 뒤 교체해서, 도중에 꺼져도 파일이 깨지지 않게 한다.
    pub fn save(&self) -> std::io::Result<()> {
        if !self.writable {
            return Ok(());
        }
        let text = toml::to_string_pretty(&self.config).map_err(std::io::Error::other)?;
        let tmp = self.path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mines-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(FILE_NAME)
    }

    #[test]
    fn missing_file_starts_with_defaults() {
        let store = ConfigStore::load(temp_path("missing").with_file_name("nope.toml"));
        assert_eq!(store.config, Config::default());
        assert!(store.problem.is_none());
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_path("roundtrip");
        let mut store = ConfigStore::load(path.clone());
        store.config.window = WindowSize::new(400.0, 500.0);
        store.config.position = Some(WindowPos { x: -1200, y: 300 });
        store.config.portrait = true;
        store.config.difficulty = Difficulty::Expert;
        store.save().unwrap();
        assert_eq!(ConfigStore::load(path).config, store.config);
    }

    #[test]
    fn broken_file_is_never_overwritten() {
        let path = temp_path("broken");
        std::fs::write(&path, "window = [[[").unwrap();
        let store = ConfigStore::load(path.clone());
        assert!(store.problem.is_some());
        store.save().unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "window = [[[");
    }

    #[test]
    fn nonsense_values_are_dropped_or_clamped() {
        let c = Config::parse("window = { width = 10.0, height = -5.0 }\nposition = { x = 999999, y = 0 }").unwrap();
        assert_eq!(c.window, None);
        assert_eq!(c.position, None);
        let c = Config::parse("window = { width = 10.0, height = 900.0 }").unwrap();
        assert_eq!(c.window, WindowSize::new(MIN_WINDOW.0, 900.0));
    }
}
