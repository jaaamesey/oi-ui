//! Paint: each element's display items are one node, apart from layout. A frame walks what's visible,
//! compares it with the last one and redraws only the regions that differ.
use crate::{
    Str,
    blocks::Blocks,
    element::*,
    image::Fit,
    layout::{Axis::*, units, val},
    morph::{self, Field, Form, Mark},
    reactive::{Signal, untrack},
    rows::Rows,
    scroll,
    text::Shaped,
    theme::{Color, Gradient, Paint, Palette, Shape},
    window::{Live, Window},
};
use alloc::{
    borrow::Cow,
    boxed::{self, Box},
    collections::BTreeMap,
    rc::{Rc, Weak},
    vec::Vec,
};
use core::{
    cell::{Cell, Ref, RefCell},
    ops::Range,
};
use smallvec::SmallVec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }
    pub fn grow(self, by: f32) -> Self {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    pub fn at(self, x: f32, y: f32) -> Self {
        Rect::new(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn intersect(self, o: Rect) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect::new(
            x,
            y,
            (self.right().min(o.right()) - x).max(0.0),
            (self.bottom().min(o.bottom()) - y).max(0.0),
        )
    }
    pub fn union(self, o: Rect) -> Self {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub(crate) fn scaled(self, k: f32) -> Self {
        Rect::new(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    /// Whether all of another is inside.
    pub fn holds(self, o: Rect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    pub fn area(self) -> f32 {
        self.w * self.h
    }
    /// Whether they overlap.
    pub(crate) fn meets(self, o: Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// Colours along a text, each from an offset in bytes on to the next.
pub type Inks = Rc<[(usize, Color)]>;
/// Stretches of a text to underline.
pub type Marks = Rc<[(Range<usize>, Color)]>;

/// What the renderer draws. Coordinates are in units and local to the element.
#[derive(Clone, PartialEq)]
pub enum Item {
    /// `stroke` 0 fills; `blur` softens the edge for shadows; `smooth` is how gradually its corners start: 1 is as in Apple's.
    Box {
        rect: Rect,
        r: f32,
        color: Color,
        stroke: f32,
        blur: f32,
        smooth: f32,
    },
    /// A box in several colours, filled or `stroke` thick.
    Gradient {
        rect: Rect,
        r: f32,
        colors: Gradient,
        stroke: f32,
        smooth: f32,
    },
    /// Part of a ring with round ends, `line` thick. Both `from` and `sweep` are in turns, starting at the top.
    Arc {
        rect: Rect,
        line: f32,
        from: f32,
        sweep: f32,
        color: Paint,
    },
    /// What's behind the element, blurred, and seen through a lens `glass` thick. `blur` is how far it spreads, as in CSS.
    /// Or through letters, whose text starts at the corner of `rect`.
    Backdrop {
        rect: Rect,
        r: f32,
        blur: Haze,
        glass: f32,
        smooth: f32,
        letters: Option<Rc<Shaped>>,
    },
    /// Shapes of glass that run into each other once they're within `by`, with the shadows they cast together.
    Fused {
        shapes: Vec<Drop>,
        by: f32,
        blur: f32,
        glass: f32,
        shadow: Option<(f32, Color)>,
    },
    /// Cuts off whatever this element draws after it.
    Clip(Rect),
    /// `inks` changes the colour from some offset in the text on.
    /// Only the outline of its letters if there's a `stroke`.
    Text {
        text: Rc<Shaped>,
        x: f32,
        y: f32,
        color: Paint,
        stroke: f32,
        inks: Inks,
    },
    Icon {
        path: Str,
        x: f32,
        y: f32,
        size: f32,
        stroke: f32,
        color: Paint,
    },
    /// The part of a picture inside `crop`, in fractions of its size, which go past 1 where it repeats. `version` tells one set of pixels from the next.
    Image {
        ix: usize,
        version: u32,
        rect: Rect,
        crop: Rect,
        fit: Fit,
        /** Its pixels stay squares. */
        pixelated: bool,
        r: f32,
        smooth: f32,
    },
}

/// How far a blur spreads from one end of a box to the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Haze {
    pub from: f32,
    pub to: f32,
    pub degrees: f32,
}
impl Haze {
    pub fn even(by: f32) -> Self {
        Haze {
            from: by,
            to: by,
            degrees: 0.0,
        }
    }
    pub(crate) fn of(b: Option<&Val<Blur>>) -> Self {
        b.map_or(Haze::even(0.0), |b| {
            let b = b.get();
            Haze {
                from: units(b.from).max(0.0),
                to: units(b.to).max(0.0),
                degrees: b.degrees,
            }
        })
    }
    pub fn most(self) -> f32 {
        self.from.max(self.to)
    }
}

/// One of the shapes that glass flows between, and what colour it is there.
#[derive(Clone, Copy, PartialEq)]
pub struct Drop {
    pub rect: Rect,
    pub r: f32,
    pub smooth: f32,
    pub color: Color,
}

impl Item {
    /// What's behind it that it blurs, and by how much.
    pub(crate) fn behind(&self) -> Option<(Rect, Haze)> {
        match self {
            Item::Backdrop { rect, blur, .. } => Some((*rect, *blur)),
            Item::Fused { shapes, blur, .. } => {
                Some((shapes.iter().map(|d| d.rect).reduce(Rect::union)?, Haze::even(*blur)))
            }
            _ => None,
        }
    }
    pub(crate) fn bounds(&self) -> Rect {
        match self {
            Item::Clip(rect) | Item::Image { rect, .. } | Item::Arc { rect, .. } | Item::Backdrop { rect, .. } => *rect,
            // One thinner than a pixel can be drawn on the pixel before where it is.
            Item::Gradient { rect, .. } => rect.grow(0.25),
            Item::Fused { shapes, shadow, .. } => {
                let all = shapes
                    .iter()
                    .map(|d| d.rect)
                    .reduce(Rect::union)
                    .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
                shadow.map_or(all, |s| {
                    all.union(
                        shadows(s.0, false)
                            .map(|(dy, blur, _, by)| all.grow(by + blur * 1.5 + 0.25).at(0.0, dy))
                            .reduce(Rect::union)
                            .unwrap(),
                    )
                })
            }
            Item::Box { rect, blur, .. } => rect.grow(blur * 1.5 + 0.25),
            // Glyphs may overhang their advance box.
            Item::Text { text, x, y, .. } => Rect::new(*x, *y, text.width(), text.height).grow(text.overhang()),
            Item::Icon { x, y, size, .. } => Rect::new(*x, *y, *size, *size).grow(0.25),
        }
    }
    /// Around all that looks different if this turns into that: only the edge of a box that moved, or the letters that changed.
    fn apart(&self, o: &Item) -> Rect {
        let all = self.bounds().union(o.bounds());
        match (self, o) {
            (
                Item::Box {
                    rect: a,
                    r,
                    color,
                    stroke,
                    blur,
                    smooth,
                },
                Item::Box {
                    rect: b,
                    r: r2,
                    color: c2,
                    stroke: s2,
                    blur: b2,
                    smooth: m2,
                },
            ) if (r, color, stroke, blur, smooth) == (r2, c2, s2, b2, m2) && (a.x, a.y) == (b.x, b.y) => {
                // As far in as the corners, the line and the blur reach.
                let edge = r * ROUND + stroke + blur * 1.5 + 0.5;
                let (w, h) = (a.w.min(b.w), a.h.min(b.h));
                if w < edge * 2.0 || h < edge * 2.0 {
                    return all;
                }
                if a.w == b.w {
                    let y = a.y + h - edge;
                    Rect {
                        y,
                        h: all.bottom() - y,
                        ..all
                    }
                } else if a.h == b.h {
                    let x = a.x + w - edge;
                    Rect {
                        x,
                        w: all.right() - x,
                        ..all
                    }
                } else {
                    all
                }
            }
            (
                Item::Text {
                    text: a,
                    x,
                    y,
                    color: Paint::Flat(c),
                    stroke,
                    inks,
                },
                Item::Text {
                    text: b,
                    x: x2,
                    y: y2,
                    color: Paint::Flat(c2),
                    stroke: s2,
                    inks: i2,
                },
            ) if (x, y, stroke) == (x2, y2, s2) => {
                let ink = |inks: &Inks, c: &Color, at: usize| inks.iter().rev().find(|i| i.0 <= at).map_or(*c, |i| i.1);
                let Some((from, to)) = a.apart(b, |at| ink(inks, c, at) == ink(i2, c2, at)) else {
                    return all;
                };
                // They may overhang their place, as in `bounds`.
                let over = x - all.x;
                Rect {
                    x: x + from - over,
                    w: to - from + over * 2.0,
                    ..all
                }
            }
            _ => all,
        }
    }
}

impl Item {
    /// Whether it goes along with the size of the element that draws it, and so can be drawn as if that were another.
    pub(crate) fn spans(&self) -> bool {
        matches!(
            self,
            Item::Box { .. } | Item::Gradient { .. } | Item::Backdrop { letters: None, .. } | Item::Image { .. }
        )
    }
    /// How it would be if the element were `w` wider and `h` higher, with corners `by` rounder.
    pub(crate) fn sized(&self, w: f32, h: f32, by: f32) -> Item {
        let mut new = self.clone();
        match &mut new {
            Item::Box { rect, r, .. } | Item::Gradient { rect, r, .. } | Item::Backdrop { rect, r, .. } => {
                (rect.w, rect.h) = ((rect.w + w).max(0.0), (rect.h + h).max(0.0));
                *r = (*r + by).clamp(0.0, rect.w.min(rect.h) / 2.0)
            }
            Item::Image { rect, crop, fit, r, .. } => {
                // As large as it takes to cover that, if it did before.
                let (nw, nh) = (rect.w / crop.w.max(1e-6), rect.h / crop.h.max(1e-6));
                let covers = crop.w < 0.9999 || crop.h < 0.9999;
                (rect.w, rect.h) = ((rect.w + w).max(0.0), (rect.h + h).max(0.0));
                if *fit == Fit::Stretch {
                } else if fit.repeats() != [false; 2] {
                    *crop = fit.lay((nw, nh), rect.w, rect.h).1
                } else if covers || (rect.w * nh - rect.h * nw).abs() > nw * nh * 1e-4 {
                    let k = (rect.w / nw).max(rect.h / nh).max(1e-6);
                    (crop.w, crop.h) = (rect.w / (nw * k), rect.h / (nh * k));
                    (crop.x, crop.y) = ((1.0 - crop.w) / 2.0, (1.0 - crop.h) / 2.0)
                }
                *r = (*r + by).clamp(0.0, rect.w.min(rect.h) / 2.0)
            }
            _ => {}
        }
        new
    }
    /// All of it larger or smaller. Only for what `spans`.
    pub(crate) fn scaled(&self, k: f32) -> Item {
        let mut new = self.clone();
        match &mut new {
            Item::Box {
                rect, r, stroke, blur, ..
            } => {
                *rect = rect.scaled(k);
                *r *= k;
                *stroke *= k;
                *blur *= k
            }
            Item::Gradient { rect, r, stroke, .. } => {
                *rect = rect.scaled(k);
                *r *= k;
                *stroke *= k
            }
            Item::Backdrop { rect, r, .. } | Item::Image { rect, r, .. } => {
                *rect = rect.scaled(k);
                *r *= k
            }
            _ => {}
        }
        new
    }
    /// Something in between two lots of the same kinds of things.
    pub(crate) fn mixed(a: &[Item], b: &[Item], t: f32) -> Option<Items> {
        if a.len() != b.len() {
            return None;
        }
        let m = |a: f32, b: f32| a + (b - a) * t;
        let mr = |a: &Rect, b: &Rect| Rect::new(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w), m(a.h, b.h));
        let paint = |i: &Item| match i {
            Item::Box {
                rect,
                r,
                color,
                stroke,
                blur: 0.0,
                smooth,
            } => Some((*rect, *r, Paint::Flat(*color), *stroke, *smooth)),
            Item::Gradient {
                rect,
                r,
                colors,
                stroke,
                smooth,
            } => Some((*rect, *r, Paint::Gradient(colors.clone()), *stroke, *smooth)),
            _ => None,
        };
        a.iter()
            .zip(b)
            .map(|(a, b)| {
                Some(match (a, b) {
                    (
                        Item::Box {
                            rect,
                            r,
                            color,
                            stroke,
                            blur,
                            smooth,
                        },
                        Item::Box {
                            rect: rect2,
                            r: r2,
                            color: color2,
                            stroke: stroke2,
                            blur: blur2,
                            smooth: smooth2,
                        },
                    ) if (*stroke > 0.0) == (*stroke2 > 0.0) => Item::Box {
                        rect: mr(rect, rect2),
                        r: m(*r, *r2),
                        color: color.mix(*color2, t),
                        stroke: m(*stroke, *stroke2),
                        blur: m(*blur, *blur2),
                        smooth: m(*smooth, *smooth2),
                    },
                    (
                        Item::Backdrop {
                            rect,
                            r,
                            blur,
                            glass,
                            smooth,
                            ..
                        },
                        Item::Backdrop {
                            rect: rect2,
                            r: r2,
                            blur: blur2,
                            glass: glass2,
                            smooth: smooth2,
                            ..
                        },
                    ) => Item::Backdrop {
                        rect: mr(rect, rect2),
                        r: m(*r, *r2),
                        blur: Haze {
                            from: m(blur.from, blur2.from),
                            to: m(blur.to, blur2.to),
                            degrees: blur2.degrees,
                        },
                        glass: m(*glass, *glass2),
                        smooth: m(*smooth, *smooth2),
                        letters: None,
                    },
                    (
                        Item::Image {
                            ix,
                            rect,
                            crop,
                            r,
                            smooth,
                            ..
                        },
                        Item::Image {
                            ix: ix2,
                            version,
                            rect: rect2,
                            crop: crop2,
                            fit,
                            pixelated,
                            r: r2,
                            ..
                        },
                    ) if ix == ix2 => Item::Image {
                        ix: *ix,
                        version: *version,
                        rect: mr(rect, rect2),
                        crop: mr(crop, crop2),
                        fit: *fit,
                        pixelated: *pixelated,
                        r: m(*r, *r2),
                        smooth: *smooth,
                    },
                    _ => {
                        let ((rect, r, p, stroke, smooth), (rect2, r2, p2, stroke2, smooth2)) = (paint(a)?, paint(b)?);
                        if (stroke > 0.0) != (stroke2 > 0.0) {
                            return None;
                        }
                        let (rect, r, stroke, smooth) =
                            (mr(&rect, &rect2), m(r, r2), m(stroke, stroke2), m(smooth, smooth2));
                        match p.mix(&p2, t) {
                            Paint::Flat(color) => Item::Box {
                                rect,
                                r,
                                color,
                                stroke,
                                blur: 0.0,
                                smooth,
                            },
                            Paint::Gradient(colors) => Item::Gradient {
                                rect,
                                r,
                                colors,
                                stroke,
                                smooth,
                            },
                        }
                    }
                })
            })
            .collect()
    }
}

/// What a shadow is made of: how far down each part is, how far it spreads, how dark it is, and how much larger than what casts it.
/// There's a hint of where it touches, and a wide, soft one that's smaller, so that it only shows below. A glow has only that.
pub(crate) fn shadows(depth: f32, glow: bool) -> impl Iterator<Item = (f32, f32, f32, f32)> {
    [
        (depth * 0.125, depth * 0.375, 0.05, 0.0),
        (depth, depth * 3.0, if glow { 0.45 } else { 0.10 }, -depth * 0.375),
    ]
    .into_iter()
    .skip(glow as usize)
}

/// What an element draws. Nearly always that's one thing.
pub type Items = SmallVec<[Item; 1]>;

impl El {
    /// Whether this element draws anything itself.
    pub(crate) fn draws(&self) -> bool {
        let s = &self.style;
        !matches!(self.kind, Kind::V | Kind::H | Kind::Grid)
            || s.bg().is_some()
            || s.border().is_some()
            || s.outline().is_some()
            || s.shadow().is_some()
            || s.backdrop_blur().is_some()
            || s.glass().is_some()
            || s.fuse().is_some()
    }

    /// Text colour set by the nearest container that chose one.
    fn ink(&self) -> Color {
        if let Some(c) = self.style.ink() {
            return c.get();
        }
        self.parent
            .upgrade()
            .map_or_else(|| Palette::default().on_surface, |p| p.ink())
    }
    pub(crate) fn inks(&self) -> Inks {
        val(self.style.inks(), Rc::new([]))
    }
    /// The colours of the parts of a text that have one.
    fn span_inks(&self, color: Color) -> Inks {
        let Some(parts) = self.style.spans() else {
            return self.inks();
        };
        let (mut at, mut out) = (0, Vec::new());
        for p in parts.get().iter() {
            out.push((at, p.style.color().map_or(color, |c| c.get().first())));
            at += p.text.get().len()
        }
        out.into()
    }
    pub(crate) fn radius(self: &Rc<Self>) -> f32 {
        self.round(self.w(), self.h())
    }
    /// The same, for when its size is known already.
    fn round(&self, w: f32, h: f32) -> f32 {
        units(val(self.style.r(), Len::U(0.0))).min(w.min(h) / 2.0)
    }

    /// How deep its shadow is and what colour, and whether that makes it a glow.
    fn shade(&self) -> Option<(f32, Color, bool)> {
        let depth = self.style.shadow().map(|v| v.get().0).filter(|d| *d > 0.0)?;
        let glow = self.style.shadow_color().map(Val::get);
        Some((
            depth,
            glow.unwrap_or_else(|| {
                crate::reactive::Scope::run(self.scope, crate::reactive::ctx::<Palette>)
                    .it()
                    .shadow
            }),
            glow.is_some(),
        ))
    }
    fn fuses(&self) -> bool {
        units(val(self.style.fuse(), Len::U(0.0))) > 0.0
    }
    fn is_glass(&self) -> bool {
        self.kind != Kind::Text && !self.layer && self.style.glass().is_some()
    }
    /// All the glass right inside this, as one.
    fn fuse(self: &Rc<Self>) -> Option<Item> {
        let (mut shapes, mut thick, mut wide, mut shadow) = (Vec::new(), 0.0f32, 0.0625f32, None::<(f32, Color)>);
        for k in self.shown().0.iter().filter(|k| k.is_glass()) {
            let (s, at) = (&k.style, k.offset());
            let len = |v: Option<&Val<Len>>| units(val(v, Len::U(0.0)));
            // Glass doesn't fade: it shrinks away.
            let small = (1.0 - val(s.opacity(), Num(1.0)).0.clamp(0.0, 1.0)) * k.w().min(k.h()) / 2.0;
            let rect = Rect::new(at.0 as f32 + len(s.dx()), at.1 as f32 + len(s.dy()), k.w(), k.h()).grow(-small);
            if rect.w <= 0.0 || rect.h <= 0.0 {
                continue;
            }
            (thick, wide) = (thick.max(len(s.glass())), wide.max(Haze::of(s.backdrop_blur()).most()));
            if let Some((depth, color, _)) = k.shade().filter(|k| shadow.is_none_or(|s| k.0 > s.0)) {
                shadow = Some((depth, color))
            }
            shapes.push(Drop {
                rect,
                r: (k.radius() - small).max(0.0),
                smooth: s.smooth(),
                color: s.bg().map_or(Color::CLEAR, |b| b.get().first()),
            })
        }
        (!shapes.is_empty()).then(|| Item::Fused {
            shapes,
            by: units(val(self.style.fuse(), Len::U(0.0))),
            blur: wide,
            glass: thick,
            shadow,
        })
    }

    /// Kept for as long as the element is, so it takes no more room than there are items: usually one.
    pub(crate) fn compute_paint(self: &Rc<Self>) -> Items {
        let s = &self.style;
        let mut out = Items::new();
        let full = || Rect::new(0.0, 0.0, self.w(), self.h());
        let smooth = s.smooth();
        let fill = |rect, r, color| Item::Box {
            rect,
            r,
            color,
            stroke: 0.0,
            blur: 0.0,
            smooth,
        };
        // What's around it draws the glass this is part of.
        let fused = self.parent.upgrade().is_some_and(|p| p.fuses()) && self.is_glass();
        if let Some((depth, color, glow)) = self.shade().filter(|_| !fused) {
            for (dy, blur, a, by) in shadows(depth, glow) {
                out.push(Item::Box {
                    rect: full().grow(by.max(-self.w().min(self.h()) / 4.0)).at(0.0, dy),
                    r: (self.radius() + by).max(0.0),
                    color: color.alpha(a),
                    stroke: 0.0,
                    blur,
                    smooth,
                })
            }
        }
        let (mut blur, glass) = (Haze::of(s.backdrop_blur()), units(val(s.glass(), Len::U(0.0))).max(0.0));
        let blurs = blur.most() > 0.0;
        // Glass shows some of its own, however clear.
        if glass > 0.0 {
            blur = Haze::even(blur.most().max(0.0625))
        }
        if fused {
        } else if self.kind == Kind::Text && glass > 0.0 {
            let ([left, top, ..], text) = (self.pad(), self.lines());
            // As far as letters may stick out.
            let rect = Rect::new(left, top, text.width(), text.height);
            out.push(Item::Backdrop {
                rect,
                r: 0.0,
                blur,
                glass,
                smooth,
                letters: Some(text),
            })
        } else if blurs || glass > 0.0 {
            out.push(Item::Backdrop {
                rect: full(),
                r: self.radius(),
                blur,
                glass,
                smooth,
                letters: None,
            })
        }
        match s.bg().map(Val::get).filter(|_| !fused) {
            Some(Paint::Flat(c)) => out.push(fill(full(), self.radius(), c)),
            Some(Paint::Gradient(colors)) => out.push(Item::Gradient {
                rect: full(),
                r: self.radius(),
                colors,
                stroke: 0.0,
                smooth,
            }),
            None => {}
        }
        if self.fuses() {
            out.extend(self.fuse())
        }
        if self.kind == Kind::Img
            && let Some(p) = self.picture()
            && let Some(aspect) = p.aspect
        {
            let [left, top, right, bottom] = self.pad();
            let (w, h) = ((self.w() - left - right).max(0.0), (self.h() - top - bottom).max(0.0));
            let fit = val(s.fit(), Fit::Cover);
            let (rect, crop) = fit.lay(fit.one(aspect), w, h);
            let rect = rect.at(left, top);
            if w <= 0.0 && s.w().is_none() && self.parent.upgrade().is_some_and(|p| !p.definite(X)) {
                crate::reactive::warn(alloc::format!(
                    "image #{} can't be seen: pictures have no size of their own, and what it's in is only as wide as its content. Give either a width.",
                    self.id
                ))
            }
            if rect.area() > 0.0 {
                out.push(Item::Image {
                    ix: p.ix,
                    version: p.version,
                    rect,
                    crop,
                    fit,
                    pixelated: val(s.pixelated(), false),
                    r: self.radius(),
                    smooth,
                })
            }
        }
        if let Some(b) = s.border() {
            let color = val(s.border_color(), self.ink().alpha(0.2));
            out.push(Item::Box {
                rect: full(),
                r: self.radius(),
                color,
                stroke: units(b.get()),
                blur: 0.0,
                smooth,
            });
        }
        if let Some(o) = s.outline() {
            // It's there while it's 0 thick too, so that showing it takes no other look at everything on screen.
            let (line, color) = (units(o.get()).max(0.0), val(s.outline_color(), self.ink()));
            let r = self.radius();
            out.push(Item::Box {
                rect: full().grow(line),
                r: if r > 0.0 { r + line } else { 0.0 },
                color: if line > 0.0 { color } else { Color::CLEAR },
                stroke: line,
                blur: 0.0,
                smooth,
            });
        }
        let [left, top, ..] = self.pad();
        let paint = || val(s.color(), self.ink().into());
        let color = || paint().first();
        match self.kind {
            Kind::Text => {
                let lines = self.lines();
                let stroke = units(Len::U(val(s.stroke(), Num(0.0)).0));
                let (paint, color) = (paint(), color());
                // Letters of glass are only tinted if there's a colour.
                if s.glass().is_none() || s.color().is_some() {
                    out.push(Item::Text {
                        text: lines.clone(),
                        x: left,
                        y: top,
                        color: paint,
                        stroke,
                        inks: self.span_inks(color),
                    })
                }
                let mut under = |part: Range<usize>, share: f32, y: f32, thick: f32, color: Color| {
                    let parts = lines.stretches(part);
                    // The line crosses each line of text in turn.
                    let mut to_go = share * parts.iter().map(|p| p.1).sum::<f32>();
                    for (x, width, baseline) in parts {
                        let w = to_go.min(width).max(0.0);
                        let x = if lines.rtl() { x + width - w } else { x };
                        if w > 0.0 {
                            out.push(fill(Rect::new(left + x, top + baseline + y, w, thick), 0.0, color))
                        }
                        to_go -= width;
                    }
                };
                let ((below, thick), middle) = (lines.under(), -lines.line_height() * 0.21);
                let mut lined = |s: &Style, part: Range<usize>, color: Color| {
                    for (share, y, thick) in [(s.underline(), below, thick.max(0.25)), (s.strike(), middle, 0.375)] {
                        let share = val(share, Num(0.0)).0;
                        if share > 0.0 && !lines.curved() {
                            under(part.clone(), share, y, thick, color)
                        }
                    }
                };
                lined(s, 0..usize::MAX, color);
                let mut end = 0;
                if let Some(parts) = s.spans() {
                    for p in parts.get().iter() {
                        let from = end;
                        end += p.text.get().len();
                        lined(&p.style, from..end, p.style.color().map_or(color, |c| c.get().first()))
                    }
                }
            }
            // Nothing else could be drawn around it, so it shows by itself that the keyboard is on it.
            Kind::Part => {
                if s.focus_ring().is_none()
                    && s.on_click().is_some()
                    && *crate::animate::clocks().ringed.it() == self.id
                {
                    let (at, ink) = (
                        self.offset(),
                        self.said().and_then(|s| s.1).unwrap_or_else(|| {
                            self.parent
                                .upgrade()
                                .map_or(self.ink(), |p| val(p.style.color(), p.ink().into()).first())
                        }),
                    );
                    for r in self.pieces() {
                        out.push(Item::Box {
                            rect: r.at(-at.0 as f32, -at.1 as f32).grow(0.5),
                            r: 1.0,
                            color: ink,
                            stroke: 0.5,
                            blur: 0.0,
                            smooth: 0.0,
                        })
                    }
                }
            }
            Kind::Input => self.paint_input(&mut out, left, top, color()),
            Kind::Icon => out.push(Item::Icon {
                path: val(s.path(), "".into()),
                x: left,
                y: top,
                size: self.icon_size(),
                stroke: val(s.stroke(), Num(0.0)).0,
                color: paint(),
            }),
            // A layer borrows its container's shape.
            Kind::Fill | Kind::Stroke => {
                if let Some(p) = self.parent.upgrade() {
                    let w = if self.kind == Kind::Fill {
                        0.0
                    } else {
                        units(val(s.w(), Len::Hairline))
                    };
                    let out_by = match val(s.edge(), Edge::Inside) {
                        Edge::Inside => 0.0,
                        Edge::Center => w / 2.0,
                        Edge::Outside => w,
                    };
                    if self.kind == Kind::Stroke
                        && let Some(sweep) = s.sweep()
                    {
                        let from = val(s.from(), Num(0.0)).0;
                        out.push(Item::Arc {
                            rect: full().grow(out_by),
                            line: w,
                            from,
                            sweep: sweep.get().0.clamp(-1.0, 1.0),
                            color: paint(),
                        });
                        return out;
                    }
                    let r = p.radius();
                    let r = if r > 0.0 { r + out_by } else { 0.0 };
                    let (rect, smooth) = (full().grow(out_by), p.style.smooth());
                    out.push(match paint() {
                        Paint::Flat(color) => Item::Box {
                            rect,
                            r,
                            color,
                            stroke: w,
                            blur: 0.0,
                            smooth,
                        },
                        Paint::Gradient(colors) => Item::Gradient {
                            rect,
                            r,
                            colors,
                            stroke: w,
                            smooth,
                        },
                    });
                }
            }
            _ => {}
        }
        out
    }
}

/// The clip in force: a rectangle, plus one rounded shape inside it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clip {
    pub rect: Rect,
    pub shape: Rect,
    pub r: f32,
    pub smooth: f32,
}
impl Clip {
    /// Cuts nothing off.
    const NONE: Clip = Clip {
        rect: EVERYWHERE,
        shape: EVERYWHERE,
        r: 0.0,
        smooth: 0.0,
    };
    /// Cut down to an element. One without round corners leaves those there are as they were.
    pub(crate) fn within(self, el: &Rc<El>, rect: Rect) -> Self {
        let r = el.round(rect.w, rect.h);
        self.cut_to(rect, r, if r == 0.0 { 0.0 } else { el.style.smooth() })
    }
    fn cut_to(self, shape: Rect, r: f32, smooth: f32) -> Self {
        let rect = self.rect.intersect(shape);
        if r == 0.0 {
            Clip { rect, ..self }
        } else {
            Clip { rect, shape, r, smooth }
        }
    }
}

/// Blurring and masking mean drawing apart from the rest. Everything between an `Open` and its `Close` is a picture of its own,
/// which goes where the `Close` is with this much blur, from one end of its `x`, `y` and `whole` to the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layer {
    Open,
    Close(Haze),
    /** Ends an `Open` too: what's around it stays where this was drawn, or only where it wasn't. */
    Mask(bool),
    /** Goes somewhere else, turned or larger or smaller, and this blurred. */
    Pose(Form, f32),
}

#[derive(Clone)]
pub struct Cmd {
    pub id: u32,
    pub items: Rc<Items>,
    pub x: f32,
    pub y: f32,
    pub clip: Clip,
    pub opacity: f32,
    pub bounds: Rect,
    /** Few have one, so it's kept apart. */
    pub layer: Option<boxed::Box<Layer>>,
    /// What has to be drawn again as a whole when any of it is, as each pixel depends on many others.
    pub whole: Option<Rect>,
    /** How much further than its items `bounds` go, by what's around it being blurred. */
    pub spread: f32,
}
/// How far the smoothest corner reaches along the edges, for how round it is.
const ROUND: f32 = 1.3;
/// What a clip takes off something.
pub type Cut = ([f32; 4], [[f32; 2]; 4], [f32; 2]);
/// How far something blurred spreads. Past this it can't be seen.
pub(crate) const REACH: f32 = 3.0;
impl Cmd {
    /// All it has to do with: where it's drawn, and what it blurs or is part of.
    pub(crate) fn reach(&self) -> Rect {
        self.whole.map_or(self.bounds, |w| w.union(self.bounds))
    }
    fn same(&self, o: &Cmd) -> bool {
        (Rc::ptr_eq(&self.items, &o.items) || self.items == o.items)
            && (self.x, self.y, self.opacity) == (o.x, o.y, o.opacity)
            && self.layer == o.layer
            && self.whole == o.whole
            && self.cut_as(o)
    }
    /// Whether what's around it cuts it off in the same way, however large that is elsewhere.
    pub fn cut_as(&self, o: &Cmd) -> bool {
        // Most things are nowhere near an edge.
        let clear = |c: &Cmd| {
            let (b, s, far) = (c.bounds, c.clip.shape, c.clip.r * ROUND + 0.5);
            // A corner is only reached by what's near two sides.
            let across = b.x >= s.x + far && b.right() <= s.right() - far;
            let down = b.y >= s.y + far && b.bottom() <= s.bottom() - far;
            b.area() > 0.0 && c.clip.rect.grow(-0.5).holds(b) && (c.clip.r == 0.0 || across || down)
        };
        self.clip == o.clip || clear(self) && clear(o) || self.cut().is_some_and(|c| o.cut() == Some(c))
    }
    /// The sides and corners of its clip that reach it: left, top, right and bottom, then where each corner is and how round.
    pub fn cut(&self) -> Option<Cut> {
        let all = self
            .items
            .iter()
            .map(Item::bounds)
            .reduce(Rect::union)?
            .at(self.x, self.y)
            .grow(0.25);
        let Clip {
            rect,
            shape: s,
            r,
            smooth,
        } = self.clip;
        let far = r * ROUND;
        // The corners of something this small depend on its size.
        if r > 0.0 && s.w.min(s.h) < far * 2.0 {
            return None;
        }
        let side = |reaches: bool, at: f32| if reaches { at } else { f32::MAX };
        let (left, top, right, bottom) = (
            all.x < s.x + far,
            all.y < s.y + far,
            all.right() > s.right() - far,
            all.bottom() > s.bottom() - far,
        );
        let corner = |reaches: bool, x: f32, y: f32| if r > 0.0 && reaches { [x, y] } else { [f32::MAX; 2] };
        let corners = [
            corner(left && top, s.x, s.y),
            corner(right && top, s.right(), s.y),
            corner(left && bottom, s.x, s.bottom()),
            corner(right && bottom, s.right(), s.bottom()),
        ];
        let round = if corners.iter().any(|c| c[0] < f32::MAX) {
            [r, smooth]
        } else {
            [0.0; 2]
        };
        Some((
            [
                side(all.x < rect.x, rect.x),
                side(all.y < rect.y, rect.y),
                side(all.right() > rect.right(), rect.right()),
                side(all.bottom() > rect.bottom(), rect.bottom()),
            ],
            corners,
            round,
        ))
    }
    /// Where only a different clip shows, for something that's otherwise the same: what one of them cuts off, and the corners of both. `None` if that's hard to say.
    fn uncut(&self, o: &Cmd) -> Option<smallvec::SmallVec<[Rect; 4]>> {
        if self.clip == o.clip {
            return Some(Default::default());
        }
        let (a, b) = (self.cut()?, o.cut()?);
        let mut out = smallvec::SmallVec::new();
        let (all, both) = (self.bounds.union(o.bounds), self.clip.rect.intersect(o.clip.rect));
        if a.0 != b.0 {
            if both.area() <= 0.0 {
                out.push(all)
            } else {
                let part = |x: f32, y: f32, r: f32, b: f32| Rect {
                    x,
                    y,
                    w: (r - x).max(0.0),
                    h: (b - y).max(0.0),
                };
                out.extend(
                    [
                        part(all.x, all.y, both.x, all.bottom()),
                        part(both.right(), all.y, all.right(), all.bottom()),
                        part(both.x, all.y, both.right(), both.y),
                        part(both.x, both.bottom(), both.right(), all.bottom()),
                    ]
                    // Up to a pixel of the screen is shared with what's on the other side of an edge.
                    .into_iter()
                    .filter(|r| r.area() > 0.0)
                    .map(|r| r.grow(0.25).intersect(all)),
                )
            }
        }
        if (a.1, a.2) != (b.1, b.2) {
            for (at, round) in [(a.1, a.2), (b.1, b.2)] {
                let far = round[0] * ROUND + 0.25;
                for (i, c) in at.iter().enumerate().filter(|(_, c)| c[0] < f32::MAX) {
                    let (x, y) = (
                        if i % 2 == 0 { c[0] - 0.25 } else { c[0] - far },
                        if i < 2 { c[1] - 0.25 } else { c[1] - far },
                    );
                    out.push(
                        Rect {
                            x,
                            y,
                            w: far + 0.25,
                            h: far + 0.25,
                        }
                        .intersect(all),
                    )
                }
            }
        }
        Some(out)
    }
    /// What has to be drawn again now that this is `new`.
    fn changed(&self, new: &Cmd, may_spread: bool, dirty: &mut Dirty) {
        // Where it's all drawn again anyway, or none of it shows, it doesn't matter what's different.
        if dirty.is_all || [self.bounds, new.bounds].into_iter().all(|b| dirty.has(b)) || self.same(new) {
            return;
        }
        // Only what's different in it, such as the caret of a field, if it's all where it was.
        let place = |c: &Cmd| (c.x, c.y, c.opacity, c.layer.is_none() && c.whole.is_none());
        if place(self) == place(new)
            && place(new).3
            && let Some(uncut) = self.uncut(new)
        {
            let alike = |a: &mut dyn Iterator<Item = (&Item, &Item)>| a.take_while(|(a, b)| a == b).count();
            let start = alike(&mut self.items.iter().zip(new.items.iter()));
            let (old, now) = (&self.items[start..], &new.items[start..]);
            let end = alike(&mut old.iter().rev().zip(now.iter().rev()));
            let rest = || old[..old.len() - end].iter().chain(&now[..now.len() - end]);
            // What something around it blurs reaches further than what it's made of.
            let spreads = |c: &Cmd| {
                c.items
                    .iter()
                    .map(Item::bounds)
                    .reduce(Rect::union)
                    .is_none_or(|b| b.at(c.x, c.y).intersect(c.clip.rect) != c.bounds)
            };
            if !rest().any(|i| matches!(i, Item::Clip(_))) && !(may_spread && (spreads(self) || spreads(new))) {
                dirty.extend(uncut);
                let (old, now) = (&old[..old.len() - end], &now[..now.len() - end]);
                if old.len() == now.len() {
                    return dirty.extend(
                        old.iter()
                            .zip(now)
                            .map(|(a, b)| a.apart(b).at(new.x, new.y).intersect(new.clip.rect))
                            .filter(|b| b.area() > 0.0),
                    );
                }
                return dirty.extend(
                    rest()
                        .map(|i| i.bounds().at(new.x, new.y).intersect(new.clip.rect))
                        .filter(|b| b.area() > 0.0)
                        .reduce(Rect::union),
                );
            }
        }
        dirty.extend([self.bounds, new.bounds])
    }
}

const EVERYWHERE: Rect = Rect::new(-65536.0, -65536.0, 131072.0, 131072.0);

/// Something that scrolls. What's in it was found as if it never had, and nothing cut it off, so it's the same wherever it's scrolled to.
pub(crate) struct Ride {
    el: Rc<El>,
    /** Where it was found from. That's the start, but for what's so far from there that an `f32` couldn't say where it is. */
    from: (f64, f64),
    /** What it's seen through. */
    view: Clip,
    /** Its commands. The one after those is its scroll bars. */
    at: Range<usize>,
}
impl Ride {
    /// How far apart the places are that things are found from.
    const FAR: f64 = 1024.0;
    /// How far everything in it is from where it was found.
    pub(crate) fn by(&self) -> (f64, f64) {
        let by = |a, from: f64| from - scroll::offset(&self.el, a);
        (by(X, self.from.0), by(Y, self.from.1))
    }
    fn step(&self) -> Step {
        let (x, y) = (scroll::place(&self.el, X), scroll::place(&self.el, Y));
        Step {
            start: (self.from.0 - x.grown, self.from.1 - y.grown),
            travel: (x.travel, y.travel),
            bars: Rc::new(scroll::bars(&self.el, (x.offset, y.offset))),
        }
    }
    /// Where a clip in it is on screen.
    pub(crate) fn clip(&self, c: &Clip, by: (f64, f64)) -> Clip {
        self.cut(c.at(by.0 as f32, by.1 as f32))
    }
    fn cut(&self, c: Clip) -> Clip {
        let rect = c.rect.intersect(self.view.rect);
        if c.r == 0.0 {
            Clip { rect, ..self.view }
        } else {
            Clip { rect, ..c }
        }
    }
    /// Something in it where it is on screen. What's `within` something drawn apart isn't cut off by itself.
    fn put(&self, c: &Cmd, within: bool, (x, y): (f32, f32)) -> Cmd {
        let mut c = c.clone();
        (c.x, c.y) = (c.x + x, c.y + y);
        (c.bounds, c.clip) = (c.bounds.at(x, y), c.clip.at(x, y));
        c.whole = c.whole.map(|r| r.at(x, y));
        if let Some(Layer::Pose(f, _)) = c.layer.as_deref_mut() {
            *f = f.along(x, y)
        }
        if !within {
            c.clip = self.cut(c.clip);
            if c.layer.is_none() {
                c.bounds = c.bounds.intersect(c.clip.rect)
            }
        }
        c
    }
}
/// How far something has scrolled, which is all that a step changes.
#[derive(Clone)]
pub(crate) struct Step {
    /** How far everything in it would be from where it was found if it had never been scrolled. */
    start: (f64, f64),
    /** How far back from there it is, which is what whatever draws may round. */
    travel: (f64, f64),
    bars: Rc<Items>,
}
#[derive(Clone)]
struct Ridden {
    ride: Rc<Ride>,
    start: (f64, f64),
    travel: (f64, f64),
    /** Whether anything in it is drawn apart, so that how deep each is in those matters. */
    apart: bool,
}
impl Ridden {
    /// How far everything in it is drawn from where it was found, if it can only have scrolled by what `whole` makes of that.
    fn drawn(&self, whole: impl Fn(f64) -> f64) -> (f32, f32) {
        let ((x, y), (tx, ty)) = (self.start, self.travel);
        ((x - whole(tx)) as f32, (y - whole(ty)) as f32)
    }
    /// How far everything in it is from where it was found.
    fn by(&self) -> (f64, f64) {
        (self.start.0 - self.travel.0, self.start.1 - self.travel.1)
    }
}
/// Something in a frame that has scrolled, for whatever draws it. What's in it stays as it was `found`, and only `travel` is different after
/// each step. So whatever is made of those can be kept, and put where it goes.
pub struct Scrolled<'a> {
    /** Which of `found` are in it. */
    pub at: Range<usize>,
    /** What those are seen through, on screen. */
    pub view: &'a Clip,
    /** How far they are from where they were found, but for having been scrolled. */
    pub start: (f64, f64),
    /** How far back from there they are. */
    pub travel: (f64, f64),
    /** Whether any of them are drawn apart. */
    pub apart: bool,
}

#[derive(Clone)]
pub struct Hit {
    pub el: Rc<El>,
    rect: Rect,
    clip: Rect,
    /** What it scrolls along with. */
    ride: Option<Rc<Ride>>,
    /** Whether it has to be asked how far it has moved, which `rect` leaves out. */
    loose: bool,
}
/// What was found to press: one thing, or all in one of these.
pub(crate) enum Press {
    One(Hit),
    Set(Rc<Set>),
    /** A row of an `atomic` list that rests. What's in it isn't there until it's asked for. */
    Resting(Box<Rested>),
}
/// Where that is, and its number.
pub(crate) struct Rested {
    list: Rc<Rows>,
    row: u32,
    corner: (f64, f64),
    size: (f32, f32),
    clip: Clip,
    ride: Option<Rc<Ride>>,
}
pub struct Hits<'a>(Ref<'a, Blocks<Press>>);
impl Hits<'_> {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = Hit> {
        self.0.iter().flat_map(|p| {
            let (one, set) = match p {
                Press::One(h) => (Some(h.clone()), None),
                Press::Set(s) => (None, Some(s.hits())),
                Press::Resting(_) => (None, None),
            };
            one.into_iter().chain(set.into_iter().flatten())
        })
    }
    /// The topmost at a point that's still here.
    pub(crate) fn at(&self, x: f32, y: f32) -> Option<Rc<El>> {
        let (mut last, mut there) = (None, (x, y));
        self.0.iter().rev().find_map(|p| {
            // Rather than where each is, where the point is among those that scroll along with this one.
            let ride = match p {
                Press::One(h) => &h.ride,
                Press::Set(s) => &s.ride,
                Press::Resting(r) => &r.ride,
            };
            let ride = ride.as_deref();
            if last.map(core::ptr::from_ref) != ride.map(core::ptr::from_ref) {
                let by = ride.map_or((0.0, 0.0), |r| untrack(|| r.by()));
                (last, there) = (ride, (x - by.0 as f32, y - by.1 as f32))
            }
            if ride.is_some_and(|r| !r.view.rect.contains(x, y)) {
                return None;
            }
            match p {
                Press::One(h) => h.is_on(there).then(|| h.el.clone()),
                Press::Set(s) => s.at(there),
                Press::Resting(r) => {
                    let (x, y) = (there.0 - r.corner.0 as f32, there.1 - r.corner.1 as f32);
                    let on = Rect::new(0.0, 0.0, r.size.0, r.size.1).contains(x, y)
                        && r.clip.rect.contains(there.0, there.1);
                    on.then(|| untrack(|| r.list.in_resting(r.row, (x, y)))).flatten()
                }
            }
        })
    }
    /// What can scroll. That's never in one of those.
    pub(crate) fn scrollers(&self) -> impl Iterator<Item = &Rc<El>> {
        self.0.iter().filter_map(|p| match p {
            Press::One(h) => h.el.scroll.is_some().then_some(&h.el),
            Press::Set(_) | Press::Resting(_) => None,
        })
    }
}
impl Clip {
    fn at(self, x: f32, y: f32) -> Self {
        Clip {
            rect: self.rect.at(x, y),
            shape: self.shape.at(x, y),
            ..self
        }
    }
}
impl Hit {
    /// Where it is among what scrolls along with it.
    fn own(&self) -> Rect {
        if !self.loose {
            return self.rect;
        }
        let (x, y) = untrack(|| self.el.moved());
        self.rect.at(x as f32, y as f32)
    }
    fn is_on(&self, (x, y): (f32, f32)) -> bool {
        self.own().contains(x, y) && self.clip.contains(x, y) && self.el.is_here()
    }
    pub fn rect(&self) -> Rect {
        let mut at = self.own();
        if let Some(r) = &self.ride {
            let (x, y) = untrack(|| r.by());
            at = at.at(x as f32, y as f32)
        }
        at
    }
    /// What cuts it off.
    pub fn clip(&self) -> Rect {
        let Some(r) = &self.ride else { return self.clip };
        let (x, y) = untrack(|| r.by());
        self.clip.at(x as f32, y as f32).intersect(r.view.rect)
    }
    /// Puts it somewhere else, along with what it's in.
    pub(crate) fn put(&mut self, to: impl Fn(Rect) -> Rect, clip: Rect) {
        (self.rect, self.clip) = (to(self.rect), to(self.clip).intersect(clip))
    }
}
/// What can look different.
enum Late {
    One(Own),
    /** All that's in one of these, which is asked for in one go. */
    Set(Rc<El>, Rc<Set>),
}
/// An element, which command it is, and where that goes before it's moved, if that's all that moving it changes.
struct Own {
    cmd: usize,
    el: Rc<El>,
    from: Option<(f64, f64)>,
}
/// What something looks like now, and how far it has moved by itself.
#[derive(Default)]
pub(crate) struct Look {
    items: Rc<Items>,
    by: (f64, f64),
}
impl PartialEq for Look {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.items, &o.items) && self.by == o.by
    }
}
enum Seen {
    One(Look),
    Set(Rc<Faces>),
}
/// All that can be different in a frame while everything is where it was. Those that scroll are apart from the rest, as a step changes only those.
#[derive(Clone, Default)]
pub(crate) struct Looks {
    late: Rc<Vec<Seen>>,
    steps: Rc<SmallVec<[Step; 1]>>,
}
impl Looks {
    /// Whether it's the very same, so that nothing can look different.
    pub(crate) fn is(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.late, &o.late) && Rc::ptr_eq(&self.steps, &o.steps)
    }
}
impl Look {
    fn of(el: &Rc<El>, loose: bool) -> Self {
        Look {
            items: el.painted(),
            by: if loose { el.moved() } else { (0.0, 0.0) },
        }
    }
}
impl Late {
    fn look(&self) -> Seen {
        match self {
            Late::One(o) => Seen::One(Look::of(&o.el, o.from.is_some())),
            Late::Set(el, _) => Seen::Set(el.faces()),
        }
    }
    /// Finds where its commands are, in case transitions have moved them. False if they aren't there as they were painted.
    fn find(&mut self, cmds: &[Rc<Cmd>]) -> bool {
        let find = |at: usize, id: u32| {
            let there = cmds.get(at).is_some_and(|c| c.id == id);
            if there {
                Some(at)
            } else {
                cmds.iter().position(|c| c.id == id)
            }
        };
        match self {
            Late::One(o) => find(o.cmd, o.el.id).map(|at| o.cmd = at).is_some(),
            Late::Set(_, s) => {
                let parts = s.parts();
                let ids = || parts.drawn().map(|p| p.id);
                let at = ids().next().and_then(|id| find(s.cmd.get(), id));
                let at = at.filter(|at| cmds[*at..].iter().map(|c| c.id).take(ids().count()).eq(ids()));
                s.cmd.set(at.unwrap_or(usize::MAX));
                at.is_some()
            }
        }
    }
}

/// What a walk has found so far, in paint order.
#[derive(Default)]
pub(crate) struct Draft {
    pub cmds: Vec<Rc<Cmd>>,
    sets: Vec<Rc<Set>>,
    /** What the last walk found. Most of it is found again: each element knows which it was. */
    last: (Vec<Rc<Cmd>>, Vec<Rc<Set>>),
    pub hits: Blocks<Press>,
    /** What lies over the rest, lowest first. */
    pub layers: Vec<Rc<El>>,
    /// What takes part in transitions, and what's on its way over the rest of what it's in.
    pub marks: Vec<Rc<Mark>>,
    pub over: Vec<Rc<Cmd>>,
    /// What can look different without anything else being any different, and which command it is.
    late: Vec<Late>,
    rides: Vec<Rc<Ride>>,
    strips: Vec<Strip>,
    /** The one whose commands are being found: its number, the first of them, and its corner. */
    open: Option<(u32, usize, (f64, f64))>,
    /** Whether anything was on its way somewhere. Then all that scrolls is gone through as it is on screen. */
    busy: bool,
    /// Whether what's out of view is gone through too, to check that it makes no difference.
    all: bool,
}
impl Draft {
    #[cfg(all(feature = "headless", debug_assertions))]
    pub fn of_all(as_in: &Laid) -> Self {
        Draft {
            all: true,
            busy: as_in.busy,
            ..Draft::default()
        }
    }
}
/// Where everything is. What it looks like comes after, in `looks`, so that a caret, a colour or a tick changes one command
/// without another walk over all there is.
pub struct Laid {
    /** Empty once it's being worked out again. */
    hits: RefCell<Blocks<Press>>,
    late: RefCell<Vec<Late>>,
    rides: RefCell<Vec<Rc<Ride>>>,
    #[cfg_attr(
        not(all(feature = "headless", debug_assertions)),
        expect(dead_code, reason = "it's for checking")
    )]
    busy: bool,
    pub layers: Vec<Rc<El>>,
    pub(crate) marks: Vec<Rc<Mark>>,
    /** All that was found, for the first frame that shows it and for the next walk, as it looks by now. */
    cmds: RefCell<Vec<Rc<Cmd>>>,
    sets: RefCell<Vec<Rc<Set>>>,
    strips: Vec<Strip>,
}
/// A row of an `atomic` list in a frame, by its number.
#[derive(Clone)]
struct Strip {
    row: u32,
    /** Its commands. */
    at: Range<usize>,
    corner: (f64, f64),
    /** Of a row that's nothing but what's on screen: its list, and what that looks like. It has one command, which draws nothing. */
    bare: Option<(Rc<Rows>, u64)>,
}
/// What's on screen.
#[derive(Clone)]
pub struct Frame {
    /** Where the walk found each, which isn't where it is in something that has scrolled since: see `cmds`. Frames have those
    in common that are the same in each. */
    found: Vec<Rc<Cmd>>,
    rides: Vec<Ridden>,
    /** How far what scrolls was when it was last told, unless that was only when it was found. */
    steps: Option<Rc<SmallVec<[Step; 1]>>>,
    /** What those that can look different were last given. */
    late: Option<Rc<Vec<Seen>>>,
    pub laid: Rc<Laid>,
}
impl Draft {
    /// What's found from here on is in this row, or in none if it's 0.
    fn row(&mut self, row: u32, corner: (f64, f64)) {
        if self.open.is_some_and(|o| o.0 == row) {
            return;
        }
        if let Some((row, from, corner)) = self.open.take() {
            self.strips.push(Strip {
                row,
                at: from..self.cmds.len(),
                corner,
                bare: None,
            })
        }
        self.open = (row != 0).then_some((row, self.cmds.len(), corner))
    }
}
/// Each is only itself.
impl PartialEq for Laid {
    fn eq(&self, o: &Self) -> bool {
        core::ptr::eq(self, o)
    }
}
impl Default for Frame {
    fn default() -> Self {
        Laid::none().first()
    }
}
impl Laid {
    /// What there is before the first frame.
    pub(crate) fn none() -> Rc<Self> {
        Laid::of(Draft::default())
    }
    fn of(d: Draft) -> Rc<Self> {
        Rc::new(Laid {
            hits: d.hits.into(),
            layers: d.layers,
            marks: d.marks,
            late: d.late.into(),
            rides: d.rides.into(),
            busy: d.busy,
            cmds: d.cmds.into(),
            sets: d.sets.into(),
            strips: d.strips,
        })
    }
    /// What can be pressed and where, lowest first. A frame that's no longer the one on screen has let go of it.
    pub fn hits(&self) -> Hits<'_> {
        Hits(self.hits.borrow())
    }
    /// Lets go of what was where, and makes room for the next one, which will have much the same. The two are still to be compared,
    /// but only by what they look like. Otherwise rows that go would be there for as long as it takes to lay out the ones that come.
    fn outdated(&self) -> Draft {
        // Room for a few more than last time, as one too many would take twice the room.
        self.hits.take();
        let late = self.late.take().len();
        self.rides.take();
        let last = (self.cmds.take(), self.sets.take());
        Draft {
            cmds: Vec::with_capacity(last.0.len() + 8),
            sets: Vec::with_capacity(last.1.len() + 1),
            last,
            late: Vec::with_capacity(late + 8),
            ..Draft::default()
        }
    }
    pub(crate) fn first(self: &Rc<Self>) -> Frame {
        let mut found = self.cmds.borrow().clone();
        let (mut rides, many) = (Vec::new(), found.len());
        for r in self.rides.borrow().iter().filter(|r| r.at.end < many) {
            let Step { start, travel, bars } = untrack(|| r.step());
            rides.push(Ridden {
                start,
                travel,
                apart: found[r.at.clone()].iter().any(|c| c.layer.is_some()),
                ride: r.clone(),
            });
            let c = &found[r.at.end];
            if let Some((bounds, _)) = extent(&bars, c.x, c.y, 0.0, c.clip.rect) {
                let c = Rc::make_mut(&mut found[r.at.end]);
                (c.items, c.bounds) = (bars, bounds)
            }
        }
        Frame {
            rides,
            found,
            steps: None,
            late: None,
            laid: self.clone(),
        }
    }
}
/// What's drawn, one after the other, each where it is on screen.
trait Shown {
    fn len(&self) -> usize;
    fn id(&self, i: usize) -> u32;
    fn at(&self, i: usize) -> Cow<'_, Cmd>;
    /// Around each of what's drawn again as a whole.
    fn wholes(&self) -> impl Iterator<Item = Rect>;
}
impl Shown for [Cmd] {
    fn len(&self) -> usize {
        self.len()
    }
    fn id(&self, i: usize) -> u32 {
        self[i].id
    }
    fn at(&self, i: usize) -> Cow<'_, Cmd> {
        Cow::Borrowed(&self[i])
    }
    fn wholes(&self) -> impl Iterator<Item = Rect> {
        self.iter().filter_map(|c| c.whole)
    }
}
impl Shown for Frame {
    fn len(&self) -> usize {
        self.found.len()
    }
    fn id(&self, i: usize) -> u32 {
        self.found[i].id
    }
    fn at(&self, i: usize) -> Cow<'_, Cmd> {
        self.placed(i, |v| v)
    }
    fn wholes(&self) -> impl Iterator<Item = Rect> {
        let some = |i: &usize| self.found[*i].whole.is_some();
        (0..self.found.len()).filter(some).filter_map(|i| self.at(i).whole)
    }
}
impl Frame {
    fn placed(&self, i: usize, whole: impl Fn(f64) -> f64) -> Cow<'_, Cmd> {
        let c = &self.found[i];
        let Some(r) = self.rides.iter().find(|r| r.ride.at.contains(&i)) else {
            return Cow::Borrowed(c);
        };
        let ends = |c: &Cmd| c.layer.as_deref().is_some_and(|l| *l != Layer::Open);
        let mut deep = 0;
        if r.apart {
            for c in &self.found[r.ride.at.start..i] {
                if c.layer.is_some() {
                    deep = if ends(c) { deep - 1 } else { deep + 1 }
                }
            }
            deep -= ends(c) as usize
        }
        Cow::Owned(r.ride.put(c, deep > 0, r.drawn(whole)))
    }
    /// One of what `cmds_by` gives.
    pub fn cmd_by(&self, i: usize, whole: impl Fn(f64) -> f64) -> Cow<'_, Cmd> {
        self.placed(i, whole)
    }
    /// The same as `cmds`, for whatever draws them to say how far something can scroll in one go. It gets how far that is, and gives what
    /// it makes of it, so that everything in there keeps to the same pixels.
    pub fn cmds_by(&self, whole: impl Fn(f64) -> f64 + Copy) -> impl Iterator<Item = Cow<'_, Cmd>> {
        (0..self.found.len()).map(move |i| self.placed(i, whole))
    }
    /// All there is to draw, each where it was found. That's where it is, but for what's in something that has `scrolled`.
    pub fn found(&self) -> &[Rc<Cmd>] {
        &self.found
    }
    /// What scrolls in there, in the order it's drawn in.
    pub fn scrolled(&self) -> impl Iterator<Item = Scrolled<'_>> {
        self.rides.iter().map(|r| Scrolled {
            at: r.ride.at.clone(),
            view: &r.ride.view,
            start: r.start,
            travel: r.travel,
            apart: r.apart,
        })
    }
    /// All there is to see in there, wherever that is.
    pub(crate) fn items(&self) -> impl Iterator<Item = &Item> {
        self.found.iter().flat_map(|c| c.items.iter())
    }
    /// Whether anything in it scrolls, and may be drawn part of a pixel from where it is.
    pub fn scrolls(&self) -> bool {
        !self.rides.is_empty()
    }
    /// Scrolls one of them to where it is by now. What of the screen has to be drawn again then, besides what's moved, goes in `dirty`:
    /// what comes into view, the round corners, and whatever is over it or under it.
    fn scroll(&mut self, i: usize, to: (f64, f64), dirty: &mut Dirty) -> Option<Moved> {
        let r = &self.rides[i];
        let (seen, from) = (r.ride.view.rect.intersect(dirty.screen), r.travel);
        let mut area = seen;
        let (x, y) = ((from.0 - to.0) as f32, (from.1 - to.1) as f32);
        let mut wrong = Vec::new();
        // Its bars don't go along. Where there's only the one picture, they'd be seen to jump there and back, so the edges they're on stay out of it.
        const APART: f32 = 0.25;
        let bars = self.found.get(r.ride.at.end).filter(|c| c.id == r.ride.el.id | BARS);
        for b in bars
            .iter()
            .flat_map(|c| c.items.iter().map(|i| i.bounds().at(c.x, c.y)))
        {
            let all = area;
            let edge = if b.h > b.w {
                area.w = (b.x - APART - area.x).max(0.0);
                Rect::new(area.right(), all.y, all.right() - area.right(), all.h)
            } else {
                area.h = (b.y - APART - area.y).max(0.0);
                Rect::new(all.x, area.bottom(), all.w, all.bottom() - area.bottom())
            };
            wrong.push(edge.intersect(all))
        }
        // It's wrong where it was, and wherever that has been moved to.
        let mut stays = |r: Rect| {
            let r = r.intersect(area);
            if r.area() > 0.0 {
                wrong.extend([r, r.at(x, y).intersect(area)])
            }
        };
        let view = &r.ride.view;
        if view.r > 0.0 {
            let (s, far) = (view.shape, view.r * ROUND);
            for (x, y) in [
                (s.x, s.y),
                (s.right() - far, s.y),
                (s.x, s.bottom() - far),
                (s.right() - far, s.bottom() - far),
            ] {
                stays(Rect::new(x, y, far, far))
            }
        }
        // Lines next to nothing are drawn on the other side of an edge than they are elsewhere.
        const LINE: f32 = 1.0 / 256.0;
        let at = &r.ride.at;
        // Nothing shows of what's under an opaque background.
        let mut deep = 0;
        let mut under = 0;
        for (i, c) in self.found[..at.start].iter().enumerate() {
            match c.layer.as_deref() {
                Some(Layer::Open) => deep += 1,
                Some(_) => deep -= 1,
                None if deep == 0 && c.is_even(view, area, LINE) && c.covers() => under = i,
                None => {}
            }
        }
        // Something as large as the view can be rounded to end just before it does, and then the edges show what's behind it.
        let mut edges = false;
        for i in (under..at.start).chain(at.end..self.found.len()) {
            let c = self.at(i);
            if c.layer.is_some() || c.whole.is_some() || !c.is_even(view, area, LINE) {
                stays(c.reach())
            } else {
                edges |= !c.is_even(view, area, 0.0)
            }
        }
        if x != 0.0 || edges {
            stays(Rect::new(area.x, area.y, LINE, area.h));
            stays(Rect::new(area.right() - LINE, area.y, LINE, area.h))
        }
        if y != 0.0 || edges {
            stays(Rect::new(area.x, area.y, area.w, LINE));
            stays(Rect::new(area.x, area.bottom() - LINE, area.w, LINE))
        }
        // What's blurred or see-through depends on what's around it.
        if r.apart || self.found[at.clone()].iter().any(|c| c.whole.is_some()) {
            for i in at.clone() {
                let c = self.at(i);
                if c.layer.is_some() || c.whole.is_some() {
                    stays(c.reach())
                }
            }
        }
        let (left, top) = (
            if x > 0.0 { area.x } else { area.right() + x },
            if y > 0.0 { area.y } else { area.bottom() + y },
        );
        wrong.extend(
            [
                Rect::new(left, area.y, x.abs(), area.h),
                Rect::new(area.x, top, area.w, y.abs()),
            ]
            .map(|r| r.intersect(area)),
        );
        let r = &mut self.rides[i];
        r.travel = to;
        // With most of it drawn anyway, moving the rest is only more to do.
        let mut all = Dirty::new(area);
        all.extend(wrong);
        if all.all.iter().map(|r| r.area()).sum::<f32>() > area.area() * 0.75 {
            dirty.extend([seen]);
            return None;
        }
        dirty.extend(all.all);
        Some(Moved { area, from, to })
    }
    /// What there is to draw, one after the other, each where it is on screen. That's only worked out here, and kept nowhere.
    pub fn cmds(&self) -> impl DoubleEndedIterator<Item = Cow<'_, Cmd>> + ExactSizeIterator + Clone {
        (0..self.found.len()).map(|i| self.at(i))
    }
    pub(crate) fn part(&self, of: Range<usize>) -> impl Iterator<Item = Cow<'_, Cmd>> {
        of.map(|i| self.at(i))
    }
    /// How far what scrolls along with that is from where it was found, as shown.
    pub(crate) fn by(&self, ride: &Ride) -> (f64, f64) {
        let on = self.rides.iter().find(|r| Rc::ptr_eq(&r.ride.el, &ride.el));
        on.map_or((0.0, 0.0), |r| r.by())
    }
    /// What in here isn't exactly what's in another, but for what doesn't show.
    #[cfg(all(feature = "headless", debug_assertions))]
    pub(crate) fn differs(&self, o: &Frame) -> Option<alloc::string::String> {
        use alloc::format;
        fn first<T: PartialEq + core::fmt::Debug>(what: &str, a: Vec<T>, b: Vec<T>) -> Option<alloc::string::String> {
            let i = (0..a.len().max(b.len())).find(|i| a.get(*i) != b.get(*i))?;
            Some(format!("another {what} at {i}: {:?} was {:?}", b.get(i), a.get(i)))
        }
        let shows = |c: &&Cmd| c.bounds.area() > 0.0 || c.layer.is_some();
        let cmds = |f: &Frame| {
            f.cmds()
                .filter(|c| shows(&&**c))
                .map(|c| (c.id, c.x, c.y, c.bounds, c.opacity, c.whole))
                .collect()
        };
        let hits = |f: &Frame| {
            f.laid
                .hits()
                .iter()
                .filter(|h| h.rect().intersect(h.clip()).area() > 0.0)
                .map(|h| (h.el.id, h.rect(), h.clip(), h.loose))
                .collect()
        };
        let late = |f: &Frame| {
            let (late, mut all) = (f.laid.late.borrow(), Vec::new());
            for l in late.iter() {
                match l {
                    Late::One(o) => all.push((o.cmd, o.el.id, o.from)),
                    Late::Set(_, s) => all.extend(s.parts().drawn().enumerate().map(|(i, p)| {
                        let from = p.loose.then_some((s.at.0 + p.at.0, s.at.1 + p.at.1));
                        (s.cmd.get() + i, p.id, from)
                    })),
                }
            }
            all.retain(|l| shows(&&*f.at(l.0)));
            all.into_iter().map(|l| (f.id(l.0), l.1, l.2)).collect::<Vec<_>>()
        };
        // Among those that show, as above: which others are there hangs on how they were gone through.
        let marks = |f: &Frame| {
            let all: Vec<bool> = f.cmds().map(|c| shows(&&*c)).collect();
            let nth = |i: usize| all.iter().take(i).filter(|s| **s).count();
            f.laid.marks.iter().map(|m| m.told(nth)).collect()
        };
        let cut = || {
            let (a, b) = (self.cmds().filter(|c| shows(&&**c)), o.cmds().filter(|c| shows(&&**c)));
            a.zip(b).find(|(a, b)| !a.same(b)).map(|(a, b)| {
                format!(
                    "other looks for {}, cut to {:?} rather than {:?}",
                    a.id, b.clip.rect, a.clip.rect
                )
            })
        };
        first("command", cmds(self), cmds(o))
            .or_else(cut)
            .or_else(|| first("place to press", hits(self), hits(o)))
            .or_else(|| {
                // What was on its way somewhere isn't among them until something else changes: the walk itself hangs on its looks.
                let (own, mut all) = (late(self), late(o).into_iter());
                let odd = own.into_iter().find(|l| !all.any(|a| a == *l))?;
                Some(format!("nothing that can look different like {odd:?}"))
            })
            .or_else(|| first("mark", marks(self), marks(o)))
    }
    /// Gives what looks different now its new look, and says what to draw again.
    pub(crate) fn restyle(self: &mut Rc<Self>, looks: &Looks, screen: Rect) -> (Option<Moved>, Vec<Rect>) {
        let mut dirty = Dirty::new(screen);
        let mut moved = None;
        let same = self.steps.as_ref().is_some_and(|s| Rc::ptr_eq(s, &looks.steps));
        for (i, new) in looks.steps.iter().enumerate().filter(|_| !same) {
            let Some(r) = self.rides.get(i) else { break };
            let (bars, el) = (r.ride.at.end, r.ride.el.clone());
            let same = is_there(r.start, new.start);
            if !same || r.travel != new.travel {
                // Only one can be moved, and mostly only one is.
                let goes = moved.is_none() && same;
                let to = Rc::make_mut(self);
                if goes {
                    moved = to.scroll(i, new.travel, &mut dirty)
                } else {
                    dirty.extend([to.rides[i].ride.view.rect])
                }
                to.rides[i].travel = new.travel;
                if !same {
                    to.rides[i].start = new.start
                }
            }
            let c = &self.found[bars];
            if c.id == el.id | BARS {
                let at = (c.x, c.y);
                self.relook(bars, &new.bars, at, &mut dirty)
            }
        }
        if !same {
            Rc::make_mut(self).steps = Some(looks.steps.clone())
        }
        // A step changes none of these.
        if !self.late.as_ref().is_some_and(|l| Rc::ptr_eq(l, &looks.late)) {
            let laid = self.laid.clone();
            for (l, new) in laid.late.borrow().iter().zip(&*looks.late) {
                match (l, new) {
                    (Late::One(o), Seen::One(Look { items, by })) => {
                        let c = &self.found[o.cmd];
                        let at = o
                            .from
                            .map_or((c.x, c.y), |at| ((at.0 + by.0) as f32, (at.1 + by.1) as f32));
                        self.relook(o.cmd, items, at, &mut dirty)
                    }
                    (Late::Set(_, s), Seen::Set(new)) if !Rc::ptr_eq(&s.faces.borrow(), new) => {
                        for (i, (p, l)) in s.parts().drawn().zip(&new.0).enumerate() {
                            self.relook(s.cmd.get() + i, &l.items, s.place(p, l), &mut dirty)
                        }
                        s.faces.replace(new.clone());
                    }
                    _ => {}
                }
            }
            Rc::make_mut(self).late = Some(looks.late.clone())
        }
        dirty.slack = self.scrolls();
        (moved, dirty.with(|| self.wholes()))
    }
    fn relook(self: &mut Rc<Self>, i: usize, items: &Rc<Items>, (x, y): (f32, f32), dirty: &mut Dirty) {
        let c = &self.found[i];
        if (c.x, c.y) == (x, y) && (Rc::ptr_eq(&c.items, items) || c.items == *items) {
            return;
        }
        let (bounds, whole) = extent(items, x, y, 0.0, c.clip.rect).unwrap_or((Rect::new(x, y, 0.0, 0.0), None));
        let new = Cmd {
            items: items.clone(),
            x,
            y,
            bounds,
            whole,
            ..Cmd::clone(c)
        };
        let (was, new) = (self.at(i).into_owned(), Rc::new(new));
        if let Some(c) = self.laid.cmds.borrow_mut().get_mut(i) {
            *c = new.clone()
        }
        Rc::make_mut(self).found[i] = new;
        let new = self.at(i);
        was.changed(&new, false, dirty);
        dirty.extend(
            was.whole
                .into_iter()
                .chain(new.whole)
                .filter(|_| was.whole != new.whole),
        )
    }
    pub(crate) fn has_bare(&self) -> bool {
        self.laid.strips.iter().any(|s| s.bare.is_some())
    }
    /// How a row looks that's all drawn. `None` if it has pictures in it, as those stay for as long as they're in a frame.
    pub(crate) fn look(&self, row: u32) -> Option<u64> {
        let s = self.laid.strips.iter().find(|s| s.row == row && s.bare.is_none())?;
        let all = &self.found[s.at.clone()];
        let has = |c: &Rc<Cmd>| c.items.iter().any(|i| matches!(i, Item::Image { .. }));
        (!all.iter().any(has)).then(|| look_of(all, s.corner))
    }
    /// Which rows are nothing but what's on screen, some of which is in `damage`. They have to be there for that to be drawn again.
    pub(crate) fn bare(&self, damage: &[Rect]) -> Vec<(Rc<Rows>, u32)> {
        // Whatever draws goes as far as whole pixels do.
        const NEXT: f32 = 0.5;
        let hit = |s: &&Strip| {
            let at = self.at(s.at.start).bounds;
            at.area() > 0.0 && damage.iter().any(|d| d.grow(NEXT).meets(at))
        };
        let all = self.laid.strips.iter().filter(|s| s.bare.is_some());
        all.filter(hit)
            .filter_map(|s| Some((s.bare.as_ref()?.0.clone(), s.row)))
            .collect()
    }
    /// A row that was made again, or that's now nothing but what's on screen, hasn't changed if it looks the same.
    fn agree(self: &mut Rc<Self>, new: &Frame) {
        let laid = self.laid.clone();
        let on = |f: &Frame, s: &Strip| f.rides.iter().position(|r| r.ride.at.contains(&s.at.start));
        for o in laid.strips.iter().rev() {
            let Some(n) = new.laid.strips.iter().find(|n| n.row == o.row) else {
                continue;
            };
            let (was, now) = (&self.found[o.at.clone()], &new.found[n.at.clone()]);
            if was.iter().map(|c| c.id).eq(now.iter().map(|c| c.id)) {
                continue;
            }
            let (a, b) = (on(self, o), on(new, n));
            let there = is_there(o.corner, n.corner)
                && match (a, b) {
                    (Some(a), Some(b)) => is_there(self.rides[a].start, new.rides[b].start),
                    (a, b) => a == b,
                };
            let look = |s: &Strip, all: &[Rc<Cmd>]| s.bare.as_ref().map_or_else(|| look_of(all, s.corner), |b| b.1);
            if there && look(o, was) == look(n, now) {
                let now = now.to_vec();
                Rc::make_mut(self).put(o.at.clone(), now)
            }
        }
    }
    fn put(&mut self, at: Range<usize>, new: Vec<Rc<Cmd>>) {
        let to = |i: usize| i + new.len() - at.len();
        for r in &mut self.rides {
            let on = &r.ride.at;
            let on = if on.start > at.start { to(on.start) } else { on.start }..if on.end >= at.end {
                to(on.end)
            } else {
                on.end
            };
            r.ride = Rc::new(Ride {
                el: r.ride.el.clone(),
                at: on,
                ..*r.ride
            })
        }
        self.found.splice(at, new);
    }
    /// What there is to do to go from this to another, which takes some of it along.
    pub(crate) fn go_on(self: &mut Rc<Self>, new: &Frame, screen: Rect) -> (Option<Moved>, Vec<Rect>) {
        self.agree(new);
        let mut dirty = Dirty::new(screen);
        dirty.slack = self.scrolls() || new.scrolls();
        let to = |r: &Ridden| new.rides.iter().find(|n| Rc::ptr_eq(&n.ride.el, &r.ride.el));
        let goes = self.rides.iter().enumerate().filter_map(|(i, r)| {
            let n = to(r)?;
            (n.ride.view == r.ride.view && n.travel != r.travel).then_some((i, n.travel, r.ride.view.rect.area()))
        });
        let most = goes.max_by(|a, b| a.2.total_cmp(&b.2));
        let moved = most.and_then(|(i, travel, _)| Rc::make_mut(self).scroll(i, travel, &mut dirty));
        // What doesn't go along can be drawn part of a pixel from where it was, even where it's in the same place.
        let odd = |a: &Frame, b: &Frame| {
            let there = |r: &Ridden| b.rides.iter().find(|n| Rc::ptr_eq(&n.ride.el, &r.ride.el));
            let odd = a
                .rides
                .iter()
                .filter(|r| r.travel != there(r).map_or((0.0, 0.0), |n| n.travel));
            odd.map(|r| r.ride.view.rect).collect::<Vec<_>>()
        };
        dirty.extend(odd(self, new));
        dirty.extend(odd(new, self));
        (moved, between(self, new, dirty))
    }
}
/// Whether two sums of the same lengths, added up in another order, say the same place.
fn is_there(a: (f64, f64), b: (f64, f64)) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    near(a.0, b.0) && near(a.1, b.1)
}

impl Rect {
    /// For platforms, which measure in something else.
    #[cfg(target_family = "wasm")]
    pub(crate) fn times(self, by: f32) -> Self {
        Rect::new(self.x * by, self.y * by, self.w * by, self.h * by)
    }
}

/// Things can stick out of their row by this much and still be drawn while it's out of view.
pub(crate) const SLACK: f64 = 16.0;

/// Where a walk is. There's one for each element it's in, so it's kept small.
pub(crate) struct Walk<'a> {
    pub x: f64,
    pub y: f64,
    pub clip: &'a Clip,
    /** What's outside of this can't be seen, so it isn't gone through. In something that scrolls, that's not what cuts it off. */
    pub seen: Rect,
    pub opacity: f32,
    /** How far what's drawn spreads, by what's around it being blurred. */
    pub spread: f32,
    /** Whether pointers go through it. */
    pub inert: bool,
    /// What it's in as far as transitions go, how far that has moved it from where it belongs, and whether it only comes into view, rather than into being.
    pub field: &'a Field,
    pub drift: (f64, f64),
    pub quiet: bool,
    /** Whether it's in something that scrolls. */
    pub scrolls: bool,
    /** That, if where it's scrolled to isn't part of where this is. */
    pub ride: Option<&'a Rc<Ride>>,
    /// Whether what this draws only matters to itself. Around anything drawn apart, how large that is follows from what's in it.
    pub late: bool,
    /// Those found so far, and where each goes.
    pub layers: &'a mut Vec<(Rc<El>, (f64, f64))>,
    pub out: &'a mut Draft,
}
impl Walk<'_> {
    pub(crate) fn also(&mut self) -> Walk<'_> {
        Walk {
            layers: self.layers,
            out: self.out,
            ..*self
        }
    }
    /// What's in an element if a frame can have all of it at once. Scrolling moves all of these, and what's in them stays as it was. One
    /// that's larger than the view is gone through instead, as most of it doesn't show.
    fn whole(&self, el: &Rc<El>, size: (f32, f32)) -> Option<Rc<Option<Parts>>> {
        let can = self.can_have_all() && size.0 <= self.seen.w && size.1 <= self.seen.h && el.is_row();
        can.then(|| el.parts()).filter(|p| p.is_some())
    }
    fn can_have_all(&self) -> bool {
        self.scrolls && self.late && self.opacity == 1.0 && !self.out.all
    }
}

#[cfg(all(feature = "headless", debug_assertions))]
crate::local!(static WALKS: core::cell::Cell<u32> = const { core::cell::Cell::new(0) });
/// How many times everything was gone through since this was last asked, but for checks.
#[cfg(all(feature = "headless", debug_assertions))]
pub(crate) fn walks() -> u32 {
    WALKS.with(|w| w.take())
}

/// Everything visible, in paint order: parents before children, earlier siblings first.
pub(crate) fn walk(root: &Rc<El>, mut out: Draft) -> Rc<Laid> {
    #[cfg(all(feature = "headless", debug_assertions))]
    if !out.all {
        WALKS.with(|w| w.set(w.get() + 1))
    }
    // Scales aren't tracked one by one, so any change to the window redraws.
    Window::signal().it();
    crate::animate::clocks().turns.it();
    if !out.all {
        out.busy = morph::is_busy()
    }
    let mut layers = Vec::new();
    let rect = Rect::new(0.0, 0.0, Live::w(), Live::h());
    let clip = Clip {
        rect,
        shape: rect,
        r: 0.0,
        smooth: 0.0,
    };
    let field = Field { id: 0, clip };
    let over = |out: &mut Draft| {
        let over = core::mem::take(&mut out.over);
        morph::put_over(out, over, 0)
    };
    visit(
        root,
        Walk {
            x: 0.0,
            y: 0.0,
            clip: &clip,
            seen: rect,
            opacity: 1.0,
            spread: 0.0,
            inert: false,
            field: &field,
            drift: (0.0, 0.0),
            quiet: false,
            scrolls: false,
            ride: None,
            late: true,
            layers: &mut layers,
            out: &mut out,
        },
        (rect.w, rect.h),
    );
    over(&mut out);
    // Each can have more in it.
    let mut i = 0;
    while let Some((el, (x, y))) = layers.get(i).cloned() {
        out.layers.push(el.clone());
        visit(
            &el,
            Walk {
                x,
                y,
                clip: &clip,
                seen: rect,
                opacity: 1.0,
                spread: 0.0,
                inert: false,
                field: &field,
                drift: (0.0, 0.0),
                quiet: false,
                scrolls: false,
                ride: None,
                late: true,
                layers: &mut layers,
                out: &mut out,
            },
            (el.w(), el.h()),
        );
        over(&mut out);
        i += 1;
    }
    morph::over(Walk {
        x: 0.0,
        y: 0.0,
        clip: &clip,
        seen: rect,
        opacity: 1.0,
        spread: 0.0,
        inert: true,
        field: &field,
        drift: (0.0, 0.0),
        quiet: false,
        scrolls: false,
        ride: None,
        late: true,
        layers: &mut layers,
        out: &mut out,
    });
    morph::walked(out.all);
    // Transitions may have moved some along. What isn't there as it was painted is asked for as part of all this.
    let Draft { late, cmds, .. } = &mut out;
    late.retain_mut(|l| {
        let there = l.find(cmds);
        if !there {
            l.look();
        }
        there
    });
    Laid::of(out)
}

/// `size` is that of the element, which most of this needs, so it's only asked for once.
fn visit(el: &Rc<El>, w: Walk, size: (f32, f32)) {
    crate::deep(|| visiting(el, w, size))
}
fn visiting(el: &Rc<El>, mut w: Walk, size: (f32, f32)) {
    if let Some(parts) = w.whole(el, size) {
        return Set::put(el, parts, size, w);
    }
    let s = &el.style;
    let loose = w.late && el.is_loose();
    if !loose {
        let (dx, dy) = el.moved();
        (w.x, w.y) = (w.x + dx, w.y + dy)
    }
    w.opacity *= val(s.opacity(), Num(1.0)).0;
    if w.opacity <= 0.0 {
        return;
    }
    w.quiet |= el.quiet.take();
    if el.takes_part() || s.pose().is_some() || el.has_acts() {
        return morph::play(el, w, size);
    }
    shown(el, w, size)
}
pub(crate) fn shown(el: &Rc<El>, w: Walk, size: (f32, f32)) {
    let s = &el.style;
    let rect = Rect::new(w.x as f32, w.y as f32, size.0, size.1);
    let blur = Haze::of(s.blur());
    // Building what's inside is what shows whether there's one.
    if el.is_covered() {
        return inside(el, w, rect, &[]);
    }
    let kids = el.children().0;
    let mask = if el.masked.get() {
        kids.iter().find(|k| k.mask).cloned()
    } else {
        None
    };
    if blur.most() > 0.0 || mask.is_some() {
        return apart(el, w, rect, &kids, blur, mask);
    }
    inside(el, w, rect, &kids)
}

/// Draws an element apart, to be blurred or masked. Its opacity is that of the whole.
#[inline(never)]
fn apart(el: &Rc<El>, mut w: Walk, rect: Rect, kids: &[Rc<El>], blur: Haze, mask: Option<Rc<El>>) {
    let reach = blur.most() * REACH;
    let (from, wide) = (w.out.cmds.len(), w.clip.rect.intersect(w.seen).grow(reach));
    // What's just outside the clip still shows once it has spread.
    let clip = Clip {
        rect: wide,
        shape: wide,
        r: 0.0,
        smooth: 0.0,
    };
    let edge = |w: &Walk, id, layer, all: Rect| {
        Rc::new(Cmd {
            id,
            items: nothing(),
            x: all.x,
            y: all.y,
            clip: *w.clip,
            opacity: w.opacity,
            bounds: all,
            layer: Some(boxed::Box::new(layer)),
            whole: (reach > 0.0).then_some(all),
            spread: 0.0,
        })
    };
    // Its place, until what's in it has shown how large it is.
    w.out.cmds.push(edge(&w, el.id | 1 << 30, Layer::Open, rect));
    let spread = w.spread + reach;
    inside(
        el,
        Walk {
            clip: &clip,
            seen: wide,
            opacity: 1.0,
            spread,
            late: false,
            ..w.also()
        },
        rect,
        kids,
    );
    let Some(all) = w.out.cmds[from + 1..].iter().map(|c| c.reach()).reduce(Rect::union) else {
        w.out.cmds.truncate(from);
        return;
    };
    if all.intersect(w.clip.rect).intersect(w.seen).area() <= 0.0 {
        w.out.cmds.truncate(from);
        return;
    }
    w.out.cmds[from] = edge(&w, el.id | 1 << 30, Layer::Open, all);
    if let Some(m) = mask {
        w.out.cmds.push(edge(&w, m.id | 1 << 30, Layer::Open, all));
        visit(
            &m,
            Walk {
                clip: &clip,
                seen: wide,
                opacity: 1.0,
                spread,
                inert: true,
                late: false,
                ..w.also()
            },
            (m.w(), m.h()),
        );
        w.out
            .cmds
            .push(edge(&w, m.id | 3 << 30, Layer::Mask(val(m.style.out(), false)), all));
    }
    w.out.cmds.push(edge(&w, el.id | 3 << 30, Layer::Close(blur), all));
}
pub(crate) fn nothing() -> Rc<Items> {
    NOTHING.with(|n| n.clone())
}
crate::local!(static NOTHING: Rc<Items> = Rc::default());

/// What says that a command is the scroll bars of an element, rather than itself.
const BARS: u32 = 1 << 31;

/// What an element draws itself, and where it's pressed. Apart from `inside`, so that nothing this needs stays on the stack
/// while that goes on to what's in it.
#[inline(never)]
fn alone(el: &Rc<El>, w: &mut Walk, rect: Rect) {
    let loose = w.late && el.is_loose();
    if el.draws() {
        let (cmd, from) = (w.out.cmds.len(), loose.then_some((w.x, w.y)));
        let put = |w: &mut Walk| {
            let (dx, dy) = if loose { el.moved() } else { (0.0, 0.0) };
            push(w, ((w.x + dx) as f32, (w.y + dy) as f32), el, el.painted())
        };
        if w.late {
            untrack(|| put(w))
        }
        // Something that doesn't show may once it's painted or moved differently, and then has to find its place among the rest.
        if w.out.cmds.len() > cmd {
            w.out.late.push(Late::One(Own {
                cmd,
                el: el.clone(),
                from,
            }))
        } else {
            put(w)
        }
    }
    if el.kind == Kind::Part {
        // It has a place for each line it's on, rather than one around all of them.
        let at = el.offset();
        if !w.inert && el.style.on_click().is_some() {
            for r in el.pieces() {
                w.out.hits.push(Press::One(Hit {
                    el: el.clone(),
                    rect: r.at((w.x - at.0) as f32, (w.y - at.1) as f32),
                    clip: w.clip.rect,
                    ride: w.ride.cloned(),
                    loose: false,
                }))
            }
        }
        return;
    }
    if el.is_pressed() && !w.inert {
        w.out.hits.push(Press::One(Hit {
            el: el.clone(),
            rect,
            clip: w.clip.rect,
            ride: w.ride.cloned(),
            loose,
        }))
    }
}
fn inside(el: &Rc<El>, mut w: Walk, rect: Rect, kids: &[Rc<El>]) {
    let s = &el.style;
    w.inert |= val(s.inert(), false);
    alone(el, &mut w, rect);
    if el.kind == Kind::Part {
        return;
    }
    if el.is_covered() {
        if el.keeps()
            && let Some(s) = &el.slow
            && let Some(p) = &*s.old.borrow()
        {
            return morph::redraw(p, w, rect);
        }
        if let Some(c) = el.cover() {
            visit(&c, w, (c.w(), c.h()))
        }
        return;
    }
    let nothing_rests = || el.children().skips().is_empty();
    if kids.is_empty() && !el.has_acts() && nothing_rests() {
        // There's nothing to keep showing, least of all what was there before it was emptied.
        if let Some(s) = &el.slow {
            s.old.take();
        }
        return;
    }
    // What it last looked like is kept, so whatever changes that has to come by here.
    w.late &= el.slow.is_none();
    let (start, around) = (w.out.cmds.len(), *w.clip);
    let mut clip = around;
    let (mut dx, mut dy) = (0.0, 0.0);
    if let Some(at) = s.snapped() {
        at.it();
    }
    if el.scroll.is_some() || val(s.clip(), false) {
        clip = clip.within(el, rect)
    }
    // In one that scrolls already, or where something is on its way somewhere, all of it is gone through for each step.
    let rides = el.scroll.is_some() && w.ride.is_none() && w.late && w.opacity == 1.0 && !w.out.busy;
    let mut seen = clip.rect.intersect(w.seen);
    let ride = rides.then(|| {
        let (x, y) = (scroll::stretch(el, X), scroll::stretch(el, Y));
        let from = |at: f64| libm::floor(at / Ride::FAR) * Ride::FAR;
        let from = (from(x.0), from(y.0));
        // All that can be seen until it's in another stretch, as if it had never been scrolled.
        seen = seen.at((x.0 - from.0) as f32, (y.0 - from.1) as f32);
        (seen.w, seen.h) = (seen.w + (x.1 - x.0) as f32, seen.h + (y.1 - y.0) as f32);
        let view = core::mem::replace(&mut clip, Clip::NONE);
        // The same as in the last walk, if it is, so that what's in it can be.
        let same = |r: &&Rc<Ride>| Rc::ptr_eq(&r.el, el) && r.from == from && r.view == view;
        let last = w.out.last.1.iter().find_map(|s| s.ride.as_ref().filter(same));
        last.cloned().unwrap_or_else(|| {
            Rc::new(Ride {
                el: el.clone(),
                from,
                view,
                at: 0..0,
            })
        })
    });
    if let Some(r) = &ride {
        (dx, dy) = r.from
    } else if el.scroll.is_some() || val(s.clip(), false) {
        (dx, dy) = (scroll::offset(el, X), scroll::offset(el, Y))
    }
    let begun = w.out.cmds.len();
    let placed = el.positions();
    let (c, inner) = (seen, seen);
    let seen = c.grow(w.spread + 0.25);
    let part = (
        (c.x as f64 - w.x + dx, c.y as f64 - w.y + dy),
        (c.right() as f64 - w.x + dx, c.bottom() as f64 - w.y + dy),
    );
    // Rows that aren't there but for how they look, each in its place among the others.
    let all = el.children();
    let mut resting = all.skips().iter().zip(&placed.skips).peekable();
    let outer = w.out.open.take();
    let mut rest = |before: usize, w: &mut Walk| {
        while let Some((s, at)) = resting.next_if(|s| s.0.before <= before) {
            for (i, Rest { row, size, look }) in s.list.resting(&s.rows) {
                let at = at + s.list.above(i) - s.list.above(s.rows.start);
                let size = if el.along() == X {
                    (size, rect.h)
                } else {
                    (rect.w, size)
                };
                let (x, y) = if el.along() == X { (at, 0.0) } else { (0.0, at) };
                let mut w = Walk {
                    clip: &clip,
                    ..w.also()
                };
                let (x, y) = (w.x + x - dx, w.y + y - dy);
                w.out.row(row, (x, y));
                match look {
                    Shows::Picture(p) => p.draw((x, y), &mut w),
                    Shows::Pixels(look) => {
                        w.out.open = None;
                        let at = w.out.cmds.len();
                        w.out.strips.push(Strip {
                            row,
                            at: at..at + 1,
                            corner: (x, y),
                            bare: Some((s.list.clone(), look)),
                        });
                        w.out.cmds.push(Rc::new(Cmd {
                            id: row,
                            items: nothing(),
                            x: x as f32,
                            y: y as f32,
                            clip,
                            opacity: 1.0,
                            bounds: Rect::new(x as f32, y as f32, size.0, size.1).intersect(clip.rect),
                            layer: None,
                            whole: None,
                            spread: 0.0,
                        }))
                    }
                }
                w.out.row(0, (0.0, 0.0));
                if !w.inert {
                    w.out.hits.push(Press::Resting(Box::new(Rested {
                        list: s.list.clone(),
                        row,
                        corner: (x, y),
                        size,
                        clip,
                        ride: ride.as_ref().or(w.ride).cloned(),
                    })))
                }
            }
        }
    };
    for i in near(el, kids, &placed.at, part) {
        rest(i, &mut w);
        let (x, y) = placed.at[i];
        let first = if el.along() == X { (x, 0.0) } else { (0.0, y) };
        w.out.row(kids[i].row.get(), (w.x + first.0 - dx, w.y + first.1 - dy));
        if kids[i].mask {
            continue;
        }
        if kids[i].layer {
            // Those aren't in it, so where it's scrolled to matters.
            let (x, y) = w.ride.map_or((0.0, 0.0), |r| r.by());
            w.layers
                .push((kids[i].clone(), kids[i].beside(rect.at(x as f32, y as f32))));
            continue;
        }
        let mut w = Walk {
            x: w.x + x - dx,
            y: w.y + y - dy,
            clip: &clip,
            seen: inner,
            scrolls: w.scrolls || el.scroll.is_some(),
            ride: ride.as_ref().or(w.ride),
            ..w.also()
        };
        if Set::again(&kids[i], &mut w) {
            continue;
        }
        // What's out of view isn't gone through, so nothing in there matters to a frame but how far it reaches.
        let size = (kids[i].w(), kids[i].h());
        let outside = |r: Rect| !r.at(w.x as f32, w.y as f32).meets(seen);
        let own = Rect::new(0.0, 0.0, size.0, size.1);
        if !w.out.all && outside(own) {
            // A row that's this near is likely to be next, and then it's there already. Nothing has to be known of it for that.
            let next = !outside(own.grow(SLACK as f32)) && w.whole(&kids[i], size).is_some();
            if !next && kids[i].spill().is_some_and(outside) {
                continue;
            }
        }
        visit(&kids[i], w, size);
    }
    rest(usize::MAX, &mut w);
    w.out.row(0, (0.0, 0.0));
    w.out.open = outer;
    if el.has_acts() && s.on().is_none() {
        let at = (w.x - dx, w.y - dy);
        morph::leaving(
            el,
            Walk {
                clip: &clip,
                seen: inner,
                ride: ride.as_ref().or(w.ride),
                ..w.also()
            },
            at,
        )
    }
    if let Some(r) = ride {
        w.out.rides.push(Rc::new(Ride {
            el: r.el.clone(),
            at: begun..w.out.cmds.len(),
            ..*r
        }));
        // There's a place for its scroll bars, which the first frame that shows this puts there.
        w.out.cmds.push(Rc::new(Cmd {
            id: el.id | BARS,
            items: nothing(),
            x: rect.x,
            y: rect.y,
            clip: *w.clip,
            opacity: w.opacity,
            bounds: Rect::new(rect.x, rect.y, 0.0, 0.0),
            layer: None,
            whole: None,
            spread: 0.0,
        }));
        return;
    }
    let bars = scroll::bars(el, (dx, dy));
    if !bars.is_empty() {
        let new = made(&w, (rect.x, rect.y), el.id | BARS, Rc::new(bars));
        w.out.cmds.extend(new)
    }
    // Not when it's only to check, or that would put right what it's looking for.
    if let Some(s) = &el.slow
        && !w.out.all
        && el.keeps_old()
    {
        *s.old.borrow_mut() = Some(morph::taken(&w, start, around, rect))
    }
}

/// What there is to see and press in an element, in paint order, from its own corner. That's all a walk would find in there, wherever
/// it's scrolled to, and as it's part of the graph it's found again once anything it depends on has changed.
#[derive(Default, PartialEq)]
pub(crate) struct Parts {
    all: Vec<Part>,
    /** Which of them cut off what's in them, how round and how smooth. Where that is comes from where they are, wherever that may be. */
    cuts: Vec<(u16, f32, f32)>,
}
struct Part {
    /** Its own element is among them, which couldn't go if this kept it. */
    el: Weak<El>,
    id: u32,
    /** Where its corner is, as a walk would add it up, and its size. */
    at: (f64, f64),
    size: (f32, f32),
    opacity: f32,
    /** Which of the `cuts` it's in, or 0 for none. */
    clip: u16,
    draws: bool,
    loose: bool,
    pressed: bool,
}
impl PartialEq for Part {
    fn eq(&self, o: &Self) -> bool {
        let all = |p: &Part| ((p.id, p.at, p.size, p.opacity), (p.clip, p.draws, p.loose, p.pressed));
        all(self) == all(o)
    }
}
impl Part {
    fn rect(&self, by: (f64, f64)) -> Rect {
        Rect::new(
            (self.at.0 + by.0) as f32,
            (self.at.1 + by.1) as f32,
            self.size.0,
            self.size.1,
        )
    }
}
impl Parts {
    fn faces(&self) -> Faces {
        let mut looks = SmallVec::new();
        looks.reserve_exact(self.drawn().count());
        // One that's gone leaves its place to nothing, so that the others keep theirs.
        looks.extend(self.drawn().map(|p| {
            let el = p.el.upgrade();
            el.map_or_else(Look::default, |e| Look::of(&e, p.loose))
        }));
        Faces(looks)
    }
    /// The same without the elements, as even a pointer that doesn't keep one keeps the memory it was in.
    fn alone(&self) -> Self {
        Parts {
            all: self.all.iter().map(|p| Part { el: Weak::new(), ..*p }).collect(),
            cuts: self.cuts.clone(),
        }
    }
    /// Goes through an element as `visiting` does. False if there's more to it than that.
    fn find(
        &mut self,
        found: &mut SmallVec<[Part; 16]>,
        el: &Rc<El>,
        (mut x, mut y): (f64, f64),
        mut clip: u16,
        mut inert: bool,
        mut opacity: f32,
    ) -> bool {
        if !el.is_plain() {
            return false;
        }
        let (s, loose) = (&el.style, el.is_loose());
        if !loose {
            let (dx, dy) = el.moved();
            (x, y) = (x + dx, y + dy)
        }
        opacity *= val(s.opacity(), Num(1.0)).0;
        if opacity <= 0.0 {
            return true;
        }
        inert |= val(s.inert(), false);
        let rect = Rect::new(x as f32, y as f32, el.w(), el.h());
        found.push(Part {
            el: Rc::downgrade(el),
            id: el.id,
            at: (x, y),
            size: (rect.w, rect.h),
            opacity,
            clip,
            draws: el.draws(),
            loose,
            pressed: !inert && el.is_pressed(),
        });
        let all = el.children();
        // Rows at rest aren't elements, so they can't be among these.
        if all.skips().iter().any(|s| !s.list.resting(&s.rows).is_empty()) {
            return false;
        }
        let kids = all.0;
        if kids.is_empty() {
            return true;
        }
        if val(s.clip(), false) {
            let own = Clip::NONE.within(el, rect);
            self.cuts.push((found.len() as u16 - 1, own.r, own.smooth));
            clip = self.cuts.len() as u16
        }
        let placed = el.positions();
        kids.iter()
            .zip(&placed.at)
            .all(|(k, at)| crate::deep(|| self.find(found, k, (x + at.0, y + at.1), clip, inert, opacity)))
    }
    /// Those that have something to draw. Each has a command, even while there's nothing to see of it.
    fn drawn(&self) -> impl Iterator<Item = &Part> {
        self.all.iter().filter(|p| p.draws)
    }
    /// What cuts one of them off if `around` cuts off all of it, and it's all this much further on.
    fn clip(&self, p: &Part, around: Clip, by: (f64, f64)) -> Clip {
        let Some(i) = p.clip.checked_sub(1) else { return around };
        let (of, r, smooth) = self.cuts[i as usize];
        let of = &self.all[of as usize];
        self.clip(of, around, by).cut_to(of.rect(by), r, smooth)
    }
}

/// What the element of a `Set` has. Nothing once that's gone.
struct Held(Option<Rc<Option<Parts>>>);
impl core::ops::Deref for Held {
    type Target = Parts;
    fn deref(&self) -> &Parts {
        const GONE: &Parts = &Parts {
            all: Vec::new(),
            cuts: Vec::new(),
        };
        self.0.as_deref().and_then(Option::as_ref).unwrap_or(GONE)
    }
}

/// What a row of an `atomic` list looks like, for as long as it isn't all on screen and nothing goes on in it.
pub(crate) struct Likeness {
    /** Each thing in the row, and where that is from the row's own corner. */
    things: Vec<((f64, f64), Parts, Rc<Faces>)>,
}
/// What there is of a row that rests: its number, how much room it takes up along the list, and how it looks.
#[derive(Clone)]
pub(crate) struct Rest {
    pub row: u32,
    pub size: f32,
    pub look: Shows,
}
#[derive(Clone)]
pub(crate) enum Shows {
    Picture(Rc<Likeness>),
    /** It's on screen, so there's no need for more than to know it again. */
    Pixels(u64),
}
impl Likeness {
    /// Of some elements that are next to each other, if there's nothing more to them than how they look.
    pub fn of(els: &[Rc<El>], at: &[(f64, f64)]) -> Option<Self> {
        let one = |(el, at): (&Rc<El>, &(f64, f64))| {
            // Only a container has these at hand, and a row can also be a text.
            let parts = el.compute_parts()?;
            // A list looks further for what sticks out of its rows, but only at those that are there.
            if el.is_stray() {
                return None;
            }
            // Those can have a field of the system's own over them.
            if parts
                .all
                .iter()
                .any(|p| p.el.upgrade().is_none_or(|e| e.kind == Kind::Input))
            {
                return None;
            }
            let faces = Rc::new(parts.faces());
            Some((*at, parts.alone(), faces))
        };
        let things = els.iter().zip(at).map(one).collect::<Option<Vec<_>>>()?;
        Some(Likeness { things })
    }
    /// Draws it with its corner at a point.
    fn draw(&self, (x, y): (f64, f64), w: &mut Walk) {
        for (at, parts, faces) in &self.things {
            let by = (x + at.0, y + at.1);
            for (p, l) in parts.drawn().zip(&faces.0) {
                let (x, y) = ((by.0 + p.at.0 + l.by.0) as f32, (by.1 + p.at.1 + l.by.1) as f32);
                let clip = parts.clip(p, *w.clip, by);
                let (bounds, whole) =
                    extent(&l.items, x, y, 0.0, clip.rect).unwrap_or((Rect::new(x, y, 0.0, 0.0), None));
                w.out.cmds.push(Rc::new(Cmd {
                    id: p.id,
                    items: l.items.clone(),
                    x,
                    y,
                    clip,
                    opacity: p.opacity * w.opacity,
                    bounds,
                    layer: None,
                    whole,
                    spread: 0.0,
                }))
            }
        }
    }
}

/// How everything in an element looks.
/// That's each of its parts that draws something.
#[derive(Default, PartialEq)]
pub(crate) struct Faces(SmallVec<[Look; 1]>);

/// Tells one look from another, wherever it is.
pub(crate) fn look_of(cmds: &[Rc<Cmd>], corner: (f64, f64)) -> u64 {
    let mut d = Digest(0);
    for c in cmds.iter().filter(|c| !c.items.is_empty() && c.layer.is_none()) {
        d.place(c.x as f64 - corner.0);
        d.place(c.y as f64 - corner.1);
        for v in [c.opacity, c.clip.r, c.bounds.w, c.bounds.h] {
            d.place(v as f64)
        }
        c.items.iter().for_each(|i| d.item(i))
    }
    d.0
}
struct Digest(u64);
impl Digest {
    fn n(&mut self, v: usize) {
        self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x517c_c1b7_2722_0a95)
    }
    /// So that where it was added up from makes no difference.
    fn place(&mut self, v: f64) {
        self.n(libm::round(v * 256.0) as i64 as usize)
    }
    fn all<const N: usize>(&mut self, v: [f32; N]) {
        v.iter().for_each(|v| self.n(v.to_bits() as usize))
    }
    fn rect(&mut self, r: &Rect) {
        self.all([r.x, r.y, r.w, r.h])
    }
    fn color(&mut self, c: &Color) {
        self.all([c.r, c.g, c.b, c.a])
    }
    fn gradient(&mut self, g: &Gradient) {
        match g.shape {
            Shape::Linear(d) => self.all([0.0, d]),
            Shape::Radial(x, y) => self.all([1.0, x, y]),
        }
        for (c, at) in g.stops.iter() {
            self.color(c);
            self.all([*at])
        }
    }
    fn paint(&mut self, p: &Paint) {
        match p {
            Paint::Flat(c) => self.color(c),
            Paint::Gradient(g) => self.gradient(g),
        }
    }
    fn text(&mut self, t: &Shaped) {
        t.glyphs(|g| {
            let m = g.make;
            for v in [
                g.font as usize,
                g.id as usize,
                m.weight as usize,
                m.width as usize,
                m.slant as usize,
                m.optical as usize,
            ] {
                self.n(v)
            }
            m.features.bytes().for_each(|b| self.n(b as usize));
            self.all([g.size, g.x, g.y, g.turn])
        })
    }
    fn item(&mut self, i: &Item) {
        match i {
            Item::Box {
                rect,
                r,
                color,
                stroke,
                blur,
                smooth,
            } => {
                self.n(1);
                self.rect(rect);
                self.color(color);
                self.all([*r, *stroke, *blur, *smooth])
            }
            Item::Gradient {
                rect,
                r,
                colors,
                stroke,
                smooth,
            } => {
                self.n(2);
                self.rect(rect);
                self.gradient(colors);
                self.all([*r, *stroke, *smooth])
            }
            Item::Arc {
                rect,
                line,
                from,
                sweep,
                color,
            } => {
                self.n(3);
                self.rect(rect);
                self.paint(color);
                self.all([*line, *from, *sweep])
            }
            Item::Backdrop {
                rect,
                r,
                blur,
                glass,
                smooth,
                letters,
            } => {
                self.n(4);
                self.rect(rect);
                self.all([*r, blur.from, blur.to, blur.degrees, *glass, *smooth]);
                letters.iter().for_each(|t| self.text(t))
            }
            Item::Fused {
                shapes,
                by,
                blur,
                glass,
                shadow,
            } => {
                self.n(5);
                for s in shapes {
                    self.rect(&s.rect);
                    self.color(&s.color);
                    self.all([s.r, s.smooth])
                }
                self.all([*by, *blur, *glass]);
                if let Some((depth, c)) = shadow {
                    self.all([*depth]);
                    self.color(c)
                }
            }
            Item::Clip(rect) => {
                self.n(6);
                self.rect(rect)
            }
            Item::Text {
                text,
                x,
                y,
                color,
                stroke,
                inks,
            } => {
                self.n(7);
                self.text(text);
                self.paint(color);
                self.all([*x, *y, *stroke]);
                for (at, c) in inks.iter() {
                    self.n(*at);
                    self.color(c)
                }
            }
            Item::Icon {
                path,
                x,
                y,
                size,
                stroke,
                color,
            } => {
                self.n(8);
                path.bytes().for_each(|b| self.n(b as usize));
                self.paint(color);
                self.all([*x, *y, *size, *stroke])
            }
            // Rows with one never are only what's on screen, so this is only ever compared with something else.
            Item::Image { ix, version, .. } => {
                self.n(9);
                self.n(*ix);
                self.n(*version as usize)
            }
        }
    }
}

/// The topmost to press at a point in an element, from its own corner.
pub(crate) fn pressed_in(el: &Rc<El>, (x, y): (f32, f32)) -> Option<Rc<El>> {
    let parts = el.compute_parts()?;
    let on = |p: &&Part| {
        let cut = parts.clip(p, Clip::NONE, (0.0, 0.0)).rect;
        p.pressed && p.rect((0.0, 0.0)).contains(x, y) && cut.contains(x, y)
    };
    parts.all.iter().rev().find(on)?.el.upgrade()
}

/// An element that's in a frame with all that's in it at once. As long as that's the same and in the same place, which it is wherever
/// it's scrolled to, the next frame takes all of it over as it is.
pub(crate) struct Set {
    id: u32,
    /** The element has these. Once it's gone so are they, as they'd keep the memory of all that was in it. */
    parts: Weak<Option<Parts>>,
    at: (f64, f64),
    size: (f32, f32),
    clip: Clip,
    inert: bool,
    ride: Option<Rc<Ride>>,
    /** Which command is its first, if they're all where it left them. */
    cmd: Cell<usize>,
    /** How it looks in those. */
    faces: RefCell<Rc<Faces>>,
}
impl Set {
    fn parts(&self) -> Held {
        Held(self.parts.upgrade())
    }
    /// Where a part is drawn.
    fn place(&self, p: &Part, l: &Look) -> (f32, f32) {
        (
            (self.at.0 + p.at.0 + l.by.0) as f32,
            (self.at.1 + p.at.1 + l.by.1) as f32,
        )
    }
    fn put(el: &Rc<El>, parts: Rc<Option<Parts>>, size: (f32, f32), w: Walk) {
        // None of these make an entrance.
        el.quiet.take();
        let faces = untrack(|| el.faces());
        let set = Set {
            id: el.id,
            parts: Rc::downgrade(&parts),
            at: (w.x, w.y),
            size,
            clip: *w.clip,
            inert: w.inert,
            ride: w.ride.cloned(),
            cmd: Cell::new(w.out.cmds.len()),
            faces: faces.clone().into(),
        };
        let parts = set.parts();
        for (p, l) in parts.drawn().zip(&faces.0) {
            let ((x, y), clip) = (set.place(p, l), parts.clip(p, set.clip, set.at));
            let (bounds, whole) = extent(&l.items, x, y, 0.0, clip.rect).unwrap_or((Rect::new(x, y, 0.0, 0.0), None));
            w.out.cmds.push(Rc::new(Cmd {
                id: p.id,
                items: l.items.clone(),
                x,
                y,
                clip,
                opacity: p.opacity,
                bounds,
                layer: None,
                whole,
                spread: 0.0,
            }))
        }
        Rc::new(set).add(el, w.out)
    }
    /// Takes over what the last walk found, if that's what this one would, before anything else is asked of the element.
    fn again(el: &Rc<El>, w: &mut Walk) -> bool {
        let last = &w.out.last;
        let Some(s) = last.1.get(el.found.get() as usize).filter(|s| s.id == el.id) else {
            return false;
        };
        let near = || {
            let own = Rect::new(w.x as f32, w.y as f32, s.size.0, s.size.1);
            own.meets(w.seen.grow(SLACK as f32))
        };
        let same = w.can_have_all()
            && s.ride.as_ref().map(Rc::as_ptr) == w.ride.map(Rc::as_ptr)
            && s.inert == w.inert
            && s.at == (w.x, w.y)
            && s.clip == *w.clip
            && near()
            && s.parts.as_ptr() == Rc::as_ptr(&el.parts());
        let many = s.faces.borrow().0.len();
        let there = last.0.get(s.cmd.get()..).and_then(|c| c.get(..many));
        let (Some(there), true) = (there, same) else {
            return false;
        };
        let set = s.clone();
        set.cmd.set(w.out.cmds.len());
        w.out.cmds.extend(there.iter().cloned());
        set.add(el, w.out);
        true
    }
    fn add(self: Rc<Self>, el: &Rc<El>, out: &mut Draft) {
        el.found.set(out.sets.len() as u16);
        if !self.faces.borrow().0.is_empty() {
            out.late.push(Late::Set(el.clone(), self.clone()))
        }
        out.hits.push(Press::Set(self.clone()));
        out.sets.push(self)
    }
    fn hit(&self, all: &Parts, p: &Part) -> Option<Hit> {
        Some(Hit {
            el: p.el.upgrade().filter(|_| p.pressed && !self.inert)?,
            rect: p.rect(self.at),
            clip: all.clip(p, self.clip, self.at).rect,
            ride: self.ride.clone(),
            loose: p.loose,
        })
    }
    fn hits(&self) -> impl DoubleEndedIterator<Item = Hit> {
        let parts = self.parts();
        (0..parts.all.len()).filter_map(move |i| self.hit(&parts, &parts.all[i]))
    }
    /// The topmost at a point.
    fn at(&self, at: (f32, f32)) -> Option<Rc<El>> {
        let parts = self.parts();
        let near = |p: &&Part| p.loose || p.rect(self.at).contains(at.0, at.1);
        let mut all = parts.all.iter().rev().filter(near).filter_map(|p| self.hit(&parts, p));
        all.find(|h| h.is_on(at)).map(|h| h.el)
    }
}

impl El {
    /// Whether it's something to press, if only to find what it's in. What's around the things on a layer that fills the window is only
    /// something if pressing it is.
    fn is_pressed(&self) -> bool {
        let s = &self.style;
        self.in_flow() || self.pinned() || self.layer && (s.at().is_some() || s.on_dismiss().is_some())
    }
    pub(crate) fn compute_parts(self: &Rc<Self>) -> Option<Parts> {
        let (mut found, mut parts) = (SmallVec::new(), Parts::default());
        parts.find(&mut found, self, (0.0, 0.0), 0, false, 1.0).then(|| {
            parts.all = found.into_vec();
            parts.all.shrink_to_fit();
            parts
        })
    }
    /// Whether all there is to it is what it draws, where it's pressed and what's in it. More hangs on something being gone through
    /// if it scrolls, is on its way somewhere, takes several frames, or is a layer.
    fn is_plain(self: &Rc<Self>) -> bool {
        // What's going on with elements isn't a signal. This is what says that something began.
        crate::animate::clocks().turns.it();
        let s = &self.style;
        let more = self.scroll.is_some()
            || self.slow.is_some()
            || self.layer
            || self.mask
            || self.kind == Kind::Part
            || self.takes_part()
            || self.has_acts()
            || s.pose().is_some()
            || s.blur().is_some()
            || s.foreign().is_some()
            || s.on_save().is_some()
            || s.on_near_end().is_some()
            || s.snapped().is_some();
        !more && !self.is_covered()
    }
    pub(crate) fn compute_faces(self: &Rc<Self>) -> Faces {
        (*self.parts()).as_ref().map_or_else(Faces::default, Parts::faces)
    }
    /// Whether it's something a frame can take over whole: see `Set`.
    pub(crate) fn is_row(self: &Rc<Self>) -> bool {
        matches!(self.kind, Kind::V | Kind::H | Kind::Grid)
    }
    pub(crate) fn compute_spill(self: &Rc<Self>) -> Option<Rect> {
        if !self.is_row() {
            return self.spill_of_all();
        }
        let parts = self.parts();
        let parts = (*parts).as_ref()?;
        // It isn't there itself if it's see-through.
        let mut reach = Rect::new(0.0, 0.0, self.w(), self.h());
        if parts.all.is_empty() {
            let (x, y) = self.moved();
            reach = reach.at(x as f32, y as f32)
        }
        for (i, p) in parts.all.iter().enumerate() {
            let rect = p.rect((0.0, 0.0));
            reach = if i == 0 { rect } else { reach.union(rect) };
            let Some(el) = p.el.upgrade().filter(|_| p.draws) else {
                continue;
            };
            let look = Look::of(&el, p.loose);
            if let Some(all) = look.items.iter().map(Item::bounds).reduce(Rect::union) {
                let all = all.at(rect.x + look.by.0 as f32, rect.y + look.by.1 as f32);
                reach = reach.union(all.intersect(parts.clip(p, Clip::NONE, (0.0, 0.0)).rect))
            }
        }
        Some(reach)
    }
    fn spill_of_all(self: &Rc<Self>) -> Option<Rect> {
        if !self.is_plain() {
            return None;
        }
        let rect = Rect::new(0.0, 0.0, self.w(), self.h());
        let own = if self.draws() {
            self.painted().iter().map(Item::bounds).fold(rect, Rect::union)
        } else {
            rect
        };
        let (kids, placed) = (self.children().0, self.positions());
        let mut inner = rect;
        for (k, (x, y)) in kids.iter().zip(&placed.at) {
            let reach = crate::deep(|| *k.spill());
            inner = inner.union(reach?.at(*x as f32, *y as f32))
        }
        let (dx, dy) = self.moved();
        Some(
            if val(self.style.clip(), false) {
                own
            } else {
                own.union(inner)
            }
            .at(dx as f32, dy as f32),
        )
    }
}

/// With fewer children than this, all of them are looked at. That's less to do than to find out how far each sticks out, which has to be
/// done again for all of them once any is different.
const FEW: usize = 8;
/// The children of a column or row that reach into the part between two corners, with some slack for what they draw around them.
/// A frame reads nothing about the others, so a long list costs what's on screen.
pub(crate) fn near<'a>(
    el: &Rc<El>,
    kids: &'a [Rc<El>],
    at: &[(f64, f64)],
    (from, to): ((f64, f64), (f64, f64)),
) -> impl Iterator<Item = usize> + use<'a> {
    let mut near = 0..kids.len();
    if kids.len() >= FEW && !el.wraps() && el.kind != Kind::Grid && kids.iter().all(|k| k.in_flow()) {
        let a = el.along();
        let first = at.partition_point(|p| a.of(*p) <= a.of(from) - SLACK).saturating_sub(1);
        near = first..at.partition_point(|p| a.of(*p) < a.of(to) + SLACK).max(first)
    }
    // Of the others, those that something sticks far out of. That's never so in a text.
    let text = el.kind == Kind::Text;
    let far = move |of: Range<usize>| of.filter(move |i| !text && kids[*i].is_stray());
    // In order, as that's how they're drawn over each other.
    far(0..near.start).chain(near.clone()).chain(far(near.end..kids.len()))
}

fn push(w: &mut Walk, (x, y): (f32, f32), el: &El, items: Rc<Items>) {
    // Mostly nothing about it changed, and then there's nothing to work out.
    let last = w.out.last.0.get(el.found.get() as usize).filter(|c| {
        c.id == el.id
            && Rc::ptr_eq(&c.items, &items)
            && c.layer.is_none()
            && (c.x, c.y, c.opacity, c.spread) == (x, y, w.opacity, w.spread)
            && c.clip == *w.clip
    });
    let cmd = last.cloned().or_else(|| made(w, (x, y), el.id, items));
    let Some(cmd) = cmd.filter(|c| c.bounds.meets(w.seen)) else {
        return;
    };
    if !w.out.all {
        el.found.set(w.out.cmds.len() as u16)
    }
    w.out.cmds.push(cmd)
}
fn made(w: &Walk, (x, y): (f32, f32), id: u32, items: Rc<Items>) -> Option<Rc<Cmd>> {
    let (bounds, whole) = extent(&items, x, y, w.spread, w.clip.rect)?;
    Some(Rc::new(Cmd {
        id,
        items,
        x,
        y,
        clip: *w.clip,
        opacity: w.opacity,
        bounds,
        layer: None,
        whole,
        spread: w.spread,
    }))
}
/// Where some of these can be seen, if anywhere, and what has to be drawn as a whole.
pub(crate) fn extent(items: &[Item], x: f32, y: f32, spread: f32, clip: Rect) -> Option<(Rect, Option<Rect>)> {
    let bounds = items
        .iter()
        .map(Item::bounds)
        .reduce(Rect::union)?
        .at(x, y)
        .grow(spread)
        .intersect(clip);
    let behind = items
        .iter()
        .find_map(Item::behind)
        .map(|(rect, blur)| rect.at(x, y).grow(blur.most() * REACH + 0.25));
    (bounds.area() > 0.0).then_some((bounds, behind))
}

/// Regions that differ between two frames. If that's nearly all of it, it's all of it.
pub fn damage(old: &[Cmd], new: &[Cmd], screen: Rect) -> Vec<Rect> {
    differ(old, new, Dirty::new(screen), |_, _| false)
}
fn between(old: &Frame, new: &Frame, dirty: Dirty) -> Vec<Rect> {
    // Where things are on screen takes some working out, which most of what's still there doesn't need.
    let rests =
        |(a, b): (&Ridden, &Ridden)| is_there(a.start, b.start) && (a.travel, a.ride.view) == (b.travel, b.ride.view);
    let rests: SmallVec<[bool; 4]> = old.rides.iter().zip(&new.rides).map(rests).collect();
    let still = |i: usize, j: usize| {
        let on = |f: &Frame, i: usize| f.rides.iter().position(|r| r.ride.at.contains(&i));
        let on = (on(old, i), on(new, j));
        on.0 == on.1
            && on.0.is_none_or(|r| rests[r])
            && (Rc::ptr_eq(&old.found[i], &new.found[j]) || old.found[i].same(&new.found[j]))
    };
    differ(old, new, dirty, still)
}
fn differ<S: Shown + ?Sized>(old: &S, new: &S, mut dirty: Dirty, still: impl Fn(usize, usize) -> bool) -> Vec<Rect> {
    let screen = dirty.screen;
    let both = |i: usize, j: usize, dirty: &mut Dirty| {
        if !dirty.is_all && !still(i, j) {
            old.at(i).changed(&new.at(j), true, dirty)
        }
    };
    // Mostly the same things are drawn in the same order, but for one stretch at most. Only that needs looking up.
    let (many, now) = (old.len(), new.len());
    let least = many.min(now);
    let start = (0..least).take_while(|i| old.id(*i) == new.id(*i)).count();
    let end = (1..=least - start)
        .take_while(|i| old.id(many - i) == new.id(now - i))
        .count();
    (0..start).for_each(|i| both(i, i, &mut dirty));
    (1..=end).rev().for_each(|i| both(many - i, now - i, &mut dirty));
    let whole = || old.wholes().chain(new.wholes());
    let before: BTreeMap<u32, usize> = (start..many - end).map(|i| (old.id(i), i)).collect();
    let mut seen = 0;
    let mut last = 0;
    for j in start..now - end {
        match before.get(&new.id(j)) {
            Some(i) => {
                seen += 1;
                // Swapped paint order can change any overlap.
                if *i < last {
                    return alloc::vec![screen];
                }
                last = *i;
                both(*i, j, &mut dirty)
            }
            None => dirty.extend([new.at(j).bounds]),
        }
    }
    if seen < before.len() {
        let there: alloc::collections::BTreeSet<u32> = (start..now - end).map(|j| new.id(j)).collect();
        dirty.extend(
            (start..many - end)
                .filter(|i| !there.contains(&old.id(*i)))
                .map(|i| old.at(i).bounds),
        );
    }
    dirty.with(whole)
}
/// Something that has scrolled. What's on screen there can be moved instead of drawn, before what's in `damage` is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Moved {
    /// What it's seen through. What was outside of it doesn't come in.
    pub area: Rect,
    /// How far it had been scrolled, and how far it is now. Whatever draws rounds each as [`Frame::cmds_by`] has it do, so that it never
    /// adds up to more than part of a pixel.
    pub from: (f64, f64),
    pub to: (f64, f64),
}
impl Moved {
    /// How far everything in there goes.
    pub fn by(&self, whole: impl Fn(f64) -> f64) -> (f32, f32) {
        let by = |from, to| (whole(from) - whole(to)) as f32;
        (by(self.from.0, self.to.0), by(self.from.1, self.to.1))
    }
}
impl Cmd {
    /// Whether nothing shows through it.
    fn covers(&self) -> bool {
        let solid = |i: &Item| matches!(i, Item::Box { color, .. } if color.a >= 1.0);
        self.opacity >= 1.0 && self.items.iter().any(solid)
    }
    /// Whether all it does behind something that scrolls is give every pixel the same colour, so that moving them changes nothing. Round
    /// corners don't matter where those of the view are, as they're drawn again. It may be `less` than all of it at the edges.
    fn is_even(&self, view: &Clip, area: Rect, less: f32) -> bool {
        if self.bounds.intersect(area).area() <= 0.0 {
            return self.whole.is_none();
        }
        let near = |a: Rect, b: Rect| a.grow(less).holds(b) && b.grow(less).holds(a);
        let holds =
            |rect: Rect, r: f32| rect.grow(less - r * ROUND).holds(area) || near(rect, view.shape) && r <= view.r;
        holds(self.clip.rect, 0.0)
            && (self.clip.r == 0.0 || holds(self.clip.shape, self.clip.r))
            && self.items.iter().all(|i| match i {
                Item::Box {
                    rect, r, stroke, blur, ..
                } if *stroke == 0.0 && *blur == 0.0 => holds(rect.at(self.x, self.y), *r),
                _ => false,
            })
    }
}
/// What has to be drawn again: a few regions. What's found is joined to them as it comes, so there's never a list of all of it.
struct Dirty {
    all: Vec<Rect>,
    screen: Rect,
    /** Whether whatever draws may go a pixel further than each. */
    slack: bool,
    /** Whether one of them is nearly the whole screen. They only ever grow, so nothing else that's found makes a difference. */
    is_all: bool,
}
impl Dirty {
    const MOST: usize = 8;
    fn new(screen: Rect) -> Self {
        Dirty {
            all: Vec::new(),
            screen,
            slack: false,
            is_all: false,
        }
    }
    fn has(&self, r: Rect) -> bool {
        r.area() <= 0.0 || self.all.iter().any(|d| d.holds(r))
    }
    fn add(&mut self, mut d: Rect) {
        // What another region costs, however small it is.
        let (all, each) = (&mut self.all, self.screen.area() / 256.0);
        let more = |a: Rect, b: Rect| a.union(b).area() - a.area() - b.area();
        loop {
            // Joins what takes about as long together. A tall one and a wide one stay apart even where they cross.
            while let Some(i) = all.iter().position(|m| more(*m, d) < each) {
                d = d.union(all.swap_remove(i))
            }
            all.push(d);
            self.is_all |= d.area() > self.screen.area() * 0.9;
            if all.len() <= Self::MOST {
                return;
            }
            // One too many, so the two that lose the least by it become one, which may reach others.
            let pairs = (1..all.len()).flat_map(|j| (0..j).map(move |i| (i, j)));
            let (i, j) = pairs
                .min_by(|a, b| more(all[a.0], all[a.1]).total_cmp(&more(all[b.0], all[b.1])))
                .unwrap();
            d = all.swap_remove(j).union(all.swap_remove(i))
        }
    }
    /// Along with all of whatever can't be drawn in part, if any of that has to be. If it's nearly everything, it's everything.
    fn with<I: Iterator<Item = Rect>>(mut self, whole: impl Fn() -> I) -> Vec<Rect> {
        let screen = self.screen;
        let far = if self.slack { 0.5 } else { 0.0 };
        let cuts = |m: &Rect, w: Rect| m.grow(far).intersect(w).area() > 0.0 && !m.grow(0.025).holds(w);
        while let Some(w) = whole()
            .map(|w| w.intersect(screen))
            .find(|w| self.all.iter().any(|m| cuts(m, *w)))
        {
            let mut all = w;
            self.all.retain(|m| {
                let apart = !cuts(m, w);
                if !apart {
                    all = all.union(*m)
                }
                apart
            });
            self.add(all)
        }
        let area: f32 = self.all.iter().map(|r| r.area()).sum();
        if area > screen.area() * 0.9 {
            alloc::vec![screen]
        } else {
            self.all
        }
    }
}
impl Extend<Rect> for Dirty {
    fn extend<T: IntoIterator<Item = Rect>>(&mut self, found: T) {
        found.into_iter().filter(|d| d.area() > 0.0).for_each(|d| self.add(d))
    }
}

/// Used by the frame node, so painting is pulled through the same graph as everything else.
pub(crate) fn frame_node(root: Rc<El>) -> Signal<Rc<Laid>> {
    Signal::memo("frame", move |last: Option<&Rc<Laid>>| {
        Some(walk(&root, last.map_or_else(Draft::default, |f| f.outdated())))
    })
    .steady()
}
/// How each of what's `late` in there looks now, and how far what scrolls has: mostly only one of them changes.
pub(crate) struct LooksOf {
    late: Signal<Vec<Seen>>,
    steps: Signal<SmallVec<[Step; 1]>>,
}
impl LooksOf {
    pub(crate) fn new(frame: Signal<Rc<Laid>>) -> Self {
        let late = Signal::memo("late", move |_| {
            Some(frame.it().late.borrow().iter().map(Late::look).collect())
        });
        let steps = Signal::memo("steps", move |_| {
            Some(frame.it().rides.borrow().iter().map(|r| r.step()).collect())
        });
        LooksOf {
            late: late.steady(),
            steps: steps.steady(),
        }
    }
    pub(crate) fn peek(&self) -> Looks {
        Looks {
            late: self.late.peek(),
            steps: self.steps.peek(),
        }
    }
    pub(crate) fn is_stale(&self) -> bool {
        self.late.is_stale() || self.steps.is_stale()
    }
}
