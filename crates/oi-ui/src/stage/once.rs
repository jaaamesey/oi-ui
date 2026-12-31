//! Layout, which happens once for each frame.
//!
//! Whatever happens before a frame only changes state, however much that is. Then everything is laid out, and that's what's drawn. What comes
//! of it after that, as when something turns out to be focused or a list to be near its end, is for the next frame.
//!
//! Nothing outside of here can do it another time: these signals are private, `lay_out` takes a `Once`, and only `draw` right below makes one.
use super::{Drawn, Stage};
use crate::{
    element::El,
    fail::guard,
    paint,
    reactive::{Signal, batch, settle},
};
use alloc::rc::Rc;

/// The right to lay out once. It can't be copied, and nothing outside of here can make one.
pub(super) struct Once(());
impl Stage {
    /// Solves whatever changed and returns what to draw, or `None` if the picture is the same.
    ///
    /// If something in it breaks, there's nothing laid out yet that could be drawn. That's gone by then, so it starts over with what shows
    /// instead. Each time there's one less that can break.
    pub fn draw(&mut self, now: f64) -> Option<Drawn> {
        self.catch_up_apart(now);
        self.drew = true;
        loop {
            match guard(|| self.frame(now, Once(()))) {
                Ok(drawn) => return drawn,
                Err(e) => self.give_up(e),
            }
        }
    }
}

pub(super) struct Layout {
    frame: Signal<Rc<paint::Laid>>,
    /// What was laid out last. What's drawn goes by this, as going by `frame` could have that laid out again.
    current: Signal<Rc<paint::Laid>>,
    looks: paint::LooksOf,
    laid: Rc<paint::Laid>,
    look: paint::Looks,
}
impl Layout {
    pub fn new(root: Rc<El>) -> Self {
        let laid = paint::Laid::none();
        let current = Signal::new(laid.clone());
        Layout {
            frame: paint::frame_node(root),
            current,
            looks: paint::LooksOf::new(current),
            laid,
            look: paint::Looks::default(),
        }
    }
    /// Whether any of it is out of date.
    pub fn is_due(&self) -> bool {
        self.frame.is_stale() || self.looks.is_stale()
    }
    /// Whether that goes for where anything is.
    pub fn is_moved(&self) -> bool {
        self.frame.is_stale()
    }
    pub fn lay_out(&mut self, _: Once) {
        // Effects in what's new run after that, so they can't take anything away before it's been drawn.
        batch(|| {
            self.laid = (*self.frame.peek()).clone();
            self.current.sync(self.laid.clone());
            self.look = self.looks.peek();
            settle()
        })
    }
    /// Has what's laid out look as it does by now, if everything is where it was.
    pub fn look_again(&mut self) {
        if !self.frame.is_stale() {
            self.look = self.looks.peek()
        }
    }
    pub fn laid(&self) -> &Rc<paint::Laid> {
        &self.laid
    }
    pub fn look(&self) -> &paint::Looks {
        &self.look
    }
}
