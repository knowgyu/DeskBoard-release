use super::store::{read, Result, Store, ERR};
use rusqlite::{params, Connection};
use serde_json::{json, Value as V};
use std::fs;
fn schema(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE VIRTUAL TABLE notes USING fts5(id UNINDEXED, day UNINDEXED, body, tokenize='trigram');")
}
fn insert(c: &Connection, id: &str, d: &str, text: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO notes(id,day,body) VALUES(?,?,?)",
        params![id, d, text],
    )?;
    Ok(())
}
fn query(c: &Connection, q: &str) -> rusqlite::Result<Vec<V>> {
    let (sql, arg) = if q.chars().count() < 3 {
        ("SELECT id,day,substr(body,1,80) FROM notes WHERE instr(lower(body),lower(?))>0 ORDER BY day DESC",q.to_string())
    } else {
        (
            "SELECT id,day,substr(body,1,80) FROM notes WHERE notes MATCH ? ORDER BY day DESC",
            format!("\"{}\"", q.replace('"', "\"\"")),
        )
    };
    let mut s = c.prepare(sql)?;
    let rows=s.query_map([arg],|row|Ok(json!({"id":row.get::<_,String>(0)?,"day":row.get::<_,String>(1)?,"text":row.get::<_,String>(2)?})))?;
    rows.collect()
}
fn path(s: &Store) -> std::path::PathBuf {
    s.root.join(".deskboard/index.sqlite")
}
pub fn invalidate(s: &Store) {
    let _ = fs::remove_file(path(s));
}
pub fn maintain(s: &Store, id: Option<&str>) {
    let file = path(s);
    let fresh = !file.exists();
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
            insert(&tx, m["id"].as_str().ok_or(ERR)?, &s.day, &md).map_err(|_| ERR)?;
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
            c.execute("UPDATE notes SET body=? WHERE id=?", params![md, id])?;
            Ok(())
        })
        .is_err()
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
    let mut c = Connection::open(path(s)).map_err(|_| ERR)?;
    let tx = c.transaction().map_err(|_| ERR)?;
    schema(&tx).map_err(|_| ERR)?;
    for d in s.dates() {
        let board = read(s.dir(&d).join("board.json"))?;
        for m in board["memos"].as_array().ok_or(ERR)? {
            let id = m["id"].as_str().ok_or(ERR)?;
            let md = fs::read_to_string(s.path(m)?.with_extension("md")).map_err(|_| ERR)?;
            insert(&tx, id, &d, &md).map_err(|_| ERR)?;
        }
    }
    tx.commit().map_err(|_| ERR)?;
    query(&c, q).map_err(|_| ERR.into())
}
/// FR-69: 질문의 말마다 찾아 많이 걸린 메모부터. 같은 메모가 여러 날에 있으면 가장 최근 날.
pub fn candidates(s: &Store, terms: &[String], limit: usize) -> Result<Vec<(String, String)>> {
    let mut score: std::collections::HashMap<String, (usize, String)> = Default::default();
    for t in terms {
        let mut seen = std::collections::HashSet::new();
        for row in search(s, t)? {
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
            )
            .unwrap()
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        for q in ["단가", "단가표"] {
            let hits = query(&db, q).unwrap();
            assert_eq!(hits.len(), 834);
            assert_eq!(hits[0]["day"], "2026-12-11");
        }
        println!("FR13_10000 {:?}", t.elapsed());
        assert!(t.elapsed().as_millis() < 500)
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
