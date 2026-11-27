#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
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

use config::{ConfigStore, WindowPos, WindowSize};

/// 가로 배치 기준 크기: [정보 구역 96 | 보드 288] + 여백, 제목줄 24
const LANDSCAPE_BASE: (f32, f32) = (402.0, 324.0);
/// 세로 배치 기준 크기: 보드 288 + 여백, 제목줄 24 + 정보 구역 44
const PORTRAIT_BASE: (f32, f32) = (300.0, 374.0);
/// 최소 크기 = 기준 크기의 이 배율
const MIN_SCALE: f32 = 0.6;
const TICK: Duration = Duration::from_millis(100);
const CELL_COUNT: usize = 81;

// 0단계 임시 칸 상태 (ui/app.slint와 같은 값)
const CLOSED: i32 = 0;
const OPEN: i32 = 1;
const FLAG: i32 = 2;
const QUESTION: i32 = 3;

struct App {
    store: ConfigStore,
    hwnd: Option<HWND>,
    cells: Rc<VecModel<i32>>,
    left_clicks: u32,
    right_clicks: u32,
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
    }

    fn on_cell(&mut self, ui: &AppWindow, index: usize, button: PointerEventButton) {
        let Some(state) = self.cells.row_data(index) else { return };
        let next = match button {
            PointerEventButton::Left => {
                self.left_clicks += 1;
                if state == CLOSED { OPEN } else { state }
            }
            PointerEventButton::Right => {
                self.right_clicks += 1;
                match state {
                    CLOSED => FLAG,
                    FLAG => QUESTION,
                    QUESTION => CLOSED,
                    other => other,
                }
            }
            _ => state,
        };
        self.cells.set_row_data(index, next);
        self.show_info(ui);
    }

    fn show_info(&self, ui: &AppWindow) {
        let lines: Vec<slint::SharedString> =
            vec![format!("좌클릭 {}", self.left_clicks).into(), format!("우클릭 {}", self.right_clicks).into()];
        ui.set_info_lines(ModelRc::new(VecModel::from(lines)));
    }

    /// 가로 ↔ 세로 전환. 지금 배율(k)은 그대로 두고 창 비율만 바꾼다.
    fn toggle_orientation(&mut self, ui: &AppWindow) {
        let window = ui.window();
        let logical = window.size().to_logical(window.scale_factor());
        let old = self.store.config.portrait;
        let scale = logical.width / base_size(old).0;
        let portrait = !old;
        let size = sized(portrait, scale);

        self.store.config.portrait = portrait;
        ui.set_portrait(portrait);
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

/// 배치별 기준 크기 (논리 px). ui/app.slint의 base-width/base-height와 같은 값.
fn base_size(portrait: bool) -> (f32, f32) {
    if portrait { PORTRAIT_BASE } else { LANDSCAPE_BASE }
}

/// 배치별 최소 크기 = 기준 크기 × MIN_SCALE (비율 유지)
fn min_size(portrait: bool) -> (f32, f32) {
    let (w, h) = base_size(portrait);
    (w * MIN_SCALE, h * MIN_SCALE)
}

/// 배율 `scale`(기준 크기 대비)로 창 크기를 구한다. 배율은 최소 크기 ~ 화면 작업 영역 사이로 맞춘다.
fn sized(portrait: bool, scale: f32) -> (f32, f32) {
    let (base_w, base_h) = base_size(portrait);
    let (max_w, max_h) = platform::work_area_logical();
    let scale = scale.min(max_w / base_w).min(max_h / base_h).max(MIN_SCALE);
    ((base_w * scale).round(), (base_h * scale).round())
}

/// 시작 크기 (논리 px). 비율은 항상 배치의 기준 비율이고, 저장된 크기에서는 배율(폭)만 가져온다.
/// (저장된 비율이 어긋나 있어도 칸이 찌그러지지 않게)
fn start_size(portrait: bool, saved: Option<WindowSize>) -> (f32, f32) {
    sized(portrait, saved.map_or(1.0, |s| s.width / base_size(portrait).0))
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
    let size = start_size(store.config.portrait, store.config.window);
    select_backend(size, store.config.position)?;
    let ui = AppWindow::new()?;
    ui.set_portrait(store.config.portrait);
    ui.window().set_size(slint::LogicalSize::new(size.0, size.1));
    if let Some(problem) = &store.problem {
        ui.set_notice(problem.as_str().into());
    }

    let cells = Rc::new(VecModel::from(vec![CLOSED; CELL_COUNT]));
    ui.set_cells(ModelRc::from(cells.clone()));
    let app = Rc::new(RefCell::new(App { store, hwnd: None, cells, left_clicks: 0, right_clicks: 0 }));
    app.borrow().show_info(&ui);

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
            platform::begin_drag(hwnd, kind, min_size(app.store.config.portrait));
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
