//! Frames as bytes. The app says what there is to draw, and whoever has the screen draws that, in another thread. Only what's different from the
//! last frame goes over.
use super::*;
use crate::{
    text::{self, Told},
    theme::{Gradient, Shape},
    web::wire::{Wire, fields, ways},
};

/// What the other side has by now.
#[derive(Default)]
pub(crate) struct Teller {
    found: Vec<Rc<Cmd>>,
    rides: Vec<Ridden>,
    text: Told,
    /** Whether the other side has anything at all. */
    began: bool,
}
impl Teller {
    /// What there is to say for it to have this frame, unless it has just that.
    pub(crate) fn tell(&mut self, f: &Frame) -> Option<Vec<u8>> {
        let same = |a: &Ridden, b: &Ridden| {
            Rc::ptr_eq(&a.ride, &b.ride) && (a.start, a.travel, a.apart) == (b.start, b.travel, b.apart)
        };
        if self.began
            && self.found.len() == f.found.len()
            && self.rides.len() == f.rides.len()
            && self.rides.iter().zip(&f.rides).all(|(a, b)| same(a, b))
            && self.found.iter().zip(&f.found).all(|(a, b)| Rc::ptr_eq(a, b))
        {
            return None;
        }
        let mut all = Vec::new();
        f.found.len().put(&mut all);
        // Mostly they're the same ones in the same order. Where they aren't, the rest is looked up.
        let mut by_place: Option<BTreeMap<*const Cmd, usize>> = None;
        let (mut next, mut run) = (0, 0..0);
        let flush = |run: &mut Range<usize>, all: &mut Vec<u8>| {
            if run.start < run.end {
                all.push(0);
                (run.start as u32, run.len() as u32).put(all)
            }
            *run = 0..0
        };
        for c in &f.found {
            let is = |i: usize| self.found.get(i).is_some_and(|o| Rc::ptr_eq(o, c));
            let at = if is(next) {
                Some(next)
            } else if self.found.get(next).is_some_and(|o| o.id == c.id) {
                None
            } else {
                by_place
                    .get_or_insert_with(|| self.found.iter().enumerate().map(|(i, c)| (Rc::as_ptr(c), i)).collect())
                    .get(&Rc::as_ptr(c))
                    .copied()
            };
            if let Some(at) = at {
                if run.end != at || run.start == run.end {
                    flush(&mut run, &mut all);
                    run = at..at
                }
                run.end += 1;
                next = at + 1
            } else {
                flush(&mut run, &mut all);
                next += 1;
                for i in &*c.items {
                    match i {
                        Item::Text { text, .. } => self.text.needs(text),
                        Item::Backdrop { letters: Some(text), .. } => self.text.needs(text),
                        _ => {}
                    }
                }
                all.push(1);
                c.put(&mut all)
            }
        }
        flush(&mut run, &mut all);
        f.rides.len().put(&mut all);
        for r in &f.rides {
            (r.ride.id, r.ride.view).put(&mut all);
            (r.ride.at.start, r.ride.at.end).put(&mut all);
            (r.start, r.travel).put(&mut all);
            r.apart.put(&mut all)
        }
        self.found.clone_from(&f.found);
        self.rides.clone_from(&f.rides);
        let mut to = Vec::new();
        core::mem::replace(&mut self.began, true).put(&mut to);
        self.text.put(&mut to);
        to.append(&mut all);
        Some(to)
    }
}

/// The last frame that was sent here, as it was sent.
#[derive(Default)]
pub(crate) struct Heard {
    found: Vec<Rc<Cmd>>,
}
impl Heard {
    /// Nothing if that makes no sense. Then it only goes on once it's told everything from the start.
    pub(crate) fn hear(&mut self, from: &mut &[u8]) -> Option<Frame> {
        if !bool::get(from)? {
            self.found.clear();
            text::start_over()
        }
        text::hear(from)?;
        let many = usize::get(from)?;
        let mut found = Vec::with_capacity(many);
        while found.len() < many {
            if u8::get(from)? == 0 {
                let (at, n) = <(u32, u32)>::get(from)?;
                found.extend_from_slice(self.found.get(at as usize..)?.get(..n as usize)?)
            } else {
                found.push(Rc::new(Cmd::get(from)?))
            }
        }
        self.found.clone_from(&found);
        let rides = (0..usize::get(from)?).map(|_| {
            let (id, view) = Wire::get(from)?;
            let (start, end) = Wire::get(from)?;
            let ride = Rc::new(Ride {
                id,
                el: None,
                from: (0.0, 0.0),
                view,
                at: start..end,
            });
            let (start, travel) = Wire::get(from)?;
            Some(Ridden {
                ride,
                start,
                travel,
                apart: bool::get(from)?,
            })
        });
        let rides = rides.collect::<Option<_>>()?;
        Some(Frame {
            found,
            rides,
            steps: None,
            late: None,
            laid: Laid::none(),
        })
    }
}
impl Frame {
    /// Has one of those that scroll be where whoever has the screen has it, with its bars there too, and says what to draw again for that.
    pub(crate) fn roll(
        self: &mut Rc<Self>,
        id: u32,
        travel: (f64, f64),
        bars: &[(Rect, Color)],
        screen: Rect,
    ) -> (Option<Moved>, Vec<Rect>) {
        let mut dirty = Dirty::new(screen);
        dirty.slack = true;
        let Some(i) = self.rides.iter().position(|r| r.ride.id == id) else {
            return (None, Vec::new());
        };
        let moved = if self.rides[i].travel == travel {
            None
        } else {
            Rc::make_mut(self).scroll(i, travel, &mut dirty)
        };
        let at = self.rides[i].ride.at.end;
        if let Some(c) = self.found.get(at).filter(|c| c.id == id | BARS) {
            let (x, y) = (c.x, c.y);
            self.relook(at, &Rc::new(boxes(bars, x, y)), (x, y), &mut dirty)
        }
        (moved, dirty.with(|| self.wholes()))
    }
    /// The same for one that isn't on screen yet, so there's nothing to draw again.
    pub(crate) fn rolled(mut self, id: u32, travel: (f64, f64), bars: &[(Rect, Color)]) -> Self {
        let Some(r) = self.rides.iter_mut().find(|r| r.ride.id == id) else {
            return self;
        };
        r.travel = travel;
        if let Some(c) = self.found.get_mut(r.ride.at.end).filter(|c| c.id == id | BARS) {
            let items = boxes(bars, c.x, c.y);
            let bounds = extent(&items, c.x, c.y, 0.0, c.clip.rect).map_or(Rect::new(c.x, c.y, 0.0, 0.0), |b| b.0);
            *c = Rc::new(Cmd {
                items: Rc::new(items),
                bounds,
                ..Cmd::clone(c)
            })
        }
        self
    }
}
/// Scroll bars as what's drawn at `x` and `y`.
fn boxes(bars: &[(Rect, Color)], x: f32, y: f32) -> Items {
    let one = |&(rect, color): &(Rect, Color)| Item::Box {
        rect: rect.at(-x, -y),
        r: rect.w.min(rect.h) / 2.0,
        color,
        stroke: 0.0,
        blur: 0.0,
        smooth: 0.0,
    };
    bars.iter().map(one).collect()
}

fields! {
    Cmd { id, items, x, y, clip, opacity, bounds, layer, whole, spread }
    Clip { rect, shape, r, smooth }
    Haze { from, to, degrees }
    Drop { rect, r, smooth, color }
    Form { m, to, far, adds }
    Gradient { shape, stops }
}
ways! {
    Layer { 0 Open, 1 Close(haze), 2 Mask(out), 3 Pose(form, blur) }
    Paint { 0 Flat(color), 1 Gradient(colors) }
    Shape { 0 Linear(degrees), 1 Radial(x, y) }
    Fit { 0 Cover, 1 Contain, 2 Stretch, 3 Tiled(width), 4 TileX, 5 TileY }
    Item {
        0 Box { rect, r, color, stroke, blur, smooth }, 1 Gradient { rect, r, colors, stroke, smooth }, 2 Arc { rect, line, from, sweep, color },
        3 Backdrop { rect, r, blur, glass, smooth, letters }, 4 Fused { shapes, by, blur, glass, shadow }, 5 Clip(rect),
        6 Text { text, x, y, color, stroke, inks }, 7 Icon { path, x, y, size, stroke, color },
        8 Image { ix, version, rect, crop, fit, pixelated, r, smooth },
    }
}
