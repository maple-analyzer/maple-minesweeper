#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod clock;
mod config;
mod fx;
mod game;
mod platform;
mod save;
mod sound;
mod tray;

slint::include_modules!();

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::winit;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use windows_sys::Win32::Foundation::HWND;

use clock::{Stopwatch, format_clock};
use config::{ConfigStore, Problem, WindowPos};
use game::{CellView, Difficulty, Game, Phase};
use save::SaveStore;

// 배율 1일 때의 화면 치수 (논리 px). 화면(ui/app.slint의 Metrics)에는 켤 때 이 값을 넣는다.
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
/// 효과가 도는 동안만 쓰는 프레임 간격 (효과가 끝나면 타이머를 멈춘다)
const FRAME: Duration = Duration::from_millis(16);

// 게임 쪽 값 → 화면 쪽 enum. 화면 enum(ui/app.slint)은 Slint가 Rust 타입으로 만들어 주므로
// 빠뜨린 경우가 있으면 컴파일러가 잡는다.

fn tile_of(view: CellView) -> Tile {
    let (kind, number) = match view {
        CellView::Closed => (TileKind::Closed, 0),
        CellView::Flag => (TileKind::Flag, 0),
        CellView::Question => (TileKind::Question, 0),
        CellView::Exploded => (TileKind::Exploded, 0),
        CellView::Mine => (TileKind::Mine, 0),
        CellView::WrongFlag => (TileKind::WrongFlag, 0),
        CellView::Open(n) => (TileKind::Open, i32::from(n)),
    };
    Tile { kind, number }
}

fn outcome_of(phase: Phase) -> Outcome {
    match phase {
        Phase::Ready | Phase::Playing => Outcome::Playing,
        Phase::Won => Outcome::Won,
        Phase::Lost => Outcome::Lost,
    }
}

fn fx_kind_of(kind: fx::Kind) -> FxKind {
    match kind {
        fx::Kind::Win => FxKind::Win,
        fx::Kind::Lose => FxKind::Lose,
        fx::Kind::Deal => FxKind::Deal,
    }
}

impl From<Difficulty> for Level {
    fn from(d: Difficulty) -> Self {
        match d {
            Difficulty::Beginner => Level::Beginner,
            Difficulty::Intermediate => Level::Intermediate,
            Difficulty::Expert => Level::Expert,
        }
    }
}

impl From<Level> for Difficulty {
    fn from(level: Level) -> Self {
        match level {
            Level::Beginner => Difficulty::Beginner,
            Level::Intermediate => Difficulty::Intermediate,
            Level::Expert => Difficulty::Expert,
        }
    }
}

struct App {
    store: ConfigStore,
    saves: SaveStore,
    hwnd: Option<HWND>,
    game: Game,
    stopwatch: Stopwatch,
    tiles: Rc<VecModel<Tile>>,
    /// 칸마다 효과 시작 시각 (ui/app.slint의 fx-delays)
    fx_delays: Rc<VecModel<f32>>,
    /// 지금 도는 효과. 없으면 프레임 타이머도 멈춰 있다.
    fx: Option<Effect>,
    fx_timer: Timer,
    /// 시간 표시용. 판이 진행 중일 때만 돈다.
    tick_timer: Timer,
    /// 보드 위 안내 카드. 한 번에 하나씩, 효과가 끝난 뒤에 보이고, 누르면 다음 카드가 나온다.
    cards: VecDeque<Card>,
    /// 판이 끝났을 때의 결과 카드. 효과가 끝나면 `cards` 뒤에 붙는다.
    result_card: Option<Card>,
    /// 마지막 저장이 실패했는지 (파일마다). 실패한 채로 있으면 제목줄에 "저장 안 됨".
    config_save_failed: bool,
    progress_save_failed: bool,
    /// 저장 실패 카드는 한 번 실행에 한 번만 (저장은 클릭마다 하므로)
    save_fail_warned: bool,
    /// 캡처 직후 잠깐 제목줄에 "캡처됨". 타이머가 끝나면 원래 제목으로 돌아간다.
    captured: bool,
    notice_timer: Timer,
}

/// 캡처 후 제목줄에 "캡처됨"을 보여 주는 시간
const CAPTURED_NOTICE: Duration = Duration::from_secs(2);

struct Effect {
    start: Instant,
    end_ms: f32,
    /// 아직 바뀐 모습을 보여 주지 않고 있는 칸 (패배: 고리가 닿으면 공개되는 지뢰·틀린 깃발).
    /// 칸마다 차례가 오는 시각은 `App::fx_delays`에 있다.
    pending: Vec<usize>,
}

impl App {
    /// 틱 타이머는 창 핸들을 잡을 때까지와 타이머가 흐르는 동안만 돈다 (가만히 있을 때는 깨어나지 않게).
    fn tick(&mut self, ui: &AppWindow) {
        if self.hwnd.is_none() {
            // winit 창은 이벤트 루프가 돈 뒤에 생기므로 처음 몇 틱 안에 잡는다.
            if let Some(hwnd) = platform::hwnd_of(ui.window()) {
                platform::make_overlay(hwnd, self.store.config.position);
                self.hwnd = Some(hwnd);
            }
        }
        self.show_time(ui);
        if self.hwnd.is_some() && !self.stopwatch.running() {
            self.tick_timer.stop();
        }
    }

    /// 좌클릭: 열기 또는 chording
    fn open_tile(&mut self, ui: &AppWindow, index: usize) {
        if self.game.open(index) {
            self.after_move(ui, index);
        }
    }

    /// 우클릭: 깃발 → ? → 표시 없음
    fn mark_tile(&mut self, ui: &AppWindow, index: usize) {
        if self.game.cycle_mark(index) {
            self.after_move(ui, index);
        }
    }

    /// 칸을 바꾼 뒤: 타이머, 판이 끝났으면 기록·효과·소리, 저장, 화면 반영
    fn after_move(&mut self, ui: &AppWindow, index: usize) {
        // 타이머: 첫 클릭으로 판이 시작되면(또는 이어 하던 판을 다시 누르면) 돌리고, 끝나면 멈춘다.
        // 첫 클릭에 바로 이기거나 질 수도 있으므로 결과를 보기 전에 먼저 시작한다.
        if self.game.phase() != Phase::Ready && !self.stopwatch.running() {
            self.stopwatch.start();
            self.tick_timer.restart();
        }
        let (cols, rows) = (self.game.cols(), self.game.rows());
        match self.game.phase() {
            Phase::Ready | Phase::Playing => {}
            Phase::Won => {
                self.stopwatch.stop();
                let difficulty = self.store.config.difficulty;
                let record = self.store.config.best_mut(self.game.no_guess()).record(difficulty, self.stopwatch.elapsed());
                if record {
                    self.save_config(ui);
                }
                self.result_card = Some(self.result_card_of(true, record));
                self.start_fx(ui, fx::win(cols, rows, index), Vec::new());
                sound::play_win(self.store.config.volume);
            }
            Phase::Lost => {
                self.stopwatch.stop();
                // 터진 칸에서 고리가 퍼지고, 지뢰·틀린 깃발은 고리가 닿을 때 공개된다
                let (mut exploded, mut mines, mut pending) = (Vec::new(), Vec::new(), Vec::new());
                for i in 0..self.game.len() {
                    match self.game.view(i) {
                        CellView::Exploded => exploded.push(i),
                        CellView::Mine => {
                            mines.push(i);
                            pending.push(i);
                        }
                        CellView::WrongFlag => pending.push(i),
                        _ => {}
                    }
                }
                let plan = fx::lose(cols, rows, &exploded);
                // 빨간 고리가 지뢰에 닿는 시각마다 펑 (틀린 깃발은 지뢰가 아니라 소리 없음)
                let hits: Vec<f32> = mines.iter().map(|&i| plan.delays[i]).collect();
                self.result_card = Some(self.result_card_of(false, false));
                self.start_fx(ui, plan, pending);
                sound::play_lose(self.store.config.volume, &hits);
            }
        }
        self.save_game(ui);
        self.refresh(ui);
        self.show_cards(ui);
    }

    /// 새 판: 떠 있던 카드도 모두 치운다 (저장 문제는 제목줄 "저장 안 됨"이 계속 알려 준다)
    fn new_game(&mut self, ui: &AppWindow) {
        self.game = Game::new(self.store.config.difficulty, self.store.config.no_guess);
        self.stopwatch = Stopwatch::default();
        self.cards.clear();
        self.result_card = None;
        ui.set_card_shown(false);
        self.start_fx(ui, fx::deal(self.game.cols(), self.game.rows()), Vec::new());
        self.save_game(ui);
        self.refresh(ui);
    }

    /// 결과 카드: 승리면 시간과 새 기록/최고 기록, 패배면 시간과 최고 기록
    fn result_card_of(&self, won: bool, record: bool) -> Card {
        let best = self.store.config.best(self.game.no_guess()).get(self.store.config.difficulty);
        Card {
            title: if won { "승리!" } else { "펑!" }.into(),
            line: format!("시간 {}", format_clock(self.stopwatch.elapsed())).into(),
            note: if record { "새 기록!".into() } else { best_text(best).into() },
            strong: record,
            tone: if won { CardTone::Win } else { CardTone::Lose },
            ..Card::default()
        }
    }

    /// 효과가 돌고 있지 않고 떠 있는 카드가 없으면 다음 카드를 띄운다.
    fn show_cards(&mut self, ui: &AppWindow) {
        if self.fx.is_some() || ui.get_card_shown() {
            return;
        }
        if let Some(card) = self.result_card.take() {
            self.cards.push_back(card);
        }
        if let Some(card) = self.cards.pop_front() {
            ui.set_card(card);
            ui.set_card_shown(true);
        }
    }

    /// 카드를 눌러 닫음: 다음 카드가 있으면 띄운다
    fn close_card(&mut self, ui: &AppWindow) {
        ui.set_card_shown(false);
        self.show_cards(ui);
    }

    fn save_config(&mut self, ui: &AppWindow) {
        self.config_save_failed = self.store.save().is_err();
        self.after_save(ui);
    }

    fn save_game(&mut self, ui: &AppWindow) {
        self.progress_save_failed = self.save_progress().is_err();
        self.after_save(ui);
    }

    /// 저장 상태를 제목줄에 반영하고, 처음 실패했을 때 한 번만 카드로 알린다.
    fn after_save(&mut self, ui: &AppWindow) {
        let failed = self.config_save_failed || self.progress_save_failed;
        if failed && !self.save_fail_warned {
            self.save_fail_warned = true;
            self.cards.push_back(Card {
                title: "저장 실패".into(),
                line: "exe 폴더에 쓸 수 없어요".into(),
                note: "기록·진행 중인 판이 남지 않아요".into(),
                note2: "쓸 수 있는 폴더로 옮겨 주세요".into(),
                tone: CardTone::Warn,
                ..Card::default()
            });
            self.show_cards(ui);
        }
        self.show_notice(ui);
    }

    /// 제목줄: 캡처 직후면 잠깐 "캡처됨", 설정 파일이 깨져 있거나(이번 실행 내내) 마지막 저장이 실패했으면 "저장 안 됨"
    fn show_notice(&self, ui: &AppWindow) {
        let unsaved = self.store.problem.is_some() || self.config_save_failed || self.progress_save_failed;
        let notice = if self.captured {
            "캡처됨"
        } else if unsaved {
            "저장 안 됨"
        } else {
            ""
        };
        ui.set_notice(notice.into());
    }

    /// 트레이 메뉴 Capture: 창을 바탕화면에 PNG로 저장한다. 성공은 제목줄에 잠깐, 실패는 카드로 알린다.
    fn capture(&mut self, ui: &AppWindow) {
        match capture::save(ui.window()) {
            Ok(_) => {
                self.captured = true;
                self.show_notice(ui);
                self.notice_timer.restart();
            }
            Err(reason) => {
                self.cards.push_back(Card {
                    title: "캡처 실패".into(),
                    line: "바탕화면에 저장하지 못했어요".into(),
                    note: reason.into(),
                    tone: CardTone::Warn,
                    ..Card::default()
                });
                self.show_cards(ui);
            }
        }
    }

    fn end_captured_notice(&mut self, ui: &AppWindow) {
        self.captured = false;
        self.show_notice(ui);
    }

    /// 효과를 시작한다 (앞의 효과는 끊는다). `pending` 칸은 차례가 올 때까지 이전 모습을 유지한다.
    /// 결과 카드는 효과가 끝난 뒤에 보인다.
    fn start_fx(&mut self, ui: &AppWindow, plan: fx::Plan, pending: Vec<usize>) {
        if plan.end_ms <= 0.0 {
            // 보여 줄 효과가 없음: 앞의 효과만 끊고 바로 결과 모습으로 (뒤따르는 refresh가 그린다)
            self.fx = None;
            self.fx_timer.stop();
            ui.set_fx_kind(FxKind::None);
            return;
        }
        self.fx_delays.set_vec(plan.delays);
        ui.set_fx_t(0.0);
        ui.set_fx_kind(fx_kind_of(plan.kind));
        self.fx = Some(Effect { start: Instant::now(), end_ms: plan.end_ms, pending });
        self.fx_timer.restart();
    }

    /// 효과 프레임. 효과가 끝나면 타이머를 멈추고, 판이 끝난 뒤라면 결과 카드를 띄운다.
    fn fx_frame(&mut self, ui: &AppWindow) {
        let Some(fx) = self.fx.as_mut() else {
            self.fx_timer.stop();
            return;
        };
        let t = fx.start.elapsed().as_secs_f32() * 1000.0;
        if t >= fx.end_ms {
            self.fx = None;
            self.fx_timer.stop();
            ui.set_fx_kind(FxKind::None);
            self.refresh(ui);
            self.show_cards(ui);
            return;
        }
        let (delays, tiles, game) = (&self.fx_delays, &self.tiles, &self.game);
        fx.pending.retain(|&i| {
            let due = delays.row_data(i).is_some_and(|d| d <= t);
            if due {
                tiles.set_row_data(i, tile_of(game.view(i)));
            }
            !due
        });
        ui.set_fx_t(t);
    }

    /// 진행 중인 판은 minesweeper-save.toml에 남기고, 아니면(시작 전·끝남) 지운다.
    /// 매 동작마다 불러서 강제 종료나 PC 종료에도 판이 남게 한다.
    fn save_progress(&self) -> std::io::Result<()> {
        if self.game.phase() == Phase::Playing {
            self.saves.save(self.store.config.difficulty, &self.game, self.stopwatch.elapsed())
        } else {
            self.saves.clear();
            Ok(())
        }
    }

    /// 게임 상태를 화면에 반영한다. 칸은 바뀐 것만 다시 넣는다.
    fn refresh(&self, ui: &AppWindow) {
        if self.tiles.row_count() != self.game.len() {
            self.tiles.set_vec(vec![Tile::default(); self.game.len()]);
        }
        for i in 0..self.game.len() {
            // 효과가 차례대로 공개할 칸은 그때 바꾼다 (fx_frame)
            if self.fx.as_ref().is_some_and(|fx| fx.pending.contains(&i)) {
                continue;
            }
            let tile = tile_of(self.game.view(i));
            if self.tiles.row_data(i).as_ref() != Some(&tile) {
                self.tiles.set_row_data(i, tile);
            }
        }
        ui.set_cols(self.game.cols() as i32);
        ui.set_rows(self.game.rows() as i32);
        ui.set_mines_text(format!("지뢰 {}", self.game.mines_left()).into());
        ui.set_outcome(outcome_of(self.game.phase()));
        let best = self.store.config.best(self.game.no_guess()).get(self.store.config.difficulty);
        ui.set_best_text(best_text(best).into());
        self.show_time(ui);
    }

    /// (같은 글자를 다시 넣어도 Slint가 바뀐 것으로 치지 않으므로 비교 없이 넣는다)
    fn show_time(&self, ui: &AppWindow) {
        ui.set_time_text(format_clock(self.stopwatch.elapsed()).into());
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
        let scale = self.current_scale(ui);
        self.store.config.portrait = portrait;
        self.store.config.difficulty = difficulty;
        let base = self.base();
        let (size, scale) = sized(base, scale);
        apply_layout(ui, portrait, difficulty, base);
        if let Some(hwnd) = self.hwnd {
            platform::resize_on_screen(hwnd, size);
        }
        self.store.config.scale = Some(scale);
        self.store.config.position = self.hwnd.map(platform::window_position).or(self.store.config.position);
        self.save_config(ui);
    }

    /// 지금 창의 배율 (창 폭 ÷ 기준 폭). 창 비율은 항상 기준 비율이므로 폭만 보면 된다.
    fn current_scale(&self, ui: &AppWindow) -> f32 {
        let window = ui.window();
        window.size().to_logical(window.scale_factor()).width / self.base().0
    }

    /// 이동/크기 조절을 마친 순간(버튼을 놓을 때) 한 번만 저장한다. 바뀐 게 없으면 저장하지 않는다.
    fn save_window_placement(&mut self, ui: &AppWindow) {
        let scale = Some(round_scale(self.current_scale(ui)));
        let position = self.hwnd.map(platform::window_position).or(self.store.config.position);
        if scale != self.store.config.scale || position != self.store.config.position {
            self.store.config.scale = scale;
            self.store.config.position = position;
            self.save_config(ui);
        }
    }
}

fn best_text(best: Option<Duration>) -> String {
    match best {
        Some(t) => format!("최고 {}", format_clock(t)),
        None => "최고 -".into(),
    }
}

/// 설정 파일을 읽지 못했을 때 켜자마자 띄우는 카드
fn problem_card(problem: Problem) -> Card {
    let line = match problem {
        Problem::Syntax { line: Some(n) } => format!("{} {n}번째 줄 오류", config::FILE_NAME),
        Problem::Syntax { line: None } => format!("{} 문법 오류", config::FILE_NAME),
        Problem::Unreadable => format!("{} 읽기 실패", config::FILE_NAME),
    };
    Card {
        title: "설정 파일 오류".into(),
        line: line.into(),
        note: "기본값으로 켰고, 고칠 때까지 저장 안 함".into(),
        note2: "앱을 끄고 고치거나 지워 주세요".into(),
        tone: CardTone::Warn,
        ..Card::default()
    }
}

/// 저장하는 배율은 소수 셋째 자리까지 (창 크기를 픽셀로 반올림하며 생기는 끝자리 흔들림을 버림)
fn round_scale(scale: f32) -> f32 {
    (scale * 1000.0).round() / 1000.0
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

/// 배율 `scale`로 창 크기(논리 px)를 구한다. 배율은 최소 배율 ~ 화면 작업 영역 사이로 맞추고,
/// 실제로 쓴 배율도 돌려준다.
fn sized(base: (f32, f32), scale: f32) -> ((f32, f32), f32) {
    let (max_w, max_h) = platform::work_area_logical();
    let scale = round_scale(scale.min(max_w / base.0).min(max_h / base.1).max(MIN_SCALE));
    (((base.0 * scale).round(), (base.1 * scale).round()), scale)
}

/// 콜백 연결용: 창이 아직 살아 있을 때만 `f(앱, 창)`을 부르는 함수
fn handler(app: &Rc<RefCell<App>>, ui: &AppWindow, f: impl Fn(&mut App, &AppWindow) + 'static) -> impl Fn() + 'static {
    let (app, ui_weak) = (app.clone(), ui.as_weak());
    move || {
        if let Some(ui) = ui_weak.upgrade() {
            f(&mut app.borrow_mut(), &ui);
        }
    }
}

/// 인자 하나를 받는 콜백용 `handler`
fn handler_with<A>(
    app: &Rc<RefCell<App>>,
    ui: &AppWindow,
    f: impl Fn(&mut App, &AppWindow, A) + 'static,
) -> impl Fn(A) + 'static {
    let (app, ui_weak) = (app.clone(), ui.as_weak());
    move |arg| {
        if let Some(ui) = ui_weak.upgrade() {
            f(&mut app.borrow_mut(), &ui, arg);
        }
    }
}

fn apply_layout(ui: &AppWindow, portrait: bool, difficulty: Difficulty, base: (f32, f32)) {
    ui.set_portrait(portrait);
    ui.set_level(difficulty.into());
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

    let mut store = ConfigStore::load_beside_exe();
    let saves = SaveStore::beside_exe();
    // 이어 할 판이 있으면 그 판의 난이도로 시작한다 (타이머는 다음 클릭부터 다시 흐름).
    let (game, stopwatch) = match saves.load() {
        Some((difficulty, game, elapsed)) => {
            store.config.difficulty = difficulty;
            (game, Stopwatch::resumed(elapsed))
        }
        None => (Game::new(store.config.difficulty, store.config.no_guess), Stopwatch::default()),
    };
    let (portrait, difficulty) = (store.config.portrait, store.config.difficulty);
    let base = base_size(portrait, difficulty);
    // 예전 형식([window] 폭)만 있으면 폭으로 배율을 구해 옮긴다 (다음 저장부터 scale로 남음)
    let saved_scale = store.config.scale.or(store.config.legacy_window.map(|w| w.width / base.0));
    let (size, scale) = sized(base, saved_scale.unwrap_or(1.0));
    store.config.scale = Some(scale);
    select_backend(size, store.config.position)?;
    let ui = AppWindow::new()?;
    // 화면 치수와 효과 시간은 Rust 상수 한 곳에서 정하고 화면에는 여기서 넣는다
    let metrics = ui.global::<Metrics>();
    metrics.set_bar(BAR);
    metrics.set_pad(PAD);
    metrics.set_panel_w(PANEL_W);
    metrics.set_panel_h(PANEL_H);
    metrics.set_min_scale(MIN_SCALE);
    let timing = ui.global::<FxTiming>();
    timing.set_appear_ms(fx::APPEAR_MS);
    timing.set_glow_ms(fx::GLOW_MS);
    timing.set_flash_ms(fx::FLASH_MS);
    timing.set_pop_ms(fx::POP_MS);
    timing.set_ring_half_ms(fx::RING_HALF_MS);
    apply_layout(&ui, portrait, difficulty, base);
    ui.window().set_size(slint::LogicalSize::new(size.0, size.1));
    let cards: VecDeque<Card> = store.problem.map(problem_card).into_iter().collect();

    let tiles = Rc::new(VecModel::from(Vec::<Tile>::new()));
    ui.set_tiles(ModelRc::from(tiles.clone()));
    let fx_delays = Rc::new(VecModel::from(Vec::<f32>::new()));
    ui.set_fx_delays(ModelRc::from(fx_delays.clone()));
    let app = Rc::new(RefCell::new(App {
        store,
        saves,
        hwnd: None,
        game,
        stopwatch,
        tiles,
        fx_delays,
        fx: None,
        fx_timer: Timer::default(),
        tick_timer: Timer::default(),
        cards,
        result_card: None,
        config_save_failed: false,
        progress_save_failed: false,
        save_fail_warned: false,
        captured: false,
        notice_timer: Timer::default(),
    }));
    {
        let mut a = app.borrow_mut();
        a.refresh(&ui);
        a.show_notice(&ui);
        a.show_cards(&ui);
    }

    // 타이머 두 개는 콜백을 한 번 걸어 두고 필요할 때만 restart/stop 한다.
    // 효과 프레임: 효과가 도는 동안만. 틱: 창 핸들을 잡을 때까지와 판이 진행 중일 때만.
    {
        let a = app.borrow();
        a.fx_timer.start(TimerMode::Repeated, FRAME, handler(&app, &ui, App::fx_frame));
        a.fx_timer.stop();
        a.tick_timer.start(TimerMode::Repeated, TICK, handler(&app, &ui, App::tick));
        a.notice_timer.start(TimerMode::SingleShot, CAPTURED_NOTICE, handler(&app, &ui, App::end_captured_notice));
        a.notice_timer.stop();
    }
    // 이벤트 루프가 돌자마자 한 번: 창 핸들을 최대한 빨리 잡아 포커스를 뺏지 않는 창으로 만든다.
    Timer::single_shot(Duration::ZERO, handler(&app, &ui, App::tick));
    // 이동/크기 조절을 마친 순간(버튼을 놓을 때) 창 위치·크기를 저장한다.
    platform::on_drag_finished(handler(&app, &ui, App::save_window_placement));

    ui.on_new_game(handler(&app, &ui, App::new_game));
    ui.on_card_closed(handler(&app, &ui, App::close_card));
    ui.on_level_chosen(handler_with(&app, &ui, |app, ui, level: Level| app.choose_difficulty(ui, level.into())));
    ui.on_tile_open(handler_with(&app, &ui, |app, ui, index: i32| app.open_tile(ui, index as usize)));
    ui.on_tile_mark(handler_with(&app, &ui, |app, ui, index: i32| app.mark_tile(ui, index as usize)));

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
    chrome.on_toggle_orientation(handler(&app, &ui, App::toggle_orientation));
    chrome.on_close(|| {
        let _ = slint::quit_event_loop();
    });

    ui.on_capture(handler(&app, &ui, App::capture));
    // 트레이 메뉴는 다른 스레드에서 불릴 수 있으므로 창 작업은 이벤트 루프로 넘긴다
    let ui_weak = ui.as_weak();
    let _tray = tray::install(move || {
        let _ = ui_weak.upgrade_in_event_loop(|ui| ui.invoke_capture());
    });

    ui.show()?;
    slint::run_event_loop()?;
    // 닫기(×)·트레이 종료 모두 여기로 온다. 마지막 동작 이후 흐른 시간까지 담아 저장한다.
    let _ = app.borrow().save_progress();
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
