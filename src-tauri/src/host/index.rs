use super::store::{read, Result, Store, ERR};
use rusqlite::{params, Connection};
use serde_json::{json, Value as V};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::Mutex,
};
use crate::core::{slide::words, snippet::{links, plain, window}};
/// FR-73: `slide`는 보관한 PowerPoint 슬라이드 안의 글. 이 기기의 찾기에만 쓰고 AI로는 보내지 않는다.
/// Q59: `body`는 Markdown 기호를 뺀 보이는 글, `links`는 링크 주소. 둘 다 찾는다.
fn schema(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(id UNINDEXED, day UNINDEXED, body, links, slide, tokenize='trigram');")
}
fn insert(c: &Connection, id: &str, d: &str, md: &str, slide: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO notes(id,day,body,links,slide) VALUES(?,?,?,?,?)",
        params![id, d, plain(md), links(md), slide],
    )?;
    Ok(())
}
/// 메모에 붙은 슬라이드 원본에서 뽑은 글. 원본이 없거나 읽을 수 없으면 빈 글이다.
fn slide(s: &Store, m: &V) -> String {
    if !m["slide"].is_string() {
        return String::new();
    }
    let file = s.path(m).ok().zip(m["home"].as_str()).zip(m["id"].as_str());
    file.and_then(|((_, home), id)| fs::read(s.dir(home).join("images").join(format!("{id}.pptclip"))).ok())
        .map(|b| words(&b))
        .unwrap_or_default()
}
/// 결과마다 찾은 자리 앞뒤 한 줄(`text`)과 그 안의 찾은 말 위치(`at`, 글자 단위)를 준다(#10).
fn query(c: &Connection, q: &str) -> rusqlite::Result<Vec<V>> {
    let (sql, arg) = if q.chars().count() < 3 {
        ("SELECT id,day,body,slide FROM notes WHERE instr(lower(body),lower(?1))>0 OR instr(lower(links),lower(?1))>0 OR instr(lower(slide),lower(?1))>0 ORDER BY day DESC",q.to_string())
    } else {
        (
            "SELECT id,day,body,slide FROM notes WHERE notes MATCH ? ORDER BY day DESC",
            format!("\"{}\"", q.replace('"', "\"\"")),
        )
    };
    let mut s = c.prepare(sql)?;
    let rows = s.query_map([arg], |row| {
        let mut cut = window(&row.get::<_, String>(2)?, q);
        let slide = row.get::<_, String>(3)?;
        let from_slide = cut.start == cut.end && !slide.is_empty();
        if from_slide {
            cut = window(&slide, q);
        }
        Ok(json!({"id":row.get::<_,String>(0)?,"day":row.get::<_,String>(1)?,"text":cut.text,"at":[cut.start,cut.end],"slide":from_slide}))
    })?;
    rows.collect()
}
/// 색인 모양이 바뀌면 파일 이름도 바꾼다(Q59, 1.7.3의 `slide`). 예전 색인은 지운다.
const OLD: [&str; 2] = [".deskboard/index.sqlite", ".deskboard/search.sqlite"];
fn forget(s: &Store) {
    for f in OLD {
        let _ = fs::remove_file(s.root.join(f));
    }
}
fn path(s: &Store) -> std::path::PathBuf {
    s.root.join(".deskboard/search-2.sqlite")
}
/// 색인을 따로 만드는 동안(`ready`) 판에서 바뀐 것. 다 만든 뒤 이것만 고쳐 넣는다.
#[derive(Default)]
pub struct Changes {
    /// 글이 바뀐 메모. 넘어온 메모는 지난 날의 줄도 고친다.
    ids: HashSet<String>,
    /// 폴더째 바뀌었다(백업 복원). 처음부터 다시 만든다.
    all: bool,
}
pub fn invalidate(s: &Store) {
    if let Some(c) = s.indexing.borrow_mut().as_mut() {
        c.all = true;
    }
    let _ = fs::remove_file(path(s));
    forget(s);
}
pub fn maintain(s: &Store, id: Option<&str>) {
    let file = path(s);
    let fresh = !file.exists();
    if fresh {
        forget(s);
    }
    if fresh && (s.items().len() > 1 || s.dates().len() != 1) {
        return;
    }
    let result = (|| -> Result<()> {
        let mut c = Connection::open(file).map_err(|_| ERR)?;
        let tx = c.transaction().map_err(|_| ERR)?;
        if fresh {
            schema(&tx).map_err(|_| ERR)?
        }
        tx.execute(
            "DELETE FROM notes WHERE day=?1 AND (?2 IS NULL OR id=?2)",
            params![s.day, id],
        )
        .map_err(|_| ERR)?;
        for m in s.items().iter().filter(|m| id.is_none_or(|i| m["id"] == i)) {
            let md = fs::read_to_string(s.path(m)?.with_extension("md")).map_err(|_| ERR)?;
            insert(&tx, m["id"].as_str().ok_or(ERR)?, &s.day, &md, &slide(s, m)).map_err(|_| ERR)?;
        }
        tx.commit().map_err(|_| ERR.into())
    })();
    if result.is_err() {
        invalidate(s)
    }
}
pub fn update(s: &Store, id: &str, md: &str) {
    if let Some(c) = s.indexing.borrow_mut().as_mut() {
        c.ids.insert(id.into());
    }
    if !path(s).exists() {
        return;
    }
    if Connection::open(path(s))
        .and_then(|c| {
            c.execute("UPDATE notes SET body=?,links=? WHERE id=?", params![plain(md), links(md), id])
        })
        // 색인에 없던 메모(파일이 없어 건너뛴 것)면 다음 찾기에서 다시 만든다.
        .map_or(true, |rows| rows == 0)
    {
        invalidate(s)
    }
}
pub fn search(s: &Store, q: &str) -> Result<Vec<V>> {
    if q.trim().is_empty() {
        return Ok(vec![]);
    }
    if let Some(rows) = existing(s, q) {
        return Ok(rows);
    }
    invalidate(s);
    let file = path(s);
    let whole = build(&s.root, &s.dates(), &file)?;
    let rows = Connection::open(&file).and_then(|c| query(&c, q)).map_err(|_| ERR.into());
    if !whole {
        invalidate(s)
    }
    rows
}
/// 이미 있는 색인에서 찾는다. 없거나 깨졌으면 None.
fn existing(s: &Store, q: &str) -> Option<Vec<V>> {
    if !path(s).exists() {
        return None;
    }
    let rows = Connection::open(path(s)).and_then(|c| query(&c, q)).ok();
    if rows.is_none() {
        invalidate(s)
    }
    rows
}
/// 읽을 메모 하나: id, 날, 판에 적힌 것.
type Row = (String, String, V);
/// 모든 날의 색인을 `file`에 새로 만든다. 판(Store)을 잡지 않아도 된다.
/// 없어진 파일이 아니라 잠깐 못 연 것이 있으면(동기화, 백신) false: 이 색인은 남기지 않는다.
fn build(root: &Path, dates: &[String], file: &Path) -> Result<bool> {
    let _ = fs::remove_file(file);
    let days = Store::reader(root);
    let mut whole = true;
    let mut rows: Vec<Row> = vec![];
    for d in dates {
        // 못 읽는 판이나 메모 하나 때문에 나머지까지 못 찾으면 안 된다. 그것만 건너뛴다.
        let Ok(board) = read(days.dir(d).join("board.json")) else {
            whole = false;
            continue;
        };
        for m in board["memos"].as_array().into_iter().flatten() {
            if let Some(id) = m["id"].as_str() {
                rows.push((id.into(), d.clone(), m.clone()));
            }
        }
    }
    let mut c = Connection::open(file).map_err(|_| ERR)?;
    // 만들다 꺼지면 버리고 다시 만드는 파일이다. 디스크에 닿기를 기다리지 않는다.
    let _ = c.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;");
    let tx = c.transaction().map_err(|_| ERR)?;
    schema(&tx).map_err(|_| ERR)?;
    // 넘어온 메모는 여러 날에 있다. 슬라이드는 한 번만 연다.
    let mut slides: HashMap<String, String> = HashMap::new();
    for part in rows.chunks(400) {
        for ((id, d, m), md) in part.iter().zip(texts(root, part)) {
            let md = match md {
                Some(Ok(md)) => md,
                Some(Err(e)) => {
                    whole &= !matches!(e.raw_os_error(), Some(5 | 32));
                    continue;
                }
                None => continue,
            };
            let text = slides.entry(id.clone()).or_insert_with(|| slide(&days, m));
            insert(&tx, id, d, &md, text).map_err(|_| ERR)?;
        }
    }
    tx.commit().map_err(|_| ERR)?;
    drop(c);
    // 제자리에 놓기 전에 디스크에 다 쓴다. 오래 걸릴 수 있어 판을 잡지 않은 여기서 한다.
    fs::OpenOptions::new().write(true).open(file).and_then(|f| f.sync_all()).map_err(|_| ERR)?;
    Ok(whole)
}
/// 메모 글을 넷이 나눠 읽는다. 처음 여는 파일은 백신이 하나하나 살펴 느리다.
fn texts(root: &Path, rows: &[Row]) -> Vec<Option<std::io::Result<String>>> {
    let size = rows.len().div_ceil(4).max(1);
    std::thread::scope(|t| {
        let jobs: Vec<_> = rows
            .chunks(size)
            .map(|part| {
                t.spawn(move || {
                    let days = Store::reader(root);
                    part.iter().map(|(_, _, m)| Some(fs::read_to_string(days.path(m).ok()?.with_extension("md")))).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().zip(rows.chunks(size)).flat_map(|(j, part)| j.join().unwrap_or_else(|_| part.iter().map(|_| None).collect())).collect()
    })
}
/// 색인은 한 번에 하나만 만든다. 이것을 쥔 채 판을 잠깐씩 잡는다(반대 순서로는 잡지 않는다).
static BUILD: Mutex<()> = Mutex::new(());
/// 이것을 쥐고 있는 동안에는 색인을 만들지 않는다. 데이터 폴더를 통째로 옮길 때, 판을 잡기 전에 쥔다.
pub fn still() -> std::sync::MutexGuard<'static, ()> {
    BUILD.lock().unwrap_or_else(|e| e.into_inner())
}
/// 색인을 갖춘 다음 판을 잡고 f를 한다.
pub fn found<T>(db: &Mutex<Store>, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
    ready(db)?;
    let s = db.lock().map_err(|_| ERR)?;
    let r = f(&s);
    settle(&s);
    r
}
/// 빠진 메모가 있는 색인이었으면 지워, 다음에 다시 만들게 한다.
pub fn settle(s: &Store) {
    if s.partial.take() {
        invalidate(s)
    }
}
/// 색인이 없으면 만든다. 읽는 동안 판을 잡지 않아, 그 사이에도 쓰고 저장할 수 있다.
pub fn ready(db: &Mutex<Store>) -> Result<()> {
    if path(&*db.lock().map_err(|_| ERR)?).exists() {
        return Ok(());
    }
    let _one = still();
    for _ in 0..3 {
        let (root, day, dates, file) = {
            let s = db.lock().map_err(|_| ERR)?;
            if path(&s).exists() {
                return Ok(());
            }
            forget(&s);
            *s.indexing.borrow_mut() = Some(Changes::default());
            (s.root.clone(), s.day.clone(), s.dates(), path(&s).with_extension("building"))
        };
        let built = build(&root, &dates, &file);
        let s = db.lock().map_err(|_| ERR)?;
        let changes = s.indexing.borrow_mut().take().unwrap_or_default();
        // 그 사이 날이 바뀌었거나 폴더가 바뀌었으면 처음부터 다시 한다.
        let moved = changes.all || s.root != root || s.day != day;
        let done = match built {
            Ok(whole) if !moved => catch_up(&s, &file, &changes).and_then(|_| {
                fs::rename(&file, path(&s)).map_err(|_| ERR)?;
                Ok(whole)
            }),
            Ok(_) => {
                let _ = fs::remove_file(&file);
                continue;
            }
            Err(e) => Err(e),
        };
        if done.is_err() {
            let _ = fs::remove_file(&file);
        }
        // 못 읽은 메모가 있으면 이번에만 쓴다. 다음에 켤 때 다시 만든다.
        s.partial.set(!done?);
        return Ok(());
    }
    Ok(())
}
/// 만드는 동안 고친 글과, 오늘 판에 생기거나 없어진 메모를 맞춘다.
fn catch_up(s: &Store, file: &Path, changes: &Changes) -> Result<()> {
    let mut c = Connection::open(file).map_err(|_| ERR)?;
    let tx = c.transaction().map_err(|_| ERR)?;
    for id in &changes.ids {
        let Ok(m) = s.item(id) else { continue };
        let Ok(md) = fs::read_to_string(s.path(m)?.with_extension("md")) else { continue };
        tx.execute("UPDATE notes SET body=?,links=? WHERE id=?", params![plain(&md), links(&md), id]).map_err(|_| ERR)?;
    }
    let known: HashSet<String> = tx
        .prepare("SELECT id FROM notes WHERE day=?")
        .and_then(|mut q| q.query_map([&s.day], |r| r.get(0))?.collect())
        .map_err(|_| ERR)?;
    let now: HashSet<&str> = s.items().iter().filter_map(|m| m["id"].as_str()).collect();
    for id in known.iter().filter(|id| !now.contains(id.as_str())) {
        tx.execute("DELETE FROM notes WHERE day=? AND id=?", params![s.day, id]).map_err(|_| ERR)?;
    }
    for m in s.items() {
        let Some(id) = m["id"].as_str().filter(|id| !known.contains(*id)) else { continue };
        let Ok(md) = fs::read_to_string(s.path(m)?.with_extension("md")) else { continue };
        insert(&tx, id, &s.day, &md, &slide(s, m)).map_err(|_| ERR)?;
    }
    tx.commit().map_err(|_| ERR.into())
}
/// FR-69: 질문의 말마다 찾아 많이 걸린 메모부터. 같은 메모가 여러 날에 있으면 가장 최근 날.
pub fn candidates(s: &Store, terms: &[String], limit: usize) -> Result<Vec<(String, String)>> {
    let mut score: std::collections::HashMap<String, (usize, String)> = Default::default();
    for t in terms {
        let mut seen = std::collections::HashSet::new();
        // 슬라이드 글로만 걸린 것은 AI 후보가 아니다.
        for row in search(s, t)?.into_iter().filter(|r| r["slide"] != true) {
            let (Some(id), Some(day)) = (row["id"].as_str(), row["day"].as_str()) else { continue };
            let e = score.entry(id.to_owned()).or_insert((0, day.to_owned()));
            if seen.insert(id.to_owned()) {
                e.0 += 1;
            }
            if day > e.1.as_str() {
                e.1 = day.to_owned();
            }
        }
    }
    let mut v: Vec<_> = score.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| b.1 .1.cmp(&a.1 .1)));
    Ok(v.into_iter().take(limit).map(|(id, (_, day))| (id, day)).collect())
}
#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR13_korean_10000() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let tx = db.transaction().unwrap();
        for n in 0..10000 {
            insert(
                &tx,
                &format!("memo{n}"),
                "2026-12-11",
                if n % 12 == 0 {
                    "내일 단가표 확인"
                } else {
                    "회의 준비"
                },
                "",
            )
            .unwrap()
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        for q in ["단가", "단가표"] {
            let hits = query(&db, q).unwrap();
            assert_eq!(hits.len(), 834);
            assert_eq!(hits[0]["day"], "2026-12-11");
            assert_eq!(hits[0]["text"], "내일 단가표 확인");
            assert_eq!(hits[0]["at"], json!([3, 3 + q.chars().count()]));
        }
        println!("FR13_10000 {:?}", t.elapsed());
        assert!(t.elapsed().as_millis() < 500)
    }
    /// Q59: 보이는 글로 찾고, 링크 주소로도 찾지만 결과 글에는 주소가 없다.
    #[test]
    fn FR13_search_visible_text_and_link_address() {
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        insert(&db, "a", "2026-12-20", "- [ ] **망고주스** 주문\n", "").unwrap();
        insert(&db, "b", "2026-12-20", "[사내 포털](https://portal.corp.example/wiki)\n", "").unwrap();
        insert(&db, "c", "2026-12-20", "`ssh build01` 접속\n", "").unwrap();
        let ids = |q: &str| query(&db, q).unwrap().iter().map(|h| h["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids("망고주스 주문"), ["a"]);
        assert_eq!(ids("build01 접속"), ["c"]);
        assert_eq!(ids("사내 포털"), ["b"]);
        assert_eq!(ids("portal.corp"), ["b"]);
        assert_eq!(ids("wi"), ["b"]);
        let hit = &query(&db, "portal.corp").unwrap()[0];
        assert_eq!(hit["text"], "사내 포털");
        assert_eq!(hit["at"], json!([0, 0]));
        assert!(ids("**").is_empty());
    }
    /// 색인을 만드는 동안에도 저장이 기다리지 않고, 그 사이 바뀐 것이 색인에 맞게 들어간다.
    #[test]
    fn FR13_saving_goes_on_while_the_index_is_built() {
        let dir = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let at = json!({"x":0,"y":0});
        for n in 0..400 {
            s.create(at.clone(), "text", json!(format!("메모번호{n} 예전글"))).unwrap();
        }
        let ids: Vec<String> = s.items().iter().map(|m| m["id"].as_str().unwrap().into()).collect();
        // 넘어온 메모 하나는 지난 날에도 있다.
        let past = json!({"day":"2026-01-02","memos":[s.items()[0].clone()]});
        crate::host::store::write(&s.dir("2026-01-02").join("board.json"), &past).unwrap();
        invalidate(&s);
        let db = Mutex::new(s);
        std::thread::scope(|t| {
            let job = t.spawn(|| found(&db, |s| search(s, "예전글")).unwrap().len());
            while db.lock().unwrap().indexing.borrow().is_none() {
                std::thread::yield_now()
            }
            let mut worst = std::time::Duration::ZERO;
            let mut during = 0;
            for id in ids.iter().take(6) {
                let from = std::time::Instant::now();
                let mut s = db.lock().unwrap();
                worst = worst.max(from.elapsed());
                during += s.indexing.borrow().is_some() as usize;
                let old = s.memo(s.item(id).unwrap()).unwrap()["md"].as_str().unwrap().to_owned();
                s.save(id, json!([]), "고친글입니다", &old).unwrap();
            }
            {
                let mut s = db.lock().unwrap();
                s.trash(&[&ids[9]], false).unwrap();
                s.create(at.clone(), "text", json!("새로쓴글")).unwrap();
            }
            println!("worst wait {worst:?}, {during} saved while building");
            assert!(worst.as_millis() < 100, "{worst:?}");
            assert!(during > 0);
            job.join().unwrap();
        });
        let count = |q: &str| found(&db, |s| search(s, q)).unwrap().len();
        assert_eq!(count("고친글입니다"), 7);
        assert_eq!(count("예전글"), 400 - 6 - 1);
        assert_eq!(count("메모번호9 "), 0);
        assert_eq!(count("새로쓴글"), 1);
        assert!(!dir.join(".deskboard/search-2.building").exists());
        let _ = fs::remove_dir_all(dir);
    }
    #[test]
    fn FR13_one_unreadable_memo_does_not_hide_the_rest() {
        let dir = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let lost = s.create(json!({"x":0,"y":0}), "text", json!("회의 메모 하나")).unwrap();
        s.create(json!({"x":0,"y":0}), "text", json!("회의 메모 둘")).unwrap();
        fs::remove_file(s.path(&lost).unwrap().with_extension("md")).unwrap();
        // 읽을 수 없는 판도 하나.
        fs::create_dir_all(s.dir("2026-01-02")).unwrap();
        fs::write(s.dir("2026-01-02").join("board.json"), "{").unwrap();
        invalidate(&s);
        for _ in 0..2 {
            assert_eq!(search(&s, "회의 메모").unwrap().len(), 1);
        }
        let _ = fs::remove_dir_all(dir);
    }
    /// Q59: 예전 모양의 `index.sqlite`가 남아 있어도 새 색인으로 찾고 예전 파일은 지운다.
    #[test]
    fn FR13_old_index_is_replaced() {
        let dir = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        // 1.5.2가 남긴 색인: 새 버전을 켜기 전부터 있다.
        fs::create_dir_all(dir.join(".deskboard")).unwrap();
        let old = dir.join(".deskboard/index.sqlite");
        let c = Connection::open(&old).unwrap();
        c.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(id UNINDEXED, day UNINDEXED, body, tokenize='trigram');").unwrap();
        drop(c);
        let mut s = Store::open(dir.clone()).unwrap();
        s.create(json!({"x":0,"y":0}), "text", json!("**망고주스** 주문")).unwrap();
        let hits = search(&s, "망고주스 주문").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(!old.exists());
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
#[ignore = "requires tests/gen-data.mjs qa-perf 10000 0"]
#[allow(non_snake_case)]
fn FR13_disk() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.data/qa-perf");
    use std::path::Path;
    let s = Store::open(root).unwrap();
    assert_eq!(s.items().len(), 10000);
    invalidate(&s);
    for q in ["단가", "단가", "단가표"] {
        let t = std::time::Instant::now();
        let hits = search(&s, q).unwrap();
        println!("search {q} {} {:?}", hits.len(), t.elapsed());
        assert_eq!(hits.len(), 834);
    }
}
