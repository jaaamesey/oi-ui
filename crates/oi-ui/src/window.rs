//! What the platform tells the app. The root component gets it as a prop; nothing else is implicit.
use crate::{Signal, Str};
use core::cell::Cell;

/// What a platform's own numbers have to be divided by to be units, which are a quarter of a rem. Every system and browser says
/// where the mouse is and how large a window is in 16ths of one. That's their business: it ends where their numbers come in.
#[cfg(any(target_family = "wasm", target_os = "linux"))]
pub(crate) const FOREIGN: f32 = 4.0;

/// All an app knows of the screen. Not how many real pixels go in a unit: whatever is measured in those is right on one screen and
/// wrong on the next, so only what draws gets to know, with each frame: see
/// [`Drawn::real_pixels_because`](crate::stage::Drawn::real_pixels_because).
#[derive(Clone, PartialEq, Debug)]
pub struct Window {
    /// Its size, in units. Inside components, `space` is that of what they're in.
    pub w: f32,
    pub h: f32,
    pub text_scale: f32,
    /// Notches and system bars: left, top, right, bottom, in units.
    pub safe: [f32; 4],
    pub dark: bool,
    pub reduced_motion: bool,
    /// Whether it was a finger that last pointed at something, rather than a mouse or trackpad.
    pub touch: bool,
    /// How many screens of a long list are built past what shows, on either side of it. A screen reader can
    /// read on into those, and they take memory.
    pub ahead: f32,
    /// Whether the largest list goes on scrolling while the app is busy, where the platform can do that. There's nothing to see where it
    /// isn't drawn yet, rather than that everything waits for it. It takes the memory of a few more screens. It's on unless turned off.
    pub async_scroll: bool,
    /// Whether every frame shows what it drew again, in pink, and what it only moved, in blue. That stays until the next one. While it's on
    /// nothing is really moved, and `async_scroll` is off.
    pub show_changes: bool,
    /// The app's location. On the web this is the URL hash, and writing it navigates.
    pub route: Str,
    /// Where the app is, for making links to it: this, `#` and a route. Empty in a window.
    pub address: Str,
}
impl Default for Window {
    fn default() -> Self {
        Window {
            w: 200.0,
            h: 150.0,
            text_scale: 1.0,
            safe: [0.0; 4],
            dark: false,
            reduced_motion: false,
            touch: false,
            ahead: 1.0,
            async_scroll: true,
            show_changes: false,
            route: "".into(),
            address: "".into(),
        }
    }
}

local!(static TEXT: Cell<f32> = Cell::new(1.0));
local!(static WINDOW: Cell<Option<Signal<Window>>> = Cell::new(None));

macro_rules! fields {
    ($($name:ident: $t:ty),*) => { $(
        /// Tracks this field alone, so a resize doesn't wake readers of anything else.
        pub(crate) fn $name() -> $t { Self::signal().at(stringify!($name), |w| &w.$name, |w| &mut w.$name).get() }
    )* };
}
/// Tracked reads of single fields.
pub(crate) struct Live;
impl Live {
    fn signal() -> Signal<Window> {
        Window::signal()
    }
    fields!(w: f32, h: f32, reduced_motion: bool, touch: bool, ahead: f32, async_scroll: bool);
    /// It applies to all text, so rather than have everything subscribe, a change solves the layout again.
    pub fn text_scale() -> f32 {
        TEXT.with(Cell::get)
    }
}

impl Window {
    pub(crate) fn install(s: Signal<Window>) {
        WINDOW.with(|w| w.set(Some(s)))
    }
    pub(crate) fn signal() -> Signal<Window> {
        WINDOW.with(|w| w.get()).expect("oi-ui: no stage running")
    }
    /// Takes up a new scale of text.
    pub(crate) fn rescale() {
        let w = Self::signal().peek();
        if TEXT.with(|t| t.replace(w.text_scale)) != w.text_scale {
            crate::reactive::invalidate_layout()
        }
    }
}
