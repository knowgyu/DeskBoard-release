//! 이미 로그인된 공식 CLI(FR-51 ②③). 토큰은 읽지 않는다.
use super::{
    api::{json_in, model_ids},
    fail::Fail,
    TIMEOUT,
};
use crate::host::store::write;
use serde_json::Value as V;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) const CODEX_FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
pub(super) fn on_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|d| names.iter().map(|n| d.join(n)).find(|p| p.is_file()))
}

pub(super) fn codex_exe() -> Option<PathBuf> {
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

pub(super) fn version(s: &str) -> Vec<u64> {
    s.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Claude desktop keeps its Claude Code download under `Claude-Data` (claude.ai sign-in) or
/// `Claude-3p` (company gateway). Store (MSIX) installs may keep them in the package's LocalCache.
pub(super) fn claude_roots() -> Vec<PathBuf> {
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

pub(super) fn claude_exe() -> Option<PathBuf> {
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

pub(super) fn gemini_exe() -> Option<PathBuf> {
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

pub(super) fn classify(s: &str) -> Fail {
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

pub(super) fn run(exe: &Path, args: &[String], input: &str, cwd: &Path, timeout: Duration) -> std::result::Result<(i32, String, String), Fail> {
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

pub(super) fn cli(kind: &str, model: &str, schema: &V, prompt: &str, work: &Path) -> std::result::Result<V, Fail> {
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
            .next_back(),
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
pub(super) static LAST_FAIL: Mutex<String> = Mutex::new(String::new());

/// The CLI's last error message: a JSON `message`/`result` if there is one, else the last
/// stderr line. Cut short; it is shown on screen and never logged.
pub(super) fn reason(out: &str, err: &str) -> String {
    let json = out.lines().rev().filter_map(|l| serde_json::from_str::<V>(l).ok()).find_map(|v| {
        [&v["error"]["message"], &v["message"], &v["result"]].into_iter().find_map(|m| m.as_str().map(str::to_owned))
    });
    let line = json.or_else(|| err.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned)).unwrap_or_default();
    line.chars().take(200).collect()
}

pub(super) fn cli_models(kind: &str, out: &str) -> std::result::Result<Vec<String>, Fail> {
    if kind == "codex" {
        let v: V = serde_json::from_str(out).map_err(|_| Fail::Unreadable)?;
        return model_ids(&v["models"], "slug");
    }
    let v = out.lines().filter_map(|line| serde_json::from_str::<V>(line).ok())
        .find(|v| v["type"] == "control_response" && v["response"]["request_id"] == "models"
            && v["response"]["subtype"] == "success").ok_or(Fail::Unreadable)?;
    model_ids(&v["response"]["response"]["models"], "value")
}

pub(super) fn installed_models(kind: &str) -> std::result::Result<Vec<String>, Fail> {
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
