//! 판 위쪽에 알려 줄 것: 놓친 알림(FR-39)과, 처음 며칠 동안 어제 메모가 간 곳(FR-22).
use super::{
    alarm::{action, slots, stamp},
    store::{read, write, Result, Store, ERR},
};
use serde_json::{json, Value as V};
use std::sync::Mutex;
use tauri::{AppHandle, State};

/// 어제 메모가 간 곳을 알려 주는 날 수.
const TELL_DAYS: u64 = 5;

fn name(s: &Store, m: &V) -> String {
    match m["kind"].as_str() {
        Some("image") if m["slide"].is_string() => "PowerPoint 슬라이드".into(),
        Some("image") => "이미지".into(),
        _ => s.title(m).unwrap_or_else(|| "메모".into()),
    }
}
fn list(s: &Store) -> Result<V> {
    let mut missed: Vec<V> = s
        .items()
        .iter()
        .filter(|m| m["alarm"]["missed"] == true)
        .map(|m| json!({"id":m["id"],"memo":m["id"],"day":null,"at":m["alarm"]["at"],"text":name(s, m)}))
        .collect();
    for b in slots(s, &s.day)?["blocks"].as_array().ok_or(ERR)? {
        if b["missed"] != true || b["fired"] != true {
            continue;
        }
        let at = b["start"].as_str().and_then(|t| stamp(&s.day, t)).and_then(|t| chrono::DateTime::from_timestamp(t, 0));
        missed.push(json!({"id":b["id"],"memo":b["memo"],"day":s.day,"at":at.map(|t| t.to_rfc3339()),"text":b["title"]}));
    }
    let st = read(s.root.join(".deskboard/state.json")).unwrap_or_default();
    let tell = st["day"] == s.day.as_str()
        && st["quiet"] != true
        && st["moved"].as_u64().is_some_and(|n| n > 0)
        && st["told"].as_u64().is_some_and(|n| n <= TELL_DAYS);
    let moved = if tell { json!({"day":st["previous"],"count":st["moved"]}) } else { V::Null };
    Ok(json!({"missed":missed,"moved":moved}))
}
/// 놓친 알림을 확인했다. `id`가 없으면 모두.
fn seen(s: &mut Store, id: Option<&str>) -> Result<()> {
    let hit = |v: &V| id.is_none_or(|i| v["id"] == i);
    for m in s.board["memos"].as_array_mut().ok_or(ERR)? {
        if m["alarm"]["missed"] == true && hit(m) {
            m["alarm"]["missed"] = json!(false);
        }
    }
    s.commit()?;
    let mut v = slots(s, &s.day)?;
    let mut dirty = false;
    for b in v["blocks"].as_array_mut().ok_or(ERR)? {
        if b["missed"] == true && hit(b) {
            b["missed"] = json!(false);
            dirty = true;
        }
    }
    if dirty {
        write(&s.dir(&s.day).join("timetable.json"), &v)?;
    }
    Ok(())
}
/// op: get | seen(id 없으면 모두) | later(10분 뒤 다시) | moved(어제 메모 안내 닫기)
#[tauri::command]
pub fn notices(app: AppHandle, db: State<'_, Mutex<Store>>, op: String, id: Option<String>, day: Option<String>) -> Result<V> {
    if op == "later" {
        // `action`이 스스로 잠그므로 먼저 부른다.
        let id = id.as_deref().ok_or(ERR)?;
        action(&app, &json!({"id":id,"date":day}), "later")?;
    }
    let mut s = db.lock().map_err(|_| ERR)?;
    match op.as_str() {
        "get" | "later" => {}
        "seen" => seen(&mut s, id.as_deref())?,
        "moved" => {
            let path = s.root.join(".deskboard/state.json");
            let mut st = read(&path)?;
            st["quiet"] = json!(true);
            write(&path, &st)?;
        }
        _ => return Err(ERR.into()),
    }
    list(&s)
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR22_FR39_moved_memos_and_missed_alarms() {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        write(&root.join(".deskboard/state.json"), &json!({"day":"2026-12-14"})).unwrap();
        let mut s = Store::open(root.clone()).unwrap();
        let at = || json!({"x":0,"y":0});
        for t in ["회의 메모", "내선 4521", ""] {
            s.create(at(), "text", json!(t)).unwrap();
        }
        let m = s.create(at(), "text", json!("금요일까지 회신")).unwrap();
        let id = m["id"].as_str().unwrap().to_owned();
        assert!(list(&s).unwrap()["moved"].is_null());
        s.patch(vec![json!({"id":id,"alarm":{"at":"2026-12-14T09:00:00+09:00","fired":false}})]).unwrap();
        // 꺼진 사이 지나간 알림을 시계가 표시한 모양.
        for m in s.board["memos"].as_array_mut().unwrap().iter_mut().filter(|m| m["id"] == id.as_str()) {
            m["alarm"] = json!({"at":"2026-12-14T09:00:00+09:00","fired":true,"missed":true});
        }
        s.commit().unwrap();
        s.roll("2026-12-15", i64::MAX).unwrap();
        // 빈 메모는 세지 않고, 놓친 알림이 있는 메모는 오늘 판에 남는다.
        let v = list(&s).unwrap();
        assert_eq!(v["moved"], json!({"day":"2026-12-14","count":2}));
        assert_eq!((v["missed"].as_array().unwrap().len(), v["missed"][0]["text"].as_str()), (1, Some("금요일까지 회신")));
        write(&s.dir("2026-12-15").join("timetable.json"), &json!({"v":1,"day":"2026-12-15","blocks":[
            {"id":"b1","start":"09:00","end":"10:00","title":"주간 회의","memo":null,"alert":true,"fired":true,"missed":true},
            {"id":"b2","start":"11:00","end":"12:00","title":"다시 잡은 일정","memo":null,"alert":true,"fired":false,"missed":true}]})).unwrap();
        assert_eq!(list(&s).unwrap()["missed"].as_array().unwrap().len(), 2);
        seen(&mut s, Some(&id)).unwrap();
        assert_eq!(list(&s).unwrap()["missed"][0]["text"], "주간 회의");
        seen(&mut s, None).unwrap();
        assert!(list(&s).unwrap()["missed"].as_array().unwrap().is_empty());
        // 다시 켜도 확인한 것은 다시 나오지 않고, 다음 날 지난 판으로 간다.
        let mut s = Store::open(root.clone()).unwrap();
        assert!(list(&s).unwrap()["missed"].as_array().unwrap().is_empty());
        s.roll("2026-12-16", i64::MAX).unwrap();
        assert_eq!(list(&s).unwrap()["moved"]["count"], 1);
        // 닷새까지만 알려 준다.
        for (i, d) in ["2026-12-17", "2026-12-18", "2026-12-19", "2026-12-20"].iter().enumerate() {
            s.create(at(), "text", json!("메모")).unwrap();
            s.roll(d, i64::MAX).unwrap();
            assert_eq!(list(&s).unwrap()["moved"].is_null(), i == 3, "{d}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
