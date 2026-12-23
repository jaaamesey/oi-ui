//! The part of text that few apps need at first and that weighs the most: bidirectional ordering, and
//! full OpenType shaping by HarfRust. Native builds link it; on the web it's a file of its own.
#![cfg_attr(target_family = "wasm", no_std)]
extern crate alloc;
use alloc::vec::Vec;
use harfrust::{Buffer, Direction, Font, ShapeOptions, ShaperFont, Tag, shape};
use unicode_bidi::BidiInfo;

/// Stands for "no font has this character yet". It comes back as a glyph of its own, for the caller to fill in.
pub const NO_FONT: u16 = u16::MAX;

/// Numbers only, so it crosses between two wasm modules as it is. In font units; `at` is the byte the glyph's cluster starts at.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph { pub font: i32, pub id: i32, pub at: i32, pub level: i32, pub advance: i32, pub x: i32, pub y: i32 }

struct Face { font: Font, at: Option<(f32, Font)> }
#[derive(Default)]
pub struct Shaper { faces: Vec<Option<Face>>, buffer: Option<Buffer> }

impl Shaper {
    pub fn add(&mut self, ix: usize, data: Vec<u8>) {
        if self.faces.len() <= ix { self.faces.resize_with(ix + 1, || None) }
        self.faces[ix] = Font::new(data, 0).map(|font| Face { font, at: None });
    }

    /// Whether the text runs right to left, and its glyphs: clusters in reading order, each one's glyphs left to right.
    /// `fonts` has one entry per character.
    pub fn shape(&mut self, text: &str, fonts: &[u16], weight: f32) -> (bool, Vec<Glyph>) {
        let bidi = BidiInfo::new(text, None);
        let rtl = bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl());
        let mut out = Vec::new();
        let mut buffer = self.buffer.take().unwrap_or_default();
        let chars: Vec<(usize, u16)> = text.char_indices().zip(fonts).map(|((i, _), f)| (i, *f)).collect();
        for run in chars.chunk_by(|a, b| a.1 == b.1 && a.1 != NO_FONT && bidi.levels[a.0] == bidi.levels[b.0]) {
            let ((from, font), level) = (run[0], bidi.levels[run[0].0]);
            let last = run[run.len() - 1].0;
            let to = last + text[last..].chars().next().map_or(0, char::len_utf8);
            let blank = Glyph { font: -1, id: -1, at: from as i32, level: level.number() as i32, advance: 0, x: 0, y: 0 };
            let Some(face) = self.faces.get_mut(font as usize).and_then(Option::as_mut) else { out.extend(run.iter().map(|c| Glyph { at: c.0 as i32, ..blank })); continue };
            if face.at.as_ref().is_none_or(|a| a.0 != weight) { face.at = Some((weight, face.font.instance_builder().variations([(Tag::new(b"wght"), weight)]).build())) }
            buffer.reset();
            buffer.push_str(&text[from..to]);
            // Letters join across runs too.
            buffer.set_pre_context(&text[..from]);
            buffer.set_post_context(&text[to..]);
            buffer.guess_segment_properties();
            buffer.set_direction(if level.is_rtl() { Direction::RightToLeft } else { Direction::LeftToRight });
            if shape(&ShaperFont::new(&face.at.as_ref().unwrap().1), &mut buffer, ShapeOptions::new()).is_err() { out.extend(run.iter().map(|c| Glyph { at: c.0 as i32, ..blank })); continue }
            let start = out.len();
            out.extend(buffer.glyph_infos().iter().zip(buffer.glyph_positions()).map(|(i, p)| Glyph { font: font as i32, id: i.glyph_id as i32, at: from as i32 + i.cluster as i32, level: level.number() as i32, advance: p.x_advance, x: p.x_offset, y: p.y_offset }));
            // Shaped text comes left to right. Turn the clusters round, but not what's in them.
            if level.is_rtl() {
                out[start..].reverse();
                out[start..].chunk_by_mut(|a, b| a.at == b.at).for_each(<[Glyph]>::reverse);
            }
        }
        self.buffer = Some(buffer);
        (rtl, out)
    }
}

/// The same, for another wasm module to call: write into `input`, call, read what comes back.
#[cfg(target_family = "wasm")]
mod exports {
    use super::*;
    #[global_allocator]
    static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;
    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! { core::arch::wasm32::unreachable() }

    struct State { shaper: Shaper, input: Vec<u8>, output: Vec<Glyph> }
    static mut STATE: State = State { shaper: Shaper { faces: Vec::new(), buffer: None }, input: Vec::new(), output: Vec::new() };
    #[allow(clippy::mut_from_ref)]
    // SAFETY: wasm without atomics has one thread, and no export calls another.
    fn state() -> &'static mut State { unsafe { &mut *&raw mut STATE } }

    #[unsafe(no_mangle)]
    pub extern "C" fn input(len: usize) -> *mut u8 { let s = state(); s.input = alloc::vec![0; len]; s.input.as_mut_ptr() }
    #[unsafe(no_mangle)]
    pub extern "C" fn font(ix: usize) { let s = state(); s.shaper.add(ix, core::mem::take(&mut s.input)) }
    /// The input holds `text` bytes of text, then a font for each character. Returns the glyph count, negative if right to left.
    #[unsafe(no_mangle)]
    pub extern "C" fn shape(text: usize, weight: f32) -> i32 {
        let s = state();
        let (text, fonts) = s.input.split_at(text);
        let fonts: Vec<u16> = fonts.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let (rtl, glyphs) = s.shaper.shape(core::str::from_utf8(text).unwrap_or(""), &fonts, weight);
        s.output = glyphs;
        let n = s.output.len() as i32;
        if rtl { -n } else { n }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn output() -> *const Glyph { state().output.as_ptr() }
}
