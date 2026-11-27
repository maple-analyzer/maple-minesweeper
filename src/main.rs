#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clock;
mod config;
mod game;
mod platform;
mod tray;

slint::include_modules!();

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::winit_030::winit;
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use windows_sys::Win32::Foundation::HWND;

use clock::{Stopwatch, format_clock};
use config::{ConfigStore, WindowPos, WindowSize};
use game::{CellView, Difficulty, Game, Phase};

// 배율 1일 때의 화면 치수 (논리 px). ui/app.slint의 bar-h, pad, panel-w, panel-h와 같아야 한다.
const BAR: f32 = 24.0;
const PAD: f32 = 6.0;
/// 가로 배치: 보드 왼쪽 정보 구역의 폭
const PANEL_W: f32 = 96.0;
/// 세로 배치: 보드 위 정보 구역의 높이
const PANEL_H: f32 = 44.0;
/// 칸 한 변 (간격 포함)
const CELL: f32 = 32.0;
/// 최소 크기 = 기준 크기의 이 배율
const MIN_SCALE: f32 = 0.6;
const TICK: Duration = Duration::from_millis(100);

/// 칸 모습 → ui/app.slint의 칸 값
fn cell_code(view: CellView) -> i32 {
    match view {
        CellView::Closed => 0,
        CellView::Flag => 1,
        CellView::Question => 2,
        CellView::Exploded => 3,
        CellView::Mine => 4,
        CellView::WrongFlag => 5,
        CellView::Open(n) => 10 + n as i32,
    }
}

struct App {
    store: ConfigStore,
    hwnd: Option<HWND>,
    game: Game,
    stopwatch: Stopwatch,
    cells: Rc<VecModel<i32>>,
}

impl App {
    fn tick(&mut self, ui: &AppWindow) {
        if self.hwnd.is_none() {
            // winit 창은 이벤트 루프가 돈 뒤에 생기므로 처음 몇 틱 안에 잡는다.
            if let Some(hwnd) = platform::hwnd_of(ui.window()) {
                platform::make_overlay(hwnd, self.store.config.position);
                self.hwnd = Some(hwnd);
            }
        }
        if platform::take_drag_finished() {
            self.save_window_placement(ui);
        }
        self.show_time(ui);
    }

    fn on_cell(&mut self, ui: &AppWindow, index: usize, button: PointerEventButton) {
        let changed = match button {
            PointerEventButton::Left => self.game.open(index),
            PointerEventButton::Right => self.game.cycle_mark(index),
            _ => false,
        };
        if !changed {
            return;
        }
        // 타이머: 첫 클릭으로 판이 시작되면 돌리고, 끝나면 멈춘다.
        match self.game.phase() {
            Phase::Playing => self.stopwatch.start(),
            Phase::Won | Phase::Lost => self.stopwatch.stop(),
            Phase::Ready => {}
        }
        self.refresh(ui);
    }

    fn new_game(&mut self, ui: &AppWindow) {
        self.game = Game::new(self.store.config.difficulty);
        self.stopwatch = Stopwatch::default();
        self.refresh(ui);
    }

    /// 게임 상태를 화면에 반영한다. 칸은 바뀐 것만 다시 넣는다.
    fn refresh(&self, ui: &AppWindow) {
        if self.cells.row_count() != self.game.len() {
            self.cells.set_vec(vec![0; self.game.len()]);
        }
        for i in 0..self.game.len() {
            let code = cell_code(self.game.view(i));
            if self.cells.row_data(i) != Some(code) {
                self.cells.set_row_data(i, code);
            }
        }
        ui.set_cols(self.game.cols() as i32);
        ui.set_rows(self.game.rows() as i32);
        ui.set_mines_text(format!("지뢰 {}", self.game.mines_left()).into());
        ui.set_outcome(match self.game.phase() {
            Phase::Ready | Phase::Playing => 0,
            Phase::Won => 1,
            Phase::Lost => 2,
        });
        self.show_time(ui);
    }

    fn show_time(&self, ui: &AppWindow) {
        let text = format_clock(self.stopwatch.elapsed());
        if ui.get_time_text() != text.as_str() {
            ui.set_time_text(text.into());
        }
    }

    fn base(&self) -> (f32, f32) {
        base_size(self.store.config.portrait, self.store.config.difficulty)
    }

    /// 난이도를 바꾸면 새 판을 시작하고, 칸 크기는 그대로 둔 채 창 크기를 바꾼다.
    fn choose_difficulty(&mut self, ui: &AppWindow, difficulty: Difficulty) {
        if difficulty == self.store.config.difficulty {
            return;
        }
        self.relayout(ui, self.store.config.portrait, difficulty);
        self.new_game(ui);
    }

    /// 가로 ↔ 세로 전환. 칸 크기는 그대로 두고 창 비율만 바꾼다.
    fn toggle_orientation(&mut self, ui: &AppWindow) {
        self.relayout(ui, !self.store.config.portrait, self.store.config.difficulty);
    }

    /// 배치나 난이도가 바뀌면 기준 크기가 바뀐다. 지금 배율(= 칸 크기)을 유지한 채 창 크기를 다시 맞춘다.
    fn relayout(&mut self, ui: &AppWindow, portrait: bool, difficulty: Difficulty) {
        let window = ui.window();
        let logical = window.size().to_logical(window.scale_factor());
        let scale = logical.width / self.base().0;

        self.store.config.portrait = portrait;
        self.store.config.difficulty = difficulty;
        let base = self.base();
        let size = sized(base, scale);
        apply_layout(ui, portrait, difficulty, base);
        if let Some(hwnd) = self.hwnd {
            platform::resize_on_screen(hwnd, size);
        }
        self.store.config.window = WindowSize::new(size.0, size.1);
        self.store.config.position = self.hwnd.map(platform::window_position).or(self.store.config.position);
        let _ = self.store.save();
    }

    /// 이동/크기 조절을 마친 순간(버튼을 놓을 때) 한 번만 저장한다. 바뀐 게 없으면 저장하지 않는다.
    fn save_window_placement(&mut self, ui: &AppWindow) {
        let window = ui.window();
        let logical = window.size().to_logical(window.scale_factor());
        let size = WindowSize::new(logical.width, logical.height).or(self.store.config.window);
        let position = self.hwnd.map(platform::window_position).or(self.store.config.position);
        if size != self.store.config.window || position != self.store.config.position {
            self.store.config.window = size;
            self.store.config.position = position;
            let _ = self.store.save();
        }
    }
}

/// 기준 크기 = 배율 1일 때의 창 크기 (논리 px). 배치와 난이도(보드 칸 수)로 정해진다.
/// 예: 초급 가로 402×324, 초급 세로 300×374, 고급 가로 1074×548
fn base_size(portrait: bool, difficulty: Difficulty) -> (f32, f32) {
    let (cols, rows, _) = difficulty.size();
    let (board_w, board_h) = (cols as f32 * CELL, rows as f32 * CELL);
    if portrait {
        (PAD + board_w + PAD, BAR + PAD + PANEL_H + PAD + board_h + PAD)
    } else {
        (PAD + PANEL_W + PAD + board_w + PAD, BAR + PAD + board_h + PAD)
    }
}

/// 최소 크기 = 기준 크기 × MIN_SCALE (비율 유지)
fn min_size(base: (f32, f32)) -> (f32, f32) {
    (base.0 * MIN_SCALE, base.1 * MIN_SCALE)
}

/// 배율 `scale`로 창 크기를 구한다. 배율은 최소 크기 ~ 화면 작업 영역 사이로 맞춘다.
fn sized(base: (f32, f32), scale: f32) -> (f32, f32) {
    let (max_w, max_h) = platform::work_area_logical();
    let scale = scale.min(max_w / base.0).min(max_h / base.1).max(MIN_SCALE);
    ((base.0 * scale).round(), (base.1 * scale).round())
}

/// 시작 크기 (논리 px). 비율은 항상 기준 비율이고, 저장된 크기에서는 배율(폭)만 가져온다.
/// (저장된 비율이 어긋나 있어도 칸이 찌그러지지 않게)
fn start_size(base: (f32, f32), saved: Option<WindowSize>) -> (f32, f32) {
    sized(base, saved.map_or(1.0, |s| s.width / base.0))
}

fn apply_layout(ui: &AppWindow, portrait: bool, difficulty: Difficulty, base: (f32, f32)) {
    ui.set_portrait(portrait);
    ui.set_difficulty(difficulty.index());
    ui.set_base_width(base.0);
    ui.set_base_height(base.1);
}

fn select_backend(size: (f32, f32), saved_pos: Option<WindowPos>) -> Result<(), slint::PlatformError> {
    let (x, y) = platform::initial_position(size.0, size.1, saved_pos);
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(move |attrs| {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs
                // 처음 뜰 때도 활성화하지 않는다 (게임 포커스 유지)
                .with_active(false)
                .with_skip_taskbar(true)
                .with_inner_size(winit::dpi::LogicalSize::new(size.0, size.1))
                .with_position(winit::dpi::PhysicalPosition::new(x, y))
        })
        .select()
}

fn main() -> Result<(), slint::PlatformError> {
    if !platform::acquire_single_instance() {
        return Ok(());
    }

    let store = ConfigStore::load_beside_exe();
    let (portrait, difficulty) = (store.config.portrait, store.config.difficulty);
    let base = base_size(portrait, difficulty);
    let size = start_size(base, store.config.window);
    select_backend(size, store.config.position)?;
    let ui = AppWindow::new()?;
    apply_layout(&ui, portrait, difficulty, base);
    ui.window().set_size(slint::LogicalSize::new(size.0, size.1));
    if let Some(problem) = &store.problem {
        ui.set_notice(problem.as_str().into());
    }

    let cells = Rc::new(VecModel::from(Vec::<i32>::new()));
    ui.set_cells(ModelRc::from(cells.clone()));
    let app = Rc::new(RefCell::new(App {
        store,
        hwnd: None,
        game: Game::new(difficulty),
        stopwatch: Stopwatch::default(),
        cells,
    }));
    app.borrow().refresh(&ui);

    ui.on_new_game({
        let (app, ui_weak) = (app.clone(), ui.as_weak());
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                app.borrow_mut().new_game(&ui);
            }
        }
    });

    ui.on_difficulty_chosen({
        let (app, ui_weak) = (app.clone(), ui.as_weak());
        move |index| {
            if let (Some(ui), Some(difficulty)) = (ui_weak.upgrade(), Difficulty::from_index(index)) {
                app.borrow_mut().choose_difficulty(&ui, difficulty);
            }
        }
    });

    ui.on_cell_clicked({
        let (app, ui_weak) = (app.clone(), ui.as_weak());
        move |index, button| {
            if let Some(ui) = ui_weak.upgrade() {
                app.borrow_mut().on_cell(&ui, index as usize, button);
            }
        }
    });

    let chrome = ui.global::<Chrome>();
    // 드래그 시작만 Slint에서 받고, 이후 추적·종료는 Win32 서브클래스가 처리한다
    // (커서가 창 밖으로 나가도 끊기지 않게).
    chrome.on_drag_start({
        let app = app.clone();
        move |kind| {
            let app = app.borrow();
            let Some(hwnd) = app.hwnd else { return };
            platform::begin_drag(hwnd, kind, min_size(app.base()));
        }
    });
    chrome.on_toggle_orientation({
        let (app, ui_weak) = (app.clone(), ui.as_weak());
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                app.borrow_mut().toggle_orientation(&ui);
            }
        }
    });
    chrome.on_close(|| {
        let _ = slint::quit_event_loop();
    });

    let tick_timer = Timer::default();
    let tick = {
        let (app, ui_weak) = (app.clone(), ui.as_weak());
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                app.borrow_mut().tick(&ui);
            }
        }
    };
    tick_timer.start(TimerMode::Repeated, TICK, tick.clone());
    Timer::single_shot(Duration::ZERO, tick);

    let _tray = tray::install();

    ui.show()?;
    slint::run_event_loop()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_sizes_match_layout() {
        assert_eq!(base_size(false, Difficulty::Beginner), (402.0, 324.0));
        assert_eq!(base_size(true, Difficulty::Beginner), (300.0, 374.0));
        assert_eq!(base_size(false, Difficulty::Intermediate), (626.0, 548.0));
        assert_eq!(base_size(false, Difficulty::Expert), (1074.0, 548.0));
        assert_eq!(base_size(true, Difficulty::Expert), (972.0, 598.0));
    }
}
