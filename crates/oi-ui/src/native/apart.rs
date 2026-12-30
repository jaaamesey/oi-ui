//! Scrolls what's drawn apart in the window's own thread, however busy the app is in the other.
use crate::{
    gpu::Over,
    layout::Axis,
    paint::Rect,
    scroll::{Course, Trail},
    stage::{Apart, ScrollBar},
};
use alloc::{sync::Arc, vec::Vec};

const AXES: [Axis; 2] = [Axis::X, Axis::Y];

/// What was drawn apart, as the thread with the window has it.
#[derive(Clone)]
pub(crate) struct Placed {
    pub id: u32,
    pub view: Rect,
    pub travel: [f64; 2],
    ends: [[f64; 2]; 2],
    corner: [f64; 2],
    /** On screen when it had travelled `from`. */
    taken: Arc<[(Rect, bool)]>,
    from: [f64; 2],
    bars: Arc<[ScrollBar]>,
    /** The last scroll from here that the app knew of when it drew this. */
    heard: u64,
}
impl Placed {
    pub fn new(a: &Apart, heard: u64) -> Self {
        let both = |v: (f64, f64)| [v.0, v.1];
        Placed {
            id: a.id,
            view: a.view,
            travel: both(a.travel),
            ends: a.ends.map(both),
            corner: both(a.corner),
            taken: Arc::from(&**a.taken.places),
            from: both(a.taken.from),
            bars: Arc::from(&*a.bars),
            heard,
        }
    }
    /// What goes over what's behind it once it has travelled this far, from the bottom up. `scale` is how many real pixels are in a unit.
    pub fn layers<'a>(
        &self,
        travel: [f64; 2],
        [inside, front]: [&'a wgpu::Texture; 2],
        scale: f64,
    ) -> impl Iterator<Item = Over<'a>> {
        let at = part(self.view, self.corner, travel, (inside.width(), inside.height()), scale);
        let ends = self.ends.map(|e| (e[0], e[1]));
        let bar = |b: &ScrollBar| Over::Bar {
            rect: b.at(b.along(ends, (travel[0], travel[1]))),
            color: b.color,
            inside: self.view,
            scale: scale as f32,
        };
        let bars: Vec<_> = self.bars.iter().map(bar).collect();
        let front = Over::Part(front, [0, 0], [0, 0, front.width(), front.height()]);
        at.map(|(from, to)| Over::Part(inside, from, to))
            .into_iter()
            .chain(bars)
            .chain([front])
    }
}

/// How far it has been scrolled here, and how that goes on.
#[derive(Default)]
pub(crate) struct Roll {
    at: Option<Placed>,
    /** What the app may not have heard of yet, counted. */
    sent: Vec<(u64, [f64; 2])>,
    count: u64,
    trail: Trail,
    held: bool,
    /** The glide after a trackpad, and how far along it is. */
    glides: [Option<(Course, f64)>; 2],
}
impl Roll {
    /// The app has drawn it anew, or something else, or nothing.
    pub fn place(&mut self, at: Option<Placed>) {
        match &at {
            Some(p) if self.id() == Some(p.id) => self.sent.retain(|s| s.0 > p.heard),
            // What was meant for another isn't for this one.
            _ => {
                self.stop();
                self.sent.clear()
            }
        }
        self.at = at
    }
    pub fn id(&self) -> Option<u32> {
        self.at.as_ref().map(|p| p.id)
    }
    fn travel(&self, p: &Placed, i: usize) -> f64 {
        let [least, most] = p.ends.map(|e| e[i]);
        // The app may have it past an edge, and that's up to it.
        let (least, most) = (least.min(p.travel[i]), most.max(p.travel[i]));
        let ahead: f64 = self.sent.iter().map(|s| s.1[i]).sum();
        (p.travel[i] + ahead).clamp(least, most)
    }
    /// How far it has travelled by now.
    pub fn travelled(&self) -> Option<[f64; 2]> {
        let p = self.at.as_ref()?;
        Some([0, 1].map(|i| self.travel(p, i)))
    }
    /// Whether something at this point scrolls it by so much, rather than something else or nothing.
    pub fn takes(&self, x: f32, y: f32, by: [f64; 2]) -> bool {
        let Some(p) = self.at.as_ref().filter(|p| p.view.contains(x, y)) else {
            return false;
        };
        let main = usize::from(by[1].abs() >= by[0].abs());
        let now = self.travel(p, main);
        let can = if by[main] > 0.0 {
            now < p.ends[1][main]
        } else {
            now > p.ends[0][main]
        };
        let along = [0, 1].map(|i| (self.travel(p, i) - p.from[i]) as f32);
        can && !p.taken.iter().any(|(r, along_with)| {
            let (dx, dy) = if *along_with { (along[0], along[1]) } else { (0.0, 0.0) };
            r.contains(x + dx, y + dy)
        })
    }
    /// Scrolls it, as far as it goes. That's what the app is to be told: which one, how many that makes, and how far.
    pub fn go(&mut self, by: [f64; 2]) -> Option<(u32, u64, [f64; 2])> {
        let p = self.at.as_ref()?;
        let went = [0, 1].map(|i| {
            let was = self.travel(p, i);
            let [least, most] = p.ends.map(|e| e[i]);
            (was + by[i]).clamp(least.min(was), most.max(was)) - was
        });
        if went == [0.0; 2] {
            return None;
        }
        self.count += 1;
        self.sent.push((self.count, went));
        Some((p.id, self.count, went))
    }
    pub fn is_held(&self) -> bool {
        self.held
    }
    /// Fingers on a trackpad move it.
    pub fn pull(&mut self, by: [f64; 2], now: f64) -> Option<(u32, u64, [f64; 2])> {
        if !self.held {
            self.stop();
            self.held = true
        }
        self.trail.note(by, now);
        self.go(by)
    }
    /// They've lifted, so it glides on.
    pub fn let_go(&mut self, now: f64) {
        if core::mem::take(&mut self.held) {
            let from = self.trail.end(now);
            self.glides = AXES.map(|a| {
                let speed = self.trail.speed(a, 1.0, now);
                (speed != 0.0).then(|| (Course::glide(from, 0.0, speed), 0.0))
            })
        }
    }
    pub fn stop(&mut self) {
        self.trail.clear();
        (self.held, self.glides) = (false, [None; 2])
    }
    pub fn is_gliding(&self) -> bool {
        self.glides.iter().any(Option::is_some)
    }
    /// Glides as far as it has by now.
    pub fn glide(&mut self, now: f64) -> Option<(u32, u64, [f64; 2])> {
        let by = [0, 1].map(|i| {
            let Some((course, was)) = &mut self.glides[i] else {
                return 0.0;
            };
            let at = course.at(now.min(course.until)).0;
            at - core::mem::replace(was, at)
        });
        let went = self.go(by);
        let far = went.map_or([0.0; 2], |w| w.2);
        for (i, g) in self.glides.iter_mut().enumerate() {
            // It's over, or there's no more to scroll.
            if g.is_some_and(|g| now >= g.0.until) || (far[i] - by[i]).abs() > 1e-6 {
                *g = None
            }
        }
        went
    }
}

/// Which part of a picture of the inside shows where, in real pixels: where that's in it, then the corner on screen, how wide it is and how high.
/// There's nothing to show where the app hasn't drawn yet.
fn part(view: Rect, corner: [f64; 2], travel: [f64; 2], size: (u32, u32), scale: f64) -> Option<([u32; 2], [u32; 4])> {
    let whole = |v: f64| libm::round(v * scale) as i64;
    let along = |from: f32, to: f32, i: usize, size: u32| {
        // As what's drawn in one goes.
        let start = whole(corner[i]) - whole(travel[i]);
        let (from, to) = (
            whole(from as f64).max(start).max(0),
            whole(to as f64).min(start + size as i64),
        );
        (to > from).then(|| [(from - start) as u32, from as u32, (to - from) as u32])
    };
    let x = along(view.x, view.right(), 0, size.0)?;
    let y = along(view.y, view.bottom(), 1, size.1)?;
    Some(([x[0], y[0]], [x[1], y[1], x[2], y[2]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn placed(id: u32, travel: f64, heard: u64) -> Option<Placed> {
        let taken: Vec<(Rect, bool)> = alloc::vec![
            (Rect::new(0.0, 0.0, 10.0, 10.0), false),
            (Rect::new(50.0, 300.0, 10.0, 10.0), true),
        ];
        Some(Placed {
            id,
            view: Rect::new(0.0, 0.0, 100.0, 100.0),
            travel: [0.0, travel],
            ends: [[0.0, 0.0], [0.0, 1000.0]],
            corner: [0.0, 0.0],
            taken: taken.into(),
            from: [0.0; 2],
            bars: Arc::from([]),
            heard,
        })
    }
    #[test]
    fn it_stays_where_it_is_while_the_app_catches_up() {
        let mut r = Roll::default();
        r.place(placed(1, 0.0, 0));
        assert_eq!(r.go([0.0, 30.0]), Some((1, 1, [0.0, 30.0])));
        assert_eq!(r.go([0.0, 20.0]), Some((1, 2, [0.0, 20.0])));
        assert_eq!(r.travelled().map(|t| t[1]), Some(50.0));
        // It has only heard of the first.
        r.place(placed(1, 30.0, 1));
        assert_eq!(r.travelled().map(|t| t[1]), Some(50.0));
        r.place(placed(1, 50.0, 2));
        assert_eq!(r.travelled().map(|t| t[1]), Some(50.0));
        // Another list isn't scrolled by what was meant for this one.
        r.go([0.0, 5.0]);
        r.place(placed(2, 7.0, 2));
        assert_eq!(r.travelled().map(|t| t[1]), Some(7.0));
    }
    /// What's put up goes by the picture it's put up with, also if that came before anyone said so.
    #[test]
    fn a_new_picture_shows_the_same_place() {
        let view = Rect::new(0.0, 0.0, 100.0, 100.0);
        let at = |r: &Roll| {
            let p = r.at.as_ref().expect("it was placed");
            let ([_, from], [_, to, ..]) = part(
                view,
                p.corner,
                r.travelled().expect("so it is somewhere"),
                (100, 400),
                1.0,
            )
            .expect("it shows");
            // Which part of the list is at the top.
            p.corner[1] + from as f64 - to as f64
        };
        let mut r = Roll::default();
        r.place(placed(1, 0.0, 0));
        r.go([0.0, 30.0]);
        assert_eq!(at(&r), 30.0);
        // The next has the stretch from 19 on, and knows of that.
        let next = placed(1, 30.0, 1).map(|p| Placed {
            corner: [0.0, 19.0],
            ..p
        });
        r.place(next.clone());
        assert_eq!(at(&r), 30.0);
        // Hearing of it twice does nothing.
        r.go([0.0, 5.0]);
        r.place(next);
        assert_eq!(at(&r), 35.0)
    }
    #[test]
    fn it_ends_where_the_list_does() {
        let mut r = Roll::default();
        r.place(placed(1, 990.0, 0));
        assert!(r.takes(30.0, 30.0, [0.0, 1.0]));
        assert_eq!(r.go([0.0, 30.0]), Some((1, 1, [0.0, 10.0])));
        assert!(!r.takes(30.0, 30.0, [0.0, 1.0]));
        assert!(r.takes(30.0, 30.0, [0.0, -1.0]))
    }
    #[test]
    fn what_wants_the_wheel_gets_it() {
        let mut r = Roll::default();
        r.place(placed(1, 0.0, 0));
        assert!(!r.takes(5.0, 5.0, [0.0, 1.0]));
        assert!(!r.takes(150.0, 5.0, [0.0, 1.0]));
        assert!(r.takes(55.0, 5.0, [0.0, 1.0]));
        // Now that's where the other one is.
        r.go([0.0, 300.0]);
        assert!(!r.takes(55.0, 5.0, [0.0, 1.0]))
    }
    #[test]
    fn it_glides_on_and_comes_to_rest() {
        let mut r = Roll::default();
        r.place(placed(1, 0.0, 0));
        for i in 0..8 {
            r.pull([0.0, 4.0], i as f64 * 10.0);
        }
        r.let_go(75.0);
        let far = |r: &Roll| r.travelled().map_or(0.0, |t| t[1]);
        let before = far(&r);
        let mut now = 75.0;
        while r.is_gliding() {
            now += 16.0;
            r.glide(now);
            assert!(now < 10_000.0)
        }
        assert!(far(&r) > before + 50.0)
    }
    #[test]
    fn nothing_shows_past_what_was_drawn() {
        let view = Rect::new(10.0, 10.0, 100.0, 50.0);
        assert_eq!(
            part(view, [10.0, 0.0], [0.0, 30.0], (200, 400), 2.0),
            Some(([0, 80], [20, 20, 200, 100]))
        );
        // It has been scrolled almost all the way out.
        assert_eq!(
            part(view, [10.0, 0.0], [0.0, 180.0], (200, 400), 2.0),
            Some(([0, 380], [20, 20, 200, 20]))
        );
        assert_eq!(part(view, [10.0, 0.0], [0.0, 200.0], (200, 400), 2.0), None);
        assert_eq!(
            part(view, [10.0, 0.0], [0.0, -40.0], (200, 400), 2.0),
            Some(([0, 0], [20, 80, 200, 40]))
        )
    }
}
