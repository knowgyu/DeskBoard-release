use super::store::{read, write, Result, Store, ERR};
use crate::core::{
    layout::{valid_day, valid_id},
    day::plan_until,
    schedule::{missed, next, rings},
};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use serde_json::{json, Value as V};
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    LazyLock, Mutex,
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
/// 울렸지만 파일이 막혀 아직 적지 못한 것. 다음에 적고, 그때 다시 울리지 않는다.
#[derive(Default)]
struct Unsaved {
    /// 판(board.json)에 적을 것이 남았다. 무엇인지는 메모리의 판이 안다.
    board: bool,
    /// 시간표에 적지 못한 일정: 날, id, 울린 시각.
    slots: HashSet<(String, String, i64)>,
    /// 시간표를 읽지 못했다.
    unread: bool,
}
/// 지금 할 일. 파일이 막혀도 울릴 것은 여기에 들어 있다.
#[derive(Default)]
struct Due {
    alerts: Vec<V>,
    /// 울렸거나 놓친 메모가 있다.
    memos: bool,
    /// 시간표 파일을 바꿨다.
    slots: bool,
    late: bool,
    /// 시간표를 읽거나 쓰지 못했다. 놓친 일정을 다음에 다시 찾도록 시계를 본 때를 옮기지 않는다.
    blocked: bool,
    next: i64,
}
static UNSAVED: LazyLock<Mutex<Unsaved>> = LazyLock::new(Default::default);
fn due(s: &mut Store, left: &mut Unsaved, now: i64, seen: i64, resume: bool, edge: i64) -> Result<Due> {
    let mut d = Due::default();
    let mut notes = vec![];
    let mut schedules = vec![];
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
        d.memos = true;
        if rings(at, now, resume) {
            d.alerts.push(json!({"id":m["id"],"memo":m["id"]}))
        } else {
            m["alarm"]["missed"] = json!(true);
            d.late = true;
        }
    }
    if d.memos || left.board {
        left.board = s.commit().is_err();
    }
    let was_unread = std::mem::take(&mut left.unread);
    for day in [
        s.day.clone(),
        s.day
            .parse::<chrono::NaiveDate>()
            .map_err(|_| ERR)?
            .succ_opt()
            .ok_or(ERR)?
            .to_string(),
    ] {
        let Ok(mut v) = slots(s, &day) else {
            left.unread = true;
            d.blocked = true;
            continue;
        };
        let (mut dirty, mut late, mut rung) = (false, false, vec![]);
        for b in v["blocks"].as_array_mut().into_iter().flatten() {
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
            let key = (day.clone(), b["id"].as_str().unwrap_or("").to_string(), at);
            if left.slots.contains(&key) {
                continue;
            }
            if rings(at, now, resume) {
                d.alerts.push(json!({"date":day,"id":b["id"],"memo":b["memo"],"title":b["title"]}));
                rung.push(key);
            } else if day == s.day
                && b["end"].as_str().and_then(|t| stamp(&day, t)).is_some_and(|end| missed(at, end, seen, now))
            {
                b["missed"] = json!(true);
                late = true;
            }
        }
        if !dirty {
            continue;
        }
        if write(&s.dir(&day).join("timetable.json"), &v).is_ok() {
            left.slots.retain(|k| k.0 != day);
            d.slots = true;
            d.late |= late;
        } else {
            left.slots.extend(rung);
            d.blocked = true;
        }
    }
    d.next = next(edge, &notes, &schedules);
    // 잠깐 막힌 것이면 울릴 때(5초 안)를 놓치지 않게 한 번 바로 다시 본다. 그 뒤로는 30초마다 도는 시계에 맡긴다.
    if left.unread && !was_unread {
        d.next = d.next.min(now + 2);
    }
    Ok(d)
}
pub fn tick(app: &AppHandle, s: &mut Store, resume: bool, edge: i64) -> Result<i64> {
    let now = Local::now().timestamp();
    let mut left = UNSAVED.lock().map_err(|_| ERR)?;
    let d = due(s, &mut left, now, SEEN.load(Ordering::Relaxed), resume, edge)?;
    drop(left);
    if !d.blocked {
        SEEN.store(now, Ordering::Relaxed);
    }
    if d.memos {
        for m in s.items().iter().filter(|m| m["alarm"]["fired"] == true) {
            if let Ok(full) = s.memo(m) {
                let _ = app.emit("memo_changed", full);
            }
        }
    }
    if d.slots {
        let _ = app.emit("slots_changed", ());
    }
    if d.late {
        let _ = app.emit("notices_changed", ());
    }
    for e in d.alerts {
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
    Ok(d.next)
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
#[test]
#[allow(non_snake_case)]
fn FR37_FR38_blocked_files_still_ring_once() {
    let hold = |f: &std::path::Path, on: bool| {
        let mut p = std::fs::metadata(f).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(on);
        std::fs::set_permissions(f, p).unwrap();
    };
    for blocked in ["none", "board.json", "timetable.json", "unreadable"] {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let id = s.create(json!({"x":0,"y":0}), "text", json!("회의 준비")).unwrap()["id"].clone();
        let (now, day) = (Local::now().timestamp(), s.day.clone());
        s.board["memos"][0]["alarm"] = json!({"at":DateTime::from_timestamp(now, 0).unwrap().to_rfc3339(),"fired":false});
        s.commit().unwrap();
        let table = s.dir(&day).join("timetable.json");
        let plan = json!({"v":1,"day":day,"blocks":[{"id":"s1","title":"회의","start":"00:00","end":"23:59","alert":true,"fired":false,"snooze":now}]});
        write(&table, &plan).unwrap();
        let file = s.dir(&day).join(blocked);
        match blocked {
            "none" => {}
            "unreadable" => std::fs::write(&table, "{").unwrap(),
            _ => hold(&file, true),
        }
        let mut left = Unsaved::default();
        let ids = |d: &Due| d.alerts.iter().map(|a| a["id"].clone()).collect::<Vec<_>>();
        let first = due(&mut s, &mut left, now, now - 60, false, now + 9999).unwrap();
        if blocked == "unreadable" {
            assert_eq!(ids(&first), vec![id.clone()], "읽지 못한 시간표가 메모 알림을 막지 않는다");
            assert!(first.blocked && first.next == now + 2, "울릴 때를 놓치기 전에 다시 본다");
            assert_eq!(due(&mut s, &mut left, now + 1, now - 60, false, now + 9999).unwrap().next, now + 9999, "계속 못 읽으면 서두르지 않는다");
            write(&table, &plan).unwrap();
            assert_eq!(ids(&due(&mut s, &mut left, now + 2, now - 60, false, now + 9999).unwrap()), ["s1"]);
        } else {
            assert_eq!(ids(&first), [id.clone(), json!("s1")], "{blocked}");
            assert_eq!(first.blocked, blocked == "timetable.json");
            assert!(ids(&due(&mut s, &mut left, now + 1, now - 60, false, now + 9999).unwrap()).is_empty(), "{blocked}: 두 번 울리지 않는다");
        }
        if file.exists() {
            hold(&file, false);
        }
        let after = due(&mut s, &mut left, now + 30, now - 60, false, now + 9999).unwrap();
        assert!(after.alerts.is_empty() && !after.late && !after.blocked, "{blocked}: 늦게 적어도 놓친 것이 아니다");
        let saved = read(s.dir(&day).join("board.json")).unwrap();
        let slot = read(table.clone()).unwrap()["blocks"][0].clone();
        assert!(saved["memos"][0]["alarm"]["fired"] == true && saved["memos"][0]["alarm"]["missed"] != true, "{blocked}");
        assert!(slot["fired"] == true && slot["missed"] != true, "{blocked}");
        // 막힌 사이 때가 지난 일정은 풀린 뒤 놓친 것으로 남는다.
        let late = json!({"v":1,"day":day,"blocks":[{"id":"s2","title":"회의","start":"00:00","end":"23:59","alert":true,"fired":false,"snooze":now + 40}]});
        write(&table, &late).unwrap();
        hold(&table, true);
        let d = due(&mut s, &mut left, now + 60, now + 30, false, now + 9999).unwrap();
        assert!(d.alerts.is_empty() && d.blocked && !d.late);
        hold(&table, false);
        assert!(due(&mut s, &mut left, now + 90, now + 30, false, now + 9999).unwrap().late, "{blocked}");
        assert_eq!(read(table).unwrap()["blocks"][0]["missed"], true);
        std::fs::remove_dir_all(root).unwrap();
    }
}
