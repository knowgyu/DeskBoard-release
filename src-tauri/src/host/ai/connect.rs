//! 설정 화면의 AI 연결: 고르기, 모델 목록, 로그인, 연결 확인.
use super::{
    api::api_models,
    ask, background,
    cli::{exe, installed_models, LAST_FAIL},
    config::*,
    cred::{self, CRED},
    fail::Fail,
    root,
};
use crate::{
    core::suggest,
    host::store::{write, Result, ERR},
};
use serde_json::{json, Value as V};
use std::{path::Path, process::Command, time::Instant};
use tauri::{AppHandle, Emitter};

pub(super) fn view(root: &Path) -> V {
    let mut v = config(root);
    v["has_key"] = json!(cred::get(CRED).is_some());
    v["where"] = json!(destination(&v));
    v["found"] = json!({
        "codex": exe("codex").is_some(),
        "claude": exe("claude").is_some(),
        "gemini": exe("gemini").is_some(),
    });
    v["default_model"] = json!(model(&json!({"kind":v["kind"]})));
    v
}

#[tauri::command]
pub async fn ai_settings(app: AppHandle, value: Option<V>, key: Option<String>) -> Result<V> {
    let root = root(&app)?;
    background(move || {
        if let Some(v) = value {
            let kind = v["kind"].as_str().filter(|k| ["off", "api", "codex", "claude", "gemini"].contains(k)).ok_or(ERR)?;
            let url = v["url"].as_str().unwrap_or("").trim().to_string();
            let model = v["model"].as_str().unwrap_or("").trim().to_string();
            if url.len() > 500 || model.len() > 100 || (!url.is_empty() && host_of(&url).is_none()) {
                return Err("주소나 모델 이름을 확인해 주세요".to_string());
            }
            let old = config(&root);
            let minute = v["tidyMinute"].as_i64().or(old["tidyMinute"].as_i64()).unwrap_or(480);
            if !(-1..1440).contains(&minute) { return Err(ERR.into()); }
            let same = old["kind"] == kind && old["url"] == url.as_str() && old["model"] == model.as_str();
            if isolated() && key.is_some() { return Err(ERR.into()); }
            match key.as_deref() {
                Some("") => cred::delete(CRED),
                Some(k) if k.len() <= 4096 => {
                    if !cred::put(CRED, k.trim()) {
                        return Err("키를 저장할 수 없어요".into());
                    }
                }
                Some(_) => return Err(ERR.into()),
                None => {}
            }
            let ok = same && key.is_none() && old["ok"] == true;
            write(&file(&root), &json!({"kind":kind,"url":url,"model":model,"ok":ok,"tidyMinute":minute}))?;
            crate::host::clock::wake(false);
            let _ = app.emit("ai_changed", ());
        }
        Ok(view(&root))
    })
    .await
}

#[tauri::command]
pub async fn ai_models(app: AppHandle, kind: String, url: String, use_key: bool) -> Result<Vec<String>> {
    let root = root(&app)?;
    background(move || {
        let cfg = config(&root);
        if cfg["kind"] != kind || cfg["url"] != url {
            return Err("연결 설정이 바뀌었어요".into());
        }
        check_isolation(&cfg)?;
        match kind.as_str() {
            "api" => {
                let key = if use_key || ready(&cfg) { cred::get(CRED) } else { None };
                api_models(&url, key.as_deref())
            }
            "codex" | "claude" => installed_models(&kind),
            _ => return Err(ERR.into()),
        }.map_err(|e| match e {
            Fail::Timeout => "모델 목록 요청 시간이 초과됐어요".into(),
            Fail::Http(404 | 405 | 501) => "서버가 모델 목록을 제공하지 않아요".into(),
            Fail::Unreadable => "모델 목록을 읽을 수 없어요".into(),
            _ => e.say(&kind),
        })
    })
    .await
}

/// Opens the official CLI's own sign-in in a new console window (the user signs in there).
/// We never see or keep the credentials.
#[tauri::command]
pub async fn ai_login(app: AppHandle) -> Result<()> {
    if isolated() { return Err(ERR.into()); }
    use std::os::windows::process::CommandExt;
    let kind = config(&root(&app)?)["kind"].as_str().unwrap_or("").to_string();
    let args: &[&str] = match kind.as_str() {
        "claude" => &["auth", "login"],
        "codex" => &["login"],
        _ => return Err(ERR.into()),
    };
    let exe = exe(&kind).ok_or_else(|| Fail::Missing.say(&kind))?;
    let mut cmd = Command::new(exe);
    cmd.args(args).creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    for k in ["OPENAI_API_KEY", "CODEX_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"] {
        cmd.env_remove(k);
    }
    cmd.spawn().map(|_| ()).map_err(|_| Fail::Missing.say(&kind))
}

/// "연결 확인": one short call with fake memos. Only a pass turns suggestions on.
#[tauri::command]
pub async fn ai_test(app: AppHandle) -> Result<V> {
    let root = root(&app)?;
    background(move || {
        let mut cfg = config(&root);
        let sent = vec![
            suggest::Sent { reference: false, id: "m_test1".into(), text: "자주 거는 번호\n총무팀 4120".into(), checked: false },
            suggest::Sent { reference: false, id: "m_test2".into(), text: "오늘 할 일\n* [x] 견적서 보내기\n* [ ] 단가표 확인".into(), checked: true },
        ];
        let started = Instant::now();
        LAST_FAIL.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let r = ask(&root, &cfg, &suggest::tidy_schema(), &suggest::tidy_prompt(&sent));
        let pass = matches!(&r, Ok(v) if v["suggestions"].is_array());
        cfg["ok"] = json!(pass);
        write(&file(&root), &cfg)?;
        let _ = app.emit("ai_changed", ());
        let mut v = view(&root);
        v["ms"] = json!(started.elapsed().as_millis() as u64);
        v["error"] = match r {
            Err(e) => json!(e),
            Ok(_) if !pass => json!("AI의 답을 읽을 수 없어요"),
            Ok(_) => V::Null,
        };
        if !pass {
            let kind = cfg["kind"].as_str().unwrap_or("");
            v["detail"] = json!({
                "exe": exe(kind).map(|p| p.display().to_string()),
                "said": LAST_FAIL.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            });
        }
        Ok(v)
    })
    .await
}
