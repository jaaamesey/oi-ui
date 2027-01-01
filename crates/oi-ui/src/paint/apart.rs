//! A frame in three pictures: what's behind something that scrolls, what's in it, and what's in front. The one in the middle reaches past the
//! view, so whoever puts them on screen can go on scrolling by itself, and shows nothing where it isn't there yet.
use super::*;

/// The three of them, as [`Frame::cut`] makes them.
pub(crate) struct Cut {
    /** Along with what comes after it, unless some of that goes over it. */
    pub behind: Frame,
    pub inside: Frame,
    /** What comes after it, if some of that goes over it. And over all it isn't to show in, what's behind it. */
    pub front: Option<Frame>,
    /** The place its scroll bars have, which are in none of them. */
    pub bars: Rc<Cmd>,
}
/// Something that scrolls and could be drawn apart from the rest.
#[derive(Clone)]
pub(crate) struct Loose {
    /** Which of those that scroll it is. */
    pub nth: usize,
    pub el: Rc<El>,
    pub view: Rect,
    pub travel: (f64, f64),
}

impl Frame {
    /// The largest that `may`, and can be drawn apart without looking any different. Of two that are as large, it's the one that `was`.
    pub(crate) fn loose(&self, was: Option<&Rc<El>>, any: bool, may: impl Fn(&Rc<El>, Rect) -> bool) -> Option<Loose> {
        let can = |(nth, r): &(usize, &Ridden)| {
            let view = r.ride.view.rect;
            view.w >= 1.0
                && view.h >= 1.0
                && may(r.ride.el(), view)
                && (any || self.comes_off(*nth))
        };
        let is = |r: &Ridden| was.is_some_and(|e| Rc::ptr_eq(e, r.ride.el()));
        // Largest first, so that what comes after it isn't looked at.
        let mut all: SmallVec<[(usize, &Ridden); 4]> = self.rides.iter().enumerate().collect();
        all.sort_by(|a, b| {
            let area = |r: &Ridden| r.ride.view.rect.area();
            area(b.1).total_cmp(&area(a.1)).then(is(b.1).cmp(&is(a.1)))
        });
        all.into_iter().find(can).map(|(nth, r)| Loose {
            nth,
            el: r.ride.el().clone(),
            view: r.ride.view.rect,
            travel: r.travel,
        })
    }
    /// Where the bars are of something that scrolls.
    pub(crate) fn bars_at(&self, id: u32) -> (f32, f32) {
        let on = self.rides.iter().find(|r| r.ride.id == id);
        on.and_then(|r| self.found.get(r.ride.at.end)).map_or((0.0, 0.0), |c| (c.x, c.y))
    }
    /// Whether nothing in it or in front of it needs what's behind that to be drawn, and it isn't itself in something drawn apart.
    fn comes_off(&self, nth: usize) -> bool {
        let from = self.rides[nth].ride.at.start;
        let mut deep = 0;
        for (i, c) in self.found.iter().enumerate() {
            if i == from && deep > 0 {
                return false;
            }
            let ends = match c.layer.as_deref() {
                None => false,
                Some(Layer::Open) => {
                    deep += 1;
                    false
                }
                Some(_) => {
                    deep -= 1;
                    true
                }
            };
            if i < from {
                continue;
            }
            // Masks take away from what they're drawn on, and light adds to it.
            let needs = ends
                && deep == 0
                && matches!(
                    c.layer.as_deref(),
                    Some(Layer::Mask(_)) | Some(Layer::Pose(Form { adds: true, .. }, _))
                );
            if needs || c.items.iter().any(|i| i.behind().is_some()) {
                return false;
            }
        }
        true
    }
    /// Cuts it in three. The picture in the middle is as large as `size`. Its corner is where `corner` is on screen once `at` has been scrolled.
    pub(crate) fn cut(&self, nth: usize, corner: (f64, f64), at: (f64, f64), size: (f32, f32)) -> Cut {
        let it = &self.rides[nth];
        let of = it.ride.at.clone();
        let laid = NONE.with(Clone::clone);
        let part = |range: Range<usize>, rides: Vec<Ridden>| Frame {
            found: self.found[range].to_vec(),
            rides,
            steps: None,
            late: None,
            laid: laid.clone(),
        };
        let after = |by: usize| {
            self.rides[nth + 1..].iter().map(move |r| {
                let at = r.ride.at.start - by..r.ride.at.end - by;
                Ridden {
                    ride: Rc::new(r.ride.with(r.ride.view, at)),
                    ..r.clone()
                }
            })
        };
        let all = Rect::new(0.0, 0.0, size.0, size.1);
        let view = Clip {
            rect: all,
            shape: all,
            r: 0.0,
            smooth: 0.0,
        };
        let inside = Ridden {
            ride: Rc::new(it.ride.with(view, 0..of.len())),
            start: (it.start.0 - corner.0, it.start.1 - corner.1),
            travel: at,
            apart: it.apart,
        };
        // Whoever scrolls it moves its bars too, so they're not in front.
        let on = of.end + 1;
        let mut behind = part(0..of.start, self.rides[..nth].to_vec());
        let after_it = on..self.found.len();
        let covers = it.ride.view.r > 0.0;
        let front = if covers || self.part(after_it.clone()).any(|c| c.reach().meets(it.ride.view.rect)) {
            let mut front = part(after_it, after(on).collect());
            if covers {
                front.cover(&behind, &it.ride.view)
            }
            Some(front)
        } else {
            behind.found.extend_from_slice(&self.found[after_it]);
            behind.rides.extend(after(on - of.start));
            None
        };
        Cut {
            bars: self.found[of.end].clone(),
            behind,
            front,
            inside: part(of, alloc::vec![inside]),
        }
    }
    /// Begins with what's `behind` a view, wherever that's cut off inside of its box. So whoever puts something that moves in between needs to
    /// know of nothing but the box, whatever the rest is cut off by.
    fn cover(&mut self, behind: &Frame, view: &Clip) {
        // No element has these for a name.
        let edge = |nth: u32, items: Items, layer: Option<Layer>| {
            Rc::new(Cmd {
                id: u32::MAX - nth,
                items: Rc::new(items),
                x: 0.0,
                y: 0.0,
                clip: Clip {
                    rect: view.rect,
                    ..Clip::NONE
                },
                opacity: 1.0,
                bounds: view.rect,
                layer: layer.map(boxed::Box::new),
                whole: None,
                spread: 0.0,
            })
        };
        let full = || {
            [Item::Box {
                rect: view.rect,
                r: 0.0,
                color: Color::hex(0xffffffff),
                stroke: 0.0,
                blur: 0.0,
                smooth: 0.0,
            }]
            .into_iter()
            .collect()
        };
        let mut shape = edge(3, full(), None);
        Rc::make_mut(&mut shape).clip = *view;
        // The screen is white before anything is drawn.
        let before = [edge(0, Items::new(), Some(Layer::Open)), edge(1, full(), None)];
        let after = [
            edge(2, Items::new(), Some(Layer::Open)),
            shape,
            edge(4, Items::new(), Some(Layer::Mask(true))),
            edge(5, Items::new(), Some(Layer::Close(Haze::even(0.0)))),
        ];
        let by = before.len() + behind.found.len() + after.len();
        let on = |r: &Ridden, by: usize| Ridden {
            ride: Rc::new(r.ride.with(r.ride.view, r.ride.at.start + by..r.ride.at.end + by)),
            ..r.clone()
        };
        let under = behind.rides.iter().map(|r| on(r, before.len()));
        self.rides = under.chain(self.rides.iter().map(|r| on(r, by))).collect();
        let found = before.into_iter().chain(behind.found.iter().cloned()).chain(after);
        self.found.splice(0..0, found);
    }
    /// Around all there is to see. What's in something drawn apart shows where that goes.
    pub(crate) fn reach(&self) -> Option<Rect> {
        let mut deep = 0;
        let shown = self.cmds().filter_map(|c| {
            match c.layer.as_deref() {
                None => {}
                Some(Layer::Open) => deep += 1,
                Some(_) => deep -= 1,
            }
            (deep == 0).then(|| c.reach().intersect(c.clip.rect))
        });
        shown.reduce(Rect::union)
    }
}
impl Ride {
    fn with(&self, view: Clip, at: Range<usize>) -> Ride {
        Ride {
            id: self.id,
            el: self.el.clone(),
            from: self.from,
            view,
            at,
        }
    }
}
crate::local!(static NONE: Rc<Laid> = Laid::none());

impl Laid {
    /// Where on screen what's done over something that scrolls isn't for that, but for something in it or in front of it. It's true for what
    /// goes along.
    pub(crate) fn taken(&self, of: &Rc<El>, view: Rect) -> Vec<(Rect, bool)> {
        let mut found = Vec::new();
        let mut seen = false;
        for h in self.hits().iter() {
            if Rc::ptr_eq(&h.el, of) {
                seen = true;
                continue;
            }
            if !seen {
                continue;
            }
            let inside = h.ride.as_ref().is_some_and(|r| Rc::ptr_eq(r.el(), of));
            if inside && h.el.scroll.is_none() && !takes(&h.el) {
                continue;
            }
            let rect = if inside {
                h.rect()
            } else {
                h.rect().intersect(h.clip()).intersect(view)
            };
            if rect.area() > 0.0 {
                found.push((rect, inside))
            }
        }
        found
    }
}
/// Whether a finger that moves on it, or a wheel, is something it wants to know of.
fn takes(el: &El) -> bool {
    let s = &el.style;
    el.edit.is_some() || s.on_drag().is_some() || s.on_pull().is_some()
}
