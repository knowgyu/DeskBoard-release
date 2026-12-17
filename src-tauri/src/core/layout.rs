#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR65_optional_collapsed_boolean() {
        let mut g = serde_json::json!([{"id":"g_1","title":"g","color":"blue"}]);
        assert!(valid_groups(&g));
        g[0]["collapsed"] = true.into();
        assert!(valid_groups(&g));
        g[0]["collapsed"] = "true".into();
        assert!(!valid_groups(&g));
    }
    #[test]
    fn FR63_edit_lock_is_separate() {
        assert!(valid_patch("editLock", &serde_json::json!(true)));
        assert!(!valid_patch("editLock", &serde_json::json!(1)));
        assert!(valid_patch("locked", &serde_json::json!(true)));
    }
    #[test]
    fn FR61_valid_paths() {
        assert!(valid_id("m_01JFV2XZ6CZKJZ27KJAVPX5000"));
        assert!(!valid_id("m_../bad"));
        assert!(valid_day("2026-12-15"));
        assert!(!valid_day("../other"));
    }
    #[test]
    fn FR08_reject_invalid_layout() {
        assert!(valid_patch("w", &serde_json::json!(240)));
        assert!(!valid_patch("w", &serde_json::json!(100)));
        assert!(valid_patch("w", &serde_json::json!(1200)));
        assert!(!valid_patch("h", &serde_json::json!(5000)));
        assert!(!valid_patch("home", &serde_json::json!("2026-12-14")));
        assert!(valid_patch("group", &serde_json::json!("g_01ABC")));
        assert!(valid_patch("group", &serde_json::Value::Null));
        assert!(!valid_patch("group", &serde_json::json!("../x")));
        assert!(valid_groups(&serde_json::json!([{"id":"g_1","title":"회의","color":"blue"}])));
        assert!(!valid_groups(&serde_json::json!([{"id":"g_1","title":"a","color":"blue"},{"id":"g_1","title":"b","color":"blue"}])));
        assert!(!valid_groups(&serde_json::json!([{"id":"g_1","title":"a","color":"red"}])));
    }
}
pub fn valid_id(s: &str) -> bool {
    s.strip_prefix("m_")
        .is_some_and(|s| s.parse::<ulid::Ulid>().is_ok())
}
pub fn valid_day(s: &str) -> bool {
    s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok()
}
/// 그룹 id: "g_" + 영숫자 1~40자.
pub fn valid_group(id: &str) -> bool {
    id.strip_prefix("g_")
        .is_some_and(|r| (1..=40).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphanumeric()))
}
/// 판의 그룹 목록: [{id, title(60자 이하), color}], id는 겹치지 않는다.
pub fn valid_groups(v: &serde_json::Value) -> bool {
    let Some(list) = v.as_array() else { return false };
    let mut seen = std::collections::HashSet::new();
    list.len() <= 200
        && list.iter().all(|g| {
            g["id"].as_str().is_some_and(|id| valid_group(id) && seen.insert(id.to_string()))
                && g["title"].as_str().is_some_and(|t| t.chars().count() <= 60)
                && g.get("collapsed").is_none_or(serde_json::Value::is_boolean)
                && valid_patch("color", &g["color"])
        })
}
pub fn valid_patch(k: &str, v: &serde_json::Value) -> bool {
    match k {
        "x" | "y" | "z" => v.is_number(),
        "w" => v.as_f64().is_some_and(|n| (160.0..=1600.0).contains(&n)),
        "h" => v.is_null() || v.as_f64().is_some_and(|n| (64.0..=2400.0).contains(&n)),
        "color" => matches!(
            v.as_str(),
            Some("white" | "yellow" | "green" | "blue" | "purple" | "pink" | "gray" | "orange")
        ),
        "alarm" => {
            v.is_null()
                || v["at"]
                    .as_str()
                    .is_some_and(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok())
                    && v["fired"].is_boolean()
        }
        "asked" => v
            .as_array()
            .is_some_and(|a| a.iter().all(serde_json::Value::is_string)),
        "editLock" | "pinned" | "locked" | "pasted" => v.is_boolean(),
        "group" => v.is_null() || v.as_str().is_some_and(valid_group),
        _ => false,
    }
}
