//! Text: finding glyphs, spacing them, breaking lines, and where the caret goes.
//!
//! Most text only needs each character's glyph, its width and some kerning, and gets that here. Letters
//! that join, stack or run right to left go to the full shaper (`oi-ui-shaper`), which the web only
//! fetches when some text needs it. Either way the result is the same: clusters, in reading order.
use crate::{Str, font::{self, Pick}, raster::{Mask, Path}, theme::TextStyle, window::{Live, Window}};
use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, vec::Vec};
use core::{cell::{Cell, RefCell}, ops::Range};
use smallvec::SmallVec;
use ttf_parser::{Face, GlyphId, Tag, gpos::{Device, PairAdjustment, PositioningSubtable, ValueRecord}, gsub::{LigatureSubstitution, SubstitutionSubtable}, opentype_layout::LayoutTable};

#[cfg(not(target_family = "wasm"))]
use oi_ui_shaper::{Glyph as Full, NO_FONT, Shaper};
#[cfg(target_family = "wasm")]
pub(crate) const NO_FONT: u16 = u16::MAX;
/// As `oi-ui-shaper` has it.
#[cfg(target_family = "wasm")]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Full { pub font: i32, pub id: i32, pub at: i32, pub level: i32, pub advance: i32, pub x: i32, pub y: i32 }

/// What the caret steps over: usually a character.
#[derive(Clone, Copy)]
struct Cluster { at: u32, advance: f32, glyphs: u32, font: u16, level: u8, kind: Kind }
#[derive(Clone, Copy, PartialEq)]
enum Kind { Joined, /** A line may break before this. */ Breaks, Space, Newline }
#[derive(Clone, Copy)]
struct Glyph { id: u32, x: f32, y: f32 }

struct Line { clusters: Vec<Cluster>, glyphs: Vec<Glyph>, end: u32, px: f32, weight: u16, rtl: bool, mixed: bool, height: f32, baseline: f32 }

#[derive(Clone, Copy, PartialEq)]
struct Row { from: u32, to: u32, width: f32, x: f32 }

/// Text ready to draw, before or after wrapping.
#[derive(Clone)]
pub struct Shaped { line: Rc<Line>, rows: SmallVec<[Row; 1]>, pub min: f32, pub max: f32, pub height: f32, /** Some of it is blank while its font is on the way. */ pub pending: bool }
impl PartialEq for Shaped { fn eq(&self, o: &Self) -> bool { Rc::ptr_eq(&self.line, &o.line) && self.rows == o.rows } }

/// A glyph where it's drawn, with `y` on the baseline.
pub struct Placed { pub font: u16, pub weight: u16, pub id: u32, pub px: f32, pub x: f32, pub y: f32 }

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
pub struct Picture { pub mask: Mask, pub colored: bool }
/// Emoji are this wide everywhere, whichever system draws them, so layout doesn't depend on it.
const EMOJI: f32 = 1.25;

/// A font at one weight.
struct Cut { face: Face<'static>, em: f32, kern: Vec<Vec<PairAdjustment<'static>>>, liga: Vec<LigatureSubstitution<'static>>, /** Glyph and width of each ASCII character. */ ascii: Box<[Option<(u16, u16)>; 128]> }
#[derive(Default)]
struct Context {
    cuts: BTreeMap<(u16, u16), Option<Cut>>,
    drawn: Vec<Str>,
    #[cfg(not(target_family = "wasm"))]
    shaper: Shaper,
    /// Fonts the shaper has been given.
    given: Vec<u16>,
}
local!(static CONTEXT: RefCell<Context> = RefCell::new(Context::default()));
local!(static BY_SYSTEM: Cell<Option<System>> = Cell::new(None));

pub fn use_system(s: System) { BY_SYSTEM.with(|k| k.set(Some(s))) }
/// Starts over, for a new list of fonts.
pub(crate) fn forget() { CONTEXT.with(|c| *c.borrow_mut() = Context::default()) }

/// Logical pixels in one unit of text size.
pub(crate) fn scale() -> f32 { Window::unit() * Live::text_scale() }

impl Cut {
    fn new(data: &'static [u8], weight: u16) -> Option<Cut> {
        let mut face = Face::parse(data, 0).ok()?;
        let _ = face.set_variation(Tag::from_bytes(b"wght"), weight as f32);
        let lookups = |t: LayoutTable<'static>, tag: &[u8; 4]| {
            let mut ix: Vec<u16> = t.features.into_iter().filter(|f| f.tag == Tag::from_bytes(tag)).flat_map(|f| f.lookup_indices.into_iter()).collect();
            ix.sort_unstable();
            ix.dedup();
            ix.into_iter().filter_map(move |i| t.lookups.get(i))
        };
        let kern = face.tables().gpos.map_or(Vec::new(), |t| lookups(t, b"kern").map(|l| l.subtables.into_iter().filter_map(|s| match s { PositioningSubtable::Pair(p) => Some(p), _ => None }).collect()).collect());
        let liga = face.tables().gsub.map_or(Vec::new(), |t| lookups(t, b"liga").flat_map(|l| l.subtables.into_iter()).filter_map(|s| match s { SubstitutionSubtable::Ligature(l) => Some(l), _ => None }).collect());
        Some(Cut { em: face.units_per_em() as f32, face, kern, liga, ascii: Box::new([None; 128]) })
    }
    fn glyph(&mut self, c: char) -> Option<(u16, u16)> {
        let of = |f: &Face| f.glyph_index(c).map(|g| (g.0, f.glyph_hor_advance(g).unwrap_or(0)));
        let Some(slot) = self.ascii.get_mut(c as usize) else { return of(&self.face) };
        if slot.is_none() { *slot = of(&self.face) }
        *slot
    }
    /// One glyph for several letters, like `ffi`: the glyph, and how many letters come after the first.
    fn ligature(&self, first: u16, rest: &str) -> Option<(u16, usize)> {
        self.liga.iter().find_map(|t| {
            let set = t.ligature_sets.get(t.coverage.get(GlyphId(first))?)?;
            set.into_iter().find(|l| { let mut cs = rest.chars(); l.components.into_iter().all(|g| cs.next().and_then(|c| self.face.glyph_index(c)) == Some(g)) }).map(|l| (l.glyph.0, l.components.len() as usize))
        })
    }
    fn kerning(&self, a: u16, b: u16) -> f32 {
        let (a, b) = (GlyphId(a), GlyphId(b));
        let by = |v: ValueRecord| v.x_advance as f32 + match v.x_advance_device {
            Some(Device::Variation(d)) => self.face.tables().gdef.and_then(|t| t.glyph_variation_delta(d.outer_index, d.inner_index, self.face.variation_coordinates())).unwrap_or(0.0),
            _ => 0.0,
        };
        // Within a lookup, the first table with something to say wins.
        let pair = |t: &PairAdjustment| match t {
            PairAdjustment::Format1 { coverage, sets } => sets.get(coverage.get(a)?)?.get(b).map(|v| by(v.0)),
            PairAdjustment::Format2 { coverage, classes, matrix } => { coverage.get(a)?; matrix.get((classes.0.get(a), classes.1.get(b))).map(|v| by(v.0)) }
        };
        self.kern.iter().filter_map(|tables| tables.iter().find_map(pair)).sum()
    }
}

impl Context {
    fn cut(&mut self, font: u16, weight: u16, data: impl FnOnce() -> &'static [u8]) -> Option<&mut Cut> {
        self.cuts.entry((font, weight)).or_insert_with(|| Cut::new(data(), weight)).as_mut()
    }
    fn pick(&mut self, c: char, weight: u16) -> Pick { font::pick(c, |ix, data| self.cut(ix, weight, || data).is_some_and(|k| k.glyph(c).is_some())) }

    /// Right to left or not, and the glyphs, from the full shaper.
    fn full(&mut self, text: &str, fonts: &[u16], weight: u16) -> (bool, Vec<Full>) {
        for &f in fonts.iter().filter(|f| **f != NO_FONT) {
            if self.given.contains(&f) { continue }
            self.given.push(f);
            #[cfg(not(target_family = "wasm"))]
            self.shaper.add(f as usize, font::data(f).to_vec());
            #[cfg(target_family = "wasm")]
            crate::web::shaper_font(f, font::data(f));
        }
        #[cfg(not(target_family = "wasm"))]
        return self.shaper.shape(text, fonts, weight as f32);
        #[cfg(target_family = "wasm")]
        crate::web::shape(text, fonts, weight as f32)
    }
}

/// Text as it's being put together.
struct Setter<'a> { cx: &'a mut Context, text: &'a str, line: Line, soon: bool, gaps: f32, /** Font and glyph just before, to kern against. */ last: Option<(u16, u16)> }

impl Setter<'_> {
    fn push(&mut self, at: usize, font: u16, level: u8, advance: f32) {
        let mut chars = self.text[..at].chars();
        let c = self.text[at..].chars().next().unwrap_or(' ');
        let kind = match (chars.next_back(), c) { (_, '\n') => Kind::Newline, _ if is_space(c) => Kind::Space, (Some(a), _) if can_break(chars.next_back(), a, c) => Kind::Breaks, _ => Kind::Joined };
        self.line.clusters.push(Cluster { at: at as u32, advance: advance + self.gaps, glyphs: self.line.glyphs.len() as u32, font, level, kind });
    }
    /// A character that's drawn on its own. Returns how many bytes it was.
    fn lone(&mut self, at: usize, level: u8, picked: Option<Pick>) -> usize {
        let c = self.text[at..].chars().next().unwrap();
        let (px, last) = (self.line.px, self.last.take());
        let emoji = emoji(&self.text[at..]);
        if emoji > 0 {
            self.push(at, SYSTEM, level, EMOJI * px);
            let id = self.drawn(&self.text[at..at + emoji]);
            self.line.glyphs.push(Glyph { id, x: 0.0, y: 0.0 });
            return emoji
        }
        if c == '\n' || is_ignorable(c) {
            let gaps = core::mem::take(&mut self.gaps);
            self.push(at, 0, level, 0.0);
            self.gaps = gaps;
            return c.len_utf8()
        }
        // Tabs and odd spaces are as wide as a space.
        let shown = if is_space(c) && c != '\u{3000}' { ' ' } else { c };
        let weight = self.line.weight;
        let picked = picked.unwrap_or_else(|| self.cx.pick(shown, weight));
        match picked {
            Pick::Font(f) => {
                let cut = self.cx.cut(f, weight, || font::data(f)).unwrap();
                let (id, advance) = cut.glyph(shown).unwrap_or_default();
                let em = px / cut.em;
                // Spaced-out letters don't join.
                let joined = if self.gaps == 0.0 && !cut.liga.is_empty() { cut.ligature(id, &self.text[at + c.len_utf8()..]) } else { None };
                let (id, advance, more) = joined.map_or((id, advance, 0), |(g, n)| (g, cut.face.glyph_hor_advance(GlyphId(g)).unwrap_or(0), n));
                if let Some((font, before)) = last && font == f && let Some(c) = self.line.clusters.last_mut() { c.advance += cut.kerning(before, id) * em }
                self.last = Some((f, id));
                let each = advance as f32 * em / (more + 1) as f32;
                self.push(at, f, level, each);
                self.line.glyphs.push(Glyph { id: id as u32, x: 0.0, y: 0.0 });
                // The caret still stops between the letters.
                let mut end = at + c.len_utf8();
                for c in self.text[end..].chars().take(more) { self.push(end, f, level, each); end += c.len_utf8() }
                return end - at
            }
            Pick::Soon => { self.soon = true; self.push(at, 0, level, if is_wide(c) { 1.0 } else { 0.55 } * px) }
            Pick::Nowhere => {
                let unit = &self.text[at..at + unit(&self.text[at..])];
                if let Some(w) = BY_SYSTEM.with(Cell::get).and_then(|s| (s.advance)(unit)) {
                    self.push(at, SYSTEM, level, w * px);
                    let id = self.drawn(unit);
                    self.line.glyphs.push(Glyph { id, x: 0.0, y: 0.0 });
                    return unit.len()
                } else {
                    // The first font's own idea of a missing character: a box.
                    let width = self.cx.cut(0, weight, || font::data(0)).map(|k| k.face.glyph_hor_advance(GlyphId(0)).unwrap_or(0) as f32 / k.em);
                    self.push(at, 0, level, width.unwrap_or(0.6) * px);
                    if width.is_some() { self.line.glyphs.push(Glyph { id: 0, x: 0.0, y: 0.0 }) }
                }
            }
        }
        c.len_utf8()
    }
    fn drawn(&mut self, s: &str) -> u32 {
        let all = &mut self.cx.drawn;
        all.iter().position(|d| **d == *s).unwrap_or_else(|| { all.push(s.into()); all.len() - 1 }) as u32
    }

    fn simple(&mut self) {
        let mut at = 0;
        while at < self.text.len() { at += self.lone(at, 0, None) }
    }
    fn full(&mut self) {
        let (weight, mut before, mut skip) = (self.line.weight, NO_FONT, 0);
        let fonts: Vec<u16> = self.text.char_indices().map(|(i, c)| {
            if i < skip { return NO_FONT }
            skip = i + emoji(&self.text[i..]);
            if skip > i || c == '\n' { return NO_FONT }
            // Marks go with the letter they sit on.
            if before != NO_FONT && (is_mark(c) || is_ignorable(c)) && (is_ignorable(c) || self.cx.cut(before, weight, || font::data(before)).is_some_and(|k| k.glyph(c).is_some())) { return before }
            before = match self.cx.pick(if is_space(c) { ' ' } else { c }, weight) { Pick::Font(f) => f, p => { self.soon |= matches!(p, Pick::Soon); NO_FONT } };
            before
        }).collect();
        let (rtl, glyphs) = self.cx.full(self.text, &fonts, weight);
        (self.line.rtl, self.line.mixed) = (rtl, glyphs.iter().any(|g| g.level > 0));
        let mut done = 0;
        for cluster in glyphs.chunk_by(|a, b| a.at == b.at) {
            let first = cluster[0];
            let (at, level) = (first.at as usize, first.level as u8);
            // The rest of an emoji.
            if at < done { continue }
            if first.font < 0 { done = at + self.lone(at, level, None); continue }
            let f = first.font as u16;
            let em = self.line.px / self.cx.cut(f, weight, || font::data(f)).map_or(1000.0, |k| k.em);
            let mut pen = 0;
            self.push(at, f, level, cluster.iter().map(|g| g.advance).sum::<i32>() as f32 * em);
            for g in cluster {
                self.line.glyphs.push(Glyph { id: g.id as u32, x: (pen + g.x) as f32 * em, y: -g.y as f32 * em });
                pen += g.advance;
            }
        }
    }
}

/// How much of the text's start the system has to draw in one go: a whole word where letters join.
fn unit(s: &str) -> usize {
    let first = s.chars().next().unwrap();
    // Thai and Lao only stack marks, and don't put spaces between words.
    let joins = needs_shaper(first) && !matches!(first, '\u{e00}'..='\u{eff}');
    s.char_indices().skip(1).find(|(_, c)| !(is_mark(*c) || is_ignorable(*c) && *c != '\n' || joins && needs_shaper(*c))).map_or(s.len(), |(i, _)| i)
}

pub fn shape(text: &str, style: TextStyle) -> Shaped {
    let scale = scale();
    let (px, height) = (style.size * scale, style.line * scale);
    let weight = libm::roundf(style.weight).clamp(1.0, 1000.0) as u16;
    let (line, pending) = CONTEXT.with(|c| {
        let cx = &mut *c.borrow_mut();
        let (up, down) = cx.cut(0, weight, || font::data(0)).map_or((1.069, 0.293), |k| (k.face.ascender() as f32 / k.em, -k.face.descender() as f32 / k.em));
        let baseline = (height - (up + down) * px) / 2.0 + up * px;
        let line = Line { clusters: Vec::with_capacity(text.len()), glyphs: Vec::with_capacity(text.len()), end: text.len() as u32, px, weight, rtl: false, mixed: false, height, baseline };
        let mut s = Setter { cx, text, line, soon: false, gaps: style.tracking * scale, last: None };
        // Emoji may hold characters that would need shaping anywhere else.
        let mut plain = 0;
        let full = text.char_indices().any(|(i, c)| { if i >= plain { plain = i + emoji(&text[i..]) } i >= plain && needs_shaper(c) });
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
        (s.line, s.soon)
    });
    if pending { font::watch() }
    let mut min = 0.0f32;
    let (mut word, mut spaces) = (0.0, 0.0);
    for c in &line.clusters {
        match c.kind { Kind::Space | Kind::Newline => { spaces += c.advance; continue } Kind::Breaks => (word, spaces) = (0.0, 0.0), Kind::Joined => {} }
        word += spaces + c.advance;
        spaces = 0.0;
        min = min.max(word);
    }
    let mut s = Shaped { rows: SmallVec::new(), min: libm::ceilf(min), max: 0.0, height, line: Rc::new(line), pending };
    s.breaks(f32::INFINITY);
    // Rounded up so a box sized from its text never wraps that text.
    s.max = libm::ceilf(s.rows.iter().map(|r| r.width).fold(0.0, f32::max).max(s.rows.last().map_or(0.0, |r| r.width) + spaces));
    s
}

impl Shaped {
    /// Breaks into lines no wider than `width`, where there's somewhere to break.
    pub fn broken(&self, width: f32) -> Shaped { let mut s = self.clone(); s.breaks(width); s }
    /// Whether lines hang from the right, and so need to know how wide the box is.
    pub fn rtl(&self) -> bool { self.line.rtl }

    fn breaks(&mut self, width: f32) {
        self.rows.clear();
        let cs = &self.line.clusters;
        let mut row = Row { from: 0, to: 0, width: 0.0, x: 0.0 };
        // Where the line could end, how wide it would be, and how far along the next would start.
        let (mut x, mut spaces, mut chance) = (0.0f32, 0.0f32, None);
        for (i, c) in cs.iter().enumerate() {
            let i = i as u32;
            match c.kind {
                Kind::Newline => {
                    self.rows.push(Row { to: i + 1, width: x, ..row });
                    row.from = i + 1;
                    (x, spaces, chance) = (0.0, 0.0, None);
                    continue
                }
                // Spaces hang off the end rather than starting a line.
                Kind::Space => { spaces += c.advance; continue }
                Kind::Breaks if i > row.from => chance = Some((i, x, x + spaces)),
                _ => {}
            }
            x += spaces + c.advance;
            spaces = 0.0;
            if x > width + 0.01 && let Some((at, w, start)) = chance.take() {
                self.rows.push(Row { to: at, width: w, ..row });
                row.from = at;
                x -= start;
            }
        }
        self.rows.push(Row { to: cs.len() as u32, width: x, ..row });
        if self.line.rtl { self.rows.iter_mut().for_each(|r| r.x = if width.is_finite() { width - r.width } else { spaces }) }
        self.height = self.line.height * self.rows.len() as f32;
    }

    /// Each line's left end, width and baseline.
    pub fn lines(&self) -> impl Iterator<Item = (f32, f32, f32)> { self.rows.iter().enumerate().map(|(i, r)| (r.x, r.width, i as f32 * self.line.height + self.line.baseline)) }
    pub fn line_height(&self) -> f32 { self.line.height }
    pub fn width(&self) -> f32 { self.rows.iter().map(|r| r.x + r.width).fold(0.0, f32::max) }

    /// A line's clusters from left to right, with where each starts.
    fn across(&self, row: Row, mut f: impl FnMut(usize, f32)) {
        let cs = &self.line.clusters;
        let mut x = row.x;
        let mut place = |i: usize, x: &mut f32| { f(i, *x); *x += cs[i].advance };
        let range = row.from as usize..row.to as usize;
        if !self.line.mixed { return range.for_each(|i| place(i, &mut x)) }
        // Runs of each direction turn round, innermost first. Spaces at the end follow the line itself.
        let base = self.line.rtl as u8;
        let words = range.clone().rev().find(|i| !matches!(cs[*i].kind, Kind::Space | Kind::Newline)).map_or(range.start, |i| i + 1);
        let level = |i: usize| if i < words { cs[i].level } else { base };
        let mut order: Vec<usize> = range.collect();
        for l in (1..=order.iter().map(|i| level(*i)).max().unwrap_or(0)).rev() {
            order.chunk_by_mut(|a, b| (level(*a) >= l) == (level(*b) >= l)).filter(|r| level(r[0]) >= l).for_each(<[usize]>::reverse);
        }
        // Spaces at the end hang off the left, clear of the words.
        if base == 1 { x -= (words..row.to as usize).map(|i| cs[i].advance).sum::<f32>() }
        order.into_iter().for_each(|i| place(i, &mut x))
    }

    pub fn glyphs(&self, mut f: impl FnMut(Placed)) {
        let l = &*self.line;
        for (row, (_, _, y)) in self.rows.iter().zip(self.lines()) {
            self.across(*row, |i, x| {
                let c = l.clusters[i];
                let to = l.clusters.get(i + 1).map_or(l.glyphs.len(), |n| n.glyphs as usize);
                for g in &l.glyphs[(c.glyphs as usize).min(to)..to] { f(Placed { font: c.font, weight: l.weight, id: g.id, px: l.px, x: x + g.x, y: y + g.y }) }
            })
        }
    }

    // What follows is for text fields, which are one line.

    pub fn end(&self) -> usize { self.line.end as usize }
    /// The cluster an offset is in, or how many there are at the end.
    fn cluster(&self, at: usize) -> usize { let n = self.line.clusters.partition_point(|c| c.at as usize <= at); if at >= self.end() { self.line.clusters.len() } else { n.saturating_sub(1) } }
    fn offset(&self, i: usize) -> usize { self.line.clusters.get(i).map_or(self.end(), |c| c.at as usize) }

    /// Where the caret stands, `at` bytes in.
    pub fn x_of(&self, at: usize) -> f32 {
        let (cs, i) = (&self.line.clusters, self.cluster(at));
        // The end is the far side of the last cluster.
        let (of, after) = if i == cs.len() { (i.wrapping_sub(1), true) } else { (i, false) };
        let mut out = 0.0;
        self.across(self.rows[0], |j, x| if j == of { out = if after == (cs[j].level % 2 == 0) { x + cs[j].advance } else { x } });
        out
    }
    /// The offset nearest a point.
    pub fn at_x(&self, at: f32) -> usize {
        let cs = &self.line.clusters;
        let mut best = (f32::INFINITY, 0);
        self.across(self.rows[0], |i, x| {
            let (left, right) = if cs[i].level % 2 == 0 { (i, i + 1) } else { (i + 1, i) };
            for (x, i) in [(x, left), (x + cs[i].advance, right)] { if (x - at).abs() < best.0 { best = ((x - at).abs(), i) } }
        });
        self.offset(best.1)
    }
    /// One step along: to the right or left as seen, or on or back as read.
    pub fn step(&self, at: usize, right: bool, seen: bool) -> usize {
        let (cs, i) = (&self.line.clusters, self.cluster(at));
        let turned = seen && cs.get(i.min(cs.len().saturating_sub(1))).is_some_and(|c| c.level % 2 == 1);
        self.offset(if right != turned { (i + 1).min(cs.len()) } else { i.saturating_sub(1) })
    }
}

/// Characters of one sort make a word.
fn sort(c: char) -> u8 {
    match c as u32 { 0x3041..=0x309f => 2, 0x30a0..=0x30ff => 3, 0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff => 4, _ if is_space(c) => 0, _ if c.is_alphanumeric() || c == '_' || is_mark(c) => 1, _ => 5 }
}
/// The next end of a word, or the last start of one.
pub fn word_from(text: &str, at: usize, on: bool) -> usize {
    let mut cs: Vec<(usize, char)> = if on { text[at..].char_indices().map(|(i, c)| (at + i + c.len_utf8(), c)).collect() } else { text[..at].char_indices().rev().collect() };
    cs.dedup_by_key(|c| c.0);
    let start = cs.iter().position(|c| !matches!(sort(c.1), 0 | 5));
    let Some(start) = start else { return if on { text.len() } else { 0 } };
    cs[start..].iter().take_while(|c| sort(c.1) == sort(cs[start].1)).last().map_or(at, |c| c.0)
}
/// The word, gap or punctuation around an offset.
pub fn word_around(text: &str, at: usize) -> Range<usize> {
    let Some(kind) = text[at..].chars().next().or_else(|| text.chars().next_back()).map(sort) else { return 0..0 };
    let from = text[..at].char_indices().rev().take_while(|c| sort(c.1) == kind).last().map_or(at, |c| c.0);
    let to = text[at..].char_indices().find(|c| sort(c.1) != kind).map_or(text.len(), |c| at + c.0);
    from..to
}

fn is_space(c: char) -> bool { c.is_whitespace() && !matches!(c, '\n' | '\u{a0}' | '\u{202f}' | '\u{2007}') }
/// Invisible by design.
fn is_ignorable(c: char) -> bool { matches!(c as u32, 0xad | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..=0xe0fff) || (c.is_control() && c != '\n' && c != '\t') }
fn is_mark(c: char) -> bool { matches!(c as u32, 0x300..=0x36f | 0x483..=0x489 | 0x591..=0x5bd | 0x5bf..=0x5c7 | 0x610..=0x61a | 0x64b..=0x65f | 0x670 | 0x6d6..=0x6ed | 0x8d3..=0x8ff | 0xe31 | 0xe34..=0xe3a | 0xe47..=0xe4e | 0xeb1 | 0xeb4..=0xebc | 0xec8..=0xece | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0x2de0..=0x2dff | 0x3099..=0x309a | 0xfe20..=0xfe2f) }
fn is_wide(c: char) -> bool { matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0x20000..=0x3ffff) }
/// Whether glyphs side by side won't do.
fn needs_shaper(c: char) -> bool {
    let u = c as u32;
    is_mark(c) || !matches!(u, 0..=0x52f | 0x1c80..=0x1c8a | 0x1d00..=0x1fff | 0x2000..=0x3098 | 0x309b..=0xa4cf | 0xa640..=0xa7ff | 0xac00..=0xd7a3 | 0xe000..=0xfb06 | 0xfe00..=0xfe6f | 0xfeff..=0xffff | 0x1d400..=0x1d7ff | 0x1f000..=0x1fbff | 0x20000..=0x3ffff | 0xe0000..=0xe0fff) || matches!(u, 0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
}

/// Whether a line may end between two characters: the parts of Unicode's rules that everyday text needs.
fn can_break(before: Option<char>, a: char, b: char) -> bool {
    if is_space(a) { return !is_space(b) }
    if matches!(a, '\n' | '\u{200b}') { return true }
    if is_ignorable(a) || is_ignorable(b) || is_mark(b) || matches!(a, '\u{a0}' | '\u{202f}') || matches!(b, '\u{a0}' | '\u{202f}') { return false }
    // After a hyphen or slash inside a word, but not in `-5` or `1/2`.
    if matches!(a, '-' | '/' | '\u{2010}' | '\u{2013}' | '\u{2014}') { return before.is_some_and(|c| c.is_alphanumeric()) && b.is_alphabetic() }
    let opens = |c: char| matches!(c, '(' | '[' | '{' | '“' | '‘' | '「' | '『' | '（' | '［' | '｛' | '〈' | '《' | '【' | '〔');
    // Small kana, closing brackets and stops don't start a line.
    let clings = |c: char| matches!(c, ')' | ']' | '}' | '”' | '’' | '」' | '』' | '）' | '］' | '｝' | '〉' | '》' | '】' | '〕' | '、' | '。' | '，' | '．' | '・' | '：' | '；' | '？' | '！' | '!' | '?' | ',' | '.' | ':' | ';' | '%' | '％' | '…' | 'ー' | '々' | 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ'
        | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ' | 'ゎ' | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ッ' | 'ャ' | 'ュ' | 'ョ' | 'ヮ' | 'ヵ' | 'ヶ');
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
        if !matches!(first, '0'..='9' | '#' | '*') { return 0 }
        if next == Some('\u{fe0f}') { r.next(); }
        return if r.next() == Some('\u{20e3}') { s.len() - r.as_str().len() } else { 0 }
    }
    if next == Some('\u{fe0e}') || !(is_emoji(first) || next == Some('\u{fe0f}')) { return 0 }
    let flag = |c: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c);
    if flag(first) { return if next.is_some_and(flag) { 8 } else { 4 } }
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

/// Draws one glyph, `shift` pixels along, for the atlas.
pub(crate) fn draw(g: &Placed, px: f32, shift: f32) -> Option<Picture> {
    CONTEXT.with(|c| {
        let cx = &mut *c.borrow_mut();
        if g.font == SYSTEM {
            let (s, system) = (cx.drawn.get(g.id as usize)?, BY_SYSTEM.with(Cell::get)?);
            let colored = emoji(s) > 0;
            let width = if colored { EMOJI } else { (system.advance)(s)? };
            let mut mask = (system.draw)(s, px, g.weight, width * px)?;
            if !colored { mask.data = mask.data.chunks(4).map(|p| p[3]).collect() }
            return Some(Picture { mask, colored })
        }
        let cut = cx.cut(g.font, g.weight, || font::data(g.font))?;
        let mut pen = Pen { path: Path::default(), k: px / cut.em, shift };
        cut.face.outline_glyph(GlyphId(g.id as u16), &mut pen)?;
        Some(Picture { mask: pen.path.fill()?, colored: false })
    })
}

/// Fonts count up from the baseline, masks count down.
struct Pen { path: Path, k: f32, shift: f32 }
impl Pen { fn at(&self, x: f32, y: f32) -> (f32, f32) { (x * self.k + self.shift, -y * self.k) } }
impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) { let p = self.at(x, y); self.path.move_to(p) }
    fn line_to(&mut self, x: f32, y: f32) { let p = self.at(x, y); self.path.line_to(p) }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) { let (c, p) = (self.at(a, b), self.at(x, y)); self.path.quad_to(c, p) }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) { let (a, b, p) = (self.at(a, b), self.at(c, d), self.at(x, y)); self.path.cubic_to(a, b, p) }
    fn close(&mut self) { self.path.close() }
}
