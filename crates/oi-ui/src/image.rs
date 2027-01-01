//! Pictures: which there are, which are here, and how big each needs to be.
//!
//! Hosts do the decoding, a browser with what it already has. They're asked for a picture at the size
//! it shows at, so a photo from a camera takes no more memory than the thumbnail it becomes, and an SVG
//! is drawn afresh rather than stretched. Pictures nobody has looked at lately make room for others.
use crate::{
    Str,
    animate::clocks,
    element::Num,
    paint::{Item, Rect},
};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

/// Where a picture comes from: an address, or bytes built into the app. JPEG, PNG and SVG work everywhere.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Src {
    At(Str),
    Bytes(&'static [u8]),
}
impl From<Str> for Src {
    fn from(s: Str) -> Self {
        Src::At(s)
    }
}
impl From<&str> for Src {
    fn from(s: &str) -> Self {
        Src::At(s.into())
    }
}
impl From<String> for Src {
    fn from(s: String) -> Self {
        Src::At(s.into())
    }
}
impl From<&'static [u8]> for Src {
    fn from(b: &'static [u8]) -> Self {
        Src::Bytes(b)
    }
}
impl<const N: usize> From<&'static [u8; N]> for Src {
    fn from(b: &'static [u8; N]) -> Self {
        Src::Bytes(b)
    }
}

/// How a picture sits in a box of another shape.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    /// All over it, with what sticks out cut off.
    Cover,
    /// Whole, with room left over.
    Contain,
    /// Whole and all over it, out of shape.
    Stretch,
    /// Over and over, from the top left, this wide each.
    Tiled(f32),
    /// As high as the box, and over and over sideways.
    TileX,
    /// As wide as the box, and over and over downwards.
    TileY,
}
/// Over and over, each this wide: `<img src="weave.png" fit={tiled(8)} />`.
pub fn tiled(width: impl Into<Num>) -> Fit {
    Fit::Tiled(width.into().0)
}

impl Fit {
    /// Which ways it repeats.
    pub(crate) fn repeats(self) -> [bool; 2] {
        [
            matches!(self, Fit::Tiled(_) | Fit::TileX),
            matches!(self, Fit::Tiled(_) | Fit::TileY),
        ]
    }
    /// How large one of it is. Pictures have a shape, but no size of their own: unless this says so, any will do.
    pub(crate) fn one(self, aspect: f32) -> (f32, f32) {
        let w = if let Fit::Tiled(to) = self
            && to > 0.0
        {
            to
        } else {
            aspect
        };
        (w, w / aspect)
    }
    /// Where in a box it goes, and which part of it shows there: more than all of it where it repeats.
    pub(crate) fn lay(self, one: (f32, f32), w: f32, h: f32) -> (Rect, Rect) {
        let (across, down) = (w / one.0, h / one.1);
        let (kx, ky) = match self {
            Fit::Cover => (across.max(down), across.max(down)),
            Fit::Contain => (across.min(down), across.min(down)),
            Fit::Stretch => (across, down),
            Fit::Tiled(_) => (1.0, 1.0),
            Fit::TileX => (down, down),
            Fit::TileY => (across, across),
        };
        let (fw, fh) = ((one.0 * kx).max(1e-3), (one.1 * ky).max(1e-3));
        match self {
            Fit::Contain => (
                Rect::new((w - fw) / 2.0, (h - fh) / 2.0, fw, fh),
                Rect::new(0.0, 0.0, 1.0, 1.0),
            ),
            Fit::Cover => (
                Rect::new(0.0, 0.0, w, h),
                Rect::new((1.0 - w / fw) / 2.0, (1.0 - h / fh) / 2.0, w / fw, h / fh),
            ),
            _ => (Rect::new(0.0, 0.0, w, h), Rect::new(0.0, 0.0, w / fw, h / fh)),
        }
    }
}

/// A decoded picture. Bytes are RGBA with the colours multiplied by alpha.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Data,
}
pub enum Data {
    Bytes(Vec<u8>),
    /// Goes to the graphics card without passing through here.
    #[cfg(target_family = "wasm")]
    Bitmap(crate::web::Bitmap),
    /// Whoever draws has it.
    #[cfg(target_family = "wasm")]
    There,
}

/// A request to a host: the picture, at the `size` for `room` device pixels.
pub struct Want {
    pub ix: usize,
    pub src: Src,
    pub room: (f32, f32),
}
/// The answer. `natural` is how many pixels it has of its own, which only says how good it can look.
pub struct Got {
    pub natural: (f32, f32),
    pub vector: bool,
    pub pixels: Pixels,
}

const MOST: f32 = 4096.0;
/// Pictures out of sight are let go beyond this many bytes.
const BUDGET: usize = 96 << 20;

/// How big to make a picture that has to fill `room`. Photos only ever halve, so a box that's being
/// resized doesn't need a new one at each step.
pub fn size(natural: (f32, f32), vector: bool, room: (f32, f32)) -> (u32, u32) {
    let (w, h) = (natural.0.max(1.0), natural.1.max(1.0));
    let mut k = (room.0 / w).max(room.1 / h);
    if !vector {
        let mut half = 1.0;
        while half * 0.5 >= k && w.min(h) * half > 2.0 {
            half *= 0.5
        }
        k = half;
    }
    let k = k.min(MOST / w.max(h));
    (libm::roundf(w * k).max(1.0) as u32, libm::roundf(h * k).max(1.0) as u32)
}

/// A picture at one size. The same photo can be a thumbnail in one place and fill the screen in another.
struct Print {
    id: u32,
    pixels: Rc<Pixels>,
    seen: u32,
}
#[derive(Default)]
struct Entry {
    natural: Option<(f32, f32)>,
    vector: bool,
    failed: bool,
    /** Sizes on their way. */
    asked: Vec<(u32, u32)>,
    prints: Vec<Print>,
    /** Counts prints arriving. */
    version: u32,
}
#[derive(Default)]
struct Library {
    known: BTreeMap<Src, usize>,
    all: Vec<Entry>,
    queue: Vec<Want>,
    frame: u32,
    made: u32,
    /// How many real pixels go in a unit. Only here, so that each picture is made with as many of its own as will show.
    scale: f32,
}

impl Entry {
    /// The best print for a room: the smallest that's big enough, or else the biggest.
    fn best(&self, room: (f32, f32)) -> Option<usize> {
        let (w, h) = size(self.natural?, self.vector, room);
        let enough = (0..self.prints.len())
            .filter(|i| self.prints[*i].pixels.w >= w)
            // Some differ by a line only, as both are rounded.
            .min_by_key(|i| (self.prints[*i].pixels.w, self.prints[*i].pixels.h.abs_diff(h)));
        enough.or_else(|| (0..self.prints.len()).max_by_key(|i| self.prints[*i].pixels.w))
    }
}
local!(static LIBRARY: RefCell<Library> = RefCell::new(Library::default()));
fn library<R>(f: impl FnOnce(&mut Library) -> R) -> R {
    LIBRARY.with(|l| f(&mut l.borrow_mut()))
}

/// Starts over, for a new stage.
pub(crate) fn forget() {
    library(|l| *l = Library::default())
}
pub(crate) fn rescale(real_pixels: f32) {
    library(|l| l.scale = real_pixels)
}

/// What an element knows of its picture: how much wider it is than high, but not how many pixels it has, which mustn't matter to
/// any layout. `aspect` is `None` until it's here, and if it can't be had.
#[derive(Clone, Copy)]
pub(crate) struct Known {
    pub ix: usize,
    pub aspect: Option<f32>,
    pub version: u32,
    pub pending: bool,
}

/// Looks a picture up, asking for it the first time, for so much room in units. Tracked.
pub(crate) fn get(src: &Src, room: (f32, f32)) -> Known {
    clocks().images.it();
    library(|l| {
        let ix = *l.known.entry(src.clone()).or_insert_with(|| {
            l.all.push(Entry::default());
            l.queue.push(Want {
                ix: l.all.len() - 1,
                src: src.clone(),
                room: (room.0 * l.scale, room.1 * l.scale),
            });
            l.all.len() - 1
        });
        let e = &l.all[ix];
        Known {
            ix,
            aspect: e.natural.filter(|n| n.0 > 0.0 && n.1 > 0.0).map(|n| n.0 / n.1),
            version: e.version,
            pending: e.natural.is_none() && !e.failed,
        }
    })
}

/// How big a picture would be, in device pixels, with nothing cut off.
pub(crate) fn room(rect: &Rect, crop: &Rect, scale: f32) -> (f32, f32) {
    (rect.w * scale / crop.w, rect.h * scale / crop.h)
}

/// Goes through the pictures in a frame, asking for any that aren't here at the size they show at.
pub(crate) fn seen<'a>(items: impl Iterator<Item = &'a Item>) {
    library(|l| {
        if l.all.is_empty() {
            return;
        }
        l.frame += 1;
        let mut shown = Vec::new();
        for item in items {
            let Item::Image { ix, rect, crop, .. } = item else {
                continue;
            };
            let (e, room) = (&mut l.all[*ix], room(rect, crop, l.scale));
            let Some(natural) = e.natural else { continue };
            let best = e.best(room);
            if let Some(b) = best {
                e.prints[b].seen = l.frame
            }
            shown.push(*ix);
            let want = size(natural, e.vector, room);
            // One that's changing size stretches what it has, rather than making one for every step.
            let settled = !e.asked.contains(&want) && (!e.vector || e.asked.len() < 2);
            if e.failed || !settled || best.is_some_and(|b| (e.prints[b].pixels.w, e.prints[b].pixels.h) == want) {
                continue;
            }
            e.asked.push(want);
            if let Some((src, _)) = l.known.iter().find(|(_, i)| *i == ix) {
                l.queue.push(Want {
                    ix: *ix,
                    src: src.clone(),
                    room,
                })
            }
        }
        // Sizes a drawing has passed through won't come back.
        for ix in shown {
            let e = &mut l.all[ix];
            if e.vector && e.asked.is_empty() {
                e.prints.retain(|p| p.seen == l.frame)
            }
        }
        let bytes = |p: &Print| p.pixels.w as usize * p.pixels.h as usize * 4;
        let mut held: usize = l.all.iter().flat_map(|e| &e.prints).map(bytes).sum();
        while held > BUDGET {
            let Some((seen, id)) = l
                .all
                .iter()
                .flat_map(|e| &e.prints)
                .map(|p| (p.seen, p.id))
                .min()
                .filter(|p| p.0 < l.frame)
            else {
                break;
            };
            for e in &mut l.all {
                e.prints.retain(|p| {
                    let out = (p.seen, p.id) == (seen, id);
                    if out {
                        held -= bytes(p)
                    }
                    !out
                })
            }
        }
    })
}

/// What to fetch or make, once each. Not public, as it says how many real pixels that takes.
pub(crate) fn wanted() -> Vec<Want> {
    library(|l| core::mem::take(&mut l.queue))
}

/// Hands over what was asked for, or `None` if it can't be had.
pub(crate) fn deliver(ix: usize, got: Option<Got>) {
    if got.is_none() {
        let name = library(|l| {
            l.known.iter().find(|(_, i)| **i == ix).map(|(s, _)| match s {
                Src::At(s) => s.clone(),
                Src::Bytes(_) => "(embedded)".into(),
            })
        });
        crate::reactive::warn(format!("couldn't load image {}", name.unwrap_or_default()));
    }
    library(|l| l.take(ix, got));
    crate::animate::arrived(|c| c.images)
}
/// For what only draws: a picture the app has asked for under this number.
#[cfg(target_family = "wasm")]
pub(crate) fn put(ix: usize, got: Got) {
    library(|l| {
        if l.all.len() <= ix {
            l.all.resize_with(ix + 1, Entry::default)
        }
        l.take(ix, Some(got))
    })
}
impl Library {
    fn take(&mut self, ix: usize, got: Option<Got>) {
        let l = self;
        let Some(e) = l.all.get_mut(ix) else { return };
        let Some(g) = got else {
            // If it's there in another size, that will do. This one stays noted as asked for, so it isn't again.
            if e.prints.is_empty() {
                e.failed = true;
                e.asked.clear()
            }
            return;
        };
        let size = (g.pixels.w, g.pixels.h);
        (e.natural, e.vector) = (Some(g.natural), g.vector);
        e.asked.retain(|a| *a != size);
        e.prints.retain(|p| (p.pixels.w, p.pixels.h) != size);
        l.made += 1;
        e.prints.push(Print {
            id: l.made,
            pixels: Rc::new(g.pixels),
            seen: l.frame,
        });
        e.version += 1;
    }
}

/// The print to draw, and its number, if there is one yet.
pub(crate) fn print(ix: usize, room: (f32, f32)) -> Option<(u32, Rc<Pixels>)> {
    library(|l| {
        let e = l.all.get(ix)?;
        let p = &e.prints[e.best(room)?];
        Some((p.id, p.pixels.clone()))
    })
}
/// Whether each print is still held.
pub(crate) fn held() -> alloc::collections::BTreeSet<u32> {
    library(|l| l.all.iter().flat_map(|e| &e.prints).map(|p| p.id).collect())
}

/// For agents and tests.
#[cfg(any(target_family = "wasm", feature = "headless"))]
pub(crate) fn describe() -> String {
    library(|l| {
        let (here, coming) = (
            l.all.iter().map(|e| e.prints.len()).sum::<usize>(),
            l.all
                .iter()
                .map(|e| {
                    if e.natural.is_none() && !e.failed {
                        1
                    } else {
                        e.asked.len()
                    }
                })
                .sum::<usize>(),
        );
        if l.all.is_empty() {
            String::new()
        } else {
            format!("{here} pictures, {coming} on their way,")
        }
    })
}

/// Averages RGBA down to a smaller size.
#[cfg(native)]
pub(crate) fn shrink(from: &[u8], (iw, ih): (usize, usize), (w, h): (usize, usize)) -> Vec<u8> {
    let span = |at: usize, n: usize, of: usize| {
        let a = (at * of / n).min(of - 1);
        a..((at + 1) * of / n).clamp(a + 1, of)
    };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (ys, xs) = (span(y, h, ih), span(x, w, iw));
            let n = (ys.len() * xs.len()) as u32;
            let mut sum = [0u32; 4];
            for y in ys {
                for p in from[(y * iw + xs.start) * 4..(y * iw + xs.end) * 4].chunks(4) {
                    for c in 0..4 {
                        sum[c] += p[c] as u32
                    }
                }
            }
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}
