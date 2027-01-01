//! Runs an app: input in, frames out. Hosts are thin adapters around this.
mod apart;
mod once;
use crate::{
    Signal, Str,
    animate::{self, Clocks, Grabbed, clocks},
    element::*,
    fail::{Fault, guard},
    input,
    layout::{Axis, val},
    paint::{self, Rect},
    reactive::*,
    rows::Rows,
    scroll::{self, Fling},
    theme::{Motions, Palette, Radii, Type},
    window::{Live, Window},
};
use alloc::{
    boxed::Box,
    collections::BTreeSet,
    format,
    rc::{Rc, Weak},
    string::String,
    vec::Vec,
};
pub use apart::{Apart, ScrollBar, Taken};
use core::{
    cell::{Cell, RefCell},
    ops::Range,
};
use once::{Layout, Once};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `id` tells fingers apart; `touch` pointers scroll and don't hover.
    Down {
        id: i32,
        x: f32,
        y: f32,
        touch: bool,
        shift: bool,
    },
    Move {
        id: i32,
        x: f32,
        y: f32,
        touch: bool,
    },
    Up {
        id: i32,
        x: f32,
        y: f32,
        touch: bool,
    },
    Cancel {
        id: i32,
    },
    /// The mouse left the window.
    Leave,
    /// A wheel with notches, which stops at the edges. Sideways it also moves the text in a field that's wider than it.
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// Fingers moving on a trackpad, which is the same as on glass. Only for hosts that know when they leave it and
    /// add no glide of their own; from any other, a trackpad is a `Wheel`.
    Pad {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// They've left it.
    PadUp,
    /// The host has scrolled what it was handed as a picture of its own, by so much: see [`Apart`].
    Scrolled {
        dx: f64,
        dy: f64,
    },
    /// A pointer has hold of the bar the host scrolls that with, or no longer has.
    Bar {
        axis: Axis,
        on: bool,
    },
    /// A right click, or whatever else asks for a menu there.
    Menu {
        x: f32,
        y: f32,
    },
    Key {
        key: Str,
        shift: bool,
        word: bool,
    },
    /// The same, but the host does by itself what a key does, unless something takes it: see [`Stage::took`].
    Offer {
        key: Str,
        shift: bool,
        word: bool,
    },
    Text(Str),
    /// What an input method has so far, with the caret in it. It replaces what it had before.
    Compose {
        text: Str,
        at: usize,
    },
    /// A native text input changed the focused field: new value and selection.
    Edit {
        value: Str,
        anchor: usize,
        focus: usize,
    },
    /// Assistive tech, or the host's own focus handling, acting on an element by id.
    Focus(u32),
    Activate(u32),
    Blur,
}

struct Press {
    id: i32,
    touch: bool,
    x: f32,
    y: f32,
    last: (f32, f32),
    target: Option<Rc<El>>,
    path: Vec<Rc<El>>,
    selecting: bool,
    scrolling: bool,
    bar: Option<Bar>,
    drag: Option<Dragging>,
    pull: Option<Pulling>,
    /** When it landed, and whether it has stayed there for long enough to mean something else. */
    since: f64,
    held: bool,
}
/// An element that wants to know of a finger before what's in it scrolls, and how far that has come lately.
struct Pulling {
    el: Rc<El>,
    on: On<Pull>,
    axis: Axis,
    trail: crate::slide::Trail,
}
/// An element being dragged, or that may be. `from` is where it started to move.
struct Dragging {
    el: Rc<El>,
    on: On<Drag>,
    axis: Option<Axis>,
    moved: bool,
    lost: bool,
    from: (f32, f32),
    /** Where it went down. */
    down: (f32, f32),
    /** Where the pointer is, once it has been told of, and where it was lately. */
    at: Option<(f32, f32)>,
    trail: crate::slide::Trail,
}
impl Dragging {
    fn note(&mut self, now: f64, x: f32, y: f32) {
        let was = self.at.replace((x, y)).unwrap_or((x, y));
        self.trail.note([(x - was.0) as f64, (y - was.1) as f64], now)
    }
}
/// A press on a scroll bar. A mouse takes hold at once; a finger has to rest on it first, or it's scrolling as usual.
struct Bar {
    el: Rc<El>,
    axis: Axis,
    since: f64,
    held: bool,
}

/// Something Tab comes past: an element, or rows of a list that aren't built.
enum Stop {
    El(Rc<El>),
    Rows(Rc<Rows>, Range<usize>),
}
/// How many rows Tab builds in search of something to focus before it goes on after the list.
const SEARCH: usize = 256;

/// Why what was laid out last isn't on screen yet, and what was there before stays for another frame.
#[derive(Clone, Copy, Default, PartialEq)]
enum Wait {
    #[default]
    No,
    /** There's something new that's `deferred`. It may be done by then, so that its fallback never shows. */
    ToMeasure,
    /** Something sets off, and this shows where it's going. */
    ToSetOff,
}

pub struct Stage {
    scope: Scope,
    pub window: Signal<Window>,
    root: Rc<El>,
    layout: Layout,
    /// What the host last put on screen, and how that looked.
    shown: Rc<paint::Frame>,
    styled: paint::Looks,
    /// What has come of it since, if anything has, and whether the host has yet to hear of it as something is about to move there.
    next: Option<Rc<paint::Frame>>,
    waits: Wait,
    /// How many frames in a row something changed as a result of being laid out.
    restless: u32,
    /// How many real pixels go in a unit.
    scale: f32,
    last_size: Option<(f32, f32, f32)>,
    /// The window's size when what has focus was last kept in view.
    fits: (f32, f32),
    now: f64,
    focus: Option<Rc<El>>,
    /// What had it last, from where Tab goes on. And the field and caret that were last scrolled to.
    left: Option<u32>,
    followed: Option<(u32, usize)>,
    hovered: Vec<Rc<El>>,
    press: Option<Press>,
    fling: Option<Fling>,
    /// Whether Tab goes on to what's around the interface after the last of it, rather than back to the first.
    pub(crate) lets_out: bool,
    /// Whether the last finger down went somewhere, and so wasn't after a field it was on.
    strayed: bool,
    /** When what's being dealt with happened, if a host only came to it later. Otherwise it's now. */
    at: Option<f64>,
    /** Whether something took the last key that was offered. */
    taken: bool,
    mouse: (f32, f32),
    /// Layers that want to be dealt with first, and what had focus before each.
    traps: Vec<(Rc<El>, Option<Rc<El>>)>,
    /// Whether the keyboard was used last, and whether it's what is being dealt with.
    keyed: bool,
    keying: bool,
    /// When, on what, and where.
    clicked: Option<(f64, u32, f32, f32)>,
    /// The host puts real text fields under the finger, and they place the caret.
    pub native_fields: bool,
    blink_from: f64,
    /// What a wheel moved, and when that was, as it has to come to rest.
    rolled: Option<(Rc<El>, f64)>,
    /// Whether a scroller has something to do before the next frame: see `look_behind`.
    behind: bool,
    /// Whether something has changed that isn't laid out yet. And whether a field was typed in, and by which keys, for when it is.
    changed: bool,
    /** Whether there's been a frame since the last input, and nothing was made ready after it. */
    drew: bool,
    /// The same for where things are.
    since: Option<f64>,
    asked: (bool, bool),
    /// Whether the host can scroll something by itself, and what it was handed for that last.
    can_take_apart: bool,
    /// Whether the host draws what it's told to, and works out by itself what's different.
    tells: bool,
    apart: Option<apart::Last>,
    /// How far it has been scrolled there since, and when that last was.
    owed: Option<(u32, [f64; 2], f64)>,
    /// What's drawn over the last frame, to show what it changed.
    marked: Vec<Rect>,
}

/// What's next for whoever runs the loop, as `Stage::idle` says.
#[derive(Clone, Copy, PartialEq, Debug)]
#[must_use]
pub enum Next {
    /** There's a new frame to draw. */
    Draw,
    /** Look for input, and call `idle` again. */
    Idle,
    /** Wait for input, and draw at this time if there's none. */
    At(f64),
    /** Wait for input. */
    Wait,
}

/// Something the host shows that isn't ours, by the name an element's `foreign` gave: where it goes, how much
/// of that shows, and how round its corners are.
#[derive(Clone, PartialEq, Debug)]
pub struct Foreign {
    pub name: Str,
    pub rect: Rect,
    pub clip: Rect,
    pub r: f32,
}

/// What a renderer needs for one frame.
#[derive(Clone)]
pub struct Drawn {
    pub frame: Rc<paint::Frame>,
    pub damage: Vec<Rect>,
    /// What to move before drawing the rest, for a host that asked for that.
    pub moved: Option<paint::Moved>,
    pub window: Window,
    /// Whether it lies over something, which shows wherever nothing is drawn.
    pub see_through: bool,
    /// What the host can scroll by itself, if it said it does. Then all the rest of this is only what's behind that.
    pub apart: Option<Apart>,
    /// What the host scrolls by itself, if that draws whatever it's told to. Then this has all of it in it, as the app has it.
    pub(crate) placed: Option<crate::roll::Placed>,
    /// Not public, so that an app can't make one of these to find out.
    pub(crate) scale: f32,
}
impl Drawn {
    /// For a host that has worked out by itself what's different.
    #[cfg(target_family = "wasm")]
    pub(crate) fn new(
        frame: Rc<paint::Frame>,
        damage: Vec<Rect>,
        moved: Option<paint::Moved>,
        window: Window,
        scale: f32,
    ) -> Self {
        Drawn {
            frame,
            damage,
            moved,
            window,
            see_through: false,
            apart: None,
            placed: None,
            scale,
        }
    }
    /// How many of the screen's own pixels go in a unit, for what draws them, which is all that ever needs it. To be treated like an
    /// `unsafe` block: it says why, and what comes out goes no further than it must.
    ///
    /// Lines thinner than a pixel are drawn as thick as one: the last before where they end, or the first of what they're in.
    pub fn real_pixels_because(&self, why: &'static str) -> f32 {
        debug_assert!(!why.is_empty(), "say why");
        self.scale
    }
}

#[cfg(all(feature = "headless", debug_assertions))]
crate::local!(static CHECKING: Cell<bool> = const { Cell::new(false) });
/// For tests that count what's asked of an app: whether this is only `is_up_to_date`, which no host does.
#[cfg(all(feature = "headless", debug_assertions))]
#[doc(hidden)]
pub fn is_checking() -> bool {
    CHECKING.get()
}

impl Stage {
    pub fn new(window: Window, app: impl Fn(Signal<Window>) + 'static) -> Self {
        let scope = Scope::new();
        scope.run(|| {
            let window = Signal::new(window);
            Window::install(window);
            Window::rescale();
            animate::install(Clocks {
                alarms: RefCell::default(),
                now: Signal::new(0.0),
                ticking: Cell::new(false),
                turns: Signal::new(0),
                ahead: Default::default(),
                meddles: Default::default(),
                starts: Default::default(),
                tags: Default::default(),
                blink: Signal::new(true),
                read: Signal::new(false),
                focused: Signal::new(None),
                typing: Signal::new(false),
                ringed: Signal::new(0),
                scrolled: Signal::new((0, 0.0)),
                grabbed: Signal::new(Grabbed {
                    id: 0,
                    since: 0.0,
                    on: false,
                    axis: Axis::Y,
                    at: 0.0,
                }),
                held: RefCell::default(),
                fonts: Signal::new(0),
                images: Signal::new(0),
            });
            crate::image::forget();
            crate::image::rescale(SCALE);
            crate::task::forget();
            crate::slow::forget();
            let root = Scope::new().run(|| {
                provide(Mut(window));
                provide(Mut(Signal::named("palette", move || {
                    if window.it().dark {
                        Palette::dark()
                    } else {
                        Palette::light()
                    }
                })));
                provide(Mut(Signal::new(Radii::default())));
                provide(Mut(Signal::new(Type::default())));
                provide(Mut(Signal::new(Motions::default())));
                make(
                    Kind::V,
                    false,
                    Props::default().failed(Failed::new(|_, retry| crate::fail::APP.place(retry))),
                    Weak::new(),
                    Box::new(move || surround(true, move || app(window))),
                )
            });
            Stage {
                scope,
                window,
                layout: Layout::new(root.clone()),
                styled: paint::Looks::default(),
                root,
                shown: Rc::default(),
                next: None,
                waits: Wait::No,
                restless: 0,
                last_size: None,
                fits: (0.0, 0.0),
                scale: SCALE,
                now: 0.0,
                focus: None,
                left: None,
                followed: None,
                hovered: Vec::new(),
                press: None,
                fling: None,
                behind: false,
                changed: false,
                drew: false,
                since: None,
                asked: (false, false),
                can_take_apart: false,
                tells: false,
                apart: None,
                owed: None,
                marked: Vec::new(),
                strayed: false,
                at: None,
                taken: false,
                lets_out: false,
                mouse: (0.0, 0.0),
                traps: Vec::new(),
                keyed: false,
                keying: false,
                clicked: None,
                native_fields: false,
                blink_from: 0.0,
                rolled: None,
            }
        })
    }
    /// For hosts to say how many of the screen's own pixels go in a unit. The app never gets to know.
    pub fn set_real_pixels(&mut self, per_unit: f32) {
        self.scale = per_unit;
        crate::image::rescale(per_unit)
    }
    /// To be treated like an `unsafe` block, as [`Drawn::real_pixels_because`] is.
    pub(crate) fn real_pixels_because(&self, why: &'static str) -> f32 {
        debug_assert!(!why.is_empty(), "say why");
        self.scale
    }
    /// What was drawn last, whether or not that's out of date. Asking works nothing out.
    #[cfg(feature = "headless")]
    #[doc(hidden)]
    pub fn shown(&self) -> &paint::Frame {
        &self.shown
    }
    /// Everything foreign, where it is now.
    pub fn foreign(&self) -> Vec<Foreign> {
        let of = |h: paint::Hit| {
            h.el.style.foreign().map(|f| Foreign {
                name: f.get(),
                rect: h.rect(),
                clip: h.rect().intersect(h.clip()),
                r: h.el.radius(),
            })
        };
        self.ask(|| self.layout.laid().hits().iter().filter_map(of).collect())
    }
    pub fn root(&self) -> &Rc<El> {
        &self.root
    }
    pub fn focused(&self) -> Option<&Rc<El>> {
        self.focus.as_ref()
    }

    /// Whether anything on screen could differ from the last frame.
    pub fn is_dirty(&self) -> bool {
        self.ask(|| self.is_due())
    }
    /// Answers something a host asks between frames. If what it's about turns out to be broken, it's about what shows instead.
    pub(crate) fn ask<R>(&self, f: impl Fn() -> R) -> R {
        loop {
            match guard(&f) {
                Ok(answer) => return answer,
                Err(e) => self.settle(e),
            }
        }
    }
    /// What broke goes right away, and is built as what shows instead. Otherwise it would only break again.
    fn settle(&self, e: Fault) {
        let mut next = Some(e);
        while let Some(e) = next {
            e.settle(false, Some(self.root.scope));
            next = guard(|| self.build()).err()
        }
    }
    fn is_due(&self) -> bool {
        self.fling.as_ref().is_some_and(|f| !f.held)
            || self.has_more()
            || self.last_size.is_none_or(|s| s.2 != self.scale)
            || crate::task::woken()
            || clocks().now.is_followed()
            || self.owed.is_some()
            || self.next.is_some()
            || !self.styled.is(self.layout.look())
            || self.is_marked_for_nothing()
            || crate::slow::waits(&self.root)
    }
    /// For whoever runs the loop: call this once there's no input left to pass on and any frame that was drawn is on its way to the screen. It
    /// says what's next, and does some of the work of later frames in the meantime, for a few milliseconds.
    pub fn idle(&mut self, now: f64) -> Next {
        let is_due = |s: &Self| s.is_dirty() || s.next_wake().is_some_and(|at| at <= now);
        // Never between an input and the frame that shows it.
        if core::mem::take(&mut self.drew) || !is_due(self) {
            self.make_ready()
        }
        if is_due(self) {
            Next::Draw
        } else if self.has_more_ahead() {
            Next::Idle
        } else {
            self.next_wake().map_or(Next::Wait, Next::At)
        }
    }
    /// For hosts: whether a screen reader is on. It's told of rows up to a screen away, so those have to be in their lists.
    pub(crate) fn read_out(&mut self, on: bool) {
        clocks().read.set(on)
    }
    /// Whether there's something to make ready for later frames: see `make_ready`.
    pub(crate) fn has_more_ahead(&self) -> bool {
        !clocks().ahead.borrow().is_empty() || self.ask(|| self.has_margin_to_make())
    }
    /// Does some of the work of later frames, for a few milliseconds. No frame does that itself. All it changes is how long later frames take,
    /// and never what's in them, as a row that would change that isn't made ready.
    pub(crate) fn make_ready(&mut self) {
        // What happened since comes first. Where the next frame begins changes nothing about the rows.
        if self.is_stale() || crate::task::woken() {
            return;
        }
        crate::slow::after();
        let made = guard(|| {
            self.scope.run(crate::rows::make_ready);
            if clocks().ahead.borrow().is_empty() {
                self.make_margin()
            }
        });
        // The frame that needs it finds out by itself.
        if made.is_err() {
            clocks().ahead.borrow_mut().clear()
        }
    }
    /// Whether something came of the last frame that's for the next.
    pub(crate) fn has_more(&self) -> bool {
        self.behind || self.is_stale()
    }
    fn is_stale(&self) -> bool {
        self.waits != Wait::No || self.changed || self.layout.is_due() || effects_waiting() || input::is_asked()
    }
    /// When to draw next if nothing else happens: the caret's blink, or whatever is due.
    pub(crate) fn next_wake(&self) -> Option<f64> {
        let blink = clocks()
            .blink
            .has_subscribers()
            .then(|| self.blink_from + (libm::floor((self.now - self.blink_from) / BLINK) + 1.0) * BLINK);
        blink.into_iter().chain(self.due()).reduce(f64::min)
    }
    /// When something happens by itself next, as was left for later or as scrolling goes on in another way.
    fn due(&self) -> Option<f64> {
        let alarm = clocks()
            .alarms
            .borrow()
            .iter()
            .filter(|a| a.scope.is_live())
            // One that was asked for since the last time begins now.
            .filter_map(|a| a.at.or_else(|| (!a.scope.is_ahead()).then_some(self.now + a.ms)))
            .reduce(f64::min);
        let press = self.press.as_ref();
        let bar = press.and_then(|p| p.bar.as_ref().filter(|b| !p.scrolling && !b.held));
        alarm
            .into_iter()
            .chain(
                press
                    .filter(|p| p.waits() && self.has_been(p.since, HOLD))
                    .map(|p| p.since + HOLD),
            )
            .chain(
                bar.filter(|b| self.has_been(b.since, BAR_HOLD))
                    .map(|b| b.since + BAR_HOLD),
            )
            .chain(self.rolled.as_ref().map(|r| r.1 + ROLLED))
            .chain(self.fling.as_ref().filter(|f| !f.held).map(|f| f.next))
            .reduce(f64::min)
    }

    /// Whether a finger that landed at `since` can have rested for `ms`, going by when it did whatever is being dealt with.
    fn has_been(&self, since: f64, ms: f64) -> bool {
        self.at.is_none_or(|at| since + ms <= at)
    }
    fn at(&self) -> f64 {
        self.at.unwrap_or(self.now)
    }
    /// The only way time goes by, whoever asks. What's due on the way happens at the time it's due, one thing after the other, and all
    /// that comes of it is settled before the next. So whatever begins does so when what caused it happened, and what there is at any
    /// time is the same however many frames there were.
    fn pass(&mut self, to: f64) {
        let to = self.now.max(to);
        // What was asked for since the last time begins now.
        crate::animate::begin(to);
        // A computer that was asleep isn't made to do everything it missed.
        let from = to - LONG;
        loop {
            // When whatever led to it happened, and not when there's next a frame.
            self.catch_up();
            let due = self.due().map(|at| at.max(from)).filter(|at| *at <= to);
            let all = historians(clocks().now.id);
            let tick = (libm::floor(self.now) + 1.0).max(libm::ceil(from));
            match due {
                Some(at) if all.is_empty() || at <= tick => self.reach(at),
                _ if all.is_empty() => return self.reach(to),
                _ if tick <= to => self.tick(tick, &all),
                _ => return self.reach(self.now),
            }
        }
    }
    /// Something that follows what moves goes by when it got where. So it sees all of the way, a millisecond at a time, and frames only show
    /// what there is at one of those. Nothing else has to be worked out, unless that changes something.
    fn tick(&mut self, now: f64, all: &[Id]) {
        self.now = now;
        let clock = clocks();
        clock.ticking.set(true);
        let (changed, picked) = self.scope.run(|| notice(all, || clock.now.set(now)));
        clock.ticking.set(false);

        if changed {
            self.leave_as_it_looks();
            self.has_changed(picked)
        }
    }
    fn reach(&mut self, now: f64) {
        self.leave_as_it_looks();
        self.now = self.now.max(now);
        let (wrote, did) = (writes(), self.moving());
        self.scope.run(|| self.happen());
        let picked = tell_all();
        self.tend_all(did);
        if picked || writes() != wrote {
            self.has_changed(true)
        }
    }
    /// Something did, so whatever goes by when has to know. Layout doesn't, which is why it waits for the frame: however much happens
    /// before that, there's only one.
    fn has_changed(&mut self, moved: bool) {
        self.settle_rows();
        let picked = tell_all();
        for e in scroll::asked() {
            self.tend(&e)
        }
        self.hold_on();
        self.changed = true;
        if (picked || moved) && self.layout.is_moved() {
            self.since.get_or_insert(self.now);
        }
        crate::animate::begin(self.now)
    }
    /// Sets the clock, and does what's due by then.
    fn happen(&mut self) {
        let (now, clock) = (self.now, clocks());
        if clock.now.has_subscribers() {
            crate::reactive::is_news();
            clock.now.set(now)
        } else {
            // By itself this changes nothing.
            quietly(|| clock.now.set(now))
        }
        let lit = ((now - self.blink_from) / BLINK) as u64 % 2 == 0;
        if *clock.blink.peek() != lit {
            quietly(|| clock.blink.set(lit))
        }
        if let Some(f) = &mut self.fling
            && !f.go_on(now)
        {
            self.fling = None
        }
        let mut due: Vec<_> = clock
            .alarms
            .borrow_mut()
            .extract_if(.., |a| a.at.is_some_and(|at| at <= now) || !a.scope.is_live())
            .collect();
        due.sort_by(|a, b| a.at.unwrap_or(now).total_cmp(&b.at.unwrap_or(now)));
        for a in due {
            if a.scope.is_live() {
                crate::fail::is_news_from(a.scope);
                crate::fail::call(a.scope, || batch(|| a.scope.run(|| (a.run)(a.at.unwrap_or(now)))))
            }
        }
        crate::animate::begin(now);
        let at = self.at.map_or(now, |at| at.min(now));
        if let Some(p) = &mut self.press
            && !p.scrolling
            && let Some(b) = p.bar.as_mut().filter(|b| !b.held && b.since + BAR_HOLD <= at)
        {
            b.held = true;
            p.target = None;
            for e in &p.path {
                write(e.style.press(), false)
            }
            self.fling = Some(Fling::grab(b.el.clone()));
            scroll::grab_bar(&b.el, b.axis, true);
        }
        if self.press.as_ref().is_some_and(|p| p.waits() && p.since + HOLD <= at) {
            self.hold()
        }
        if let Some((el, _)) = self.rolled.take_if(|r| r.1 + ROLLED <= now)
            && self.fling.is_none()
            && el.scope.is_live()
        {
            self.fling = Fling::rest(el, now)
        }
        // Only now that everything has moved.
        if let Some(f) = &mut self.fling {
            f.look_ahead(now)
        }
    }
    /// Takes note of what has been asked for since the last time, without laying anything out.
    ///
    /// Phones only open a keyboard for something the user did. Focus asked for at any other time would claim a field that then can't be
    /// typed in, and stop the tap that could open it from counting. So that's when it's `acting`.
    fn take_note(&mut self, acting: bool) {
        tell_all();
        self.forget_removed();
        let typed = crate::inserted();
        if let Some(f) = &self.focus {
            // The text and where the caret is in it go together.
            batch(|| {
                typed.iter().for_each(|t| match t {
                    crate::Edit::Insert(t) => f.insert(t),
                    crate::Edit::Rewrite(t, at) => f.rewrite(t, *at),
                })
            })
        }
        if let Some(el) = input::take_request().filter(|e| !self.is_focused(e)) {
            if !acting && self.window.peek().touch {
                focused(&el, false)
            } else {
                self.set_focus(Some(el), true)
            }
        }
        tell_all();
    }
    /// Works out where everything is by now. There's one way through here, and it lays out once.
    fn lay_out(&mut self, once: Once) {
        Window::rescale();
        crate::task::run();
        self.hold_on();
        // What has focus may be scrolled to, so it has to be known whether it's there.
        tell_all();
        if let Some(f) = &self.focus {
            f.look_for()
        }
        self.take_note(false);
        self.hold_on();
        let (typed, keying) = core::mem::take(&mut self.asked);
        let was = core::mem::replace(&mut self.keying, keying);
        self.follow(typed);
        self.keying = was;
        tell_all();
        crate::slow::run(&self.root);
        self.layout.lay_out(once);
        // All of this is for the next frame.
        self.trap_focus(&self.layout.laid().clone().layers, false);
        self.watch_for_unrest();
        self.look_behind();
        self.turn();
        self.changed = false;
        crate::animate::begin(self.now);
        crate::animate::set_off(self.since.take().unwrap_or(self.now))
    }
    /// Builds all that's there by now, without laying it out. What lies over the rest is what it returns, lowest first.
    fn build(&self) -> Vec<Rc<El>> {
        fn go(e: &Rc<El>, layers: &mut Vec<Rc<El>>) {
            for c in e.shown().0.iter().filter(|c| !c.mask) {
                if c.layer { layers.push(c.clone()) } else { go(c, layers) }
            }
        }
        self.hold_on();
        let (mut layers, mut i) = (Vec::new(), 0);
        // Effects in there wait, or they could take away what's being gone through.
        batch(|| {
            untrack(|| {
                go(&self.root, &mut layers);
                while let Some(l) = layers.get(i).cloned() {
                    go(&l, &mut layers);
                    i += 1
                }
            });
            settle()
        });
        layers
    }
    /// Rows can also come up in between frames. All that's in them is built right away then, so that their effects run before anything else
    /// happens, such as that they go again.
    fn settle_rows(&self) {
        if has_unsettled() {
            self.build();
        }
    }
    /// Says so if effects change something after every single frame, as then there's no end to it.
    fn watch_for_unrest(&mut self) {
        let is = effects_waiting() || self.layout.is_due();
        self.restless = if is && self.moving().is_empty() {
            self.restless + 1
        } else {
            0
        };
        if self.restless == 100 {
            warn("effects are changing the UI after every layout (possible infinite loop)".into())
        }
    }
    /// Has the rows stay that something is going on in.
    fn hold_on(&self) {
        // Everything around these is held too, so of what's pressed or pointed at only the innermost needs saying.
        let clocks = clocks();
        let mut held = clocks.held.borrow_mut();
        held.clear();
        held.extend(
            self.focus
                .iter()
                .chain(
                    self.press
                        .iter()
                        .flat_map(|p| p.path.first().into_iter().chain(&p.target)),
                )
                .chain(self.hovered.first())
                .chain(self.fling.iter().flat_map(|f| f.all()))
                .cloned(),
        );
    }

    /// Whether something still shows as it was, as it's being measured again.
    #[cfg(target_family = "wasm")]
    pub(crate) fn keeps(&self) -> bool {
        crate::slow::keeps(&self.root)
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn keeps(&self) -> bool {
        crate::slow::keeps_briefly(&self.root)
    }
    /// Whether a finger is scrolling something, or it's still gliding.
    #[cfg(any(target_family = "wasm", feature = "headless"))]
    pub fn is_scrolling(&self) -> bool {
        self.fling.is_some()
    }
    /// Lets go of whatever is held down, for when the host missed it ending.
    pub fn release(&mut self, now: f64) {
        if let Some(p) = &self.press {
            let id = p.id;
            self.event(Event::Cancel { id }, now)
        }
    }
    /// Forgets what's on screen, so the next frame draws all of it.
    pub fn redraw(&mut self) {
        self.last_size = None
    }
    /// Focus goes to something that isn't ours. It comes back in at the first thing, or at the last.
    #[cfg(target_family = "wasm")]
    pub(crate) fn step_out(&mut self) {
        self.set_focus(None, false);
        self.left = None
    }
    /// The text field under a point, unless something lies over it.
    #[cfg(target_family = "wasm")]
    pub(crate) fn field_at(&self, x: f32, y: f32) -> Option<u32> {
        self.ask(|| self.path_at(x, y).iter().find(|e| e.edit.is_some()).map(|e| e.id))
    }
    /// Whether what's pressed at a point is around one of these fields, as a label is, say. The app may well give that the focus then.
    #[cfg(target_family = "wasm")]
    pub(crate) fn is_by_field(&self, x: f32, y: f32, fields: &[Rect]) -> bool {
        self.ask(|| {
            let Some(on) = self.path_at(x, y).into_iter().find(is_target) else {
                return false;
            };
            let all = self.locate(&on);
            let middles = fields.iter().map(|r| (r.x + r.w / 2.0, r.y + r.h / 2.0));
            let mut there = middles.filter(|m| all.contains(m.0, m.1));
            there.any(|(x, y)| self.path_at(x, y).iter().any(|e| Rc::ptr_eq(e, &on)))
        })
    }
    /// What a press at a point would land on, innermost first.
    #[cfg(feature = "headless")]
    pub(crate) fn hit(&self, x: f32, y: f32) -> Vec<u32> {
        self.path_at(x, y).iter().map(|e| e.id).collect()
    }

    fn frame(&mut self, now: f64, once: Once) -> Option<Drawn> {
        let now = self.now.max(now);
        crate::slow::begin(now);
        self.pass(now);
        self.lay_out(once);
        if self.waits != Wait::No {
            return None;
        }
        collect_garbage();
        self.compare()
    }
    /// Something broke in the middle of this. What it was part of is thrown away, and the rest is looked at again.
    fn give_up(&mut self, e: Fault) {
        clocks().ticking.set(false);
        self.changed = true;
        self.redraw();
        self.settle(e)
    }
    fn screen(&self) -> Rect {
        let w = self.window.peek();
        Rect::new(0.0, 0.0, w.w, w.h)
    }
    fn drawn(&self, frame: Rc<paint::Frame>, damage: Vec<Rect>, moved: Option<paint::Moved>) -> Drawn {
        Drawn {
            frame,
            damage,
            moved,
            window: (*self.window.peek()).clone(),
            see_through: false,
            apart: None,
            placed: None,
            scale: self.scale,
        }
    }
    /// What differs between what's on screen and the latest there is, which is on screen from then on. Apart from what lays that out, so that
    /// what it needs isn't on the stack during that.
    #[inline(never)]
    fn compare(&mut self) -> Option<Drawn> {
        let (looks, screen) = (self.layout.look().clone(), self.screen());
        let size = (screen.w, screen.h, self.scale);
        if Some(size) == self.last_size
            && self.next.is_none()
            && self.styled.is(&looks)
            && !self.is_marked_for_nothing()
        {
            return None;
        }
        // Mostly everything is where it was, and only looks different.
        let (mut moved, mut damage) = (None, Vec::new());
        let anew = Some(size) != self.last_size;
        if let Some(mut new) = self.next.take() {
            new.restyle(&looks, screen);
            // What's apart is compared by itself.
            if !anew && self.apart.is_none() && !self.tells {
                (moved, damage) = self.shown.go_on(&new, screen)
            }
            self.shown = new
        } else {
            (moved, damage) = self.shown.restyle(&looks, screen)
        }
        crate::image::seen(self.shown.items());
        (self.last_size, self.styled) = (Some(size), looks);
        if self.tells {
            let mut d = self.drawn(self.shown.clone(), Vec::new(), None);
            d.placed = match self.find_apart() {
                Some(l) => Some(self.place(l)),
                None => {
                    self.put_together();
                    None
                }
            };
            return Some(d);
        }
        if let Some(l) = self.find_apart() {
            return Some(self.take_apart(l, anew));
        }
        if self.put_together() || anew {
            (moved, damage) = (None, alloc::vec![screen])
        }
        let shows = self.window.peek().show_changes;
        if (!shows || damage.is_empty()) && !self.is_marked_for_nothing() {
            return (!damage.is_empty()).then(|| self.drawn(self.shown.clone(), damage, moved));
        }
        let new = (moved, damage);
        let (frame, damage) = self.shown.with_changes(&new, shows, &self.marked, screen);
        self.marked = if shows {
            new.0.iter().map(|m| m.area).chain(new.1).collect()
        } else {
            Vec::new()
        };
        Some(self.drawn(Rc::new(frame), damage, None))
    }
    /// Whether the last frame shows what it changed though nobody wants to know any more.
    fn is_marked_for_nothing(&self) -> bool {
        !self.marked.is_empty() && !self.window.peek().show_changes
    }

    #[cfg(all(feature = "headless", debug_assertions))]
    #[doc(hidden)]
    pub fn is_up_to_date(&self) -> Result<(), alloc::string::String> {
        if self.has_more() {
            return Ok(());
        }
        CHECKING.set(true);
        let laid = guard(|| {
            self.scope
                .run(|| paint::walk(&self.root, paint::Draft::of_all(&self.shown.laid)))
        });
        CHECKING.set(false);
        let laid = laid.map_err(|e| alloc::format!("going through it again breaks: {}", e.why()))?;
        let (again, shown) = (laid.first(), &self.shown);
        let (_, damage) = shown.clone().go_on(&again, self.screen());
        if !damage.is_empty() {
            return Err(alloc::format!(
                "nothing changed, yet this would be drawn again: {damage:?}, as going through it all again gives {}",
                shown.differs(&again).unwrap_or("nothing else".into())
            ));
        }
        if let Some(what) = shown.differs(&again) {
            return Err(alloc::format!(
                "nothing changed, yet going through it all again gives {what}"
            ));
        }
        if laid
            .layers
            .iter()
            .map(|l| l.id)
            .ne(shown.laid.layers.iter().map(|l| l.id))
        {
            return Err("nothing changed, yet the layers differ".into());
        }
        Ok(())
    }

    /// The latest there is, shown or not.
    fn latest(&self) -> &Rc<paint::Frame> {
        self.next.as_ref().unwrap_or(&self.shown)
    }
    /// What scrolls there, but for what's covered.
    fn scrollers(&self) -> Vec<Rc<El>> {
        let frame = self.layout.laid();
        // What the last frame shows can be gone by now.
        let there = |e: &&Rc<El>| e.scope.is_live() && !e.is_covered();
        frame.hits().scrollers().filter(there).cloned().collect()
    }
    fn fling_of(&self, el: &Rc<El>) -> Option<&Fling> {
        self.fling.as_ref().filter(|f| Rc::ptr_eq(&f.el, el))
    }
    /// Whether any scroller has something to do now that everything has its place. That's never done to a frame that's laid out, or it
    /// would have to be laid out again: it's where the next one begins.
    fn look_behind(&mut self) {
        if !self.changed
            && self.fling.is_none()
            && self.rolled.is_none()
            && Rc::ptr_eq(&self.latest().laid, self.layout.laid())
        {
            return;
        }
        self.behind = self.scrollers().iter().any(|e| {
            scroll::is_behind(e)
                || e.style.snapped().is_some() && scroll::is_unrested(e, self.fling_of(e))
                || e.style.on_near_end().is_some() && scroll::is_near_end(e)
        })
    }
    fn catch_up(&mut self) {
        if !core::mem::take(&mut self.behind) {
            return;
        }
        self.leave_as_it_looks();
        for e in self.scrollers() {
            // One can go as what it's in catches up.
            if e.scope.is_live() {
                scroll::catch_up(&e);
                self.tend(&e)
            }
        }
    }
    /// What scrolls right now.
    fn moving(&self) -> Vec<Rc<El>> {
        let all = self
            .fling
            .iter()
            .flat_map(|f| f.all())
            .chain(self.rolled.iter().map(|r| &r.0));
        all.filter(|e| e.scroll.is_some()).cloned().collect()
    }
    /// Whatever moves can have come by something, and so can what `did` until now.
    fn tend_all(&mut self, did: Vec<Rc<El>>) {
        let new = self
            .moving()
            .into_iter()
            .filter(|e| !did.iter().any(|d| Rc::ptr_eq(d, e)));
        let all: Vec<_> = did.iter().cloned().chain(new).filter(El::is_here).collect();
        all.iter().for_each(|e| self.tend(e))
    }
    fn tend(&mut self, e: &Rc<El>) {
        if e.style.snapped().is_some()
            && let Some(f) = scroll::rest(e, self.fling_of(e))
        {
            self.fling = Some(f)
        }
        if let Some(f) = e.style.on_near_end()
            && scroll::near_end(e)
        {
            self.scope.run(|| f.call())
        }
    }

    /// Sets transitions going for what has just changed. What was there stays until the next frame then, as this one shows where things are
    /// going rather than where they set off from.
    fn turn(&mut self) {
        let laid = self.layout.laid().clone();
        let waited = core::mem::take(&mut self.waits);
        // While it scrolls, what comes is mostly still out of view, and a frame that isn't there would show.
        if crate::slow::is_new() && waited == Wait::No && self.moving().is_empty() {
            self.waits = Wait::ToMeasure
        } else {
            crate::slow::tell()
        }
        if Rc::ptr_eq(&self.latest().laid, &laid) {
            return;
        }
        if untrack(|| crate::morph::compare(self.latest(), &laid, self.since)) {
            quietly(|| clocks().turns.set(*clocks().turns.peek() + 1));
            // Something that sets off in every frame would never be seen otherwise.
            if waited != Wait::ToSetOff {
                self.waits = Wait::ToSetOff
            }
        }
        self.next = Some(Rc::new(laid.first()))
    }
    /// Something is about to change, and what goes with that is a picture from then on: the one it was until now, not that of the last frame.
    fn leave_as_it_looks(&mut self) {
        if self.changed {
            return;
        }
        self.layout.look_again();
        let look = self.layout.look();
        if !self.latest().laid.marks.is_empty() && (self.next.is_some() || !self.styled.is(look)) {
            let screen = Rect::new(0.0, 0.0, self.fits.0, self.fits.1);
            self.next
                .get_or_insert_with(|| self.shown.clone())
                .restyle(look, screen);
        }
    }

    /// What lies over the rest of what's on screen, lowest first. What has closed since the last frame isn't there: nothing in it is left to
    /// look at.
    pub(crate) fn layers(&self) -> Vec<Rc<El>> {
        let laid = self.layout.laid();
        laid.layers.iter().filter(|l| l.is_here()).cloned().collect()
    }
    /// The layer that has to be dealt with before anything under it.
    pub(crate) fn trap(&self) -> Option<&Rc<El>> {
        self.traps.iter().map(|t| &t.0).rfind(|l| l.is_here())
    }
    /// Moves focus into layers that opened, and back out of those that closed.
    fn trap_focus(&mut self, layers: &[Rc<El>], acting: bool) {
        let now: Vec<_> = untrack(|| {
            layers
                .iter()
                .filter(|l| l.style.on_dismiss().is_some() && !val(l.style.inert(), false))
                .cloned()
                .collect()
        });
        if now.len() == self.traps.len() && now.iter().zip(&self.traps).all(|(a, b)| Rc::ptr_eq(a, &b.0)) {
            return;
        }
        let keyed = self.keyed;
        let shut: Vec<_> = self
            .traps
            .extract_if(.., |t| !now.iter().any(|l| Rc::ptr_eq(l, &t.0)))
            .collect();
        // Whatever had it before the first of them.
        if let Some((_, before)) = shut.into_iter().next()
            && self
                .focus
                .as_ref()
                .is_none_or(|f| f.top().is_some_and(|t| !now.iter().any(|l| Rc::ptr_eq(l, &t))))
        {
            self.set_focus(before.filter(|b| b.scope.is_live()), keyed)
        }
        for l in now {
            if self.traps.iter().any(|t| Rc::ptr_eq(&t.0, &l)) {
                continue;
            }
            self.traps.push((l.clone(), self.focus.clone()));
            if self
                .focus
                .as_ref()
                .and_then(El::top)
                .is_some_and(|t| Rc::ptr_eq(&t, &l))
            {
                continue;
            }
            // On phones a field would open the keyboard.
            let field = acting || !self.window.peek().touch;
            let first = untrack(|| {
                inside(&l)
                    .into_iter()
                    .find(|e| is_focusable(e) && self.is_stop(e) && (field || e.edit.is_none()))
            });
            self.set_focus(first, keyed)
        }
    }
    /// Whether Tab stops at something it could. Where arrow keys go around, only at the one that's on, or else at the first.
    pub(crate) fn is_stop(&self, el: &Rc<El>) -> bool {
        let Some(group) = arrows(el) else { return true };
        let all = roving(&group);
        let at = all
            .iter()
            .find(|e| self.is_focused(e))
            .or_else(|| all.iter().find(|e| val(e.style.checked(), false)))
            .or(all.first());
        at.is_some_and(|a| Rc::ptr_eq(a, el))
    }

    /// The selected text, for the clipboard.
    pub fn selected(&self) -> Option<Str> {
        let f = self.focus.as_ref()?;
        self.ask(|| f.scope.is_live().then(|| f.selected()).flatten())
    }
    /// Where the caret is, while a text field has focus.
    pub fn caret(&self) -> Option<Rect> {
        let f = self.focus.as_ref().filter(|f| f.edit.is_some())?;
        self.ask(|| {
            // It may have been in what broke.
            f.scope.is_live().then(|| {
                let r = self.locate(f);
                f.caret_rect().at(r.x, r.y)
            })
        })
    }

    /// Whether something took the key that was last offered.
    pub fn took(&self) -> bool {
        self.taken
    }

    /// Whether what has focus takes text.
    pub fn typing(&self) -> bool {
        self.focus.as_ref().is_some_and(|f| f.edit.is_some())
    }

    fn is_focused(&self, el: &Rc<El>) -> bool {
        self.focus.as_ref().is_some_and(|f| Rc::ptr_eq(f, el))
    }

    /// Keeps the caret in sight when it has moved, whoever moved it.
    fn follow(&mut self, always: bool) {
        let size = {
            let w = self.window.peek();
            (w.w, w.h)
        };
        // A keyboard may have opened over what has focus.
        let covered = core::mem::replace(&mut self.fits, size) != size;
        let field = self.focus.clone().filter(|f| f.edit.is_some());
        let to = field.as_ref().and_then(|f| Some((f.id, f.edit.as_ref()?.at.peek().1)));
        let was = core::mem::replace(&mut self.followed, to);
        if let Some(f) = field.filter(|_| was != to || always) {
            self.show(&f, was.is_none_or(|w| w.0 != f.id))
        } else if covered && let Some(f) = self.focus.clone() {
            self.show(&f, false)
        }
    }
    /// Scrolls to where something shows, or a field's caret. The keyboard takes focus there smoothly when it `moves` it.
    fn show(&mut self, el: &Rc<El>, moves: bool) {
        // It's going there already, wherever that turns out to be.
        if self.fling.as_ref().is_some_and(|f| f.shows(el)) {
            return;
        }
        if moves && self.keying && !Live::reduced_motion() && !self.fling.as_ref().is_some_and(|f| f.held) {
            if let Some(f) = Fling::show(el, self.now, self.fling.as_mut()) {
                self.fling = Some(f)
            }
        } else {
            scroll::reveal(el);
        }
    }

    /// Elements that left the interface lose focus, hover and press.
    fn forget_removed(&mut self) {
        let alive = |e: &Rc<El>| e.is_here();
        if let Some(old) = self.focus.take_if(|f| !alive(f)) {
            input::focused().set(None);
            clocks().typing.sync(false);
            clocks().ringed.sync(0);
            // Said only here, or it would take the focus again if it came back.
            for e in lit(&old) {
                write(e.style.focus_ring(), false)
            }
            focused(&old, false);
            say(old.style.writing(), || None)
        }
        for e in self.hovered.extract_if(.., |e| !alive(e)) {
            write(e.style.hover(), false);
            pointed(&e, |_| None)
        }
        if let Some(f) = &self.focus {
            say(f.style.writing(), || f.word_written())
        }
        // A word that went from under a mouse that hasn't moved. What's there now is only news once it does.
        for e in self.hovered.iter() {
            if let Some(was) = e.style.pointed().filter(|s| s.is_live()).and_then(|s| *s.peek()) {
                let (x, y) = self.mouse;
                pointed(e, |e| self.word_at(e, x, y).filter(|w| *w == was))
            }
        }
        // What's around it still has the finger, and may be what took it away.
        if let Some(p) = &mut self.press
            && !p.path.iter().all(alive)
        {
            for e in p.path.extract_if(.., |e| !alive(e)) {
                write(e.style.press(), false)
            }
            p.target = p.target.take().filter(alive);
            p.drag = p.drag.take().filter(|d| alive(&d.el));
            p.pull = p.pull.take().filter(|d| alive(&d.el));
            p.bar = p.bar.take().filter(|b| alive(&b.el));
            if p.path.is_empty() {
                self.press = None
            }
        }
        if self.fling.as_ref().is_some_and(|f| !f.all().all(alive)) {
            self.fling = None
        }
    }

    pub fn set_focus(&mut self, el: Option<Rc<El>>, ring: bool) {
        if el.as_ref().map(|e| e.id) == self.focus.as_ref().map(|e| e.id) {
            return;
        }
        let old_id = self.focus.as_ref().map(|e| e.id);
        let old = core::mem::replace(&mut self.focus, el.clone());
        batch(|| {
            input::focused().set(el.as_ref().map(|e| e.id));
            clocks().typing.sync(self.typing());
            clocks().ringed.sync(el.as_ref().filter(|_| ring).map_or(0, |e| e.id));
            if let Some(old) = old {
                old.settle();
                if let Some(f) = old.style.on_blur() {
                    f.call()
                }
                for e in lit(&old) {
                    write(e.style.focus_ring(), false)
                }
                focused(&old, false);
                say(old.style.writing(), || None)
            }
            if let Some(el) = &el {
                focused(el, true);
                for e in lit(el) {
                    write(e.style.focus_ring(), ring)
                }
                if ring
                    && !el.multiline()
                    && let Some(edit) = &el.edit
                {
                    edit.select(el.text_value().len(), el.text_value().len())
                }
            }
        });
        self.blink_from = self.now;
        match &el {
            Some(el) => {
                if el.edit.is_none() {
                    self.show(el, true)
                }
            }
            None => self.left = old_id,
        }
    }

    /// The element under a point, then its ancestors.
    fn path_at(&self, x: f32, y: f32) -> Vec<Rc<El>> {
        let frame = self.layout.laid();
        // Some may have gone since.
        around(frame.hits().at(x, y))
    }
    fn rect_of(&self, el: &Rc<El>) -> Option<Rect> {
        self.layout
            .laid()
            .hits()
            .iter()
            .find(|h| Rc::ptr_eq(&h.el, el))
            .map(|h| h.rect())
    }

    /// `now` is on the same clock as `draw`.
    pub fn event(&mut self, e: Event, now: f64) {
        self.event_from(e, now, now)
    }
    /// The same for what already happened `at` some time before `now`, for a host that can tell. While a frame takes long, whatever a finger does
    /// waits for that, and then comes all at once. How fast it went, or how long it rested, can only be told by when it did.
    pub fn event_from(&mut self, e: Event, at: f64, now: f64) {
        // A busy app hears of many at once, and each would have it build the rows that are there.
        if let Event::Scrolled { dx, dy } = e {
            return self.scrolled_apart([dx, dy], now);
        }
        self.catch_up_apart(now);
        self.hear(e, at, now)
    }
    fn hear(&mut self, e: Event, at: f64, now: f64) {
        self.at = Some(at.min(now));
        crate::reactive::is_news();
        self.drew = false;
        crate::slow::between(self.now.max(now));
        // It's for what's there by now. When some of that turns out to be broken, it's still for the rest.
        while let Err(e) = guard(|| {
            self.pass(now);
            self.settle_rows();
            self.forget_removed();
            self.leave_as_it_looks()
        }) {
            self.give_up(e)
        }
        if let Err(e) = guard(|| self.take(e)) {
            self.give_up(e)
        }
        self.at = None
    }
    fn take(&mut self, e: Event) {
        let scope = self.root.scope;
        let typed = matches!(
            e,
            Event::Key { .. } | Event::Offer { .. } | Event::Text(_) | Event::Edit { .. }
        );
        self.keying = matches!(e, Event::Key { .. } | Event::Offer { .. });
        let did = self.moving();
        let pressed = !matches!(e, Event::Move { .. } | Event::Wheel { .. });
        batch(|| scope.run(|| self.handle(e)));
        // What that opened may take the focus, and the next key is for whatever has it. So that's built right away, though not laid out.
        let opened = tell_all() || pressed && self.window.peek().touch && self.layout.is_moved();
        let layers = opened.then(|| self.build());
        self.take_note(true);
        if let Some(l) = layers {
            self.trap_focus(&l, true)
        }
        self.tend_all(did);
        self.has_changed(true);
        self.asked = (self.asked.0 || typed, self.asked.1 || self.keying);
        self.keying = false
    }

    fn handle(&mut self, e: Event) {
        let when = self.at();
        if let Event::Down { x, y, touch, .. } | Event::Move { x, y, touch, .. } = e {
            if self.window.peek().touch != touch {
                self.window.update(|w| w.touch = touch)
            }
            // Nobody moves the pointer while scrolling. Browsers do send moves to where it already is.
            if !touch && core::mem::replace(&mut self.mouse, (x, y)) != (x, y) {
                self.lift_pad()
            }
        }
        match e {
            Event::Down { id, x, y, touch, shift } => {
                if self.press.is_some() {
                    return;
                }
                (self.keyed, self.strayed) = (false, false);
                let path = self.path_at(x, y);
                if let Some(top) = self.trap().cloned() {
                    // What came after it lies over it.
                    let layers = self.layers();
                    let level = |e: &Rc<El>| layers.iter().position(|l| Rc::ptr_eq(l, e)).map_or(0, |i| i + 1);
                    let on = path.last().map_or(0, level);
                    if on < level(&top) || path.first().is_some_and(|e| Rc::ptr_eq(e, &top)) && top.style.at().is_none()
                    {
                        if let Some(f) = top.style.on_dismiss() {
                            f.call()
                        }
                        return;
                    }
                }
                let bar = path.iter().find_map(|e| {
                    let r = self.rect_of(e)?;
                    Some((e.clone(), scroll::on_bar(e, x - r.x, y - r.y, touch)?))
                });
                if let Some((el, axis)) = &bar
                    && !touch
                {
                    scroll::grab_bar(el, *axis, true);
                    self.fling = Some(Fling::grab(el.clone()));
                    let bar = Some(Bar {
                        el: el.clone(),
                        axis: *axis,
                        since: self.at(),
                        held: true,
                    });
                    self.press = Some(Press {
                        id,
                        touch,
                        x,
                        y,
                        last: (x, y),
                        target: None,
                        path,
                        selecting: false,
                        scrolling: false,
                        bar,
                        drag: None,
                        pull: None,
                        since: self.at(),
                        held: false,
                    });
                    return;
                }
                let bar = bar.map(|(el, axis)| Bar {
                    el,
                    axis,
                    since: self.at(),
                    held: false,
                });
                // A finger landing on a moving list stops it, and means nothing else.
                let ours = self.fling.as_ref().is_some_and(|f| path.iter().any(|e| f.is_on(e)));
                if touch && ours {
                    if let Some(f) = &mut self.fling {
                        f.catch()
                    }
                    self.press = Some(Press {
                        id,
                        touch,
                        x,
                        y,
                        last: (x, y),
                        target: None,
                        path,
                        selecting: false,
                        scrolling: false,
                        bar,
                        drag: None,
                        pull: None,
                        since: self.at(),
                        held: false,
                    });
                    return;
                }
                self.fling = None;
                self.hover(if touch { Vec::new() } else { path.clone() });
                let target = path.iter().find(|e| is_target(e)).cloned();
                for e in &path {
                    write(e.style.press(), true)
                }
                let mut selecting = false;
                if !touch {
                    self.focus_target(&path);
                    if let Some(t) = target.as_ref().filter(|_| !self.native_fields)
                        && let Some(edit) = &t.edit
                    {
                        let at = self.caret_at(t, x, y);
                        let twice = self.clicked.is_some_and(|c| self.again(c, t, x, y));
                        if twice {
                            let w = {
                                let r = self.locate(t);
                                t.word_at(x - r.x, y - r.y)
                            };
                            edit.select(w.start, w.end)
                        } else {
                            edit.select(if shift { edit.at.peek().0 } else { at }, at)
                        }
                        selecting = !twice;
                    }
                }
                // Selecting text is dragging too.
                let drag = path
                    .iter()
                    .take_while(|e| e.edit.is_none())
                    .find_map(|e| Some((e, e.style.on_drag()?)))
                    .filter(|d| !val(d.0.style.disabled(), false));
                let mut drag = drag.map(|(e, on)| Dragging {
                    el: e.clone(),
                    on,
                    axis: e.style.axis().map(Val::get),
                    moved: false,
                    lost: false,
                    from: (x, y),
                    down: (x, y),
                    at: None,
                    trail: crate::slide::Trail::default(),
                });
                if let Some(d) = drag.as_mut().filter(|_| !touch) {
                    d.note(self.at(), x, y);
                    self.dragged(d, false)
                }
                self.press = Some(Press {
                    id,
                    touch,
                    x,
                    y,
                    last: (x, y),
                    target,
                    path,
                    selecting,
                    scrolling: false,
                    bar,
                    drag,
                    pull: None,
                    since: self.at(),
                    held: false,
                });
            }
            Event::Move { id, x, y, touch } => {
                if !touch {
                    let path = self.path_at(x, y);
                    self.hover(path);
                    self.point(x, y)
                }
                let now = self.at();
                if let Some(mut d) = self
                    .press
                    .as_mut()
                    .filter(|p| p.id == id && !p.scrolling)
                    .and_then(|p| p.drag.take())
                {
                    let p = self.press.as_mut().expect("the drag was just taken out of it");
                    let (dx, dy) = ((x - p.x).abs(), (y - p.y).abs());
                    if !d.moved && dx.max(dy) > if touch { STRAY } else { 0.75 } {
                        // A finger going the other way means something else.
                        if touch && d.axis.is_some_and(|a| (a == Axis::X) != (dx > dy)) {
                            return self.handle(Event::Move { id, x, y, touch });
                        }
                        (d.moved, d.from, p.target) = (true, (x, y), None);
                    }
                    d.note(now, x, y);
                    if d.moved || !touch {
                        self.dragged(&d, false)
                    }
                    let p = self.press.as_mut().expect("the drag was just taken out of it");
                    (p.last, p.drag) = ((x, y), Some(d));
                    return;
                }
                let Some(p) = self.press.as_mut().filter(|p| p.id == id) else {
                    return;
                };
                let by = (x - p.last.0, y - p.last.1);
                self.strayed |= p.touch && (x - p.x).abs().max((y - p.y).abs()) > STRAY;
                if let Some(b) = p.bar.as_ref().filter(|b| b.held) {
                    if let Some(f) = &mut self.fling {
                        f.drag_bar(b.axis, if b.axis == Axis::X { by.0 } else { by.1 }, touch, now)
                    }
                    p.last = (x, y);
                    return;
                }
                if p.held {
                    // With a menu that opened under it, it can go straight on to what it wants there.
                    if (x - p.x).abs().max((y - p.y).abs()) > STRAY {
                        let path = self.path_at(x, y);
                        if path.last().is_some_and(|e| e.layer) {
                            self.hover(path)
                        }
                    }
                    if let Some(p) = &mut self.press {
                        p.last = (x, y)
                    }
                    return;
                }
                let across = (x - p.x).abs();
                let main = if across > (y - p.y).abs() { Axis::X } else { Axis::Y };
                // The other way if nothing goes this one, so long as the finger does.
                let el = |pulls: bool| {
                    [main, main.other()]
                        .into_iter()
                        .filter(|a| *a == main || !pulls && across.min((y - p.y).abs()) > STRAY)
                        .find_map(|a| p.path.iter().find(|e| scroll::max(e, a) > 0.0))
                };
                let pull = || {
                    p.path.iter().find_map(|e| {
                        Some(Pulling {
                            on: e.style.on_pull().filter(|_| val(e.style.axis(), Axis::Y) == main)?,
                            el: e.clone(),
                            axis: main,
                            trail: crate::slide::Trail::default(),
                        })
                    })
                };
                if p.touch
                    && !p.scrolling
                    && across.max((y - p.y).abs()) > STRAY
                    && let pull = pull()
                    && let el = el(pull.is_some()).cloned()
                    && (el.is_some() || pull.is_some())
                {
                    // The finger is scrolling, so it's no longer pressing anything.
                    if self.fling.is_none() {
                        self.fling = el.map(|el| Fling::grab_at(el, &p.path[0], [(p.x - x) as f64, (p.y - y) as f64]))
                    }
                    p.pull = pull;
                    p.scrolling = true;
                    p.target = None;
                    for e in &p.path {
                        write(e.style.press(), false)
                    }
                }
                if p.scrolling {
                    p.last = (x, y);
                    let axis = p.pull.as_ref().map(|p| p.axis);
                    let by = match axis {
                        Some(Axis::X) => (self.pulled(by.0, false), by.1),
                        Some(Axis::Y) => (by.0, self.pulled(by.1, false)),
                        None => by,
                    };
                    if let Some(f) = &mut self.fling {
                        f.drag([-by.0 as f64, -by.1 as f64], now)
                    }
                    return;
                }
                p.last = (x, y);
                if p.selecting
                    && let Some(t) = p.target.clone()
                    && let Some(edit) = &t.edit
                {
                    let at = self.caret_at(&t, x, y);
                    edit.select(edit.at.peek().0, at)
                }
            }
            Event::Up { id, x, y, touch } => {
                if self.press.as_ref().is_some_and(|p| p.id == id) {
                    self.pulled(0.0, true);
                }
                let Some(p) = self.press.take_if(|p| p.id == id) else {
                    return;
                };
                for e in &p.path {
                    write(e.style.press(), false)
                }
                if let Some(mut d) = p.drag.filter(|_| !p.scrolling) {
                    d.note(self.at(), x, y);
                    self.dragged(&d, true);
                    if d.moved {
                        return;
                    }
                }
                if let Some(b) = p.bar.filter(|b| b.held) {
                    scroll::grab_bar(&b.el, b.axis, false);
                    // A finger can throw the bar. A mouse puts it down.
                    if touch && let Some(f) = &mut self.fling {
                        f.release(when, self.now)
                    } else {
                        self.fling = None
                    }
                    return;
                }
                if let Some(f) = &mut self.fling {
                    f.release(when, self.now);
                    return;
                }
                if p.pull.is_some() {
                    return;
                }
                let path = self.path_at(x, y);
                if p.held && (p.x - x).abs().max((p.y - y).abs()) > STRAY {
                    let on = path
                        .iter()
                        .find(|e| is_target(e))
                        .filter(|_| path.last().is_some_and(|e| e.layer))
                        .filter(|e| !val(e.style.disabled(), false))
                        .cloned();
                    self.hover(Vec::new());
                    if let Some(f) = on.and_then(|e| e.style.on_click()) {
                        f.call()
                    }
                    return;
                }
                if touch && self.strayed && path.iter().find(|e| is_target(e)).is_some_and(|t| t.edit.is_some()) {
                    return;
                }
                if touch {
                    self.focus_target(&path);
                    if let Some(t) = path.iter().find(|e| is_target(e))
                        && let Some(edit) = &t.edit
                    {
                        let at = self.caret_at(t, x, y);
                        edit.select(at, at)
                    }
                }
                let Some(target) = p.target.filter(|t| path.iter().any(|e| Rc::ptr_eq(e, t))) else {
                    return;
                };
                if val(target.style.disabled(), false) {
                    return;
                }
                let twice = self.clicked.take().is_some_and(|c| self.again(c, &target, x, y));
                if let Some(f) = target.style.on_click() {
                    f.call()
                }
                if !twice {
                    self.clicked = Some((self.at(), target.id, x, y))
                } else if let Some(f) = path.iter().find_map(|e| e.style.on_double_click()) {
                    f.call()
                }
            }
            Event::Cancel { id } => {
                if {
                    if self.press.as_ref().is_some_and(|p| p.id == id) {
                        self.pulled(0.0, true);
                    }
                    true
                } && let Some(p) = self.press.take_if(|p| p.id == id)
                {
                    for e in &p.path {
                        write(e.style.press(), false)
                    }
                    if let Some(mut d) = p.drag.filter(|d| d.moved || !p.touch) {
                        d.note(self.at(), p.last.0, p.last.1);
                        d.lost = true;
                        self.dragged(&d, true)
                    }
                    if let Some(b) = p.bar.filter(|b| b.held) {
                        scroll::grab_bar(&b.el, b.axis, false)
                    }
                    if let Some(f) = &mut self.fling {
                        f.release(when, self.now)
                    }
                }
            }
            Event::Leave => self.hover(Vec::new()),
            Event::Wheel { x, y, dx, dy } => {
                let path = self.path_at(x, y);
                if let Some(e) = path.first() {
                    self.fling = None;
                    self.rolled = scroll::scroll_by(e, [dx as f64, dy as f64])
                        .filter(|e| e.style.snap().is_some())
                        .map(|e| (e, self.now))
                }
            }
            Event::Pad { x, y, dx, dy } => {
                if self.press.is_none() {
                    let by = [dx as f64, dy as f64];
                    if !self.fling.as_ref().is_some_and(|f| f.held) {
                        let path = self.path_at(x, y);
                        self.fling = path
                            .first()
                            .and_then(|e| Some(Fling::grab_at(scroll::under(e, by)?, e, by)))
                    }
                    if let Some(f) = &mut self.fling {
                        f.drag(by, when)
                    }
                }
            }
            Event::PadUp => self.lift_pad(),
            Event::Scrolled { dx, dy } => self.go_apart([dx, dy]),
            Event::Bar { axis, on } => self.hold_apart(on.then_some(axis)),
            Event::Menu { x, y } => {
                let path = self.path_at(x, y);
                if let Some(top) = self.trap().cloned()
                    && !path.last().is_some_and(|e| Rc::ptr_eq(e, &top))
                {
                    // Any other menu makes way for this one.
                    if top.style.at().is_none() {
                        return;
                    }
                    if let Some(f) = top.style.on_dismiss() {
                        f.call()
                    }
                }
                if let Some(e) = path.iter().find(|e| e.style.on_menu().is_some()) {
                    self.menu(e, (x, y), false)
                }
            }
            Event::Key { key, shift, word } => self.key(&key, shift, word),
            Event::Offer { key, shift, word } => self.taken = self.offer(&key, shift, word),
            Event::Text(t) => {
                if let Some(f) = &self.focus {
                    f.insert(&t);
                    self.blink_from = self.now
                }
            }
            Event::Compose { text, at } => {
                if let Some(f) = &self.focus {
                    f.compose(&text, at);
                    self.blink_from = self.now
                }
            }
            Event::Edit { value, anchor, focus } => {
                if let Some(f) = self.focus.clone()
                    && let (Some(v), Some(edit)) = (f.style.value(), &f.edit)
                {
                    if *v.peek() != value {
                        v.set(value)
                    }
                    edit.select(anchor, focus);
                    self.blink_from = self.now;
                }
            }
            Event::Focus(id) => {
                if let Some(el) = self.by_id(id) {
                    self.set_focus(Some(el), true)
                }
            }
            Event::Activate(id) => {
                if let Some(f) = self
                    .by_id(id)
                    .filter(|e| !val(e.style.disabled(), false))
                    .and_then(|e| e.style.on_click())
                {
                    f.call()
                }
            }
            Event::Blur => self.set_focus(None, false),
        }
    }

    /// Has whatever wants to know of it take its part of a finger's movement, and returns the rest.
    fn pulled(&mut self, by: f32, done: bool) -> f32 {
        let now = self.at();
        let Some(p) = self.press.as_mut().and_then(|p| p.pull.as_mut()) else {
            return by;
        };
        p.trail.note([by as f64; 2], now);
        let speed = (p.trail.speed(p.axis, 1.0, now) * 1000.0) as f32;
        let room = self
            .fling
            .as_ref()
            .filter(|f| scroll::is_in(&f.el, &p.el))
            .map_or(0.0, |f| untrack(|| scroll::room(&f.el, p.axis, by < 0.0))) as f32;
        let pull = Pull {
            by: Num(by),
            speed: Num(speed),
            room: Num(room),
            done,
            taken: Rc::default(),
        };
        p.on.call_with(pull.clone());
        let taken = pull.taken.get();
        if done
            && taken != 0.0
            && let Some(f) = &mut self.fling
        {
            f.halt()
        }
        by - taken
    }
    /// A finger has stayed where it is for long enough to mean more than a tap.
    fn hold(&mut self) {
        let Some(p) = &mut self.press else { return };
        p.held = true;
        let on = p
            .path
            .iter()
            .find(|e| e.style.on_hold().is_some() || e.style.on_menu().is_some())
            .cloned();
        let Some(el) = on else { return };
        (p.target, p.drag) = (None, None);
        let at = (p.x, p.y);
        if let Some(f) = el.style.on_hold() {
            return f.call();
        }
        for e in &p.path {
            write(e.style.press(), false)
        }
        self.menu(&el, at, true)
    }
    fn menu(&self, el: &Rc<El>, (x, y): (f32, f32), touch: bool) {
        let r = self.locate(el);
        let n = Num;
        if let Some(f) = el.style.on_menu() {
            f.call_with(Spot {
                x: n(x - r.x),
                y: n(y - r.y),
                w: n(r.w),
                h: n(r.h),
                touch,
            })
        }
    }
    /// Whether anything at a point has a menu of its own, instead of the one a host might show.
    pub fn has_menu(&self, x: f32, y: f32) -> bool {
        self.ask(|| self.path_at(x, y).iter().any(|e| e.style.on_menu().is_some()))
    }

    fn dragged(&self, d: &Dragging, done: bool) {
        let r = self.locate(&d.el);
        let Some(at) = d.at else { return };
        let n = Num;
        let speed = |a: Axis| n((d.trail.speed(a, 1.0, self.at()) * 1000.0) as f32);
        d.on.call_with(Drag {
            x: n(at.0 - r.x),
            y: n(at.1 - r.y),
            w: n(r.w),
            h: n(r.h),
            dx: n(at.0 - d.from.0),
            dy: n(at.1 - d.from.1),
            vx: speed(Axis::X),
            vy: speed(Axis::Y),
            moved: d.moved,
            done,
            lost: d.lost,
            down: (n(d.down.0 - r.x), n(d.down.1 - r.y)),
        })
    }

    /// Whether a click is the second of two.
    fn again(&self, first: (f64, u32, f32, f32), on: &El, x: f32, y: f32) -> bool {
        first.1 == on.id && self.at() - first.0 < TWICE && (first.2 - x).abs().max((first.3 - y).abs()) < STRAY
    }

    fn lift_pad(&mut self) {
        let at = self.at();
        if self.press.is_none()
            && let Some(f) = self.fling.as_mut().filter(|f| f.held)
        {
            f.release(at, self.now)
        }
    }

    /// What saving does, wherever the focus is.
    pub(crate) fn saver(&self) -> Option<On> {
        self.layout
            .laid()
            .hits()
            .iter()
            .rev()
            .find_map(|h| h.el.style.on_save())
    }

    /// Whether something that listens takes a key.
    fn offer(&self, key: &str, shift: bool, word: bool) -> bool {
        let k = Key::new(key, shift, word);
        around(self.focus.clone())
            .iter()
            .filter_map(|e| e.style.on_key())
            .any(|on| {
                on.call_with(k.clone());
                k.taken()
            })
    }

    fn key(&mut self, key: &str, shift: bool, word: bool) {
        (self.blink_from, self.keyed) = (self.now, true);
        if key == "s" && word {
            if let Some(save) = self.saver() {
                save.call()
            }
            return;
        }
        if self.offer(key, shift, word) {
            return;
        }
        if key == "ContextMenu" || key == "F10" && shift {
            if let Some(f) = &self.focus
                && let Some(e) = around(Some(f.clone())).iter().find(|e| e.style.on_menu().is_some())
            {
                let r = self.locate(f);
                self.menu(e, (r.x + r.w / 2.0, r.bottom()), false)
            }
            return;
        }
        if key == "Tab" && !self.focus.as_ref().is_some_and(|f| f.edit_key(key, shift, word)) {
            let mut searched = Vec::new();
            match self.next_stop(shift, &mut searched) {
                Some(next) => self.set_focus(Some(next), true),
                None if self.lets_out => {
                    self.set_focus(None, false);
                    self.left = None
                }
                None => {}
            }
            for list in searched {
                list.want(0..0);
                list.tried.set(0)
            }
            return;
        }
        if key == "Tab" {
            return;
        }
        if key == "Escape"
            && let Some(shut) = self.trap().and_then(|t| t.style.on_dismiss())
            && !self.focus.as_ref().is_some_and(|f| f.style.on_escape().is_some())
        {
            return shut.call();
        }
        if let Some(f) = self.focus.clone().filter(|f| f.edit.is_none())
            && let Some(group) = arrows(&f)
            && let all = roving(&group)
            && !all.is_empty()
        {
            let (at, n) = (all.iter().position(|e| Rc::ptr_eq(e, &f)).unwrap_or(0), all.len());
            let to = match key {
                "ArrowDown" | "ArrowRight" => (at + 1) % n,
                "ArrowUp" | "ArrowLeft" => (at + n - 1) % n,
                "Home" => 0,
                "End" => n - 1,
                _ => n,
            };
            if let Some(to) = all.get(to) {
                self.set_focus(Some(to.clone()), true);
                // Of these one is always on, and it's the one with focus.
                if matches!(to.style.role().map(Val::get), Some(Role::Radio | Role::Tab))
                    && let Some(f) = to.style.on_click()
                {
                    f.call()
                }
                return;
            }
        }
        let Some(f) = self.focus.clone() else {
            let page = self.window.peek().h as f64 * 0.9;
            let by = match key {
                "ArrowDown" => [0.0, 10.0],
                "ArrowUp" => [0.0, -10.0],
                "ArrowRight" => [10.0, 0.0],
                "ArrowLeft" => [-10.0, 0.0],
                "PageDown" | " " => [0.0, page],
                "PageUp" => [0.0, -page],
                _ => return,
            };
            let first = self
                .layout
                .laid()
                .hits()
                .iter()
                .find(|h| h.el.scroll.is_some())
                .map(|h| h.el.clone());
            if let Some(e) = first {
                self.rolled = scroll::scroll_by(&e, by)
                    .filter(|e| e.style.snap().is_some())
                    .map(|e| (e, self.now))
            }
            return;
        };
        if f.edit_key(key, shift, word) {
            return;
        }
        let on = &f.style;
        let own = match key {
            "Enter" => on.on_enter(),
            "Escape" => on.on_escape(),
            _ => None,
        };
        if let Some(own) = own {
            return own.call();
        }
        match key {
            "Escape" => self.set_focus(None, false),
            "Enter" | " " if f.edit.is_none() => {
                if let Some(c) = on.on_click() {
                    c.call()
                }
            }
            _ => {}
        }
    }

    /// Focuses the nearest focusable thing on the path, or nothing.
    fn focus_target(&mut self, path: &[Rc<El>]) {
        // Something that says it can't have focus leaves it where it is, like a key beside a text field.
        if path
            .iter()
            .take_while(|e| !is_focusable(e))
            .any(|e| e.style.on_click().is_some() && !val(e.style.focusable(), true))
        {
            return;
        }
        let el = path.iter().find(|e| is_focusable(e)).cloned();
        self.set_focus(el, false)
    }
    fn caret_at(&self, el: &Rc<El>, x: f32, y: f32) -> usize {
        let r = self.locate(el);
        el.offset_at(x - r.x, y - r.y)
    }

    fn hover(&mut self, path: Vec<Rc<El>>) {
        let now: BTreeSet<u32> = path.iter().map(|e| e.id).collect();
        for e in self.hovered.iter().filter(|e| !now.contains(&e.id)) {
            write(e.style.hover(), false);
            pointed(e, |_| None)
        }
        for e in &path {
            write(e.style.hover(), true)
        }
        self.hovered = path;
    }
    /// Tells the field under a mouse which of its words that's on.
    fn point(&self, x: f32, y: f32) {
        for e in self.hovered.iter().filter(|e| e.edit.is_some()) {
            pointed(e, |e| self.word_at(e, x, y))
        }
    }
    fn word_at(&self, e: &Rc<El>, x: f32, y: f32) -> Option<Word> {
        let r = self.locate(e);
        e.word_under(x - r.x, y - r.y)
    }
    pub fn cursor(&self) -> Cursor {
        let of = |e: &Rc<El>| match e.style.cursor() {
            Some(c) => Some(c.get()),
            None if e.edit.is_some() => Some(Cursor::Text),
            None => e.style.on_click().map(|_| Cursor::Pointer),
        };
        let there = self.hovered.iter().filter(|e| e.scope.is_live());
        self.ask(|| there.clone().find_map(of)).unwrap_or(Cursor::Default)
    }

    /// Every element there is, parents first. Rows of a long list that are far away aren't there.
    pub fn elements(&self) -> Vec<Rc<El>> {
        fn go(e: &Rc<El>, out: &mut Vec<Rc<El>>) {
            out.push(e.clone());
            e.shown().0.iter().for_each(|c| go(c, out))
        }
        self.ask(|| {
            let mut out = Vec::new();
            go(&self.root, &mut out);
            out
        })
    }
    pub fn by_id(&self, id: u32) -> Option<Rc<El>> {
        self.elements().into_iter().find(|e| e.id == id)
    }
    /// Everything there is in the order Tab goes in, and the first of those that comes after what has focus.
    fn stops(&self, back: bool) -> (Vec<Stop>, usize) {
        fn go(e: &Rc<El>, out: &mut Vec<Stop>) {
            out.push(Stop::El(e.clone()));
            let kids = e.shown();
            let mut skips = kids.skips().iter().peekable();
            for (i, k) in kids.0.iter().enumerate() {
                while let Some(s) = skips.next_if(|s| s.before <= i) {
                    out.push(Stop::Rows(s.list.clone(), s.rows.clone()))
                }
                go(k, out)
            }
            out.extend(skips.map(|s| Stop::Rows(s.list.clone(), s.rows.clone())))
        }
        let from = self.focus.as_ref().map(|f| f.id).or(self.left);
        let mut all = Vec::new();
        go(self.trap().unwrap_or(&self.root), &mut all);
        if back {
            all.reverse()
        }
        let after = from
            .and_then(|id| all.iter().position(|s| matches!(s, Stop::El(e) if e.id == id)))
            .map_or(0, |i| i + 1);
        (all, after)
    }
    /// Whether Tab would leave the app from here, on and back. With rows on the way that aren't built that's for the key to find out.
    #[cfg(target_family = "wasm")]
    pub(crate) fn leaves(&self) -> [bool; 2] {
        if !self.lets_out || self.trap().is_some() {
            return [false; 2];
        }
        let stops = |s: &Stop| match s {
            Stop::El(e) => is_focusable(e) && self.can_tab(e),
            Stop::Rows(_, r) => !r.is_empty(),
        };
        self.ask(|| {
            let (all, after) = self.stops(false);
            // Without anything that has the focus, all of it is ahead either way.
            let before = after.checked_sub(1).unwrap_or(all.len());
            [!all[after..].iter().any(stops), !all[..before].iter().rev().any(stops)]
        })
    }
    /// What Tab goes to from here. Rows on the way there that aren't built are, a few at a time, until one has something to focus.
    fn next_stop(&self, back: bool, searched: &mut Vec<Rc<Rows>>) -> Option<Rc<El>> {
        loop {
            let (all, after) = self.stops(back);
            let found = all[after..]
                .iter()
                .chain(if self.lets_out && self.trap().is_none() {
                    &[]
                } else {
                    &all[..after]
                })
                .find(|s| match s {
                    Stop::El(e) => is_focusable(e) && self.can_tab(e),
                    Stop::Rows(l, _) => l.tried.get() < SEARCH,
                })?;
            let (list, rows) = match found {
                Stop::El(e) => return Some(e.clone()),
                Stop::Rows(l, r) => (l, r),
            };
            // Mostly the first one has something, so it starts with that.
            let some = rows.len().min(list.tried.get().clamp(1, 16));
            let new = if back {
                rows.end - some..rows.end
            } else {
                rows.start..rows.start + some
            };
            let old = list.wanted();
            // Carries on where the last few ended, and lets go of those if it's somewhere else.
            list.want(if old.end == new.start && !old.is_empty() {
                old.start..new.end
            } else if new.end == old.start && !old.is_empty() {
                new.start..old.end
            } else {
                new
            });
            list.tried.set(list.tried.get() + some);
            if !searched.iter().any(|l| Rc::ptr_eq(l, list)) {
                searched.push(list.clone())
            }
        }
    }

    /// Tab leaves where arrow keys go around, rather than going through it.
    fn can_tab(&self, e: &Rc<El>) -> bool {
        arrows(e).is_none_or(|g| {
            self.is_stop(e) && !self.focus.as_ref().and_then(arrows).is_some_and(|f| Rc::ptr_eq(&f, &g))
        })
    }
    /// Whether anything around the focus listens to keys.
    #[cfg(target_family = "wasm")]
    pub(crate) fn wants_keys(&self) -> bool {
        around(self.focus.clone()).iter().any(|e| e.style.on_key().is_some())
    }

    /// Absolute position of an element, on screen or not.
    pub fn locate(&self, el: &Rc<El>) -> Rect {
        let ((mut left, mut top), mut at) = ((0.0, 0.0), el.clone());
        while let Some(p) = at.parent.upgrade() {
            let (dx, dy) = at.moved();
            (left, top) = (left + dx, top + dy);
            if at.layer {
                let (x, y) = at.beside(self.locate(&p));
                (left, top) = (left + x, top + y);
                break;
            }
            let (x, y) = at.offset();
            (left, top) = (
                left + x - scroll::offset(&p, Axis::X),
                top + y - scroll::offset(&p, Axis::Y),
            );
            at = p;
        }
        Rect::new(left as f32, top as f32, el.w(), el.h())
    }
    pub fn describe(&self) -> String {
        format!("{} live nodes, {} computations", live_nodes(), computed())
    }
}

/// For what a pointer does, which isn't state a row would be kept for.
/// The signal is the app's, and may be gone, or still be there when the element isn't.
fn write(s: Option<Signal<bool>>, v: bool) {
    if let Some(s) = s.filter(|s| s.is_live()) {
        s.sync(v)
    }
}
/// Finding the word takes a while, so only where someone wants to know.
fn pointed(e: &Rc<El>, word: impl Fn(&Rc<El>) -> Option<Word>) {
    say(e.style.pointed(), || word(e))
}
fn say(s: Option<Signal<Option<Word>>>, word: impl Fn() -> Option<Word>) {
    if let Some(s) = s.filter(|s| s.is_live()) {
        s.sync(word())
    }
}
/// Apps ask for focus by the same signal, so that is.
fn focused(e: &El, v: bool) {
    if let Some(s) = e.style.focus().filter(|s| s.is_live()) {
        s.set(v)
    }
}
/// How far a finger can wander and still have stayed where it is.
pub(crate) const STRAY: f32 = 2.0;
/// How long after a tap another still makes it a double one, in ms.
pub(crate) const TWICE: f64 = 400.0;
/// How many real pixels go in a unit, until a host says.
const SCALE: f32 = 4.0;
/// How long a finger stays put before that means something, and how long after a wheel last turned it's done.
const HOLD: f64 = 450.0;
const ROLLED: f64 = 140.0;
/// How long a finger rests on a scroll bar to take hold of it.
pub(crate) const BAR_HOLD: f64 = 120.0;
/// How long a caret is there, and then isn't.
const BLINK: f64 = 530.0;
/// The most time that is gone through as if someone had been watching.
const LONG: f64 = 1000.0;
impl Press {
    /// Whether staying put could still mean something.
    fn waits(&self) -> bool {
        self.touch
            && !self.held
            && !self.scrolling
            && self.bar.is_none()
            && self.drag.as_ref().is_none_or(|d| !d.moved)
            && (self.last.0 - self.x).abs().max((self.last.1 - self.y).abs()) <= STRAY
            && self
                .path
                .iter()
                .any(|e| e.style.on_hold().is_some() || e.style.on_menu().is_some())
    }
}
/// What shows that the keyboard is on something: that, and whatever around it can't have focus itself.
fn lit(e: &Rc<El>) -> impl Iterator<Item = Rc<El>> {
    let id = e.id;
    around(Some(e.clone()))
        .into_iter()
        .filter(move |e| e.id == id || !e.scope.is_live() || !is_focusable(e))
}
fn is_target(e: &Rc<El>) -> bool {
    e.style.on_click().is_some() || e.style.on_double_click().is_some() || e.edit.is_some()
}
pub(crate) fn is_focusable(e: &Rc<El>) -> bool {
    val(e.style.focusable(), e.edit.is_some() || e.style.on_click().is_some()) && !val(e.style.disabled(), false)
}
/// An element and what it's in, up to the layer it's on.
fn around(from: Option<Rc<El>>) -> Vec<Rc<El>> {
    core::iter::successors(from, El::around).collect()
}
/// The nearest thing around an element that arrow keys go around in.
fn arrows(el: &Rc<El>) -> Option<Rc<El>> {
    core::iter::successors(el.around(), El::around).find(|e| val(e.style.arrows(), false))
}
fn roving(group: &Rc<El>) -> Vec<Rc<El>> {
    inside(group)
        .into_iter()
        .filter(|e| is_focusable(e) && arrows(e).is_some_and(|g| Rc::ptr_eq(&g, group)))
        .collect()
}
/// Everything in something, but for layers.
fn inside(el: &Rc<El>) -> Vec<Rc<El>> {
    fn go(e: &Rc<El>, out: &mut Vec<Rc<El>>) {
        for c in e.shown().0.iter().filter(|c| !c.layer && !c.mask) {
            out.push(c.clone());
            go(c, out)
        }
    }
    let mut out = Vec::new();
    go(el, &mut out);
    out
}
