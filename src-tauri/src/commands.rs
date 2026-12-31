use crate::host::{
    store::{Result, Store, ERR},
    titlebar,
};
use serde_json::Value as V;
use std::sync::Mutex;
use tauri::{
    ipc::{InvokeBody, Request, Response},
    Emitter, State, WebviewWindow as Win,
};
pub type Db<'a> = State<'a, Mutex<Store>>;
#[tauri::command]
pub fn load_day(db: Db, day: Option<String>, window: Win) -> Result<V> {
    let s = db.lock().map_err(|_| ERR)?;
    if let Some(id) = window.label().strip_prefix("tearout-") {
        return s.memo(s.item(id)?);
    }
    s.load(day)
}
#[tauri::command]
pub fn create_memo(db: Db, at: V, kind: String, payload: V, source: Option<String>) -> Result<V> {
    db.lock().map_err(|_| ERR)?.create_from(at, &kind, payload, source.as_deref())
}
#[tauri::command]
pub fn save_memo(
    db: Db,
    window: Win,
    id: String,
    blocks: V,
    md: String,
    expected: String,
) -> Result<V> {
    let m = db
        .lock()
        .map_err(|_| ERR)?
        .save(&id, blocks, &md, &expected)?;
    let _ = window.emit("memo_changed", &m);
    Ok(m)
}
#[tauri::command]
pub fn hold_unsaved(db: Db, id: String, value: V) -> Result<()> {
    db.lock().map_err(|_| ERR)?.hold(&id, value)
}
#[tauri::command]
pub fn unsaved(db: Db) -> Result<V> {
    Ok(db.lock().map_err(|_| ERR)?.unsaved())
}
#[tauri::command]
pub fn release_sensitive(db: Db, window: Win, id: String) -> Result<V> {
    let m = db.lock().map_err(|_| ERR)?.release_sensitive(&id)?;
    let _ = window.emit("memo_changed", &m);
    Ok(m)
}
#[tauri::command]
pub fn update_layout(db: Db, window: Win, changes: Vec<V>) -> Result<()> {
    use tauri::Manager;
    let ids: Vec<_> = changes.iter().filter(|c| c.get("editLock").is_some() || c.get("locked").is_some())
        .filter_map(|c| c["id"].as_str().map(str::to_owned)).collect();
    let mut s = db.lock().map_err(|_| ERR)?;
    s.patch(changes)?;
    let updates = ids.iter().map(|id| s.memo(s.item(id)?)).collect::<Result<Vec<_>>>()?;
    drop(s);
    for m in updates {
        if let Some(win) = window.get_webview_window(&format!("tearout-{}", m["id"].as_str().unwrap_or(""))) {
            let _ = win.set_resizable(m["editLock"] != true);
        }
        let _ = window.emit("memo_changed", &m);
    }
    crate::host::clock::wake(false);
    Ok(())
}
#[tauri::command]
pub fn delete_memos(db: Db, ids: Vec<String>) -> Result<()> {
    db.lock().map_err(|_| ERR)?.trash(&ids, false)
}
#[tauri::command]
pub fn restore_memos(db: Db, ids: Vec<String>) -> Result<()> {
    db.lock().map_err(|_| ERR)?.trash(&ids, true)
}
#[tauri::command]
pub fn set_titlebar_regions(rects: [[i32; 4]; 2]) {
    *titlebar::REGIONS.lock().unwrap() = rects
}
// Tauri's is_maximized() lags behind WM_SIZE; Win32 does not.
#[tauri::command]
pub fn maximized(window: Win) -> bool {
    window
        .hwnd()
        .map(|h| unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed(h.0 as _) } != 0)
        .unwrap_or(false)
}
// Q48: opens the Windows 11 snap layout flyout (Win+Z) for the board, because WebView2
// keeps the maximize-button hover from reaching the window's WM_NCHITTEST.
// Only when the board is the foreground window and no mouse button is down.
#[tauri::command]
pub fn snap_layout(window: Win) {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::GetForegroundWindow};
    let Ok(h) = window.hwnd() else { return };
    unsafe {
        if !std::ptr::eq(GetForegroundWindow(), h.0)
            || GetAsyncKeyState(VK_LBUTTON as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON as i32) < 0
            || GetAsyncKeyState(VK_LWIN as i32) < 0
            || GetAsyncKeyState(VK_RWIN as i32) < 0
        {
            return;
        }
        let key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let z = b'Z' as u16;
        let inputs = [key(VK_LWIN, false), key(z, false), key(z, true), key(VK_LWIN, true)];
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}
#[tauri::command]
pub fn control(window: Win, op: String) -> tauri::Result<bool> {
    match op.as_str() {
        "min" => window.minimize()?,
        "max" => {
            if window.is_maximized()? {
                window.unmaximize()?
            } else {
                window.maximize()?
            }
        }
        "close" => window.close()?,
        "move" => window.start_dragging()?,
        "pin" => {
            window.set_always_on_top(!window.is_always_on_top()?)?;
            crate::host::windows::remember(&window);
            if let Some(pin) =
                tauri::Manager::try_state::<tauri::menu::CheckMenuItem<tauri::Wry>>(&window)
            {
                pin.set_checked(window.is_always_on_top()?)?
            }
        }
        _ => (),
    }
    window.is_always_on_top()
}

/// The raw request body: images come in as bytes, not as a JSON number array.
fn body<'a>(request: &'a Request) -> Result<&'a [u8]> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes),
        _ => Err(ERR.into()),
    }
}
fn header<'a>(request: &'a Request, name: &str) -> Result<&'a str> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ERR.into())
}
/// Paste of an image: body = image bytes, header `x-at` = JSON position.
#[tauri::command]
pub fn create_image(db: Db, request: Request) -> Result<V> {
    let at = serde_json::from_str(header(&request, "x-at")?).map_err(|_| ERR)?;
    let bytes = body(&request)?.to_vec();
    db.lock().map_err(|_| ERR)?.create_image(at, bytes)
}
/// An image dropped into a memo's editor: body = image bytes, header `x-id` = memo id.
#[tauri::command]
pub fn save_image(db: Db, request: Request) -> Result<String> {
    let id = header(&request, "x-id")?;
    db.lock().map_err(|_| ERR)?.save_image(id, body(&request)?)
}
/// The image file's bytes as a binary response (the page turns them into a blob: URL).
#[tauri::command]
pub fn image(db: Db, id: String, url: String, day: Option<String>) -> Result<Response> {
    image_bytes(db, id, url, day).map(Response::new)
}
fn image_bytes(db: Db, id: String, url: String, day: Option<String>) -> Result<Vec<u8>> {
    let s = db.lock().map_err(|_| ERR)?;
    if let Some(d) = day.filter(|d| d != &s.day && crate::core::layout::valid_day(d)) {
        let b = crate::host::store::read(s.dir(&d).join("board.json"))?;
        let m = b["memos"]
            .as_array()
            .ok_or(ERR)?
            .iter()
            .find(|m| m["id"] == id)
            .ok_or(ERR)?;
        return s.image_of(m, &id, &url);
    }
    s.image(&id, &url)
}

#[tauri::command]
pub fn save_view(db: Db, day: String, view: V) -> Result<()> {
    if !view["x"].is_number()
        || !view["y"].is_number()
        || !view["zoom"]
            .as_f64()
            .is_some_and(|z| (0.25..=2.).contains(&z))
    {
        return Err(ERR.into());
    }
    db.lock().map_err(|_| ERR)?.set_view(&day, view)
}
/// 오늘 판의 그룹 목록(이름·색)을 바꾼다. 메모가 어느 그룹인지는 메모의 group 값이다.
#[tauri::command]
pub fn save_groups(db: Db, groups: V) -> Result<()> {
    if !crate::core::layout::valid_groups(&groups) {
        return Err(ERR.into());
    }
    let mut s = db.lock().map_err(|_| ERR)?;
    s.board["groups"] = groups;
    s.commit()
}
#[tauri::command]
pub fn start_file_drag(db: Db, id: String) -> Result<std::path::PathBuf> {
    db.lock().map_err(|_| ERR)?.file_path(&id)
}
/// 링크 메모와 메모 안 링크를 기본 브라우저(메일은 메일 앱)로 연다.
#[tauri::command]
pub fn open_url(url: String) -> Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let lower = url.to_ascii_lowercase();
    if !["http://", "https://", "mailto:"].iter().any(|p| lower.starts_with(p))
        || url.chars().any(|c| c.is_control() || c == ' ')
    {
        return Err("열 수 없는 주소예요".into());
    }
    let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let open: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let ok = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    } as isize;
    if ok <= 32 {
        return Err("열 수 없는 주소예요".into());
    }
    Ok(())
}
#[tauri::command]
pub fn open_file(db: Db, id: String) -> Result<()> {
    db.lock().map_err(|_| ERR)?.open_file(&id)
}

#[tauri::command]
pub async fn bodies(db: Db<'_>, day: String, ids: Vec<String>) -> Result<Vec<V>> {
    let s = db.lock().map_err(|_| ERR)?;
    let lookup: std::collections::HashSet<_> = ids.iter().map(String::as_str).collect();
    let old;
    let items = if day == s.day {
        s.items()
    } else {
        if !crate::core::layout::valid_day(&day) {
            return Err(ERR.into());
        }
        old = crate::host::store::read(s.dir(&day).join("board.json"))?;
        old["memos"].as_array().ok_or(ERR)?
    };
    items
        .iter()
        .filter(|m| lookup.contains(m["id"].as_str().unwrap_or("")))
        .map(|m| Ok(s.shown(m)))
        .collect()
}

#[tauri::command]
pub async fn calendar(db: Db<'_>) -> Result<V> {
    Ok(db.lock().map_err(|_| ERR)?.calendar())
}
#[tauri::command]
pub async fn calendar_day(db: Db<'_>, day: String) -> Result<Option<V>> {
    Ok(db.lock().map_err(|_| ERR)?.calendar_day(&day, true))
}
#[tauri::command]
pub async fn search_all(app: tauri::AppHandle, query: String) -> Result<Vec<V>> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let db = app.state::<Mutex<Store>>();
        crate::host::index::found(&db, |s| crate::host::index::search(s, &query))
    })
    .await
    .map_err(|_| ERR.to_string())?
}
#[tauri::command]
pub async fn archive_action(
    db: Db<'_>,
    app: tauri::AppHandle,
    op: String,
    day: String,
    id: Option<String>,
) -> Result<()> {
    use tauri::Manager;
    let notes = {
        // 색인을 만들거나 백업하느라 파일을 읽는 동안에는 폴더를 통째로 바꿀 수 없다.
        let _still = (op == "restore").then(crate::host::index::still);
        if op == "restore" {
            // 판을 잡기 전에 마쳐, 기다리는 동안에도 저장이 된다.
            let root = db.lock().map_err(|_| ERR)?.root.clone();
            crate::host::backup::clear(&root)?;
        }
        let mut s = db.lock().map_err(|_| ERR)?;
        match op.as_str() {
            "undo" => return s.undo_roll(),
            "bring" => return s.bring(&day, Some(&id.ok_or(ERR)?)),
            "restore" => {
                s.restore_zip(&day)?;
                crate::host::settings::sync_preferences(&app, &s);
            }
            _ => return Err(ERR.into()),
        }
        s.items()
            .iter()
            .filter(|m| m["torn"].is_object())
            .cloned()
            .collect::<Vec<_>>()
    };
    app.clone()
        .run_on_main_thread(move || {
            for (label, w) in app.webview_windows() {
                if label.starts_with("tearout-") {
                    let _ = w.destroy();
                }
            }
            for m in notes {
                let _ = crate::host::windows::note(&app, &m);
            }
        })
        .map_err(|_| ERR.into())
}
