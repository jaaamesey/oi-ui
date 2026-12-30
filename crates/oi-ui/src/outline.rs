//! Stands in for `web.rs` when only the outline of this crate is wanted: every type and name an app can
//! touch, without wgpu and the browser behind them. The REPL's compiler reads that, a twentieth of the
//! size, and runs what it makes against the real thing. So names and types must match `web.rs`.
#![expect(unused, reason = "it only has the names, so nothing uses what is behind them")]
use crate::{Font, Signal, Str, text::Full, window::Window};
use alloc::{boxed::Box, vec::Vec};

pub struct Bitmap {
    js: u32,
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unreachable!()
    }
}

pub fn run(fonts: &[Font], app: impl Fn(Signal<Window>) + 'static) {
    open(fonts, Box::new(app))
}
pub fn open(fonts: &[Font], app: Box<dyn Fn(Signal<Window>)>) {
    unreachable!()
}
pub fn load(key: &str) -> Option<Str> {
    unreachable!()
}
pub fn save(key: &str, value: &str) {
    unreachable!()
}
pub fn forget(key: &str) {
    unreachable!()
}
pub(crate) fn changed() {
    unreachable!()
}
pub(crate) fn warn(message: &str) {
    unreachable!()
}
pub(crate) fn trap(why: Str, is_known: bool) -> ! {
    unreachable!()
}
pub(crate) fn caught(f: &mut dyn FnMut()) -> Result<(), (Str, bool)> {
    unreachable!()
}
pub(crate) fn schedule() {
    unreachable!()
}
pub(crate) fn now() -> f64 {
    unreachable!()
}
pub(crate) fn shaper_font(ix: u16, data: &[u8]) {
    unreachable!()
}
pub(crate) fn shape(text: &str, fonts: &[[u16; 2]], makes: &str) -> (bool, Vec<Full>) {
    unreachable!()
}
