//! What the platform tells the app. The root component gets it as a prop; nothing else is implicit.
use crate::{Signal, Str};
use core::cell::Cell;

#[derive(Clone, PartialEq, Debug)]
pub struct Window {
    /// Size in logical pixels. Inside components, `space` is the same thing in units.
    pub w: f32,
    pub h: f32,
    /// Device pixels per logical pixel.
    pub scale: f32,
    pub ui_scale: f32,
    pub text_scale: f32,
    /// Notches and system bars: left, top, right, bottom, in logical pixels.
    pub safe: [f32; 4],
    pub dark: bool,
    pub reduced_motion: bool,
    /// Whether it was a finger that last pointed at something, rather than a mouse or trackpad.
    pub touch: bool,
    /// How many screens of a long list are built past what shows, on either side of it. A screen reader can
    /// read on into those, and they take memory.
    pub ahead: f32,
    /// The app's location. On the web this is the URL hash, and writing it navigates.
    pub route: Str,
    /// Where the app is, for making links to it: this, `#` and a route. Empty in a window.
    pub address: Str,
}
impl Default for Window {
    fn default() -> Self {
        Window {
            w: 800.0,
            h: 600.0,
            scale: 1.0,
            ui_scale: 1.0,
            text_scale: 1.0,
            safe: [0.0; 4],
            dark: false,
            reduced_motion: false,
            touch: false,
            ahead: 1.0,
            route: "".into(),
            address: "".into(),
        }
    }
}

local!(static SCALES: Cell<[f32; 3]> = Cell::new([1.0; 3]));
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
    fields!(w: f32, h: f32, reduced_motion: bool, touch: bool, ahead: f32);
    /// Scales apply to everything, so rather than have everything subscribe, a change solves the layout again.
    pub fn scale() -> f32 {
        SCALES.with(Cell::get)[0]
    }
    pub fn text_scale() -> f32 {
        SCALES.with(Cell::get)[2]
    }
}

impl Window {
    pub(crate) fn install(s: Signal<Window>) {
        WINDOW.with(|w| w.set(Some(s)))
    }
    pub(crate) fn signal() -> Signal<Window> {
        WINDOW.with(|w| w.get()).expect("oi-ui: no stage running")
    }
    /// Logical pixels in one default unit: a quarter rem.
    pub fn unit() -> f32 {
        4.0 * SCALES.with(Cell::get)[1]
    }
    /// `safe` in units, for padding.
    pub fn insets(&self) -> [f32; 4] {
        self.safe.map(|v| v / Self::unit())
    }
    /// Takes up any new scales.
    pub(crate) fn rescale() {
        let w = Self::signal().peek();
        let new = [w.scale, w.ui_scale, w.text_scale];
        if SCALES.with(|s| s.replace(new)) != new {
            crate::reactive::invalidate_layout()
        }
    }
}
