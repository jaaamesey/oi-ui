//! What an app needs from a machine without an operating system. That app owns the screen, the
//! buttons and `main`, so it runs a `Stage` itself and draws what that gives; this is only what the library asks of it.
//!
//! There has to be one thread, and nothing that interrupts it may call into the library.
use crate::{Str, text::Full};
use alloc::vec::Vec;
use core::cell::Cell;

/// What the machine can do. All of it can be left out.
#[derive(Clone, Copy)]
pub struct Host {
    pub load: fn(&str) -> Option<Str>,
    pub save: fn(&str, &str),
    pub forget: fn(&str),
    /** Where warnings go. */
    pub warn: fn(&str),
    /// Milliseconds since some moment. Without one, what may take several frames is done in one.
    pub clock: fn() -> f64,
    /// Whether there's memory to spare for what only makes later frames quicker. Frames have to be left with enough, as there's no way back
    /// once it has run out.
    pub has_room: fn() -> bool,
    /// Runs something that may go deep, for machines whose stack is short: they can go on with another.
    pub deep: fn(&mut dyn FnMut()),
    /// Runs something, and says why if it panicked. It's for the panic handler to log that, and to get back to the last of these that's
    /// still going, without cleaning up on the way. Left out, a panic ends the app.
    pub caught: fn(&mut dyn FnMut()) -> Result<(), Str>,
}
impl Default for Host {
    fn default() -> Self {
        Host {
            load: |_| None,
            save: |_, _| (),
            forget: |_| (),
            warn: |_| (),
            clock: || 0.0,
            has_room: || true,
            deep: |f| f(),
            caught: |f| {
                f();
                Ok(())
            },
        }
    }
}

local!(static HOST: Cell<Host> = Cell::new(Host::default()));
/// Says what this machine can do, before anything else.
pub fn install(h: Host) {
    HOST.with(|c| c.set(h))
}
fn host() -> Host {
    HOST.with(Cell::get)
}

pub(crate) fn load(key: &str) -> Option<Str> {
    (host().load)(key)
}
pub(crate) fn save(key: &str, value: &str) {
    (host().save)(key, value)
}
pub(crate) fn forget(key: &str) {
    (host().forget)(key)
}
pub(crate) fn warn(message: &str) {
    (host().warn)(message)
}
pub(crate) fn has_room() -> bool {
    (host().has_room)()
}
pub(crate) fn clock() -> f64 {
    (host().clock)()
}

pub(crate) fn deep<R>(f: impl FnOnce() -> R) -> R {
    let (mut f, mut out) = (Some(f), None);
    (host().deep)(&mut || out = f.take().map(|f| f()));
    out.expect("deep has to run what it's given")
}

pub(crate) fn caught(f: &mut dyn FnMut()) -> Result<(), (Str, bool)> {
    (host().caught)(f).map_err(|why| (why, true))
}

/// There's no full shaper, which `font::shaper` says.
pub(crate) fn shaper_font(_: u16, _: &[u8]) {}
pub(crate) fn shape(_: &str, _: &[[u16; 2]], _: &str) -> (bool, Vec<Full>) {
    (false, Vec::new())
}
