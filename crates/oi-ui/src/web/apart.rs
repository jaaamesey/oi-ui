//! The largest list, scrolled by the browser itself: see [`Apart`]. What's in it is on a canvas in an element that scrolls, which goes on in
//! a thread of the browser's however busy the page is. That takes no worker, and no memory shared with one.
//!
//! It only does if no listener that could stop a wheel is there: not on what's around that element, and in Chromium not on what lies under it
//! either. So those are only on elements around its edges, and on ones that cover what in it isn't for scrolling.
use super::*;
use crate::{
    gpu::{Canvas, Layers, Over as Lay},
    layout::Axis,
    stage::{Apart, Taken},
};
use alloc::rc::Rc;

/// The page counts from the start of what scrolls, but only this far, in units. Its numbers aren't exact enough for more, so a longer list
/// has a part of it at a time.
const LONGEST: f64 = 500_000.0;

/// Its scroll bars go along with it, page busy or not. Browsers that can't do that have them moved with each frame.
pub(super) const BARS: &str =
    "@keyframes oi-bar{from{transform:translate(var(--oi-from))}to{transform:translate(var(--oi-to))}}
.oi-bar{position:absolute;transform:translate(var(--oi-to))}
@supports(animation-timeline:scroll()){.oi-bar{animation:oi-bar linear both;animation-timeline:scroll(nearest y)}
.oi-bar.oi-x{animation-timeline:scroll(nearest x)}}";

/// A canvas over the main one.
struct Over {
    canvas: dom::HtmlCanvasElement,
    board: Option<Board>,
    on: Canvas,
    /// Which part of that it showed last.
    shows: Option<[u32; 4]>,
}
/// Why nothing shows, or not all of it.
pub(super) enum Not {
    /// It has to be tried again, all of it.
    Yet,
    /// The browser has no more room for canvases, say.
    Ever,
}
impl Over {
    fn new(style: &str) -> Self {
        let canvas = make("canvas");
        attribute(&canvas, "style", style);
        Over {
            canvas: canvas.unchecked_into(),
            board: None,
            on: Canvas::default(),
            shows: None,
        }
    }
    /// Draws what's new, and shows all of it or only `part`.
    fn show(
        &mut self,
        gpu: &mut Gpu,
        instance: &wgpu::Instance,
        like: &wgpu::SurfaceConfiguration,
        d: &Drawn,
        part: Option<[u32; 4]>,
    ) -> Result<(), Not> {
        let is_new = !d.damage.is_empty() || d.moved.is_some();
        if is_new {
            gpu.draw_on(&mut self.on, d)
        }
        let Some(target) = &self.on.target else { return Ok(()) };
        let all = [0, 0, target.width(), target.height()];
        let part = part.unwrap_or(all);
        // What it's in front of can be somewhere else with nothing in front of it any different.
        if self.shows.replace(part) == Some(part) && !is_new {
            return Ok(());
        }
        if self.board.is_none() {
            let surface = match instance.create_surface(wgpu::SurfaceTarget::Canvas(self.canvas.clone())) {
                Ok(s) => s,
                Err(why) => {
                    crate::reactive::warn(format!("no canvas for `async_scroll`, so it's off: {why}"));
                    return Err(Not::Ever);
                }
            };
            let config = wgpu::SurfaceConfiguration {
                width: 0,
                height: 0,
                alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
                ..like.clone()
            };
            self.board = Some(Board::new(&self.canvas, surface, config))
        }
        let board = self.board.as_mut().expect("it was just made if there was none");
        let zoom = d.real_pixels_because("the canvas is made of them") / FOREIGN;
        if board.show(gpu, target, part, zoom, |_, _| ()) {
            Ok(())
        } else {
            Err(Not::Yet)
        }
    }
}

/// The elements for it, and what they were last told.
pub(super) struct Loose {
    /// Over all that takes other input. It takes none itself.
    pub(super) all: dom::HtmlElement,
    pub(super) scroller: dom::HtmlElement,
    /// As large as all that can be scrolled.
    range: dom::HtmlElement,
    inside: Over,
    front: Over,
    /// The scroll bars, sideways and up and down, how they look now, and whether the browser moves them.
    bars: [(dom::HtmlElement, String); 2],
    moves: bool,
    /// What a wheel turns on everywhere else: above it, below it, left and right.
    around: [dom::HtmlElement; 4],
    /// What lies over it, and what goes along in it, for the places that aren't for scrolling it. Those that aren't needed any more are kept.
    covers: [Vec<(dom::HtmlElement, String)>; 2],
    /// Those places, and `base` as it was when they were said to be there.
    taken: (Taken, (f64, f64)),
    /// Which one it is now, if there's one.
    id: Option<u32>,
    /// Where that was, for what's around it.
    hole: Option<[f64; 4]>,
    /// The same on the main canvas, as what's in front is drawn there around it.
    over: Option<[u32; 4]>,
    layers: Option<Layers>,
    /// Where that was last put, with nothing to draw.
    last: Option<Apart>,
    /// How far that had travelled at the page's own start.
    base: (f64, f64),
    /// How far the page says it has scrolled, as was last heard of.
    known: (f64, f64),
    /// How far it lets anyone scroll. Safari goes past that and bounces back, which isn't for the app to know.
    most: (f64, f64),
    /// When that was.
    pub(super) at: f64,
    styles: BTreeMap<&'static str, String>,
}
impl Loose {
    pub(super) fn new(pad: &dom::HtmlElement) -> Self {
        let around = core::array::from_fn(|_| {
            let e = super::make("div");
            super::on(&e, "wheel", wheel);
            tried(pad.append_child(&e));
            e
        });
        let make = |tag: &str, id: &str, style: &str| {
            let e = super::make(tag);
            attribute(&e, "id", id);
            attribute(&e, "style", style);
            e
        };
        let all = make(
            "div",
            "oi-over",
            "position:fixed;inset:0;display:none;pointer-events:none;-webkit-user-select:none;user-select:none",
        );
        attribute(&all, "aria-hidden", "true");
        let scroller = make(
            "div",
            "oi-scroll",
            "position:absolute;pointer-events:auto;outline:none;scrollbar-width:none;overscroll-behavior:contain;overflow-anchor:none;will-change:transform",
        );
        attribute(&scroller, "tabindex", "-1");
        let range = make("div", "oi-range", "position:relative;overflow:clip");
        let inside = Over::new("position:absolute;left:0;top:0;pointer-events:none");
        // In there too, where it stays put. Anywhere else over it, Chromium asks the page about every wheel.
        let front = Over::new("position:sticky;left:0;top:0;display:block;pointer-events:none");
        tried(range.append_child(&inside.canvas));
        // They're under what's in front, and stay put as well.
        let holder = make(
            "div",
            "oi-bars",
            "position:sticky;left:0;top:0;width:0;height:0;pointer-events:none",
        );
        let bars = ["oi-bar oi-x", "oi-bar"].map(|class| {
            let e = super::make("div");
            attribute(&e, "class", class);
            tried(holder.append_child(&e));
            (e, String::new())
        });
        tried(range.append_child(&holder));
        tried(range.append_child(&front.canvas));
        tried(scroller.append_child(&range));
        tried(all.append_child(&scroller));
        let new = Loose {
            all,
            scroller,
            range,
            inside,
            front,
            bars,
            moves: dom::css::supports("(animation-timeline:scroll())").unwrap_or(false),
            around,
            covers: Default::default(),
            taken: Default::default(),
            id: None,
            hole: None,
            over: None,
            layers: None,
            last: None,
            base: (0.0, 0.0),
            known: (0.0, 0.0),
            most: (0.0, 0.0),
            at: f64::MIN,
            styles: BTreeMap::new(),
        };
        new.surround(None);
        new
    }
    /// Has wheels turn everywhere but here, given as how far each side is from the page's own.
    fn surround(&self, hole: Option<[f64; 4]>) {
        let Some([left, top, w, h]) = hole.map(|h| h.map(|v| v * FOREIGN as f64)) else {
            attribute(&self.around[0], "style", "position:absolute;inset:0");
            for e in &self.around[1..] {
                attribute(e, "style", "display:none")
            }
            return;
        };
        let (right, bottom) = (left + w, top + h);
        let parts = [
            format!("left:0;right:0;top:0;height:{top}px"),
            format!("left:0;right:0;top:{bottom}px;bottom:0"),
            format!("left:0;width:{left}px;top:{top}px;height:{h}px"),
            format!("left:{right}px;right:0;top:{top}px;height:{h}px"),
        ];
        for (e, part) in self.around.iter().zip(parts) {
            attribute(e, "style", &format!("position:absolute;{part}"))
        }
    }
    /// The graphics device has gone, and all that was on it.
    pub(super) fn lose(&mut self) {
        for o in [&mut self.inside, &mut self.front] {
            (o.board, o.on, o.shows) = (None, Canvas::default(), None)
        }
        self.layers = None
    }
    fn style(&mut self, of: &'static str, value: String) {
        if self.styles.get(of) == Some(&value) {
            return;
        }
        let (e, name) = match of.split_once(' ') {
            Some(("canvas", name)) => (self.inside.canvas.unchecked_ref::<dom::HtmlElement>(), name),
            Some(("range", name)) => (&self.range, name),
            Some(("all", name)) => (&self.all, name),
            _ => (&self.scroller, of),
        };
        property(e, name, &value);
        self.styles.insert(of, value);
    }
    /// How far it has scrolled. The page's own functions for that leave out parts of a pixel.
    fn scrolled(&self) -> (f64, f64) {
        let get = |name: &str, most: f64| {
            let v = js_sys::Reflect::get(&self.scroller, &name.into()).ok();
            v.and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, most)
        };
        (get("scrollLeft", self.most.0), get("scrollTop", self.most.1))
    }
    fn scroll(&mut self, to: (f64, f64)) {
        for (name, to) in [("scrollLeft", to.0), ("scrollTop", to.1)] {
            if let Err(why) = js_sys::Reflect::set(&self.scroller, &name.into(), &to.into()) {
                tried::<()>(Err(why))
            }
        }
        // It may have to round that.
        self.known = self.scrolled()
    }
    /// How far the browser has scrolled it since that was last asked, in units.
    pub(super) fn moved(&mut self) -> Option<(f64, f64)> {
        self.id?;
        let now = self.scrolled();
        let was = core::mem::replace(&mut self.known, now);
        let unit = FOREIGN as f64;
        let by = ((now.0 - was.0) / unit, (now.1 - was.1) / unit);
        (by != (0.0, 0.0)).then_some(by)
    }
    /// Whether something landed on it while it was still moving.
    pub(super) fn is_stopped(&self, e: &dom::PointerEvent, now: f64) -> bool {
        let on = e.target().and_then(|t| t.dyn_into::<dom::Element>().ok());
        self.id.is_some() && now - self.at < 60.0 && on.is_some_and(|t| self.scroller.contains(Some(&t)))
    }
    pub(super) fn hide(&mut self) {
        self.last = None;
        if self.id.take().is_some() {
            self.style("all display", "none".into());
            (self.hole, self.over) = (None, None);
            self.surround(None);
            // That's the memory of many screens.
            self.lose();
            for o in [&self.inside, &self.front] {
                o.canvas.set_width(0)
            }
        }
    }
    /// Puts it on the page as it is now.
    pub(super) fn show(
        &mut self,
        a: &Apart,
        gpu: &mut Gpu,
        instance: &wgpu::Instance,
        like: &wgpu::SurfaceConfiguration,
    ) -> Result<(), Not> {
        self.place(a, false);
        let mut last = a.clone();
        for d in [&mut last.inside, &mut last.front] {
            (d.frame, d.damage, d.moved) = (Rc::default(), Vec::new(), None)
        }
        self.last = Some(last);
        self.inside.show(gpu, instance, like, &a.inside, None)?;
        self.front.show(gpu, instance, like, &a.front, Some(view(a)))
    }
    /// Whether what's in front of it, but not over it, is any different from when that was last asked. That goes on the main canvas.
    pub(super) fn is_around(&mut self, a: &Apart) -> bool {
        let view = Some(view(a));
        core::mem::replace(&mut self.over, view) != view
            || a.front.damage.iter().any(|d| !a.view.grow(0.01).holds(*d))
            || a.front.moved.is_some()
    }
    /// Puts all of that there.
    pub(super) fn go_around(&mut self, a: &Apart, gpu: &Gpu, on: &wgpu::Texture) {
        let ([x, y, w, h], all) = (view(a), (on.width(), on.height()));
        let (right, bottom) = (x + w, y + h);
        let parts = [
            [0, 0, all.0, y],
            [0, bottom, all.0, all.1.saturating_sub(bottom)],
            [0, y, x, h],
            [right, y, all.0.saturating_sub(right), h],
        ];
        if let Some(front) = &self.front.on.target {
            let layers = self.layers.get_or_insert_with(|| gpu.layers());
            layers.put(on, &parts.map(|at| Lay::Part(front, [at[0], at[1]], at)))
        }
    }
    /// It has come to rest, so nobody notices if the page starts to count from somewhere else.
    pub(super) fn settle(&mut self) {
        if let Some(a) = self.last.take() {
            self.place(&a, true);
            self.last = Some(a)
        }
    }
    fn place(&mut self, a: &Apart, resting: bool) {
        let scale = a
            .inside
            .real_pixels_because("the page's elements start on whole ones, as what's drawn does")
            as f64;
        let whole = |v: f64| libm::round(v * scale) / scale;
        let edges = [a.view.x, a.view.y, a.view.right(), a.view.bottom()].map(|v| whole(v as f64));
        let (left, top, w, h) = (edges[0], edges[1], edges[2] - edges[0], edges[3] - edges[1]);
        let is_new = self.id.replace(a.id) != Some(a.id);
        if is_new {
            self.style("all display", "block".into())
        }
        let was = self.base;
        self.base = (
            base(was.0, (a.ends[0].0, a.ends[1].0), a.travel.0, w, is_new, resting, whole),
            base(was.1, (a.ends[0].1, a.ends[1].1), a.travel.1, h, is_new, resting, whole),
        );
        let (unit, base) = (FOREIGN as f64, self.base);
        let px = |v: f64| format!("{}px", v * unit);
        for (name, v) in [("left", left), ("top", top), ("width", w), ("height", h)] {
            self.style(name, px(v))
        }
        let hole = Some([left, top, w, h]);
        if self.hole != hole {
            self.hole = hole;
            self.surround(hole)
        }
        let long = (a.ends[1].0 - a.ends[0].0, a.ends[1].1 - a.ends[0].1);
        let goes = |long: f64| if long > 0.0 { "auto" } else { "hidden" };
        self.style("overflow-x", goes(long.0).into());
        self.style("overflow-y", goes(long.1).into());
        let ways = [("pan-x ", long.0), ("pan-y ", long.1)].map(|(way, long)| if long > 0.0 { way } else { "" });
        self.style("touch-action", format!("{}pinch-zoom", ways.concat()));
        let far = |end: f64, base: f64| (end - base).clamp(0.0, LONGEST);
        let far = (far(a.ends[1].0, base.0), far(a.ends[1].1, base.1));
        self.style("range width", px(w + far.0));
        self.style("range height", px(h + far.1));
        self.most = (far.0 * unit, far.1 * unit);
        self.style("canvas left", px(a.corner.0 - left - base.0));
        self.style("canvas top", px(a.corner.1 - top - base.1));
        // The app can have scrolled it as well, and it's further along on the page once that counts from somewhere else.
        let to = ((a.travel.0 - base.0) * unit, (a.travel.1 - base.1) * unit);
        let off = (to.0 - self.known.0).abs().max((to.1 - self.known.1).abs());
        if is_new || base != was || off > 1.01 * unit / scale {
            self.scroll(to)
        }
        let ends = if self.moves {
            [base, (base.0 + far.0, base.1 + far.1)]
        } else {
            [a.travel; 2]
        };
        for (i, axis) in [Axis::X, Axis::Y].into_iter().enumerate() {
            let style = a.bars.iter().find(|b| b.axis == axis).map_or("display:none".into(), |b| {
                let edges = [b.rect.x, b.rect.y, b.rect.right(), b.rect.bottom()].map(|v| whole(v as f64));
                let [x, y, w, h] = [edges[0] - left, edges[1] - top, edges[2] - edges[0], edges[3] - edges[1]];
                let [from, to] = ends.map(|e| {
                    let by = px(b.along(a.ends, e) as f64);
                    if axis == Axis::X { by } else { format!("0,{by}") }
                });
                let c = b.color;
                let [red, green, blue] = [c.r, c.g, c.b].map(|v| v * 255.0);
                format!(
                    "left:{};top:{};width:{};height:{};border-radius:{};background:rgba({red},{green},{blue},{});--oi-from:{from};--oi-to:{to}",
                    px(x), px(y), px(w), px(h), px(w.min(h) / 2.0), c.a
                )
            });
            let (e, was) = &mut self.bars[i];
            if *was != style {
                attribute(e, "style", &style);
                *was = style
            }
        }
        self.cover(a, (left, top))
    }
    /// Covers what isn't for scrolling it.
    fn cover(&mut self, a: &Apart, (left, top): (f64, f64)) {
        if Rc::ptr_eq(&self.taken.0.places, &a.taken.places) && self.taken.1 == self.base {
            return;
        }
        self.taken = (a.taken.clone(), self.base);
        for (along, on) in [&self.all, &self.range].into_iter().enumerate() {
            let covers = &mut self.covers[along];
            let places = a.taken.places.iter().filter(|t| t.1 == (along == 1)).map(|t| t.0);
            let mut n = 0;
            let tell = |(e, was): &mut (dom::HtmlElement, String), style: String| {
                if *was != style {
                    attribute(e, "style", &style);
                    *was = style
                }
            };
            for r in places {
                if n == covers.len() {
                    let e = make("div");
                    super::on(&e, "wheel", wheel);
                    tried(on.append_child(&e));
                    covers.push((e, String::new()))
                }
                let (mut x, mut y) = (r.x as f64, r.y as f64);
                if along == 1 {
                    let from = a.taken.from;
                    (x, y) = (x - left + from.0 - self.base.0, y - top + from.1 - self.base.1)
                }
                let [x, y, w, h] = [x, y, r.w as f64, r.h as f64].map(|v| libm::round(v * FOREIGN as f64));
                let style = format!(
                    "position:absolute;pointer-events:auto;touch-action:pinch-zoom;left:{x}px;top:{y}px;width:{w}px;height:{h}px"
                );
                tell(&mut covers[n], style);
                n += 1
            }
            for e in &mut covers[n..] {
                tell(e, "display:none".into())
            }
        }
    }
}
/// Where it is on the main canvas.
fn view(a: &Apart) -> [u32; 4] {
    let scale = a.front.real_pixels_because("it's which part of a canvas to show");
    let [x, y, right, bottom] =
        [a.view.x, a.view.y, a.view.right(), a.view.bottom()].map(|v| libm::roundf(v * scale) as u32);
    [x, y, right - x, bottom - y]
}
/// From where the page is to count along one axis. Anything but `was` stops a glide in some browsers, so while it moves that's only for when
/// it would come to an end where the list doesn't.
fn base(
    was: f64,
    (start, end): (f64, f64),
    travel: f64,
    view: f64,
    is_new: bool,
    resting: bool,
    whole: impl Fn(f64) -> f64,
) -> f64 {
    let is_short = end - start <= LONGEST;
    let best = if is_short {
        whole(start)
    } else {
        whole((travel - LONGEST / 2.0).clamp(start, end - LONGEST))
    };
    let near = if resting { LONGEST / 4.0 } else { view * 2.0 };
    let at_start = was != whole(start) && (travel - was < near || resting && is_short);
    let at_end = end > was + LONGEST && was + LONGEST - travel < near;
    if is_new || at_start || at_end { best } else { was }
}
