//! Scrolls what's drawn apart where the window is, however busy the app is where that is: in another thread, or a worker. Every host with a
//! window has it scroll like this, whatever moves it.
use crate::{
    layout::Axis,
    paint::Rect,
    scroll::{Course, Trail, band, unband},
    stage::{Apart, BAR_HOLD, Event, STRAY, ScrollBar},
    theme::Color,
};
use alloc::{sync::Arc, vec::Vec};

const AXES: [Axis; 2] = [Axis::X, Axis::Y];

/// What was drawn apart, as the thread with the window has it.
#[derive(Clone)]
pub(crate) struct Placed {
    pub id: u32,
    pub view: Rect,
    pub travel: [f64; 2],
    pub ends: [[f64; 2]; 2],
    pub corner: [f64; 2],
    /** Which part of the picture may be shown. */
    pub ready: Rect,
    /** All that the picture in front of it has, if there is one. */
    pub front: Option<Rect>,
    /** On screen when it had travelled `from`. */
    pub taken: Arc<[(Rect, bool)]>,
    pub from: [f64; 2],
    pub bars: Arc<[ScrollBar]>,
    /** The last scroll from here that the app knew of when it drew this. */
    pub heard: u64,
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
            ready: a.ready,
            front: (a.front.as_ref()).and_then(|f| f.frame.cmds().map(|c| c.reach()).reduce(Rect::union)),
            taken: Arc::from(&**a.taken.places),
            from: both(a.taken.from),
            bars: Arc::from(&*a.bars),
            heard,
        }
    }
}
/// What there is to tell the app.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum News {
    /// Which has been scrolled, how many that makes, and how far.
    Scrolled { of: u32, nth: u64, by: [f64; 2] },
    /// A pointer has hold of its scroll bar, or no longer has.
    Bar { of: u32, axis: Axis, on: bool },
    /// This finger turned out to be scrolling, so it's no longer pressing anything.
    Cancel(i32),
}

impl News {
    /// What that is to the app, which by now has this apart. What was meant for another is for nobody.
    pub fn event(self, apart: Option<u32>) -> Option<Event> {
        let ours = |id: u32| apart == Some(id);
        match self {
            News::Scrolled { of, by: [dx, dy], .. } => ours(of).then_some(Event::Scrolled { dx, dy }),
            News::Bar { of, axis, on } => (ours(of) || !on).then_some(Event::Bar { axis, on }),
            News::Cancel(id) => Some(Event::Cancel { id }),
        }
    }
}

/// What moves it by hand.
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    #[cfg(not(target_family = "wasm"))]
    Pad,
    Finger,
    /** Which way it goes, and where the bar was when it was taken. */
    Bar(Axis, f32),
}
/// A pointer that went down on it.
#[derive(Clone, Copy)]
struct Finger {
    id: i32,
    touch: bool,
    from: (f32, f32),
    last: (f32, f32),
    since: f64,
    /** The bar it's on, which it has once it has rested there a moment. */
    bar: Option<Axis>,
}
/// How it goes on by itself, and how far that has got.
#[derive(Clone, Copy)]
enum Way {
    Glides(Course, f64),
    /** Back to the edge it was pulled past. */
    Back(Course),
}

/// How far it has been scrolled here, and how that goes on. Everything here is about the one list that was drawn apart. Whatever isn't for that
/// is the app's.
#[derive(Default)]
pub(crate) struct Roll {
    at: Option<Placed>,
    /** What the app may not have heard of yet, counted. */
    sent: Vec<(u64, [f64; 2])>,
    count: u64,
    trail: Trail,
    held: Option<Hold>,
    finger: Option<Finger>,
    ways: [Option<Way>; 2],
    /** How far it has been pulled past an edge, and how much of that shows. */
    pulled: [f64; 2],
    past: [f64; 2],
    news: Vec<News>,
}
impl Roll {
    /// The app has drawn it anew, or something else, or nothing.
    pub fn place(&mut self, at: Option<Placed>) {
        match &at {
            Some(p) if self.id() == Some(p.id) => self.sent.retain(|s| s.0 > p.heard),
            // What was meant for another isn't for this one.
            _ => {
                self.let_go_bar();
                *self = Roll {
                    count: self.count,
                    news: self.news(),
                    ..Roll::default()
                }
            }
        }
        self.at = at
    }
    /// What there is to tell the app since last time.
    pub fn news(&mut self) -> Vec<News> {
        core::mem::take(&mut self.news)
    }
    pub fn placed(&self) -> Option<&Placed> {
        self.at.as_ref()
    }
    fn id(&self) -> Option<u32> {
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
        Some([0, 1].map(|i| self.travel(p, i) + self.past[i]))
    }
    /// Whether something at this point is for the list, rather than for something in it or in front of it.
    fn is_on(&self, x: f32, y: f32) -> Option<&Placed> {
        self.reaches(x, y, true)
    }
    /// Whether this point is in it, and not on something in front of it.
    #[cfg(target_family = "wasm")]
    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        self.reaches(x, y, false).is_some()
    }
    /// It, if nothing in front of it takes what's at this point. With `rows_too` nothing in it may either.
    fn reaches(&self, x: f32, y: f32, rows_too: bool) -> Option<&Placed> {
        let p = self.at.as_ref().filter(|p| p.view.contains(x, y))?;
        let along = [0, 1].map(|i| (self.travel(p, i) - p.from[i]) as f32);
        let taken = p.taken.iter().any(|(r, along_with)| {
            let (dx, dy) = if *along_with { (along[0], along[1]) } else { (0.0, 0.0) };
            (rows_too || !along_with) && r.contains(x + dx, y + dy)
        });
        (!taken).then_some(p)
    }
    /// The bar at this point. That lies over whatever is in the list.
    fn bar_at(&self, (x, y): (f32, f32), touch: bool) -> Option<Axis> {
        let p = self.reaches(x, y, false)?;
        let on = p.bars.iter().find(|b| self.is_on_bar(p, b, (x, y), touch));
        on.map(|b| b.axis)
    }
    /// Whether something at this point scrolls it by so much, rather than something else or nothing.
    pub fn takes(&self, x: f32, y: f32, by: [f64; 2]) -> bool {
        let Some(p) = self.is_on(x, y) else { return false };
        let main = usize::from(by[1].abs() >= by[0].abs());
        let now = self.travel(p, main);
        if by[main] > 0.0 {
            now < p.ends[1][main]
        } else {
            now > p.ends[0][main]
        }
    }
    /// Scrolls it, as far as it goes. That's how far.
    pub fn go(&mut self, by: [f64; 2]) -> [f64; 2] {
        let Some(p) = &self.at else { return [0.0; 2] };
        let went = [0, 1].map(|i| {
            let was = self.travel(p, i);
            let [least, most] = p.ends.map(|e| e[i]);
            (was + by[i]).clamp(least.min(was), most.max(was)) - was
        });
        if went != [0.0; 2] {
            let of = p.id;
            self.count += 1;
            self.sent.push((self.count, went));
            let nth = self.count;
            self.news.push(News::Scrolled { of, nth, by: went })
        }
        went
    }
    /// A wheel turns, which stops at the edges. Whether that was for this.
    pub fn wheel(&mut self, x: f32, y: f32, by: [f64; 2], now: f64) -> bool {
        let takes = self.takes(x, y, by);
        if takes {
            self.stop(now);
            self.go(by);
        }
        takes
    }

    /// A finger goes down, or a mouse button. True if that's for nobody else.
    pub fn down(&mut self, id: i32, (x, y): (f32, f32), touch: bool, now: f64) -> bool {
        if self.finger.is_some() {
            return self.is_dragging();
        }
        let moving = self.ways.iter().any(Option::is_some);
        let bar = self.bar_at((x, y), touch);
        // One that lands on it while it's moving stops it, and means nothing else, whatever is there.
        let catches = touch && moving && bar.is_none() && self.reaches(x, y, false).is_some();
        if !catches && bar.is_none() && self.is_on(x, y).is_none() {
            self.stop(now);
            return false;
        }
        self.finger = Some(Finger {
            id,
            touch,
            from: (x, y),
            last: (x, y),
            since: now,
            bar,
        });
        if catches {
            self.ways = [None; 2];
            for i in 0..2 {
                self.pulled[i] = self.past[i].signum() * unband(self.past[i].abs(), self.long(i))
            }
            self.trail.clear();
            self.held = Some(Hold::Finger);
            return true;
        }
        let finger = self.finger;
        self.stop(now);
        self.finger = finger.filter(|_| touch || bar.is_some());
        if let Some(axis) = bar.filter(|_| !touch) {
            self.take_bar(axis);
            return true;
        }
        false
    }
    /// It goes somewhere. True if that's for nobody else.
    pub fn moved(&mut self, id: i32, (x, y): (f32, f32), now: f64) -> bool {
        let Some(f) = self.finger.filter(|f| f.id == id) else {
            return false;
        };
        let by = [(f.last.0 - x) as f64, (f.last.1 - y) as f64];
        self.wait(now);
        if self.held.is_none() {
            let far = [(f.from.0 - x) as f64, (f.from.1 - y) as f64];
            if far[0].abs().max(far[1].abs()) <= STRAY as f64 {
                self.finger = Some(Finger { last: (x, y), ..f });
                return false;
            }
            if !self.takes(f.from.0, f.from.1, far) {
                self.finger = None;
                return false;
            }
            self.held = Some(Hold::Finger);
            self.news.push(News::Cancel(id))
        }
        self.finger = Some(Finger { last: (x, y), ..f });
        match self.held {
            Some(Hold::Bar(axis, along)) => self.pull_bar(axis, along, now),
            _ => self.pull(by, now),
        }
        true
    }
    /// It has lifted. True if that's for nobody else.
    pub fn up(&mut self, id: i32, now: f64) -> bool {
        let Some(f) = self.finger.take_if(|f| f.id == id) else {
            return false;
        };
        let held = self.held;
        match held {
            Some(Hold::Bar(axis, _)) => {
                self.let_go_bar();
                // A finger can throw the bar. A mouse puts it down.
                let ratio = self.at.as_ref().and_then(|p| ratio(p, axis)).filter(|_| f.touch);
                self.release(ratio.unwrap_or(0.0), now)
            }
            Some(_) => self.release(1.0, now),
            None => {}
        }
        held.is_some()
    }
    /// It's gone, and that's not because it was done.
    pub fn cancel(&mut self, id: i32, now: f64) {
        if self.finger.is_some_and(|f| f.id == id) {
            self.stop(now)
        }
    }
    /// Fingers on a trackpad move it.
    #[cfg(not(target_family = "wasm"))]
    pub fn pad(&mut self, by: [f64; 2], now: f64) {
        if self.held != Some(Hold::Pad) {
            self.stop(now);
            self.held = Some(Hold::Pad)
        }
        self.pull(by, now)
    }
    /// They've lifted, so it glides on.
    #[cfg(not(target_family = "wasm"))]
    pub fn pad_up(&mut self, now: f64) {
        if self.held == Some(Hold::Pad) {
            self.release(1.0, now)
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn is_padding(&self) -> bool {
        self.held == Some(Hold::Pad)
    }
    /// Whether a pointer that went down is moving it.
    pub fn is_dragging(&self) -> bool {
        matches!(self.held, Some(Hold::Finger | Hold::Bar(..)))
    }

    /// What there is to see is this long, one way.
    fn long(&self, i: usize) -> f64 {
        self.at
            .as_ref()
            .map_or(1.0, |p| if i == 0 { p.view.w } else { p.view.h }) as f64
    }
    fn pull(&mut self, by: [f64; 2], now: f64) {
        self.trail.note(by, now);
        // What it's past an edge by comes back first.
        let mut rest = by;
        for (pulled, rest) in self.pulled.iter_mut().zip(&mut rest) {
            let to = *pulled + *rest;
            if *pulled != 0.0 {
                (*pulled, *rest) = if to * *pulled > 0.0 { (to, 0.0) } else { (0.0, to) }
            }
        }
        let went = self.go(rest);
        for i in 0..2 {
            let goes = self.at.as_ref().is_some_and(|p| p.ends[1][i] > p.ends[0][i]);
            if goes {
                self.pulled[i] += rest[i] - went[i]
            }
            self.past[i] = self.pulled[i].signum() * band(self.pulled[i].abs(), self.long(i))
        }
    }
    /// How far along a bar shows. One that's held stays with the pointer.
    fn along(&self, p: &Placed, b: &ScrollBar) -> f32 {
        match (self.held, self.finger) {
            (Some(Hold::Bar(axis, along)), Some(f)) if axis == b.axis => (along + moved(&f, axis)).clamp(0.0, b.run),
            _ => {
                let to = [0, 1].map(|i| self.travel(p, i));
                b.along(p.ends.map(|e| (e[0], e[1])), (to[0], to[1]))
            }
        }
    }
    fn is_on_bar(&self, p: &Placed, b: &ScrollBar, (x, y): (f32, f32), touch: bool) -> bool {
        // A finger only finds one while that's showing.
        if b.run <= 0.0 || touch && b.color.a <= 0.0 {
            return false;
        }
        let (r, (reach, slack)) = (b.at(self.along(p, b)), if touch { (7.0, 3.0) } else { (3.0, 0.75) });
        let ((across, end), (along, from, to)) = match b.axis {
            Axis::Y => ((x, p.view.right()), (y, r.y, r.bottom())),
            Axis::X => ((y, p.view.bottom()), (x, r.x, r.right())),
        };
        across >= end - reach && along >= from - slack && along <= to + slack
    }
    fn take_bar(&mut self, axis: Axis) {
        let Some(p) = &self.at else { return };
        let Some(b) = p.bars.iter().find(|b| b.axis == axis) else {
            return;
        };
        let (of, along) = (p.id, self.along(p, b));
        if let Some(f) = &mut self.finger {
            f.from = f.last
        }
        self.trail.clear();
        self.held = Some(Hold::Bar(axis, along));
        self.news.push(News::Bar { of, axis, on: true })
    }
    fn let_go_bar(&mut self) {
        if let (Some(Hold::Bar(axis, _)), Some(of)) = (self.held, self.id()) {
            self.news.push(News::Bar { of, axis, on: false })
        }
    }
    /// The list goes to where the bar is in it, however long it turns out to be meanwhile.
    fn pull_bar(&mut self, axis: Axis, along: f32, now: f64) {
        let (Some(p), Some(f)) = (&self.at, &self.finger) else {
            return;
        };
        let i = axis as usize;
        let Some((b, ratio)) = p.bars.iter().find(|b| b.axis == axis).zip(ratio(p, axis)) else {
            return;
        };
        let to = p.ends[0][i] + (along + moved(f, axis)).clamp(0.0, b.run) as f64 * ratio;
        let mut by = [0.0; 2];
        by[i] = to - self.travel(p, i);
        self.trail.note(by, now);
        self.go(by);
    }
    /// It's let go of. `ratio` is how far it went for each unit the pointer did, or nothing if it's to stay there.
    fn release(&mut self, ratio: f64, now: f64) {
        self.held = None;
        let from = self.trail.end(now);
        self.ways = AXES.map(|a| {
            let i = a as usize;
            let speed = if ratio == 0.0 {
                0.0
            } else {
                self.trail.thrown(a, ratio, now)
            };
            if self.past[i] != 0.0 {
                Some(Way::Back(Course::back(from, self.past[i], speed)))
            } else {
                (speed != 0.0).then(|| Way::Glides(Course::glide(from, 0.0, speed), 0.0))
            }
        });
        self.pulled = [0.0; 2];
        self.trail.clear()
    }
    /// It stays where it is, or goes back to the edge it's past, and whatever had hold of it no longer does.
    pub fn stop(&mut self, now: f64) {
        self.let_go_bar();
        self.trail.clear();
        (self.held, self.finger, self.pulled) = (None, None, [0.0; 2]);
        let back = |past: f64| (past != 0.0).then(|| Way::Back(Course::back(now, past, 0.0)));
        self.ways = self.past.map(back)
    }
    /// A finger that rests on a bar for a moment has hold of it.
    fn wait(&mut self, now: f64) {
        if self.held.is_none()
            && let Some(f) = self.finger
            && let Some(axis) = f.bar.filter(|_| now - f.since >= BAR_HOLD)
        {
            self.news.push(News::Cancel(f.id));
            self.take_bar(axis)
        }
    }
    /// Goes on by itself for as long as it has by now. Whether there's more of that to come.
    pub fn go_on(&mut self, now: f64) -> bool {
        self.wait(now);
        let mut by = [0.0; 2];
        for i in 0..2 {
            match &mut self.ways[i] {
                Some(Way::Glides(c, was)) => {
                    let at = c.at(now.min(c.until)).0;
                    by[i] = at - core::mem::replace(was, at)
                }
                Some(Way::Back(c)) => self.past[i] = if now < c.until { c.at(now).0 } else { 0.0 },
                None => {}
            }
        }
        let went = self.go(by);
        for i in 0..2 {
            let left = by[i] - went[i];
            self.ways[i] = match self.ways[i] {
                // There's no more to scroll, so it swings past the edge.
                Some(Way::Glides(c, _)) if left.abs() > 1e-6 => {
                    self.past[i] = left;
                    Some(Way::Back(Course::back(now, left, c.at(now).1)))
                }
                Some(Way::Glides(c, _) | Way::Back(c)) if now >= c.until => None,
                way => way,
            }
        }
        self.ways.iter().any(Option::is_some) || self.held.is_none() && self.finger.is_some_and(|f| f.bar.is_some())
    }
    /// Its bars where they are now, from the bottom up, and what they're cut off at.
    pub fn bars(&self) -> Vec<(Rect, Color)> {
        let Some(p) = &self.at else { return Vec::new() };
        p.bars.iter().map(|b| (b.at(self.along(p, b)), b.color)).collect()
    }
    /// Which part of a picture of what's inside goes where, in real pixels: see [`part`].
    pub fn part(&self, size: (u32, u32), scale: f64) -> Option<([u32; 2], [u32; 4])> {
        let p = self.at.as_ref()?;
        part(p.view, p.corner, p.ready, self.travelled()?, size, scale)
    }
    /// The part of the picture in front that has anything in it, in real pixels: its corner, how wide it is and how high.
    pub fn front(&self, (w, h): (u32, u32), scale: f32) -> Option<[u32; 4]> {
        let all = self.at.as_ref()?.front?.scaled(scale);
        let along = |from: f32, to: f32, most: u32| {
            let from = libm::floorf(from).max(0.0) as u32;
            (from, (libm::ceilf(to).max(0.0) as u32).min(most).saturating_sub(from))
        };
        let ((x, w), (y, h)) = (along(all.x, all.right(), w), along(all.y, all.bottom(), h));
        (w > 0 && h > 0).then_some([x, y, w, h])
    }
}
/// How far a pointer has gone since it went down.
fn moved(f: &Finger, axis: Axis) -> f32 {
    match axis {
        Axis::X => f.last.0 - f.from.0,
        Axis::Y => f.last.1 - f.from.1,
    }
}
/// How far the list goes for each unit its bar does.
fn ratio(p: &Placed, axis: Axis) -> Option<f64> {
    let b = p.bars.iter().find(|b| b.axis == axis && b.run > 0.0)?;
    Some((p.ends[1][axis as usize] - p.ends[0][axis as usize]) / b.run as f64)
}

/// Which part of a picture of the inside shows where, in real pixels: where that's in it, then the corner on screen, how wide it is and how high.
/// There's nothing to show where the app hasn't drawn yet.
fn part(
    view: Rect,
    corner: [f64; 2],
    ready: Rect,
    travel: [f64; 2],
    size: (u32, u32),
    scale: f64,
) -> Option<([u32; 2], [u32; 4])> {
    let whole = |v: f64| libm::round(v * scale) as i64;
    let along = |from: f32, to: f32, i: usize, [first, last]: [f32; 2], size: u32| {
        // As what's drawn in one goes.
        let start = whole(corner[i]) - whole(travel[i]);
        let first = libm::ceil(first as f64 * scale) as i64;
        // The picture ends at a whole one, which the numbers can fall short of.
        let last = libm::floor(last as f64 * scale + 0.01) as i64;
        let (from, to) = (
            whole(from as f64).max(start + first).max(0),
            whole(to as f64).min(start + last.min(size as i64)),
        );
        (to > from).then(|| [(from - start) as u32, from as u32, (to - from) as u32])
    };
    let x = along(view.x, view.right(), 0, [ready.x, ready.right()], size.0)?;
    let y = along(view.y, view.bottom(), 1, [ready.y, ready.bottom()], size.1)?;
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
            ready: Rect::new(0.0, 0.0, 100.0, 400.0),
            front: None,
            taken: taken.into(),
            from: [0.0; 2],
            bars: Arc::from([ScrollBar {
                axis: Axis::Y,
                color: Color::hex(0x808080ff),
                rect: Rect::new(98.0, 0.0, 1.0, 20.0),
                run: 80.0,
            }]),
            heard,
        })
    }
    fn roll(travel: f64) -> Roll {
        let mut r = Roll::default();
        r.place(placed(1, travel, 0));
        r
    }
    fn at(r: &Roll) -> f64 {
        r.travelled().expect("it was placed")[1]
    }
    fn bar(on: bool) -> News {
        let axis = Axis::Y;
        News::Bar { of: 1, axis, on }
    }
    /// Until it's at rest, and by when that is.
    fn rest(r: &mut Roll, mut now: f64) -> f64 {
        while r.go_on(now) {
            now += 16.0;
            assert!(now < 20_000.0)
        }
        now
    }
    #[test]
    fn it_stays_where_it_is_while_the_app_catches_up() {
        let mut r = roll(0.0);
        r.go([0.0, 30.0]);
        r.go([0.0, 20.0]);
        let told = |nth, by| News::Scrolled {
            of: 1,
            nth,
            by: [0.0, by],
        };
        assert_eq!(r.news(), [told(1, 30.0), told(2, 20.0)]);
        assert_eq!(at(&r), 50.0);
        // It has only heard of the first.
        r.place(placed(1, 30.0, 1));
        assert_eq!(at(&r), 50.0);
        r.place(placed(1, 50.0, 2));
        assert_eq!(at(&r), 50.0);
        // Another list isn't scrolled by what was meant for this one.
        r.go([0.0, 5.0]);
        r.place(placed(2, 7.0, 2));
        assert_eq!(at(&r), 7.0);
        // Nor does what's counted start over, or the app could take one scroll for another.
        r.news();
        r.go([0.0, 1.0]);
        assert_eq!(
            r.news(),
            [News::Scrolled {
                of: 2,
                nth: 4,
                by: [0.0, 1.0]
            }]
        )
    }
    /// What's out of date isn't put up.
    #[test]
    fn only_what_is_ready_shows() {
        let mut r = Roll::default();
        r.place(placed(1, 100.0, 0).map(|p| Placed {
            ready: Rect::new(0.0, 80.5, 100.0, 139.5),
            ..p
        }));
        let size = (100, 400);
        assert_eq!(r.part(size, 1.0), Some(([0, 100], [0, 0, 100, 100])));
        r.go([0.0, 50.0]);
        assert_eq!(r.part(size, 1.0), Some(([0, 150], [0, 0, 100, 70])));
        r.go([0.0, -90.0]);
        assert_eq!(r.part(size, 1.0), Some(([0, 81], [0, 21, 100, 79])));
        r.go([0.0, 190.0]);
        assert_eq!(r.part(size, 1.0), None)
    }
    /// What's put up goes by the picture it's put up with, also if that came before anyone said so.
    #[test]
    fn a_new_picture_shows_the_same_place() {
        let row = |r: &Roll| {
            let ([_, from], [_, to, ..]) = r.part((100, 400), 1.0).expect("it shows");
            // Which part of the list is at the top.
            r.placed().expect("it was placed").corner[1] + from as f64 - to as f64
        };
        let mut r = roll(0.0);
        r.go([0.0, 30.0]);
        assert_eq!(row(&r), 30.0);
        // The next has the stretch from 19 on, and knows of that.
        let next = placed(1, 30.0, 1).map(|p| Placed {
            corner: [0.0, 19.0],
            ..p
        });
        r.place(next.clone());
        assert_eq!(row(&r), 30.0);
        // Hearing of it twice does nothing.
        r.go([0.0, 5.0]);
        r.place(next);
        assert_eq!(row(&r), 35.0)
    }
    #[test]
    fn a_wheel_stops_where_the_list_ends() {
        let mut r = roll(990.0);
        assert!(r.wheel(30.0, 30.0, [0.0, 30.0], 0.0));
        assert_eq!(at(&r), 1000.0);
        assert!(!r.wheel(30.0, 30.0, [0.0, 1.0], 0.0));
        assert!(r.wheel(30.0, 30.0, [0.0, -1.0], 0.0))
    }
    #[test]
    fn what_wants_the_wheel_gets_it() {
        let mut r = roll(0.0);
        let mut takes = |x, y| {
            let took = r.wheel(x, y, [0.0, 1.0], 0.0);
            r.go([0.0, if took { -1.0 } else { 0.0 }]);
            took
        };
        assert!(!takes(5.0, 5.0));
        assert!(!takes(150.0, 5.0));
        assert!(takes(55.0, 5.0));
        // Now that's where the other one is.
        r.go([0.0, 300.0]);
        assert!(!r.wheel(55.0, 5.0, [0.0, 1.0], 0.0))
    }
    #[test]
    fn a_finger_scrolls_throws_and_catches_it() {
        let mut r = roll(0.0);
        assert!(!r.down(7, (30.0, 90.0), true, 0.0), "the app hears of a press");
        assert!(!r.moved(7, (30.0, 89.0), 10.0), "that's hardly anything yet");
        for i in 1..6 {
            assert!(r.moved(7, (30.0, 90.0 - i as f32 * 8.0), 10.0 + i as f64 * 10.0))
        }
        assert_eq!(r.news()[0], News::Cancel(7), "so it's not a press any more");
        assert!(r.up(7, 61.0));
        r.go_on(200.0);
        let was = at(&r);
        assert!(was > 100.0, "it glides on: {was}");
        assert!(r.down(8, (30.0, 50.0), true, 200.0), "that only stops it");
        assert!(!r.go_on(400.0));
        assert_eq!(at(&r), was);
        r.moved(8, (30.0, 40.0), 410.0);
        assert_eq!(at(&r), was + 10.0);
        // Having rested, it isn't thrown.
        r.up(8, 900.0);
        rest(&mut r, 900.0);
        assert_eq!(at(&r), was + 10.0)
    }
    #[test]
    fn a_finger_pulls_it_past_the_edge_and_it_comes_back() {
        let mut r = roll(10.0);
        r.down(1, (30.0, 20.0), true, 0.0);
        r.moved(1, (30.0, 60.0), 16.0);
        assert!((-30.0..-1.0).contains(&at(&r)), "{}", at(&r));
        r.moved(1, (30.0, 25.0), 500.0);
        assert_eq!(at(&r), 5.0, "back to where the finger has it");
        r.moved(1, (30.0, 60.0), 600.0);
        r.up(1, 1000.0);
        rest(&mut r, 1000.0);
        assert_eq!(at(&r), 0.0);
        // Thrown at it, it swings past a little.
        r.go([0.0, 20.0]);
        r.down(2, (30.0, 20.0), true, 3000.0);
        for i in 1..4 {
            r.moved(2, (30.0, 20.0 + i as f32 * 5.0), 3000.0 + i as f64 * 8.0);
        }
        r.up(2, 3025.0);
        let mut least: f64 = 0.0;
        for i in 0..60 {
            r.go_on(3025.0 + i as f64 * 16.0);
            least = least.min(at(&r))
        }
        assert!(least < -1.0);
        rest(&mut r, 5000.0);
        assert_eq!(at(&r), 0.0)
    }
    #[test]
    fn a_mouse_has_the_bar_at_once() {
        let mut r = roll(0.0);
        assert!(!r.down(0, (90.0, 10.0), false, 0.0), "a mouse only scrolls by the bar");
        r.up(0, 1.0);
        assert!(r.down(0, (98.0, 10.0), false, 2.0));
        assert_eq!(r.news(), [bar(true)]);
        r.moved(0, (40.0, 50.0), 20.0);
        assert_eq!(at(&r), 500.0, "it's halfway along, wherever the mouse is across");
        assert_eq!(r.bars()[0].0.y, 40.0);
        // The list turns out twice as long. The bar stays with the mouse.
        let longer = placed(1, 500.0, 1).map(|p| Placed {
            ends: [[0.0, 0.0], [0.0, 2000.0]],
            ..p
        });
        r.place(longer);
        assert_eq!(r.bars()[0].0.y, 40.0);
        r.moved(0, (40.0, 300.0), 40.0);
        assert_eq!(at(&r), 2000.0);
        r.news();
        assert!(r.up(0, 41.0));
        assert_eq!(r.news(), [bar(false)]);
        assert!(!r.go_on(60.0), "it was put down, not thrown")
    }
    #[test]
    fn a_bar_lies_over_the_rows_but_not_over_what_is_in_front() {
        let with = |along: bool| {
            let mut r = Roll::default();
            let taken = Arc::from([(Rect::new(0.0, 0.0, 100.0, 100.0), along)]);
            r.place(placed(1, 0.0, 0).map(|p| Placed { taken, ..p }));
            r
        };
        assert!(with(true).down(0, (98.0, 10.0), false, 0.0));
        assert!(!with(false).down(0, (98.0, 10.0), false, 0.0));
        let mut r = with(true);
        assert!(!r.down(1, (50.0, 10.0), true, 0.0));
        r.moved(1, (50.0, 90.0), 20.0);
        assert_eq!(at(&r), 0.0, "beside the bar it's for what's in the row")
    }
    #[test]
    fn a_finger_stops_it_wherever_it_lands() {
        let mut r = roll(0.0);
        for i in 0..4 {
            r.pad([0.0, 60.0], i as f64 * 16.0)
        }
        r.pad_up(50.0);
        assert!(r.go_on(66.0), "it glides");
        // Something in it that takes input, and is there by now.
        let p = r.placed().cloned().map(|p| Placed {
            taken: Arc::from([(Rect::new(0.0, 0.0, 100.0, 1000.0), true)]),
            ..p
        });
        r.place(p);
        assert!(r.down(1, (50.0, 50.0), true, 70.0), "it's for nothing in there");
        assert!(!r.go_on(90.0) && r.up(1, 90.0));
        assert!(!r.down(1, (50.0, 50.0), true, 200.0), "and the next one is")
    }
    #[test]
    fn a_finger_that_rests_on_the_bar_can_throw_it() {
        let mut r = roll(0.0);
        assert!(!r.down(3, (96.0, 10.0), true, 0.0));
        assert!(r.go_on(16.0), "it asks for the frame in which it has it");
        r.go_on(130.0);
        assert_eq!(r.news(), [News::Cancel(3), bar(true)]);
        for i in 1..5 {
            assert!(r.moved(3, (96.0, 10.0 + i as f32 * 2.0), 130.0 + i as f64 * 10.0))
        }
        assert_eq!(at(&r), 100.0);
        r.up(3, 171.0);
        rest(&mut r, 171.0);
        assert!(at(&r) > 500.0, "{}", at(&r));
        // One that's on its way elsewhere isn't after the bar.
        let mut r = roll(500.0);
        r.down(3, (96.0, 50.0), true, 0.0);
        r.moved(3, (96.0, 40.0), 16.0);
        assert_eq!(at(&r), 510.0)
    }
    /// What the app was busy with can end what someone has in hand.
    #[test]
    fn a_list_that_goes_lets_go_of_its_bar() {
        let mut r = roll(0.0);
        r.down(0, (98.0, 10.0), false, 0.0);
        r.news();
        r.place(None);
        assert_eq!(r.news(), [bar(false)]);
        assert!(!r.moved(0, (98.0, 30.0), 10.0))
    }
    #[test]
    fn fingers_on_a_trackpad_glide_on() {
        let mut r = roll(0.0);
        for i in 0..8 {
            r.pad([0.0, 4.0], i as f64 * 10.0);
        }
        r.pad_up(75.0);
        let before = at(&r);
        rest(&mut r, 75.0);
        assert!(at(&r) > before + 50.0)
    }
    #[test]
    fn nothing_shows_past_what_was_drawn() {
        let view = Rect::new(10.0, 10.0, 100.0, 50.0);
        let all = Rect::new(0.0, 0.0, 100.0, 200.0);
        assert_eq!(
            part(view, [10.0, 0.0], all, [0.0, 30.0], (200, 400), 2.0),
            Some(([0, 80], [20, 20, 200, 100]))
        );
        // It has been scrolled almost all the way out.
        assert_eq!(
            part(view, [10.0, 0.0], all, [0.0, 180.0], (200, 400), 2.0),
            Some(([0, 380], [20, 20, 200, 20]))
        );
        assert_eq!(part(view, [10.0, 0.0], all, [0.0, 200.0], (200, 400), 2.0), None);
        assert_eq!(
            part(view, [10.0, 0.0], all, [0.0, -40.0], (200, 400), 2.0),
            Some(([0, 0], [20, 80, 200, 40]))
        )
    }
}
