//! FR-74 끌던 창을 판에 넣으려는 것인지 가린다. 그냥 지나가는 창과 넣으려고 멈춘 창을 나눈다.

/// 이만큼 머물면 넣는다.
pub const HOLD: u64 = 250;
/// 머문 지 이만큼 지나면 안내를 보인다. 빠르게 지나가는 창에는 뜨지 않는다.
pub const HINT: f32 = 0.3;

/// 커서가 머문 자리. 손은 멈춰 있어도 조금씩 떨리므로 처음 자리에서 벗어난 거리로 본다.
#[derive(Clone, Copy, Default)]
pub struct Aim {
    at: (i32, i32),
    since: u64,
    ready: bool,
}
impl Aim {
    pub fn new(at: (i32, i32), now: u64) -> Self { Self { at, since: now, ready: false } }
    /// 얼마나 머물렀는지 0~1. 1이면 놓을 때 넣는다. slack은 떨림으로 보는 거리(픽셀).
    /// 한 번 차면 놓으려고 움직이는 정도(slack의 네 배)로는 풀리지 않는다.
    pub fn step(&mut self, p: (i32, i32), now: u64, slack: i32) -> f32 {
        let far = (p.0 - self.at.0).abs().max((p.1 - self.at.1).abs());
        if far > if self.ready { slack * 4 } else { slack } { *self = Self::new(p, now) }
        let fill = (now.saturating_sub(self.since) as f32 / HOLD as f32).min(1.);
        self.ready |= fill >= 1.;
        if self.ready { 1. } else { fill }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fr74_a_shaking_hand_still_counts() {
        let mut a = Aim::new((100, 100), 0);
        for (i, x) in [104, 97, 108, 101, 110].into_iter().enumerate() { assert!(a.step((x, 100), 40 * (i as u64 + 1), 14) < 1.) }
        assert_eq!(a.step((95, 106), HOLD, 14), 1.);
    }
    #[test]
    fn fr74_a_passing_window_never_fills_enough_to_hint() {
        let mut a = Aim::new((0, 0), 0);
        for i in 1..60 { assert!(a.step((i * 12, 0), i as u64 * 16, 14) < HINT) }
    }
    #[test]
    fn fr74_ready_survives_letting_go_but_not_leaving() {
        let mut a = Aim::new((0, 0), 0);
        assert_eq!(a.step((0, 0), 300, 14), 1.);
        assert_eq!(a.step((40, 20), 320, 14), 1.);
        assert_eq!(a.step((90, 0), 340, 14), 0.);
        assert!(a.step((90, 0), 400, 14) < 1.);
    }
}
