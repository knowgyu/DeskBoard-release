//! FR-71·FR-72 아침 확인: 오래 남은 할 일과 지난주 돌아보기. AI 없이 로컬 기록만 쓴다.
use super::store::{read, write, Result, Store, ERR};
use crate::core::todos;
use serde_json::{json, Value as V};
use std::sync::Mutex;
use tauri::State;

/// 며칠째부터 물을지(판이 있었던 날 기준).
pub const STALE_DAYS: usize = 3;

fn shift(day: &str, n: i64) -> String {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap_or_default();
    (d + chrono::Duration::days(n)).to_string()
}

/// 지난주 돌아보기 내용. 아직 안 봤고 지난주 판이 있을 때만.
pub fn week(s: &Store, t: &V, dates: &[String], open: &[String]) -> V {
    let Some((from, to)) = todos::last_week(t, &s.day, dates) else { return V::Null };
    let (done, left) = todos::week_lists(t, &from, &to, open);
    let mut slots = vec![];
    for d in dates.iter().rev().filter(|d| **d >= from && **d <= to) {
        let Ok(v) = read(s.dir(d).join("timetable.json")) else { continue };
        let mut day: Vec<V> = v["blocks"].as_array().cloned().unwrap_or_default();
        day.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
        for b in day {
            if b["title"].as_str().is_some_and(|t| !t.trim().is_empty()) {
                slots.push(json!({"day":d,"start":b["start"],"end":b["end"],"title":b["title"],"memo":b["memo"]}));
            }
        }
    }
    json!({"from":from,"to":to,"done":done,"left":left,"slots":slots})
}

pub fn summary(s: &Store) -> V {
    let t = s.todos();
    let dates = s.dates();
    let open = s.open_todos();
    let ids: Vec<String> = open.iter().map(|o| o.0.clone()).collect();
    let closed = t["closed"].as_str() == Some(s.day.as_str());
    let stale: Vec<V> = if closed {
        vec![]
    } else {
        todos::stale(&t, &s.day, &dates, &ids, STALE_DAYS)
            .into_iter()
            .filter_map(|(id, days)| {
                let (_, memo, locked) = open.iter().find(|o| o.0 == id)?;
                Some(json!({"id":id,"memo":memo,"text":t["todos"][&id]["text"],"days":days,"editLock":locked}))
            })
            .collect()
    };
    json!({"today":s.day,"stale":stale,"week":week(s, &t, &dates, &ids)})
}

/// op: get | quiet(id: 할 일 블록) | close(오늘 아침 확인 닫기) | week(지난주 돌아보기를 봤음)
#[tauri::command]
pub fn morning(db: State<'_, Mutex<Store>>, op: String, id: Option<String>) -> Result<V> {
    let s = db.lock().map_err(|_| ERR)?;
    if op != "get" {
        let mut t = s.todos();
        match op.as_str() {
            "quiet" => {
                let id = id.ok_or(ERR)?;
                let e = t["todos"].get_mut(&id).ok_or(ERR)?;
                e["quiet"] = json!(shift(&s.day, 7));
            }
            "close" => {
                t["closed"] = json!(s.day);
                t["week"] = json!(todos::monday(&s.day));
            }
            "week" => t["week"] = json!(todos::monday(&s.day)),
            _ => return Err(ERR.into()),
        }
        write(&s.todos_path(), &t)?;
    }
    Ok(summary(&s))
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    fn store(name: &str) -> (std::path::PathBuf, Store) {
        let root = std::env::temp_dir().join(format!("deskboard-morning-{name}-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(root.join(".deskboard")).unwrap();
        write(&root.join(".deskboard/state.json"), &json!({"day":"2026-12-09"})).unwrap();
        (root.clone(), Store::open(root).unwrap())
    }
    fn todo(id: &str, text: &str, checked: bool) -> V {
        json!({"id":id,"type":"checkListItem","props":{"checked":checked},"content":text,"children":[]})
    }
    #[test]
    fn FR71_FR72_carry_over_and_week_across_rollover() {
        let (root, mut s) = store("carry");
        let m = s.create(json!({"x":0,"y":0}), "text", json!("할 일")).unwrap();
        let id = m["id"].as_str().unwrap().to_owned();
        let md = s.memo(s.item(&id).unwrap()).unwrap()["md"].as_str().unwrap().to_owned();
        let blocks = json!([todo("t1", "견적서 보내기", false), todo("t2", "단가표 확인", false)]);
        s.save(&id, blocks, "- [ ] 견적서 보내기\n- [ ] 단가표 확인\n", &md).unwrap();
        // 12/9(수) → 12/10 → 12/11 → (주말 꺼 둠) → 12/14(월)
        for next in ["2026-12-10", "2026-12-11"] {
            s.roll(next, i64::MAX).unwrap();
        }
        let md = s.memo(s.item(&id).unwrap()).unwrap()["md"].as_str().unwrap().to_owned();
        s.save(&id, json!([todo("t1", "견적서 보내기", false), todo("t2", "단가표 확인", true)]), "- [ ] 견적서 보내기\n- [x] 단가표 확인\n", &md).unwrap();
        assert!(summary(&s)["stale"].as_array().unwrap().is_empty(), "이틀째는 묻지 않는다");
        s.roll("2026-12-14", i64::MAX).unwrap();
        let v = summary(&s);
        assert_eq!(v["stale"][0]["id"], "t1");
        assert_eq!(v["stale"][0]["days"], 3, "판이 있던 9·10·11일만 센다");
        assert_eq!(v["week"]["from"], "2026-12-07");
        assert_eq!(v["week"]["done"][0]["text"], "단가표 확인");
        assert_eq!(v["week"]["left"][0]["text"], "견적서 보내기");
        // 다시 켜도 같은 결과(이월로 같은 블록이 다시 보여도 새로 세지 않는다).
        drop(s);
        let mut s = Store::open(root.clone()).unwrap();
        assert_eq!(summary(&s)["stale"][0]["days"], 3);
        let mut t = s.todos();
        t["todos"]["t1"]["quiet"] = json!(shift(&s.day, 7));
        write(&s.todos_path(), &t).unwrap();
        assert!(summary(&s)["stale"].as_array().unwrap().is_empty());
        t["week"] = json!("2026-12-14");
        write(&s.todos_path(), &t).unwrap();
        assert!(summary(&s)["week"].is_null(), "그 주에 한 번만");
        // 줄을 지우면 기록에서도 빠진다.
        let md = s.memo(s.item(&id).unwrap()).unwrap()["md"].as_str().unwrap().to_owned();
        s.save(&id, json!([todo("t2", "단가표 확인", true)]), "- [x] 단가표 확인\n", &md).unwrap();
        assert!(s.todos()["todos"]["t1"].is_null());
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn FR71_first_scan_counts_from_memo_home() {
        let (root, mut s) = store("home");
        let m = s.create(json!({"x":0,"y":0}), "text", json!("할 일")).unwrap();
        let id = m["id"].as_str().unwrap().to_owned();
        let md = s.memo(s.item(&id).unwrap()).unwrap()["md"].as_str().unwrap().to_owned();
        s.save(&id, json!([todo("old", "오래된 일", false)]), "- [ ] 오래된 일\n", &md).unwrap();
        for next in ["2026-12-10", "2026-12-11", "2026-12-12"] {
            s.roll(next, i64::MAX).unwrap();
        }
        // M22 이전 데이터: 기록 파일이 없으면 메모를 처음 쓴 날(home)부터 센다.
        std::fs::remove_file(s.todos_path()).unwrap();
        drop(s);
        let s = Store::open(root.clone()).unwrap();
        assert!(crate::core::layout::valid_day(&s.day));
        assert_eq!(summary(&s)["stale"][0]["days"], 3);
        let _ = std::fs::remove_dir_all(root);
    }
}
