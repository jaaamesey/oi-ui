//! Layout, one property at a time.
//!
//! Every size is its own lazy node, and each only reads properties earlier in this order:
//!
//!   style → min_w, max_w (children first) → w (parents first) → nat_h (children first) → h (parents first) → positions
//!
//! Text needs its width to know its height, and heights never feed back into widths, so this can't
//! loop: one evaluation per property gives the final answer. A fill or percentage inside a parent
//! that fits its content counts as its natural size while that parent is being sized.
use crate::{element::*, reactive::Signal, text::{Shaped, shape}, window::{Live, Window}};
use alloc::{rc::Rc, vec::Vec};
use core::cell::Cell;

type Slot<T> = Cell<Option<Signal<T>>>;

#[derive(Default)]
pub struct Props {
    min_w: Slot<f32>, max_w: Slot<f32>, w: Slot<f32>, nat_h: Slot<f32>, h: Slot<f32>, offer_w: Slot<f32>, offer_h: Slot<f32>,
    children: Slot<Kids>, main: Slot<Main>, positions: Slot<Vec<(f32, f32)>>,
    shaped: Slot<Shaped>, lines: Slot<Shaped>,
    pub(crate) paint: Slot<Rc<Vec<crate::paint::Item>>>,
}

#[derive(Clone)]
pub struct Kids(pub Rc<Vec<Rc<El>>>);
impl PartialEq for Kids {
    fn eq(&self, o: &Self) -> bool { self.0.len() == o.0.len() && self.0.iter().zip(o.0.iter()).all(|(a, b)| Rc::ptr_eq(a, b)) }
}

/// Sizes along the container's main axis, and which wrapped line each child is on.
#[derive(Clone, PartialEq, Default)]
pub struct Main { sizes: Vec<f32>, line: Vec<usize> }

#[derive(Clone, Copy, PartialEq)]
enum Axis { X, Y }
use Axis::*;

macro_rules! property {
    ($(#[$doc:meta])* $name:ident: $t:ty = $compute:ident) => {
        $(#[$doc])*
        pub fn $name(self: &Rc<Self>) -> $t {
            let s = self.props.$name.get().unwrap_or_else(|| {
                let el = Rc::downgrade(self);
                let s = self.scope.run(|| Signal::named(stringify!($name), move || el.upgrade().unwrap().$compute()));
                self.props.$name.set(Some(s));
                s
            });
            s.get()
        }
    };
}
pub(crate) use property;

pub fn px(l: Len) -> f32 {
    match l { Len::U(u) => u * Window::unit(), Len::Hairline => 1.0 / Live::scale(), _ => 0.0 }
}
pub fn val<T: Clone>(v: &Option<Val<T>>, or: T) -> T { v.as_ref().map_or(or, Val::get) }

impl El {
    property!(/// Narrowest width that doesn't cut content.
        min_w: f32 = compute_min_w);
    property!(/// Width with nothing wrapped.
        max_w: f32 = compute_max_w);
    property!(/// Final width.
        w: f32 = compute_w);
    property!(/// Height the content wants at the final width.
        nat_h: f32 = compute_nat_h);
    property!(/// Final height.
        h: f32 = compute_h);
    property!(/// Content width this element could give a child, without asking what's inside.
        offer_w: f32 = compute_offer_w);
    property!(offer_h: f32 = compute_offer_h);
    property!(main: Main = compute_main);
    property!(/// Where each child goes, relative to this element.
        positions: Vec<(f32, f32)> = compute_positions);
    property!(shaped: Shaped = compute_shaped);
    property!(lines: Shaped = compute_lines);
    property!(/// Child elements, with branches and loops flattened out.
        children: Kids = compute_children);

    /// A property's node by name, if anything has asked for it yet.
    pub(crate) fn property_id(&self, name: &str) -> Option<crate::reactive::Id> {
        let p = &self.props;
        match name {
            "min_w" => &p.min_w, "max_w" => &p.max_w, "w" => &p.w, "nat_h" => &p.nat_h, "h" => &p.h, "offer_w" => &p.offer_w, "offer_h" => &p.offer_h,
            "main" => return p.main.get().map(|s| s.id),
            _ => return None,
        }.get().map(|s| s.id)
    }

    fn compute_children(self: Rc<Self>) -> Kids {
        fn flatten(c: &Child, out: &mut Vec<Rc<El>>) {
            match c { Child::El(e) => out.push(e.clone()), Child::Slot(s) => s.it().iter().for_each(|c| flatten(c, out)) }
        }
        let (kids, mut out) = (self.kids.borrow().clone(), Vec::new());
        kids.iter().for_each(|c| flatten(c, &mut out));
        out.iter().enumerate().for_each(|(i, e)| e.index.set(i));
        Kids(Rc::new(out))
    }

    /// Strokes and fills follow their container's shape and take no part in layout.
    pub fn in_flow(&self) -> bool { !matches!(self.kind, Kind::Fill | Kind::Stroke) }
    fn flow(self: &Rc<Self>) -> Vec<Rc<El>> { self.children().0.iter().filter(|c| c.in_flow()).cloned().collect() }

    /// Left, top, right, bottom.
    pub fn pad(&self) -> [f32; 4] {
        let s = &self.style;
        let all = val(&s.pad, Len::U(0.0));
        let (x, y) = (val(&s.px, all), val(&s.py, all));
        [val(&s.pl, x), val(&s.pt, y), val(&s.pr, x), val(&s.pb, y)].map(px)
    }
    fn pad_x(&self) -> f32 { let p = self.pad(); p[0] + p[2] }
    fn pad_y(&self) -> f32 { let p = self.pad(); p[1] + p[3] }
    fn gap(&self) -> f32 { px(val(&self.style.gap, Len::U(0.0))) }
    fn gaps(&self, n: usize) -> f32 { self.gap() * n.saturating_sub(1) as f32 }
    fn len(&self, a: Axis) -> Len { val(if a == X { &self.style.w } else { &self.style.h }, Len::Fit) }
    fn limits(&self, a: Axis) -> (f32, f32) {
        let (min, max) = if a == X { (&self.style.min_w, &self.style.max_w) } else { (&self.style.min_h, &self.style.max_h) };
        (min.as_ref().map_or(0.0, |v| px(v.get())), max.as_ref().map_or(f32::INFINITY, |v| px(v.get())))
    }
    fn limit(&self, a: Axis, v: f32) -> f32 { let (min, max) = self.limits(a); v.min(max).max(min) }
    /// An explicit length, or the content's.
    fn natural(&self, a: Axis, content: impl FnOnce() -> f32) -> f32 {
        self.limit(a, match self.len(a) { l @ (Len::U(_) | Len::Hairline) => px(l), _ => content() })
    }
    fn wraps(&self) -> bool { self.kind == Kind::H && val(&self.style.wrap, false) }
    fn scrolls(&self) -> bool { self.scroll.is_some() }
    /// How this element sits across its parent.
    pub(crate) fn cross_align(&self, parent: &El) -> Align {
        let own = self.style.place.as_ref().map(Val::get);
        own.unwrap_or_else(|| val(&parent.style.align, if parent.kind == Kind::H { Align::Center } else { Align::Stretch }))
    }
    fn stretches(&self, a: Axis, parent: &El) -> bool {
        match self.len(a) { Len::Fill(_) => true, Len::Fit => self.cross_align(parent) == Align::Stretch, _ => false }
    }

    /// Whether this size comes from above rather than from content. Decided by style alone.
    fn definite(&self, a: Axis) -> bool {
        let Some(p) = self.parent.upgrade() else { return true };
        let main = (p.kind == Kind::H) == (a == X);
        match self.len(a) {
            Len::U(_) | Len::Hairline => true,
            Len::Fill(_) if a == Y && p.scrolls() => false,
            Len::Fill(_) | Len::Pct(_) => p.definite(a),
            Len::Fit => !main && self.stretches(a, &p) && p.definite(a),
        }
    }
    fn compute_offer_w(self: Rc<Self>) -> f32 {
        let outer = match self.parent.upgrade() {
            Some(p) if !self.definite(X) => self.limit(X, p.offer_w()),
            _ => self.w(),
        };
        (outer - self.pad_x()).max(0.0)
    }
    fn compute_offer_h(self: Rc<Self>) -> f32 {
        if self.definite(Y) && !self.scrolls() { (self.h() - self.pad_y()).max(0.0) } else { f32::INFINITY }
    }

    fn compute_min_w(self: Rc<Self>) -> f32 { self.content_width(true) }
    fn compute_max_w(self: Rc<Self>) -> f32 { self.content_width(false) }
    fn content_width(self: &Rc<Self>, narrow: bool) -> f32 {
        self.natural(X, || self.pad_x() + match self.kind {
            Kind::V | Kind::H => {
                let kids = self.flow();
                let widths = kids.iter().map(|k| if narrow { k.min_w() } else { k.max_w() });
                let stacked = self.kind == Kind::V || (narrow && self.wraps());
                if stacked { widths.fold(0.0, f32::max) } else { self.gaps(kids.len()) + widths.sum::<f32>() }
            }
            Kind::Text if narrow && !val(&self.style.nowrap, false) => self.shaped().min,
            Kind::Text => self.shaped().max,
            Kind::Input => if narrow { 0.0 } else { 48.0 * Window::unit() },
            Kind::Icon => self.icon_size(),
            Kind::Fill | Kind::Stroke => 0.0,
        })
    }
    pub(crate) fn icon_size(&self) -> f32 { val(&self.style.size, Num(5.0)).0 * Window::unit() }

    fn inner_w(self: &Rc<Self>) -> f32 { (self.w() - self.pad_x()).max(0.0) }
    fn inner_h(self: &Rc<Self>) -> f32 { (self.h() - self.pad_y()).max(0.0) }

    fn compute_w(self: Rc<Self>) -> f32 {
        let Some(p) = self.parent.upgrade() else { return Live::w() };
        if !self.in_flow() { return p.w() }
        if p.kind == Kind::H { p.children(); return p.main().sizes[self.index.get()] }
        let full = p.inner_w();
        self.limit(X, match self.len(X) {
            l @ (Len::U(_) | Len::Hairline) => px(l),
            Len::Pct(f) => f * full,
            _ if self.stretches(X, &p) => full,
            _ => self.max_w().min(self.min_w().max(full)),
        })
    }

    fn compute_nat_h(self: Rc<Self>) -> f32 {
        self.natural(Y, || self.pad_y() + match self.kind {
            Kind::V => { let kids = self.flow(); self.gaps(kids.len()) + kids.iter().map(El::nat_h).sum::<f32>() }
            Kind::H => { let lines = self.line_heights(); self.gaps(lines.len()) + lines.iter().sum::<f32>() }
            Kind::Text | Kind::Input => self.lines().height,
            Kind::Icon => self.icon_size(),
            Kind::Fill | Kind::Stroke => 0.0,
        })
    }
    fn line_heights(self: &Rc<Self>) -> Vec<f32> {
        let kids = self.flow();
        if !self.wraps() { return alloc::vec![kids.iter().map(El::nat_h).fold(0.0, f32::max)] }
        let main = self.main();
        let mut out = Vec::new();
        for k in kids {
            let line = main.line[k.index.get()];
            if line >= out.len() { out.resize(line + 1, 0.0) }
            out[line] = f32::max(out[line], k.nat_h());
        }
        out
    }

    fn compute_h(self: Rc<Self>) -> f32 {
        let Some(p) = self.parent.upgrade() else { return Live::h() };
        if !self.in_flow() { return p.h() }
        if p.kind == Kind::V {
            // Only sizes that share space need their siblings.
            let shares = matches!(self.len(Y), Len::Fill(_) | Len::Pct(_)) || self.scrolls();
            return if shares { p.children(); p.main().sizes[self.index.get()] } else { self.nat_h() };
        }
        let full = || if p.wraps() { p.line_heights()[p.main().line[self.index.get()]] } else { p.inner_h() };
        match self.len(Y) {
            Len::Pct(f) => self.limit(Y, f * full()),
            Len::Fill(_) | Len::Fit if self.stretches(Y, &p) => self.limit(Y, full()),
            _ => self.nat_h(),
        }
    }

    /// Shares out the main axis. Solved directly, with no repeated clamping.
    fn compute_main(self: Rc<Self>) -> Main {
        let kids = self.children().0;
        let mut out = Main { sizes: alloc::vec![0.0; kids.len()], line: alloc::vec![0; kids.len()] };
        let a = if self.kind == Kind::H { X } else { Y };
        let natural = |k: &Rc<El>| if a == X { k.max_w() } else { k.nat_h() };
        let full = if a == X { self.inner_w() } else { self.inner_h() };
        if self.wraps() {
            let (mut x, mut line) = (0.0, 0);
            for (i, k) in kids.iter().enumerate().filter(|k| k.1.in_flow()) {
                let size = natural(k).min(full.max(k.min_w()));
                if x > 0.0 && x + size > full + 0.01 { x = 0.0; line += 1 }
                x += size + self.gap();
                (out.sizes[i], out.line[i]) = (size, line);
            }
            return out;
        }
        // In a scrolling column there's no fixed space to share: everything is its natural size.
        let shares = !(a == Y && self.scrolls());
        let (mut used, mut grow, mut shrink) = (self.gaps(self.flow().len()), Vec::new(), Vec::new());
        for (i, k) in kids.iter().enumerate().filter(|k| k.1.in_flow()) {
            match k.len(a) {
                Len::Fill(weight) if shares => { let (lo, hi) = k.limits(a); grow.push((i, weight, lo, hi)); continue }
                Len::Pct(f) if shares => out.sizes[i] = k.limit(a, f * full),
                Len::U(_) | Len::Hairline => out.sizes[i] = natural(k),
                _ => {
                    out.sizes[i] = natural(k);
                    let least = if a == X { k.min_w() } else if k.scrolls() { k.limits(Y).0 } else { out.sizes[i] };
                    shrink.push((i, out.sizes[i] - least));
                }
            }
            used += out.sizes[i];
        }
        let slack: f32 = shrink.iter().map(|s| s.1).sum();
        let over = (used - full).clamp(0.0, slack);
        if shares && over > 0.0 { for (i, give) in shrink { out.sizes[i] -= over * give / slack } }
        let level = fill_level(&grow, full - used);
        for (i, weight, lo, hi) in grow { out.sizes[i] = (weight * level).min(hi).max(lo) }
        out
    }

    fn compute_positions(self: Rc<Self>) -> Vec<(f32, f32)> {
        let kids = self.children().0;
        let [left, top, ..] = self.pad();
        let (gap, row, justify) = (self.gap(), self.kind == Kind::H, val(&self.style.justify, Align::Start));
        let flow: Vec<_> = kids.iter().filter(|k| k.in_flow()).collect();
        let lines = if row { self.line_heights() } else { alloc::vec![] };
        let line_of = |k: &El| if self.wraps() { self.main().line[k.index.get()] } else { 0 };
        let size = |k: &Rc<El>| if row { k.w() } else { k.h() };
        let mut out = alloc::vec![(0.0, 0.0); kids.len()];
        let mut cross_at = 0.0;
        for line in 0..lines.len().max(1) {
            let on: Vec<_> = flow.iter().filter(|k| line_of(k) == line).collect();
            // Only reads the full size when something has to be placed against it.
            let spare = || (if row { self.inner_w() } else { self.inner_h() }) - on.iter().map(|k| size(k)).sum::<f32>() - self.gaps(on.len());
            let (mut at, step) = match justify {
                Align::Center => (spare().max(0.0) / 2.0, gap),
                Align::End => (spare().max(0.0), gap),
                Align::Between if on.len() > 1 => (0.0, gap + spare().max(0.0) / (on.len() - 1) as f32),
                _ => (0.0, gap),
            };
            let height = if self.wraps() { lines[line] } else if row { self.inner_h() } else { 0.0 };
            for k in on {
                let room = || if row { height - k.h() } else { self.inner_w() - k.w() };
                let cross = match k.cross_align(&self) { Align::Center => room() / 2.0, Align::End => room(), _ => 0.0 };
                out[k.index.get()] = if row { (left + at, top + cross_at + cross) } else { (left + cross, top + at) };
                at += size(k) + step;
            }
            cross_at += height + gap;
        }
        out
    }

    /// Height of everything inside, which for a scroller can exceed its own.
    pub fn content_h(self: &Rc<Self>) -> f32 {
        let (kids, at) = (self.children().0, self.positions());
        kids.iter().zip(at).filter(|k| k.0.in_flow()).map(|(k, p)| p.1 + k.h()).fold(0.0, f32::max) + self.pad()[3]
    }

    /// Text style: this element's, or the nearest container's, with `size` and `weight` applied.
    pub(crate) fn text_style(&self) -> crate::theme::TextStyle {
        let up = || self.parent.upgrade().map_or_else(crate::theme::body, |p| p.text_style());
        let mut style = self.style.style.as_ref().map_or_else(up, Val::get);
        if self.kind == Kind::Icon { return style }
        if let Some(v) = &self.style.size { style.line *= v.get().0 / style.size; style.size = v.get().0 }
        if let Some(v) = &self.style.weight { style.weight = v.get().0 }
        style
    }
    fn compute_shaped(self: Rc<Self>) -> Shaped {
        let text = match self.style.on.value { Some(v) => v.get(), None => val(&self.style.label, "".into()) };
        shape(&text, self.text_style())
    }
    fn compute_lines(self: Rc<Self>) -> Shaped {
        let s = self.shaped();
        // The width came from this text unless a parent decided it; one line stays one line either way.
        if self.kind == Kind::Input || val(&self.style.nowrap, false) || s.max <= self.inner_w() { s } else { s.broken(self.inner_w()) }
    }
}

/// The level `l` where every `clamp(weight * l, lo, hi)` adds up to `space`. The sum is piecewise
/// linear in `l`, so walk its corners and interpolate.
fn fill_level(items: &[(usize, f32, f32, f32)], space: f32) -> f32 {
    let total = |l: f32| items.iter().map(|&(_, w, lo, hi)| (w * l).min(hi).max(lo)).sum::<f32>();
    let mut corners: Vec<f32> = items.iter().flat_map(|&(_, w, lo, hi)| [lo / w, hi / w]).filter(|c| c.is_finite()).collect();
    corners.sort_by(f32::total_cmp);
    let mut from = 0.0;
    for c in corners {
        if total(c) >= space { let (a, b) = (total(from), total(c)); return if b > a { from + (c - from) * ((space - a) / (b - a)).max(0.0) } else { from } }
        from = c;
    }
    let weight: f32 = items.iter().filter(|i| from * i.1 < i.3).map(|i| i.1).sum();
    if weight > 0.0 { from + (space - total(from)).max(0.0) / weight } else { from }
}
