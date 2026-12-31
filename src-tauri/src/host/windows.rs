use std::cell::RefCell;
use tauri::{
    window::{Effect, EffectsBuilder},
    AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;

use serde_json::Value;
thread_local! {static ENV:RefCell<Option<ICoreWebView2Environment>>=const{RefCell::new(None)};}
/// 처음 X를 눌렀을 때 한 번만, 앱이 꺼진 게 아니라 트레이에 있다고 알린다.
fn first_close(app: &AppHandle) {
    let Some(db) = app.try_state::<std::sync::Mutex<Store>>() else { return };
    let Ok(s) = db.lock() else { return };
    let mark = s.root.join(".deskboard/close-hint");
    if mark.exists() || super::store::atomic(&mark, b"1").is_err() {
        return;
    }
    if app.state::<super::probe::Probe>().0.is_none() {
        let _ = super::alarm::notice("DeskBoard는 트레이에서 계속 실행 중이에요. 작업 표시줄 오른쪽 아이콘을 누르면 보드가 다시 열려요.");
    }
}
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("board") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    gather(app, false);
}
/// 꺼낸 메모 창 가운데 어느 화면에도 제목 줄이 보이지 않는 것(모니터를 뺐을 때 등)을
/// 주 모니터 오른쪽 위로 계단처럼 데려온다. all이면 모든 꺼낸 메모를 데려온다.
/// 옮긴 창 수를 돌려준다.
pub fn gather(app: &AppHandle, all: bool) -> usize {
    let locked: Vec<_> = app.state::<Mutex<Store>>().lock().map(|s|
        s.items().iter().filter(|m| m["editLock"] == true)
            .filter_map(|m| m["id"].as_str().map(|id| format!("tearout-{id}"))).collect()
    ).unwrap_or_default();
    let wins: Vec<_> = app
        .webview_windows()
        .into_iter()
        .filter(|(l, _)| l.starts_with("tearout-") && !locked.contains(l))
        .map(|(_, w)| w)
        .collect();
    let Some(first) = wins.first() else { return 0 };
    let monitors = first.available_monitors().unwrap_or_default();
    let Some(main) = first.primary_monitor().ok().flatten().or_else(|| monitors.first().cloned()) else {
        return 0;
    };
    let seen = |w: &WebviewWindow| {
        let (Ok(p), Ok(s)) = (w.outer_position(), w.outer_size()) else { return false };
        // 제목 줄(위쪽 32px)의 가운데 부분이 어느 작업 영역 안에 있으면 보이는 것으로 본다.
        let (cx, cy) = (p.x + s.width as i32 / 2, p.y + 16);
        monitors.iter().any(|m| {
            let a = m.work_area();
            cx >= a.position.x
                && cx < a.position.x + a.size.width as i32
                && cy >= a.position.y
                && cy < a.position.y + a.size.height as i32
        })
    };
    let a = main.work_area();
    let step = (32.0 * main.scale_factor()) as i32;
    let mut n = 0;
    for w in &wins {
        if !all && seen(w) {
            continue;
        }
        let size = w.outer_size().unwrap_or_default();
        let x = a.position.x + a.size.width as i32 - size.width as i32 - step - n as i32 * step;
        let y = a.position.y + step + n as i32 * step;
        let _ = w.set_position(tauri::PhysicalPosition::new(x.max(a.position.x), y));
        let _ = w.show();
        n += 1;
    }
    n
}
pub fn note(app: &AppHandle, m: &Value) -> tauri::Result<WebviewWindow> {
    let id = m["id"].as_str().unwrap();
    let t = &m["torn"];
    let win = WebviewWindowBuilder::new(
        app,
        format!("tearout-{id}"),
        WebviewUrl::App(format!("note.html#{id}").into()),
    )
    .with_environment(ENV.with(|e| e.borrow().clone().unwrap()))
    .data_directory(app.state::<std::path::PathBuf>().inner().clone())
    .title("DeskBoard")
    .decorations(false)
    .transparent(false)
    .always_on_top(true)
    .focused(false)
    .visible(false)
    .shadow(true)
    .skip_taskbar(true)
    .resizable(m["editLock"] != true)
    .min_inner_size(160., 32.)
    .max_inner_size(1600., 4000.)
    .inner_size(
        m["w"].as_f64().unwrap_or(240.),
        if t["collapsed"] == true {
            32.
        } else {
            m["h"].as_f64().unwrap_or(172.)
        },
    )
    .build()?;
    restore_position(&win, t);
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(h: isize, attr: u32, value: *const i32, size: u32) -> i32;
    }
    unsafe {
        DwmSetWindowAttribute(win.hwnd()?.0 as isize, 33, &2, 4);
    }
    if !t.is_null() {
        win.show()?;
    }
    Ok(win)
}
pub fn init(
    app: &AppHandle,
    root: std::path::PathBuf,
    notes: Vec<Value>,
    probe: bool,
) -> tauri::Result<()> {
    let profile = if probe {
        root.join(".deskboard/wv")
    } else {
        app.path().app_local_data_dir()?.join("wv")
    };
    app.manage(profile.clone());
    let test = if probe {
        std::env::var("DESK_TEST_EFFECT").unwrap_or_default()
    } else {
        String::new()
    };
    let place_first = probe && std::env::var_os("DESK_TEST_MONITOR").is_some();
    // 사람이 PC를 쓰는 동안 시험할 때: 쓰던 창의 포커스를 가져오지 않는다.
    let quiet = probe && std::env::var_os("DESK_TEST_QUIET").is_some();
    let board = WebviewWindowBuilder::new(app, "board", WebviewUrl::App("index.html".into()))
        .visible(!place_first)
        .focused(!quiet)
        .initialization_script(if test == "blur-off" {
            "addEventListener('DOMContentLoaded',()=>document.documentElement.dataset.noBlur='1')"
        } else {
            ""
        })
        .data_directory(profile)
        // Q46: 모든 창이 같은 출처라 화면 프로세스 하나를 함께 쓴다(4개 → 1개, 약 −40MB).
        // 앞의 --disable-features는 Tauri 기본값이며, 이 인자를 주면 기본값을 대신하므로 같이 둔다.
        .additional_browser_args(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --process-per-site",
        )
        .title("DeskBoard")
        .decorations(false)
        .transparent(true)
        .inner_size(1140., 760.)
        .min_inner_size(480., 320.)
        .build()?;
    board.with_webview(|v| {
        ENV.with(|cell| {
            cell.replace(Some(v.environment()));
        })
    })?;
    super::titlebar::install(&board)?;

    if test != "mica-off" {
        let _ = board.set_effects(EffectsBuilder::new().effect(Effect::Mica).build());
    }
    let file = root.join(".deskboard/window.json");
    if let Ok(saved) = super::store::read(&file) {
        // 배율이 다른 모니터가 섞여 있어도 같은 크기로 보이게: 먼저 저장된 모니터로 옮긴 뒤
        // 논리 크기(배율을 뺀 크기)로 맞추고, 바뀐 크기로 다시 화면 안에 넣는다.
        restore_position(&board, &saved);
        if let (Some(w), Some(h)) = (saved["lw"].as_f64(), saved["lh"].as_f64()) {
            board.set_size(tauri::LogicalSize::new(w, h))?;
        } else if let (Some(w), Some(h)) = (saved["w"].as_u64(), saved["h"].as_u64()) {
            board.set_size(tauri::PhysicalSize::new(w as u32, h as u32))?;
        }
        restore_position(&board, &saved);
        board.set_always_on_top(saved["pin"] == true)?;
        if saved["max"] == true {
            board.maximize()?;
        }
    }
    if place_first && quiet {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        unsafe { ShowWindow(board.hwnd()?.0 as _, SW_SHOWNOACTIVATE) };
    } else if place_first {
        board.show()?;
    }
    let b = board.clone();
    board.on_window_event(move |ev| {
        if matches!(
            ev,
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
        ) {
            remember(&b);
        }
        if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
            api.prevent_close();
            super::dock::release_all();
            let _ = b.hide();
            first_close(b.app_handle());
        }
    });
    for m in &notes {
        note(app, m)?;
    }
    Ok(())
}

use super::store::{Result, Store, ERR};
use serde_json::json;
use std::sync::Mutex;
use tauri::{Emitter, PhysicalPosition as Pos, WebviewWindow as Win};
pub(super) fn restore_position(w: &Win, v: &Value) {
    let monitors = w.available_monitors().unwrap_or_default();
    let wanted = v["monitor"].as_str().unwrap_or("");
    if let Some(m) = monitors
        .iter()
        .find(|m| m.name().map(String::as_str) == Some(wanted))
        .cloned()
        .or_else(|| w.primary_monitor().ok().flatten())
    {
        let area = m.work_area();
        let size = w.outer_size().unwrap_or_default();
        let x = m
            .position()
            .x
            .saturating_add(v["x"].as_i64().unwrap_or(0) as i32);
        let y = m
            .position()
            .y
            .saturating_add(v["y"].as_i64().unwrap_or(0) as i32);
        let _ = w.set_position(Pos::new(
            x.clamp(
                area.position.x,
                area.position.x + area.size.width.saturating_sub(size.width) as i32,
            ),
            y.clamp(
                area.position.y,
                area.position.y + area.size.height.saturating_sub(size.height) as i32,
            ),
        ));
    }
}
fn geometry(w: &Win) -> Option<Value> {
    let pos = w.outer_position().ok()?;
    let m = w.current_monitor().ok()??;
    let size = w.inner_size().ok()?;
    let logical = size.to_logical::<f64>(w.scale_factor().ok()?);
    Some(
        json!({"monitor":m.name(),"x":pos.x-m.position().x,"y":pos.y-m.position().y,"w":size.width,"h":size.height,"lw":logical.width.round(),"lh":logical.height.round(),"scale":m.scale_factor(),"pin":w.is_always_on_top().unwrap_or(false)}),
    )
}
// Tauri's is_maximized() lags behind the first Resized event of a maximize, which saved the
// maximized size as the normal size. Ask Win32 directly; it already knows during WM_SIZE.
pub fn remember(w: &Win) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};
    let Ok(h) = w.hwnd() else { return };
    let h = h.0 as windows_sys::Win32::Foundation::HWND;
    if unsafe { IsIconic(h) } != 0 {
        return;
    }
    let Some(db) = w.try_state::<Mutex<Store>>() else { return };
    let Ok(s) = db.try_lock() else { return };
    let file = s.root.join(".deskboard/window.json");
    let v = if unsafe { IsZoomed(h) } != 0 {
        // Keep the normal geometry; only note that it is maximized and on which monitor.
        let mut v = super::store::read(&file).unwrap_or_else(|_| json!({}));
        let Some(now) = geometry(w) else { return };
        v["max"] = json!(true);
        v["monitor"] = now["monitor"].clone();
        v["pin"] = now["pin"].clone();
        v
    } else {
        let Some(mut v) = geometry(w) else { return };
        v["max"] = json!(false);
        v
    };
    let _ = super::store::write(&file, &v);
}
#[tauri::command]
pub async fn tear(
    window: Win,
    id: String,
    op: String,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
) -> Result<()> {
    let app = window.app_handle().clone();
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .clone()
        .run_on_main_thread(move || {
            let _ = tx.send(move_note(&app, &window, &id, &op, [x, y, dx, dy]));
        })
        .map_err(|_| ERR)?;
    rx.recv().map_err(|_| ERR)?
}
fn move_note(
    app: &AppHandle,
    source: &Win,
    id: &str,
    op: &str,
    [x, y, dx, dy]: [f64; 4],
) -> Result<()> {
    let db = app.state::<Mutex<Store>>();
    let board = app.get_webview_window("board").ok_or(ERR)?;
    if !matches!(op, "hide" | "cancel") {
        super::store::editable(db.lock().map_err(|_| ERR)?.item(id)?)?;
    }
    let label = format!("tearout-{id}");
    let win = if let Some(w) = app.get_webview_window(&label) {
        w
    } else {
        if !matches!(op, "preview" | "out") {
            return Ok(());
        }
        let m = db.lock().map_err(|_| ERR)?.item(id)?.clone();
        let w = note(app, &m).map_err(|_| ERR)?;
        w.set_ignore_cursor_events(true).map_err(|_| ERR)?;
        w
    };
    let s = source.scale_factor().map_err(|_| ERR)?;
    let p = source.inner_position().map_err(|_| ERR)?;
    let px = p.x + (x * s) as i32;
    let py = p.y + (y * s) as i32;
    if matches!(op, "move" | "preview" | "out") {
        win.set_position(Pos::new(px - (dx * s) as i32, py - (dy * s) as i32))
            .map_err(|_| ERR)?;
        if op != "out" {
            if op == "preview" && !win.is_visible().unwrap_or(false) {
                let _ = win.show();
            }
            return Ok(());
        }
    }
    if op == "cancel" {
        return win.destroy().map_err(|_| ERR.into());
    }
    if op == "hide" {
        return win.hide().map_err(|_| ERR.into());
    }
    let b = board.inner_position().map_err(|_| ERR)?;
    let size = board.inner_size().map_err(|_| ERR)?;
    let dock = op == "dock"
        || op == "release"
            && board.is_visible().unwrap_or(false)
            && !board.is_minimized().unwrap_or(true)
            && (0..size.width as i32).contains(&(px - b.x))
            && (48..size.height as i32).contains(&(py - b.y));
    let mut m = db.lock().map_err(|_| ERR)?.item(id)?.clone();
    let fold = (m["torn"]["collapsed"] == true) ^ (op == "fold");
    let was = win.inner_size().map_err(|_| ERR)?;
    if dock {
        m["torn"] = Value::Null;
        m["pinned"] = json!(false);
        if op != "dock" {
            let scale = board.scale_factor().map_err(|_| ERR)?;
            let view = db.lock().map_err(|_| ERR)?.board["view"].clone();
            let zoom = view["zoom"].as_f64().unwrap_or(1.);
            m["x"] =
                json!(((px - b.x) as f64 / scale - view["x"].as_f64().unwrap_or(0.)) / zoom - dx);
            m["y"] =
                json!(((py - b.y) as f64 / scale - view["y"].as_f64().unwrap_or(0.)) / zoom - dy)
        }
    } else {
        win.set_ignore_cursor_events(false).map_err(|_| ERR)?;
        if op == "out" {
            let _ = win.show();
        }
        if op == "fold" {
            win.set_size(tauri::LogicalSize::new(
                m["w"].as_f64().unwrap_or(240.),
                if fold {
                    32.
                } else {
                    m["h"].as_f64().unwrap_or(172.)
                },
            ))
            .map_err(|_| ERR)?;
        }
        m["torn"] = geometry(&win).ok_or(ERR)?;
        m["torn"]["collapsed"] = json!(fold);
        m["pinned"] = json!(true);
    }
    let full = {
        let mut store = db.lock().map_err(|_| ERR)?;
        let index = store
            .items()
            .iter()
            .position(|v| v["id"] == id)
            .ok_or(ERR)?;
        let current = &mut store.board["memos"][index];
        super::store::editable(current)?;
        let before = current.clone();
        for field in ["x", "y", "torn", "pinned"] {
            current[field] = m[field].clone();
        }
        m = current.clone();
        if let Err(e) = store.commit() {
            // 저장하지 못했으면 메모도 창도 하기 전으로 되돌린다. 그냥 두면 창은 떠 있는데 메모는 판에 있는 것이 된다.
            let fresh = before["torn"].is_null();
            store.board["memos"][index] = before;
            drop(store);
            if fresh {
                let _ = win.destroy();
            } else if op == "fold" {
                let _ = win.set_size(was);
            }
            return Err(e);
        }
        store.memo(&m)?
    };
    let _ = app.emit("memo_changed", &full);
    if dock {
        let _ = win.destroy();
    }
    Ok(())
}
