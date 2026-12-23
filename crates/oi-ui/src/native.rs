//! What a native host needs besides a window: files, pictures and emoji. The web has all of it built in.
use crate::{font::{self, Want}, image::{self, Data, Got, Pixels, Src}, task};
use alloc::vec::Vec;
use std::{io::Read, path::Path};

/// Hands over every font and picture that's been asked for. False if there was nothing to do.
pub fn serve() -> bool {
    let (fonts, pictures, files) = (font::wanted(), image::wanted(), task::wanted());
    let any = !fonts.is_empty() || !pictures.is_empty() || !files.is_empty();
    for (what, from) in fonts { font::deliver(what, if what == Want::Shaper { Some(Vec::new()) } else { fetch(&from) }) }
    for w in pictures { image::deliver(w.ix, decode(&w)) }
    for w in files { let data = fetch(&w.from); w.answer(data) }
    any
}

/// Reads what a page would fetch: from the working directory, or else the fonts that come with the library.
fn fetch(from: &str) -> Option<Vec<u8>> {
    let ours = from.strip_prefix("fonts/").map(|f| Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/web").join(f));
    let data = std::fs::read(from).ok().or_else(|| std::fs::read(ours?).ok())?;
    if !data.starts_with(&[0x1f, 0x8b]) { return Some(data) }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&data[..]).read_to_end(&mut out).ok()?;
    Some(out)
}

fn premultiply(rgba: &mut [u8]) { rgba.chunks_mut(4).for_each(|p| for c in 0..3 { p[c] = ((p[c] as u32 * p[3] as u32 + 127) / 255) as u8 }) }

fn decode(want: &image::Want) -> Option<Got> {
    let data = match &want.src { Src::At(from) => fetch(from)?, Src::Bytes(b) => b.to_vec() };
    if data.starts_with(b"\x89PNG") || data.starts_with(b"\xff\xd8") {
        let (w, h, all) = if data[0] == 0xff {
            use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
            let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&data[..]), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA));
            let pixels = d.decode().ok()?;
            let (w, h) = d.dimensions()?;
            (w, h, pixels)
        } else {
            let p = resvg::tiny_skia::Pixmap::decode_png(&data).ok()?;
            (p.width() as usize, p.height() as usize, p.take())
        };
        let natural = (w as f32, h as f32);
        let (sw, sh) = image::size(natural, false, want.room);
        return Some(Got { natural, vector: false, pixels: Pixels { w: sw, h: sh, data: Data::Bytes(image::shrink(&all, (w, h), (sw as usize, sh as usize))) } })
    }
    use resvg::{tiny_skia::{Pixmap, Transform}, usvg};
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).ok()?;
    let natural = (tree.size().width(), tree.size().height());
    let (w, h) = image::size(natural, true, want.room);
    let mut to = Pixmap::new(w, h)?;
    resvg::render(&tree, Transform::from_scale(w as f32 / natural.0, h as f32 / natural.1), &mut to.as_mut());
    Some(Got { natural, vector: true, pixels: Pixels { w, h, data: Data::Bytes(to.take()) } })
}

/// The system's emoji font, where it's one made of pictures: Noto on Linux, Apple's on a Mac.
pub use emoji::SYSTEM as EMOJI;
mod emoji {
    use crate::{raster::Mask, text::System};
    use oi_ui_shaper::Shaper;

    pub const SYSTEM: System = System { advance: |_| None, draw };
    const FILES: [&str; 4] = ["/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", "/usr/share/fonts/noto/NotoColorEmoji.ttf", "/usr/share/fonts/google-noto-color-emoji-fonts/NotoColorEmoji.ttf", "/System/Library/Fonts/Apple Color Emoji.ttc"];

    fn draw(s: &str, px: f32, _: u16, width: f32) -> Option<Mask> {
        let data = FILES.iter().find_map(|f| std::fs::read(f).ok())?;
        let mut shaper = Shaper::default();
        shaper.add(0, data.clone());
        // Flags and families are ligatures.
        let id = shaper.shape(s, &alloc::vec![0; s.chars().count()], 400.0).1.first()?.id;
        let face = ttf_parser::Face::parse(&data, 0).ok()?;
        let image = face.glyph_raster_image(ttf_parser::GlyphId(id as u16), u16::MAX)?;
        let mut d = png::Decoder::new(std::io::Cursor::new(image.data));
        d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut r = d.read_info().ok()?;
        let mut pixels = alloc::vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut pixels).ok()?;
        if info.color_type != png::ColorType::Rgba { return None }
        let (iw, ih) = (info.width as usize, info.height as usize);
        // As wide as leaves a little room either side, sitting a little below the baseline.
        let w = (width * 0.94) as usize;
        let h = (w * ih / iw).max(1);
        super::premultiply(&mut pixels);
        let out = crate::image::shrink(&pixels, (iw, ih), (w, h));
        Some(Mask { left: (width * 0.03) as i32, top: -((h as f32 + 0.72 * px) / 2.0) as i32, w: w as u32, h: h as u32, data: out })
    }
}
