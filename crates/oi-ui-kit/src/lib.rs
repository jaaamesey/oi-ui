//! Components for oi-ui, written with the same `ui!` and the same props any app or other library has. Copy one to change it.
//!
//! They take their looks from the tokens around them (`Palette`, `Radii`, `Type`, `Motions`), so providing others restyles
//! them all. What they change, such as `value` or `open`, is a signal of yours that they write to.
#![no_std]
extern crate alloc;

mod buttons;
mod choices;
mod fields;
mod overlays;
mod sheets;
mod shows;
mod sizes;

/// Every component. Lowercase tags look here: `<btn>` is `kit::Btn`.
pub mod kit {
    pub use crate::{buttons::*, choices::*, fields::*, overlays::*, sheets::*, shows::*, sizes::*};
}

/// Everything an app needs in scope, with `oi_ui`'s own.
pub mod prelude {
    pub use crate::kit::{self, *};
    pub use oi_ui::prelude::*;
}

pub(crate) const TICK: &str = "M5 12.5 L10 17.5 L19 7.5";
pub(crate) const DOWN: &str = "M6 9.5 L12 15.5 L18 9.5";
pub(crate) const UP: &str = "M6 14.5 L12 8.5 L18 14.5";
