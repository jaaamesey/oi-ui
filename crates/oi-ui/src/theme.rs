//! Default design tokens: close to Material 3, warmer and quieter.
//!
//! Tokens are plain context values. A bare word in a prop resolves by the prop's kind: colours look in
//! `Palette`, radii in `Radii`, text styles in `Type`, using whichever type with that name is in scope.
//! So an app replaces a set by defining its own `Palette`, and the compiler checks every use of it.
use crate::{
    animate::{Motion, spring},
    element::{Len, Num},
};
use alloc::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const CLEAR: Color = Color::hex(0);
    /// `0xRRGGBBAA`
    pub const fn hex(v: u32) -> Self {
        Color {
            r: (v >> 24) as f32 / 255.0,
            g: (v >> 16 & 255) as f32 / 255.0,
            b: (v >> 8 & 255) as f32 / 255.0,
            a: (v & 255) as f32 / 255.0,
        }
    }
    pub const fn rgb(v: u32) -> Self {
        Self::hex(v << 8 | 255)
    }
    pub fn alpha(self, a: impl Into<Num>) -> Self {
        Color {
            a: self.a * a.into().0,
            ..self
        }
    }
    /// `other` laid over this colour at strength `t`. Used for hover and press states.
    pub fn mix(self, o: Color, t: impl Into<Num>) -> Self {
        let t = t.into().0;
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color {
            r: m(self.r, o.r),
            g: m(self.g, o.g),
            b: m(self.b, o.b),
            a: m(self.a, o.a),
        }
    }
}

/// What a surface is painted with: a colour, or several that run into each other.
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub enum Paint {
    Flat(Color),
    Gradient(Gradient),
}
impl From<Color> for Paint {
    fn from(c: Color) -> Self {
        Paint::Flat(c)
    }
}
impl Paint {
    /// Its colour, or the first of them.
    pub fn first(&self) -> Color {
        match self {
            Paint::Flat(c) => *c,
            Paint::Gradient(g) => g.stops.first().map_or(Color::CLEAR, |s| s.0),
        }
    }
}
impl Default for Paint {
    fn default() -> Self {
        Paint::Flat(Color::CLEAR)
    }
}

/// Colours from one place to another, each with how far along it is from 0 to 1. In between they're mixed the way eyes
/// see them (Oklab), so nothing turns grey on the way.
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub struct Gradient {
    pub shape: Shape,
    pub stops: Rc<[(Color, f32)]>,
}
/// Which way a gradient goes.
#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub enum Shape {
    /// In a straight line, corner to corner. In degrees as CSS has them: 0 goes up and 90 to the right.
    Linear(f32),
    /// Outwards from a point, given in fractions of the box, as far as the edge furthest from it.
    Radial(f32, f32),
}
/// The colours of a gradient: `[a, b, c]` evenly spread, or `[(a, 0.0), (b, 0.8)]`.
pub trait Stops {
    fn stops(self) -> Rc<[(Color, f32)]>;
}
impl<const N: usize> Stops for [Color; N] {
    fn stops(self) -> Rc<[(Color, f32)]> {
        self.iter()
            .enumerate()
            .map(|(i, c)| (*c, i as f32 / (N.max(2) - 1) as f32))
            .collect()
    }
}
impl<const N: usize> Stops for [(Color, f32); N] {
    fn stops(self) -> Rc<[(Color, f32)]> {
        self.into()
    }
}
impl<const N: usize> Stops for [(Color, f64); N] {
    fn stops(self) -> Rc<[(Color, f32)]> {
        self.iter().map(|s| (s.0, s.1 as f32)).collect()
    }
}
/// A gradient in a straight line: `bg={linear(135, [a, b])}`.
pub fn linear(degrees: impl Into<Num>, colors: impl Stops) -> Paint {
    Paint::Gradient(Gradient {
        shape: Shape::Linear(degrees.into().0),
        stops: colors.stops(),
    })
}
/// A gradient outwards from the middle. `radial_at` starts somewhere else.
pub fn radial(colors: impl Stops) -> Paint {
    radial_at(0.5, 0.5, colors)
}
pub fn radial_at(x: impl Into<Num>, y: impl Into<Num>, colors: impl Stops) -> Paint {
    Paint::Gradient(Gradient {
        shape: Shape::Radial(x.into().0, y.into().0),
        stops: colors.stops(),
    })
}

impl Paint {
    /// Somewhere between two. A colour counts as a gradient of only that; between ones that don't match there's no in between.
    pub(crate) fn mix(&self, to: &Paint, t: f32) -> Paint {
        let same = |g: &Gradient, c: Color| Gradient {
            shape: g.shape,
            stops: g.stops.iter().map(|s| (c, s.1)).collect(),
        };
        let (a, b) = match (self, to) {
            (Paint::Flat(a), Paint::Flat(b)) => return a.mix(*b, t).into(),
            (Paint::Gradient(a), Paint::Flat(b)) => (a.clone(), same(a, *b)),
            (Paint::Flat(a), Paint::Gradient(b)) => (same(b, *a), b.clone()),
            (Paint::Gradient(a), Paint::Gradient(b)) => (a.clone(), b.clone()),
        };
        let m = |a: f32, b: f32| a + (b - a) * t;
        let shape = match (a.shape, b.shape) {
            (Shape::Linear(a), Shape::Linear(b)) => Shape::Linear(m(a, b)),
            (Shape::Radial(x, y), Shape::Radial(z, w)) => Shape::Radial(m(x, z), m(y, w)),
            _ => return if t < 0.5 { self.clone() } else { to.clone() },
        };
        if a.stops.len() != b.stops.len() {
            return if t < 0.5 { self.clone() } else { to.clone() };
        }
        Paint::Gradient(Gradient {
            shape,
            stops: a
                .stops
                .iter()
                .zip(b.stops.iter())
                .map(|(a, b)| (a.0.mix(b.0, t), m(a.1, b.1)))
                .collect(),
        })
    }
}
impl Gradient {
    /// The colours along it in `n` steps, multiplied by their alpha.
    #[cfg(not(oi_outline))]
    pub fn ramp(&self, n: usize) -> alloc::vec::Vec<[u8; 4]> {
        let stops: alloc::vec::Vec<_> = self.stops.iter().map(|s| (s.0.lab(), s.1)).collect();
        (0..n)
            .map(|i| {
                let at = i as f32 / (n - 1) as f32;
                let next = stops.partition_point(|s| s.1 <= at);
                let (Some(b), Some(a)) = (stops.get(next).or(stops.last()), stops.get(next.saturating_sub(1))) else {
                    return [0; 4];
                };
                let t = if b.1 > a.1 {
                    ((at - a.1) / (b.1 - a.1)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                Color::of_lab(core::array::from_fn(|i| a.0[i] + (b.0[i] - a.0[i]) * t))
            })
            .collect()
    }
}
/// https://bottosson.github.io/posts/oklab/, with the alpha multiplied in.
impl Color {
    fn lab(self) -> [f32; 4] {
        let line = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                libm::powf((v + 0.055) / 1.055, 2.4)
            }
        };
        let [r, g, b] = [self.r, self.g, self.b].map(line);
        let [l, m, s] = [
            0.41222147 * r + 0.53633254 * g + 0.051445995 * b,
            0.2119035 * r + 0.6806995 * g + 0.10739696 * b,
            0.08830246 * r + 0.28171884 * g + 0.6299787 * b,
        ]
        .map(libm::cbrtf);
        [
            0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
            1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
            0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
            1.0,
        ]
        .map(|v| v * self.a)
    }
    fn of_lab([l, a, b, alpha]: [f32; 4]) -> [u8; 4] {
        if alpha <= 0.0 {
            return [0; 4];
        }
        let [l, a, b] = [l, a, b].map(|v| v / alpha);
        let [l, m, s] = [
            l + 0.39633778 * a + 0.21580376 * b,
            l - 0.105561346 * a - 0.06385417 * b,
            l - 0.08948418 * a - 1.2914855 * b,
        ]
        .map(|v| v * v * v);
        let curve = |v: f32| {
            if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * libm::powf(v, 1.0 / 2.4) - 0.055
            }
        };
        let [r, g, b] = [
            4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
            -1.268438 * l + 2.6097574 * m - 0.34131938 * s,
            -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s,
        ]
        .map(|v| curve(v).clamp(0.0, 1.0) * alpha);
        [r, g, b, alpha].map(|v| libm::roundf(v * 255.0) as u8)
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
    // What `primary` runs into where something is filled with both. The same as `primary` makes it flat.
    accent,
    background, surface, surface_low, surface_high, on_surface, on_surface_dim, on_surface_faint,
    edge, edge_strong, danger, on_danger, danger_soft, shadow,
    // Turned around, for what floats over everything. And what everything else is dimmed with under a dialog.
    inverse, on_inverse, scrim,
});

impl Palette {
    pub fn light() -> Self {
        let c = Color::rgb;
        Palette {
            primary: c(0x3a45ff),
            on_primary: c(0xffffff),
            accent: c(0x0070d2),
            primary_soft: c(0xe7ebff),
            on_primary_soft: c(0x1d2a9e),
            background: c(0xf5f5f3),
            surface: c(0xffffff),
            surface_low: c(0xfafaf8),
            surface_high: c(0xececea),
            on_surface: c(0x151517),
            on_surface_dim: c(0x5d5d63),
            on_surface_faint: c(0x6b6b72),
            edge: c(0xe5e5e1),
            edge_strong: c(0x84848a),
            danger: c(0xcf2a3d),
            on_danger: c(0xffffff),
            danger_soft: c(0xfde7e8),
            shadow: c(0x0d0f2b),
            inverse: c(0x1c1c20),
            on_inverse: c(0xf5f5f3),
            scrim: Color::hex(0x0e0e1238),
        }
    }
    pub fn dark() -> Self {
        let c = Color::rgb;
        Palette {
            primary: c(0x8796ff),
            on_primary: c(0x0b0d2a),
            accent: c(0x5cc3ff),
            primary_soft: c(0x262b55),
            on_primary_soft: c(0xcdd4ff),
            background: c(0x0b0b0d),
            surface: c(0x151518),
            surface_low: c(0x101013),
            surface_high: c(0x242429),
            on_surface: c(0xf0f0ee),
            on_surface_dim: c(0xa9a9b0),
            on_surface_faint: c(0x8f8f97),
            edge: c(0x29292e),
            edge_strong: c(0x8a8a92),
            danger: c(0xff8f8f),
            on_danger: c(0x3d0610),
            danger_soft: c(0x42161c),
            shadow: c(0x000000),
            inverse: c(0xf0f0ee),
            on_inverse: c(0x1c1c20),
            scrim: Color::hex(0x00000080),
        }
    }
}
impl Palette {
    /// The same, but of the hue of another colour, and as colourful: `Palette::dark().around("#0a7d55")`. Greys and what
    /// says danger stay.
    pub fn around(self, brand: Color) -> Self {
        let polar = |c: Color| {
            let [l, a, b, _] = Color { a: 1.0, ..c }.lab();
            (l, libm::hypotf(a, b), libm::atan2f(b, a))
        };
        let ((_, c0, h0), (_, c1, h1)) = (polar(Self::light().primary), polar(brand));
        let turn = |c: Color| {
            let (l, chroma, h) = polar(c);
            let (chroma, h) = (chroma * (c1 / c0).min(1.0), h + h1 - h0);
            let [r, g, b, _] =
                Color::of_lab([l, chroma * libm::cosf(h), chroma * libm::sinf(h), 1.0]).map(|v| v as f32 / 255.0);
            Color { r, g, b, a: c.a }
        };
        Palette {
            primary: turn(self.primary),
            on_primary: turn(self.on_primary),
            accent: turn(self.accent),
            primary_soft: turn(self.primary_soft),
            on_primary_soft: turn(self.on_primary_soft),
            ..self
        }
    }
}
impl Default for Palette {
    fn default() -> Self {
        Self::light()
    }
}

tokens!(/// Corner radii.
    Radii: Len { none, xs, sm, md, lg, xl, full });
impl Radii {
    /// All of them rounder or less so. By 0 everything is square.
    pub fn scaled(self, by: f32) -> Self {
        let s = |l| if let Len::U(v) = l { Len::U(v * by) } else { l };
        Radii {
            none: s(self.none),
            xs: s(self.xs),
            sm: s(self.sm),
            md: s(self.md),
            lg: s(self.lg),
            xl: s(self.xl),
            full: s(self.full),
        }
    }
}
impl Default for Radii {
    fn default() -> Self {
        let u = Len::U;
        Radii {
            none: u(0.0),
            xs: u(1.0),
            sm: u(2.0),
            md: u(3.0),
            lg: u(4.0),
            xl: u(7.0),
            full: u(999.0),
        }
    }
}

/// Ways to move, by what for. Something small that answers a finger is `quick`; what comes and goes, or changes size, is
/// `smooth`; and `lively` goes a little past, for what should be noticed.
#[derive(Clone, PartialEq, Debug)]
pub struct Motions {
    pub quick: Motion,
    pub smooth: Motion,
    pub lively: Motion,
    /// How a picture, text or `fallback` gets to the height it turns out to have, once what it waited for is here. Everything around it goes
    /// along. `at_once()` is as it says.
    pub arriving: Motion,
}
impl Default for Motions {
    fn default() -> Self {
        Motions {
            quick: spring(260, 0),
            smooth: spring(420, 0),
            lively: spring(420, 0.35),
            arriving: spring(260, 0),
        }
    }
}

/// Size, line height and tracking in units, so 4 is 1rem. `font` is one of the names in the app's
/// list of fonts, `"mono"` which is always there for code, or nothing for the usual ones.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub line: f32,
    pub weight: f32,
    pub tracking: f32,
    pub font: &'static str,
    /// How wide the letters are, in percent, if the font can change that. 0 leaves it to the font.
    pub width: f32,
    /// How many degrees they lean. A font that can't is slanted.
    pub slant: f32,
    /// The size to draw them for, in units like `size`, where a font has shapes for more than one. 0 is the size they are.
    pub optical: f32,
    /// OpenType features: `"tnum ss01 cv05=2 -liga"`.
    pub features: &'static str,
}
impl TextStyle {
    pub const DEFAULT: TextStyle = style(4.0, 6.0, 400.0, 0.0);
}
impl Default for TextStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

tokens!(/// Text styles.
    Type: TextStyle { display, headline, title, body, label, caption, code });
const fn style(size: f32, line: f32, weight: f32, tracking: f32) -> TextStyle {
    TextStyle {
        size,
        line,
        weight,
        tracking,
        font: "",
        width: 0.0,
        slant: 0.0,
        optical: 0.0,
        features: "",
    }
}
impl Type {
    fn each(mut self, f: impl Fn(&mut TextStyle)) -> Self {
        for s in [
            &mut self.display,
            &mut self.headline,
            &mut self.title,
            &mut self.body,
            &mut self.label,
            &mut self.caption,
            &mut self.code,
        ] {
            f(s)
        }
        self
    }
    /// All in another font, by its name in the app's list, but for what has one of its own.
    pub fn font(self, name: &'static str) -> Self {
        self.each(|s| {
            if s.font.is_empty() {
                s.font = name
            }
        })
    }
    /// All of them bigger or smaller.
    pub fn scaled(self, by: f32) -> Self {
        self.each(|s| (s.size, s.line, s.tracking) = (s.size * by, s.line * by, s.tracking * by))
    }
}
impl Default for Type {
    fn default() -> Self {
        Type {
            display: style(11.0, 13.0, 600.0, -0.25),
            headline: style(7.0, 9.0, 600.0, -0.1),
            title: style(5.0, 7.0, 600.0, 0.0),
            body: TextStyle::DEFAULT,
            label: style(3.5, 5.0, 500.0, 0.02),
            caption: style(3.0, 4.0, 500.0, 0.05),
            code: TextStyle {
                font: "mono",
                ..style(3.5, 5.5, 400.0, 0.0)
            },
        }
    }
}
