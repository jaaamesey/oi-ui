//! How something scrolls one way, in nothing but numbers. Whoever knows how far there is to go has it scroll like this: the app its elements,
//! and the thread with the window or the page the picture it was handed of one.
use crate::layout::Axis;
use alloc::vec::Vec;

/// Speed comes from this much of the finger's path, so one uneven event can't throw the list.
pub(crate) const TRAIL_MS: f64 = 80.0;
/// Nobody flicks faster than this, in units a millisecond. Events that were held up and come all at once can seem to. Flutter has the same.
const FASTEST: f64 = 2.0;
/// A finger turns round only once it has gone this far back. Less is it rolling off the glass.
const TURN: f64 = 1.0;
/// How stiff the spring is that pulls content back to its edge.
const STIFF: f64 = 0.012;
/// And the ones that take it to a child it stops at, and to what has focus, which is there in about 200 ms.
pub(crate) const SNAPS: f64 = 0.009;
pub(crate) const SHOWS: f64 = 0.03;
/// How much of its speed a glide loses each millisecond: what's left is 0.998 of it, of which this is the natural logarithm.
/// Slower than `STOPS` it has stopped, and nearer than `NEAR` a spring is there.
pub(crate) const SLOWING: f64 = 0.002002002670673079;
const STOPS: f64 = 0.005;
const NEAR: f64 = 0.02;
/// How far past the end content goes for each unit it would by hand, when it's the scroll bar that's pulled past its own.
/// And how fast it can be thrown there.
const BAR_GIVE: f64 = 0.3;
const BAR_FASTEST: f64 = 0.375;
/// How many times the finger's own speed a list keeps at most when its bar is thrown. In a long one the bar moves it thousands of times as fast,
/// and the slightest movement on letting go would send it off at `FASTEST`.
const BAR_THROW: f64 = 8.0;
/// How far past an edge the content shows when pulled `over` beyond it, and back.
fn band(over: f64, view: f64) -> f64 {
    (1.0 - 1.0 / (over * 0.55 / view + 1.0)) * view
}
fn unband(shown: f64, view: f64) -> f64 {
    (1.0 / (1.0 - (shown / view).min(0.99)) - 1.0) * view / 0.55
}
/// How far it goes past its edge with its bar held this far past the bar's own.
pub(crate) fn past_bar(over: f64, view: f64) -> f64 {
    over.signum() * band(over.abs(), view) * BAR_GIVE
}
/// Whether a pointer is on a bar: this far from the side the bar is at, and along it, where the bar goes `from` somewhere `to` somewhere.
pub(crate) fn is_on_bar(side: f32, along: f32, from: f32, to: f32, touch: bool) -> bool {
    let (reach, slack) = if touch { (7.0, 3.0) } else { (3.0, 0.0) };
    side <= reach && along >= from - slack && along <= to + slack
}

/// Where it is, from 0 to `end`, or past those for as long as it's pulled there or swings back.
#[derive(Clone, Copy, Default)]
pub(crate) struct Slide {
    /** Where a finger has it, which past an edge is further than it shows. */
    pulled: f64,
    pub at: f64,
    /** The furthest it could go when that was last looked at. */
    pub end: f64,
    /** How it goes on once it's let go, until it's there. */
    pub course: Option<Course>,
}
impl Slide {
    pub fn new(at: f64, end: f64) -> Self {
        Slide {
            pulled: at,
            at,
            end,
            course: None,
        }
    }
    /// Stops dead where it shows, past an edge or not, for a finger to go on from.
    pub fn catch(&mut self, view: f64) {
        let over = self.at - self.at.clamp(0.0, self.end);
        self.pulled = self.at - over + over.signum() * unband(over.abs(), view);
        self.course = None
    }
    pub fn pull(&mut self, by: f64, view: f64) {
        self.pulled += by;
        let edge = self.pulled.clamp(0.0, self.end);
        let over = self.pulled - edge;
        self.at = edge + over.signum() * band(over.abs(), view)
    }
    /// The same by its bar, which has it here, and this far past that edge.
    pub fn put(&mut self, at: f64, past: f64) {
        (self.pulled, self.at) = (at, at + past)
    }
    /// It was moved by something else, or the numbers have changed but nothing on screen. And this is how far there is to go by now.
    pub fn keep_up(&mut self, moved: f64, end: f64) {
        // With less in it than there was, it's no further past the end than before.
        let past = (self.at - self.end).max(0.0);
        let by = if end < self.end {
            moved.min(end + past - self.at)
        } else {
            moved
        };
        self.end = end;
        (self.pulled, self.at) = (self.pulled + by, self.at + by);
        if let Some(c) = &mut self.course {
            c.shift(by)
        }
    }
    /// Goes on by itself from here, this fast.
    pub fn let_go(&mut self, since: f64, speed: f64) {
        self.course = Some(Course::free(since, self.at, speed, self.end))
    }
    /// Goes on to where it is by `now`, one course after the other. `to` is where it's to be, if it's on its way somewhere.
    /// `max` is how far there is to go, which is only asked where it matters.
    pub fn go_on(&mut self, now: f64, to: Option<f64>, max: impl Fn() -> f64) {
        while let Some(c) = self.course {
            let (at, speed) = c.at(now);
            self.at = at;
            let next = match c.spring {
                // What it's on its way to has turned out to be somewhere else, or the edge has.
                Some((was, stiff)) => {
                    let aim = to.unwrap_or_else(|| if was <= 0.0 { 0.0 } else { max() });
                    if (aim - was).abs() > 1e-3 {
                        self.course = Some(match to {
                            Some(to) => Course::toward(now, at, speed, to, stiff, f64::INFINITY),
                            None => Course::free(now, at, speed, max()),
                        });
                        return;
                    }
                    if now < c.until {
                        return;
                    }
                    self.at = aim;
                    None
                }
                None => {
                    let max = max();
                    let edge = if c.speed > 0.0 { max } else { 0.0 };
                    if let Some(t) = c.reaches(edge).filter(|t| *t <= now.min(c.until)) {
                        Some(Course::spring(t, edge, c.at(t).1, edge, STIFF))
                    } else if at != at.clamp(0.0, max) && (at - edge) * c.speed > 0.0 {
                        // That edge wasn't there when it came past.
                        Some(Course::free(now, at, speed, max))
                    } else if now < c.until {
                        return;
                    } else {
                        self.at = c.at(c.until).0;
                        (self.at != self.at.clamp(0.0, max)).then(|| Course::free(c.until, self.at, 0.0, max))
                    }
                }
            };
            self.course = next
        }
    }
    /// When it goes on some other way.
    pub fn turns(&self, max: impl Fn() -> f64) -> Option<f64> {
        let c = self.course?;
        let edge = |c: &Course| c.reaches(if c.speed > 0.0 { max() } else { 0.0 });
        let edge = c.spring.is_none().then(|| edge(&c)).flatten();
        Some(edge.map_or(c.until, |t| t.min(c.until)))
    }
}

/// How something goes on by itself: where it is at any time follows from how it set off, and from nothing in between. So it makes no
/// difference how often anyone looks, and what ends it or takes over from it does so when it would have, between two frames too.
#[derive(Clone, Copy)]
pub(crate) struct Course {
    since: f64,
    from: f64,
    speed: f64,
    /** Where a spring takes it, and how stiff that is. Without one it slows down until it stops. */
    pub spring: Option<(f64, f64)>,
    /** When it's as good as there. */
    pub until: f64,
}
impl Course {
    pub fn glide(since: f64, from: f64, speed: f64) -> Self {
        let until = since + (libm::log(speed.abs() / STOPS) / SLOWING).max(0.0);
        Course {
            since,
            from,
            speed,
            spring: None,
            until,
        }
    }
    /// A spring that never swings past, but for what it's thrown away with.
    pub fn spring(since: f64, from: f64, speed: f64, to: f64, stiff: f64) -> Self {
        // It's never further than this many units at first, and as many more each millisecond, but for how the spring has given way.
        let (off, more) = ((from - to).abs(), (speed + stiff * (from - to)).abs());
        let mut takes = 0.0;
        for _ in 0..4 {
            takes = (libm::log((off + more * takes) / NEAR) / stiff).max(1.0 / stiff)
        }
        let until = if off == 0.0 && speed == 0.0 {
            since
        } else {
            since + takes
        };
        Course {
            since,
            from,
            speed,
            spring: Some((to, stiff)),
            until,
        }
    }
    /// Let go of between 0 and `max`, or past those, where it's pulled back unless it's thrown back in faster than that.
    fn free(since: f64, from: f64, speed: f64, max: f64) -> Self {
        let edge = from.clamp(0.0, max);
        let off = from - edge;
        if off == 0.0 || speed * off < 0.0 && speed.abs() > (STIFF * off.abs()).max(2.0 * STOPS) {
            Course::glide(since, from, speed)
        } else {
            Course::spring(since, from, speed, edge, STIFF)
        }
    }
    /// To somewhere it's to be, from `from`: stiffer if it's so fast that it would swing past, but no more than `most`.
    pub fn toward(since: f64, from: f64, speed: f64, to: f64, stiff: f64, most: f64) -> Self {
        let off = from - to;
        let needs = if speed * off < 0.0 { (speed / off).abs() } else { 0.0 };
        Course::spring(since, from, speed, to, needs.min(most).max(stiff))
    }
    /// Where it is, and how fast it's going.
    pub fn at(&self, now: f64) -> (f64, f64) {
        let t = (now - self.since).max(0.0);
        let Some((to, stiff)) = self.spring else {
            let left = libm::exp(-SLOWING * t);
            return (self.from + self.speed * (1.0 - left) / SLOWING, self.speed * left);
        };
        let (off, left) = (self.from - to, libm::exp(-stiff * t));
        let more = self.speed + stiff * off;
        (to + (off + more * t) * left, (self.speed - stiff * more * t) * left)
    }
    /// When a glide comes to `x`, if that's still ahead of where it set off and it gets that far.
    fn reaches(&self, x: f64) -> Option<f64> {
        let part = (x - self.from) * SLOWING / self.speed;
        (0.0..1.0)
            .contains(&part)
            .then(|| self.since - libm::log(1.0 - part) / SLOWING)
    }
    /// When it next comes past `x`, being just past it then.
    pub fn passes(&self, x: f64, now: f64) -> Option<f64> {
        let side = |t: f64| self.at(t).0 > x;
        // A spring turns round at most once.
        let turns = self.spring.map_or(self.until, |(to, stiff)| {
            self.since + 1.0 / stiff - (self.from - to) / (self.speed + stiff * (self.from - to))
        });
        let mut from = now;
        for to in [turns, self.until] {
            if to > from && side(from) != side(to) {
                let (mut before, mut after) = (from, to);
                for _ in 0..40 {
                    let mid = (before + after) / 2.0;
                    if side(mid) == side(from) {
                        before = mid
                    } else {
                        after = mid
                    }
                }
                return Some(after);
            }
            from = from.max(to)
        }
        None
    }
    /// The numbers have changed by this much, but nothing on screen.
    fn shift(&mut self, by: f64) {
        self.from += by;
        if let Some((to, _)) = &mut self.spring {
            *to += by
        }
    }
}

/// Where a finger has been lately: when, and how far it had pulled.
#[derive(Default)]
pub(crate) struct Trail(Vec<(f64, [f64; 2])>);
impl Trail {
    pub fn clear(&mut self) {
        self.0.clear()
    }
    pub fn note(&mut self, by: [f64; 2], now: f64) {
        let pulled = self.0.last().map_or([0.0; 2], |t| t.1);
        self.0.retain(|t| now - t.0 <= TRAIL_MS);
        self.0.push((now, [pulled[0] + by[0], pulled[1] + by[1]]));
    }
    /// It has lifted. When what it was doing goes on from: it went on moving until then, unseen, and starting only now would show as a stumble.
    pub fn end(&mut self, now: f64) -> f64 {
        // No longer ago than one of its moves took, or it had come to rest.
        let from = match &*self.0 {
            [.., a, b] => b.0.clamp(now - (b.0 - a.0), now),
            _ => now,
        };
        self.0.retain(|t| now - t.0 <= TRAIL_MS);
        from
    }
    /// How fast it was going one way as it lifted, if that's how far it goes for each `ratio` it pulls. What it did before it last turned round
    /// doesn't count.
    pub fn speed(&self, a: Axis, ratio: f64, now: f64) -> f64 {
        let Some(last) = self.0.last() else { return 0.0 };
        let (mut from, turn, i) = (last, TURN * ratio, a as usize);
        for t in self.0.iter().rev() {
            let (gone, more) = (last.1[i] - from.1[i], from.1[i] - t.1[i]);
            // Until it's clear which way it went, whatever is furthest off.
            if gone.abs() < turn {
                if (last.1[i] - t.1[i]).abs() >= gone.abs() {
                    from = t
                }
            } else if gone * more >= 0.0 {
                from = t
            } else if more.abs() > turn {
                break;
            }
        }
        if last.0 > from.0 {
            ((last.1[i] - from.1[i]) / (now - from.0) / ratio).clamp(-FASTEST, FASTEST)
        } else {
            0.0
        }
    }
    /// How fast it goes on once it's let go of. By the bar that's as fast as that took it, within reason.
    pub fn thrown(&self, a: Axis, ratio: f64, now: f64, it: &Slide) -> f64 {
        let v = self.speed(a, ratio, now);
        let out = if v < 0.0 { it.at <= 0.0 } else { it.at >= it.end };
        if out && ratio != 1.0 {
            v.clamp(-BAR_FASTEST, BAR_FASTEST)
        } else {
            (v * ratio.min(BAR_THROW)).clamp(-FASTEST, FASTEST)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretching_past_an_edge_can_be_undone() {
        for over in [1.0, 40.0, 300.0] {
            assert!((unband(band(over, 700.0), 700.0) - over).abs() < 1e-6)
        }
    }
}
