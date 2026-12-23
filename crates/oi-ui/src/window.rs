//! What the platform tells the app. The root component gets it as a prop; nothing else is implicit.
use crate::{Signal, Str};
use core::cell::Cell;

#[derive(Clone, PartialEq, Debug)]
pub struct Window {
    /// Size in logical pixels. Inside components, `space` is the same thing in units.
    pub w: f32, pub h: f32,
    /// Device pixels per logical pixel.
    pub scale: f32,
    pub ui_scale: f32, pub text_scale: f32,
    /// Notches and system bars: left, top, right, bottom, in logical pixels.
    pub safe: [f32; 4],
    pub dark: bool, pub reduced_motion: bool, pub touch: bool,
    /// The app's location. On the web this is the URL hash, and writing it navigates.
    pub route: Str,
}
impl Default for Window {
    fn default() -> Self {
        Window { w: 800.0, h: 600.0, scale: 1.0, ui_scale: 1.0, text_scale: 1.0, safe: [0.0; 4], dark: false, reduced_motion: false, touch: false, route: "".into() }
    }
}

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
    fn signal() -> Signal<Window> { Window::signal() }
    fields!(w: f32, h: f32, scale: f32, ui_scale: f32, text_scale: f32, reduced_motion: bool);
}

impl Window {
    pub(crate) fn install(s: Signal<Window>) { WINDOW.with(|w| w.set(Some(s))) }
    pub(crate) fn signal() -> Signal<Window> { WINDOW.with(|w| w.get()).expect("oi-ui: no stage running") }
    /// Logical pixels in one default unit: a quarter rem.
    pub fn unit() -> f32 { 4.0 * Live::ui_scale() }
}
