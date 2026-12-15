pub fn next(boundary: i64, notes: &[i64], events: &[i64]) -> i64 {
    notes
        .iter()
        .copied()
        .chain(events.iter().map(|t| t - 300))
        .fold(boundary, i64::min)
}
pub fn rings(at: i64, now: i64, resumed: bool) -> bool {
    !resumed && (0..=5).contains(&(now - at))
}
#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR35_earliest() {
        assert_eq!(next(300, &[400, 200], &[450]), 150);
        assert_eq!(next(300, &[130], &[450]), 130);
        assert_eq!(next(300, &[], &[800]), 300);
        assert_eq!(next(300, &[], &[]), 300);
    }
    #[test]
    fn FR39_missed() {
        assert!(!rings(100, 200, false));
        assert!(!rings(100, 101, true));
        assert!(rings(100, 101, false));
        assert!(!rings(200, 100, false))
    }
}
