//! AI connections (FR-50~58). Network is used only here (NFR-06).
//! - `api`: OpenAI-compatible Responses API, Chat Completions on 404/405/501. WinHTTP, so the
//!   Windows proxy settings and certificate store apply.
//! - `codex` / `claude` / `gemini`: the official CLIs, already signed in. We never read their tokens.
//! Logs: none with prompt or memo text. Keys live only in Windows Credential Manager (FR-58).
use super::store::{read, write, Result, Store, ERR};
use crate::core::{sensitive, suggest};
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const TIMEOUT: Duration = Duration::from_secs(60);
const CRED: &str = "DeskBoard/ai-api";
const CODEX_FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";

// ---------- settings ----------

fn file(root: &Path) -> PathBuf {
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
fn model(cfg: &V) -> String {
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
fn ready(cfg: &V) -> bool {
    cfg["ok"] == true && cfg["kind"] != "off"
}

/// FR-57: where memo text goes, in words.
fn destination(cfg: &V) -> String {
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
fn host_of(url: &str) -> Option<String> {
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
fn internal(host: &str) -> bool {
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

// ---------- Windows Credential Manager (FR-58) ----------

fn isolated() -> bool {
    cfg!(test) || std::env::args_os().any(|arg| arg == "--data-dir")
}

mod cred {
    use windows_sys::Win32::Security::Credentials::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    pub fn put(target: &str, secret: &str) -> bool {
        let mut name = wide(target);
        let mut user = wide("DeskBoard");
        let mut blob = secret.as_bytes().to_vec();
        let c = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: unsafe { std::mem::zeroed() },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user.as_mut_ptr(),
        };
        let ok = unsafe { CredWriteW(&c, 0) } != 0;
        blob.fill(0);
        ok
    }
    pub fn get(target: &str) -> Option<String> {
        if super::isolated() { return None; }
        let name = wide(target);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
            return None;
        }
        let s = unsafe {
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let s = String::from_utf8(bytes.to_vec()).ok();
            CredFree(p as *const _);
            s
        };
        s.filter(|s| !s.is_empty())
    }
    pub fn delete(target: &str) {
        let name = wide(target);
        unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
    }
}

// ---------- HTTP (WinHTTP) ----------

#[derive(Debug, PartialEq)]
pub enum Fail {
    Http(u32),
    Net,
    Timeout,
    Missing,
    Auth,
    Model,
    Quota,
    Denied,
    Unreadable,
}
impl Fail {
    pub fn say(&self, kind: &str) -> String {
        let app = match kind {
            "codex" => "Codex 앱",
            "claude" => "Claude 앱",
            "gemini" => "Gemini CLI",
            _ => "서버",
        };
        match self {
            // Claude 데스크톱 앱의 로그인은 Claude Code(CLI)와 공유되지 않는다. Codex는 앱과 CLI가 같이 쓴다.
            Fail::Auth if kind == "claude" => "Claude Code에 한 번 따로 로그인해야 해요(데스크톱 앱 로그인과 별개예요)".into(),
            Fail::Http(401) | Fail::Auth => format!("{app}에 로그인이 필요하거나 키가 맞지 않아요"),
            Fail::Http(403) | Fail::Denied => format!("{app}가 요청을 거절했어요. 회사 정책을 확인해 주세요"),
            Fail::Http(404) | Fail::Model => "모델 이름을 확인해 주세요".into(),
            Fail::Http(429) | Fail::Quota => "사용 한도에 걸렸어요. 잠시 뒤 다시 해 주세요".into(),
            Fail::Http(n) => format!("서버가 {n} 오류로 답했어요"),
            Fail::Net => "서버에 연결할 수 없어요. 주소와 네트워크를 확인해 주세요".into(),
            Fail::Timeout => "60초 안에 답이 오지 않았어요".into(),
            Fail::Missing => format!("{app}를 찾을 수 없어요"),
            Fail::Unreadable => "AI의 답을 읽을 수 없어요".into(),
        }
    }
}

mod net {
    use super::Fail;
    use std::ffi::c_void;
    use windows_sys::Win32::Networking::WinHttp::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    /// GET or POST JSON. Redirects are refused so a key never follows a redirect elsewhere.
    pub fn request(url: &str, key: Option<&str>, body: Option<&[u8]>, timeout_ms: i32) -> Result<(u32, Vec<u8>), Fail> {
        let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(Fail::Net);
        };
        let (auth, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let path = if path.is_empty() { "/" } else { path };
        let (host, port) = match auth.rsplit_once(':').filter(|(h, _)| !h.ends_with(']') || auth.starts_with('[')) {
            Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().map_err(|_| Fail::Net)?),
            _ => (auth, if secure { 443 } else { 80 }),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host.is_empty() {
            return Err(Fail::Net);
        }
        unsafe {
            let session = H(WinHttpOpen(
                wide("DeskBoard").as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            ));
            if session.0.is_null() {
                return Err(Fail::Net);
            }
            WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
            let conn = H(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0));
            if conn.0.is_null() {
                return Err(Fail::Net);
            }
            let req = H(WinHttpOpenRequest(
                conn.0,
                wide(if body.is_some() { "POST" } else { "GET" }).as_ptr(),
                wide(path).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                if secure { WINHTTP_FLAG_SECURE } else { 0 },
            ));
            if req.0.is_null() {
                return Err(Fail::Net);
            }
            let off: u32 = WINHTTP_DISABLE_REDIRECTS;
            if WinHttpSetOption(req.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as *const c_void, 4) == 0 {
                return Err(Fail::Net);
            }
            let body = body.unwrap_or_default();
            let mut headers = String::from("Content-Type: application/json\r\nAccept: application/json\r\n");
            if let Some(k) = key {
                headers.push_str(&format!("Authorization: Bearer {k}\r\n"));
            }
            let h = wide(&headers);
            if WinHttpSendRequest(
                req.0,
                h.as_ptr(),
                (h.len() - 1) as u32,
                body.as_ptr() as *const c_void,
                body.len() as u32,
                body.len() as u32,
                0,
            ) == 0
                || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
            {
                let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                return Err(if e == 12002 { Fail::Timeout } else { Fail::Net });
            }
            let mut status: u32 = 0;
            let mut len: u32 = 4;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut len,
                std::ptr::null_mut(),
            );
            let mut out = vec![];
            let mut buf = vec![0u8; 16384];
            loop {
                let mut n: u32 = 0;
                if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n) == 0 {
                    return Err(Fail::Net);
                }
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..n as usize]);
                if out.len() > 8 << 20 {
                    return Err(Fail::Unreadable);
                }
            }
            Ok((status, out))
        }
    }
}

fn api_root(base: &str) -> &str {
    let base = base.trim().trim_end_matches('/');
    base.strip_suffix("/v1").unwrap_or(base)
}

fn model_ids(items: &V, field: &str) -> std::result::Result<Vec<String>, Fail> {
    let mut seen = std::collections::HashSet::new();
    Ok(items.as_array().ok_or(Fail::Unreadable)?.iter()
        .filter(|v| field != "slug" || v["visibility"] != "hide")
        .filter_map(|v| v[field].as_str())
        .filter(|id| !id.is_empty() && id.len() <= 100 && id.trim() == *id
            && !id.chars().any(char::is_control) && seen.insert(*id))
        .map(String::from).collect())
}

fn api_models(base: &str, key: Option<&str>) -> std::result::Result<Vec<String>, Fail> {
    let url = format!("{}/v1/models", api_root(base));
    let (status, body) = net::request(&url, key, None, 10000)?;
    if !(200..300).contains(&status) {
        return Err(Fail::Http(status));
    }
    let v: V = serde_json::from_slice(&body).map_err(|_| Fail::Unreadable)?;
    model_ids(&v["data"], "id")
}

fn cli_models(kind: &str, out: &str) -> std::result::Result<Vec<String>, Fail> {
    if kind == "codex" {
        let v: V = serde_json::from_str(out).map_err(|_| Fail::Unreadable)?;
        return model_ids(&v["models"], "slug");
    }
    let v = out.lines().filter_map(|line| serde_json::from_str::<V>(line).ok())
        .find(|v| v["type"] == "control_response" && v["response"]["request_id"] == "models"
            && v["response"]["subtype"] == "success").ok_or(Fail::Unreadable)?;
    model_ids(&v["response"]["response"]["models"], "value")
}

fn installed_models(kind: &str) -> std::result::Result<Vec<String>, Fail> {
    let exe = exe(kind).ok_or(Fail::Missing)?;
    let (args, input): (&[&str], &str) = match kind {
        "codex" => (&["debug", "models"], ""),
        "claude" => (&["-p", "--input-format", "stream-json", "--output-format", "stream-json",
            "--verbose", "--no-session-persistence", "--tools", ""],
            concat!(r#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}"#, "\n")),
        _ => return Err(Fail::Missing),
    };
    let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let (code, out, err) = run(&exe, &args, input, &std::env::temp_dir(), Duration::from_secs(15))?;
    if code != 0 {
        return Err(classify(&err));
    }
    cli_models(kind, &out)
}

#[tauri::command]
pub async fn ai_models(app: AppHandle, kind: String, url: String, use_key: bool) -> Result<Vec<String>> {
    let root = root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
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
    }).await.map_err(|_| ERR.to_string())?
}

/// Pull one JSON object out of model text (fences and chatter around it are ignored).
fn json_in(text: &str) -> Option<V> {
    let (a, b) = (text.find('{')?, text.rfind('}')?);
    (a < b).then(|| serde_json::from_str::<V>(&text[a..=b]).ok()).flatten().filter(V::is_object)
}

fn api_text(v: &V) -> Option<String> {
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

// ---------- CLIs (FR-51 ②③) ----------

fn on_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|d| names.iter().map(|n| d.join(n)).find(|p| p.is_file()))
}
fn codex_exe() -> Option<PathBuf> {
    use windows::Management::Deployment::PackageManager;
    let from_app = (|| -> windows::core::Result<Option<PathBuf>> {
        let pm = PackageManager::new()?;
        let it = pm.FindPackagesByUserSecurityIdPackageFamilyName(&Default::default(), &CODEX_FAMILY.into())?;
        for p in it {
            let exe = PathBuf::from(p.InstalledPath()?.to_string()).join("app/resources/codex.exe");
            if exe.is_file() {
                return Ok(Some(exe));
            }
        }
        Ok(None)
    })()
    .ok()
    .flatten();
    from_app.or_else(|| on_path(&["codex.exe"]))
}
fn version(s: &str) -> Vec<u64> {
    s.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}
/// Claude desktop keeps its Claude Code download under `Claude-Data` (claude.ai sign-in) or
/// `Claude-3p` (company gateway). Store (MSIX) installs may keep them in the package's LocalCache.
fn claude_roots() -> Vec<PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return vec![];
    };
    let mut bases = vec![local.clone()];
    for p in std::fs::read_dir(local.join("Packages")).into_iter().flatten().flatten() {
        if p.file_name().to_string_lossy().starts_with("Claude_") {
            bases.push(p.path().join("LocalCache/Local"));
        }
    }
    bases.iter().flat_map(|b| ["Claude-Data", "Claude-3p"].map(|d| b.join(d))).filter(|p| p.is_dir()).collect()
}
fn claude_exe() -> Option<PathBuf> {
    let mut found: Vec<(Vec<u64>, PathBuf)> = vec![];
    for acct in claude_roots().iter().flat_map(|b| std::fs::read_dir(b).into_iter().flatten().flatten()) {
        if !acct.file_name().to_string_lossy().starts_with("claude_") {
            continue;
        }
        for ver in std::fs::read_dir(acct.path().join("claude-code")).into_iter().flatten().flatten() {
            for inner in std::fs::read_dir(ver.path()).into_iter().flatten().flatten() {
                let exe = inner.path().join("claude.exe");
                if exe.is_file() {
                    found.push((version(&ver.file_name().to_string_lossy()), exe))
                }
            }
        }
    }
    found.sort();
    found.pop().map(|(_, p)| p).or_else(|| on_path(&["claude.exe"]))
}
fn gemini_exe() -> Option<PathBuf> {
    on_path(&["gemini.exe", "gemini.cmd"])
}
pub fn exe(kind: &str) -> Option<PathBuf> {
    match kind {
        "codex" => codex_exe(),
        "claude" => claude_exe(),
        "gemini" => gemini_exe(),
        _ => None,
    }
}

fn classify(s: &str) -> Fail {
    let s = s.to_ascii_lowercase();
    let any = |ws: &[&str]| ws.iter().any(|w| s.contains(w));
    if any(&["not logged in", "not authenticated", "please log in", "please sign in", "login required", "unauthorized", "401", "authentication", "invalid api key", "run /login", "codex login"]) {
        Fail::Auth
    } else if any(&["workspace_disabled", "403", "forbidden", "permission denied"]) {
        Fail::Denied
    } else if any(&["model"]) && any(&["not supported", "not found", "not available", "does not exist", "unsupported"]) {
        Fail::Model
    } else if any(&["rate limit", "quota", "usage limit", "429"]) {
        Fail::Quota
    } else if any(&["connection", "network", "dns", "timed out"]) {
        Fail::Net
    } else {
        Fail::Unreadable
    }
}

fn run(exe: &Path, args: &[String], input: &str, cwd: &Path, timeout: Duration) -> std::result::Result<(i32, String, String), Fail> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    for k in ["OPENAI_API_KEY", "CODEX_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "CODEX_THREAD_ID", "GEMINI_API_KEY"] {
        cmd.env_remove(k);
    }
    let mut child = cmd.spawn().map_err(|_| Fail::Missing)?;
    let mut stdin = child.stdin.take().ok_or(Fail::Missing)?;
    let input = input.to_owned();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let pipe = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut s);
            }
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    let out = pipe(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = pipe(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let start = Instant::now();
    let code = loop {
        if let Ok(Some(st)) = child.try_wait() {
            break st.code().unwrap_or(-1);
        }
        if start.elapsed() > timeout {
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .creation_flags(0x0800_0000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fail::Timeout);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let _ = feeder.join();
    Ok((code, out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}

fn cli(kind: &str, model: &str, schema: &V, prompt: &str, work: &Path) -> std::result::Result<V, Fail> {
    let exe = exe(kind).ok_or(Fail::Missing)?;
    let cwd = work.join("empty");
    std::fs::create_dir_all(&cwd).map_err(|_| Fail::Missing)?;
    let s = |v: &str| v.to_string();
    let (args, input) = match kind {
        "codex" => {
            let path = work.join("schema.json");
            write(&path, schema).map_err(|_| Fail::Missing)?;
            let mut a: Vec<String> = ["exec", "--ephemeral", "--ignore-user-config", "--ignore-rules", "--skip-git-repo-check", "-s", "read-only", "-c", "project_doc_max_bytes=0"].map(s).into();
            a.extend([s("-m"), s(model), s("--json"), s("--output-schema"), path.display().to_string(), s("-")]);
            (a, prompt.to_owned())
        }
        "claude" => (
            vec![s("-p"), s("--no-session-persistence"), s("--tools"), s(""), s("--model"), s(model), s("--output-format"), s("json"), s("--json-schema"), schema.to_string()],
            prompt.to_owned(),
        ),
        _ => {
            let mut a = vec![s("-p"), s("Follow the instructions on standard input. Reply with one JSON object only."), s("--output-format"), s("json")];
            if !model.is_empty() {
                a.extend([s("-m"), s(model)]);
            }
            (a, format!("{prompt}\n\nJSON schema:\n{schema}"))
        }
    };
    let (code, out, err) = run(&exe, &args, &input, &cwd, TIMEOUT)?;
    let result = match kind {
        "codex" => out
            .lines()
            .filter_map(|l| serde_json::from_str::<V>(l).ok())
            .filter(|e| e["type"] == "item.completed" && e["item"]["type"] == "agent_message")
            .filter_map(|e| e["item"]["text"].as_str().and_then(json_in))
            .last(),
        "claude" => serde_json::from_str::<V>(&out).ok().and_then(|v| {
            if v["is_error"] == true {
                return None;
            }
            v["structured_output"].as_object().map(|o| V::Object(o.clone())).or_else(|| v["result"].as_str().and_then(json_in))
        }),
        _ => serde_json::from_str::<V>(&out).ok().and_then(|v| v["response"].as_str().and_then(json_in)).or_else(|| json_in(&out)),
    };
    match result {
        Some(v) if code == 0 => Ok(v),
        _ => {
            *LAST_FAIL.lock().unwrap_or_else(|e| e.into_inner()) = reason(&out, &err);
            Err(classify(&format!("{out}\n{err}")))
        }
    }
}
/// Why the last CLI call failed, in the CLI's own words, for the "연결 확인" result only.
static LAST_FAIL: Mutex<String> = Mutex::new(String::new());
/// The CLI's last error message: a JSON `message`/`result` if there is one, else the last
/// stderr line. Cut short; it is shown on screen and never logged.
fn reason(out: &str, err: &str) -> String {
    let json = out.lines().rev().filter_map(|l| serde_json::from_str::<V>(l).ok()).find_map(|v| {
        [&v["error"]["message"], &v["message"], &v["result"]].into_iter().find_map(|m| m.as_str().map(str::to_owned))
    });
    let line = json.or_else(|| err.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned)).unwrap_or_default();
    line.chars().take(200).collect()
}

fn check_isolation(cfg: &V) -> Result<()> {
    let kind = cfg["kind"].as_str().unwrap_or("off");
    if isolated() && (kind != "api" || !cfg["url"].as_str().and_then(|u| u.strip_prefix("http://127.0.0.1:"))
        .and_then(|rest| rest.strip_suffix("/v1")).is_some_and(|port| port.parse::<u16>().is_ok())) {
        return Err("시험에서는 로컬 가짜 서버만 사용해요".into());
    }
    Ok(())
}

/// One AI call with the saved settings. `work` is a scratch folder for the CLI.
fn ask(root: &Path, cfg: &V, schema: &V, prompt: &str) -> std::result::Result<V, String> {
    let kind = cfg["kind"].as_str().unwrap_or("off");
    let work = root.join(".deskboard/ai");
    check_isolation(cfg)?;
    let started = Instant::now();
    let r = match kind {
        "api" => {
            let key = cred::get(CRED);
            api(cfg["url"].as_str().unwrap_or(""), key.as_deref(), &model(cfg), schema, prompt, TIMEOUT.as_millis() as i32)
        }
        "codex" | "claude" | "gemini" => cli(kind, &model(cfg), schema, prompt, &work),
        _ => return Err("AI 연결이 꺼져 있어요".into()),
    };
    // Kind, time and failure class only. Never prompt, memo text or keys.
    eprintln!("ai {kind} {}ms {}", started.elapsed().as_millis(), r.as_ref().map_or_else(|e| format!("{e:?}"), |_| "ok".into()));
    r.map_err(|e| e.say(kind))
}

// ---------- commands ----------

fn db(app: &AppHandle) -> &Mutex<Store> {
    app.state::<Mutex<Store>>().inner()
}
fn root(app: &AppHandle) -> Result<PathBuf> {
    Ok(db(app).lock().map_err(|_| ERR)?.root.clone())
}
fn view(root: &Path) -> V {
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
    tauri::async_runtime::spawn_blocking(move || {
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
            super::clock::wake(false);
            let _ = app.emit("ai_changed", ());
        }
        Ok(view(&root))
    })
    .await
    .map_err(|_| ERR.to_string())?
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
    tauri::async_runtime::spawn_blocking(move || {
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
    .map_err(|_| ERR.to_string())?
}

// ---------- week review (FR-72) ----------

/// 보낼 수 있는 메모의 줄인지. 메모 없는 일정은 그 글만 본다. 판에서 찾지 못한 메모는 보내지 않는다.
fn week_allowed(s: &mut Store, memo: &V, days: &[&str]) -> bool {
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
    tauri::async_runtime::spawn_blocking(move || {
        let (root, cfg, lines) = {
            let mut s = db(&app).lock().map_err(|_| ERR)?;
            let cfg = config(&s.root);
            if !ready(&cfg) {
                return Err("AI 연결이 꺼져 있어요".to_string());
            }
            let w = super::morning::summary(&s)["week"].clone();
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
                    if text.is_empty() || s.secret(&text, b"week") || !week_allowed(&mut s, &v["memo"], &days) {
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
    .map_err(|_| ERR.to_string())?
}

// ---------- tidy suggestions (FR-53, FR-55) ----------

static RUNNING: Mutex<Option<PathBuf>> = Mutex::new(None);

fn tidy_file(s: &Store) -> PathBuf {
    s.dir(&s.day).join("suggestions.json")
}
fn previous(s: &Store) -> Option<String> {
    let st = read(s.root.join(".deskboard/state.json")).ok()?;
    (st["day"] == s.day.as_str()).then(|| st["previous"].as_str().map(Into::into)).flatten()
}

// The scheduled minute belongs to the board day, which can cross midnight.
fn tidy_at(day: &str, boundary: i64, cfg: &V) -> Option<chrono::NaiveDateTime> {
    let minute = cfg["tidyMinute"].as_i64().unwrap_or(480);
    if !(0..1440).contains(&minute) { return None; }
    let start = day.parse::<chrono::NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?;
    Some(start + chrono::Duration::minutes(if minute < boundary { minute + 1440 } else { minute }))
}

// Store lock serializes the timer and button. An interrupted request stays manual-only.
fn reserve(path: &Path, day: &str, prev: &str, manual: bool) -> Result<bool> {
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
    let at = tidy_at(&s.day, super::clock::boundary(s), &cfg)?;
    if Local::now().naive_local() < at {
        return Local.from_local_datetime(&at).earliest().map(|t| t.timestamp());
    }
    if previous(s).is_some() {
        if let Err(e) = start_tidy(app, s, cfg, false) {
            let _ = app.emit("store_error", e);
        }
    }
    None
}

fn start_tidy(app: &AppHandle, s: &Store, cfg: V, manual: bool) -> Result<()> {
    if !ready(&cfg) { return Err("AI 연결을 먼저 확인해 주세요".into()); }
    let prev = previous(s).ok_or("정리할 이전 판이 없어요")?;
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
        super::clock::wake(false);
    });
    Ok(())
}

fn generate(app: &AppHandle, today: &str, prev: &str, cfg: &V) -> Result<()> {
    let (root, sent) = {
        let mut s = db(app).lock().map_err(|_| ERR)?;
        if s.day != today { return Ok(()); }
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

#[derive(Clone)]
struct Snapshot {
    board: V,
    docs: Vec<(String, V, String)>,
    slots: Option<V>,
    trashed: Vec<String>,
    created: Vec<String>,
    pasted: Option<String>,
}
fn undo_store() -> &'static Mutex<HashMap<String, Snapshot>> {
    static U: OnceLock<Mutex<HashMap<String, Snapshot>>> = OnceLock::new();
    U.get_or_init(Default::default)
}
fn slots_path(s: &Store) -> PathBuf {
    s.dir(&s.day).join("timetable.json")
}
fn slots_of(s: &Store) -> V {
    read(slots_path(s)).unwrap_or_else(|_| json!({"v":1,"day":s.day,"blocks":[]}))
}
fn add_slot(s: &Store, start: &str, end: &str, title: &str, memo: &str) -> Result<()> {
    let mut t = slots_of(s);
    t["blocks"].as_array_mut().ok_or(ERR)?.push(json!({
        "id":format!("s_{}", ulid::Ulid::new()),"start":start,"end":end,"title":title,"memo":memo,"alert":true}));
    write(&slots_path(s), &t)?;
    super::clock::wake(false);
    Ok(())
}
fn ensure(s: &mut Store, from: &str, id: &str) -> Result<()> {
    if s.item(id).is_err() {
        s.bring(from, Some(id))?;
    }
    s.item(id).map(|_| ())
}

fn apply_tidy(s: &mut Store, item: &V, from: &str) -> Result<Snapshot> {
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
        super::store::editable(&m)?;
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
            for id in &ids[1..] {
                s.trash(id, false)?;
                snap.trashed.push(id.clone());
            }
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

fn undo(s: &mut Store, mut snap: Snapshot) -> Result<()> {
    for id in snap.created.iter().chain(snap.pasted.iter()).chain(snap.docs.iter().map(|d| &d.0)) {
        super::store::editable(s.item(id)?)?;
    }
    if let Some(previous) = snap.board["memos"].as_array() {
        for m in s.items().iter().filter(|m| m["editLock"] == true) {
            if !previous.contains(m) { return Err(super::store::EDIT_LOCK.into()); }
        }
    }
    for id in &snap.created {
        let _ = s.trash(id, false);
        let _ = std::fs::remove_file(s.root.join("trash").join(format!("{id}.json")));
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
        let _ = std::fs::remove_file(s.root.join("trash").join(format!("{id}.json")));
    }
    for (id, blocks, md) in snap.docs {
        let now = s.memo(s.item(&id)?)?;
        s.save(&id, blocks, &md, now["md"].as_str().ok_or(ERR)?)?;
    }
    if let Some(t) = snap.slots {
        write(&slots_path(s), &t)?;
        super::clock::wake(false);
    }
    if let Some(id) = snap.pasted {
        s.patch(vec![json!({"id":id,"pasted":true})])?;
    }
    super::index::maintain(s, None);
    Ok(())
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

// ---------- split (FR-54) ----------

type SplitCache = Mutex<HashMap<String, (String, Vec<V>)>>;
fn split_cache() -> &'static SplitCache {
    static C: OnceLock<SplitCache> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn split_source(app: &AppHandle, s: &mut Store, id: &str) -> Result<V> {
    let source = s.item(id)?.clone();
    let m = s.for_ai(&source)?;
    if source["locked"] != true && m["locked"] == true {
        let _ = app.emit("memo_changed", &m);
    }
    super::store::editable(&m)?;
    if m["locked"] == true || m["kind"] != "text" || m["pinned"] == true || m["torn"].is_object() {
        return Err("이 메모는 AI에 보내지 않아요".into());
    }
    Ok(m)
}

#[tauri::command]
pub async fn ai_split(app: AppHandle, id: String) -> Result<Vec<V>> {
    tauri::async_runtime::spawn_blocking(move || {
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
        split_cache().lock().map_err(|_| ERR)?.insert(id, (super::store::hash(&md), parts.clone()));
        Ok(parts)
    })
    .await
    .map_err(|_| ERR.to_string())?
}

/// FR-69: 지난 메모에서 질문의 답 한 줄과 출처. 사용자가 누를 때만 부른다.
/// 후보는 기기 안 검색으로 추리고, 보낼 때마다 민감 정보 검사(FR-64)를 거친다.
#[tauri::command]
pub async fn ai_ask(app: AppHandle, question: String) -> Result<V> {
    tauri::async_runtime::spawn_blocking(move || {
        let q: String = question.trim().chars().take(200).collect();
        let terms = suggest::ask_terms(&q);
        if terms.is_empty() {
            return Ok(json!({"answer":null,"reason":"무엇을 찾을지 알 수 없어요"}));
        }
        // 질문도 AI로 가는 글이다(FR-64).
        if !sensitive::fingerprints_with(&q, b"question", &super::settings::words(&root(&app)?)).is_empty() {
            return Ok(json!({"answer":null,"reason":"질문에 민감한 정보가 있어 보내지 않았어요"}));
        }
        let (root, cfg, sent) = {
            let mut s = db(&app).lock().map_err(|_| ERR)?;
            let cfg = config(&s.root);
            if !ready(&cfg) {
                return Err("AI 연결이 꺼져 있어요".into());
            }
            let mut memos = vec![];
            for (id, day) in super::index::candidates(&s, &terms, suggest::ASK_MAX_MEMOS * 2)? {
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
    .map_err(|_| ERR.to_string())?
}

/// Accept the last split of `id`: new memos to the right of it, schedule parts on today's
/// timetable. The original memo stays. `op` = apply | undo.
#[tauri::command]
pub fn ai_split_apply(app: AppHandle, id: String, op: String) -> Result<Vec<String>> {
    let mut s = db(&app).lock().map_err(|_| ERR)?;
    super::store::editable(s.item(&id)?)?;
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
    if super::store::hash(current["md"].as_str().ok_or(ERR)?) != hash {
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

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn FR53_schedule_and_restart() {
        let day = "2026-12-18";
        let at = |t: &str| format!("{day}T{t}:00").parse::<chrono::NaiveDateTime>().unwrap();
        let cfg = json!({});
        assert_eq!(tidy_at(day, 240, &cfg), Some(at("08:00")));
        assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":-1})), None);
        assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":510})), Some(at("08:30")));
        assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":60})), Some(at("01:00") + chrono::Duration::days(1)));
        let path = std::env::temp_dir().join(format!("desk-tidy-{}.json", ulid::Ulid::new()));
        assert!(reserve(&path, day, "2026-12-17", false).unwrap());
        assert!(!reserve(&path, day, "2026-12-17", false).unwrap());
        assert!(reserve(&path, day, "2026-12-17", true).unwrap());
        write(&path, &json!({"closed":true,"items":[]})).unwrap();
        assert!(!reserve(&path, day, "2026-12-17", true).unwrap());
        assert_eq!(read(&path).unwrap()["closed"], false);
        std::fs::remove_file(path).unwrap();
    }

    /// A tiny fake OpenAI-compatible server. `plan` maps "endpoint" → (status, body).
    fn serve(plan: Vec<(&'static str, u16, String)>) -> (String, std::thread::JoinHandle<Vec<(String, V, Option<String>)>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let h = std::thread::spawn(move || {
            let mut seen = vec![];
            for (want, status, body) in plan {
                let (mut c, _) = l.accept().unwrap();
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let path = line.split(' ').nth(1).unwrap().to_string();
                let (mut len, mut auth) = (0, None);
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h == "\r\n" {
                        break;
                    }
                    let (k, v) = h.split_once(':').unwrap();
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.trim().parse().unwrap(),
                        "authorization" => auth = Some(v.trim().to_string()),
                        _ => {}
                    }
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                assert!(path.ends_with(want), "{path} != {want}");
                if path.ends_with("/models") {
                    assert!(line.starts_with("GET ") && b.is_empty());
                }
                seen.push((path, if b.is_empty() { V::Null } else { serde_json::from_slice(&b).unwrap() }, auth));
                write!(c, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            seen
        });
        (base, h)
    }
    #[test]
    fn FR52_model_lists() {
        let (base, seen) = serve(vec![("/v1/models", 200, json!({"data":[{"id":"org/model"},{"id":"org/model"},{"id":""},{"id":"b"}]}).to_string())]);
        assert_eq!(api_models(&format!("{base}/v1/"), Some("fake")).unwrap(), ["org/model","b"]);
        assert_eq!(seen.join().unwrap()[0].2.as_deref(), Some("Bearer fake"));
        let (base, seen) = serve(vec![("/v1/models", 401, String::new())]);
        assert!(matches!(api_models(&base,None), Err(Fail::Http(401))));
        assert!(seen.join().unwrap()[0].2.is_none());
        assert_eq!(cli_models("codex", r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"b","visibility":"hide"}]}"#).unwrap(), ["a"]);
        let out = r#"{"type":"other"}
{"type":"control_response","response":{"request_id":"models","subtype":"success","response":{"models":[{"value":"sonnet"}]}}}"#;
        assert_eq!(cli_models("claude",out).unwrap(), ["sonnet"]);
        assert!(cli_models("claude","{}").is_err());
    }

    fn answer() -> String {
        json!({"suggestions":[{"action":"pin","ids":["m_1"],"reason":"번호","title":null,"start":null,"end":null}]}).to_string()
    }

    #[test]
    fn FR51_responses_with_key_and_schema() {
        let out = json!({"output":[{"type":"message","content":[{"type":"output_text","text":answer()}]}]}).to_string();
        let (base, h) = serve(vec![("/v1/responses", 200, out)]);
        let v = api(&format!("{base}/v1/"), Some("dummy"), "qwen", &suggest::tidy_schema(), "프롬프트", 5000).unwrap();
        assert_eq!(v["suggestions"][0]["ids"][0], "m_1");
        let seen = h.join().unwrap();
        assert_eq!(seen[0].2.as_deref(), Some("Bearer dummy"));
        assert_eq!(seen[0].1["store"], false);
        assert_eq!(seen[0].1["input"], "프롬프트");
        assert_eq!(seen[0].1["text"]["format"]["type"], "json_schema");
    }
    #[test]
    fn FR51_chat_fallback_without_key_and_400_retry() {
        let chat = json!({"choices":[{"message":{"content":format!("```json\n{}\n```", answer())}}]}).to_string();
        let (base, h) = serve(vec![
            ("/v1/responses", 405, "{}".into()),
            ("/v1/chat/completions", 400, "{}".into()),
            ("/v1/chat/completions", 200, chat),
        ]);
        let v = api(&base, None, "m", &suggest::tidy_schema(), "p", 5000).unwrap();
        assert!(v["suggestions"].is_array());
        let seen = h.join().unwrap();
        assert!(seen.iter().all(|s| s.2.is_none()));
        assert!(seen[1].1["response_format"].is_object() && seen[2].1["response_format"].is_null());
    }
    #[test]
    fn FR51_errors_are_classified() {
        let (base, h) = serve(vec![("/v1/responses", 401, "{}".into())]);
        assert_eq!(api(&base, Some("bad"), "m", &json!({}), "p", 5000), Err(Fail::Http(401)));
        h.join().unwrap();
        let (base, h) = serve(vec![("/v1/responses", 200, "{\"output\":[]}".into())]);
        assert_eq!(api(&base, None, "m", &json!({}), "p", 5000), Err(Fail::Unreadable));
        h.join().unwrap();
        assert_eq!(api("http://127.0.0.1:1", None, "m", &json!({}), "p", 2000), Err(Fail::Net));
        assert_eq!(classify("Error: Not logged in · Please run /login"), Fail::Auth);
    }
    #[test]
    fn FR57_destination_words() {
        let d = |u: &str| destination(&json!({"kind":"api","url":u}));
        assert!(d("http://10.1.2.3:8000/v1").contains("사내"));
        assert!(d("http://llm-gw/v1").contains("사내"));
        assert!(d("https://api.openai.com/v1").contains("확인"));
        assert!(destination(&json!({"kind":"off"})).contains("나가지 않아요"));
        assert_eq!(host_of("https://user@Host.Example:8443/x"), Some("host.example".into()));
    }
    #[test]
    fn FR55_apply_and_undo_tidy() {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        write(&root.join(".deskboard/state.json"), &json!({"day":"2026-12-14"})).unwrap();
        let mut s = Store::open(root.clone()).unwrap();
        let a = s.create(json!({"x":0,"y":0}), "text", json!("번호 4120")).unwrap()["id"].as_str().unwrap().to_string();
        let b = s.create(json!({"x":0,"y":0}), "text", json!("")).unwrap()["id"].as_str().unwrap().to_string();
        s.save(&b, json!([{"type":"checkListItem","props":{"checked":true},"content":"끝"},{"type":"checkListItem","props":{"checked":false},"content":"남음"}]), "* [x] 끝\n* [ ] 남음", "").unwrap();
        let c = s.create(json!({"x":0,"y":0}), "text", json!("회의 1")).unwrap()["id"].as_str().unwrap().to_string();
        // `a` was written in the morning, so the "last hour" rule does not carry it.
        let p = s.path(s.item(&a).unwrap()).unwrap().with_extension("blocks.json");
        let mut doc = read(&p).unwrap();
        doc["edited"] = json!("2000-01-01T09:00:00+09:00");
        doc["created"] = doc["edited"].clone();
        doc["written"] = doc["edited"].clone();
        write(&p, &doc).unwrap();
        s.roll("2026-12-15", 0).unwrap();
        assert!(s.item(&a).is_err() && s.item(&b).is_ok());
        let snap = apply_tidy(&mut s, &json!({"action":"pin","ids":[a]}), "2026-12-14").unwrap();
        assert_eq!(s.item(&a).unwrap()["pinned"], true);
        undo(&mut s, snap).unwrap();
        assert!(s.item(&a).is_err());
        let snap = apply_tidy(&mut s, &json!({"action":"remove_checked","ids":[b]}), "2026-12-14").unwrap();
        assert_eq!(s.memo(s.item(&b).unwrap()).unwrap()["md"], "* [ ] 남음");
        undo(&mut s, snap).unwrap();
        assert_eq!(s.memo(s.item(&b).unwrap()).unwrap()["md"], "* [x] 끝\n* [ ] 남음");
        let snap = apply_tidy(&mut s, &json!({"action":"merge","ids":[c,a],"title":"합침"}), "2026-12-14").unwrap();
        assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "### 합침\n\n회의 1\n\n번호 4120\n");
        assert!(s.item(&a).is_err());
        undo(&mut s, snap).unwrap();
        assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "회의 1");
        let snap = apply_tidy(&mut s, &json!({"action":"to_timetable","ids":[c],"start":"09:00","end":"10:00","title":"회의"}), "2026-12-14").unwrap();
        assert_eq!(slots_of(&s)["blocks"][0]["memo"], c.as_str());
        undo(&mut s, snap).unwrap();
        assert_eq!(slots_of(&s)["blocks"], json!([]));
        // FR-71 묶음 제안: 어제 판에만 있던 메모도 가져와 한 묶음으로. 되돌리면 묶음도 가져온 메모도 사라진다.
        let snap = apply_tidy(&mut s, &json!({"action":"group","ids":[c,a],"title":"장비 구매"}), "2026-12-14").unwrap();
        let gid = s.item(&c).unwrap()["group"].clone();
        assert!(crate::core::layout::valid_group(gid.as_str().unwrap()));
        assert_eq!(s.item(&a).unwrap()["group"], gid);
        assert_eq!(s.board["groups"], json!([{"id":gid,"title":"장비 구매","color":"blue"}]));
        assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "회의 1", "내용은 그대로");
        undo(&mut s, snap).unwrap();
        assert!(s.item(&c).unwrap()["group"].is_null() && s.item(&a).is_err());
        assert_eq!(s.board["groups"], json!([]));
        s.patch(vec![json!({"id":b,"pinned":true})]).unwrap();
        for bad in [json!({"action":"remove_checked","ids":[b]}), json!({"action":"merge","ids":[c,b]})] {
            assert!(apply_tidy(&mut s,&bad,"2026-12-14").is_err());
        }
        let snap = apply_tidy(&mut s,&json!({"action":"merge","ids":[b,c]}),"2026-12-14").unwrap();
        assert_eq!(s.item(&b).unwrap()["pinned"],true);
        s.patch(vec![json!({"id":b,"locked":true})]).unwrap();
        undo(&mut s,snap).unwrap();
        assert_eq!(s.item(&b).unwrap()["lockedBy"],"user");
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Explicit smoke test. Only request model metadata, never send a prompt.
#[cfg(test)]
#[test]
#[ignore]
fn real_model_lists() {
    for kind in ["codex", "claude"] {
        let ids = installed_models(kind).unwrap();
        println!("{kind}: {} models", ids.len());
        assert!(!ids.is_empty());
    }
}

/// Real CLI calls with fake memos. Costs account usage: run by hand only.
/// `cargo test real_cli -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore]
fn real_cli() {
    let work = std::env::temp_dir().join(ulid::Ulid::new().to_string());
    let sent = vec![
        suggest::Sent { reference: false, id: "m_test1".into(), text: "자주 거는 번호\n총무팀 4120".into(), checked: false },
        suggest::Sent { reference: false, id: "m_test2".into(), text: "오늘 할 일\n* [x] 견적서 보내기\n* [ ] 단가표 확인".into(), checked: true },
    ];
    for kind in ["codex", "claude"] {
        let t = Instant::now();
        let exe = exe(kind);
        let r = cli(kind, &model(&json!({"kind":kind})), &suggest::tidy_schema(), &suggest::tidy_prompt(&sent), &work);
        let valid = r.as_ref().map(|v| suggest::validate_tidy(v, &sent));
        println!("{kind} found={} ms={} ok={} valid={:?}", exe.is_some(), t.elapsed().as_millis(), r.is_ok(), valid.as_ref().map(|v| v.iter().map(|s| s["action"].clone()).collect::<Vec<_>>()).map_err(|e| format!("{e:?}")));
    }
    let _ = std::fs::remove_dir_all(work);
}
