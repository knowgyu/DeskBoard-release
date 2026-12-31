//! FR-71·FR-72: 할 일(체크 항목)이 언제 생기고 언제 끝났는지.
//! 메모 파일은 처음 쓴 날의 폴더 하나를 여러 날 판이 함께 쓴다. 그래서 지난 판만 봐서는
//! 할 일이 며칠째 남았는지 알 수 없다. 블록 id마다 처음 본 날·끝낸 날을 따로 적는다.
//! 기록 모양: {"v":1,"todos":{블록id:{"first":날,"memo":id,"text":글,"done":날|null,"quiet":날|null}},"week":월요일|null}
use serde_json::{json, Value as V};

#[derive(Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub checked: bool,
}

fn text(content: &V) -> String {
    match content {
        V::String(s) => s.clone(),
        V::Array(parts) => parts.iter().map(|p| text(if p["text"].is_string() { &p["text"] } else { &p["content"] })).collect(),
        _ => String::new(),
    }
}

/// 블록 안의 체크 항목(자식 포함).
pub fn items(blocks: &V) -> Vec<Item> {
    let mut out = vec![];
    for b in blocks.as_array().into_iter().flatten() {
        if b["type"] == "checkListItem" {
            if let Some(id) = b["id"].as_str() {
                let t = text(&b["content"]).trim().to_owned();
                if !t.is_empty() {
                    out.push(Item { id: id.into(), text: t, checked: b["props"]["checked"] == true });
                }
            }
        }
        out.extend(items(&b["children"]));
    }
    out
}

pub fn empty() -> V {
    json!({"v":1,"todos":{},"week":null})
}

/// 메모 하나의 체크 항목을 기록에 반영한다. 처음 보는 남은 할 일은 `first`를 처음 본 날로 적는다
/// (저장할 때는 오늘, 옛 데이터를 처음 훑을 때는 메모의 home). 바뀌었으면 true.
pub fn observe(state: &mut V, memo: &str, first: &str, today: &str, found: &[Item]) -> bool {
    if !state["todos"].is_object() {
        *state = empty();
    }
    let todos = state["todos"].as_object_mut().unwrap();
    let before = todos.len();
    todos.retain(|id, e| e["memo"] != memo || !e["done"].is_null() || found.iter().any(|i| i.id == *id));
    let mut changed = todos.len() != before;
    for it in found {
        match todos.get_mut(&it.id) {
            None if !it.checked => {
                todos.insert(it.id.clone(), json!({"first":first,"memo":memo,"text":it.text,"done":null,"quiet":null}));
                changed = true;
            }
            None => {}
            Some(e) => {
                let done = if it.checked { e["done"].as_str().map(str::to_owned).or(Some(today.into())) } else { None };
                let next = json!({"first":e["first"],"memo":memo,"text":it.text,"done":done,"quiet":e["quiet"]});
                if *e != next {
                    *e = next;
                    changed = true;
                }
            }
        }
    }
    changed
}

/// 판이 있었던 날 중 `first`부터 오늘 전까지의 날 수. PC를 꺼 둔 날은 세지 않는다.
pub fn carried(first: &str, today: &str, dates: &[String]) -> usize {
    dates.iter().filter(|d| d.as_str() >= first && d.as_str() < today).count()
}

/// 오늘 판에 남아 있는 할 일 중 `min`일 넘게 넘어온 것(오래된 것부터). 조용히 하기로 한 것은 뺀다.
pub fn stale(state: &V, today: &str, dates: &[String], open: &[String], min: usize) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = open
        .iter()
        .filter_map(|id| {
            let e = &state["todos"][id];
            let first = e["first"].as_str()?;
            if !e["done"].is_null() || e["quiet"].as_str().is_some_and(|q| q > today) {
                return None;
            }
            let n = carried(first, today, dates);
            (n >= min).then(|| (id.clone(), n))
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.1));
    out
}

fn shift(day: &str, n: i64) -> String {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap_or_default();
    (d + chrono::Duration::days(n)).to_string()
}

/// 그 날이 든 주의 월요일.
pub fn monday(day: &str) -> String {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap_or_default();
    shift(day, -(d.weekday().num_days_from_monday() as i64))
}

/// 지난주 돌아보기: 이번 주에 아직 안 봤고 지난주에 판이 하나라도 있으면 (지난주 월요일, 일요일).
pub fn last_week(state: &V, today: &str, dates: &[String]) -> Option<(String, String)> {
    let this = monday(today);
    if state["week"].as_str() == Some(this.as_str()) {
        return None;
    }
    let from = shift(&this, -7);
    let to = shift(&this, -1);
    dates.iter().any(|d| *d >= from && *d <= to).then_some((from, to))
}

/// 지난주에 끝낸 일과, 지난주 일요일까지 생겨 오늘 판에 아직 남은 일.
pub fn week_lists(state: &V, from: &str, to: &str, open: &[String]) -> (Vec<V>, Vec<V>) {
    let mut done = vec![];
    let mut left = vec![];
    for (id, e) in state["todos"].as_object().into_iter().flatten() {
        let row = json!({"id":id,"memo":e["memo"],"text":e["text"]});
        match e["done"].as_str() {
            Some(d) if d >= from && d <= to => done.push(row),
            None if open.contains(id) && e["first"].as_str().is_some_and(|f| f <= to) => left.push(row),
            _ => {}
        }
    }
    let key = |v: &V| v["text"].as_str().unwrap_or("").to_owned();
    done.sort_by_key(key);
    left.sort_by_key(key);
    (done, left)
}

/// 3주 넘게 지난 끝낸 일과, 오늘 판에서 사라진 남은 일은 지운다.
pub fn prune(state: &mut V, today: &str, open: &[String]) {
    let edge = shift(today, -21);
    if let Some(t) = state["todos"].as_object_mut() {
        t.retain(|id, e| match e["done"].as_str() {
            Some(d) => d >= edge.as_str(),
            None => open.contains(id),
        });
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    fn it(id: &str, checked: bool) -> Item {
        Item { id: id.into(), text: format!("{id} 일"), checked }
    }
    #[test]
    fn FR71_items_walk_children_and_inline_text() {
        let blocks = json!([
            {"id":"a","type":"checkListItem","props":{"checked":false},"content":[{"type":"text","text":"견적","styles":{}},{"type":"text","text":"서","styles":{"bold":true}}],
             "children":[{"id":"b","type":"checkListItem","props":{"checked":true},"content":"단가표"}]},
            {"id":"c","type":"paragraph","content":"그냥 글"},
            {"id":"d","type":"checkListItem","props":{"checked":false},"content":[]}
        ]);
        assert_eq!(items(&blocks), [Item { id: "a".into(), text: "견적서".into(), checked: false }, Item { id: "b".into(), text: "단가표".into(), checked: true }]);
    }
    #[test]
    fn FR71_carry_counts_board_days_only() {
        let dates: Vec<String> = ["2026-12-17", "2026-12-16", "2026-12-15", "2026-12-12", "2026-12-11"].map(String::from).into();
        let mut s = empty();
        assert!(observe(&mut s, "m", "2026-12-11", "2026-12-17", &[it("a", false), it("b", true)]));
        assert!(s["todos"]["b"].is_null(), "이미 끝낸 옛 할 일은 적지 않는다");
        assert!(!observe(&mut s, "m", "2026-12-11", "2026-12-17", &[it("a", false)]));
        // 12/13·14는 PC를 꺼서 판이 없다: 11, 12, 15, 16 = 4일.
        assert_eq!(carried("2026-12-11", "2026-12-17", &dates), 4);
        assert_eq!(stale(&s, "2026-12-17", &dates, &["a".into()], 3), [("a".to_string(), 4)]);
        assert!(stale(&s, "2026-12-17", &dates, &[], 3).is_empty(), "오늘 판에 없으면 묻지 않는다");
        s["todos"]["a"]["quiet"] = json!("2026-12-24");
        assert!(stale(&s, "2026-12-17", &dates, &["a".into()], 3).is_empty());
        // 새로 쓴 할 일은 오늘부터 센다.
        observe(&mut s, "m", "2026-12-17", "2026-12-17", &[it("a", false), it("n", false)]);
        assert_eq!(carried("2026-12-17", "2026-12-17", &dates), 0);
        assert!(stale(&s, "2026-12-17", &dates, &["n".into()], 1).is_empty());
    }
    #[test]
    fn FR71_done_and_reopen() {
        let mut s = empty();
        observe(&mut s, "m", "2026-12-14", "2026-12-14", &[it("a", false)]);
        observe(&mut s, "m", "2026-12-15", "2026-12-15", &[it("a", true)]);
        assert_eq!(s["todos"]["a"]["done"], "2026-12-15");
        observe(&mut s, "m", "2026-12-16", "2026-12-16", &[it("a", true)]);
        assert_eq!(s["todos"]["a"]["done"], "2026-12-15", "끝낸 날은 처음 체크한 날");
        observe(&mut s, "m", "2026-12-16", "2026-12-16", &[it("a", false)]);
        assert!(s["todos"]["a"]["done"].is_null());
        assert_eq!(s["todos"]["a"]["first"], "2026-12-14");
        // 지운 줄은 기록에서 빠진다. 다른 메모의 할 일은 그대로.
        observe(&mut s, "k", "2026-12-16", "2026-12-16", &[it("k1", false)]);
        assert!(observe(&mut s, "m", "2026-12-16", "2026-12-16", &[]));
        assert!(s["todos"]["a"].is_null() && !s["todos"]["k1"].is_null());
    }
    #[test]
    fn FR72_week_once_and_lists() {
        let dates: Vec<String> = ["2026-12-14", "2026-12-11"].map(String::from).into();
        assert_eq!(monday("2026-12-17"), "2026-12-14");
        assert_eq!(monday("2026-12-14"), "2026-12-14");
        assert_eq!(monday("2026-12-20"), "2026-12-14");
        let mut s = empty();
        // 월요일을 건너뛰고 수요일에 처음 켜도 그 주에 한 번.
        assert_eq!(last_week(&s, "2026-12-16", &dates), Some(("2026-12-07".into(), "2026-12-13".into())));
        s["week"] = json!("2026-12-14");
        assert_eq!(last_week(&s, "2026-12-17", &dates), None);
        assert_eq!(last_week(&empty(), "2026-12-17", &["2026-12-14".to_string()]), None, "지난주 판이 없으면 없음");
        observe(&mut s, "m", "2026-12-08", "2026-12-08", &[it("a", false), it("b", false), it("c", false)]);
        // 저장할 때마다 메모의 모든 줄이 함께 들어온다.
        observe(&mut s, "m", "2026-12-10", "2026-12-10", &[it("a", true), it("b", false), it("c", false)]);
        observe(&mut s, "m", "2026-12-15", "2026-12-15", &[it("a", true), it("b", true), it("c", false)]);
        observe(&mut s, "n", "2026-12-15", "2026-12-15", &[it("z", false)]);
        let open: Vec<String> = ["c", "z"].map(String::from).into();
        let (done, left) = week_lists(&s, "2026-12-07", "2026-12-13", &open);
        assert_eq!(done.iter().map(|v| v["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(left.iter().map(|v| v["id"].as_str().unwrap()).collect::<Vec<_>>(), ["c"]);
        assert!(week_lists(&s, "2026-12-07", "2026-12-13", &[]).1.is_empty(), "판에서 사라진 일은 남은 일이 아니다");
        prune(&mut s, "2027-01-05", &open);
        assert!(s["todos"]["a"].is_null() && !s["todos"]["c"].is_null());
        prune(&mut s, "2027-01-05", &[]);
        assert!(s["todos"]["c"].is_null());
    }
}
