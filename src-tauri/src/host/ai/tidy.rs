//! 아침 정리 제안(FR-53, FR-55, FR-71): 만들기, 받기, 거절.
use super::{ask, config::*, db, undo::*};
use crate::{
    core::suggest,
    host::store::{read, write, Result, Store, ERR},
};
use serde_json::{json, Value as V};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter};

pub(super) static RUNNING: Mutex<Option<PathBuf>> = Mutex::new(None);
pub(super) fn tidy_file(s: &Store) -> PathBuf {
    s.dir(&s.day).join("suggestions.json")
}

pub(super) fn previous(s: &Store) -> Option<String> {
    let st = read(s.root.join(".deskboard/state.json")).ok()?;
    (st["day"] == s.day.as_str()).then(|| st["previous"].as_str().map(Into::into)).flatten()
}

// The scheduled minute belongs to the board day, which can cross midnight.
pub(super) fn tidy_at(day: &str, boundary: i64, cfg: &V) -> Option<chrono::NaiveDateTime> {
    let minute = cfg["tidyMinute"].as_i64().unwrap_or(480);
    if !(0..1440).contains(&minute) { return None; }
    let start = day.parse::<chrono::NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?;
    Some(start + chrono::Duration::minutes(if minute < boundary { minute + 1440 } else { minute }))
}

// Store lock serializes the timer and button. An interrupted request stays manual-only.
pub(super) fn reserve(path: &Path, day: &str, prev: &str, manual: bool) -> Result<bool> {
    if path.try_exists().map_err(|_| ERR)? {
        if !manual { return Ok(false); }
        let mut v = read(path)?;
        if v["failed"] != true {
            v["closed"] = json!(false);
            write(path, &v)?;
            return Ok(false);
        }
    }
    write(path, &json!({"v":1,"day":day,"from":prev,"closed":false,"failed":true,"items":[]}))?;
    Ok(true)
}

pub fn kick(app: &AppHandle, s: &Store) -> Option<i64> {
    use chrono::{Local, TimeZone};
    let cfg = config(&s.root);
    if !ready(&cfg) || tidy_file(s).exists() { return None; }
    let at = tidy_at(&s.day, crate::host::clock::boundary(s), &cfg)?;
    if Local::now().naive_local() < at {
        return Local.from_local_datetime(&at).earliest().map(|t| t.timestamp());
    }
    if previous(s).is_some() {
        // 30초마다 다시 해 보므로 같은 까닭은 한 번만 알린다.
        static TOLD: Mutex<Option<String>> = Mutex::new(None);
        let failed = start_tidy(app, s, cfg, false).err();
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = failed.as_ref().filter(|e| told.as_ref() != Some(e)) {
            let _ = app.emit("store_error", e);
        }
        *told = failed;
    }
    None
}

pub(super) fn start_tidy(app: &AppHandle, s: &Store, cfg: V, manual: bool) -> Result<()> {
    if !ready(&cfg) { return Err("AI 연결을 먼저 확인해 주세요".into()); }
    let prev = previous(s).ok_or("정리할 이전 보드가 없어요")?;
    // 규칙을 못 읽으면 오늘 한 번뿐인 요청을 쓰지 않는다. 읽히면 그때 한다.
    crate::host::settings::words(&s.root)?;
    let path = tidy_file(s);
    let mut running = RUNNING.lock().map_err(|_| ERR)?;
    if running.is_some() || !reserve(&path, &s.day, &prev, manual)? { return Ok(()); }
    *running = Some(path);
    let app = app.clone();
    let today = s.day.clone();
    std::thread::spawn(move || {
        let _ = generate(&app, &today, &prev, &cfg);
        *RUNNING.lock().unwrap() = None;
        let _ = app.emit("suggestions", ());
        crate::host::clock::wake(false);
    });
    Ok(())
}

pub(super) fn generate(app: &AppHandle, today: &str, prev: &str, cfg: &V) -> Result<()> {
    let (root, sent) = {
        let mut s = db(app).lock().map_err(|_| ERR)?;
        if s.day != today { return Ok(()); }
        crate::host::settings::words(&s.root)?;
        let b = read(s.dir(prev).join("board.json"))?;
        let memos: Vec<V> = b["memos"].as_array().ok_or(ERR)?.iter().filter_map(|m| {
            let before = s.item(m["id"].as_str()?).ok().map(|v| v["locked"] == true);
            let doc = s.for_ai(m).ok()?;
            if before == Some(false) && doc["locked"] == true {
                let _ = app.emit("memo_changed", &doc);
            }
            Some(doc)
        }).collect();
        (s.root.clone(), suggest::outgoing(&memos))
    };
    let items = if sent.is_empty() {
        vec![]
    } else {
        let answer = ask(&root, cfg, &suggest::tidy_schema(), &suggest::tidy_prompt(&sent))?;
        if !answer["suggestions"].is_array() { return Err(ERR.into()); }
        let mut items = suggest::validate_tidy(&answer, &sent);
        for it in &mut items {
            let names: Vec<String> = it["ids"].as_array().into_iter().flatten().filter_map(|i| {
                sent.iter().find(|s| s.id == i.as_str().unwrap_or("")).map(|s| suggest::name(&s.text))
            }).collect();
            it["names"] = json!(names);
        }
        items
    };
    let s = db(app).lock().map_err(|_| ERR)?;
    if s.day != today {
        return Ok(());
    }
    write(&tidy_file(&s), &json!({"v":1,"day":today,"from":prev,"closed":false,"sent":sent.len(),"items":items}))
}

#[tauri::command]
pub fn ai_suggestions(app: AppHandle, manual: Option<bool>) -> Result<V> {
    let s = db(&app).lock().map_err(|_| ERR)?;
    let cfg = config(&s.root);
    if manual == Some(true) { start_tidy(&app, &s, cfg.clone(), true)?; }
    let path = tidy_file(&s);
    let mut v = read(&path).unwrap_or(V::Null);
    if v["failed"] == true && RUNNING.lock().map_err(|_| ERR)?.as_ref() == Some(&path) {
        v["busy"] = json!(true);
        v["failed"] = json!(false);
    }
    if v.is_object() {
        v["ready"] = json!(ready(&cfg));
    }
    Ok(v)
}

pub(super) fn ensure(s: &mut Store, from: &str, id: &str) -> Result<()> {
    if s.item(id).is_err() {
        s.bring(from, Some(id))?;
    }
    s.item(id).map(|_| ())
}

pub(super) fn apply_tidy(s: &mut Store, item: &V, from: &str) -> Result<Snapshot> {
    let ids: Vec<String> = item["ids"].as_array().ok_or(ERR)?.iter().filter_map(|v| v.as_str().map(Into::into)).collect();
    let mut snap = Snapshot { board: s.board.clone(), docs: vec![], slots: None, trashed: vec![], created: vec![], pasted: None };
    // 먼저 전부 검사한다. 잠긴 대상을 만나기 전에 일부만 가져오지 않는다.
    for (n,id) in ids.iter().enumerate() {
        let source = if let Ok(m) = s.item(id) {
            m.clone()
        } else {
            let b = read(s.dir(from).join("board.json"))?;
            b["memos"].as_array().ok_or(ERR)?.iter().find(|m| m["id"] == *id).ok_or(ERR)?.clone()
        };
        let m = s.for_ai(&source)?;
        crate::host::store::editable(&m)?;
        if m["locked"] == true || m["kind"] == "image" ||
            ((m["pinned"] == true || m["torn"].is_object()) && !(item["action"] == "merge" && n == 0)) {
            return Err("이 메모에는 제안을 반영할 수 없어요".into());
        }
    }
    for id in &ids {
        ensure(s, from, id)?;
    }
    match item["action"].as_str().ok_or(ERR)? {
        "pin" => s.patch(vec![json!({"id":ids[0],"pinned":true})])?,
        "remove_checked" => {
            let doc = s.memo(s.item(&ids[0])?)?;
            let md = doc["md"].as_str().ok_or(ERR)?.to_string();
            snap.docs.push((ids[0].clone(), doc["blocks"].clone(), md.clone()));
            s.save(&ids[0], suggest::without_checked(&doc["blocks"]), &suggest::md_without_checked(&md), &md)?;
        }
        "merge" => {
            let docs: Vec<V> = ids.iter().map(|i| s.memo(s.item(i)?)).collect::<Result<_>>()?;
            let first_md = docs[0]["md"].as_str().ok_or(ERR)?.to_string();
            snap.docs.push((ids[0].clone(), docs[0]["blocks"].clone(), first_md.clone()));
            let mut blocks = vec![];
            let mut mds = vec![];
            if let Some(t) = item["title"].as_str() {
                blocks.push(json!({"id":ulid::Ulid::new().to_string(),"type":"heading","props":{"level":3},"content":t}));
                mds.push(format!("### {t}"));
            }
            for d in &docs {
                blocks.extend(d["blocks"].as_array().ok_or(ERR)?.iter().cloned());
                mds.push(d["md"].as_str().ok_or(ERR)?.trim_end().to_string());
            }
            s.save(&ids[0], json!(blocks), &(mds.join("\n\n") + "\n"), &first_md)?;
            s.trash(&ids[1..], false)?;
            snap.trashed.extend_from_slice(&ids[1..]);
        }
        "group" => {
            // FR-71: 내용은 그대로, 묶음만 만든다. 자리는 판이 모은다(되돌리면 판 전체가 돌아간다).
            let gid = format!("g_{}", ulid::Ulid::new());
            let title: String = item["title"].as_str().unwrap_or("묶음").chars().take(60).collect();
            let left: Vec<V> = s.items().iter()
                .filter(|m| !ids.iter().any(|i| m["id"] == i.as_str()) && m["group"].is_string())
                .map(|m| m["group"].clone()).collect();
            let mut groups = s.board["groups"].as_array().cloned().unwrap_or_default();
            groups.retain(|g| left.contains(&g["id"]));
            groups.push(json!({"id":gid,"title":title,"color":"blue"}));
            if !crate::core::layout::valid_groups(&json!(groups)) {
                return Err(ERR.into());
            }
            s.board["groups"] = json!(groups);
            s.patch(ids.iter().map(|i| json!({"id":i,"group":gid})).collect())?;
        }
        "to_timetable" => {
            snap.slots = Some(slots_of(s));
            add_slot(s, item["start"].as_str().ok_or(ERR)?, item["end"].as_str().ok_or(ERR)?, item["title"].as_str().ok_or(ERR)?, &ids[0])?;
        }
        _ => return Err(ERR.into()),
    }
    Ok(snap)
}

/// op: apply | reject | undo | close. Apply and undo change the board like normal edits (FR-55).
#[tauri::command]
pub fn ai_tidy(app: AppHandle, op: String, index: Option<usize>) -> Result<V> {
    let mut s = db(&app).lock().map_err(|_| ERR)?;
    let path = tidy_file(&s);
    let mut f = read(&path)?;
    if op == "close" {
        f["closed"] = json!(true);
        write(&path, &f)?;
        f["ready"] = json!(ready(&config(&s.root)));
        return Ok(f);
    }
    let i = index.ok_or(ERR)?;
    let from = f["from"].as_str().ok_or(ERR)?.to_string();
    let item = f["items"].get(i).ok_or(ERR)?.clone();
    let key = format!("tidy:{}:{i}", s.day);
    let status = match (op.as_str(), item["status"].as_str()) {
        ("apply", Some("open")) => {
            let snap = apply_tidy(&mut s, &item, &from)?;
            undo_store().lock().map_err(|_| ERR)?.insert(key, snap);
            "accepted"
        }
        ("reject", Some("open")) => "rejected",
        ("undo", Some("accepted")) => {
            let mut saved = undo_store().lock().map_err(|_| ERR)?;
            let snap = saved.get(&key).cloned().ok_or("되돌릴 수 없어요")?;
            undo(&mut s, snap)?;
            saved.remove(&key);
            "open"
        }
        ("undo", Some("rejected")) => "open",
        _ => return Err(ERR.into()),
    };
    f["items"][i]["status"] = json!(status);
    write(&path, &f)?;
    // 화면은 ready가 없으면 띠를 숨긴다. 하나를 받은 뒤에도 나머지 제안이 남아 있어야 한다.
    f["ready"] = json!(ready(&config(&s.root)));
    Ok(f)
}
