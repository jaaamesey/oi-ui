//! The kit's own tokens, next to `Palette`, `Radii`, `Type` and `Motions`.
use oi_ui::prelude::*;

/// How big things are and how far apart, in units: `<provide {Sizes { control: 11.0, ..Sizes::default() }}>`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sizes {
    /// How high a button is. Everything else that's pressed goes by it too.
    pub control: f32,
    /// Between the sides of a control and what's in it.
    pub pad: f32,
    /// Between the things in a control.
    pub gap: f32,
    /// Around what's in a card.
    pub card: f32,
    /// Between the things in a card.
    pub card_gap: f32,
    pub icon: f32,
    /// How thick outlines are.
    pub line: f32,
}
impl Default for Sizes { fn default() -> Self { Sizes { control: 9.0, pad: 4.0, gap: 2.0, card: 5.0, card_gap: 3.0, icon: 5.0, line: 0.25 } } }
impl Sizes {
    /// All of them but outlines bigger or smaller, for a roomier or denser look.
    pub fn scaled(self, by: f32) -> Self { Sizes { control: self.control * by, pad: self.pad * by, gap: self.gap * by, card: self.card * by, card_gap: self.card_gap * by, icon: self.icon * by, line: self.line } }
}

/// What a corner comes to on something this high, to animate between two.
pub(crate) fn corner(r: Len, h: f32) -> f32 { match r { Len::U(v) => v.min(h / 2.0), Len::Pct(p) => h * p.min(0.5), _ => 0.0 } }
