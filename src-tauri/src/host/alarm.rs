use super::store::{read, write, Result, Store, ERR};
use crate::core::{
    layout::{valid_day, valid_id},
    day::plan_until,
    schedule::{missed, next, rings},
};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use serde_json::{json, Value as V};
use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, Manager};
static IDLE: AtomicBool = AtomicBool::new(false);
/// 시계를 마지막으로 본 때. 0이면 앱을 막 켰다.
static SEEN: AtomicI64 = AtomicI64::new(0);
pub(super) fn idle(app: &AppHandle, on: bool) {
    if IDLE.swap(on, Ordering::Relaxed) != on {
        let _ = app.emit("idle", on);
    }
}
#[tauri::command]
pub fn is_idle() -> bool {
    IDLE.load(Ordering::Relaxed)
}
#[tauri::command]
pub fn awake(app: AppHandle) {
    idle(&app, false)
}
pub fn check_idle(app: &AppHandle, s: &Store) {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount, UI::Input::KeyboardAndMouse::*,
    };
    let min = read(s.root.join("settings.json")).unwrap_or_default()["idle"]
        .as_u64()
        .unwrap_or(5);
    let mut last = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut last) != 0 {
            idle(
                app,
                min > 0 && u64::from(GetTickCount().wrapping_sub(last.dwTime)) >= min * 60000,
            )
        }
    }
    let _ = app.emit("clock", Local::now().timestamp());
}
pub(super) fn slots(s: &Store, d: &str) -> Result<V> {
    if !valid_day(d) {
        return Err(ERR.into());
    }
    let path = s.dir(d).join("timetable.json");
    if path.exists() {
        read(path)
    } else {
        Ok(json!({"v":1,"day":d,"blocks":[]}))
    }
}
pub(super) fn stamp(day: &str, start: &str) -> Option<i64> {
    let t = NaiveDateTime::parse_from_str(&format!("{day} {start}"), "%Y-%m-%d %H:%M").ok()?;
    Some(Local.from_local_datetime(&t).earliest()?.timestamp())
}
#[tauri::command]
pub fn timetable(db: crate::commands::Db, day: String, blocks: Option<Vec<V>>) -> Result<V> {
    let s = db.lock().map_err(|_| ERR)?;
    let mut v = slots(&s, &day)?;
    if let Some(blocks) = blocks {
        if day < s.day || day > plan_until(&s.day).ok_or(ERR)? {
            return Err(ERR.into());
        }
        for b in &blocks {
            let start = b["start"].as_str().ok_or(ERR)?;
            let end = b["end"].as_str().ok_or(ERR)?;
            if stamp(&day, start).is_none()
                || end <= start
                || (end != "24:00" && stamp(&day, end).is_none())
                || !b["id"].is_string()
            {
                return Err(ERR.into());
            }
        }
        v["blocks"] = json!(blocks);
        write(&s.dir(&day).join("timetable.json"), &v)?;
        super::clock::wake(false)
    }
    Ok(v["blocks"].clone())
}
pub(super) fn action(app: &AppHandle, event: &V, kind: &str) -> Result<()> {
    if kind != "later" {
        return Ok(());
    }
    let db = app.state::<Mutex<Store>>();
    let mut s = db.lock().map_err(|_| ERR)?;
    let at = Local::now() + chrono::Duration::minutes(10);
    let id = event["id"].as_str().ok_or(ERR)?;
    if let Some(d) = event["date"].as_str() {
        let mut v = slots(&s, d)?;
        let block = v["blocks"]
            .as_array_mut()
            .ok_or(ERR)?
            .iter_mut()
            .find(|b| b["id"] == id)
            .ok_or(ERR)?;
        block["snooze"] = json!(at.timestamp());
        block["fired"] = json!(false);
        block["missed"] = json!(false);
        write(&s.dir(d).join("timetable.json"), &v)?;
        let _ = app.emit("slots_changed", ());
    } else {
        s.patch(vec![
            json!({"id":id,"alarm":{"at":at.to_rfc3339(),"fired":false}}),
        ])?;
        let _ = app.emit("memo_changed", s.memo(s.item(id)?)?);
    }
    super::clock::wake(false);
    Ok(())
}
fn xml(title: &str, hidden: bool) -> String {
    let title = if hidden { "알림 1개" } else { title };
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{title}</text></binding></visual><actions><action content="완료" arguments="done" activationType="foreground"/><action content="10분 뒤 다시" arguments="later" activationType="foreground"/></actions></toast>"#
    )
}
/// 버튼 없는 안내 알림.
pub fn notice(text: &str) -> windows::core::Result<()> {
    use windows::{core::HSTRING, Data::Xml::Dom::XmlDocument, UI::Notifications::*};
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{text}</text></binding></visual></toast>"#
    )))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("com.knowgyu.deskboard"))?
        .Show(&ToastNotification::CreateToastNotification(&doc)?)
}
fn toast(app: AppHandle, event: V, title: &str) -> windows::core::Result<()> {
    use windows::{
        core::{IInspectable, Interface, HSTRING},
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        UI::Notifications::*,
    };
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml(title, IDLE.load(Ordering::Relaxed))))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, args| {
            if let Some(args) = args.as_ref() {
                let kind = args
                    .cast::<ToastActivatedEventArgs>()?
                    .Arguments()?
                    .to_string();
                let _ = action(&app, &event, &kind);
            }
            Ok(())
        },
    ))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("com.knowgyu.deskboard"))?
        .Show(&toast)
}
pub fn tick(app: &AppHandle, s: &mut Store, resume: bool, edge: i64) -> Result<i64> {
    let now = Local::now().timestamp();
    let seen = SEEN.swap(now, Ordering::Relaxed);
    let mut late = false;
    let mut notes = vec![];
    let mut schedules = vec![];
    let mut alerts = vec![];
    let mut dirty = false;
    for m in s.board["memos"].as_array_mut().ok_or(ERR)? {
        if m["alarm"]["fired"] != false {
            continue;
        }
        let Some(at) = m["alarm"]["at"]
            .as_str()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        if at > now {
            notes.push(at);
            continue;
        }
        m["alarm"]["fired"] = json!(true);
        dirty = true;
        if rings(at, now, resume) {
            alerts.push(json!({"id":m["id"],"memo":m["id"]}))
        } else {
            m["alarm"]["missed"] = json!(true);
            late = true;
        }
    }
    if dirty {
        s.commit()?;
        for m in s.items().iter().filter(|m| m["alarm"]["fired"] == true) {
            let _ = app.emit("memo_changed", s.memo(m)?);
        }
    }
    for day in [
        s.day.clone(),
        s.day
            .parse::<chrono::NaiveDate>()
            .map_err(|_| ERR)?
            .succ_opt()
            .ok_or(ERR)?
            .to_string(),
    ] {
        let mut v = slots(s, &day)?;
        let mut dirty = false;
        for b in v["blocks"].as_array_mut().ok_or(ERR)? {
            if b["alert"] != true || b["fired"] == true {
                continue;
            }
            let Some(at) = b["snooze"]
                .as_i64()
                .or_else(|| stamp(&day, b["start"].as_str()?).map(|t| t - 300))
            else {
                continue;
            };
            if at > now {
                schedules.push(at + 300);
                continue;
            }
            b["fired"] = json!(true);
            dirty = true;
            if rings(at, now, resume) {
                alerts.push(json!({"date":day,"id":b["id"],"memo":b["memo"],"title":b["title"]}))
            } else if day == s.day
                && b["end"].as_str().and_then(|t| stamp(&day, t)).is_some_and(|end| missed(at, end, seen, now))
            {
                b["missed"] = json!(true);
                late = true;
            }
        }
        if dirty {
            write(&s.dir(&day).join("timetable.json"), &v)?;
            let _ = app.emit("slots_changed", ());
        }
    }
    if late {
        let _ = app.emit("notices_changed", ());
    }
    for e in alerts {
        let id = e["memo"].as_str().filter(|id| valid_id(id)).unwrap_or("");
        let doc = s.item(id).and_then(|m| s.memo(m)).unwrap_or_default();
        let title = doc["md"]
            .as_str()
            .or_else(|| e["title"].as_str())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(120)
            .collect::<String>();
        let _ = app.emit("alarm", &e);
        if app.state::<super::probe::Probe>().0.is_none() {
            let _ = toast(app.clone(), e, &title);
        }
    }
    Ok(next(edge, &notes, &schedules))
}
#[test]
#[allow(non_snake_case)]
fn FR39_private_toast() {
    let hidden = xml("secret", true);
    assert!(!hidden.contains("secret"));
    assert!(hidden.contains("알림 1개"));
    let body = xml("<&", false);
    assert!(body.contains("&lt;&amp;") && body.contains("done") && body.contains("later"))
}
