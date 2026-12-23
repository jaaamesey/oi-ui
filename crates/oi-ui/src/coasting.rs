//! Tells a trackpad's own glide from fingers, which browsers don't say. Desktop Safari comes close: it sends
//! `scrollend` as the fingers leave, and again when the glide is over or they touch to stop it. Elsewhere it's a
//! guess: a glide only ever slows down, and smoothly, where fingers waver, speed up, or stop short.
use alloc::vec::Vec;

#[derive(Default)]
pub struct Coasting { /** When, and how fast in pixels a millisecond. */ trail: Vec<(f64, f32)>, last: f64, speed: f32, on: bool, lifted: Option<f64> }

/// What a `scrollend` was about.
#[derive(Debug, PartialEq)]
pub enum Over { Lifted, /** The glide was stopped short, by fingers. */ Caught, Ended }

/// Left alone, a glide ends in steps of a pixel: 0.12 a millisecond on a 120 Hz screen. One that ends any faster was stopped.
const CREEP: f32 = 0.15;

impl Coasting {
    /// Whether a movement at a time is part of a glide. `told` where the browser says when fingers leave.
    pub fn moved(&mut self, at: f64, by: f32, told: bool) -> bool {
        let gap = at - core::mem::replace(&mut self.last, at);
        // A glide starts right as the fingers leave.
        if let Some(t) = self.lifted.take() { self.on = at - t < 120.0 }
        if told {
            if gap > 0.0 { self.speed = by / gap as f32 }
            // Its end is told too, so this is only for one that got lost.
            self.on &= gap < 1000.0;
            return self.on
        }
        if gap > 120.0 { self.trail.clear(); self.on = false }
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
    /// The browser says the scrolling is over.
    pub fn over(&mut self, told: bool) -> Over {
        let was = core::mem::take(self);
        self.last = was.last;
        if !was.on { self.lifted = told.then_some(was.last); Over::Lifted } else if told && was.speed.abs() > CREEP { Over::Caught } else { Over::Ended }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn runs(moves: impl Iterator<Item = f32>) -> Vec<bool> { let mut c = Coasting::default(); moves.enumerate().map(|(i, by)| c.moved(1000.0 + i as f64 * 16.0, by, false)).collect() }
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
    fn safari_says_when_fingers_leave() {
        let mut c = Coasting::default();
        // Slowing down isn't leaving.
        for i in 0..20 { assert!(!c.moved(1000.0 + i as f64 * 16.0, 40.0 * libm::powf(0.95, i as f32), true)) }
        assert_eq!(c.over(true), Over::Lifted);
        // Nor does a glide end by faltering.
        for (at, by) in [(1320.0, 30.0), (1328.0, 31.0), (1360.0, 9.0), (1376.0, 20.0), (1600.0, 1.0)] { assert!(c.moved(at, by, true)) }
        assert_eq!(c.over(true), Over::Ended);
        // Fingers may be back at once.
        assert!(!c.moved(1616.0, 5.0, true));
        assert_eq!(c.over(true), Over::Lifted);
        assert!(c.moved(1632.0, 30.0, true));
        assert_eq!(c.over(true), Over::Caught);
        assert!(!c.moved(1700.0, 5.0, true));
        // Lifted from rest, there's no glide.
        assert_eq!(c.over(true), Over::Lifted);
        assert!(!c.moved(1900.0, 5.0, true));
    }
    #[test]
    fn touching_again_ends_it() {
        let glide = (0..12).map(|i| 60.0 * libm::powf(0.95, i as f32));
        let on = runs(glide.chain([50.0, 60.0, 55.0]));
        assert!(on[11] && !on[12], "{on:?}");
    }
}
