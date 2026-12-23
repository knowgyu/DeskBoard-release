use super::store::{read, Result, Store, ERR};
use rusqlite::{params, Connection};
use serde_json::{json, Value as V};
use std::fs;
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
pub fn invalidate(s: &Store) {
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
    if path(s).exists() {
        if let Ok(rows) = Connection::open(path(s)).and_then(|c| query(&c, q)) {
            return Ok(rows);
        }
        invalidate(s)
    }
    invalidate(s);
    let mut c = Connection::open(path(s)).map_err(|_| ERR)?;
    let tx = c.transaction().map_err(|_| ERR)?;
    schema(&tx).map_err(|_| ERR)?;
    // 넘어온 메모는 여러 날에 있다. 슬라이드는 한 번만 연다.
    let mut seen = std::collections::HashMap::new();
    // 못 읽는 메모 하나 때문에 나머지까지 못 찾으면 안 된다. 그것만 건너뛴다.
    // 없어진 파일이 아니라 잠깐 못 연 것이면(동기화, 백신) 이 색인을 남기지 않고 다음에 다시 만든다.
    let mut again = false;
    for d in s.dates() {
        let Ok(board) = read(s.dir(&d).join("board.json")) else {
            again = true;
            continue;
        };
        for m in board["memos"].as_array().into_iter().flatten() {
            let (Some(id), Ok(file)) = (m["id"].as_str(), s.path(m)) else { continue };
            let md = match fs::read_to_string(file.with_extension("md")) {
                Ok(md) => md,
                Err(e) => {
                    again |= e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32);
                    continue;
                }
            };
            let text = seen.entry(id.to_owned()).or_insert_with(|| slide(s, m));
            insert(&tx, id, &d, &md, text).map_err(|_| ERR)?;
        }
    }
    tx.commit().map_err(|_| ERR)?;
    let rows = query(&c, q).map_err(|_| ERR.into());
    drop(c);
    if again {
        invalidate(s)
    }
    rows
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
