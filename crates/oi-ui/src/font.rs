//! Which fonts there are, and getting hold of the ones that aren't in the app.
//!
//! A character is drawn with the first font in the list that has it. If that font isn't here yet, its
//! letters stay blank but keep their room, and appear when it arrives; a `fallback` on any container
//! shows something else until then. Hosts do the fetching: they take `wanted` and `deliver` the answers.
use crate::animate::clocks;
use alloc::{format, string::String, vec::Vec};
use core::cell::RefCell;
use smallvec::SmallVec;

/// Where a font comes from, and so when. Files are TrueType or OpenType, gzipped or not. `covers` is a
/// CSS `unicode-range`: a font that isn't here yet can't say itself what it has.
///
/// The file can also be a list of further fonts, one `address range` a line, for a script too big for one.
#[derive(Clone, Copy, Debug)]
pub enum Font {
    /// Part of the app itself: always ready, but everyone downloads it before anything shows.
    Static(&'static [u8]),
    /// Fetched as the app starts, alongside everything else.
    Eager { from: &'static str, covers: &'static str },
    /// Fetched the first time some text needs it.
    Lazy { from: &'static str, covers: &'static str },
    /// One of those with a name, for text styles that ask for it as their `font`. What it hasn't got comes from those without.
    Named(&'static str, &'static Font),
}

/// What the fonts that come with this cover, for an app that wants some of them from the start.
pub const LATIN: &str = "20-7e,a0-ff,131,152-153,2bb-2bc,2c6,2da,2dc,2000-206f,20ac,2122,2191,2193,2212,2215,feff,fffd";

pub const VIETNAMESE: &str = "300-301,303-304,308-309,323,329,1ea0-1ef9";
pub const GREEK: &str = "370-377,37a-37f,384-38a,38c,38e-3a1,3a3-3ff";
pub const CYRILLIC: &str = "400-45f,490-491,4b0-4b1,2116";

/// English and western Europe, in the app.
pub static ENGLISH: &[Font] = &[Font::Static(include_bytes!("../fonts/noto-sans-latin.ttf"))];
/// Every list ends with these. They cost nothing until some text needs them.
static WORLD: &[Font] = &[
    Font::Named(
        "mono",
        &Font::Lazy {
            from: "fonts/mono.ttf.gz",
            covers: LATIN,
        },
    ),
    Font::Lazy {
        from: "fonts/latin.ttf.gz",
        covers: LATIN,
    },
    Font::Lazy {
        from: "fonts/latin-ext.ttf.gz",
        covers: "100-2ba,2bd-2c5,2c7-2cc,2ce-2d7,2dd-2ff,1d00-1dbf,1e00-1e9f,1ef2-1eff,2020,20a0-20ab,20ad-20c0,2113,2c60-2c7f,a720-a7ff",
    },
    Font::Lazy {
        from: "fonts/vietnamese.ttf.gz",
        covers: VIETNAMESE,
    },
    Font::Lazy {
        from: "fonts/greek.ttf.gz",
        covers: GREEK,
    },
    Font::Lazy {
        from: "fonts/greek-ext.ttf.gz",
        covers: "1f00-1fff",
    },
    Font::Lazy {
        from: "fonts/cyrillic.ttf.gz",
        covers: CYRILLIC,
    },
    Font::Lazy {
        from: "fonts/cyrillic-ext.ttf.gz",
        covers: "460-52f,1c80-1c8a,20b4,2de0-2dff,a640-a69f,fe2e-fe2f",
    },
    Font::Lazy {
        from: "fonts/arabic.ttf.gz",
        covers: "600-6ff,750-77f,870-88e,890-891,897-8e1,8e3-8ff,200c-200e,2e41,fb50-fdff,fe70-fe74,fe76-fefc",
    },
    Font::Lazy {
        from: "fonts/hebrew.ttf.gz",
        covers: "590-5ff,fb1d-fb4f",
    },
    Font::Lazy {
        from: "fonts/devanagari.ttf.gz",
        covers: "900-97f,1cd0-1cf4,1cf7-1cf9,20f0,a830-a839,a8e0-a8ff,11b00-11b0a",
    },
    Font::Lazy {
        from: "fonts/thai.ttf.gz",
        covers: "e01-e5b",
    },
    Font::Lazy {
        from: "fonts/korean/index.gz",
        covers: "3131-318e,3200-321e,3260-327f,ac00-d7a3",
    },
    Font::Lazy {
        from: "fonts/japanese/index.gz",
        covers: "2460-24ff,2e80-312f,3190-9fff,f900-faff,fe30-fe4f,ff00-ffef,1f200-1f2ff,20000-2ffff",
    },
];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum State {
    Ready,
    Listed,
    Asked,
    Idle,
    Failed,
}

struct Entry {
    data: &'static [u8],
    from: String,
    covers: Vec<(u32, u32)>,
    state: State,
    name: &'static str,
}

/// Something a host should fetch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    Font(usize),
    /** The full text shaper, for scripts whose letters join, stack or run right to left. */
    Shaper,
    /** Whichever of the system's fonts has this character. */
    System(char),
}

#[derive(Default)]
struct Library {
    fonts: Vec<Entry>,
    queue: Vec<(Want, String)>,
    shaper: Option<State>,
    /** Whether to look among the system's fonts, and what's being looked for or wasn't there. */
    system: bool,
    sought: Option<char>,
    missing: Vec<char>,
}
local!(static LIBRARY: RefCell<Library> = RefCell::new(Library::default()));

fn library<R>(f: impl FnOnce(&mut Library) -> R) -> R {
    LIBRARY.with(|l| {
        let mut l = l.borrow_mut();
        // Hosts always install a list, so an app that brings its own doesn't carry this one. Tests needn't.
        #[cfg(feature = "headless")]
        if l.fonts.is_empty() {
            l.install(ENGLISH)
        }
        f(&mut l)
    })
}

impl Library {
    fn install(&mut self, first: &[Font]) {
        *self = Library {
            system: self.system,
            shaper: self.shaper.filter(|s| *s == State::Ready),
            ..Default::default()
        };
        for f in first.iter().chain(WORLD) {
            self.add(*f, "")
        }
    }
    fn add(&mut self, f: Font, name: &'static str) {
        match f {
            Font::Named(name, f) => self.add(*f, name),
            Font::Static(data) => self.fonts.push(Entry {
                data,
                from: String::new(),
                covers: Vec::new(),
                state: State::Ready,
                name,
            }),
            Font::Eager { from, covers } => {
                self.fonts.push(Entry {
                    data: &[],
                    from: from.into(),
                    covers: ranges(covers),
                    state: State::Idle,
                    name,
                });
                self.ask(self.fonts.len() - 1)
            }
            Font::Lazy { from, covers } => self.fonts.push(Entry {
                data: &[],
                from: from.into(),
                covers: ranges(covers),
                state: State::Idle,
                name,
            }),
        }
    }
    fn ask(&mut self, ix: usize) {
        let e = &mut self.fonts[ix];
        if e.state == State::Idle {
            e.state = State::Asked;
            self.queue.push((Want::Font(ix), e.from.clone()))
        }
    }
}

fn ranges(css: &str) -> Vec<(u32, u32)> {
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("U+").trim_start_matches("u+"), 16).ok();
    let mut out: Vec<_> = css
        .split(',')
        .filter_map(|r| {
            let (a, b) = r.split_once('-').unwrap_or((r, r));
            Some((hex(a)?, hex(b)?))
        })
        .collect();
    out.sort_unstable();
    out
}

/// Sets the app's fonts, before anything is drawn. Those for other scripts follow by themselves.
pub fn install(fonts: &[Font]) {
    LIBRARY.with(|l| l.borrow_mut().install(fonts));
    crate::text::forget();
}

/// Whoever calls this runs again whenever a font arrives, or is given up on.
pub(crate) fn watch() {
    clocks().fonts.it();
}

/// What to fetch, once each.
pub fn wanted() -> Vec<(Want, String)> {
    library(|l| core::mem::take(&mut l.queue))
}

/// Hands over what was fetched, unzipped. `None` gives up, and text that wanted it shows boxes.
pub fn deliver(want: Want, data: Option<Vec<u8>>) {
    let failed = data.is_none();
    match want {
        Want::Shaper => library(|l| l.shaper = Some(if failed { State::Failed } else { State::Ready })),
        Want::System(c) => library(|l| {
            l.sought = None;
            let data: &'static [u8] = data.map_or(&[], |d| d.leak());
            if ttf_parser::Face::parse(data, 0).is_ok_and(|f| f.glyph_index(c).is_some()) {
                l.fonts.push(Entry {
                    data,
                    from: String::new(),
                    covers: Vec::new(),
                    state: State::Ready,
                    name: "",
                })
            } else {
                l.missing.push(c)
            }
        }),
        Want::Font(ix) => {
            // Fonts stay for good, so everything made from them can simply point into them.
            let data: &'static [u8] = data.map_or(&[], |d| d.leak());
            library(|l| {
                let Some(e) = l.fonts.get_mut(ix) else { return };
                e.state = if failed { State::Failed } else { State::Ready };
                // A list of fonts rather than a font: plain text, where a font starts with a version number.
                let list = data
                    .first()
                    .is_some_and(|b| b.is_ascii_hexdigit() || b.is_ascii_lowercase())
                    && !data.starts_with(b"true");
                if list && let Ok(list) = core::str::from_utf8(data) {
                    e.state = State::Listed;
                    let base = e.from.rfind('/').map_or("", |i| &e.from[..=i]).into();
                    let (base, name): (String, _) = (base, e.name);
                    for (from, covers) in list.lines().filter_map(|l| l.split_once(' ')) {
                        l.fonts.push(Entry {
                            data: &[],
                            from: format!("{base}{from}"),
                            covers: ranges(covers),
                            state: State::Idle,
                            name,
                        })
                    }
                } else {
                    e.data = data
                }
            })
        }
    }
    if failed && !matches!(want, Want::System(_)) {
        crate::reactive::warn(format!(
            "couldn't load font {want:?}; text that needs it will show as boxes"
        ))
    }
    let version = clocks().fonts;
    let next = *version.peek() + 1;
    version.set(next);
}

/// Whether anything is on its way. Tracked, for showing it.
pub fn loading() -> bool {
    watch();
    library(|l| l.sought.is_some() || l.shaper == Some(State::Asked) || l.fonts.iter().any(|f| f.state == State::Asked))
}

pub(crate) enum Pick {
    Font(u16),
    /** On its way. */
    Soon,
    Nowhere,
}

/// The font for a character, asking for it if it isn't here.
pub(crate) fn pick(c: char, name: &str, mut has: impl FnMut(u16, &'static [u8]) -> bool) -> Pick {
    library(|l| {
        let u = c as u32;
        let order = (0..l.fonts.len())
            .filter(|i| !name.is_empty() && l.fonts[*i].name == name)
            .chain((0..l.fonts.len()).filter(|i| l.fonts[*i].name.is_empty()));
        for ix in order.collect::<SmallVec<[usize; 16]>>() {
            let e = &l.fonts[ix];
            match e.state {
                State::Ready => {
                    if (e.covers.is_empty() || covered(&e.covers, u)) && has(ix as u16, e.data) {
                        return Pick::Font(ix as u16);
                    }
                }
                State::Listed | State::Failed => {}
                State::Asked | State::Idle => {
                    if covered(&e.covers, u) {
                        l.ask(ix);
                        return Pick::Soon;
                    }
                }
            }
        }
        if !l.system || l.missing.contains(&c) {
            return Pick::Nowhere;
        }
        // One at a time: the font that has this one probably has its neighbours too.
        if l.sought.is_none() {
            l.sought = Some(c);
            l.queue.push((Want::System(c), String::from(c)))
        }
        Pick::Soon
    })
}
/// Lets text fall back on fonts installed on this computer, which the host then has to find.
#[cfg(native)]
pub fn seek_system(on: bool) {
    library(|l| l.system = on)
}
fn covered(r: &[(u32, u32)], c: u32) -> bool {
    let i = r.partition_point(|r| r.0 <= c);
    i > 0 && c <= r[i - 1].1
}

/// The one that says how high a line's letters are: the first of its name that's here, or the first of all.
pub(crate) fn first(name: &str) -> u16 {
    library(|l| {
        l.fonts
            .iter()
            .position(|e| e.name == name && !e.data.is_empty())
            .unwrap_or(0) as u16
    })
}
/// The number of this very font here, which it gets if it's new.
#[cfg(not(bare))]
pub(crate) fn find_or_add(data: &[u8]) -> u16 {
    library(|l| {
        let at = l.fonts.iter().position(|e| e.data == data);
        at.unwrap_or_else(|| {
            // Only what was sent here uses it, so it stands for no characters.
            l.fonts.push(Entry {
                data: data.to_vec().leak(),
                from: String::new(),
                covers: Vec::from([(u32::MAX, u32::MAX)]),
                state: State::Ready,
                name: "",
            });
            l.fonts.len() - 1
        }) as u16
    })
}
pub(crate) fn data(ix: u16) -> &'static [u8] {
    library(|l| l.fonts[ix as usize].data)
}

/// Whether the full shaper is here: `None` while it's coming.
pub(crate) fn shaper() -> Option<bool> {
    // Nor could it be fetched.
    #[cfg(bare)]
    return Some(false);
    #[cfg(native)]
    if !HOLD.with(core::cell::Cell::get) {
        return Some(true);
    }
    #[cfg(not(bare))]
    library(|l| match l.shaper {
        Some(State::Ready) => Some(true),
        Some(State::Failed) => Some(false),
        Some(_) => None,
        None => {
            l.shaper = Some(State::Asked);
            l.queue.push((Want::Shaper, "shaper.wasm".into()));
            None
        }
    })
}
#[cfg(native)]
local!(static HOLD: core::cell::Cell<bool> = core::cell::Cell::new(false));
/// Has native builds, which link the shaper, wait for it as the web does.
#[cfg(feature = "headless")]
pub(crate) fn hold(on: bool) {
    HOLD.with(|h| h.set(on))
}

/// A font that's here, for pages that need it too: its data, what it covers as CSS has it, and its name.
#[cfg(target_family = "wasm")]
pub(crate) fn ready(ix: usize) -> Option<(&'static [u8], String, &'static str)> {
    library(|l| {
        l.fonts.get(ix).filter(|e| !e.data.is_empty()).map(|e| {
            let css: Vec<_> = e.covers.iter().map(|(a, b)| format!("U+{a:x}-{b:x}")).collect();
            (
                e.data,
                if css.is_empty() {
                    "U+0-10ffff".into()
                } else {
                    css.join(",")
                },
                e.name,
            )
        })
    })
}
