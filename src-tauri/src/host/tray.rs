use super::store::{Result, ERR};
use tauri::{
    menu::{CheckMenuItem, MenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let pinned = app
        .get_webview_window("board")
        .unwrap()
        .is_always_on_top()?;
    let pin = CheckMenuItem::with_id(app, "pin", "상단 고정", true, pinned, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .text("open", "보드 열기")
        .item(&pin)
        .text("gather", "꺼낸 메모 모으기")
        .text("settings", "설정")
        .text("quit", "종료")
        .build()?;
    app.manage(pin);
    TrayIconBuilder::with_id("deskboard")
        .icon(icon(false)?)
        .tooltip("DeskBoard")
        .menu(&menu)
        // Windows 앱처럼 왼쪽 클릭은 판을 열고, 메뉴는 오른쪽 클릭으로 연다.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                super::windows::show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let _ = tray_action(app.clone(), event.id().as_ref().into());
        })
        .build(app)?;
    Ok(())
}
fn icon(dark: bool) -> tauri::Result<tauri::image::Image<'static>> {
    tauri::image::Image::from_bytes(if dark {
        include_bytes!("../../icons/dark32.png")
    } else {
        include_bytes!("../../icons/light32.png")
    })
}
#[tauri::command]
pub fn tray_action(app: AppHandle, op: String) -> Result<()> {
    let board = app.get_webview_window("board").ok_or(ERR)?;
    match op.as_str() {
        "light" | "dark" => {
            let dark = op == "dark";
            if let Some(t) = app.tray_by_id("deskboard") {
                let _ = t.set_icon(Some(icon(dark).map_err(|_| ERR)?));
            }
            let _ = board.set_icon(icon(dark).map_err(|_| ERR)?);
        }
        "open" => super::windows::show(&app),
        "gather" => {
            super::windows::gather(&app, true);
        }
        "settings" => {
            super::windows::show(&app);
            let _ = app.emit("settings", ());
        }
        // 화면이 쓰던 글을 저장하는 동안 이 스레드(창을 돌리는 스레드)를 막지 않는다.
        "quit" => {
            std::thread::spawn(move || {
                super::leave::settle(&app);
                app.exit(0)
            });
        }
        "pin" => {
            let pin = crate::commands::control(board.clone(), "pin".into()).map_err(|_| ERR)?;
            let _ = app.emit("pin_changed", pin);
        }
        _ => return Err(ERR.into()),
    }
    Ok(())
}
