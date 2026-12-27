//! 하루 백업(FR-24, FR-62). 하루를 넘길 때는 무엇을 담을지만 적어 두고(`plan`), 압축은 뒤에서 한다(`later`).
//!
//! 담을 것은 넘기는 순간의 모습이어야 한다. 압축이 끝나기 전에 바뀌거나 지워지는 파일은
//! 그 직전 모습을 `.deskboard/backup/old`에 남긴다(`keep`). 앱은 파일을 고쳐 쓰지 않고 늘 새 파일로 바꿔 넣으므로
//! 하드링크 하나면 된다. 압축 도중 꺼지면 목록이 남아 있어 다음에 켤 때 이어서 한다.
use super::store::{patient, write, Result, ERR};
use crate::core::layout::valid_day;
use serde_json::{json, Value as V};
use std::{
    fs,
    io::{self, ErrorKind::NotFound, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    },
};
use tauri::Emitter;
use zip::{write::SimpleFileOptions, ZipWriter};

/// 아직 압축하지 못한 백업이 있는 데이터 폴더.
static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// 압축은 한 번에 하나만 한다.
static PACKING: Mutex<()> = Mutex::new(());

fn waiting() -> MutexGuard<'static, Vec<PathBuf>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(root: &Path) -> PathBuf {
    root.join(".deskboard/backup")
}
fn list(root: &Path) -> PathBuf {
    dir(root).join("list.json")
}
/// 적어 둔 백업 목록. 없는 것, 지금 못 여는 것, 깨진 것은 다르다.
/// 없을 때만 할 일이 없는 것이고, 나머지는 압축하기 전 사본을 지우면 안 된다.
enum Todo {
    None,
    Ready(String, Vec<String>),
    /// 잠깐 못 연다(백신, 동기화). 다시 하면 된다.
    Busy,
    Broken,
}
fn todo(root: &Path) -> Todo {
    let bytes = match patient(|| fs::read(list(root))) {
        Ok(b) => b,
        Err(e) if e.kind() == NotFound => return Todo::None,
        Err(_) => return Todo::Busy,
    };
    let v: V = serde_json::from_slice(&bytes).unwrap_or_default();
    let files = v["files"].as_array().and_then(|a| a.iter().map(|f| f.as_str().map(String::from)).collect::<Option<Vec<_>>>());
    match (v["name"].as_str().filter(|n| valid_day(n)), files) {
        (Some(name), Some(files)) => Todo::Ready(name.into(), files),
        _ => Todo::Broken,
    }
}
const BROKEN: &str = "백업 목록이 깨져 백업을 만들지 못했어요 · 압축하지 못한 사본은 데이터 폴더의 .deskboard에 남겨 두었어요";
/// 목록이 깨진 백업은 사본째 옆으로 옮겨 둔다. 지우지 않고, 다음 백업도 막지 않는다.
fn aside(root: &Path) -> Result<()> {
    let to = root.join(".deskboard").join(format!("backup-broken-{}", ulid::Ulid::new()));
    patient(|| fs::rename(dir(root), &to)).map_err(|_| ERR)?;
    waiting().retain(|r| r != root);
    ASIDE.store(true, Ordering::SeqCst);
    Ok(())
}
/// 옮겨 둔 것을 아직 알리지 않았다.
static ASIDE: AtomicBool = AtomicBool::new(false);
/// 남은 백업을 정리한다: 마칠 수 있으면 마치고, 목록이 깨졌으면 사본을 옆에 남긴다.
pub fn clear(root: &Path) -> Result<()> {
    if matches!(todo(root), Todo::Broken) {
        let _one = PACKING.lock().unwrap_or_else(|e| e.into_inner());
        return aside(root);
    }
    finish(root)
}
/// 담을 파일(데이터 폴더 기준, `/`로 구분). 이미지는 한 번 쓰면 바뀌지도 지워지지도 않아 매일 백업에 넣지 않는다.
/// 복원할 때 지금 폴더의 이미지를 그대로 옮겨 온다(restore_zip).
fn files(root: &Path, at: &str, out: &mut Vec<String>) -> io::Result<()> {
    for e in fs::read_dir(root.join(at))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if at.is_empty() && matches!(name.as_str(), ".deskboard" | "백업") {
            continue;
        }
        let rel = if at.is_empty() { name.clone() } else { format!("{at}/{name}") };
        let ty = e.file_type()?;
        if ty.is_dir() {
            if name == "images" && at.starts_with("days/") && at.matches('/').count() == 1 {
                continue;
            }
            files(root, &rel, out)?
        } else if ty.is_file() && !name.ends_with(".tmp") {
            out.push(rel)
        }
    }
    Ok(())
}
fn zip(root: &Path, name: &str, files: &[&str]) -> Result<()> {
    let to = root.join("백업");
    fs::create_dir_all(&to).map_err(|_| ERR)?;
    let tmp = root.join(".deskboard/backup.tmp");
    let old = dir(root).join("old");
    let pack = || -> io::Result<()> {
        let mut z = ZipWriter::new(fs::File::create(&tmp)?);
        for f in files {
            // 지금 것을 먼저 읽고 나서 남겨 둔 것이 있는지 본다. 반대로 하면 그 사이 바뀐 글을 담을 수 있다.
            let now = fs::read(root.join(f));
            let bytes = match fs::read(old.join(f)) {
                Ok(b) => b,
                // 남겨 둔 것이 있는데 못 읽으면 바뀐 뒤의 글을 대신 담지 않는다.
                Err(e) if e.kind() != NotFound => return Err(e),
                Err(_) => match now {
                    Err(e) if e.kind() == NotFound => continue,
                    r => r?,
                },
            };
            z.start_file(*f, SimpleFileOptions::default())?;
            z.write_all(&bytes)?;
        }
        z.finish()?.sync_all()?;
        fs::rename(&tmp, to.join(format!("{name}.zip")))
    };
    pack().map_err(|_| ERR.into())
}
/// 지금 모습을 바로 압축한다(복원하기 전에).
pub fn now(root: &Path, name: &str) -> Result<()> {
    let _one = PACKING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = vec![];
    files(root, "", &mut all).map_err(|_| ERR)?;
    zip(root, name, &all.iter().map(String::as_str).collect::<Vec<_>>())
}
/// 지금 모습을 `name`으로 백업하기로 적는다. 이 뒤로 바뀌는 파일은 `keep`이 지킨다.
pub fn plan(root: &Path, name: &str) -> Result<()> {
    // 다른 날 것이 남아 있으면 먼저 마친다. 같은 날 것이면 넘기기 전에 꺼진 것이니 새로 적는다.
    // 못 읽으면 무엇이 남았는지 모르니 지우지 않는다.
    match todo(root) {
        Todo::Ready(old, _) if old == name => {}
        Todo::None => {}
        _ => clear(root)?,
    }
    let _one = PACKING.lock().unwrap_or_else(|e| e.into_inner());
    forget(root);
    waiting().push(root.into());
    let r = (|| {
        let mut all = vec![];
        files(root, "", &mut all).map_err(|_| ERR)?;
        write(&list(root), &json!({"name":name,"files":all}))
    })();
    if r.is_err() {
        forget(root)
    }
    r
}
fn forget(root: &Path) {
    waiting().retain(|r| r != root);
    // 목록부터 지운다. 지우다 꺼져도 다시 압축하지 않는다.
    let _ = fs::remove_file(list(root));
    let _ = fs::remove_dir_all(dir(root));
}
/// 앱을 켤 때 가장 먼저 부른다. 지난번에 마치지 못한 백업이 있으면 그 파일들을 다시 지킨다.
pub fn resume(root: &Path) {
    if list(root).is_file() {
        let mut w = waiting();
        if !w.iter().any(|r| r == root) {
            w.push(root.into())
        }
    }
}
/// 파일을 바꾸거나 지우기 직전에 부른다. 기다리는 백업이 있으면 지금 모습을 남긴다.
/// 남기지 못해도 저장은 한다. 지금 쓰는 글이 백업보다 먼저다.
pub fn keep(path: &Path) {
    let w = waiting();
    let Some((root, rel)) = w.iter().find_map(|r| Some((r, path.strip_prefix(r).ok()?))) else { return };
    if rel.starts_with(".deskboard") || rel.starts_with("백업") {
        return;
    }
    let old = dir(root).join("old").join(rel);
    if old.exists() || !path.is_file() {
        return;
    }
    if old.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()) && fs::hard_link(path, &old).is_err() {
        // 하드링크가 없는 곳(exFAT, 네트워크). 옆에 다 쓴 뒤 이름을 바꿔 반쯤 쓴 것이 남지 않게 한다.
        let half = old.with_extension("copying");
        let _ = fs::copy(path, &half).and_then(|_| fs::rename(&half, &old));
    }
}
/// 지우기 전에 지금 모습을 남긴다.
pub fn remove(path: &Path) -> io::Result<()> {
    keep(path);
    fs::remove_file(path)
}
/// 기다리는 백업이 있으면 지금 마친다. 이미 하고 있으면 끝날 때까지 기다린다.
pub fn finish(root: &Path) -> Result<()> {
    let _one = PACKING.lock().unwrap_or_else(|e| e.into_inner());
    let (name, files) = match todo(root) {
        Todo::Ready(name, files) => (name, files),
        Todo::None => {
            forget(root);
            return Ok(());
        }
        Todo::Busy => return Err(ERR.into()),
        Todo::Broken => return Err(BROKEN.into()),
    };
    zip(root, &name, &files.iter().map(String::as_str).collect::<Vec<_>>())?;
    forget(root);
    // 날짜 백업은 14개만 둔다.
    let mut days: Vec<_> = fs::read_dir(root.join("백업")).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "zip") && p.file_stem().and_then(|s| s.to_str()).is_some_and(valid_day)).collect();
    days.sort();
    days.iter().rev().skip(14).try_for_each(fs::remove_file).map_err(|_| ERR.into())
}
/// 창이 뜨고 조금 뒤에, 다른 일에 밀리는 순위로 압축한다. 실패하면 다음에 깰 때 다시 한다.
pub fn later(app: &tauri::AppHandle, root: PathBuf) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static TOLD: AtomicBool = AtomicBool::new(false);
    if !waiting().contains(&root) || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        std::thread::sleep(std::time::Duration::from_secs(5));
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        let done = finish(&root);
        RUNNING.store(false, Ordering::SeqCst);
        let broken = ASIDE.swap(false, Ordering::SeqCst) || done.as_ref().is_err_and(|e| e == BROKEN);
        if (broken || done.is_err()) && !TOLD.swap(true, Ordering::SeqCst) {
            let _ = app.emit("store_error", if broken { BROKEN } else { "백업을 만들지 못했어요 · 다시 해 볼게요" });
        }
    });
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::host::store::Store;
    fn next(day: &str) -> String {
        (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string()
    }
    fn text(root: &Path, day: &str, file: &str) -> Option<String> {
        let mut z = zip::ZipArchive::new(fs::File::open(root.join("백업").join(format!("{day}.zip"))).unwrap()).unwrap();
        let r = z.by_name(file).ok().map(|f| io::read_to_string(f).unwrap());
        r
    }
    #[test]
    fn FR62_backup_holds_the_day_as_it_was_even_if_memos_change_before_it_is_packed() {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let at = json!({"x":0,"y":0});
        let mut s = Store::open(root.clone()).unwrap();
        let day = s.day.clone();
        let a = s.create(at.clone(), "text", json!("넘기기 전 글")).unwrap();
        let b = s.create(at.clone(), "text", json!("곧 지울 글")).unwrap();
        let c = s.create(at.clone(), "text", json!("휴지통 글")).unwrap();
        let id = |m: &V| m["id"].as_str().unwrap().to_owned();
        let file = |m: &V| format!("days/{day}/memos/{}.md", id(m));
        s.trash(&[id(&c)], false).unwrap();
        write(&root.join("settings.json"), &json!({"idle":7})).unwrap();
        s.patch(vec![json!({"id":a["id"],"pinned":true}), json!({"id":b["id"],"pinned":true})]).unwrap();
        s.roll(&next(&day), i64::MAX).unwrap();
        assert!(!root.join("백업").exists());
        // 압축하기 전에 고치고, 지우고, 설정을 바꾸고, 두 번 고친다.
        s.save(&id(&a), json!([]), "넘긴 뒤 글", "넘기기 전 글").unwrap();
        s.save(&id(&a), json!([]), "넘긴 뒤 또", "넘긴 뒤 글").unwrap();
        s.trash(&[id(&b)], false).unwrap();
        s.create(at, "text", json!("새 날 글")).unwrap();
        write(&root.join("settings.json"), &json!({"idle":9})).unwrap();
        // 압축 도중 꺼졌다 켜진 것처럼: 반쯤 쓴 압축 파일이 남고, 기억이 사라진다.
        fs::write(root.join(".deskboard/backup.tmp"), "half").unwrap();
        waiting().retain(|r| *r != root);
        let mut s = Store::open(root.clone()).unwrap();
        s.save(&id(&a), json!([]), "켠 뒤 글", "넘긴 뒤 또").unwrap();
        finish(&root).unwrap();
        assert_eq!(text(&root, &day, &file(&a)).unwrap(), "넘기기 전 글");
        assert_eq!(text(&root, &day, &file(&b)).unwrap(), "곧 지울 글");
        assert_eq!(text(&root, &day, "settings.json").unwrap(), r#"{"idle":7}"#);
        assert!(text(&root, &day, &format!("trash/{}.json", id(&c))).is_some());
        assert!(text(&root, &day, &format!("days/{}/board.json", s.day)).is_none());
        assert!(!dir(&root).exists());
        // 지금 글은 그대로다.
        assert_eq!(s.memo(s.item(&id(&a)).unwrap()).unwrap()["md"], "켠 뒤 글");
        // 되돌리면 넘기기 전 판이다.
        s.restore_zip(&day).unwrap();
        assert_eq!(s.items().len(), 2);
        assert_eq!(s.memo(s.item(&id(&a)).unwrap()).unwrap()["md"], "넘기기 전 글");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR62_unreadable_list_never_loses_the_copies() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let first = s.day.clone();
        let m = s.create(json!({"x":0,"y":0}), "text", json!("첫날")).unwrap();
        let id = m["id"].as_str().unwrap();
        s.patch(vec![json!({"id":id,"pinned":true})]).unwrap();
        s.roll(&next(&first), i64::MAX).unwrap();
        s.save(id, json!([]), "둘째 날", "첫날").unwrap();
        let file = format!("days/{first}/memos/{id}.md");
        let copy = dir(&root).join("old").join(&file);
        let zip = |day: &str| root.join("백업").join(format!("{day}.zip"));
        let good = fs::read(list(&root)).unwrap();
        // 잠깐 못 연다: 마치지도, 다음 날로 넘기지도 않고 사본을 둔다.
        let held = fs::OpenOptions::new().read(true).share_mode(4).open(list(&root)).unwrap();
        assert!(finish(&root).is_err());
        let second = s.day.clone();
        assert!(s.roll(&next(&second), i64::MAX).is_err());
        assert_eq!((fs::read_to_string(&copy).unwrap().as_str(), zip(&first).exists()), ("첫날", false));
        drop(held);
        // 깨진 목록: 마치지 않고, 목록을 되돌리면 사본의 글이 담긴다.
        fs::write(list(&root), "{").unwrap();
        for _ in 0..2 {
            assert_eq!(finish(&root).unwrap_err(), BROKEN);
        }
        assert!(copy.exists() && !zip(&first).exists());
        fs::write(list(&root), &good).unwrap();
        finish(&root).unwrap();
        finish(&root).unwrap();
        assert_eq!(text(&root, &first, &file).unwrap(), "첫날");
        assert!(!dir(&root).exists());
        // 깨진 채 다음 날이 되면 사본을 옆에 두고 넘어간다. 다음 백업도 만들어진다.
        s.roll(&next(&second), i64::MAX).unwrap();
        s.save(id, json!([]), "셋째 날", "둘째 날").unwrap();
        fs::write(list(&root), "{}").unwrap();
        let third = s.day.clone();
        s.roll(&next(&third), i64::MAX).unwrap();
        finish(&root).unwrap();
        assert_eq!(text(&root, &third, &file).unwrap(), "셋째 날");
        let aside = fs::read_dir(root.join(".deskboard")).unwrap().flatten().map(|e| e.path())
            .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("backup-broken-")).unwrap();
        assert_eq!(fs::read_to_string(aside.join("old").join(&file)).unwrap(), "둘째 날");
        assert_eq!(s.memo(s.item(id).unwrap()).unwrap()["md"], "셋째 날");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR62_unfinished_backup_is_packed_before_the_next_day() {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let first = s.day.clone();
        let m = s.create(json!({"x":0,"y":0}), "text", json!("첫날")).unwrap();
        s.patch(vec![json!({"id":m["id"],"pinned":true})]).unwrap();
        s.roll(&next(&first), i64::MAX).unwrap();
        s.save(m["id"].as_str().unwrap(), json!([]), "둘째 날", "첫날").unwrap();
        let second = s.day.clone();
        s.roll(&next(&second), i64::MAX).unwrap();
        finish(&root).unwrap();
        let file = format!("days/{first}/memos/{}.md", m["id"].as_str().unwrap());
        assert_eq!(text(&root, &first, &file).unwrap(), "첫날");
        assert_eq!(text(&root, &second, &file).unwrap(), "둘째 날");
        fs::remove_dir_all(root).unwrap();
    }
}
