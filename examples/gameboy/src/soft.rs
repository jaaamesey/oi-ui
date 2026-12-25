//! Draws frames with the processor alone, in 15-bit colour, for machines without a graphics card.
//!
//! Everything is worked out in whole numbers a row at a time, so all it needs is memory for one row, and what's on screen
//! never shows half drawn. Boxes, shadows, gradients, text and icons look as they do on a graphics card. Blurs, masks and
//! pictures are left out, glass is only its tint, and what's posed moves and fades but doesn't turn or grow.
use alloc::{borrow::Cow, boxed::Box, rc::Rc, vec::Vec};
use oi_ui::{
    paint::{Clip, Cmd, Frame, Item, Laid, Layer, Rect, Scrolled},
    raster::{Mask, Path},
    stage::Drawn,
    text::{self, Make, Part, Placed},
    theme::{self, Color, Gradient, Paint},
};
use smallvec::SmallVec;

/// Red in the lowest five bits, then green, then blue.
pub type Pixel = u16;

/// Where it all goes: somewhere that keeps what it's given.
pub trait Screen {
    /// Pixels side by side, from there on.
    fn put(&mut self, x: usize, y: usize, row: &[Pixel]);
    /// Every pixel in there gets what was this much before it, if that was in there too.
    fn shift(&mut self, area: Area, by: (i32, i32));
}

/// How the inner loops go. A machine with some faster memory can keep its own there.
#[derive(Clone, Copy)]
pub struct Loops {
    /// Lays one colour over a run of pixels, `much` of it, up to 32.
    pub fill: fn(under: &mut [Pixel], ink: Ink, much: u32),
    /// The same, with how much of it in each pixel, times `much`.
    pub mask: fn(under: &mut [Pixel], mask: &[u8], ink: Ink, much: u32),
}
impl Default for Loops {
    fn default() -> Self {
        Loops { fill, mask }
    }
}

/// A colour with its green moved up out of the way, so that all three parts can be multiplied at once.
#[derive(Clone, Copy, PartialEq)]
pub struct Ink(pub u32);
const PARTS: u32 = 0x03e0_7c1f;
impl Ink {
    #[inline(always)]
    pub fn of(p: Pixel) -> Self {
        Ink((p as u32 | (p as u32) << 16) & PARTS)
    }
    #[inline(always)]
    pub fn pixel(self) -> Pixel {
        (self.0 | self.0 >> 16) as Pixel
    }
    /// This over a pixel, `much` of it, up to 32.
    #[inline(always)]
    pub fn over(self, under: Pixel, much: u32) -> Pixel {
        let u = Ink::of(under).0;
        Ink(u.wrapping_add(self.0.wrapping_sub(u).wrapping_mul(much) >> 5) & PARTS).pixel()
    }
    fn new(c: Color) -> Self {
        let five = |v: f32| (v.clamp(0.0, 1.0) * 31.0 + 0.5) as u32;
        Ink(five(c.r) | five(c.b) << 10 | five(c.g) << 21)
    }
}
#[inline(always)]
pub fn fill(under: &mut [Pixel], ink: Ink, much: u32) {
    if much >= 32 {
        under.fill(ink.pixel())
    } else {
        for p in under {
            *p = ink.over(*p, much)
        }
    }
}
#[inline(always)]
pub fn mask(under: &mut [Pixel], mask: &[u8], ink: Ink, much: u32) {
    let full = ink.pixel();
    for (p, m) in under.iter_mut().zip(mask) {
        let much = (*m as u32 * much) >> 5;
        if much >= 32 {
            *p = full
        } else if much > 0 {
            *p = ink.over(*p, much)
        }
    }
}

/// A whole number of pixels: left, top, right, bottom.
#[derive(Clone, Copy, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub r: i32,
    pub b: i32,
}
impl Area {
    pub fn at(self, (x, y): (i32, i32)) -> Area {
        Area {
            x: self.x + x,
            y: self.y + y,
            r: self.r + x,
            b: self.b + y,
        }
    }
    pub fn cut(self, o: Area) -> Area {
        Area {
            x: self.x.max(o.x),
            y: self.y.max(o.y),
            r: self.r.min(o.r),
            b: self.b.min(o.b),
        }
    }
    fn grow(self, by: i32) -> Area {
        Area {
            x: self.x - by,
            y: self.y - by,
            r: self.r + by,
            b: self.b + by,
        }
    }
    pub fn empty(self) -> bool {
        self.r <= self.x || self.b <= self.y
    }
}

/// A Gaussian edge, from inside to outside, by a logistic approximation of its integral.
const EDGE: [u8; 65] = [
    32, 32, 32, 32, 32, 32, 32, 31, 31, 31, 31, 31, 31, 31, 30, 30, 30, 29, 29, 28, 28, 27, 27, 26, 25, 24, 23, 22, 21,
    20, 19, 17, 16, 15, 13, 12, 11, 10, 9, 8, 7, 6, 5, 5, 4, 4, 3, 3, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0,
    0,
];

/// The corner of a box, with everything from its last row and column on being the same as those. That's enough for a box of any
/// size, however it's rounded, outlined or blurred. How much is in each pixel goes up to 32.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Corner {
    /** In quarters of a pixel. */
    r: i32,
    line: i32,
    blur: i32,
    w: i32,
    h: i32,
}
impl Corner {
    /// How far a blur goes past the edge.
    fn spread(self) -> i32 {
        if self.blur > 0 { self.blur * 3 / 8 + 1 } else { 0 }
    }
    /// For a box this large, with no more of the corner than it has.
    fn new(area: Area, r: f32, line: i32, blur: f32) -> Self {
        let (w, h) = (area.r - area.x, area.b - area.y);
        let mut c = Corner {
            r: ((r * 4.0) as i32).clamp(0, w.min(h) * 2),
            line,
            blur: (blur * 4.0) as i32,
            w: 0,
            h: 0,
        };
        let far = 2 * c.spread() + ((c.r + 3) / 4).max(line) + 1;
        (c.w, c.h) = (far.min((w + 1) / 2 + c.spread()), far.min((h + 1) / 2 + c.spread()));
        c
    }
    fn draw(self) -> Vec<u8> {
        // In sixteenths of a pixel.
        let (r, spread, blur) = (self.r * 4, self.spread() * 16, self.blur * 4);
        // Blurred, an edge takes three times the blur, so 64 steps of that. Otherwise it's a pixel.
        let step = if blur > 0 { (64 << 16) / (blur * 3) } else { 0 };
        let much = |d: i32| {
            if blur > 0 {
                EDGE[(((d * step) >> 16) + 32).clamp(0, 64) as usize]
            } else {
                (16 - 2 * d).clamp(0, 32) as u8
            }
        };
        let mut out = Vec::with_capacity((self.w * self.h) as usize);
        for y in 0..self.h {
            let y = r + spread - (y * 16 + 8);
            // The distance to the centre of the corner shrinks along a row, so each follows from the one before, without a root.
            let mut x = r + spread - 8;
            let mut root = if y > 0 { (x * x + y * y).isqrt() } else { 0 };
            for _ in 0..self.w {
                let d = if x.min(y) <= 0 {
                    x.max(y)
                } else {
                    let sum = x * x + y * y;
                    while root * root > sum {
                        root -= 1
                    }
                    root
                } - r;
                out.push(much(d) - if self.line > 0 { much(d + self.line * 16) } else { 0 });
                x -= 16
            }
        }
        out
    }
}

/// How much there is in each pixel of something, up to 32: made here, or beforehand.
#[derive(Clone)]
enum Much {
    Made(Rc<Vec<u8>>),
    Ready(&'static [u8]),
}
impl core::ops::Deref for Much {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Much::Made(v) => v,
            Much::Ready(v) => v,
        }
    }
}
/// Something drawn once and used wherever it's needed, and where its corner sits from where that is.
struct Stamp {
    left: i16,
    top: i16,
    w: u16,
    h: u16,
    data: Much,
}
impl Stamp {
    fn new(m: Mask) -> Self {
        Stamp {
            left: m.left as i16,
            top: m.top as i16,
            w: m.w as u16,
            h: m.h as u16,
            data: Much::Made(Rc::new(m.data.iter().map(|v| ((*v as u32 * 33) >> 8) as u8).collect())),
        }
    }
    fn area(&self, x: i32, y: i32) -> Area {
        Area {
            x,
            y,
            r: x + self.w as i32,
            b: y + self.h as i32,
        }
    }
}

/// A box, and what its corners look like.
struct Shape {
    data: Much,
    k: Corner,
    area: Area,
}
/// How far things are from where they were laid out, how much of them shows, and what they're cut down to.
type Place = (f32, f32, f32, Clip);
/// Something to lay over the pixels in an area. A screen has hundreds, so they're small, and the shapes are kept apart.
#[derive(Clone)]
struct Op {
    area: Small,
    /** The box that cuts it off, if one does. */
    clip: u16,
    much: u8,
    ink: Ink,
    what: What,
}
type Small = [i16; 4];
/// Everything there could be on a screen, and all around it.
const FAR: Area = Area {
    x: -16384,
    y: -16384,
    r: 16384,
    b: 16384,
};
fn small(a: Area) -> Small {
    [a.x, a.y, a.r, a.b].map(|v| v as i16)
}
fn both(a: Small, b: Small) -> Small {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}
fn at(a: Small, x: i16, y: i16) -> Small {
    // What's all around the screen stays that.
    [
        a[0].saturating_add(x),
        a[1].saturating_add(y),
        a[2].saturating_add(x),
        a[3].saturating_add(y),
    ]
}
fn none(a: Small) -> bool {
    a[2] <= a[0] || a[3] <= a[1]
}
const NONE: u16 = u16::MAX;
#[derive(Clone)]
enum What {
    Plain,
    Box(u16),
    /// Where its top left corner goes.
    Mask(Rc<Stamp>, i16, i16),
    Ramp(u16),
}
/// Colours from one end to the other: where it starts, and how much further it is a pixel along and down, in 65536ths. It can have a shape.
struct Ramp {
    colors: Vec<Ink>,
    at: (i32, i32, i32),
    shape: u16,
}

/// What a command comes to, which stays for as long as it's the same: most of them are, from one frame to the next.
struct Made {
    id: u32,
    items: Rc<Vec<Item>>,
    /** Which of `scrolls` it goes along with, or `STILL`. */
    along: u8,
    /** Everything else in it, and where what it's in goes. The first `OPEN` of these are all there is if nothing cuts it off. */
    at: Box<[u32]>,
    /** Whether nothing cuts it off, across and down, and whether what does makes no difference to `ops`. */
    free: [bool; 2],
    loose: bool,
    /** What it's cut down to, and all of `ops` that's left in there. */
    inside: Small,
    area: Small,
    ops: Vec<Op>,
    /** How many of those there are after each item. */
    ends: SmallVec<[u16; 4]>,
    shapes: Vec<Shape>,
    ramps: Vec<Ramp>,
}
const STILL: u8 = u8::MAX;
/// Something that scrolls. What's in it is made as if it never had, and only where that goes on the screen is different after each step.
#[derive(Clone, Copy)]
struct Scrolls {
    by: [i16; 2],
    /** What it's seen through. */
    view: Small,
}
/// Part of an op that's to be drawn: whose it is, which, and whether nothing's left there of its corners, or of those that cut it off.
#[derive(Clone, Copy)]
struct Piece {
    of: u16,
    op: u16,
    area: Small,
    /** How far that is from where it was made. */
    by: [i16; 2],
    plain: bool,
    whole: bool,
}

/// What letters that are drawn alike have in common.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    font: u16,
    make: Make,
    px: f32,
    stroke: f32,
}
/// A letter that has been drawn: which of the looks it has, its glyph and whether it's half a pixel along, whether it was used
/// lately, and nothing if it's blank. There are more of these than of anything else, so they're kept small and in order.
struct Letter {
    key: u32,
    seen: bool,
    stamp: Option<Rc<Stamp>>,
}

/// What has been drawn before stays until there's more than this many bytes of it. Then what wasn't used since the last time goes.
const BUDGET: usize = 16 << 10;

#[derive(Default)]
#[expect(
    clippy::vec_box,
    reason = "they're large, and one coming or going moves all after it"
)]
pub struct Soft {
    loops: Loops,
    ready: Ready,
    corners: Vec<(Corner, Much)>,
    looks: Vec<Look>,
    letters: Vec<Letter>,
    icons: Vec<(u64, Option<Rc<Stamp>>)>,
    /** In the order they're drawn in. */
    made: Vec<Box<Made>>,
    scrolls: Vec<Scrolls>,
    /** The frame `made` is from. */
    laid: Option<Rc<Laid>>,
    /** What a pixel was when those were made. */
    scale: f32,
    /** How many bytes of masks there are, and how many there may be. */
    held: usize,
    most: usize,
    /** What there is in an area, from the top down. */
    there: Vec<Piece>,
    /** Which of them there are in a row, from where to where. */
    parts: Vec<(usize, i32, i32)>,
    row: Vec<Pixel>,
    room: Option<&'static mut [Pixel]>,
    some: Vec<u8>,
}

/// Drawn beforehand on some faster machine, by `pack`: how many there are, the names of all of them in order and where each
/// is, and then for each its place, its size and what's in it.
#[derive(Clone, Copy, Default)]
struct Ready(&'static [u8]);
impl Ready {
    fn many(self) -> usize {
        self.0.first_chunk().map_or(0, |n| u32::from_le_bytes(*n) as usize)
    }
    fn get(self, name: u64) -> Option<Stamp> {
        let entry = |i: usize| self.0[4 + i * 12..].first_chunk::<12>().unwrap();
        let of = |i: usize| u64::from_le_bytes(*entry(i).first_chunk().unwrap());
        let (mut from, mut to) = (0, self.many());
        while from < to {
            let mid = (from + to) / 2;
            if of(mid) < name { from = mid + 1 } else { to = mid }
        }
        if from >= self.many() || of(from) != name {
            return None;
        }
        let it = &self.0[u32::from_le_bytes(*entry(from).last_chunk().unwrap()) as usize..];
        let n = |i: usize| i16::from_le_bytes([it[i * 2], it[i * 2 + 1]]);
        let (w, h) = (n(2) as u16, n(3) as u16);
        Some(Stamp {
            left: n(0),
            top: n(1),
            w,
            h,
            data: Much::Ready(&it[8..][..w as usize * h as usize]),
        })
    }
}
/// A name for what something looks like, which is the same on any machine.
fn name(kind: u8, parts: &[&[u8]]) -> u64 {
    parts.iter().fold(kind as u64 ^ 0xcbf2_9ce4_8422_2325, |h, p| {
        p.iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)) ^ p.len() as u64
    })
}
impl Corner {
    fn name(self) -> u64 {
        name(
            0,
            &[
                &self.r.to_le_bytes(),
                &self.line.to_le_bytes(),
                &self.blur.to_le_bytes(),
                &self.w.to_le_bytes(),
                &self.h.to_le_bytes(),
            ],
        )
    }
}
impl Look {
    fn name(&self, id: u32, shift: u8) -> u64 {
        let m = self.make;
        name(
            1,
            &[
                &self.font.to_le_bytes(),
                &m.weight.to_le_bytes(),
                &m.width.to_le_bytes(),
                &m.slant.to_le_bytes(),
                &m.optical.to_le_bytes(),
                m.features.as_bytes(),
                &self.px.to_bits().to_le_bytes(),
                &self.stroke.to_bits().to_le_bytes(),
                &id.to_le_bytes(),
                &[shift],
            ],
        )
    }
    fn draw(&self, id: u32, shift: u8) -> Option<Stamp> {
        let g = Placed {
            font: self.font,
            make: self.make,
            id,
            size: self.px,
            x: 0.0,
            y: 0.0,
            turn: 0.0,
            at: 0,
        };
        text::draw(
            &g,
            self.px,
            (shift as f32 / 2.0, 0.0),
            if self.stroke > 0.0 {
                Part::Stroke(self.stroke)
            } else {
                Part::Fill
            },
        )
        .filter(|p| !p.colored)
        .map(|p| Stamp::new(p.mask))
    }
}

/// Lines thinner than a pixel still show: as the last one before what's after them, or the first of what they're in.
fn thin(a: &mut Area, inside: Area) -> bool {
    let thin = a.x == a.r || a.y == a.b;
    if a.x == a.r {
        if a.x == inside.x { a.r += 1 } else { a.x -= 1 }
    }
    if a.y == a.b {
        if a.y == inside.y { a.b += 1 } else { a.y -= 1 }
    }
    thin
}

impl Soft {
    /// With what `pack` made on another machine. Whatever isn't in there is drawn here, once it's needed.
    /// `row` is where rows are drawn, best in the fastest memory there is. It has to have room for all of one.
    #[cfg(target_os = "none")]
    pub fn with(loops: Loops, pack: &'static [u8], row: &'static mut [Pixel]) -> Self {
        Soft {
            loops,
            ready: Ready(pack),
            room: Some(row),
            ..Soft::default()
        }
    }
    /// Every letter, corner and icon this has drawn, for a slower machine to start with.
    #[cfg(feature = "headless")]
    pub fn pack(&self) -> Vec<u8> {
        let mut all: alloc::collections::BTreeMap<u64, Rc<Stamp>> =
            self.icons.iter().filter_map(|i| Some((i.0, i.1.clone()?))).collect();
        for (k, data) in &self.corners {
            all.insert(
                k.name(),
                Rc::new(Stamp {
                    left: 0,
                    top: 0,
                    w: k.w as u16,
                    h: k.h as u16,
                    data: data.clone(),
                }),
            );
        }
        for l in &self.letters {
            let (look, id) = (&self.looks[l.key as usize >> 17], l.key >> 1 & 0xffff);
            for shift in 0..2 {
                if let Some(s) = look.draw(id, shift) {
                    all.insert(look.name(id, shift), Rc::new(s));
                }
            }
        }
        let (mut out, mut at) = ((all.len() as u32).to_le_bytes().to_vec(), 4 + all.len() * 12);
        for (name, s) in &all {
            out.extend(name.to_le_bytes());
            out.extend((at as u32).to_le_bytes());
            at += 8 + s.data.len()
        }
        for s in all.values() {
            for n in [s.left, s.top, s.w as i16, s.h as i16] {
                out.extend(n.to_le_bytes())
            }
            out.extend(&*s.data)
        }
        out
    }

    /// Moves what's there already, and draws what has changed.
    pub fn draw(&mut self, d: &Drawn, to: &mut impl Screen) {
        let scale = d.real_pixels_because("this draws the screen itself");
        let screen = Area {
            x: 0,
            y: 0,
            r: (d.window.w * scale) as i32,
            b: (d.window.h * scale) as i32,
        };
        if !cfg!(feature = "headless") && self.held > self.most.max(BUDGET) {
            self.forget()
        }
        if self.scale != scale {
            (self.laid, self.scale) = (None, scale);
            self.made.clear()
        }
        self.make(&d.frame, screen, scale);
        if let Some(m) = &d.moved {
            let (x, y) = m.by(whole(scale));
            let by = [x, y].map(|v| libm::roundf(v * scale) as i32);
            // Less than a pixel is nothing yet.
            if by != [0, 0] {
                to.shift(near(m.area, scale).cut(screen), by.into())
            }
        }
        // What scrolls can be drawn part of a pixel from where it is.
        let more = if d.frame.scrolls() { 1.0 / scale } else { 0.0 };
        for rect in &d.damage {
            let rect = rect.grow(more);
            let area = Area {
                x: libm::floorf(rect.x * scale) as i32,
                y: libm::floorf(rect.y * scale) as i32,
                r: libm::ceilf(rect.right() * scale) as i32,
                b: libm::ceilf(rect.bottom() * scale) as i32,
            }
            .cut(screen);
            if area.empty() {
                continue;
            }
            self.rows(area, to)
        }
    }

    fn forget(&mut self) {
        // It's all made again, which is also what shows which letters are still in use.
        (self.made, self.laid) = (Vec::new(), None);
        self.corners.clear();
        self.icons.clear();
        self.letters.retain_mut(|l| core::mem::take(&mut l.seen));
        self.letters.shrink_to_fit();
        self.held = self
            .letters
            .iter()
            .filter_map(|l| l.stamp.as_ref())
            .map(|m| m.data.len())
            .sum();
        // If it all was, there has to be more room.
        self.most = self.held * 3 / 2
    }

    /// Finds what there is in an area, from the top down to whatever covers all of it. This and `rows` are what takes longest, so a machine
    /// may keep them somewhere faster, for which they have to stay whole.
    #[inline(never)]
    fn find(&mut self, screen: Small) {
        self.there.clear();
        let all = screen;
        for (of, m) in self.made.iter().enumerate().rev() {
            // Where all of that is for whatever this goes along with.
            let (by, all) = match self.scrolls.get(m.along as usize) {
                Some(s) => (s.by, at(both(s.view, all), -s.by[0], -s.by[1])),
                None => ([0; 2], all),
            };
            let seen = both(m.inside, all);
            if none(both(m.area, all)) {
                continue;
            }
            for (i, o) in m.ops.iter().enumerate().rev() {
                let area = both(o.area, seen);
                if none(area) {
                    continue;
                }
                // Clear of the corners there's nothing to cut off, and in the middle of a box nothing but its colour.
                let whole = o.clip == NONE || m.shapes[o.clip as usize].within(area);
                let plain = match o.what {
                    What::Plain => true,
                    What::Box(b) => {
                        let s = &m.shapes[b as usize];
                        s.k.line == 0 && s.k.blur == 0 && s.within(area)
                    }
                    _ => false,
                };
                self.there.push(Piece {
                    of: of as u16,
                    op: i as u16,
                    area: at(area, by[0], by[1]),
                    by,
                    plain,
                    whole,
                });
                if plain && whole && o.much >= 32 && self.there.last().unwrap().area == screen {
                    return;
                }
            }
        }
    }

    #[inline(never)]
    fn rows(&mut self, area: Area, to: &mut impl Screen) {
        self.find(small(area));
        let (there, made, parts, loops) = (&self.there, &self.made, &mut self.parts, self.loops);
        let wide = (area.r - area.x) as usize;
        let row = match &mut self.room {
            Some(r) => &mut r[..wide],
            None => {
                self.row.resize(wide, 0);
                &mut self.row[..wide]
            }
        };
        // Until some row the same things are in the same places, and if none of them has a shape there, that's one row many times.
        let (mut until, mut still) = (area.y, false);
        for y in area.y..area.b {
            let new = y == until;
            if new {
                until = area.b;
                still = true;
                parts.clear();
                // From the top down, what's left of each around what lies over it.
                let mut over = (0, 0);
                for (i, t) in there.iter().enumerate() {
                    let (top, end) = (t.area[1] as i32, t.area[3] as i32);
                    if y >= end {
                        continue;
                    }
                    if y < top {
                        until = until.min(top);
                        continue;
                    }
                    until = until.min(end);
                    let (m, (x, r)) = (&made[t.of as usize], (t.area[0] as i32, t.area[2] as i32));
                    let op = &m.ops[t.op as usize];
                    let [dx, dy] = t.by.map(|v| v as i32);
                    let mut turns = |s: &Shape| {
                        let (from, to) = (s.area.y + s.k.h + dy, s.area.b - s.k.h + dy);
                        let next = if y < from {
                            from
                        } else if y < to {
                            to
                        } else {
                            i32::MAX
                        };
                        until = until.min(next);
                        y >= from && y < to
                    };
                    let middle = t.plain
                        || match op.what {
                            What::Box(b) => turns(&m.shapes[b as usize]),
                            _ => false,
                        };
                    let uncut = t.whole || turns(&m.shapes[op.clip as usize]);
                    let from = parts.len();
                    if over.0 >= over.1 {
                        parts.push((i, x, r))
                    } else {
                        if x < over.0 {
                            parts.push((i, x, r.min(over.0)))
                        }
                        if r > over.1 {
                            parts.push((i, x.max(over.1), r))
                        }
                    }
                    still &= parts.len() == from || middle && uncut;
                    if op.much >= 32
                        && t.whole
                        && let Some(s) = if t.plain {
                            Some((x, r))
                        } else {
                            op.solid(middle, (x - dx, r - dx), &m.shapes)
                                .map(|s| (s.0 + dx, s.1 + dx))
                        }
                    {
                        // Together if they touch, or else the wider.
                        if s.0 <= over.1 && over.0 <= s.1 && over.0 < over.1 {
                            over = (over.0.min(s.0), over.1.max(s.1))
                        } else if s.1 - s.0 > over.1 - over.0 {
                            over = s
                        }
                    }
                }
            }
            if new || !still {
                for &(i, x, r) in parts.iter().rev() {
                    let (t, row) = (&there[i], &mut row[(x - area.x) as usize..(r - area.x) as usize]);
                    let m = &made[t.of as usize];
                    let op = &m.ops[t.op as usize];
                    if t.plain && t.whole {
                        (loops.fill)(row, op.ink, op.much as u32)
                    } else {
                        let [dx, dy] = t.by.map(|v| v as i32);
                        op.row(
                            (x - dx, y - dy),
                            row,
                            &mut self.some,
                            loops,
                            t.whole,
                            (&m.shapes, &m.ramps),
                        )
                    }
                }
            }
            to.put(area.x as usize, y as usize, row)
        }
    }

    /// Brings what every command comes to up to date with a frame.
    fn make(&mut self, frame: &Frame, screen: Area, scale: f32) {
        // Everything drawn apart, with where it goes and how much of it shows. `None` leaves it out.
        let mut open: Vec<Option<Place>> = Vec::new();
        let all = Rect::new(-1e6, -1e6, 2e6, 2e6);
        let everywhere = Clip {
            rect: all,
            shape: all,
            r: 0.0,
            smooth: 0.0,
        };
        let (mut n, mut along) = (0, Along::new(screen, scale));
        self.scrolls.clear();
        // With everything where it was found, all that can be different is what's in a command and how far that has moved by itself.
        let still = self.laid.as_ref().is_some_and(|l| Rc::ptr_eq(l, &frame.laid));
        if !still {
            self.laid = Some(frame.laid.clone())
        }
        let mut scrolled = frame.scrolled().peekable();
        for (i, c) in frame.found().iter().enumerate() {
            while scrolled.next_if(|s| s.at.end <= i).is_some() {}
            let on = scrolled.peek().filter(|s| s.at.contains(&i));
            // Round corners stay while what's in them scrolls, so then where that is matters.
            if let Some(s) = on.filter(|s| s.view.r == 0.0 && !s.apart) {
                if s.at.start == i {
                    self.scrolls.push(Scrolls::new(s, screen, scale))
                }
                let place = (part(s.start.0, scale).1, part(s.start.1, scale).1, 1.0, everywhere);
                if still && self.made.get(n).is_some_and(|m| m.is_still(c, &place)) {
                    n += 1;
                    continue;
                }
                self.put(n, c, &place, self.scrolls.len() as u8 - 1, FAR, scale, &mut along);
                n += 1;
                continue;
            }
            let c = &*if on.is_some() {
                frame.cmd_by(i, whole(scale))
            } else {
                Cow::Borrowed(&**c)
            };
            let on = open.last().copied().unwrap_or(Some((0.0, 0.0, 1.0, everywhere)));
            match c.layer.as_deref().copied() {
                Some(Layer::Open) => {
                    let end = ending(frame, i);
                    open.push(match (on, end) {
                        (_, Some(Layer::Mask(_))) | (None, _) => None,
                        (Some((x, y, much, _)), end) => {
                            let (dx, dy) = if let Some(Layer::Pose(f, _)) = end {
                                let (cx, cy) = (c.x + c.bounds.w / 2.0, c.y + c.bounds.h / 2.0);
                                (
                                    f.m[0] * cx + f.m[1] * cy + f.to[0] - cx,
                                    f.m[2] * cx + f.m[3] * cy + f.to[1] - cy,
                                )
                            } else {
                                (0.0, 0.0)
                            };
                            Some((x + dx, y + dy, much * c.opacity, c.clip))
                        }
                    })
                }
                Some(_) => {
                    open.pop();
                }
                None => {
                    if let Some(place) = on {
                        if still && open.is_empty() && self.made.get(n).is_some_and(|m| m.is_still(c, &place)) {
                            n += 1;
                            continue;
                        }
                        self.put(n, c, &place, STILL, screen, scale, &mut along);
                        n += 1
                    }
                }
            }
        }
        self.made.truncate(n)
    }
    /// Has what a command comes to be the one at `n`, which mostly it is already.
    #[expect(clippy::too_many_arguments, reason = "it's the body of a loop")]
    fn put(&mut self, n: usize, c: &Cmd, place: &Place, on: u8, screen: Area, scale: f32, along: &mut Along) {
        let all = whereabouts(c, place);
        let open = [&c.clip, &place.3]
            .iter()
            .all(|c| c.r == 0.0 && c.rect.w > FAR.r as f32);
        let at = if open { &all[..OPEN] } else { &all };
        let same = |m: &Made| m.along == on && m.id == c.id && Rc::ptr_eq(&m.items, &c.items) && *m.at == *at;
        if self.made.get(n).is_some_and(|m| same(m)) {
            return;
        }
        // Mostly it's there still, and what was before it has gone.
        let mut old = (n..self.made.len())
            .find(|j| self.made[*j].id == c.id)
            .map(|j| self.made.remove(j));
        let still = old.take_if(|m| same(m) || m.along == on && m.scroll(c, place, at, along));
        let mut new = still.unwrap_or_else(|| Box::new(self.cmd(c, *place, at, old, screen, scale)));
        new.along = on;
        self.made.insert(n, new)
    }

    /// What a command comes to. Items that are what they were in `old` are taken from there.
    fn cmd(
        &mut self,
        c: &Cmd,
        (dx, dy, much, within): Place,
        at: &[u32],
        old: Option<Box<Made>>,
        screen: Area,
        scale: f32,
    ) -> Made {
        let mut m = Made {
            id: c.id,
            items: c.items.clone(),
            along: STILL,
            at: at.into(),
            free: is_free(c),
            loose: true,
            inside: [0; 4],
            area: [0; 4],
            ops: Vec::new(),
            ends: SmallVec::new(),
            shapes: Vec::new(),
            ramps: Vec::new(),
        };
        let mut old = old.filter(|o| *o.at == *at);
        let snap = |v: f32| snap(v, scale);
        let whole = |r: Rect| near(r, scale);
        let (cx, cy) = (c.x + dx, c.y + dy);
        let around = whole(c.clip.rect.at(dx, dy).intersect(within.rect)).cut(screen);
        m.inside = small(around);
        let mut inside = FAR;
        let round = if c.clip.r > 0.0 { moved(&c.clip, dx, dy) } else { within };
        let clip = if round.r > 0.0 {
            let a = whole(round.shape);
            self.shape(&mut m, Corner::new(a, round.r * scale, 0, 0.0), a)
        } else {
            NONE
        };
        let much_of = |c: Color| (c.a * much * 32.0 + 0.5) as u32;
        for (n, item) in c.items.iter().enumerate() {
            m.ends.push(m.ops.len() as u16);
            // Only text takes long enough for that to matter.
            if matches!(item, Item::Clip(_)) {
                old = old.filter(|o| o.items.get(n) == Some(item))
            }
            if let (Item::Text { .. }, Some(o)) = (item, &old)
                && o.items.get(n) == Some(item)
            {
                let from = o.ends[n] as usize;
                let to = o.ends.get(n + 1).map_or(o.ops.len(), |e| *e as usize);
                m.ops.extend_from_slice(&o.ops[from..to]);
                continue;
            }
            let (what, at, color) = match item {
                Item::Clip(rect) => {
                    inside = inside.cut(whole(rect.at(cx, cy)));
                    continue;
                }
                Item::Box {
                    rect,
                    r,
                    color,
                    stroke,
                    blur,
                    ..
                } => {
                    if much_of(*color) == 0 || rect.w <= 0.0 || rect.h <= 0.0 {
                        continue;
                    }
                    let mut a = whole(rect.at(cx, cy));
                    m.loose &= !thin(&mut a, inside.cut(around));
                    let line = if *stroke > 0.0 { snap(*stroke).max(1) } else { 0 };
                    if *r <= 0.0 && line == 0 && *blur <= 0.0 {
                        (What::Plain, a, *color)
                    } else {
                        let k = Corner::new(a, r * scale, line, blur * scale);
                        let a = a.grow(k.spread());
                        if m.skips(a.cut(inside), around) {
                            continue;
                        }
                        (What::Box(self.shape(&mut m, k, a)), a, *color)
                    }
                }
                Item::Gradient {
                    rect,
                    r,
                    colors,
                    stroke,
                    ..
                } => {
                    let mut a = whole(rect.at(cx, cy));
                    if rect.w > 0.0 && rect.h > 0.0 {
                        m.loose &= !thin(&mut a, inside.cut(around))
                    }
                    if m.skips(a.cut(inside), around) {
                        continue;
                    }
                    let k = Corner::new(a, r * scale, if *stroke > 0.0 { snap(*stroke).max(1) } else { 0 }, 0.0);
                    let shape = self.shape(&mut m, k, a);
                    m.ramps.push(ramp(colors, a, shape));
                    (What::Ramp(m.ramps.len() as u16 - 1), a, Color::rgb(0))
                }
                Item::Fused { shapes, .. } => {
                    for s in shapes {
                        let a = whole(s.rect.at(cx, cy));
                        let k = Corner::new(a, s.r * scale, 0, 0.0);
                        let what = What::Box(self.shape(&mut m, k, a));
                        m.push(what, a.cut(inside), Ink::new(s.color), much_of(s.color), clip)
                    }
                    continue;
                }
                Item::Arc {
                    rect,
                    line,
                    from,
                    sweep,
                    color,
                } => {
                    let a = whole(rect.at(cx, cy));
                    if m.skips(a.cut(inside), around) {
                        continue;
                    }
                    let (size, line) = ((rect.w.min(rect.h) * scale) as i32, (line * scale).max(1.0));
                    let Some(mask) = arc(size as f32, line, *from, *sweep) else {
                        continue;
                    };
                    (What::Mask(Rc::new(mask), a.x as i16, a.y as i16), a, color.first())
                }
                Item::Icon {
                    path,
                    x,
                    y,
                    size,
                    stroke,
                    color,
                } => {
                    let size = size * scale;
                    let on = name(
                        2,
                        &[
                            path.as_bytes(),
                            &size.to_bits().to_le_bytes(),
                            &stroke.to_bits().to_le_bytes(),
                        ],
                    );
                    let Some(stamp) = self.icon(on, || Path::icon(path, size, *stroke)) else {
                        continue;
                    };
                    let (x, y) = (snap(cx + x) + stamp.left as i32, snap(cy + y) + stamp.top as i32);
                    let a = stamp.area(x, y);
                    (What::Mask(stamp, x as i16, y as i16), a, color.first())
                }
                Item::Text {
                    text,
                    x,
                    y,
                    color,
                    stroke,
                    inks,
                } => {
                    let (x, y, high) = (cx + x, cy + y, c.clip.rect.h);
                    let top = c.clip.rect.y + dy - y;
                    let ink = color.first();
                    let (plain, line) = (
                        (Ink::new(ink), much_of(ink)),
                        whole(Rect::new(x, y, text.width(), text.height)),
                    );
                    let colors = match color {
                        Paint::Gradient(g) => Some(ramp(g, line, NONE)),
                        _ => None,
                    };
                    // Only of long ones is there much that doesn't show.
                    let lines = if text.height > high {
                        m.loose = false;
                        top..top + high
                    } else {
                        0.0..text.height
                    };
                    text.glyphs_in(lines, |g| {
                        let (ink, much) = inks
                            .partition_point(|i| i.0 <= g.at)
                            .checked_sub(1)
                            .map_or(plain, |i| (Ink::new(inks[i].1), much_of(inks[i].1)));
                        // Letters stand on whole pixels, and halves of them across.
                        let (halves, y) = (libm::floorf((x + g.x) * scale * 2.0 + 0.5) as i32, snap(y + g.y));
                        let Some(stamp) = self.letter(&g, g.size * scale, (halves & 1) as u8, stroke * scale) else {
                            return;
                        };
                        let (x, y) = ((halves >> 1) + stamp.left as i32, y + stamp.top as i32);
                        // A gradient has one colour for each letter, from its middle.
                        let ink = colors.as_ref().map_or(ink, |r| {
                            r.colors[along(r.at, x + stamp.w as i32 / 2 - line.x, y + stamp.h as i32 / 2 - line.y)]
                        });
                        let a = stamp.area(x, y).cut(inside);
                        if !a.empty() {
                            m.push(What::Mask(stamp, x as i16, y as i16), a, ink, much, clip)
                        }
                    });
                    continue;
                }
                Item::Backdrop { .. } | Item::Image { .. } => continue,
            };
            m.push(what, at.cut(inside), Ink::new(color), much_of(color), clip)
        }
        // Most have one shape, and the first of those a list is given takes room for four.
        m.ops.shrink_to_fit();
        m.shapes.shrink_to_fit();
        m.find_area();
        m
    }

    fn shape(&mut self, m: &mut Made, k: Corner, area: Area) -> u16 {
        let data = match self.corners.iter().find(|c| c.0 == k) {
            Some(c) => c.1.clone(),
            None => {
                let data = self.ready.get(k.name()).map_or_else(
                    || {
                        self.held += (k.w * k.h) as usize;
                        Much::Made(Rc::new(k.draw()))
                    },
                    |s| s.data,
                );
                self.corners.push((k, data.clone()));
                data
            }
        };
        m.shapes.push(Shape { data, k, area });
        m.shapes.len() as u16 - 1
    }
    fn icon(&mut self, on: u64, draw: impl FnOnce() -> Option<Mask>) -> Option<Rc<Stamp>> {
        if let Some(i) = self.icons.iter().find(|i| i.0 == on) {
            return i.1.clone();
        }
        let m = self
            .ready
            .get(on)
            .or_else(|| {
                let s = Stamp::new(draw()?);
                self.held += s.data.len();
                Some(s)
            })
            .map(Rc::new);
        self.icons.push((on, m.clone()));
        m
    }
    fn letter(&mut self, g: &Placed, px: f32, shift: u8, stroke: f32) -> Option<Rc<Stamp>> {
        let look = Look {
            font: g.font,
            make: g.make,
            px,
            stroke,
        };
        let on = self.looks.iter().rposition(|l| *l == look).unwrap_or_else(|| {
            self.looks.push(look);
            self.looks.len() - 1
        });
        let key = (on as u32) << 17 | g.id << 1 | shift as u32;
        let i = match self.letters.binary_search_by_key(&key, |l| l.key) {
            Ok(i) => i,
            Err(i) => {
                let look = &self.looks[on];
                let stamp = self.ready.get(look.name(g.id, shift)).or_else(|| {
                    let s = look.draw(g.id, shift)?;
                    self.held += s.data.len();
                    Some(s)
                });
                self.letters.insert(
                    i,
                    Letter {
                        key,
                        seen: true,
                        stamp: stamp.map(Rc::new),
                    },
                );
                i
            }
        };
        self.letters[i].seen = true;
        self.letters[i].stamp.clone()
    }
}

/// Scrolls by whole pixels.
fn whole(scale: f32) -> impl Fn(f64) -> f64 + Copy {
    move |v| libm::round(v * scale as f64) / scale as f64
}
/// The whole pixels in a length, and what's left of it.
fn part(v: f64, scale: f32) -> (i32, f32) {
    let whole = libm::round(v * scale as f64);
    (whole as i32, (v - whole / scale as f64) as f32)
}
impl Scrolls {
    fn new(s: &Scrolled, screen: Area, scale: f32) -> Self {
        let by = |start: f64, travel: f64| (part(start, scale).0 - part(travel, scale).0) as i16;
        Scrolls {
            by: [by(s.start.0, s.travel.0), by(s.start.1, s.travel.1)],
            view: small(near(s.view.rect, scale).cut(screen)),
        }
    }
}
/// What ends the picture that's opened there.
fn ending(frame: &Frame, at: usize) -> Option<Layer> {
    let mut deep = 0;
    for l in frame.cmds().skip(at).filter_map(|c| c.layer.as_deref().copied()) {
        if l == Layer::Open {
            deep += 1
        } else {
            deep -= 1
        }
        if deep == 0 {
            return Some(l);
        }
    }
    None
}
/// How much of what's next is there for something that nothing cuts off.
const OPEN: usize = 6;
/// All that a command comes to depends on, but for its items, in bits: comparing those takes no arithmetic.
fn whereabouts(c: &Cmd, (dx, dy, much, within): &Place) -> [u32; 26] {
    let mut out = [0; 26];
    let clip = |c: &Clip| {
        [
            c.rect.x, c.rect.y, c.rect.w, c.rect.h, c.shape.x, c.shape.y, c.shape.w, c.shape.h, c.r, c.smooth,
        ]
    };
    for (o, v) in out.iter_mut().zip(
        [c.x, c.y, c.opacity, *dx, *dy, *much]
            .into_iter()
            .chain(clip(&c.clip))
            .chain(clip(within)),
    ) {
        *o = v.to_bits()
    }
    out
}
/// To the nearest pixel. Things stand on 1024ths of a unit, and a pixel is hundreds of those, so this decides for what's right in the
/// middle and nothing else.
fn snap(v: f32, scale: f32) -> i32 {
    libm::floorf(v * scale + 0.501) as i32
}
fn near(r: Rect, scale: f32) -> Area {
    let snap = |v| snap(v, scale);
    Area {
        x: snap(r.x),
        y: snap(r.y),
        r: snap(r.right()),
        b: snap(r.bottom()),
    }
}
/// Whether all there is of it can be seen, across and down, with a pixel to spare.
fn is_free(c: &Cmd) -> [bool; 2] {
    let (a, b) = (c.clip.rect.grow(-1.0), c.bounds);
    [
        b.x >= a.x && b.right() <= a.right(),
        b.y >= a.y && b.bottom() <= a.bottom(),
    ]
}
/// What much of a frame has in common when it scrolls, so that it's worked out once: how far that is, and what it's cut down to.
struct Along {
    screen: Area,
    scale: f32,
    by: [f32; 2],
    whole: Option<[i16; 2]>,
    clip: [u32; 4],
    inside: Small,
}
impl Along {
    fn new(screen: Area, scale: f32) -> Self {
        Along {
            screen,
            scale,
            by: [0.0; 2],
            whole: Some([0; 2]),
            clip: [0; 4],
            inside: [0; 4],
        }
    }
    /// How many pixels that is, if it's a whole number of them.
    fn whole(&mut self, by: [f32; 2]) -> Option<[i16; 2]> {
        if self.by != by {
            let [x, y] = by.map(|v| v * self.scale);
            let near = [x, y].map(libm::roundf);
            let off = (x - near[0]).abs().max((y - near[1]).abs());
            self.by = by;
            self.whole = (off < 0.01).then(|| near.map(|v| v as i16))
        }
        self.whole
    }
    fn inside(&mut self, clip: [u32; 4], c: &Cmd, (dx, dy, _, within): &Place) -> Small {
        if self.clip != clip {
            let all = c.clip.rect.at(*dx, *dy).intersect(within.rect);
            (self.clip, self.inside) = (clip, small(near(all, self.scale).cut(self.screen)))
        }
        self.inside
    }
}
impl Made {
    /// Whether it's what it was made from, in a frame that's laid out as that was.
    fn is_still(&self, c: &Cmd, place: &Place) -> bool {
        let at = [c.x, c.y, c.opacity, place.0, place.1].map(f32::to_bits);
        self.id == c.id && Rc::ptr_eq(&self.items, &c.items) && self.at[..5] == at
    }
    /// Puts it where the same thing is now, if that's whole pixels away and nothing else about it is different.
    fn scroll(&mut self, c: &Cmd, place: &Place, new: &[u32], along: &mut Along) -> bool {
        if self.id != c.id || !Rc::ptr_eq(&self.items, &c.items) {
            return false;
        }
        let open = new.len() == OPEN;
        if self.at.len() != new.len() || self.at[2..6] != new[2..6] || !open && self.at[12..] != new[12..] {
            return false;
        }
        let was = |i: usize| f32::from_bits(self.at[i]);
        let Some(whole) = along.whole([c.x - was(0), c.y - was(1)]) else {
            return false;
        };
        if !open {
            let Clip { rect, shape, r, .. } = c.clip;
            // Round corners go along, or it's another shape that's left.
            // Sums can differ in their last bits, which is nowhere near a pixel.
            let near = |a: f32, b: f32| ((a - b) * along.scale).abs() < 0.01;
            if r > 0.0 && !(near(along.by[0], shape.x - was(10)) && near(along.by[1], shape.y - was(11))) {
                return false;
            }
            let clip = [rect.x, rect.y, rect.w, rect.h].map(f32::to_bits);
            if !self.loose {
                let free = is_free(c);
                let same = |i: usize| (clip[i], clip[i + 2]) == (self.at[6 + i], self.at[8 + i]);
                if (0..2).any(|i| !(self.free[i] && free[i] || whole[i] == 0 && same(i))) {
                    return false;
                }
                self.free = free
            }
            if clip != self.at[6..10] {
                self.inside = along.inside(clip, c, place);
                self.at[6..10].copy_from_slice(&clip)
            }
            (self.at[10], self.at[11]) = (shape.x.to_bits(), shape.y.to_bits())
        }
        (self.at[0], self.at[1]) = (new[0], new[1]);
        let [x, y] = whole;
        for o in &mut self.ops {
            o.area = at(o.area, x, y);
            if let What::Mask(_, left, top) = &mut o.what {
                (*left, *top) = (*left + x, *top + y)
            }
        }
        for s in &mut self.shapes {
            s.area = s.area.at((x as i32, y as i32))
        }
        self.find_area();
        true
    }
    fn find_area(&mut self) {
        let around = |a: Small, b: Small| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
        self.area = both(
            self.ops.iter().map(|o| o.area).reduce(around).unwrap_or_default(),
            self.inside,
        )
    }
    /// Whether something isn't among its `ops`, as none of it shows.
    fn skips(&mut self, at: Area, around: Area) -> bool {
        let out = at.cut(around).empty();
        self.loose &= !out || at.empty();
        out
    }
    fn push(&mut self, what: What, at: Area, ink: Ink, much: u32, clip: u16) {
        if !at.empty() && much > 0 {
            self.ops.push(Op {
                area: small(at),
                clip,
                ink,
                much: much as u8,
                what,
            })
        }
    }
}
impl Shape {
    /// Whether that's clear of its corners.
    fn within(&self, at: Small) -> bool {
        let (Shape { k, area: a, .. }, [x, y, r, b]) = (self, at.map(|v| v as i32));
        x >= a.x
            && r <= a.r
            && y >= a.y
            && b <= a.b
            && (x >= a.x + k.w && r <= a.r - k.w || y >= a.y + k.h && b <= a.b - k.h)
    }
}
fn moved(c: &Clip, x: f32, y: f32) -> Clip {
    Clip {
        rect: c.rect.at(x, y),
        shape: c.shape.at(x, y),
        ..*c
    }
}

const STEPS: usize = 64;
fn ramp(g: &Gradient, a: Area, shape: u16) -> Ramp {
    let colors = g
        .ramp(STEPS)
        .iter()
        .map(|c| Ink::new(Color::rgb((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)))
        .collect();
    // From the middle, those outwards go down one side only.
    let degrees = match g.shape {
        theme::Shape::Linear(d) => d,
        theme::Shape::Radial(..) => 180.0,
    };
    let ((sin, cos), w, h) = (
        libm::sincosf(degrees.to_radians()),
        (a.r - a.x) as f32,
        (a.b - a.y) as f32,
    );
    let long = ((w * sin).abs() + (h * cos).abs()).max(1.0);
    let whole = |v: f32| (v * 65536.0) as i32;
    Ramp {
        colors,
        at: (
            whole(0.5 - (w * sin - h * cos) / 2.0 / long),
            whole(sin / long),
            whole(-cos / long),
        ),
        shape,
    }
}
fn along(at: (i32, i32, i32), x: i32, y: i32) -> usize {
    ((at.0 + at.1 * x + at.2 * y).clamp(0, 65535) as usize * STEPS) >> 16
}

/// Part of a ring with round ends. Turns start at the top and go clockwise.
fn arc(size: f32, line: f32, from: f32, sweep: f32) -> Option<Stamp> {
    let (from, sweep) = if sweep < 0.0 {
        (from + sweep, -sweep)
    } else {
        (from, sweep)
    };
    if sweep <= 0.0 {
        return None;
    }
    let (mut p, r, n) = (Path::default(), (size - line) / 2.0, libm::ceilf(sweep * 24.0) as i32);
    for i in 0..=n {
        let (sin, cos) = libm::sincosf((from + sweep * i as f32 / n as f32) * core::f32::consts::TAU);
        let at = (size / 2.0 + r * sin, size / 2.0 - r * cos);
        if i == 0 { p.move_to(at) } else { p.line_to(at) }
    }
    let m = p.stroke(line)?;
    // Placed by the corner of the whole ring.
    let mut out = Mask {
        left: 0,
        top: 0,
        w: size as u32,
        h: size as u32,
        data: alloc::vec![0; size as usize * size as usize],
    };
    for y in 0..m.h as i32 {
        for x in 0..m.w as i32 {
            let (tx, ty) = (x + m.left, y + m.top);
            if tx >= 0 && ty >= 0 && tx < out.w as i32 && ty < out.h as i32 {
                out.data[(ty * out.w as i32 + tx) as usize] = m.data[(y * m.w as i32 + x) as usize]
            }
        }
    }
    Some(Stamp::new(out))
}

/// How much of a box is in each pixel of a row, from `x` on.
fn across(
    data: &[u8],
    k: Corner,
    a: Area,
    x: i32,
    y: i32,
    mut each: impl FnMut(usize, usize, Result<&[u8], (&[u8], usize)>),
    n: usize,
) {
    let down = (y - a.y).min(a.b - 1 - y).min(k.h - 1);
    let line = &data[(down * k.w) as usize..][..k.w as usize];
    let (from, to) = (x - a.x, x - a.x + n as i32);
    let (left, right) = (k.w.min(a.r - a.x), (a.r - a.x - k.w).max(k.w));
    if from < left {
        let e = to.min(left);
        each(0, (e - from) as usize, Ok(&line[from as usize..e as usize]))
    }
    let (s, e) = (from.max(left), to.min(right));
    if s < e {
        each((s - from) as usize, (e - s) as usize, Err((line, line.len() - 1)))
    }
    // The other side, from its edge inwards.
    let s = from.max(right);
    if s < to {
        each((s - from) as usize, (to - s) as usize, Err((line, usize::MAX)))
    }
}

impl Op {
    /// Where nothing shows through it in a row between `x` and `r`, for a box, which may be past its corners.
    fn solid(&self, middle: bool, (x, r): (i32, i32), shapes: &[Shape]) -> Option<(i32, i32)> {
        let What::Box(i) = self.what else { return None };
        let Shape { k, area: a, .. } = &shapes[i as usize];
        if k.line > 0 || k.blur > 0 {
            return None;
        }
        let (x, r) = if middle {
            (x.max(a.x), r.min(a.r))
        } else {
            (x.max(a.x + k.w), r.min(a.r - k.w))
        };
        (r > x).then_some((x, r))
    }
    fn row(
        &self,
        (x, y): (i32, i32),
        row: &mut [Pixel],
        some: &mut Vec<u8>,
        loops: Loops,
        whole: bool,
        (shapes, ramps): (&[Shape], &[Ramp]),
    ) {
        let (n, all_of) = (row.len(), self.much as u32);
        let cut = (!whole)
            .then(|| &shapes[self.clip as usize])
            .filter(|s| y < s.area.y + s.k.h || y >= s.area.b - s.k.h);
        match &self.what {
            What::Plain if cut.is_none() => (loops.fill)(row, self.ink, all_of),
            What::Mask(m, left, top) if cut.is_none() => {
                let from = (y - *top as i32) as usize * m.w as usize + (x - *left as i32) as usize;
                (loops.mask)(row, &m.data[from..from + n], self.ink, all_of)
            }
            What::Box(i) if cut.is_none() => {
                let Shape { data, k, area: a } = &shapes[*i as usize];
                across(
                    data,
                    *k,
                    *a,
                    x,
                    y,
                    |at, long, part| {
                        let row = &mut row[at..at + long];
                        match part {
                            Ok(line) => (loops.mask)(row, line, self.ink, all_of),
                            Err((line, usize::MAX)) => {
                                reversed(line, *a, x + at as i32, long, some);
                                (loops.mask)(row, some, self.ink, all_of)
                            }
                            Err((line, i)) => {
                                let much = (line[i] as u32 * all_of) >> 5;
                                if much > 0 {
                                    (loops.fill)(row, self.ink, much)
                                }
                            }
                        }
                    },
                    n,
                )
            }
            _ => {
                // How much of it there is in each pixel first, then what cuts it off.
                let mut all = core::mem::take(some);
                all.clear();
                all.resize(n, 32);
                let shape = |all: &mut [u8], Shape { data, k, area: a }: &Shape| {
                    across(
                        data,
                        *k,
                        *a,
                        x,
                        y,
                        |at, long, part| {
                            for (i, v) in all[at..at + long].iter_mut().enumerate() {
                                let m = match part {
                                    Ok(line) => line[i],
                                    Err((line, usize::MAX)) => line[(a.r - 1 - (x + (at + i) as i32)) as usize],
                                    Err((line, j)) => line[j],
                                };
                                *v = ((*v as u32 * m as u32) >> 5) as u8
                            }
                        },
                        n,
                    )
                };
                match &self.what {
                    What::Plain => {}
                    What::Mask(m, left, top) => {
                        let from = (y - *top as i32) as usize * m.w as usize + (x - *left as i32) as usize;
                        all.copy_from_slice(&m.data[from..from + n])
                    }
                    What::Box(i) => shape(&mut all, &shapes[*i as usize]),
                    What::Ramp(i) => shape(&mut all, &shapes[ramps[*i as usize].shape as usize]),
                }
                if let Some(c) = cut {
                    shape(&mut all, c)
                }
                if let What::Ramp(i) = &self.what {
                    let Ramp { colors, at, shape } = &ramps[*i as usize];
                    let a = shapes[*shape as usize].area;
                    for (i, (p, m)) in row.iter_mut().zip(&all).enumerate() {
                        *p = colors[along(*at, x + i as i32 - a.x, y - a.y)].over(*p, (*m as u32 * all_of) >> 5)
                    }
                } else {
                    (loops.mask)(row, &all, self.ink, all_of)
                }
                *some = all
            }
        }
    }
}
fn reversed(line: &[u8], a: Area, x: i32, n: usize, out: &mut Vec<u8>) {
    out.clear();
    out.extend((0..n as i32).map(|i| line[(a.r - 1 - x - i) as usize]))
}
