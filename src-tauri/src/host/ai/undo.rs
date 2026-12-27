//! 받은 제안을 되돌리기 위한 스냅숏(FR-55). 정리와 나누기가 같이 쓴다.
use crate::host::store::{read, write, Result, Store, ERR};
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

#[derive(Clone)]
pub(super) struct Snapshot {
    pub board: V,
    pub docs: Vec<(String, V, String)>,
    pub slots: Option<V>,
    pub trashed: Vec<String>,
    pub created: Vec<String>,
    pub pasted: Option<String>,
}

pub(super) fn undo_store() -> &'static Mutex<HashMap<String, Snapshot>> {
    static U: OnceLock<Mutex<HashMap<String, Snapshot>>> = OnceLock::new();
    U.get_or_init(Default::default)
}

pub(super) fn slots_path(s: &Store) -> PathBuf {
    s.dir(&s.day).join("timetable.json")
}

pub(super) fn slots_of(s: &Store) -> V {
    read(slots_path(s)).unwrap_or_else(|_| json!({"v":1,"day":s.day,"blocks":[]}))
}

pub(super) fn add_slot(s: &Store, start: &str, end: &str, title: &str, memo: &str) -> Result<()> {
    let mut t = slots_of(s);
    t["blocks"].as_array_mut().ok_or(ERR)?.push(json!({
        "id":format!("s_{}", ulid::Ulid::new()),"start":start,"end":end,"title":title,"memo":memo,"alert":true}));
    write(&slots_path(s), &t)?;
    crate::host::clock::wake(false);
    Ok(())
}

pub(super) fn undo(s: &mut Store, mut snap: Snapshot) -> Result<()> {
    for id in snap.created.iter().chain(snap.pasted.iter()).chain(snap.docs.iter().map(|d| &d.0)) {
        crate::host::store::editable(s.item(id)?)?;
    }
    if let Some(previous) = snap.board["memos"].as_array() {
        for m in s.items().iter().filter(|m| m["editLock"] == true) {
            if !previous.contains(m) { return Err(crate::host::store::EDIT_LOCK.into()); }
        }
    }
    for id in &snap.created {
        let _ = s.trash(&[id], false);
        let _ = crate::host::backup::remove(&s.root.join("trash").join(format!("{id}.json")));
    }
    if snap.created.is_empty() {
        for old in snap.board["memos"].as_array_mut().ok_or(ERR)? {
            if let Ok(now) = s.item(old["id"].as_str().ok_or(ERR)?) {
                for key in ["locked", "lockedBy", "sensitiveOk", "editLock"] {
                    if let Some(value) = now.get(key) {
                        old[key] = value.clone();
                    } else {
                        old.as_object_mut().ok_or(ERR)?.remove(key);
                    }
                }
            }
        }
        s.board = snap.board;
        s.commit()?;
    }
    for id in &snap.trashed {
        let _ = crate::host::backup::remove(&s.root.join("trash").join(format!("{id}.json")));
    }
    for (id, blocks, md) in snap.docs {
        let now = s.memo(s.item(&id)?)?;
        s.save(&id, blocks, &md, now["md"].as_str().ok_or(ERR)?)?;
    }
    if let Some(t) = snap.slots {
        write(&slots_path(s), &t)?;
        crate::host::clock::wake(false);
    }
    if let Some(id) = snap.pasted {
        s.patch(vec![json!({"id":id,"pasted":true})])?;
    }
    crate::host::index::maintain(s, None);
    Ok(())
}
