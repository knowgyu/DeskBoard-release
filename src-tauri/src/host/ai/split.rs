//! 붙여 넣은 긴 글 나누기 제안(FR-54).
use super::{ask, background, config::*, db, undo::*};
use crate::{
    core::suggest,
    host::store::{Result, Store, ERR},
};
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
use tauri::{AppHandle, Emitter};

pub(super) type SplitCache = Mutex<HashMap<String, (String, Vec<V>)>>;
pub(super) fn split_cache() -> &'static SplitCache {
    static C: OnceLock<SplitCache> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub(super) fn split_source(app: &AppHandle, s: &mut Store, id: &str) -> Result<V> {
    let source = s.item(id)?.clone();
    let m = s.for_ai(&source)?;
    if source["locked"] != true && m["locked"] == true {
        let _ = app.emit("memo_changed", &m);
    }
    crate::host::store::editable(&m)?;
    if m["locked"] == true || m["kind"] != "text" || m["pinned"] == true || m["torn"].is_object() {
        return Err("이 메모는 AI에 보내지 않아요".into());
    }
    Ok(m)
}

#[tauri::command]
pub async fn ai_split(app: AppHandle, id: String) -> Result<Vec<V>> {
    background(move || {
        let (root, md, cfg) = {
            let mut s = db(&app).lock().map_err(|_| ERR)?;
            let m = split_source(&app, &mut s, &id)?;
            (s.root.clone(), m["md"].as_str().ok_or(ERR)?.to_owned(), config(&s.root))
        };
        if !ready(&cfg) || md.chars().count() <= suggest::SPLIT_MIN_CHARS {
            return Err(ERR.into());
        }
        let answer = ask(&root, &cfg, &suggest::split_schema(), &suggest::split_prompt(&md))?;
        let parts = suggest::validate_split(&answer, || ulid::Ulid::new().to_string());
        if parts.is_empty() {
            return Err("나눌 만한 내용을 찾지 못했어요".to_string());
        }
        split_cache().lock().map_err(|_| ERR)?.insert(id, (crate::host::store::hash(&md), parts.clone()));
        Ok(parts)
    })
    .await
}

/// Accept the last split of `id`: new memos to the right of it, schedule parts on today's
/// timetable. The original memo stays. `op` = apply | undo.
#[tauri::command]
pub fn ai_split_apply(app: AppHandle, id: String, op: String) -> Result<Vec<String>> {
    let mut s = db(&app).lock().map_err(|_| ERR)?;
    crate::host::store::editable(s.item(&id)?)?;
    let key = format!("split:{id}");
    if op == "undo" {
        let mut saved = undo_store().lock().map_err(|_| ERR)?;
        let snap = saved.get(&key).cloned().ok_or("되돌릴 수 없어요")?;
        undo(&mut s, snap)?;
        saved.remove(&key);
        return Ok(vec![]);
    }
    let current = split_source(&app, &mut s, &id)?;
    let (hash, parts) = split_cache().lock().map_err(|_| ERR)?.remove(&id).ok_or(ERR)?;
    if crate::host::store::hash(current["md"].as_str().ok_or(ERR)?) != hash {
        return Err("메모가 바뀌었어요. 다시 나눠 주세요".into());
    }
    let m = s.item(&id)?.clone();
    let (x0, y0) = (m["x"].as_f64().ok_or(ERR)? + m["w"].as_f64().unwrap_or(240.) + 24., m["y"].as_f64().ok_or(ERR)?);
    let mut snap = Snapshot { board: V::Null, docs: vec![], slots: Some(slots_of(&s)), trashed: vec![], created: vec![], pasted: Some(id.clone()) };
    for (n, p) in parts.iter().enumerate() {
        let at = json!({"x": x0 + (n % 2) as f64 * 264., "y": y0 + (n / 2) as f64 * 200.});
        let created = s.create(at, "text", json!(""))?;
        let new = created["id"].as_str().ok_or(ERR)?.to_string();
        snap.created.push(new.clone());
        s.save(&new, p["blocks"].clone(), p["md"].as_str().ok_or(ERR)?, "")?;
        let color = match p["kind"].as_str() {
            Some("todo") => "yellow",
            Some("schedule") => "blue",
            Some("contact") => "green",
            _ => "white",
        };
        s.patch(vec![json!({"id":new,"color":color})])?;
        if let (Some(a), Some(b)) = (p["start"].as_str(), p["end"].as_str()) {
            add_slot(&s, a, b, p["title"].as_str().unwrap_or(""), &new)?;
        }
    }
    s.patch(vec![json!({"id":id,"pasted":false})])?;
    let ids = snap.created.clone();
    undo_store().lock().map_err(|_| ERR)?.insert(key, snap);
    Ok(ids)
}
