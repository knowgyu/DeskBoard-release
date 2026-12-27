//! 사용자가 물을 때만 부르는 것: 지난 메모에 묻기(FR-69), 지난주 요약(FR-72).
use super::{ask, background, config::*, db, root};
use crate::{
    core::{sensitive, suggest},
    host::store::{read, Result, Store, ERR},
};
use serde_json::{json, Value as V};
use tauri::{AppHandle, Emitter};

/// FR-69: 지난 메모에서 질문의 답 한 줄과 출처. 사용자가 누를 때만 부른다.
/// 후보는 기기 안 검색으로 추리고, 보낼 때마다 민감 정보 검사(FR-64)를 거친다.
#[tauri::command]
pub async fn ai_ask(app: AppHandle, question: String) -> Result<V> {
    background(move || {
        let q: String = question.trim().chars().take(200).collect();
        let terms = suggest::ask_terms(&q);
        if terms.is_empty() {
            return Ok(json!({"answer":null,"reason":"무엇을 찾을지 알 수 없어요"}));
        }
        // 질문도 AI로 가는 글이다(FR-64).
        if !sensitive::fingerprints_with(&q, b"question", &crate::host::settings::words(&root(&app)?)?).is_empty() {
            return Ok(json!({"answer":null,"reason":"질문에 민감한 정보가 있어 보내지 않았어요"}));
        }
        crate::host::index::ready(db(&app))?;
        let (root, cfg, sent) = {
            let mut s = db(&app).lock().map_err(|_| ERR)?;
            let cfg = config(&s.root);
            if !ready(&cfg) {
                return Err("AI 연결이 꺼져 있어요".into());
            }
            // 못 읽은 메모는 건너뛰지만, 규칙을 못 읽었으면 "관련 메모 없음"이 아니라 그렇다고 알린다.
            crate::host::settings::words(&s.root)?;
            let mut memos = vec![];
            for (id, day) in crate::host::index::candidates(&s, &terms, suggest::ASK_MAX_MEMOS * 2)? {
                let board = if day == s.day { s.board.clone() } else { read(s.dir(&day).join("board.json"))? };
                let Some(m) = board["memos"].as_array().and_then(|a| a.iter().find(|m| m["id"] == *id)).cloned() else { continue };
                let before = s.item(&id).ok().map(|v| v["locked"] == true);
                let Ok(mut doc) = s.for_ai(&m) else { continue };
                if before == Some(false) && doc["locked"] == true {
                    let _ = app.emit("memo_changed", &doc);
                }
                doc["day"] = json!(day);
                memos.push(doc);
            }
            crate::host::index::settle(&s);
            (s.root.clone(), cfg, suggest::ask_sent(&memos))
        };
        if sent.is_empty() {
            return Ok(json!({"answer":null,"reason":"관련 메모를 찾지 못했어요"}));
        }
        let answer = ask(&root, &cfg, &suggest::ask_schema(), &suggest::ask_prompt(&q, &sent))?;
        Ok(match suggest::validate_ask(&answer, &sent) {
            Some((text, ids)) => {
                let sources: Vec<V> = ids.iter().filter_map(|id| sent.iter().find(|(s, _)| &s.id == id))
                    .map(|(s, day)| json!({"id":s.id,"day":day,"title":suggest::name(&s.text)})).collect();
                json!({"answer":text,"sources":sources})
            }
            None => json!({"answer":null,"reason":"메모에서 답을 찾지 못했어요"}),
        })
    })
    .await
}

/// 보낼 수 있는 메모의 줄인지. 메모 없는 일정은 그 글만 본다. 판에서 찾지 못한 메모는 보내지 않는다.
pub(super) fn week_allowed(s: &mut Store, memo: &V, days: &[&str]) -> bool {
    let Some(id) = memo.as_str() else { return true };
    let item = match s.item(id) {
        Ok(m) => m.clone(),
        Err(_) => match days.iter().rev().find_map(|d| {
            read(s.dir(d).join("board.json")).ok()?["memos"].as_array()?.iter().find(|m| m["id"] == id).cloned()
        }) {
            Some(m) => m,
            None => return false,
        },
    };
    s.for_ai(&item).is_ok_and(|d| d["locked"] != true)
}

/// FR-72: 지난주 돌아보기 요약(사용자가 누를 때만). AI 제외 메모와 민감한 줄은 보내지 않는다.
#[tauri::command]
pub async fn ai_week(app: AppHandle) -> Result<String> {
    background(move || {
        let (root, cfg, lines) = {
            let mut s = db(&app).lock().map_err(|_| ERR)?;
            let cfg = config(&s.root);
            if !ready(&cfg) {
                return Err("AI 연결이 꺼져 있어요".to_string());
            }
            let w = crate::host::morning::summary(&s)["week"].clone();
            if w.is_null() {
                return Err(ERR.into());
            }
            let (from, to) = (w["from"].as_str().unwrap_or(""), w["to"].as_str().unwrap_or(""));
            let dates = s.dates();
            let days: Vec<&str> = dates.iter().map(String::as_str).filter(|d| *d >= from && *d <= to).collect();
            let mut lines = vec![];
            for (key, label) in [("done", "끝낸 일"), ("slots", "일정"), ("left", "남은 일")] {
                for v in w[key].as_array().into_iter().flatten() {
                    let text = v["text"].as_str().or(v["title"].as_str()).unwrap_or("").trim().to_owned();
                    if text.is_empty() || s.secret(&text, b"week")? || !week_allowed(&mut s, &v["memo"], &days) {
                        continue;
                    }
                    let when = v["day"].as_str().map(|d| format!("{} {} ", &d[5..], v["start"].as_str().unwrap_or(""))).unwrap_or_default();
                    lines.push((label.to_string(), format!("{when}{text}")));
                }
            }
            (s.root.clone(), cfg, lines)
        };
        if lines.is_empty() {
            return Err("보낼 기록이 없어요".to_string());
        }
        let answer = ask(&root, &cfg, &suggest::week_schema(), &suggest::week_prompt(&lines))?;
        suggest::validate_week(&answer).ok_or_else(|| "요약을 만들지 못했어요".to_string())
    })
    .await
}
