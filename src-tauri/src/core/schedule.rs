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
/// 일정 알림을 놓쳤는가: 앱이 마지막으로 시계를 본 뒤에 울릴 때가 됐고, 일정이 아직 끝나지 않았다.
/// 이미 지난 시각에 새로 적은 일정은 마지막으로 본 때보다 앞이라 놓친 것이 아니다.
pub fn missed(at: i64, end: i64, last: i64, now: i64) -> bool {
    at > last && at <= now && end > now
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
    fn FR39_missed_event() {
        assert!(missed(100, 500, 0, 200), "꺼진 사이 시작한 회의");
        assert!(!missed(100, 150, 0, 200), "이미 끝난 회의");
        assert!(!missed(100, 500, 150, 200), "지난 시각에 새로 적은 일정");
        assert!(!missed(300, 500, 0, 200), "아직 안 된 일정");
    }
    #[test]
    fn FR39_missed() {
        assert!(!rings(100, 200, false));
        assert!(!rings(100, 101, true));
        assert!(rings(100, 101, false));
        assert!(!rings(200, 100, false))
    }
}
