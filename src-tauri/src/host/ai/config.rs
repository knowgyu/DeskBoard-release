//! AI 연결 설정(ai.json)과, 메모가 어디로 가는지 알리는 말(FR-52, FR-57).
use crate::host::store::{read, Result};
use serde_json::{json, Value as V};
use std::path::{Path, PathBuf};

pub(super) fn file(root: &Path) -> PathBuf {
    root.join("ai.json")
}

pub fn config(root: &Path) -> V {
    let mut v = json!({"kind":"off","url":"","model":"","ok":false,"tidyMinute":480});
    if let Ok(saved) = read(file(root)) {
        for k in ["kind", "url", "model", "ok", "tidyMinute"] {
            if !saved[k].is_null() {
                v[k] = saved[k].clone()
            }
        }
    }
    v
}

pub(super) fn model(cfg: &V) -> String {
    let m = cfg["model"].as_str().unwrap_or("").trim();
    if !m.is_empty() {
        return m.into();
    }
    match cfg["kind"].as_str() {
        Some("codex") => "gpt-6-luna".into(),
        Some("claude") => "haiku".into(),
        _ => String::new(),
    }
}

pub(super) fn ready(cfg: &V) -> bool {
    cfg["ok"] == true && cfg["kind"] != "off"
}

/// FR-57: where memo text goes, in words.
pub(super) fn destination(cfg: &V) -> String {
    match cfg["kind"].as_str() {
        Some("api") => {
            let host = host_of(cfg["url"].as_str().unwrap_or("")).unwrap_or_default();
            if host.is_empty() {
                "주소를 넣으면 메모가 그 서버로 가요".into()
            } else if internal(&host) {
                format!("메모가 사내 주소 {host}로 가요")
            } else {
                format!("메모가 {host}로 가요. 회사 밖 서버인지 확인해 주세요")
            }
        }
        Some("codex") => "메모가 Codex 앱에 로그인한 OpenAI 계정으로 가요".into(),
        Some("claude") => "메모가 Claude 앱에 로그인한 Anthropic 계정으로 가요".into(),
        Some("gemini") => "메모가 Gemini CLI에 로그인한 Google 계정으로 가요".into(),
        _ => "AI를 쓰지 않아요. 메모는 이 PC 밖으로 나가지 않아요".into(),
    }
}

pub(super) fn host_of(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://")?.1;
    let auth = rest.split(['/', '?', '#']).next()?;
    let host = auth.rsplit('@').next()?;
    let host = if host.starts_with('[') {
        host.split(']').next()?.trim_start_matches('[')
    } else {
        host.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

pub(super) fn internal(host: &str) -> bool {
    if host == "localhost" || !host.contains('.') && !host.contains(':') {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
            std::net::IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
        };
    }
    host.ends_with(".local") || host.ends_with(".internal") || host.ends_with(".corp") || host.ends_with(".intra")
}

pub(super) fn isolated() -> bool {
    cfg!(test) || std::env::args_os().any(|arg| arg == "--data-dir")
}

pub(super) fn check_isolation(cfg: &V) -> Result<()> {
    let kind = cfg["kind"].as_str().unwrap_or("off");
    if isolated() && (kind != "api" || !cfg["url"].as_str().and_then(|u| u.strip_prefix("http://127.0.0.1:"))
        .and_then(|rest| rest.strip_suffix("/v1")).is_some_and(|port| port.parse::<u16>().is_ok())) {
        return Err("시험에서는 로컬 가짜 서버만 사용해요".into());
    }
    Ok(())
}
