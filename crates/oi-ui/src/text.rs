//! Text: finding glyphs, spacing them, breaking lines, and where the caret goes.
//!
//! Most text only needs each character's glyph, its width and some kerning, and gets that here. Letters
//! that join, stack or run right to left go to the full shaper (`oi-ui-shaper`), which the web only
//! fetches when some text needs it. Either way the result is the same: clusters, in reading order.
use crate::{
    Str,
    element::Align,
    font::{self, Pick},
    raster::{Mask, Path},
    theme::TextStyle,
    window::Live,
};
#[cfg(not(bare))]
pub(crate) mod sent;
use alloc::{boxed::Box, collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use core::{
    cell::{Cell, RefCell},
    ops::Range,
};
use smallvec::SmallVec;
use ttf_parser::{
    Face, GlyphId, Tag,
    gpos::{Device, PairAdjustment, PositioningSubtable, ValueRecord},
    gsub::{LigatureSubstitution, SingleSubstitution, SubstitutionSubtable},
    opentype_layout::LayoutTable,
};

#[cfg(bare)]
use crate::bare as host;
#[cfg(target_family = "wasm")]
use crate::web as host;
#[cfg(native)]
use oi_ui_shaper::{Glyph as Full, NO_FONT, Shaper};
#[cfg(not(native))]
pub(crate) const NO_FONT: u16 = u16::MAX;
/// As `oi-ui-shaper` has it.
#[cfg(not(native))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Full {
    pub font: i32,
    pub id: i32,
    pub at: i32,
    pub level: i32,
    pub advance: i32,
    pub x: i32,
    pub y: i32,
}

/// What the caret steps over: usually a character.
#[derive(Clone, Copy)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Cluster {
    at: u32,
    advance: f32,
    glyphs: u32,
    font: u16,
    level: u8,
    kind: Kind,
}
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
enum Kind {
    Joined,
    /** A line may break before this. */
    Breaks,
    Space,
    Newline,
    /** Joined, unless the line breaks here, which takes a hyphen. */
    Soft,
}
#[derive(Clone, Copy)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Glyph {
    id: u32,
    x: f32,
    y: f32,
}

/// One paragraph: everything up to and including a newline. Offsets count from its start.
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Line {
    clusters: Vec<Cluster>,
    glyphs: Vec<Glyph>,
    /** Where each stretch in one style starts, by cluster. */
    runs: SmallVec<[Run; 1]>,
    end: u32,
    rtl: bool,
    mixed: bool,
    height: f32,
    baseline: f32,
    /** How tall its capitals are, and how far below it an underline goes and how thick that is. */
    cap: f32,
    under: (f32, f32),
    /** The widest thing in it that can't be broken, its width in all, and the spaces after that. */
    min: f32,
    width: f32,
    spaces: f32,
}
#[derive(Clone, Copy)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Run {
    from: u32,
    size: f32,
    make: Make,
}

/// A paragraph, and where in the text it starts.
#[derive(Clone)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Para {
    at: u32,
    line: Rc<Line>,
}
impl PartialEq for Para {
    fn eq(&self, o: &Self) -> bool {
        self.at == o.at && Rc::ptr_eq(&self.line, &o.line)
    }
}

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
struct Row {
    para: u32,
    from: u32,
    to: u32,
    width: f32,
    x: f32,
    /** More room for each space, so that it's as wide as the rest. */
    gap: f32,
    /** What it ends in that isn't in the text. */
    tail: Tail,
}
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
enum Tail {
    None,
    Hyphen,
    Dots,
}

/// Text ready to draw, before or after wrapping.
#[derive(Clone)]
pub struct Shaped {
    paras: SmallVec<[Para; 1]>,
    rows: SmallVec<[Row; 1]>,
    /** A hyphen and an ellipsis, once a line ends in one. */
    tails: Option<Rc<[Line; 2]>>,
    track: Option<Rc<Track>>,
    /** What it was set from, if that's known. */
    from: Option<Rc<(crate::Str, TextStyle, f32)>>,
    /** How much is cut off above the capitals. */
    above: f32,
    pub min: f32,
    pub max: f32,
    pub height: f32,
    /** Some of it is blank while its font is on the way. */
    pub pending: bool,
}
impl PartialEq for Shaped {
    fn eq(&self, o: &Self) -> bool {
        self.paras == o.paras && self.rows == o.rows && self.track == o.track && self.above == o.above
    }
}

/// A glyph where it's drawn, with `y` on the baseline.
pub struct Placed {
    pub font: u16,
    pub make: Make,
    pub id: u32,
    pub size: f32,
    pub x: f32,
    pub y: f32,
    /** How far it's turned clockwise, in radians. */
    pub turn: f32,
    /** Where in the text it comes from. */
    pub at: usize,
}

/// Which of a font's many shapes: where it is along each of its axes, and which OpenType features are on.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Make {
    pub weight: u16,
    /** These are in tenths. */
    pub width: u16,
    pub slant: i16,
    pub optical: u16,
    pub features: &'static str,
}
impl Make {
    fn of(s: &TextStyle) -> Make {
        let tenths = |v: f32| libm::roundf(v * 10.0);
        Make {
            weight: libm::roundf(s.weight).clamp(1.0, 1000.0) as u16,
            width: tenths(s.width) as u16,
            slant: tenths(s.slant) as i16,
            // Fonts count it in quarters of a unit.
            optical: tenths(s.optical * 4.0) as u16,
            features: s.features,
        }
    }
    fn axes(self) -> impl Iterator<Item = (&'static str, f32)> {
        let tenth = |v: f32| v / 10.0;
        [
            ("wght", self.weight as f32),
            ("wdth", tenth(self.width as f32)),
            ("slnt", -tenth(self.slant as f32)),
            ("opsz", tenth(self.optical as f32)),
        ]
        .into_iter()
        .filter(|a| a.1 != 0.0)
    }
    /// For the full shaper: axes, then features.
    fn line(self) -> String {
        let mut s = String::new();
        for (n, v) in self.axes() {
            s += &format!("{n}={v} ")
        }
        s + "|" + self.features
    }
}
/// Names of fonts and features live as long as the app does. There are only ever a few.
pub(crate) fn keep(s: &str) -> &'static str {
    local!(static KEPT: RefCell<Vec<&'static str>> = RefCell::new(Vec::new()));
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if let Some(s) = k.iter().find(|o| **o == s) {
            return *s;
        }
        k.push(String::from(s).leak());
        k[k.len() - 1]
    })
}
/// OpenType features as they're written: `tnum ss01 cv05=2 -liga`. Each with its value, 0 for off.
fn features(s: &str) -> impl Iterator<Item = (&str, u32)> {
    s.split([' ', ','])
        .filter(|f| !f.is_empty())
        .map(|f| match f.strip_prefix('-') {
            Some(f) => (f, 0),
            None => f.split_once('=').map_or((f, 1), |(f, v)| (f, v.parse().unwrap_or(1))),
        })
}

/// The font of glyphs drawn by the system.
pub const SYSTEM: u16 = NO_FONT;
/// Draws what no font here has with the system's own fonts, above all emoji.
#[derive(Clone, Copy)]
pub struct System {
    /// Width in ems, or `None` if the system hasn't got it either.
    pub advance: fn(&str) -> Option<f32>,
    /// Draws it with its left end at the origin and centred in `width` pixels. RGBA, with the colours multiplied by alpha.
    pub draw: fn(text: &str, px: f32, weight: u16, width: f32) -> Option<Mask>,
}
/// A mask for the text's colour to fill in, or RGBA with colours of its own.
pub struct Picture {
    pub mask: Mask,
    pub colored: bool,
    /** How far inside a field goes. */
    pub deep: f32,
}
/// Emoji are this wide everywhere, whichever system draws them, so layout doesn't depend on it.
const EMOJI: f32 = 1.25;

/// A font at one weight.
struct Cut {
    /** Boxed as it's a big one, and what sets text goes deep already. */
    face: Box<Face<'static>>,
    em: f32,
    kern: Vec<Vec<PairAdjustment<'static>>>,
    liga: Vec<LigatureSubstitution<'static>>,
    /** Glyphs that others stand in for. */
    swaps: Vec<SingleSubstitution<'static>>,
    /** Whether what's asked for takes the full shaper. */
    hard: bool,
    /** Leant over by this much for want of an axis. */
    lean: f32,
    /** Glyph and width of each ASCII character. */
    ascii: Box<[Option<(u16, u16)>]>,
}
#[derive(Default)]
struct Context {
    /// Boxed, as a map keeps room for more than there are.
    cuts: BTreeMap<(u16, Make), Option<Box<Cut>>>,
    drawn: Vec<Str>,
    #[cfg(native)]
    shaper: Shaper,
    /// Fonts the shaper has been given.
    given: Vec<u16>,
}
impl Context {
    /// The number of something the system draws.
    fn drawn(&mut self, s: &str) -> u32 {
        let all = &mut self.drawn;
        all.iter().position(|d| **d == *s).unwrap_or_else(|| {
            all.push(s.into());
            all.len() - 1
        }) as u32
    }
}
local!(static CONTEXT: RefCell<Context> = RefCell::new(Context::default()));
local!(static BY_SYSTEM: Cell<Option<System>> = Cell::new(None));

pub(crate) fn use_system(s: System) {
    BY_SYSTEM.with(|k| k.set(Some(s)))
}
/// Starts over, for a new list of fonts.
pub(crate) fn forget() {
    CONTEXT.with(|c| *c.borrow_mut() = Context::default())
}

/// How much larger than it says all text is.
pub(crate) fn scale() -> f32 {
    Live::text_scale()
}
/// Up to the next quarter of a unit, so that a box sized from its text never wraps that text.
fn up(v: f32) -> f32 {
    libm::ceilf(v * 4.0) / 4.0
}

fn tag(s: &str) -> Tag {
    Tag::from_bytes_lossy(s.as_bytes())
}
fn swap(s: &SingleSubstitution, g: GlyphId) -> GlyphId {
    match s {
        SingleSubstitution::Format1 { coverage, delta } => {
            if coverage.contains(g) {
                GlyphId((g.0 as i32 + *delta as i32) as u16)
            } else {
                g
            }
        }
        SingleSubstitution::Format2 { coverage, substitutes } => {
            coverage.get(g).and_then(|i| substitutes.get(i)).unwrap_or(g)
        }
    }
}

/// Apart, so that the room it takes on the stack is given back at once.
#[inline(never)]
fn parse(data: &'static [u8]) -> Option<Box<Face<'static>>> {
    Face::parse(data, 0).ok().map(Box::new)
}

impl Cut {
    #[inline(never)]
    fn new(data: &'static [u8], make: Make) -> Option<Box<Cut>> {
        let mut face = parse(data)?;
        let mut lean = make.slant as f32 / 10.0;
        for (name, v) in make.axes() {
            if face.variation_axes().into_iter().any(|a| a.tag == tag(name)) {
                let _ = face.set_variation(tag(name), v);
                if name == "slnt" {
                    lean = 0.0
                }
            }
        }
        let lookups = |t: LayoutTable<'static>, name: &str| {
            let mut ix: Vec<u16> = t
                .features
                .into_iter()
                .filter(|f| f.tag == tag(name))
                .flat_map(|f| f.lookup_indices.into_iter())
                .collect();
            ix.sort_unstable();
            ix.dedup();
            ix.into_iter().filter_map(move |i| t.lookups.get(i))
        };
        let kern = face.tables().gpos.map_or(Vec::new(), |t| {
            lookups(t, "kern")
                .map(|l| {
                    l.subtables
                        .into_iter()
                        .filter_map(|s| match s {
                            PositioningSubtable::Pair(p) => Some(p),
                            _ => None,
                        })
                        .collect()
                })
                .collect()
        });
        let (mut liga, mut swaps, mut hard) = (Vec::new(), Vec::new(), false);
        let off = |f| features(make.features).any(|(n, v)| n == f && v == 0);
        for (name, v) in [("liga", !off("liga") as u32)]
            .into_iter()
            .chain(features(make.features))
            .filter(|f| f.1 > 0)
        {
            for s in face
                .tables()
                .gsub
                .into_iter()
                .flat_map(|t| lookups(t, name))
                .flat_map(|l| l.subtables.into_iter())
            {
                match s {
                    SubstitutionSubtable::Ligature(l) => liga.push(l),
                    SubstitutionSubtable::Single(s) if v == 1 => swaps.push(s),
                    _ => hard |= name != "liga",
                }
            }
        }
        let kern = if off("kern") { Vec::new() } else { kern };
        let trim = |mut v: Vec<PairAdjustment<'static>>| {
            v.shrink_to_fit();
            v
        };
        let kern = kern.into_iter().map(trim).collect();
        liga.shrink_to_fit();
        swaps.shrink_to_fit();
        Some(Box::new(Cut {
            em: face.units_per_em() as f32,
            face,
            kern,
            liga,
            swaps,
            hard,
            lean: libm::tanf(lean.to_radians()),
            // An array would be on the stack first.
            ascii: alloc::vec![None; 128].into(),
        }))
    }
    fn glyph(&mut self, c: char) -> Option<(u16, u16)> {
        let (face, swaps) = (&self.face, &self.swaps);
        let of = || {
            face.glyph_index(c).map(|g| {
                let g = swaps.iter().fold(g, |g, s| swap(s, g));
                (g.0, face.glyph_hor_advance(g).unwrap_or(0))
            })
        };
        let Some(slot) = self.ascii.get_mut(c as usize) else {
            return of();
        };
        if slot.is_none() {
            *slot = of()
        }
        *slot
    }
    /// One glyph for several letters, like `ffi`: the glyph, and how many letters come after the first.
    fn ligature(&self, first: u16, rest: &str) -> Option<(u16, usize)> {
        self.liga.iter().find_map(|t| {
            let set = t.ligature_sets.get(t.coverage.get(GlyphId(first))?)?;
            set.into_iter()
                .find(|l| {
                    let mut cs = rest.chars();
                    l.components
                        .into_iter()
                        .all(|g| cs.next().and_then(|c| self.face.glyph_index(c)) == Some(g))
                })
                .map(|l| (l.glyph.0, l.components.len() as usize))
        })
    }
    fn kerning(&self, a: u16, b: u16) -> f32 {
        let (a, b) = (GlyphId(a), GlyphId(b));
        let by = |v: ValueRecord| {
            v.x_advance as f32
                + match v.x_advance_device {
                    Some(Device::Variation(d)) => self
                        .face
                        .tables()
                        .gdef
                        .and_then(|t| {
                            t.glyph_variation_delta(d.outer_index, d.inner_index, self.face.variation_coordinates())
                        })
                        .unwrap_or(0.0),
                    _ => 0.0,
                }
        };
        // Within a lookup, the first table with something to say wins.
        let pair = |t: &PairAdjustment| match t {
            PairAdjustment::Format1 { coverage, sets } => sets.get(coverage.get(a)?)?.get(b).map(|v| by(v.0)),
            PairAdjustment::Format2 {
                coverage,
                classes,
                matrix,
            } => {
                coverage.get(a)?;
                matrix.get((classes.0.get(a), classes.1.get(b))).map(|v| by(v.0))
            }
        };
        self.kern.iter().filter_map(|tables| tables.iter().find_map(pair)).sum()
    }
}

impl Context {
    fn cut(&mut self, font: u16, make: Make, data: impl FnOnce() -> &'static [u8]) -> Option<&mut Cut> {
        self.cuts
            .entry((font, make))
            .or_insert_with(|| Cut::new(data(), make))
            .as_deref_mut()
    }
    fn pick(&mut self, c: char, make: Make, font: &str) -> Pick {
        font::pick(c, font, |ix, data| {
            self.cut(ix, make, || data).is_some_and(|k| k.glyph(c).is_some())
        })
    }

    /// Right to left or not, and the glyphs, from the full shaper.
    /// Each character has a font and one of the `makes`.
    fn full(&mut self, text: &str, fonts: &[[u16; 2]], makes: &[Make]) -> (bool, Vec<Full>) {
        let makes = makes.iter().map(|m| m.line()).collect::<Vec<_>>().join("\n");
        for f in fonts.iter().map(|f| f[0]).filter(|f| *f != NO_FONT) {
            if self.given.contains(&f) {
                continue;
            }
            self.given.push(f);
            #[cfg(native)]
            self.shaper.add(f as usize, font::data(f).to_vec());
            #[cfg(not(native))]
            host::shaper_font(f, font::data(f));
        }
        #[cfg(native)]
        return self.shaper.shape(text, fonts, &makes);
        #[cfg(not(native))]
        host::shape(text, fonts, &makes)
    }
}

/// Text as it's being put together.
struct Setter<'a> {
    cx: &'a mut Context,
    text: &'a str,
    line: Line,
    soon: bool,
    /** Each style, and where it ends. */
    styles: &'a [Style],
    /** The one it's in. */
    on: usize,
    font: &'static str,
    make: Make,
    size: f32,
    gaps: f32,
    /** Font and glyph just before, to kern against. */
    last: Option<(u16, u16)>,
}
/// Text up to `end`, in one style.
struct Style {
    end: usize,
    font: &'static str,
    make: Make,
    size: f32,
    gaps: f32,
}

impl Setter<'_> {
    /// Changes to whatever style there is at an offset.
    fn style(&mut self, at: usize) {
        while at >= self.styles[self.on].end && self.on + 1 < self.styles.len() {
            self.on += 1
        }
        let s = &self.styles[self.on];
        if self
            .line
            .runs
            .last()
            .is_some_and(|r| (r.size, r.make) == (s.size, s.make))
            && (self.gaps, self.font) == (s.gaps, s.font)
        {
            return;
        }
        (self.font, self.make, self.size, self.gaps, self.last) = (s.font, s.make, s.size, s.gaps, None);
        self.line.runs.push(Run {
            from: self.line.clusters.len() as u32,
            size: s.size,
            make: s.make,
        })
    }
    fn push(&mut self, at: usize, font: u16, level: u8, advance: f32) {
        let mut chars = self.text[..at].chars();
        let c = self.text[at..].chars().next().unwrap_or(' ');
        let kind = match (chars.next_back(), c) {
            (_, '\n') => Kind::Newline,
            (_, SOFT) => Kind::Soft,
            _ if is_space(c) => Kind::Space,
            (Some(a), _) if can_break(chars.next_back(), a, c) => Kind::Breaks,
            _ => Kind::Joined,
        };
        self.line.clusters.push(Cluster {
            at: at as u32,
            advance: advance + self.gaps,
            glyphs: self.line.glyphs.len() as u32,
            font,
            level,
            kind,
        });
    }
    /// A character that's drawn on its own. Returns how many bytes it was.
    fn lone(&mut self, at: usize, level: u8, picked: Option<Pick>) -> usize {
        let c = self.text[at..].chars().next().expect("it stops before the end");
        self.style(at);
        let (size, last) = (self.size, self.last.take());
        let emoji = emoji(&self.text[at..]);
        if emoji > 0 {
            self.push(at, SYSTEM, level, EMOJI * size);
            let id = self.cx.drawn(&self.text[at..at + emoji]);
            self.line.glyphs.push(Glyph { id, x: 0.0, y: 0.0 });
            return emoji;
        }
        if c == '\n' || is_ignorable(c) {
            let gaps = core::mem::take(&mut self.gaps);
            self.push(at, 0, level, 0.0);
            self.gaps = gaps;
            return c.len_utf8();
        }
        // Tabs and odd spaces are as wide as a space.
        let shown = if is_space(c) && c != '\u{3000}' { ' ' } else { c };
        let make = self.make;
        let picked = picked.unwrap_or_else(|| self.cx.pick(shown, make, self.font));
        match picked {
            Pick::Font(f) => {
                let cut = self
                    .cx
                    .cut(f, make, || font::data(f))
                    .expect("only fonts that are there are picked");
                let (id, advance) = cut.glyph(shown).unwrap_or_default();
                let em = size / cut.em;
                // Spaced-out letters don't join.
                let joined = if self.gaps == 0.0 && !cut.liga.is_empty() {
                    cut.ligature(
                        id,
                        &self.text
                            [at + c.len_utf8()..self.styles[self.on].end.clamp(at + c.len_utf8(), self.text.len())],
                    )
                } else {
                    None
                };
                let (id, advance, more) = joined.map_or((id, advance, 0), |(g, n)| {
                    (g, cut.face.glyph_hor_advance(GlyphId(g)).unwrap_or(0), n)
                });
                if let Some((font, before)) = last
                    && font == f
                    && let Some(c) = self.line.clusters.last_mut()
                {
                    c.advance += cut.kerning(before, id) * em
                }
                self.last = Some((f, id));
                let each = advance as f32 * em / (more + 1) as f32;
                self.push(at, f, level, each);
                self.line.glyphs.push(Glyph {
                    id: id as u32,
                    x: 0.0,
                    y: 0.0,
                });
                // The caret still stops between the letters.
                let mut end = at + c.len_utf8();
                for c in self.text[end..].chars().take(more) {
                    self.push(end, f, level, each);
                    end += c.len_utf8()
                }
                return end - at;
            }
            Pick::Soon => {
                self.soon = true;
                self.push(at, 0, level, if is_wide(c) { 1.0 } else { 0.55 } * size)
            }
            Pick::Nowhere => {
                let unit = &self.text[at..at + unit(&self.text[at..])];
                if let Some(w) = BY_SYSTEM.with(Cell::get).and_then(|s| (s.advance)(unit)) {
                    self.push(at, SYSTEM, level, w * size);
                    let id = self.cx.drawn(unit);
                    self.line.glyphs.push(Glyph { id, x: 0.0, y: 0.0 });
                    return unit.len();
                } else {
                    // The first font's own idea of a missing character: a box.
                    let width = self
                        .cx
                        .cut(0, make, || font::data(0))
                        .map(|k| k.face.glyph_hor_advance(GlyphId(0)).unwrap_or(0) as f32 / k.em);
                    self.push(at, 0, level, width.unwrap_or(0.6) * size);
                    if width.is_some() {
                        self.line.glyphs.push(Glyph { id: 0, x: 0.0, y: 0.0 })
                    }
                }
            }
        }
        c.len_utf8()
    }

    fn simple(&mut self) {
        let mut at = 0;
        while at < self.text.len() {
            at += self.lone(at, 0, None)
        }
    }
    fn full(&mut self) {
        let (mut before, mut skip) = (NO_FONT, 0);
        let mut fonts: Vec<[u16; 2]> = Vec::with_capacity(self.text.len());
        for (i, c) in self.text.char_indices() {
            let was = self.make;
            self.style(i);
            let mut font = || {
                if i < skip {
                    return NO_FONT;
                }
                skip = i + emoji(&self.text[i..]);
                if skip > i || c == '\n' {
                    return NO_FONT;
                }
                // Marks go with the letter they sit on.
                if before != NO_FONT
                    && (is_mark(c) || is_ignorable(c))
                    && (is_ignorable(c)
                        || self
                            .cx
                            .cut(before, was, || font::data(before))
                            .is_some_and(|k| k.glyph(c).is_some()))
                {
                    return before;
                }
                before = match self.cx.pick(if is_space(c) { ' ' } else { c }, self.make, self.font) {
                    Pick::Font(f) => f,
                    p => {
                        self.soon |= matches!(p, Pick::Soon);
                        NO_FONT
                    }
                };
                before
            };
            fonts.push([font(), self.on as u16]);
        }
        let makes: Vec<Make> = self.styles.iter().map(|s| s.make).collect();
        let (rtl, glyphs) = self.cx.full(self.text, &fonts, &makes);
        (self.line.rtl, self.line.mixed) = (rtl, glyphs.iter().any(|g| g.level > 0));
        self.line.runs.clear();
        self.on = 0;
        let mut done = 0;
        for cluster in glyphs.chunk_by(|a, b| a.at == b.at) {
            let first = cluster[0];
            let (at, level) = (first.at as usize, first.level as u8);
            // The rest of an emoji.
            if at < done {
                continue;
            }
            self.style(at);
            if first.font < 0 {
                done = at + self.lone(at, level, None);
                continue;
            }
            let (f, make) = (first.font as u16, self.make);
            let em = self.size / self.cx.cut(f, make, || font::data(f)).map_or(1000.0, |k| k.em);
            let mut pen = 0;
            self.push(at, f, level, cluster.iter().map(|g| g.advance).sum::<i32>() as f32 * em);
            for g in cluster {
                self.line.glyphs.push(Glyph {
                    id: g.id as u32,
                    x: (pen + g.x) as f32 * em,
                    y: -g.y as f32 * em,
                });
                pen += g.advance;
            }
        }
    }
}

/// How much of the text's start the system has to draw in one go: a whole word where letters join.
fn unit(s: &str) -> usize {
    let first = s.chars().next().expect("there is some text left");
    // Thai and Lao only stack marks, and don't put spaces between words.
    let joins = needs_shaper(first) && !matches!(first, '\u{e00}'..='\u{eff}');
    s.char_indices()
        .skip(1)
        .find(|(_, c)| !(is_mark(*c) || is_ignorable(*c) && *c != '\n' || joins && needs_shaper(*c)))
        .map_or(s.len(), |(i, _)| i)
}

pub fn shape(text: &str, style: TextStyle) -> Shaped {
    reshape(text, style, &[], None)
}
/// The same, unless that's what `old` is already. Setting text takes long, and what it reads often changes without it saying anything else.
pub(crate) fn shape_unless(old: Option<&Shaped>, text: crate::Str, style: TextStyle) -> Option<Shaped> {
    let from = (text, style, scale());
    if old.is_some_and(|o| !o.pending && o.from.as_deref() == Some(&from)) {
        return None;
    }
    let mut s = shape(&from.0, style);
    s.from = Some(Rc::new(from));
    Some(s)
}
/// Text in more than one style: `spans` has where each ends. The first decides how tall lines are.
pub(crate) fn spans(text: &str, style: TextStyle, spans: &[(usize, TextStyle)]) -> Shaped {
    reshape(text, style, spans, None)
}

/// The same for text that was edited, given what it was: only paragraphs that changed are set again.
pub(crate) fn reshape(
    text: &str,
    style: TextStyle,
    spans: &[(usize, TextStyle)],
    was: Option<(&str, &Shaped)>,
) -> Shaped {
    let mut paras: SmallVec<[Para; 1]> = SmallVec::new();
    let (mut from, mut to, mut after) = (0, text.len(), &[][..]);
    if let Some((old, s)) = was.filter(|w| !w.1.pending) {
        let front = old.bytes().zip(text.bytes()).take_while(|(a, b)| a == b).count();
        let back = old
            .bytes()
            .rev()
            .zip(text.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(old.len().min(text.len()) - front);
        // The last has no newline of its own, so what's typed after it joins it.
        let keep = s.paras[..s.paras.len() - 1].partition_point(|p| (p.at + p.line.end) as usize <= front);
        let rest = s.paras.partition_point(|p| p.at as usize <= old.len() - back).max(keep);
        paras.extend(s.paras[..keep].iter().cloned());
        from = paras.last().map_or(0, |p| (p.at + p.line.end) as usize);
        after = &s.paras[rest..];
        if let Some(p) = after.first() {
            to = text.len() + p.at as usize - old.len()
        }
    }
    let mut pending = false;
    if from < to || after.is_empty() {
        let mut at = from;
        for p in text[from..to].split_inclusive('\n') {
            paras.push(Para {
                at: at as u32,
                line: Rc::new(paragraph(p, at, style, spans, &mut pending)),
            });
            at += p.len()
        }
        if after.is_empty() && (text.is_empty() || text.ends_with('\n')) {
            paras.push(Para {
                at: at as u32,
                line: Rc::new(paragraph("", at, style, &[], &mut pending)),
            })
        }
    }
    if let (Some(first), Some((old, _))) = (after.first(), was) {
        let (first, moved) = (first.at, (text.len() + first.at as usize - old.len()) as u32);
        paras.extend(after.iter().map(|p| Para {
            at: p.at - first + moved,
            line: p.line.clone(),
        }));
    }
    if pending {
        font::watch()
    }
    let most = |f: fn(&Line) -> f32| paras.iter().map(|p| f(&p.line)).fold(0.0, f32::max);
    let max = up(most(|l| l.width).max(paras.last().map_or(0.0, |p| p.line.width + p.line.spaces)));
    let tails = text.contains(SOFT).then(|| tails(style));
    let mut s = Shaped {
        rows: SmallVec::new(),
        min: up(most(|l| l.min)),
        max,
        height: 0.0,
        paras,
        pending,
        tails,
        track: None,
        from: None,
        above: 0.0,
    };
    s.breaks(f32::INFINITY, Set::default());
    s
}

/// Where a word may be cut. It shows as a hyphen if it is.
const SOFT: char = '\u{ad}';
fn tails(style: TextStyle) -> Rc<[Line; 2]> {
    Rc::new(["-", "…"].map(|t| paragraph(t, 0, style, &[], &mut false)))
}

fn paragraph(text: &str, start: usize, style: TextStyle, spans: &[(usize, TextStyle)], pending: &mut bool) -> Line {
    let scale = scale();
    let height = style.line * scale;
    let mut line = CONTEXT.with(|c| {
        let cx = &mut *c.borrow_mut();
        let mut of = |end: usize, s: &TextStyle| {
            let mut make = Make::of(s);
            let base = font::first(s.font);
            // Drawn for the size it's read at, where a font can be.
            if s.optical == 0.0
                && cx
                    .cut(base, make, || font::data(base))
                    .is_some_and(|c| c.face.variation_axes().into_iter().any(|a| a.tag == tag("opsz")))
            {
                make.optical = libm::roundf(s.size * 40.0) as u16
            }
            Style {
                end,
                font: s.font,
                make,
                size: s.size * scale,
                gaps: s.tracking * scale,
            }
        };
        let mut styles: SmallVec<[Style; 1]> = spans
            .iter()
            .filter(|s| s.0 > start)
            .map(|(end, s)| of(end - start, s))
            .collect();
        if styles.is_empty() {
            styles.push(of(usize::MAX, &style))
        }
        let first = of(0, &style);
        let (base, size) = (font::first(style.font), first.size);
        let ((up, down), cap, under) =
            cx.cut(base, first.make, || font::data(base))
                .map_or(((1.069, 0.293), 0.714, (0.1, 0.05)), |k| {
                    let em = |v: i16| v as f32 / k.em;
                    (
                        (em(k.face.ascender()), -em(k.face.descender())),
                        k.face.capital_height().map_or(0.714, em),
                        k.face
                            .underline_metrics()
                            .map_or((0.1, 0.05), |u| (-em(u.position), em(u.thickness))),
                    )
                });
        let baseline = (height - (up + down) * size) / 2.0 + up * size;
        let runs = smallvec::smallvec![Run {
            from: 0,
            size: styles[0].size,
            make: styles[0].make
        }];
        let line = Line {
            clusters: Vec::with_capacity(text.len()),
            glyphs: Vec::with_capacity(text.len()),
            runs,
            end: text.len() as u32,
            rtl: false,
            mixed: false,
            height,
            baseline,
            cap: cap * size,
            under: (under.0 * size, under.1 * size),
            min: 0.0,
            width: 0.0,
            spaces: 0.0,
        };
        let hard = styles.iter().any(|s| {
            !s.make.features.is_empty() && {
                let f = font::first(s.font);
                cx.cut(f, s.make, || font::data(f)).is_some_and(|c| c.hard)
            }
        });
        let (font, make, size, gaps) = (styles[0].font, styles[0].make, styles[0].size, styles[0].gaps);
        let mut s = Setter {
            cx,
            text,
            line,
            soon: false,
            styles: &styles,
            on: 0,
            font,
            make,
            size,
            gaps,
            last: None,
        };
        // Emoji may hold characters that would need shaping anywhere else.
        let mut plain = 0;
        let full = hard
            || text.char_indices().any(|(i, c)| {
                if i >= plain {
                    plain = i + emoji(&text[i..])
                }
                i >= plain && needs_shaper(c)
            });
        match if full { font::shaper() } else { Some(false) } {
            Some(true) => s.full(),
            // Better than nothing if the shaper can't be had.
            Some(false) => s.simple(),
            None => {
                // Asks for the fonts at the same time, and keeps some room.
                s.simple();
                s.soon = true;
                s.line.clusters.iter_mut().for_each(|c| c.glyphs = 0);
                s.line.glyphs.clear();
            }
        }
        *pending |= s.soon;
        s.line
    });
    let (mut word, mut soft) = (0.0, false);
    for c in &line.clusters {
        // Room for the hyphen.
        if c.kind == Kind::Breaks && soft {
            line.min = line.min.max(word + line.runs[0].size * 0.35)
        }
        soft = c.kind == Kind::Soft;
        match c.kind {
            Kind::Space | Kind::Newline => {
                line.spaces += c.advance;
                continue;
            }
            Kind::Breaks => (word, line.width, line.spaces) = (0.0, line.width + line.spaces, 0.0),
            Kind::Joined | Kind::Soft => {}
        }
        word += line.spaces + c.advance;
        line.width += line.spaces + c.advance;
        line.spaces = 0.0;
        line.min = line.min.max(word);
    }
    line
}

impl Shaped {
    /// Breaks into lines no wider than `width`, where there's somewhere to break.
    pub fn broken(&self, width: f32) -> Shaped {
        self.set(width, Set::default())
    }
    /// The same, laid out in whichever way.
    pub fn set(&self, width: f32, how: Set) -> Shaped {
        let mut s = self.clone();
        s.breaks(width, how);
        s
    }
    /// Cuts lines off after so many, with an ellipsis in the text's own style.
    pub(crate) fn with_dots(mut self, style: TextStyle) -> Shaped {
        if self.tails.is_none() {
            self.tails = Some(tails(style))
        }
        self
    }
    /// As tall as its capitals: nothing above those on the first line, or below the baseline of the last.
    pub(crate) fn trimmed(mut self) -> Shaped {
        let l = self.first();
        let (above, below) = (l.baseline - l.cap, l.height - l.baseline);
        (self.above, self.height) = (above, self.height - above - below);
        self
    }
    /// Along a path instead of straight on.
    pub(crate) fn along(mut self, t: Rc<Track>) -> Shaped {
        self.height = t.h;
        self.track = Some(t);
        self
    }
    pub fn curved(&self) -> bool {
        self.track.is_some()
    }
    /// How far below the baseline an underline goes, and how thick it is.
    pub(crate) fn under(&self) -> (f32, f32) {
        self.first().under
    }
    /// Where part of the text is: each stretch's left end, width and baseline.
    pub(crate) fn stretches(&self, part: Range<usize>) -> Vec<(f32, f32, f32)> {
        let mut out: Vec<(f32, f32, f32)> = Vec::new();
        for (row, (_, _, y)) in self.rows.iter().zip(self.lines()) {
            let p = &self.paras[row.para as usize];
            let words = p.line.words(row.from as usize..row.to as usize);
            self.across(*row, |i, x| {
                let c = p.line.clusters[i];
                if i >= words || !part.contains(&((p.at + c.at) as usize)) {
                    return;
                }
                let w = c.advance + if c.kind == Kind::Space { row.gap } else { 0.0 };
                match out.last_mut() {
                    Some(l) if l.2 == y && (l.0 + l.1 - x).abs() < 0.0025 => l.1 += w,
                    _ => out.push((x, w, y)),
                }
            })
        }
        out
    }
    /// Whether lines hang from the right, and so need to know how wide the box is.
    pub fn rtl(&self) -> bool {
        self.first().rtl
    }
    fn first(&self) -> &Line {
        &self.paras[0].line
    }

    fn breaks(&mut self, width: f32, how: Set) {
        self.rows.clear();
        let hyphen = self.tails.as_ref().map_or(0.0, |t| t[0].width);
        for (para, p) in self.paras.iter().enumerate() {
            let l = &*p.line;
            let row = Row {
                para: para as u32,
                from: 0,
                to: l.clusters.len() as u32,
                width: l.width,
                x: 0.0,
                gap: 0.0,
                tail: Tail::None,
            };
            let from = self.rows.len();
            if l.width <= width + 0.0025 || how.wrap == Wrap::Off {
                self.rows.push(row)
            } else if how.wrap == Wrap::Pretty && !how.anywhere {
                l.pretty(width, hyphen, row, &mut self.rows)
            } else {
                l.greedy(width, hyphen, how.anywhere, row, &mut self.rows)
            }
            let lines = self.rows.len() - from;
            if how.wrap == Wrap::Balance && (2..=12).contains(&lines) {
                // The narrowest that takes no more lines.
                let (mut lo, mut hi, mut rows) = (l.min.max(l.width / lines as f32).min(width), width, SmallVec::new());
                while hi - lo > 0.25 {
                    let mid = (lo + hi) / 2.0;
                    rows.clear();
                    l.greedy(mid, hyphen, how.anywhere, row, &mut rows);
                    if rows.len() > lines { lo = mid } else { hi = mid }
                }
                self.rows.truncate(from);
                l.greedy(hi, hyphen, how.anywhere, row, &mut self.rows);
            }
        }
        if how.lines > 0
            && let Some(tails) = &self.tails
        {
            let more = self.rows.len() > how.lines;
            self.rows.truncate(how.lines);
            if let Some(r) = self.rows.last_mut()
                && (more || r.width > width + 0.0025)
            {
                let l = &*self.paras[r.para as usize].line;
                let (mut x, mut to, mut end) = (0.0, r.from, 0.0);
                for (i, c) in l.clusters.iter().enumerate().skip(r.from as usize) {
                    if c.kind == Kind::Newline || x + c.advance + tails[1].width > width {
                        break;
                    }
                    x += c.advance;
                    if c.kind != Kind::Space {
                        (to, end) = (i as u32 + 1, x)
                    }
                }
                (r.to, r.width, r.tail) = (to, end + tails[1].width, Tail::Dots);
            }
        }
        for i in 0..self.rows.len() {
            let (last, r) = (
                self.rows.get(i + 1).is_none_or(|n| n.para != self.rows[i].para),
                &mut self.rows[i],
            );
            let l = &*self.paras[r.para as usize].line;
            if how.align == Align::Stretch && !last && width.is_finite() {
                let spaces = l.clusters[r.from as usize..l.words(r.from as usize..r.to as usize)]
                    .iter()
                    .filter(|c| c.kind == Kind::Space)
                    .count();
                if spaces > 0 {
                    r.gap = ((width - r.width) / spaces as f32).max(0.0);
                    r.width = width.max(r.width)
                }
            }
            let spare = width - r.width;
            r.x = match how.align {
                _ if !width.is_finite() => {
                    if l.rtl {
                        l.spaces
                    } else {
                        0.0
                    }
                }
                Align::Center => (spare / 2.0).max(0.0),
                a if (a == Align::End) != l.rtl => spare,
                _ => 0.0,
            };
        }
        self.height = self.line_height() * self.rows.len() as f32;
    }

    /// Each line's left end, width and baseline.
    pub fn lines(&self) -> impl Iterator<Item = (f32, f32, f32)> {
        self.rows.iter().enumerate().map(|(i, r)| {
            (
                r.x,
                r.width,
                i as f32 * self.line_height() + self.first().baseline - self.above,
            )
        })
    }
    pub fn line_height(&self) -> f32 {
        self.first().height
    }
    /// How far letters may stick out of their lines, which can be much closer together than the letters are tall.
    pub(crate) fn overhang(&self) -> f32 {
        let (line, size) = (
            self.line_height(),
            self.paras
                .iter()
                .flat_map(|p| &p.line.runs)
                .map(|r| r.size)
                .fold(0.0, f32::max),
        );
        1.0 + if self.curved() {
            line.max(size)
        } else {
            line.max(size) * 0.25
        } + ((size * 1.2 - line) / 2.0).max(0.0)
    }
    pub(crate) fn ascent(&self) -> f32 {
        self.first().baseline
    }
    pub fn width(&self) -> f32 {
        if let Some(t) = &self.track {
            return t.w;
        }
        self.rows.iter().map(|r| r.x + r.width).fold(0.0, f32::max)
    }

    /// From where to where one line of text differs from another, if that's simple to tell. `alike` says whether what's at an offset
    /// has the same colour in both.
    pub(crate) fn apart(&self, o: &Shaped, alike: impl Fn(usize) -> bool) -> Option<(f32, f32)> {
        let one = |s: &Shaped| {
            s.rows.len() == 1
                && s.paras.len() == 1
                && s.track.is_none()
                && s.rows[0].tail == Tail::None
                && !s.paras[0].line.rtl
                && !s.paras[0].line.mixed
        };
        let place = |s: &Shaped| {
            (
                s.height,
                s.above,
                s.line_height(),
                s.ascent(),
                s.rows[0].x,
                s.rows[0].from,
                s.rows[0].gap,
            )
        };
        if !one(self) || !one(o) || place(self) != place(o) {
            return None;
        }
        let (a, b, row) = (&*self.paras[0].line, &*o.paras[0].line, self.rows[0]);
        let same = |i: usize| {
            let (c, d) = (a.clusters[i], b.clusters[i]);
            (c.at, c.advance, c.font, c.kind == Kind::Space) == (d.at, d.advance, d.font, d.kind == Kind::Space)
                && (a.run(i).size, a.run(i).make) == (b.run(i).size, b.run(i).make)
                && alike(c.at as usize)
                && a.glyphs(i)
                    .iter()
                    .map(|g| (g.id, g.x, g.y))
                    .eq(b.glyphs(i).iter().map(|g| (g.id, g.x, g.y)))
        };
        let (mut x, mut found) = (row.x, None);
        for i in row.from as usize..row.to.min(o.rows[0].to) as usize {
            let next = x
                + a.clusters[i].advance
                + if a.clusters[i].kind == Kind::Space {
                    row.gap
                } else {
                    0.0
                };
            if !same(i) {
                let from = found.map_or(x, |f: (f32, f32)| f.0);
                // What comes after a letter of another width has moved.
                if a.clusters[i].advance != b.clusters[i].advance {
                    return Some((from, self.width().max(o.width())));
                }
                found = Some((from, next))
            }
            x = next
        }
        if row.to != o.rows[0].to {
            return Some((found.map_or(x, |f| f.0), self.width().max(o.width())));
        }
        found
    }

    /// A line's clusters from left to right, with where each starts.
    fn across(&self, row: Row, mut f: impl FnMut(usize, f32)) {
        let line = &*self.paras[row.para as usize].line;
        let cs = &line.clusters;
        // Whatever's at the end is on the left if that's where lines end.
        let mut x = row.x
            + if line.rtl {
                self.tail(row).map_or(0.0, |t| t.width)
            } else {
                0.0
            };
        let mut place = |i: usize, x: &mut f32| {
            f(i, *x);
            *x += cs[i].advance + if cs[i].kind == Kind::Space { row.gap } else { 0.0 }
        };
        let range = row.from as usize..row.to as usize;
        if !line.mixed {
            return range.for_each(|i| place(i, &mut x));
        }
        // Runs of each direction turn round, innermost first. Spaces at the end follow the line itself.
        let base = line.rtl as u8;
        let words = line.words(range.clone());
        let level = |i: usize| if i < words { cs[i].level } else { base };
        let mut order: Vec<usize> = range.collect();
        for l in (1..=order.iter().map(|i| level(*i)).max().unwrap_or(0)).rev() {
            order
                .chunk_by_mut(|a, b| (level(*a) >= l) == (level(*b) >= l))
                .filter(|r| level(r[0]) >= l)
                .for_each(<[usize]>::reverse);
        }
        // Spaces at the end hang off the left, clear of the words.
        if base == 1 {
            x -= (words..row.to as usize).map(|i| cs[i].advance).sum::<f32>()
        }
        order.into_iter().for_each(|i| place(i, &mut x))
    }

    fn tail(&self, row: Row) -> Option<&Line> {
        match row.tail {
            Tail::None => None,
            t => self.tails.as_ref().map(|l| &l[(t == Tail::Dots) as usize]),
        }
    }

    pub fn glyphs(&self, f: impl FnMut(Placed)) {
        self.glyphs_in(0.0..self.height, f)
    }
    /// Those on the lines that reach into a stretch of its height, with a line to spare for tall letters.
    pub fn glyphs_in(&self, y: Range<f32>, mut f: impl FnMut(Placed)) {
        let row = |y: f32| ((y + self.above) / self.line_height()).max(0.0) as usize;
        let on = if self.track.is_some() {
            0..self.rows.len()
        } else {
            row(y.start).saturating_sub(1)..(row(y.end) + 2).min(self.rows.len())
        };
        for (row, (left, width, y)) in self.rows.iter().zip(self.lines()).take(on.end).skip(on.start) {
            let p = &self.paras[row.para as usize];
            let mut put = |l: &Line, i: usize, x: f32, at: usize| {
                let (c, run) = (l.clusters[i], l.run(i));
                if l.glyphs(i).is_empty() {
                    return;
                }
                let (x, y, turn) = match &self.track {
                    None => (x, y, 0.0),
                    Some(t) => match t.place(x - left, c.advance, width) {
                        Some(at) => at,
                        None => return,
                    },
                };
                let (sin, cos) = if turn == 0.0 { (0.0, 1.0) } else { libm::sincosf(turn) };
                for g in l.glyphs(i) {
                    f(Placed {
                        font: c.font,
                        make: run.make,
                        id: g.id,
                        size: run.size,
                        x: x + g.x * cos - g.y * sin,
                        y: y + g.x * sin + g.y * cos,
                        turn,
                        at,
                    })
                }
            };
            self.across(*row, |i, x| put(&p.line, i, x, (p.at + p.line.clusters[i].at) as usize));
            if let Some(t) = self.tail(*row) {
                let last = p
                    .line
                    .clusters
                    .get((row.to as usize).saturating_sub(1))
                    .map_or(p.at, |c| p.at + c.at) as usize;
                put(t, 0, if p.line.rtl { left } else { left + width - t.width }, last)
            }
        }
    }

    // What follows is for text fields.

    pub fn end(&self) -> usize {
        self.paras.last().map_or(0, |p| (p.at + p.line.end) as usize)
    }
    /// The paragraph an offset is in, and which of its clusters, or how many there are at the end.
    fn cluster(&self, at: usize) -> (usize, usize) {
        let p = self.paras.partition_point(|p| p.at as usize <= at).max(1) - 1;
        let (l, at) = (&self.paras[p].line, at as u32 - self.paras[p].at);
        (
            p,
            if at >= l.end {
                l.clusters.len()
            } else {
                l.clusters.partition_point(|c| c.at <= at).saturating_sub(1)
            },
        )
    }
    fn offset(&self, para: usize, i: usize) -> usize {
        let p = &self.paras[para];
        (p.at + p.line.clusters.get(i).map_or(p.line.end, |c| c.at)) as usize
    }

    /// How wide it is with the spaces its lines end in, where the caret can go.
    pub(crate) fn reach(&self) -> f32 {
        self.paras
            .iter()
            .map(|p| p.line.width + p.line.spaces)
            .fold(0.0, f32::max)
    }
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
    /// The row the caret is on, `at` bytes in.
    pub fn row_of(&self, at: usize) -> usize {
        let (p, i) = self.cluster(at);
        self.rows
            .partition_point(|r| (r.para as usize, r.from as usize) <= (p, i))
            .max(1)
            - 1
    }
    /// Which row is at a height.
    pub fn row_at(&self, y: f32) -> usize {
        ((y / self.line_height()).max(0.0) as usize).min(self.rows.len() - 1)
    }
    /// Where the caret can stand on a row: from the start to before the newline or the space it wrapped at.
    pub fn row_range(&self, row: usize) -> Range<usize> {
        let r = self.rows[row];
        self.offset(r.para as usize, r.from as usize)
            ..self.offset(
                r.para as usize,
                if row + 1 < self.rows.len() {
                    (r.to as usize - 1).max(r.from as usize)
                } else {
                    r.to as usize
                },
            )
    }
    /// Where the caret stands on its row, `at` bytes in.
    pub fn x_of(&self, at: usize) -> f32 {
        let ((p, i), row) = (self.cluster(at), self.rows[self.row_of(at)]);
        let cs = &self.paras[p].line.clusters;
        // The end is the far side of the last cluster.
        let (of, after) = if i == cs.len() {
            (i.wrapping_sub(1), true)
        } else {
            (i, false)
        };
        let mut out = 0.0;
        self.across(row, |j, x| {
            if j == of {
                out = if after == (cs[j].level % 2 == 0) {
                    x + cs[j].advance
                } else {
                    x
                }
            }
        });
        out
    }
    /// The offset nearest a point along a row.
    pub fn at_x(&self, row: usize, at: f32) -> usize {
        let r = self.rows[row];
        let cs = &self.paras[r.para as usize].line.clusters;
        // Past the end of a row is the start of the next, unless there is none.
        let last = if row + 1 < self.rows.len() {
            r.to as usize - 1
        } else {
            r.to as usize
        };
        let mut best = (f32::INFINITY, r.from as usize);
        self.across(r, |i, x| {
            let (left, right) = if cs[i].level % 2 == 0 { (i, i + 1) } else { (i + 1, i) };
            for (x, i) in [(x, left), (x + cs[i].advance, right)] {
                if i <= last && (x - at).abs() < best.0 {
                    best = ((x - at).abs(), i)
                }
            }
        });
        self.offset(r.para as usize, best.1)
    }
    /// One step along: to the right or left as seen, or on or back as read.
    pub fn step(&self, at: usize, right: bool, seen: bool) -> usize {
        let (p, i) = self.cluster(at);
        let cs = &self.paras[p].line.clusters;
        let turned = seen
            && cs
                .get(i.min(cs.len().saturating_sub(1)))
                .is_some_and(|c| c.level % 2 == 1);
        if right != turned {
            self.offset(p, i + 1)
        } else if i > 0 {
            self.offset(p, i - 1)
        } else if p > 0 {
            self.offset(p - 1, self.paras[p - 1].line.clusters.len() - 1)
        } else {
            0
        }
    }
}

/// Characters of one sort make a word.
fn sort(c: char) -> u8 {
    match c as u32 {
        0x3041..=0x309f => 2,
        0x30a0..=0x30ff => 3,
        0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff => 4,
        _ if is_space(c) => 0,
        _ if c.is_alphanumeric() || c == '_' || is_mark(c) => 1,
        _ => 5,
    }
}
/// The next end of a word, or the last start of one.
pub fn word_from(text: &str, at: usize, on: bool) -> usize {
    let mut cs: Vec<(usize, char)> = if on {
        text[at..]
            .char_indices()
            .map(|(i, c)| (at + i + c.len_utf8(), c))
            .collect()
    } else {
        text[..at].char_indices().rev().collect()
    };
    cs.dedup_by_key(|c| c.0);
    let start = cs.iter().position(|c| !matches!(sort(c.1), 0 | 5));
    let Some(start) = start else {
        return if on { text.len() } else { 0 };
    };
    cs[start..]
        .iter()
        .take_while(|c| sort(c.1) == sort(cs[start].1))
        .last()
        .map_or(at, |c| c.0)
}
/// The word, gap or punctuation around an offset.
pub fn word_around(text: &str, at: usize) -> Range<usize> {
    let Some(kind) = text[at..].chars().next().or_else(|| text.chars().next_back()).map(sort) else {
        return 0..0;
    };
    let from = text[..at]
        .char_indices()
        .rev()
        .take_while(|c| sort(c.1) == kind)
        .last()
        .map_or(at, |c| c.0);
    let to = text[at..]
        .char_indices()
        .find(|c| sort(c.1) != kind)
        .map_or(text.len(), |c| at + c.0);
    from..to
}

fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n' | '\u{a0}' | '\u{202f}' | '\u{2007}')
}
/// Invisible by design.
fn is_ignorable(c: char) -> bool {
    matches!(c as u32, 0xad | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..=0xe0fff)
        || (c.is_control() && c != '\n' && c != '\t')
}
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x483..=0x489 | 0x591..=0x5bd | 0x5bf..=0x5c7 | 0x610..=0x61a | 0x64b..=0x65f | 0x670 | 0x6d6..=0x6ed | 0x8d3..=0x8ff | 0xe31 | 0xe34..=0xe3a | 0xe47..=0xe4e | 0xeb1 | 0xeb4..=0xebc | 0xec8..=0xece | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0x2de0..=0x2dff | 0x3099..=0x309a | 0xfe20..=0xfe2f)
}
fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0x20000..=0x3ffff)
}
/// Whether glyphs side by side won't do.
fn needs_shaper(c: char) -> bool {
    let u = c as u32;
    is_mark(c)
        || !matches!(u, 0..=0x52f | 0x1c80..=0x1c8a | 0x1d00..=0x1fff | 0x2000..=0x3098 | 0x309b..=0xa4cf | 0xa640..=0xa7ff | 0xac00..=0xd7a3 | 0xe000..=0xfb06 | 0xfe00..=0xfe6f | 0xfeff..=0xffff | 0x1d400..=0x1d7ff | 0x1f000..=0x1fbff | 0x20000..=0x3ffff | 0xe0000..=0xe0fff)
        || matches!(u, 0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
}

/// Whether a line may end between two characters: the parts of Unicode's rules that everyday text needs.
fn can_break(before: Option<char>, a: char, b: char) -> bool {
    if is_space(a) {
        return !is_space(b);
    }
    if matches!(a, '\n' | '\u{200b}' | SOFT) {
        return true;
    }
    if is_ignorable(a)
        || is_ignorable(b)
        || is_mark(b)
        || matches!(a, '\u{a0}' | '\u{202f}')
        || matches!(b, '\u{a0}' | '\u{202f}')
    {
        return false;
    }
    // After a hyphen or slash inside a word, but not in `-5` or `1/2`.
    if matches!(a, '-' | '/' | '\u{2010}' | '\u{2013}' | '\u{2014}') {
        return before.is_some_and(|c| c.is_alphanumeric()) && b.is_alphabetic();
    }
    let opens = |c: char| {
        matches!(
            c,
            '(' | '[' | '{' | '“' | '‘' | '「' | '『' | '（' | '［' | '｛' | '〈' | '《' | '【' | '〔'
        )
    };
    // Small kana, closing brackets and stops don't start a line.
    let clings = |c: char| {
        matches!(
            c,
            ')' | ']'
                | '}'
                | '”'
                | '’'
                | '」'
                | '』'
                | '）'
                | '］'
                | '｝'
                | '〉'
                | '》'
                | '】'
                | '〕'
                | '、'
                | '。'
                | '，'
                | '．'
                | '・'
                | '：'
                | '；'
                | '？'
                | '！'
                | '!'
                | '?'
                | ','
                | '.'
                | ':'
                | ';'
                | '%'
                | '％'
                | '…'
                | 'ー'
                | '々'
                | 'ゝ'
                | 'ゞ'
                | 'ヽ'
                | 'ヾ'
                | 'ぁ'
                | 'ぃ'
                | 'ぅ'
                | 'ぇ'
                | 'ぉ'
                | 'っ'
                | 'ゃ'
                | 'ゅ'
                | 'ょ'
                | 'ゎ'
                | 'ァ'
                | 'ィ'
                | 'ゥ'
                | 'ェ'
                | 'ォ'
                | 'ッ'
                | 'ャ'
                | 'ュ'
                | 'ョ'
                | 'ヮ'
                | 'ヵ'
                | 'ヶ'
        )
    };
    // Thai and Lao need a dictionary to find words. Without one, a break anywhere beats running off the edge.
    let free = |c: char| is_wide(c) || is_emoji(c) || matches!(c, '\u{e01}'..='\u{e46}' | '\u{e81}'..='\u{ec6}');
    (free(a) || free(b)) && !opens(a) && !matches!(a, '\u{e40}'..='\u{e44}' | '\u{ec0}'..='\u{ec4}') && !clings(b)
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x231a..=0x231b | 0x23e9..=0x23ec | 0x23f0 | 0x23f3 | 0x25fd..=0x25fe | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267f | 0x2693 | 0x26a1 | 0x26aa..=0x26ab | 0x26bd..=0x26be | 0x26c4..=0x26c5 | 0x26ce | 0x26d4 | 0x26ea
        | 0x26f2..=0x26f3 | 0x26f5 | 0x26fa | 0x26fd | 0x2705 | 0x270a..=0x270b | 0x2728 | 0x274c | 0x274e | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27b0 | 0x27bf | 0x2b1b..=0x2b1c | 0x2b50 | 0x2b55
        | 0x1f004 | 0x1f0cf | 0x1f18e | 0x1f191..=0x1f19a | 0x1f1e6..=0x1f1ff | 0x1f201 | 0x1f21a | 0x1f22f | 0x1f232..=0x1f236 | 0x1f238..=0x1f23a | 0x1f250..=0x1f251 | 0x1f300..=0x1f64f | 0x1f680..=0x1f6ff | 0x1f7e0..=0x1f7eb | 0x1f7f0 | 0x1f90c..=0x1f9ff | 0x1fa70..=0x1faff)
}
/// How many bytes of `s` are one emoji: families, flags, skin tones and keycaps are several characters.
fn emoji(s: &str) -> usize {
    let mut rest = s.chars();
    let Some(first) = rest.next() else { return 0 };
    let next = rest.clone().next();
    if first.is_ascii() {
        let mut r = rest;
        if !matches!(first, '0'..='9' | '#' | '*') {
            return 0;
        }
        if next == Some('\u{fe0f}') {
            r.next();
        }
        return if r.next() == Some('\u{20e3}') {
            s.len() - r.as_str().len()
        } else {
            0
        };
    }
    if next == Some('\u{fe0e}') || !(is_emoji(first) || next == Some('\u{fe0f}')) {
        return 0;
    }
    let flag = |c: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c);
    if flag(first) {
        return if next.is_some_and(flag) { 8 } else { 4 };
    }
    loop {
        let mut r = rest.clone();
        match r.next() {
            Some('\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}') => {}
            Some('\u{200d}') if r.next().is_some_and(|c| !c.is_ascii()) => {}
            _ => return s.len() - rest.as_str().len(),
        }
        rest = r;
    }
}

impl Line {
    /// Where the spaces that a row ends in begin.
    fn words(&self, row: Range<usize>) -> usize {
        row.clone()
            .rev()
            .find(|i| !matches!(self.clusters[*i].kind, Kind::Space | Kind::Newline))
            .map_or(row.start, |i| i + 1)
    }
    fn soft(&self, before: u32) -> bool {
        before
            .checked_sub(1)
            .is_some_and(|i| self.clusters[i as usize].kind == Kind::Soft)
    }

    /// As much on each line as fits.
    fn greedy(&self, width: f32, hyphen: f32, anywhere: bool, mut row: Row, rows: &mut SmallVec<[Row; 1]>) {
        // Where the line could end, how wide it would be, and how far along the next would start.
        let (mut x, mut spaces, mut chance, mut roomy) = (0.0f32, 0.0f32, None, false);
        for (i, c) in self.clusters.iter().enumerate() {
            let i = i as u32;
            // Spaces hang off the end rather than starting a line.
            if matches!(c.kind, Kind::Space | Kind::Newline) {
                spaces += c.advance;
                continue;
            }
            if i > row.from && (c.kind == Kind::Breaks || anywhere && !roomy) {
                let soft = self.soft(i);
                if !soft || chance.is_none() || x + hyphen <= width + 0.0025 {
                    chance = Some((
                        i,
                        x + if soft { hyphen } else { 0.0 },
                        x + spaces,
                        if soft { Tail::Hyphen } else { Tail::None },
                    ))
                }
            }
            roomy |= c.kind == Kind::Breaks && i > row.from;
            x += spaces + c.advance;
            spaces = 0.0;
            if x > width + 0.0025
                && let Some((at, width, start, tail)) = chance.take()
            {
                rows.push(Row {
                    to: at,
                    width,
                    tail,
                    ..row
                });
                row.from = at;
                x -= start;
                roomy = false;
            }
        }
        rows.push(Row { width: x, ..row });
    }

    /// Whichever breaks leave the least ragged edge over all, with no short last line if that can be helped. After Knuth and Plass.
    fn pretty(&self, width: f32, hyphen: f32, row: Row, rows: &mut SmallVec<[Row; 1]>) {
        struct Word {
            at: u32,
            from: f32,
            to: f32,
            soft: bool,
            cost: f32,
            start: usize,
        }
        let (mut words, mut x): (Vec<Word>, f32) = (Vec::new(), 0.0);
        for (i, c) in self.clusters.iter().enumerate() {
            if c.kind == Kind::Breaks || words.is_empty() {
                let soft = self.soft(i as u32);
                if let Some(w) = words.last_mut() {
                    w.soft = soft
                }
                words.push(Word {
                    at: i as u32,
                    from: x,
                    to: x,
                    soft: false,
                    cost: f32::INFINITY,
                    start: 0,
                })
            }
            x += c.advance;
            if !matches!(c.kind, Kind::Space | Kind::Newline) {
                words.last_mut().expect("a letter is in a word").to = x
            }
        }
        for j in 0..words.len() {
            for i in (0..=j).rev() {
                let w = words[j].to - words[i].from + if words[j].soft { hyphen } else { 0.0 };
                if w > width + 0.0025 && i < j {
                    break;
                }
                let slack = (1.0 - w / width).max(0.0);
                let last = j + 1 == words.len();
                let cost = if last {
                    if slack > 0.67 { 0.3 } else { 0.0 }
                } else {
                    slack * slack + if words[j].soft { 0.05 } else { 0.0 }
                };
                let cost = cost + if i > 0 { words[i - 1].cost } else { 0.0 };
                if cost < words[j].cost {
                    (words[j].cost, words[j].start) = (cost, i)
                }
            }
        }
        let from = rows.len();
        let mut j = words.len();
        while j > 0 {
            let (w, i) = (&words[j - 1], words[j - 1].start);
            rows.push(Row {
                from: words[i].at,
                to: words.get(j).map_or(row.to, |n| n.at),
                width: w.to - words[i].from + if w.soft { hyphen } else { 0.0 },
                tail: if w.soft { Tail::Hyphen } else { Tail::None },
                ..row
            });
            j = i;
        }
        rows[from..].reverse();
    }

    /// The glyphs of one cluster.
    fn glyphs(&self, i: usize) -> &[Glyph] {
        &self.glyphs[self.glyphs_at(i)]
    }
    fn glyphs_at(&self, i: usize) -> Range<usize> {
        let to = self
            .clusters
            .get(i + 1)
            .map_or(self.glyphs.len(), |n| n.glyphs as usize);
        (self.clusters[i].glyphs as usize).min(to)..to
    }
    fn run(&self, i: usize) -> Run {
        if self.runs.len() == 1 {
            self.runs[0]
        } else {
            self.runs[self.runs.partition_point(|r| r.from as usize <= i).max(1) - 1]
        }
    }
}

/// Where a line may break, and which of those it does. With `true` or `false`, whether it does at all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wrap {
    Off,
    /** As much on each line as fits. */
    On,
    /** Lines of much the same length, for headings. */
    Balance,
    /** The least ragged, for text to read. */
    Pretty,
}
impl From<bool> for Wrap {
    fn from(on: bool) -> Self {
        if on { Wrap::On } else { Wrap::Off }
    }
}

/// How text fills its lines.
#[derive(Clone, Copy, PartialEq)]
pub struct Set {
    pub wrap: Wrap,
    /** `Stretch` justifies. */
    pub align: Align,
    /** The most lines there may be, or 0 for any number. */
    pub lines: usize,
    /** Whether words too long for a line break as well. */
    pub anywhere: bool,
}
impl Default for Set {
    fn default() -> Self {
        Set {
            wrap: Wrap::On,
            align: Align::Start,
            lines: 0,
            anywhere: false,
        }
    }
}

/// A circle for text to run around, clockwise from the left, with its middle `r + gap` from the corner. In units.
pub fn circle(r: f32, gap: f32) -> Str {
    let (from, mid) = (gap, r + gap);
    format!(
        "M{from} {mid} a{r} {r} 0 1 1 {} 0 a{r} {r} 0 1 1 {} 0",
        2.0 * r,
        -2.0 * r
    )
    .as_str()
    .into()
}
/// A bow for text to run along, `w` wide and as high in the middle as `rise`, or sagging if that's below zero.
pub fn bow(w: f32, rise: f32) -> Str {
    let r = (w * w / 4.0 + rise * rise) / (2.0 * rise.abs().max(0.0025));
    format!(
        "M0 {} A{r} {r} 0 0 {} {w} {}",
        rise.max(0.0),
        (rise > 0.0) as u8,
        rise.max(0.0)
    )
    .as_str()
    .into()
}

/// A path for text to stand on.
#[derive(PartialEq)]
#[cfg_attr(not(bare), derive(oi_ui_macros::Sent))]
pub(crate) struct Track {
    /** Each corner, and how far along it is. */
    points: Vec<(f32, f32, f32)>,
    closed: bool,
    from: f32,
    align: Align,
    pub w: f32,
    pub h: f32,
}
impl Track {
    /// `from` is how far along it starts, as a fraction. An SVG path, in units.
    pub fn new(d: &str, from: f32, align: Align) -> Track {
        /// Its curves are made of lines, short enough for something this much larger.
        const FINE: f32 = 4.0;
        let (mut points, mut long): (Vec<(f32, f32, f32)>, f32) = (Vec::new(), 0.0);
        for (a, b) in Path::svg(d, FINE).lines() {
            let (a, b) = ((a.0 / FINE, a.1 / FINE), (b.0 / FINE, b.1 / FINE));
            if points.is_empty() {
                points.push((a.0, a.1, 0.0))
            }
            long += libm::hypotf(b.0 - a.0, b.1 - a.1);
            points.push((b.0, b.1, long));
        }
        let most = |f: fn(&(f32, f32, f32)) -> f32| points.iter().map(f).fold(0.0, f32::max);
        let closed = points.len() > 2
            && libm::hypotf(
                points[0].0 - points[points.len() - 1].0,
                points[0].1 - points[points.len() - 1].1,
            ) < 0.125;
        Track {
            w: most(|p| p.0),
            h: most(|p| p.1),
            points,
            closed,
            from,
            align,
        }
    }
    fn long(&self) -> f32 {
        self.points.last().map_or(0.0, |p| p.2)
    }
    fn at(&self, s: f32) -> (f32, f32) {
        let i = self.points.partition_point(|p| p.2 < s).clamp(1, self.points.len() - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let t = (s - a.2) / (b.2 - a.2).max(1e-6);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }
    /// Where something `w` wide goes that starts `s` along `text`, and which way it's turned. `None` past the ends.
    fn place(&self, s: f32, w: f32, text: f32) -> Option<(f32, f32, f32)> {
        if self.points.len() < 2 {
            return None;
        }
        let long = self.long();
        let s = s
            + self.from * long
            + match self.align {
                Align::Center => (long - text) / 2.0,
                Align::End => long - text,
                _ => 0.0,
            };
        let round = |s: f32| {
            if self.closed {
                s - libm::floorf(s / long) * long
            } else {
                s
            }
        };
        if !self.closed && !(0.0..=long).contains(&(s + w / 2.0)) {
            return None;
        }
        let (a, b, (x, y)) = (
            self.at(round(s)),
            self.at(round(s + w.max(0.125))),
            self.at(round(s + w / 2.0)),
        );
        let turn = libm::atan2f(b.1 - a.1, b.0 - a.0);
        Some((x - libm::cosf(turn) * w / 2.0, y - libm::sinf(turn) * w / 2.0, turn))
    }
}

/// What's drawn of a glyph: all of it, a line this wide along its edge, or how far each pixel is inside.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Fill,
    Stroke(f32),
    Field,
}

/// Draws one glyph, `shift` pixels along and down.
pub fn draw(g: &Placed, px: f32, shift: (f32, f32), part: Part) -> Option<Picture> {
    CONTEXT.with(|c| {
        let cx = &mut *c.borrow_mut();
        if g.font == SYSTEM {
            let (s, system) = (cx.drawn.get(g.id as usize)?, BY_SYSTEM.with(Cell::get)?);
            let colored = emoji(s) > 0;
            if part != Part::Fill {
                return None;
            }
            let width = if colored { EMOJI } else { (system.advance)(s)? };
            let mut mask = (system.draw)(s, px, g.make.weight, width * px)?;
            if !colored {
                mask.data = mask.data.chunks(4).map(|p| p[3]).collect()
            }
            return Some(Picture {
                mask,
                colored,
                deep: 0.0,
            });
        }
        let cut = cx.cut(g.font, g.make, || font::data(g.font))?;
        let mut pen = Pen {
            path: Path::default(),
            k: px / cut.em,
            shift,
            lean: cut.lean,
            turn: libm::sincosf(g.turn),
        };
        cut.face.outline_glyph(GlyphId(g.id as u16), &mut pen)?;
        let (mask, deep) = match part {
            Part::Fill => (pen.path.fill()?, 0.0),
            Part::Stroke(w) => (pen.path.stroke(w)?, 0.0),
            Part::Field => pen.path.fill()?.field(),
        };
        Some(Picture {
            mask,
            colored: false,
            deep,
        })
    })
}

/// Fonts count up from the baseline, masks count down.
struct Pen {
    path: Path,
    k: f32,
    shift: (f32, f32),
    lean: f32,
    turn: (f32, f32),
}
impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let ((x, y), (sin, cos)) = (((x + y * self.lean) * self.k, -y * self.k), self.turn);
        (x * cos - y * sin + self.shift.0, x * sin + y * cos + self.shift.1)
    }
}
impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let (c, p) = (self.at(a, b), self.at(x, y));
        self.path.quad_to(c, p)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(a, b), self.at(c, d), self.at(x, y));
        self.path.cubic_to(a, b, p)
    }
    fn close(&mut self) {
        self.path.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_is_only_set_once() {
        let style = TextStyle::default();
        let s = shape_unless(None, "Milk".into(), style).unwrap();
        assert!(shape_unless(Some(&s), "Milk".into(), style).is_none());
        assert!(shape_unless(Some(&s), "Bread".into(), style).is_some());
        assert!(
            shape_unless(
                Some(&s),
                "Milk".into(),
                TextStyle {
                    size: style.size + 1.0,
                    ..style
                }
            )
            .is_some()
        );
        // Its font may have come since.
        assert!(shape_unless(Some(&Shaped { pending: true, ..s }), "Milk".into(), style).is_some());
    }
}
