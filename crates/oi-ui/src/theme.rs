//! Default design tokens: close to Material 3, warmer and quieter.
//!
//! Tokens are plain context values. A bare word in a prop resolves by the prop's kind: colours look in
//! `Palette`, radii in `Radii`, text styles in `Type`, using whichever type with that name is in scope.
//! So an app replaces a set by defining its own `Palette`, and the compiler checks every use of it.
use crate::element::{Len, Num};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Color { pub r: f32, pub g: f32, pub b: f32, pub a: f32 }

impl Color {
    pub const CLEAR: Color = Color::hex(0);
    /// `0xRRGGBBAA`
    pub const fn hex(v: u32) -> Self {
        Color { r: (v >> 24) as f32 / 255.0, g: (v >> 16 & 255) as f32 / 255.0, b: (v >> 8 & 255) as f32 / 255.0, a: (v & 255) as f32 / 255.0 }
    }
    const fn rgb(v: u32) -> Self { Self::hex(v << 8 | 255) }
    pub fn alpha(self, a: impl Into<Num>) -> Self { Color { a: self.a * a.into().0, ..self } }
    /// `other` laid over this colour at strength `t`. Used for hover and press states.
    pub fn mix(self, o: Color, t: impl Into<Num>) -> Self {
        let t = t.into().0;
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
}

macro_rules! tokens {
    ($(#[$doc:meta])* $name:ident: $t:ty { $($field:ident),* $(,)? }) => {
        $(#[$doc])* #[derive(Clone, PartialEq, Debug)]
        pub struct $name { $(pub $field: $t),* }
    };
}

tokens!(/// Colours by role. `on_x` is what's readable on top of `x`.
    Palette: Color {
        primary, on_primary, primary_soft, on_primary_soft,
        background, surface, surface_low, surface_high, on_surface, on_surface_dim, on_surface_faint,
        edge, edge_strong, danger, danger_soft, shadow,
    });

impl Palette {
    pub fn light() -> Self {
        let c = Color::rgb;
        Palette {
            primary: c(0x4f5bd5), on_primary: c(0xffffff), primary_soft: c(0xe2e4ff), on_primary_soft: c(0x232c86),
            background: c(0xf4f3fa), surface: c(0xffffff), surface_low: c(0xf8f7fc), surface_high: c(0xebeaf3),
            on_surface: c(0x1b1b22), on_surface_dim: c(0x5c5b69), on_surface_faint: c(0x737282),
            edge: c(0xe3e1ec), edge_strong: c(0x7d7c8c), danger: c(0xb3261e), danger_soft: c(0xfbe4e1), shadow: c(0x1c1a3a),
        }
    }
    pub fn dark() -> Self {
        let c = Color::rgb;
        Palette {
            primary: c(0xbdc2ff), on_primary: c(0x1a2378), primary_soft: c(0x353d8f), on_primary_soft: c(0xe0e1ff),
            background: c(0x111117), surface: c(0x1c1c24), surface_low: c(0x18181f), surface_high: c(0x2a2a35),
            on_surface: c(0xe6e4ee), on_surface_dim: c(0xaeacbb), on_surface_faint: c(0x8f8d9d),
            edge: c(0x30303c), edge_strong: c(0x918f9f), danger: c(0xffb4ab), danger_soft: c(0x4a2320), shadow: c(0x000000),
        }
    }
}
impl Default for Palette { fn default() -> Self { Self::light() } }

tokens!(/// Corner radii.
    Radii: Len { none, sm, md, lg, xl, full });
impl Default for Radii {
    fn default() -> Self { let u = Len::U; Radii { none: u(0.0), sm: u(2.0), md: u(3.0), lg: u(4.0), xl: u(7.0), full: u(999.0) } }
}

/// Size, line height and tracking in units, so 4 is 1rem. `mono` is for code: every letter as wide as the next.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextStyle { pub size: f32, pub line: f32, pub weight: f32, pub tracking: f32, pub mono: bool }

tokens!(/// Text styles.
    Type: TextStyle { display, headline, title, body, label, caption, code });
pub(crate) const fn body() -> TextStyle { style(4.0, 6.0, 400.0, 0.0) }
const fn style(size: f32, line: f32, weight: f32, tracking: f32) -> TextStyle { TextStyle { size, line, weight, tracking, mono: false } }
impl Default for Type {
    fn default() -> Self {
        Type {
            display: style(11.0, 13.0, 600.0, -0.25), headline: style(7.0, 9.0, 600.0, -0.1), title: style(5.0, 7.0, 600.0, 0.0),
            body: body(), label: style(3.5, 5.0, 500.0, 0.02), caption: style(3.0, 4.0, 500.0, 0.05),
            code: TextStyle { mono: true, ..style(3.5, 5.5, 400.0, 0.0) },
        }
    }
}
