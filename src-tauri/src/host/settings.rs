use super::{
    probe::Probe,
    store::{read, write, Result, Store, ERR},
};
use serde_json::{json, Value as V};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, Manager};
fn pointer(app: &AppHandle) -> Result<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| ERR)?
        .join("data-location.json"))
}
pub fn root(app: &AppHandle, default: PathBuf) -> Result<PathBuf> {
    let p = pointer(app)?;
    if !p.exists() {
        return Ok(default);
    }
    let target = PathBuf::from(read(p)?["root"].as_str().ok_or(ERR)?);
    if !target.join(".deskboard/state.json").exists() {
        return Err("데이터 폴더를 찾을 수 없어요".into());
    }
    Ok(target)
}
pub fn current(s: &Store) -> V {
    let mut v = json!({"boundary":240,"idle":5,"start":7,"end":19,"startup":true,"theme":"system","drag":"pan","hints":true,"morning":true,"dock":true,"autoUpdate":true,"aiBlock":[]});
    if let Ok(saved) = read(s.root.join("settings.json")) {
        for k in KEYS {
            if !saved[k].is_null() {
                v[k] = saved[k].clone()
            }
        }
    }
    v["root"] = json!(s.root);
    v
}
/// FR-64 사용자 규칙: 이 글자가 든 메모는 AI에 보내지 않는다.
pub fn words(root: &Path) -> Vec<String> {
    read(root.join("settings.json"))
        .ok()
        .and_then(|v| v["aiBlock"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|w| w.as_str().map(|w| w.trim().to_owned()))
        .filter(|w| w.chars().count() >= 2)
        .collect()
}
fn valid_words(v: &V) -> bool {
    v.is_null()
        || v.as_array().is_some_and(|a| {
            a.len() <= 50
                && a.iter().all(|w| w.as_str().is_some_and(|w| (2..=60).contains(&w.trim().chars().count())))
        })
}
pub fn startup(active: bool) -> Result<()> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|_| ERR)?;
    if active {
        let exe = std::env::current_exe().map_err(|_| ERR)?;
        key.set_value("DeskBoard", &format!("\"{}\"", exe.display()))
            .map_err(|_| ERR)?;
    } else if let Err(e) = key.delete_value("DeskBoard") {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(ERR.into());
        }
    }
    Ok(())
}
const KEYS: [&str; 12] = ["boundary", "idle", "start", "end", "startup", "theme", "drag", "hints", "morning", "dock", "autoUpdate", "aiBlock"];
/// 바뀐 항목만 최신 설정 위에 얹고, 합친 결과 전체를 검사한다.
/// 설정 화면의 여러 부분이 각자 예전 사본을 들고 있어도 서로의 값을 되돌리지 않는다(#2).
fn merge(mut v: V, patch: &V) -> Result<V> {
    for k in KEYS {
        if let Some(x) = patch.get(k) {
            v[k] = x.clone()
        }
    }
    v.as_object_mut().ok_or(ERR)?.retain(|k, _| KEYS.contains(&k.as_str()));
    {
        let n = |k: &str| v[k].as_u64().unwrap_or(u64::MAX);
        if n("boundary") >= 1440
            || n("idle") > 1440
            || n("start") >= n("end")
            || n("end") > 24
            || !matches!(v["theme"].as_str(), Some("light" | "dark" | "system"))
            || !matches!(v["drag"].as_str(), None | Some("pan" | "select"))
            || !(v["hints"].is_null() || v["hints"].is_boolean())
            || !(v["morning"].is_null() || v["morning"].is_boolean())
            || !(v["dock"].is_null() || v["dock"].is_boolean())
            || !(v["autoUpdate"].is_null() || v["autoUpdate"].is_boolean())
            || !valid_words(&v["aiBlock"])
            || !v["startup"].is_boolean()
        {
            return Err(ERR.into());
        }
    }
    Ok(v)
}
pub fn sync_preferences(app: &AppHandle, s: &Store) {
    let values = current(s);
    super::update::enable(app, values["autoUpdate"] == true);
    if app.state::<Probe>().0.is_none() || std::env::var_os("DESK_TEST_CURSOR").is_some() {
        super::dock::enable(app, values["dock"] == true);
    }
    super::clock::wake(false);
    let _ = app.emit("preferences", values);
}

#[tauri::command]
pub fn preferences(app: AppHandle, db: crate::commands::Db, value: Option<V>) -> Result<V> {
    let s = db.lock().map_err(|_| ERR)?;
    if let Some(patch) = value {
        let before = current(&s);
        let v = merge(before.clone(), &patch)?;
        let on = v["startup"].as_bool().ok_or(ERR)?;
        if app.state::<Probe>().0.is_none() && before["startup"] != on {
            startup(on)?
        }
        write(&s.root.join("settings.json"), &v)?;
        sync_preferences(&app, &s);
    }
    Ok(current(&s))
}
fn copy(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst).map_err(|_| ERR)?;
    for item in fs::read_dir(src).map_err(|_| ERR)? {
        let item = item.map_err(|_| ERR)?;
        let ty = item.file_type().map_err(|_| ERR)?;
        let to = dst.join(item.file_name());
        if ty.is_dir() {
            copy(&item.path(), &to)?
        } else if ty.is_file() {
            fs::copy(item.path(), to).map_err(|_| ERR)?;
        } else {
            return Err(ERR.into());
        }
    }
    Ok(())
}
fn relocate(s: &mut Store, to: &Path, config: &Path) -> Result<()> {
    let from = s.root.canonicalize().map_err(|_| ERR)?;
    let dest = to.canonicalize().map_err(|_| ERR)?;
    if dest.starts_with(&from) || dest.read_dir().map_err(|_| ERR)?.next().is_some() {
        return Err("빈 폴더를 골라 주세요".into());
    }
    let parts = ["days", "trash", "백업", "settings.json", "ai.json", ".deskboard"];
    for name in parts {
        let p = from.join(name);
        if !p.exists() {
            continue;
        }
        if p.is_symlink() {
            return Err(ERR.into());
        }
        if p.is_dir() {
            if name == ".deskboard" {
                for f in ["state.json", "window.json", "unsaved.json"] {
                    if p.join(f).is_file() {
                        write(&to.join(name).join(f), &read(p.join(f))?)?
                    }
                }
            } else {
                copy(&p, &to.join(name))?
            }
        } else {
            fs::copy(p, to.join(name)).map_err(|_| ERR)?;
        }
    }
    let check = Store::open(to.to_owned())?;
    if check.board != s.board {
        return Err(ERR.into());
    }
    write(config, &json!({"root":to}))?;
    *s = check;
    for part in ["days", "trash", "백업"] {
        let path = from.join(part);
        if path.is_dir() {
            fs::remove_dir_all(path).map_err(|_| ERR)?
        }
    }
    for file in [
        "settings.json",
        "ai.json",
        ".deskboard/index.sqlite",
        ".deskboard/search.sqlite",
        ".deskboard/search-2.sqlite",
        ".deskboard/state.json",
        ".deskboard/window.json",
        ".deskboard/unsaved.json",
    ] {
        if from.join(file).is_file() {
            fs::remove_file(from.join(file)).map_err(|_| ERR)?
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn change_folder(app: AppHandle, db: crate::commands::Db<'_>) -> Result<V> {
    if app.state::<Probe>().0.is_some() {
        return Err("시험 폴더에서는 변경할 수 없어요".into());
    }
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    // 색인과 백업이 파일을 읽는 동안에는 폴더를 옮길 수 없다.
    let _still = super::index::still();
    if folder.is_some() {
        let root = db.lock().map_err(|_| ERR)?.root.clone();
        super::backup::finish(&root)?;
    }
    let mut s = db.lock().map_err(|_| ERR)?;
    if let Some(f) = folder {
        relocate(&mut s, f.path(), &pointer(&app)?)?;
        super::dock::moved(&app, &s.root);
    }
    Ok(current(&s))
}
#[test]
#[allow(non_snake_case)]
fn FR60_move_and_reject_overlap() {
    let temp = std::env::temp_dir().join(ulid::Ulid::new().to_string());
    let mut s = Store::open(temp.join("src")).unwrap();
    let id = s
        .create(json!({"x":0,"y":0}), "text", json!("파일 이동"))
        .unwrap()["id"]
        .clone();
    let config = temp.join("pointer.json");
    assert!(relocate(&mut s, &temp.join("src/days"), &config).is_err());
    let dest = temp.join("new");
    fs::create_dir_all(&dest).unwrap();
    relocate(&mut s, &dest, &config).unwrap();
    assert_eq!(s.load(None).unwrap()["memos"][0]["id"], id);
    assert!(!temp.join("src/days").exists());
    fs::remove_dir_all(temp).unwrap();
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    fn base() -> V {
        json!({"boundary":240,"idle":10,"start":7,"end":19,"startup":true,"theme":"dark","drag":"pan","hints":true,"morning":false,"aiBlock":[],"root":"x"})
    }
    #[test]
    fn FR64_partial_save_keeps_other_settings() {
        let v = merge(base(), &json!({"aiBlock":["corp-vault"]})).unwrap();
        assert_eq!(v["idle"], 10);
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["morning"], false);
        assert_eq!(v["aiBlock"], json!(["corp-vault"]));
        assert!(v.get("root").is_none());
        let v = merge(v, &json!({"idle":0})).unwrap();
        assert_eq!(v["aiBlock"], json!(["corp-vault"]));
        assert_eq!(v["idle"], 0);
    }
    #[test]
    fn FR64_partial_save_validates_result() {
        assert!(merge(base(), &json!({"start":20})).is_err());
        assert!(merge(base(), &json!({"aiBlock":["x"]})).is_err());
        assert!(merge(base(), &json!({"theme":"blue"})).is_err());
        assert!(merge(base(), &json!({"unknown":1})).unwrap().get("unknown").is_none());
    }
}
