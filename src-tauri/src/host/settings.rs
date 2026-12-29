use super::{
    probe::Probe,
    store::{patient, read, write, Result, Store, ERR},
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
    shown(&s.root, &saved(&s.root))
}
/// 기본값에 저장된 값을 얹는다.
fn filled(file: &V) -> V {
    let mut v = json!({"boundary":240,"idle":5,"start":7,"end":19,"startup":true,"theme":"system","drag":"pan","hints":true,"morning":true,"dock":true,"autoUpdate":true,"aiBlock":[]});
    for k in KEYS {
        if !file[k].is_null() {
            v[k] = file[k].clone()
        }
    }
    if !v["aiBlock"].is_array() {
        v["aiBlock"] = json!([]);
    }
    v
}
/// 화면에 줄 설정. 값과 "못 읽음"을 한 번 읽은 같은 결과로 정한다.
fn shown(root: &Path, file: &Result<Option<V>>) -> V {
    let mut v = filled(file.as_ref().ok().and_then(Option::as_ref).unwrap_or(&V::Null));
    // 화면이 "규칙 없음"과 "규칙을 못 읽음"을 구분한다. 못 읽었으면 AI로 보내는 일이 모두 멈춰 있다.
    let lost = match file {
        Ok(None) => false,
        Ok(Some(f)) => words_in(f).is_err(),
        Err(_) => true,
    };
    if lost {
        v["aiBlockLost"] = json!(true);
    }
    v["root"] = json!(root);
    v
}
pub const RULES: &str = "AI 제외 글자를 읽을 수 없어 AI에 보내지 않았어요 · 설정의 AI 연결을 확인해 주세요";
const BUSY: &str = "설정 파일을 읽을 수 없어 저장하지 않았어요 · 잠시 뒤 다시 시도해 주세요";
/// 설정 파일. 아직 없으면(처음 설치) `Ok(None)`, 못 열면 오류, 열리지만 설정이 아니면 `Ok(Some(null))`.
fn saved(root: &Path) -> Result<Option<V>> {
    match patient(|| fs::read(root.join("settings.json"))) {
        Ok(b) => Ok(Some(serde_json::from_slice(&b).ok().filter(V::is_object).unwrap_or(V::Null))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(BUSY.into()),
    }
}
/// FR-64 사용자 규칙: 이 글자가 든 메모는 AI에 보내지 않는다.
/// 규칙이 없는 것과 읽지 못한 것은 다르다. 읽지 못했으면 오류이고, 부른 쪽은 AI에 보내지 않는다.
pub fn words(root: &Path) -> Result<Vec<String>> {
    saved(root).map_err(|_| RULES)?.map_or(Ok(vec![]), |v| words_in(&v))
}
fn words_in(v: &V) -> Result<Vec<String>> {
    if !v.is_object() {
        return Err(RULES.into());
    }
    if v["aiBlock"].is_null() {
        return Ok(vec![]);
    }
    Ok(v["aiBlock"]
        .as_array()
        .ok_or(RULES)?
        .iter()
        .filter_map(|w| w.as_str().map(|w| w.trim().to_owned()))
        .filter(|w| w.chars().count() >= 2)
        .collect())
}
/// 바뀐 항목을 저장한다. 파일은 한 번만 읽고 그 내용 위에 얹는다(#26). 못 읽으면 아무것도 바꾸지 않는다.
/// 읽기와 확인을 따로 하면 그 사이 잠겼다 풀린 파일을 기본값으로 덮어 제외 글자를 잃는다.
/// register: 자동 실행이 바뀔 때 Windows에 등록하는 일.
fn change(root: &Path, patch: &V, register: impl FnOnce(bool) -> Result<()>) -> Result<V> {
    let file = saved(root)?;
    let before = filled(file.as_ref().unwrap_or(&V::Null));
    let mut v = merge(before.clone(), patch)?;
    let on = v["startup"].as_bool().ok_or(ERR)?;
    if before["startup"] != on {
        register(on)?
    }
    // 깨진 파일은 옆에 남겨 두고 새로 쓴다. 글자는 손으로 옮겨 적을 수 있다.
    if file == Some(V::Null) {
        let file = root.join("settings.json");
        fs::copy(&file, root.join(format!("settings.broken-{}.json", ulid::Ulid::new()))).map_err(|_| ERR)?;
    }
    if patch["aiBlock"].is_null() && file.is_some_and(|f| words_in(&f).is_err()) {
        // 다른 설정만 바꿨다. 글자를 다시 정할 때까지 "못 읽음"으로 둔다.
        v["aiBlock"] = json!(false);
    }
    write(&root.join("settings.json"), &v)?;
    Ok(v)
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
    publish(app, current(s))
}
fn publish(app: &AppHandle, values: V) {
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
        let file = change(&s.root, &patch, |on| if app.state::<Probe>().0.is_none() { startup(on) } else { Ok(()) })?;
        // 방금 쓴 값을 그대로 알린다. 다시 읽다가 잠겨 기본값을 알리지 않게 한다.
        let values = shown(&s.root, &Ok(Some(file)));
        publish(&app, values.clone());
        return Ok(values);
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
        super::backup::clear(&root)?;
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
    fn FR64_unreadable_rules_are_not_an_empty_list() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let s = Store::open(root.clone()).unwrap();
        let none = |_: bool| Ok(());
        let file = root.join("settings.json");
        // 처음 설치, 비워 둔 목록, 목록이 생기기 전의 설정은 규칙이 없는 것이다.
        assert_eq!(words(&root), Ok(vec![]));
        for v in [json!({"aiBlock":[]}), json!({"idle":5})] {
            write(&file, &v).unwrap();
            assert_eq!(words(&root), Ok(vec![]));
        }
        let mut full = merge(base(), &json!({"aiBlock":["bluebird"]})).unwrap();
        write(&file, &full).unwrap();
        // 다른 프로그램이 잡고 있으면 보내지도, 기본값으로 덮어쓰지도 않는다.
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert_eq!(words(&root), Err(RULES.into()));
        assert_eq!(current(&s)["aiBlockLost"], true);
        assert!(change(&root, &json!({"idle":0}), none).is_err());
        drop(held);
        assert_eq!(words(&root), Ok(vec!["bluebird".into()]));
        assert!(current(&s).get("aiBlockLost").is_none());
        // 깨진 파일: 다른 설정은 바꿀 수 있지만 글자를 다시 정할 때까지 막혀 있다. 원래 파일은 남는다.
        fs::write(&file, r#"{"aiBlock":["bluebird""#).unwrap();
        assert!(words(&root).is_err());
        change(&root, &json!({"idle":0}), none).unwrap();
        assert_eq!(current(&s)["idle"], 0);
        assert!(words(&root).is_err());
        change(&root, &json!({"theme":"dark"}), none).unwrap();
        assert!(words(&root).is_err());
        let kept = fs::read_dir(&root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.broken-")).count();
        assert_eq!(kept, 1);
        change(&root, &json!({"aiBlock":["bluebird"]}), none).unwrap();
        assert_eq!(words(&root), Ok(vec!["bluebird".into()]));
        full["idle"] = json!(0);
        full["theme"] = json!("dark");
        assert_eq!(current(&s)["idle"], full["idle"]);
        assert!(current(&s).get("aiBlockLost").is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR64_saving_one_setting_while_the_file_is_held_keeps_the_others() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let file = root.join("settings.json");
        let none = |_: bool| Ok(());
        // 처음 설치: 파일이 없으면 기본값에서 시작한다.
        assert_eq!(change(&root, &json!({"hints":true}), none).unwrap()["idle"], 5);
        let mut want = json!({"boundary":300,"idle":13,"start":8,"end":20,"startup":true,"theme":"dark","drag":"select","hints":true,"morning":false,"dock":false,"autoUpdate":false,"aiBlock":["bluebird"]});
        write(&file, &want).unwrap();
        let hold = || fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let release = |f: fs::File, ms| {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                drop(f)
            })
        };
        for ms in [50, 100] {
            // 잠깐 잡힌 동안 읽어도 기본값으로 보지 않는다.
            let t = release(hold(), ms);
            let seen = current(&s);
            t.join().unwrap();
            assert_eq!((&seen["idle"], &seen["aiBlock"], seen.get("aiBlockLost")), (&json!(13), &want["aiBlock"], None), "{ms}ms");
            // 저장하기 전부터, 또는 읽은 뒤 쓰기 직전부터 잠깐 잡혔다 풀리면 바꾼 것만 바뀐다.
            want["hints"] = json!(ms == 100);
            let t = release(hold(), ms);
            change(&root, &json!({"hints":want["hints"]}), none).unwrap();
            t.join().unwrap();
            assert_eq!(read(&file).unwrap(), want, "{ms}ms before");
            want["startup"] = json!(ms == 100);
            let mut t = None;
            change(&root, &json!({"startup":want["startup"]}), |_| Ok(t = Some(release(hold(), ms)))).unwrap();
            t.unwrap().join().unwrap();
            assert_eq!(read(&file).unwrap(), want, "{ms}ms between");
        }
        // 계속 잡혀 있으면 저장하지 못했다고 알리고 파일은 그대로다. 그동안은 제외 글자를 못 읽었다고 한다.
        let held = hold();
        assert!(change(&root, &json!({"hints":false}), none).is_err());
        assert_eq!(current(&s)["aiBlockLost"], true);
        drop(held);
        let mut held = None;
        assert!(change(&root, &json!({"startup":false}), |_| Ok(held = Some(hold()))).is_err());
        assert!(held.take().is_some());
        assert_eq!(read(&file).unwrap(), want);
        // 제외 글자가 살아 있어 그 글자가 든 메모와 질문은 보내지 않는다.
        let m = s.create(json!({"x":0,"y":0}), "text", json!("bluebird 일정")).unwrap();
        assert_eq!(s.for_ai(&m).unwrap()["locked"], true);
        assert!(s.secret("bluebird 언제", b"question").unwrap());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR64_partial_save_validates_result() {
        assert!(merge(base(), &json!({"start":20})).is_err());
        assert!(merge(base(), &json!({"aiBlock":["x"]})).is_err());
        assert!(merge(base(), &json!({"theme":"blue"})).is_err());
        assert!(merge(base(), &json!({"unknown":1})).unwrap().get("unknown").is_none());
    }
}
