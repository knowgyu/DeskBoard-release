//! Winder-style release checks. Only the bundled installer name is accepted.
//! Never trust an on-disk pending file to choose what to execute.
use super::{
    net,
    store::{atomic, Result, ERR},
};
use crate::core::update::{checksum, due, verified, version, FILE};
use chrono::{Local, Timelike};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/knowgyu/DeskBoard-release/releases";
const API: &str = "https://api.github.com/repos/knowgyu/DeskBoard-release/releases/latest";
const LIMIT: usize = 64 << 20;
const NETWORK: &str = "GitHub에서 업데이트를 확인할 수 없어요. 네트워크를 확인해 주세요.";
const INVALID: &str = "업데이트 파일을 검증할 수 없어요. 다시 확인해 주세요.";

type Response = Result<(u32, Vec<u8>)>;
type Fetch<'a> = dyn Fn(&str, usize) -> Response + 'a;

fn guarded_get(
    allowed: impl FnOnce() -> bool,
    send: &Fetch<'_>,
    url: &str,
    limit: usize,
) -> Response {
    if !allowed() {
        return Err("자동 확인을 중단했어요.".into());
    }
    send(url, limit)
}

fn send(url: &str, limit: usize) -> Response {
    net::public_get(url, limit).map_err(|_| NETWORK.to_owned())
}

fn get(fetch: &Fetch<'_>, url: &str, limit: usize) -> Result<Vec<u8>> {
    let (status, bytes) = fetch(url, limit)?;
    if status == 200 {
        return Ok(bytes);
    }
    if (300..400).contains(&status) {
        let target = std::str::from_utf8(&bytes).map_err(|_| NETWORK)?;
        if target.starts_with("https://release-assets.githubusercontent.com/")
            || target.starts_with("https://objects.githubusercontent.com/")
        {
            if let (200, data) = fetch(target, limit)? {
                return Ok(data);
            }
        }
    }
    Err(NETWORK.into())
}

fn latest(fetch: &Fetch<'_>) -> Result<String> {
    if let Ok((301 | 302 | 307 | 308, bytes)) = fetch(&format!("{RELEASES}/latest"), 4096) {
        if let Some(v) = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|url| url.strip_prefix(&format!("{RELEASES}/tag/v")))
            .filter(|v| version(v).is_some())
        {
            return Ok(v.to_owned());
        }
    }
    let release: Value =
        serde_json::from_slice(&get(fetch, API, 256 << 10)?).map_err(|_| NETWORK)?;
    release["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .filter(|v| version(v).is_some())
        .map(str::to_owned)
        .ok_or_else(|| NETWORK.into())
}

struct Pending {
    tag: String,
    hash: String,
}

fn stage(
    dir: &Path,
    tag: String,
    download: impl Fn(&str, usize) -> Result<Vec<u8>>,
) -> Result<Option<Pending>> {
    if version(&tag).ok_or(INVALID)? <= version(CURRENT).ok_or(INVALID)? {
        return Ok(None);
    }
    let url = format!("{RELEASES}/download/v{tag}/{FILE}");
    let manifest = download(&format!("{url}.sha256"), 4096)?;
    let hash = checksum(std::str::from_utf8(&manifest).map_err(|_| INVALID)?).ok_or(INVALID)?;
    let path = dir.join(FILE);
    if !valid_file(&path, hash) {
        let bytes = download(&url, LIMIT)?;
        if !verified(&bytes, hash) {
            return Err(INVALID.into());
        }
        atomic(&path, &bytes)?;
    }
    Ok(Some(Pending {
        tag,
        hash: hash.to_owned(),
    }))
}

fn valid_file(path: &Path, hash: &str) -> bool {
    let mut buf = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut buf))
        .is_ok_and(|size| size <= LIMIT && verified(&buf, hash))
}

pub struct Updates {
    dir: Option<PathBuf>,
    enabled: bool,
    last: Option<i64>,
    busy: bool,
    pending: Option<Pending>,
    message: String,
}

impl Updates {
    pub fn init(app: &AppHandle, custom: bool, enabled: bool) {
        let dir = if custom {
            None
        } else {
            app.path()
                .app_local_data_dir()
                .ok()
                .map(|p| p.join("updates"))
        };
        let last = dir
            .as_ref()
            .and_then(|d| fs::read_to_string(d.join("last-check")).ok()?.parse().ok());
        app.manage(Mutex::new(Self {
            dir,
            enabled,
            last,
            busy: false,
            pending: None,
            message: String::new(),
        }));
    }

    fn view(&self) -> Value {
        json!({"version":CURRENT,"busy":self.busy,"ready":self.pending.as_ref().map(|p| &p.tag),"message":self.message})
    }
}

pub fn enable(app: &AppHandle, enabled: bool) {
    if let Ok(mut state) = app.state::<Mutex<Updates>>().lock() {
        state.enabled = enabled;
    }
}

pub fn check(app: &AppHandle, manual: bool) -> Result<Value> {
    let state = app.state::<Mutex<Updates>>();
    let mut u = state.lock().map_err(|_| ERR)?;
    let now = Local::now();
    if u.busy || (!manual && !due(u.enabled, u.last, now.timestamp(), now.hour())) {
        return Ok(u.view());
    }
    let dir = u
        .dir
        .clone()
        .ok_or("테스트 환경에서는 업데이트를 확인하지 않아요.")?;
    u.busy = true;
    u.last = Some(now.timestamp());
    u.message.clear();
    let view = u.view();
    let _ = app.emit("update_status", &view);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = atomic(
            &dir.join("last-check"),
            now.timestamp().to_string().as_bytes(),
        );
        let state = app.state::<Mutex<Updates>>();
        let fetch = |url: &str, limit| {
            guarded_get(
                || manual || state.lock().is_ok_and(|u| u.enabled),
                &send,
                url,
                limit,
            )
        };
        let result =
            latest(&fetch).and_then(|tag| stage(&dir, tag, |url, limit| get(&fetch, url, limit)));
        let mut u = state.lock().unwrap_or_else(|e| e.into_inner());
        u.busy = false;
        match result {
            Ok(pending) => {
                if pending.is_none() {
                    let _ = fs::remove_file(dir.join(FILE));
                    u.message = "최신 버전이에요.".into();
                }
                u.pending = pending;
            }
            Err(e) => u.message = e,
        }
        let _ = app.emit("update_status", u.view());
    });
    Ok(view)
}

#[tauri::command]
pub fn update_status(app: AppHandle, manual: bool) -> Result<Value> {
    if manual {
        return check(&app, true);
    }
    Ok(app
        .state::<Mutex<Updates>>()
        .lock()
        .map_err(|_| ERR)?
        .view())
}

#[tauri::command]
pub async fn install_update(app: AppHandle, expected: String) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<Updates>>();
        let mut u = state.lock().map_err(|_| ERR)?;
        if u.busy {
            return Err("업데이트를 확인하고 있어요.".into());
        }
        let pending = u
            .pending
            .as_ref()
            .filter(|p| p.tag == expected)
            .ok_or("설치할 버전이 바뀌었어요. 버전을 다시 확인해 주세요.")?;
        let path = u.dir.as_ref().ok_or(INVALID)?.join(FILE);
        // Prevent replacement or writes between the last verification and process creation.
        let guard = fs::OpenOptions::new().read(true).share_mode(1).open(&path);
        if guard.is_err() || !valid_file(&path, &pending.hash) {
            u.pending = None;
            u.message = INVALID.into();
            let _ = app.emit("update_status", u.view());
            return Err(INVALID.into());
        }
        // 설치 파일이 앱을 닫기 전에 쓰던 글을 저장한다.
        super::leave::settle(&app);
        Command::new(&path)
            .args(["/P", "/UPDATE", "/R"])
            .spawn()
            .map_err(|_| "설치 파일을 실행할 수 없어요.")?;
        u.busy = true;
        drop(u);
        app.exit(0);
        Ok(())
    })
    .await
    .map_err(|_| ERR.to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    #[allow(non_snake_case)]
    fn Q31_stage_rejects_corruption_and_reuses_verified_file() {
        let dir = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        assert!(stage(&dir, CURRENT.into(), |_, _| panic!())
            .unwrap()
            .is_none());
        let manifest = format!("{:x}  {FILE}", Sha256::digest(b"fixture"));
        let get = |url: &str, _| {
            assert!(url.starts_with(&format!("{RELEASES}/download/v99.0.0/{FILE}")));
            Ok(if url.ends_with(".sha256") {
                manifest.as_bytes().to_vec()
            } else {
                b"fixture".to_vec()
            })
        };
        assert!(stage(
            &dir,
            "99.0.0".into(),
            |url, n| if url.ends_with(".sha256") {
                get(url, n)
            } else {
                Ok(vec![1])
            }
        )
        .is_err());
        assert!(!dir.join(FILE).exists());
        let pending = stage(&dir, "99.0.0".into(), get).unwrap().unwrap();
        assert!(valid_file(&dir.join(FILE), &pending.hash));
        stage(&dir, "99.0.0".into(), |url, n| {
            assert!(url.ends_with(".sha256"));
            get(url, n)
        })
        .unwrap();
        fs::write(dir.join(FILE), b"changed").unwrap();
        assert!(!valid_file(&dir.join(FILE), &pending.hash));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[allow(non_snake_case)]
    fn Q31_cancel_before_first_request_fallback_and_redirect() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let allowed = Cell::new(false);
        let send = |_: &str, _: usize| {
            calls.set(calls.get() + 1);
            allowed.set(false);
            Ok((
                302,
                b"https://release-assets.githubusercontent.com/file".to_vec(),
            ))
        };
        let fetch = |url: &str, limit| guarded_get(|| allowed.get(), &send, url, limit);
        assert!(latest(&fetch).is_err());
        assert_eq!(calls.get(), 0);
        allowed.set(true);
        assert!(latest(&fetch).is_err());
        assert_eq!(calls.get(), 1);
        allowed.set(true);
        assert!(get(&fetch, "https://github.com/file", LIMIT).is_err());
        assert_eq!(calls.get(), 2);
    }

    #[test]
    #[ignore]
    fn public_release_smoke() {
        let tag = latest(&send).unwrap();
        let url = format!("{RELEASES}/download/v{tag}/{FILE}");
        let manifest = get(&send, &format!("{url}.sha256"), 4096).unwrap();
        let hash = checksum(std::str::from_utf8(&manifest).unwrap()).unwrap();
        assert!(verified(&get(&send, &url, LIMIT).unwrap(), hash));
        println!("verified {tag}");
    }
}
