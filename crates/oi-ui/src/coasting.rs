//! Tells a trackpad's own glide from fingers, which browsers don't say: a glide only ever slows down, and
//! smoothly, where fingers waver, speed up, or stop short.
use alloc::vec::Vec;

#[derive(Default)]
pub struct Coasting { /** When, and how fast in pixels a millisecond. */ trail: Vec<(f64, f32)>, last: f64, on: bool, lifted: Option<f64> }

impl Coasting {
    /// Whether a movement at a time is part of a glide.
    pub fn moved(&mut self, at: f64, by: f32) -> bool {
        let gap = at - core::mem::replace(&mut self.last, at);
        if gap > 120.0 { self.trail.clear(); self.on = false }
        // A glide starts right as the fingers leave.
        if let Some(t) = self.lifted.take() { self.on = at - t < 120.0 }
        if !(4.0..=120.0).contains(&gap) { return self.on }
        let speed = by / gap as f32;
        if let Some(&(_, before)) = self.trail.last() {
            let ratio = speed / before;
            if ratio > 1.25 && (speed - before).abs() > 0.1 || ratio < 0.0 { self.on = false }
            if !(0.7..=1.06).contains(&ratio) { self.trail.clear() }
        }
        self.trail.push((at, speed));
        if self.trail.len() > 8 { self.trail.remove(0); }
        let (first, last) = (self.trail[0], (at, speed));
        if self.trail.len() >= 6 && last.0 - first.0 >= 60.0 && speed.abs() > 0.15 && (0.4..0.97).contains(&(last.1 / first.1)) { self.on = true }
        self.on
    }
    /// The browser says it's over. Safari says so when the fingers leave, before the glide.
    pub fn over(&mut self) { *self = Coasting { last: self.last, lifted: Some(self.last), ..Default::default() } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn runs(moves: impl Iterator<Item = f32>) -> Vec<bool> { let mut c = Coasting::default(); moves.enumerate().map(|(i, by)| c.moved(1000.0 + i as f64 * 16.0, by)).collect() }
    #[test]
    fn a_glide_is_noticed_soon() {
        let on = runs((0..60).map(|i| libm::roundf(60.0 * libm::powf(0.95, i as f32))));
        assert!(on[8..].iter().all(|o| *o), "{on:?}");
    }
    #[test]
    fn fingers_are_not_a_glide() {
        for moves in [&[10.0, 12.0, 9.0, 11.0, 10.0, 12.0, 11.0, 9.0, 12.0, 10.0][..], &[20.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0], &[30.0, 26.0, 19.0, 11.0, 5.0, 2.0, 1.0, 1.0], &[1.0; 12], &[5.0, 9.0, 16.0, 25.0, 31.0, 34.0, 33.0, 24.0, 13.0, 4.0]] {
            assert!(!runs(moves.iter().copied()).contains(&true), "{moves:?}")
        }
    }
    #[test]
    fn what_follows_leaving_is_a_glide() {
        let mut c = Coasting::default();
        assert!(!c.moved(1000.0, 30.0) && !c.moved(1016.0, 32.0));
        c.over();
        assert!(c.moved(1032.0, 31.0) && c.moved(1048.0, 30.0));
        c.over();
        assert!(!c.moved(1500.0, 5.0));
    }
    #[test]
    fn touching_again_ends_it() {
        let glide = (0..12).map(|i| 60.0 * libm::powf(0.95, i as f32));
        let on = runs(glide.chain([50.0, 60.0, 55.0]));
        assert!(on[11] && !on[12], "{on:?}");
    }
}
