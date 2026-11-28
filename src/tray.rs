//! 작업표시줄 오른쪽 알림 영역 아이콘. 우클릭 메뉴에 Capture, Exit.

use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// build.rs의 `set_icon`이 넣는 아이콘 리소스 ID
const ICON_RESOURCE_ID: u16 = 1;

/// 반환값을 살려 두는 동안만 아이콘이 보인다.
/// `capture`는 메뉴 처리 스레드에서 불리므로 Send여야 한다 (창 작업은 이벤트 루프로 넘길 것).
pub fn install(capture: impl Fn() + Send + Sync + 'static) -> Option<TrayIcon> {
    let menu = Menu::new();
    let capture_item = MenuItem::new("Capture", true, None);
    let exit = MenuItem::new("Exit", true, None);
    menu.append(&capture_item).ok()?;
    menu.append(&exit).ok()?;

    let (capture_id, exit_id) = (capture_item.id().clone(), exit.id().clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == capture_id {
            capture();
        } else if event.id == exit_id {
            let _ = slint::quit_event_loop();
        }
    }));

    TrayIconBuilder::new()
        .with_icon(Icon::from_resource(ICON_RESOURCE_ID, None).ok()?)
        .with_tooltip("지뢰찾기")
        .with_menu(Box::new(menu))
        .build()
        .ok()
}
