//! AI connections (FR-50~58). Update traffic is separate.
//! - `api`: OpenAI-compatible Responses API, Chat Completions on 404/405/501. WinHTTP, so the
//!   Windows proxy settings and certificate store apply.
//! - `codex` / `claude` / `gemini`: the official CLIs, already signed in. We never read their tokens.
//!   Logs: none with prompt or memo text. Keys live only in Windows Credential Manager (FR-58).
//!
//! config 설정 · cred 키 · api 서버 · cli 공식 CLI · fail 실패한 까닭 — 여기까지가 "부르는 법"이고,
//! connect 연결 화면 · tidy 정리 · split 나누기 · question 묻기 — 이쪽이 "무엇을 묻나"다. 둘은 `ask`에서만 만난다.
pub mod connect;
pub mod question;
pub mod split;
pub mod tidy;
mod api;
mod cli;
mod config;
mod cred;
mod fail;
mod undo;

use crate::host::store::{Result, Store, ERR};
use config::{check_isolation, model};
use serde_json::Value as V;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

const TIMEOUT: Duration = Duration::from_secs(60);
/// One AI call with the saved settings. `work` is a scratch folder for the CLI.
fn ask(root: &Path, cfg: &V, schema: &V, prompt: &str) -> std::result::Result<V, String> {
    let kind = cfg["kind"].as_str().unwrap_or("off");
    let work = root.join(".deskboard/ai");
    check_isolation(cfg)?;
    let started = Instant::now();
    let r = match kind {
        "api" => {
            let key = cred::get(cred::CRED);
            api::api(cfg["url"].as_str().unwrap_or(""), key.as_deref(), &model(cfg), schema, prompt, TIMEOUT.as_millis() as i32)
        }
        "codex" | "claude" | "gemini" => cli::cli(kind, &model(cfg), schema, prompt, &work),
        _ => return Err("AI 연결이 꺼져 있어요".into()),
    };
    // Kind, time and failure class only. Never prompt, memo text or keys.
    eprintln!("ai {kind} {}ms {}", started.elapsed().as_millis(), r.as_ref().map_or_else(|e| format!("{e:?}"), |_| "ok".into()));
    r.map_err(|e| e.say(kind))
}

fn db(app: &AppHandle) -> &Mutex<Store> {
    app.state::<Mutex<Store>>().inner()
}

fn root(app: &AppHandle) -> Result<PathBuf> {
    Ok(db(app).lock().map_err(|_| ERR)?.root.clone())
}
/// 네트워크와 CLI를 기다리는 일은 화면을 멈추지 않게 뒤에서 한다.
async fn background<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| ERR.to_string())?
}

#[cfg(test)]
mod tests;
