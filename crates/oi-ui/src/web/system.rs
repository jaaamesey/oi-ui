//! What only the browser has: files from the network, the full shaper, and letters of the system's own fonts.
use super::*;
use crate::{raster::Mask, text::Full};
use js_sys::Reflect;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = DecompressionStream)]
    type Unzip;
    #[wasm_bindgen(constructor, js_class = "DecompressionStream")]
    fn new(format: &str) -> Unzip;
}

/// Tries a few times, as networks come and go.
pub(super) async fn fetch(from: &str) -> Option<Vec<u8>> {
    for pause in [500, 3000, 0] {
        if let Ok(data) = fetch_once(from).await {
            return Some(data);
        }
        if pause == 0 {
            break;
        }
        let wait = js_sys::Promise::new(&mut |done, _| {
            set_timeout(&done, pause);
        });
        let _ = JsFuture::from(wait).await;
    }
    None
}

async fn fetch_once(from: &str) -> Result<Vec<u8>, JsValue> {
    let answer: dom::Response = JsFuture::from(get(from)).await?.unchecked_into();
    if !answer.ok() {
        return Err(JsValue::NULL);
    }
    let data = js_sys::Uint8Array::new(&JsFuture::from(answer.array_buffer()?).await?).to_vec();
    if !data.starts_with(&[0x1f, 0x8b]) {
        return Ok(data);
    }
    // Zipped as a file rather than by the server, so it's small wherever it's hosted.
    let zipped = dom::Response::new_with_opt_u8_array(Some(&mut data.clone()))?
        .body()
        .ok_or(JsValue::NULL)?;
    let plain = zipped.pipe_through(Unzip::new("gzip").unchecked_ref());
    let plain = dom::Response::new_with_opt_readable_stream(Some(&plain))?.array_buffer()?;
    Ok(js_sys::Uint8Array::new(&JsFuture::from(plain).await?).to_vec())
}

/// `oi-ui-shaper`, as a wasm module of its own. Numbers go in and out through its memory.
struct Module {
    memory: js_sys::WebAssembly::Memory,
    input: js_sys::Function,
    font: js_sys::Function,
    shape: js_sys::Function,
    output: js_sys::Function,
}
local!(static SHAPER: RefCell<Option<Module>> = RefCell::new(None));

/// Has text shaped by it from here on. False if it's no good.
pub(super) async fn shape_with(data: &[u8]) -> bool {
    let made = Module::load(data).await.ok();
    let works = made.is_some();
    SHAPER.with(|s| *s.borrow_mut() = made);
    works
}
impl Module {
    async fn load(data: &[u8]) -> Result<Self, JsValue> {
        let made = JsFuture::from(js_sys::WebAssembly::instantiate_buffer(data, &js_sys::Object::new())).await?;
        let exports = Reflect::get(&Reflect::get(&made, &"instance".into())?, &"exports".into())?;
        let get = |name: &str| Reflect::get(&exports, &name.into());
        Ok(Module {
            memory: get("memory")?.unchecked_into(),
            input: get("input")?.unchecked_into(),
            font: get("font")?.unchecked_into(),
            shape: get("shape")?.unchecked_into(),
            output: get("output")?.unchecked_into(),
        })
    }
    fn bytes(&self, at: JsValue, len: usize) -> js_sys::Uint8Array {
        js_sys::Uint8Array::new_with_byte_offset_and_length(
            &self.memory.buffer(),
            at.as_f64().unwrap_or(0.0) as u32,
            len as u32,
        )
    }
    fn give(&self, data: &[u8]) -> Option<()> {
        let at = self.input.call1(&JsValue::NULL, &(data.len() as u32).into()).ok()?;
        self.bytes(at, data.len()).copy_from(data);
        Some(())
    }
}
pub(crate) fn shaper_font(ix: u16, data: &[u8]) {
    SHAPER.with(|s| {
        s.borrow().as_ref().and_then(|m| {
            m.give(data)?;
            m.font.call1(&JsValue::NULL, &ix.into()).ok()
        })
    });
}
pub(crate) fn shape(text: &str, fonts: &[[u16; 2]], makes: &str) -> (bool, Vec<Full>) {
    SHAPER
        .with(|s| {
            s.borrow().as_ref().and_then(|m| {
                let mut input = [text, makes].concat().into_bytes();
                input.extend(fonts.iter().flatten().flat_map(|f| f.to_le_bytes()));
                m.give(&input)?;
                let n = m
                    .shape
                    .call2(
                        &JsValue::NULL,
                        &(text.len() as u32).into(),
                        &(makes.len() as u32).into(),
                    )
                    .ok()?
                    .as_f64()? as i32;
                let out = m
                    .bytes(
                        m.output.call0(&JsValue::NULL).ok()?,
                        n.unsigned_abs() as usize * size_of::<Full>(),
                    )
                    .to_vec();
                let glyph = |g: &[u8]| {
                    let v = |i: usize| i32::from_le_bytes([g[i * 4], g[i * 4 + 1], g[i * 4 + 2], g[i * 4 + 3]]);
                    Full {
                        font: v(0),
                        id: v(1),
                        at: v(2),
                        level: v(3),
                        advance: v(4),
                        x: v(5),
                        y: v(6),
                    }
                };
                Some((
                    n < 0,
                    out.as_chunks::<{ size_of::<Full>() }>()
                        .0
                        .iter()
                        .map(|g| glyph(g))
                        .collect(),
                ))
            })
        })
        .unwrap_or_default()
}

local!(static SKETCH: RefCell<Option<dom::OffscreenCanvasRenderingContext2d>> = RefCell::new(None));
/// A scratch canvas, for what only the browser can draw.
fn sketch<R>(f: impl FnOnce(&dom::OffscreenCanvasRenderingContext2d) -> Option<R>) -> Option<R> {
    SKETCH.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_none() {
            let canvas = dom::OffscreenCanvas::new(1, 1).ok()?;
            let often = js_sys::Object::new();
            let _ = Reflect::set(&often, &"willReadFrequently".into(), &true.into());
            *s = Some(
                canvas
                    .get_context_with_context_options("2d", &often)
                    .ok()??
                    .unchecked_into(),
            );
        }
        f(s.as_ref()?)
    })
}
const SYSTEM_FONTS: &str = "\"Apple Color Emoji\",\"Segoe UI Emoji\",\"Noto Color Emoji\",system-ui,sans-serif";
pub(super) fn advance(s: &str) -> Option<f32> {
    sketch(|c| {
        c.set_font(&format!("100px {SYSTEM_FONTS}"));
        Some(c.measure_text(s).ok()?.width() as f32 / 100.0)
    })
}
pub(super) fn draw(s: &str, px: f32, weight: u16, width: f32) -> Option<Mask> {
    sketch(|c| {
        let (w, h, base) = (
            libm::ceilf(width + px * 0.2) as u32,
            libm::ceilf(px * 1.6) as u32,
            libm::ceilf(px * 1.2),
        );
        let canvas = c.canvas();
        // Setting the size clears it, and everything set on it.
        canvas.set_width(w);
        canvas.set_height(h);
        c.set_font(&format!("{weight} {px}px {SYSTEM_FONTS}"));
        c.set_text_align("center");
        let left = libm::floorf(px * 0.1);
        c.fill_text(s, (left + width / 2.0) as f64, base as f64).ok()?;
        let data = c.get_image_data(0.0, 0.0, w as f64, h as f64).ok()?.data().0;
        let mut data = data;
        data.chunks_mut(4).for_each(|p| {
            for c in 0..3 {
                p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8
            }
        });
        Some(Mask {
            left: -left as i32,
            top: -base as i32,
            w,
            h,
            data,
        })
    })
}

