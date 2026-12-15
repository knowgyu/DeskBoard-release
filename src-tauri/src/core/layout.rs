#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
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
    }
}
pub fn valid_id(s: &str) -> bool {
    s.strip_prefix("m_")
        .is_some_and(|s| s.parse::<ulid::Ulid>().is_ok())
}
pub fn valid_day(s: &str) -> bool {
    s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok()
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
        "pinned" | "locked" | "pasted" => v.is_boolean(),
        _ => false,
    }
}
