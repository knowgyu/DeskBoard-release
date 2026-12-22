use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};
use serde_json::Value as V;
pub fn business(t: NaiveDateTime, minutes: i64) -> NaiveDate {
    (t - Duration::minutes(minutes)).date()
}
pub fn due(old: &str, t: NaiveDateTime, minutes: i64) -> Option<String> {
    let d = business(t, minutes).to_string();
    (d.as_str() > old).then_some(d)
}
/// 시간표에 미리 쓸 수 있는 마지막 날: 내일. 금·토요일에는 월요일까지.
pub fn plan_until(day: &str) -> Option<String> {
    let d: NaiveDate = day.parse().ok()?;
    let n = match d.weekday() {
        Weekday::Fri => 3,
        Weekday::Sat => 2,
        _ => 1,
    };
    Some((d + Duration::days(n)).to_string())
}
/// 글을 쓴 시각. 체크박스만 바꾼 저장은 `written`을 바꾸지 않는다(옛 메모는 `edited`).
fn edits(m: &V) -> impl Iterator<Item = i64> + '_ {
    let wrote = if m["written"].is_string() { "written" } else { "edited" };
    [wrote, "created"].into_iter().filter_map(|k| {
        Some(
            DateTime::parse_from_rfc3339(m[k].as_str()?)
                .ok()?
                .timestamp(),
        )
    })
}
pub fn last(ms: &[V], start: i64) -> Option<i64> {
    ms.iter().flat_map(edits).filter(|t| *t >= start).max()
}
fn unchecked(bs: &V) -> bool {
    bs.as_array().is_some_and(|arr| {
        arr.iter().any(|b| {
            b["type"] == "checkListItem" && b["props"]["checked"] != true
                || unchecked(&b["children"])
        })
    })
}
pub fn blank(m: &V) -> bool {
    // 글이 없거나, 내용 없는 체크박스 줄만 있는 메모(Ctrl+Shift+N 후 아무것도 안 쓴 것).
    m["kind"] == "text"
        && m["md"].as_str().is_some_and(|s| {
            s.lines().all(|l| {
                let t = l.trim();
                t.is_empty()
                    || ["- [ ]", "* [ ]", "+ [ ]", "- []", "* []"].contains(&t)
            })
        })
}
pub fn keep(m: &V, start: i64, last: Option<i64>) -> bool {
    m["pinned"] == true
        || m["torn"].is_object()
        || !blank(m) && keep_written(m, start, last)
}
fn keep_written(m: &V, start: i64, last: Option<i64>) -> bool {
    unchecked(&m["blocks"])
        || m["alarm"]["fired"] == false
        || m["alarm"]["missed"] == true
        || last.is_some_and(|t| edits(m).any(|e| e >= start && e >= t - 3600 && e <= t))
}
#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;
    use serde_json::json;
    #[test]
    fn FR21_boundary_and_skipped_days() {
        let now = |s: &str| s.parse::<NaiveDateTime>().unwrap();
        assert_eq!(
            business(now("2026-12-15T03:59:59"), 240).to_string(),
            "2026-12-14"
        );
        assert_eq!(
            business(now("2026-12-15T04:00:00"), 240).to_string(),
            "2026-12-15"
        );
        for (reason, t) in [
            ("start", "2026-12-15T05:00:00"),
            ("timer", "2026-12-15T04:00:00"),
            ("resume", "2026-12-15T06:00:00"),
            ("unlock", "2026-12-15T07:00:00"),
            ("skip", "2026-12-17T09:00:00"),
        ] {
            assert!(due("2026-12-14", now(t), 240).is_some(), "{reason}")
        }
        assert!(due("2026-12-15", now("2026-12-15T05:00:00"), 240).is_none());
    }
    #[test]
    fn FR21_four_rules_and_empty() {
        let start = 100000;
        assert!(keep(&json!({"pinned":true}), start, Some(start + 6000)));
        assert!(keep(&json!({"torn":{}}), start, None));
        assert!(keep(
            &json!({"blocks":[{"children":[{"type":"checkListItem","props":{"checked":false}}]}]}),
            start,
            None
        ));
        assert!(!keep(
            &json!({"blocks":[{"type":"checkListItem","props":{"checked":true}}]}),
            start,
            None
        ));
        assert!(keep(&json!({"alarm":{"fired":false}}), start, None));
        assert!(!keep(&json!({"alarm":{"fired":true}}), start, None));
        assert!(keep(&json!({"alarm":{"fired":true,"missed":true}}), start, None), "놓친 알림은 확인할 때까지 남는다");
        assert!(keep(
            &json!({"edited":"1970-01-02T03:46:40Z"}),
            start,
            Some(start + 3600)
        ));
        assert!(!keep(
            &json!({"edited":"1970-01-02T03:46:40Z"}),
            start,
            Some(start + 3601)
        ));
        assert_eq!(last(&[], start), None);
    }
    #[test]
    fn FR33_friday_plans_until_monday() {
        for (day, last) in [("2026-12-24", "2026-12-25"), ("2026-12-25", "2026-12-28"), ("2026-12-26", "2026-12-28"), ("2026-12-27", "2026-12-28")] {
            assert_eq!(plan_until(day).unwrap(), last);
        }
        assert!(plan_until("x").is_none());
    }
    #[test]
    fn FR21_checking_is_not_writing_and_blank_is_dropped() {
        let start = 100000;
        // 체크만 한 메모: edited는 퇴근 직전이지만 written은 아침이다.
        let checked = json!({"written":"1970-01-02T03:46:40Z","edited":"1970-01-02T05:20:00Z"});
        assert!(!keep(&checked, start, Some(start + 7200)));
        assert_eq!(last(&[checked], start), Some(start));
        assert!(!keep(
            &json!({"kind":"text","md":" \n","written":"1970-01-02T03:46:40Z"}),
            start,
            Some(start)
        ));
        assert!(!keep(
            &json!({"kind":"text","md":"","alarm":{"fired":false}}),
            start,
            None
        ));
        assert!(keep(&json!({"kind":"text","md":"","pinned":true}), start, None));
        // 빈 체크박스 한 줄은 빈 메모, 글이 있는 할 일은 남는다.
        let todo = |md: &str| json!({"kind":"text","md":md,"blocks":[{"type":"checkListItem","props":{"checked":false}}]});
        assert!(!keep(&todo("- [ ] \n"), start, None));
        assert!(keep(&todo("- [ ] 보고서"), start, None));
        assert_eq!(
            last(&[json!({"edited":"1970-01-01T00:00:00Z"})], start),
            None
        );
    }
}
