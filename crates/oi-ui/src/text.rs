//! Shaping, wrapping and measuring, by parley.
use crate::{theme::TextStyle, window::{Live, Window}};
use alloc::{rc::Rc, sync::Arc, vec::Vec};
use core::cell::RefCell;
use parley::{FontContext, FontFamily, FontFamilyName, Layout, LayoutContext, LineHeight, StyleProperty, fontique::{Blob, FontInfoOverride}, style::FontWeight};

/// The default font: Noto Sans, split by script so each file stays small. Later entries are fallbacks.
pub(crate) const FONTS: [(&str, &[u8]); 4] = [
    ("oi", include_bytes!("../fonts/noto-sans-latin.ttf")),
    ("oi latin-ext", include_bytes!("../fonts/noto-sans-latin-ext.ttf")),
    ("oi greek", include_bytes!("../fonts/noto-sans-greek.ttf")),
    ("oi cyrillic", include_bytes!("../fonts/noto-sans-cyrillic.ttf")),
];

struct Fonts { fonts: FontContext, layouts: LayoutContext<()>, stack: Vec<FontFamilyName<'static>> }

local!(static CONTEXT: RefCell<Option<Fonts>> = RefCell::new(None));

fn load() -> Fonts {
    let mut fonts = FontContext::default();
    let stack = FONTS.iter().map(|(name, data)| {
        let data = Blob::new(Arc::new(*data));
        fonts.collection.register_fonts(data, Some(FontInfoOverride { family_name: Some(name), ..Default::default() }));
        FontFamilyName::Named((*name).into())
    }).collect();
    Fonts { fonts, layouts: LayoutContext::new(), stack }
}

/// Text ready to draw, before or after wrapping.
#[derive(Clone)]
pub struct Shaped { pub layout: Rc<Layout<()>>, pub min: f32, pub max: f32, pub height: f32, line: f32 }
impl PartialEq for Shaped { fn eq(&self, o: &Self) -> bool { Rc::ptr_eq(&self.layout, &o.layout) } }

/// Logical pixels in one unit of text size.
pub(crate) fn scale() -> f32 { Window::unit() * Live::text_scale() }

pub fn shape(text: &str, style: TextStyle) -> Shaped {
    let scale = scale();
    let line = style.line * scale;
    let mut layout = CONTEXT.with(|c| {
        let mut c = c.borrow_mut();
        let Fonts { fonts, layouts, stack } = c.get_or_insert_with(load);
        let mut b = layouts.ranged_builder(fonts, text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(FontFamily::List((&stack[..]).into())));
        b.push_default(StyleProperty::FontSize(style.size * scale));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
        b.push_default(StyleProperty::LetterSpacing(style.tracking * scale));
        b.push_default(StyleProperty::LineHeight(LineHeight::Absolute(line)));
        b.build(text)
    });
    let widths = layout.calculate_content_widths();
    layout.break_all_lines(None);
    // Rounded up so a box sized from its text never wraps that text.
    let ceil = |v: f32| libm::ceilf(v);
    Shaped { min: ceil(widths.min), max: ceil(widths.max), height: layout.height().max(line), line, layout: Rc::new(layout) }
}

impl Shaped {
    pub fn broken(&self, width: f32) -> Shaped {
        let mut layout = (*self.layout).clone();
        layout.break_all_lines(Some(width));
        Shaped { height: layout.height().max(self.line), layout: Rc::new(layout), ..*self }
    }
}
