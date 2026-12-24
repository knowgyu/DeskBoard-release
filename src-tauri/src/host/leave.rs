//! 앱을 끄기 전에 화면이 쓰던 글을 저장할 틈을 준다(트레이 종료, 업데이트).
//! 편집기는 0.7초 쉬었을 때 저장하므로, 바로 끄면 마지막에 친 글이 빠진다.
use std::{
    collections::HashSet,
    sync::{Condvar, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

static WAITING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static DONE: Condvar = Condvar::new();

/// 모든 창이 저장을 마칠 때까지, 늦어도 3초 기다린다. 창을 돌리는 스레드에서 부르지 않는다.
pub fn settle(app: &AppHandle) {
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    *w = Some(app.webview_windows().into_keys().filter(|l| l == "board" || l.starts_with("tearout-")).collect());
    let _ = app.emit("leaving", ());
    let _ = DONE.wait_timeout_while(w, Duration::from_secs(3), |w| w.as_ref().is_some_and(|w| !w.is_empty()));
}
#[tauri::command]
pub fn left(window: WebviewWindow) {
    if let Some(w) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        w.remove(window.label());
    }
    DONE.notify_all();
}
