//! OpenAI 호환 서버(FR-51 ①). WinHTTP로 보낸다.
use super::fail::Fail;
use crate::host::net;
use serde_json::{json, Value as V};

pub(super) fn api_root(base: &str) -> &str {
    let base = base.trim().trim_end_matches('/');
    base.strip_suffix("/v1").unwrap_or(base)
}

pub(super) fn model_ids(items: &V, field: &str) -> std::result::Result<Vec<String>, Fail> {
    let mut seen = std::collections::HashSet::new();
    Ok(items.as_array().ok_or(Fail::Unreadable)?.iter()
        .filter(|v| field != "slug" || v["visibility"] != "hide")
        .filter_map(|v| v[field].as_str())
        .filter(|id| !id.is_empty() && id.len() <= 100 && id.trim() == *id
            && !id.chars().any(char::is_control) && seen.insert(*id))
        .map(String::from).collect())
}

pub(super) fn api_models(base: &str, key: Option<&str>) -> std::result::Result<Vec<String>, Fail> {
    let url = format!("{}/v1/models", api_root(base));
    let (status, body) = net::request(&url, key, None, 10000)?;
    if !(200..300).contains(&status) {
        return Err(Fail::Http(status));
    }
    let v: V = serde_json::from_slice(&body).map_err(|_| Fail::Unreadable)?;
    model_ids(&v["data"], "id")
}

/// Pull one JSON object out of model text (fences and chatter around it are ignored).
pub(super) fn json_in(text: &str) -> Option<V> {
    let (a, b) = (text.find('{')?, text.rfind('}')?);
    (a < b).then(|| serde_json::from_str::<V>(&text[a..=b]).ok()).flatten().filter(V::is_object)
}

pub(super) fn api_text(v: &V) -> Option<String> {
    if let Some(s) = v["output_text"].as_str() {
        return Some(s.into());
    }
    if let Some(out) = v["output"].as_array() {
        let t: String = out
            .iter()
            .flat_map(|o| o["content"].as_array().into_iter().flatten())
            .filter(|c| c["type"] == "output_text")
            .filter_map(|c| c["text"].as_str())
            .collect();
        if !t.is_empty() {
            return Some(t);
        }
    }
    v["choices"][0]["message"]["content"].as_str().map(Into::into)
}

/// FR-51 ①: Responses first; 404/405/501 → Chat Completions. A 400 retries once without the
/// structured-output field (some vLLM builds reject it); the prompt already asks for JSON only.
pub fn api(base: &str, key: Option<&str>, model: &str, schema: &V, prompt: &str, timeout_ms: i32) -> std::result::Result<V, Fail> {
    let root = api_root(base);
    let send = |endpoint: &str, body: V| -> std::result::Result<V, Fail> {
        let (status, bytes) = net::request(&format!("{root}/v1/{endpoint}"), key, Some(body.to_string().as_bytes()), timeout_ms)?;
        if !(200..300).contains(&status) {
            return Err(Fail::Http(status));
        }
        serde_json::from_slice(&bytes).map_err(|_| Fail::Unreadable)
    };
    let format = json!({"type":"json_schema","name":"deskboard","schema":schema,"strict":true});
    let responses = |structured: bool| {
        let mut b = json!({"model":model,"input":prompt,"store":false});
        if structured {
            b["text"] = json!({"format":format});
        }
        send("responses", b)
    };
    let chat = |structured: bool| {
        let mut b = json!({"model":model,"messages":[{"role":"user","content":prompt}]});
        if structured {
            b["response_format"] = json!({"type":"json_schema","json_schema":{"name":"deskboard","schema":schema,"strict":true}});
        }
        send("chat/completions", b)
    };
    let reply = match responses(true) {
        Err(Fail::Http(400)) => responses(false),
        r => r,
    };
    let reply = match reply {
        Err(Fail::Http(404 | 405 | 501)) => match chat(true) {
            Err(Fail::Http(400)) => chat(false),
            r => r,
        },
        r => r,
    }?;
    api_text(&reply).and_then(|t| json_in(&t)).ok_or(Fail::Unreadable)
}
