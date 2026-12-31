//! The browser host: a canvas that fills the page, and over it invisible text inputs, which are the real
//! ones, so keyboards, input methods, dictation, autocorrect and the clipboard all work natively. Screen
//! readers also find a button there. Pressing it mirrors the rest of what the interface means to the DOM.
mod apart;
use crate::{
    Font, Signal, Str,
    element::{Cursor, Role},
    font::{self, Want},
    gpu::{Backend, Gpu},
    image::{self, Data, Got, Pixels, Src},
    raster::Mask,
    reactive::writes,
    semantics::{self, Node},
    stage::{Drawn, Event, Foreign, Next, Stage},
    text::{self, Full},
    window::{FOREIGN, Window},
};
use alloc::{
    boxed::Box,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use core::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;
use web_sys as dom;

type Agreed = (u32, Str, (usize, usize), (u32, u32));
struct Host {
    /// Whether the page mirrors everything, or only text fields. That's until someone presses `offer`, which is there for screen readers.
    whole: bool,
    offer: dom::HtmlElement,
    /// Focus gets here when it comes back from what's after the app.
    end: dom::HtmlElement,
    /// Whether Tab has been to `offer`, which nobody can see, so it goes there once.
    offered: bool,
    stage: Stage,
    /// `None` while the browser has taken the graphics device away.
    screen: Option<Screen>,
    canvas: dom::HtmlCanvasElement,
    /// Lies over the canvas and takes the input.
    pad: dom::HtmlElement,
    /// What the browser scrolls by itself, over that.
    apart: apart::Loose,
    mirror: dom::HtmlElement,
    /// Holds what's in the mirror, and moves it all at once when it scrolls. Where that is, and what's in it is placed from there.
    moved: dom::HtmlElement,
    shift: (f32, f32),
    nodes: BTreeMap<u32, (dom::HtmlElement, Option<Node>)>,
    cursor: Cursor,
    /// What had focus when the finger went down.
    touched: Option<u32>,
    /// The field a finger lifted from.
    lifted: Option<u32>,
    /// When the page was last brought in line, how much had been written by then, and what had focus.
    synced: (f64, u64, Option<u32>),
    /// The focused field, the text and selection it was last given, and that selection as the browser has it.
    agreed: Option<Agreed>,
    /// When a wheel last turned.
    wheeled: f64,
    /// The page's own elements that show inside the interface, and where.
    foreign: Vec<Foreign>,
    times: Times,
}
/// What the longest frame took since that was last asked, and what was done for later ones in between. In milliseconds, for benchmarks.
#[derive(Default)]
struct Times {
    longest: f64,
    ahead: f64,
}

/// A canvas, and its connection to the graphics device.
struct Board {
    canvas: dom::HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// How many pixels it has, and how large the page was told they are.
    sized: (u32, u32, f32),
}
impl Board {
    fn new(
        canvas: &dom::HtmlCanvasElement,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    ) -> Self {
        Board {
            canvas: canvas.clone(),
            surface,
            config,
            sized: (0, 0, 0.0),
        }
    }
    /// Shows part of a picture, given as where it starts, how wide it is and how high. That goes on whatever `put` is handed. False if it has to be
    /// tried again.
    fn show(
        &mut self,
        gpu: &mut Gpu,
        target: &wgpu::Texture,
        [x, y, w, h]: [u32; 4],
        zoom: f32,
        put: impl FnOnce(&mut Gpu, &wgpu::Texture),
    ) -> bool {
        if (self.config.width, self.config.height) != (w, h) {
            (self.config.width, self.config.height) = (w, h);
            self.canvas.set_width(w);
            self.canvas.set_height(h);
            self.surface.configure(gpu.device(), &self.config);
        }
        // Zooming in the browser changes how large its pixels are, but not how many there are.
        if self.sized != (w, h, zoom) {
            self.sized = (w, h, zoom);
            property(&self.canvas, "width", &format!("{}px", w as f32 / zoom));
            property(&self.canvas, "height", &format!("{}px", h as f32 / zoom))
        }
        use wgpu::CurrentSurfaceTexture::*;
        let texture = match self.surface.get_current_texture() {
            Success(t) | Suboptimal(t) => t,
            _ => {
                self.surface.configure(gpu.device(), &self.config);
                return false;
            }
        };
        let mut e = gpu.device().create_command_encoder(&Default::default());
        let from = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..target.as_image_copy()
        };
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        e.copy_texture_to_texture(from, texture.texture.as_image_copy(), size);
        gpu.queue().submit([e.finish()]);
        put(gpu, &texture.texture);
        gpu.queue().present(texture);
        true
    }
}

/// The graphics device, and what's shown with it.
struct Screen {
    /** For the canvases that come with something drawn apart. */
    instance: wgpu::Instance,
    gpu: Gpu,
    page: Board,
    /** Whether the device has been taken away, which can be before it's ever used. */
    lost: Arc<AtomicBool>,
}

impl Screen {
    async fn open(canvas: &dom::HtmlCanvasElement) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|_| "no graphics adapter".to_string())?;
        let (device, queue) = adapter
            .request_device(&Default::default())
            .await
            .map_err(|e| e.to_string())?;
        // Phones take the device back from tabs in the background.
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| {
            flag.store(true, Relaxed);
            replace_lost()
        });
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or("no compatible canvas format")?;
        config.format = config.format.remove_srgb_suffix();
        config.usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let gpu = Gpu::new(device, queue, config.format, None);
        if let Ok(b) = dot().await {
            gpu.copy(&b);
        }
        Ok(Screen {
            instance,
            gpu,
            page: Board::new(canvas, surface, config),
            lost,
        })
    }
    /// Waits until the device has done all that was asked of it. That's first of all to compile every shader, which a frame shouldn't have to wait for.
    fn ready(&self) -> impl Future<Output = ()> + use<> {
        let done = js_sys::Promise::new(&mut |done, _| {
            self.gpu.queue().on_submitted_work_done(move || {
                let _ = done.call0(&JsValue::NULL);
            })
        });
        async {
            let _ = JsFuture::from(done).await;
        }
    }
}

/// The smallest picture there is.
async fn dot() -> Result<Pixels, JsValue> {
    let made = window().create_image_bitmap_with_image_data(&dom::ImageData::new_with_sw(1, 1)?)?;
    let data = Data::Bitmap(JsFuture::from(made).await?.unchecked_into());
    Ok(Pixels { w: 1, h: 1, data })
}

fn replace_lost() {
    if host(|h| h.screen.take_if(|s| s.lost.load(Relaxed)).is_some()) == Some(true) {
        reopen()
    }
}
/// Gets a new device after losing one. If that fails too, coming back to the tab tries again.
fn reopen() {
    if document().hidden() {
        return;
    }
    let Some(Some(canvas)) = host(|h| h.screen.is_none().then(|| h.canvas.clone())) else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let Ok(screen) = Screen::open(&canvas).await else {
            return;
        };
        screen.ready().await;
        host(|h| {
            if h.screen.is_none() {
                h.screen = Some(screen);
                h.apart.lose();
                h.stage.redraw()
            }
        });
        replace_lost();
        frame(now());
    });
}

local!(static HOST: RefCell<Option<Host>> = RefCell::new(None));
local!(static SCHEDULED: Cell<bool> = Cell::new(false));
local!(static AHEAD: Cell<bool> = Cell::new(false));
// Set while this side moves DOM focus, so the resulting events aren't taken for the user's.
local!(static SYNCING: Cell<bool> = Cell::new(false));
struct Quiet;
impl Quiet {
    fn new() -> Self {
        SYNCING.with(|s| s.set(true));
        Quiet
    }
}
impl Drop for Quiet {
    fn drop(&mut self) {
        SYNCING.with(|s| s.set(false))
    }
}

fn window() -> dom::Window {
    dom::window().expect("this runs in a page")
}
fn document() -> dom::Document {
    window().document().expect("a page has a document")
}
fn body() -> dom::HtmlElement {
    document().body().expect("the script comes after the page's body")
}
fn make(tag: &str) -> dom::HtmlElement {
    let e = document().create_element(tag).expect("the names of all tags are valid");
    e.unchecked_into()
}
/// What the page refuses is one thing that's wrong, so it's said, and the app goes on.
fn tried<T>(it: Result<T, JsValue>) {
    if let Err(why) = it {
        warn(&format!("the page refused something: {why:?}"))
    }
}
fn attribute(e: &dom::Element, name: &str, value: &str) {
    tried(e.set_attribute(name, value))
}
fn property(e: &dom::HtmlElement, name: &str, value: &str) {
    tried(e.style().set_property(name, value))
}
fn host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(f)))
}
/// Something changed. Within an event or a frame that's seen to, so only what the page's own code does asks for one.
pub(crate) fn changed() {
    if HOST.with(|h| h.try_borrow().is_ok_and(|h| h.is_some())) {
        schedule()
    }
}
pub(crate) fn now() -> f64 {
    window().performance().map_or(0.0, |p| p.now())
}

pub(crate) fn warn(message: &str) {
    dom::console::warn_1(&format!("oi-ui: {message}").into())
}

fn store() -> Option<dom::Storage> {
    window().local_storage().ok().flatten()
}
pub fn load(key: &str) -> Option<Str> {
    store()?.get_item(key).ok()?.map(Into::into)
}
pub fn forget(key: &str) {
    if let Some(s) = store() {
        let _ = s.remove_item(key);
    }
}
pub fn save(key: &str, value: &str) {
    if let Some(s) = store() {
        let _ = s.set_item(key, value);
    }
}

/// A picture the browser has decoded.
pub use web_sys::ImageBitmap as Bitmap;

/// Runs an app over the whole page. `launch!` calls this.
pub fn run(fonts: &[Font], app: impl Fn(Signal<Window>) + 'static) {
    open(fonts, Box::new(app))
}
/// Not generic, so that an app doesn't compile all this again.
pub fn open(fonts: &[Font], app: Box<dyn Fn(Signal<Window>)>) {
    font::install(fonts);
    text::use_system(text::System { advance, draw });
    // Whatever is needed from the start travels alongside the graphics device.
    fetch_wanted();
    for ix in 0..fonts.len() {
        share_font(ix)
    }
    wasm_bindgen_futures::spawn_local(async {
        if let Err(why) = start(app).await {
            let p = make("p");
            attribute(
                &p,
                "style",
                "font:16px system-ui;max-width:32em;margin:20vh auto;padding:0 24px",
            );
            p.set_text_content(Some(&format!("This app needs WebGPU, which isn't available ({why}). Try an up-to-date Chrome, Edge, Firefox, or Safari 26 or later.")));
            tried(body().append_child(&p));
        }
    });
}

async fn start(app: Box<dyn Fn(Signal<Window>)>) -> Result<(), String> {
    let make = |tag: &str, style: &str| {
        let e = make(tag);
        attribute(&e, "style", style);
        e
    };
    let canvas: dom::HtmlCanvasElement =
        make("canvas", "position:fixed;left:0;top:0;pointer-events:none").unchecked_into();
    attribute(&canvas, "aria-hidden", "true");
    let screen = Screen::open(&canvas).await?;
    // Only waited for once everything else is there, which takes a while too.
    let ready = screen.ready();
    let body = body();
    tried(body.append_child(&canvas));
    let style = self::make("style");
    // What's selected is drawn on the canvas.
    let rules = "#oi-scroll::-webkit-scrollbar{display:none}.oi-held [data-oi-foreign]{pointer-events:none!important}[data-oi]::selection{background:transparent}[data-oi]{position:absolute;margin:0;padding:0;border:0;background:none;color:transparent;caret-color:transparent;outline:none;font:16px sans-serif;box-sizing:border-box;overflow:hidden;white-space:nowrap;resize:none;tab-size:1;transform-origin:0 0;pointer-events:none}";
    style.set_text_content(Some(&format!("{rules}\n{}", apart::BARS)));
    tried(body.append_child(&style));
    let pad = make(
        "div",
        "position:fixed;inset:0;touch-action:pinch-zoom;outline:none;-webkit-user-select:none;user-select:none",
    );
    for (k, v) in [("id", "oi-pad"), ("aria-hidden", "true"), ("tabindex", "-1")] {
        attribute(&pad, k, v)
    }
    tried(body.append_child(&pad));
    let apart = apart::Loose::new(&pad);
    tried(body.append_child(&apart.all));
    let mirror = make(
        "div",
        "position:fixed;inset:0;overflow:clip;pointer-events:none;outline:none",
    );
    attribute(&mirror, "tabindex", "-1");
    attribute(&mirror, "id", "oi-mirror");
    // All over the page and ahead of anything else in it, for a screen reader to come across first. Not tried yet: whether a
    // finger that's feeling around on a phone finds it anywhere, rather than only by swiping to it.
    let offer = make(
        "button",
        "position:fixed;inset:0;width:100%;height:100%;opacity:0;border:0;pointer-events:none",
    );
    for (k, v) in [
        ("id", "oi-accessibility"),
        ("type", "button"),
        ("aria-label", "Enable accessibility"),
    ] {
        attribute(&offer, k, v)
    }
    tried(body.insert_before(&offer, body.first_child().as_ref()));
    tried(body.append_child(&mirror));
    // Where Shift+Tab gets to from whatever comes after the app.
    let end = make(
        "div",
        "position:fixed;left:0;bottom:0;width:1px;height:1px;pointer-events:none;outline:none",
    );
    for (k, v) in [("id", "oi-end"), ("aria-hidden", "true"), ("tabindex", "0")] {
        attribute(&end, k, v)
    }
    tried(body.append_child(&end));
    let moved = make("div", "position:absolute;left:0;top:0");
    tried(mirror.append_child(&moved));

    // From here on it goes by what was last pointed with.
    let first = Window {
        touch: media("(pointer: coarse)").is_some_and(|m| m.matches()),
        ..Window::default()
    };
    let mut stage = Stage::new(measure(first), app);
    stage.set_real_pixels(real_pixels());
    stage.native_fields = media("(pointer: coarse)").is_some_and(|m| m.matches());
    stage.lets_out = true;
    stage.takes_apart(true);
    ready.await;
    HOST.with(|h| {
        *h.borrow_mut() = Some(Host {
            whole: false,
            offer,
            end,
            offered: false,
            stage,
            screen: Some(screen),
            canvas,
            pad,
            apart,
            mirror,
            moved,
            shift: (0.0, 0.0),
            nodes: BTreeMap::new(),
            cursor: Cursor::Default,
            touched: None,
            lifted: None,
            synced: (0.0, 0, None),
            agreed: None,
            wheeled: 0.0,
            foreign: Vec::new(),
            times: Times::default(),
        })
    });
    listen();
    replace_lost();
    // Whoever needed it once needs it every time.
    if load(TOLD).is_some() {
        host(|h| h.reflect(true));
    }
    frame(now());
    Ok(())
}

/// Gives the page a font of ours, so carets and handles in its fields fall where the drawn letters are.
fn share_font(ix: usize) {
    let Some((data, covers, name)) = font::ready(ix) else {
        return;
    };
    let of = dom::FontFaceDescriptors::new();
    of.set_weight("100 900");
    of.set_unicode_range(&covers);
    if let Ok(f) = dom::FontFace::new_with_u8_array_and_descriptors(
        &if name.is_empty() {
            "oi".into()
        } else {
            format!("oi-{name}")
        },
        data,
        &of,
    ) {
        let _ = document().fonts().add(&f);
    }
}

/// Gets whatever text and pictures have asked for since last time.
fn fetch_wanted() {
    for w in crate::task::wanted() {
        wasm_bindgen_futures::spawn_local(async move {
            let data = fetch(&w.from).await;
            w.answer(data)
        });
    }
    for w in image::wanted() {
        wasm_bindgen_futures::spawn_local(async move {
            image::deliver(w.ix, decode(&w).await.ok());
            frame(now())
        });
    }
    for (what, from) in font::wanted() {
        wasm_bindgen_futures::spawn_local(async move {
            let mut got = fetch(&from).await;
            if let (Want::Shaper, Some(data)) = (what, &got) {
                match Module::load(data).await {
                    Ok(m) => {
                        SHAPER.with(|s| *s.borrow_mut() = Some(m));
                        got = Some(Vec::new())
                    }
                    Err(_) => got = None,
                }
            }
            font::deliver(what, got);
            if let Want::Font(ix) = what {
                share_font(ix)
            }
            frame(now());
        });
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = DecompressionStream)]
    type Unzip;
    #[wasm_bindgen(constructor, js_class = "DecompressionStream")]
    fn new(format: &str) -> Unzip;
}

/// Tries a few times, as networks come and go.
async fn fetch(from: &str) -> Option<Vec<u8>> {
    for pause in [500, 3000, 0] {
        if let Ok(data) = fetch_once(from).await {
            return Some(data);
        }
        if pause == 0 {
            break;
        }
        let wait = js_sys::Promise::new(&mut |done, _| {
            let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&done, pause);
        });
        let _ = JsFuture::from(wait).await;
    }
    None
}

/// Makes a picture at the size asked for. The page keeps the original, still packed, for next time.
async fn decode(want: &image::Want) -> Result<Got, JsValue> {
    let (img, vector) = match PICTURES.with(|p| p.borrow().get(&want.ix).cloned()) {
        Some(p) => p,
        None => {
            let data = match &want.src {
                Src::At(from) => fetch(from).await.ok_or(JsValue::NULL)?,
                Src::Bytes(b) => b.to_vec(),
            };
            let vector = data
                .iter()
                .find(|b| !b.is_ascii_whitespace() && !matches!(b, 0xef | 0xbb | 0xbf))
                == Some(&b'<');
            let kind = dom::BlobPropertyBag::new();
            if vector {
                kind.set_type("image/svg+xml")
            }
            let blob = dom::Blob::new_with_u8_array_sequence_and_options(
                &js_sys::Array::of1(&js_sys::Uint8Array::from(&data[..])),
                &kind,
            )?;
            let url = dom::Url::create_object_url_with_blob(&blob)?;
            let img = dom::HtmlImageElement::new()?;
            img.set_src(&url);
            let done = JsFuture::from(img.decode()).await;
            dom::Url::revoke_object_url(&url)?;
            done?;
            PICTURES.with(|p| p.borrow_mut().insert(want.ix, (img.clone(), vector)));
            (img, vector)
        }
    };
    // An SVG needn't say how big it is.
    let natural = match (img.natural_width(), img.natural_height()) {
        (0, _) | (_, 0) => (300.0, 150.0),
        (w, h) => (w as f32, h as f32),
    };
    let (w, h) = image::size(natural, vector, want.room);
    let bitmap = if vector {
        // Drawing it is what makes it sharp. Resizing would stretch what it drew at its own size.
        let canvas: dom::HtmlCanvasElement = document().create_element("canvas")?.unchecked_into();
        canvas.set_width(w);
        canvas.set_height(h);
        let c: dom::CanvasRenderingContext2d = canvas.get_context("2d")?.ok_or(JsValue::NULL)?.unchecked_into();
        c.draw_image_with_html_image_element_and_dw_and_dh(&img, 0.0, 0.0, w as f64, h as f64)?;
        window().create_image_bitmap_with_html_canvas_element(&canvas)?
    } else {
        let to = dom::ImageBitmapOptions::new();
        to.set_resize_width(w);
        to.set_resize_height(h);
        to.set_resize_quality(dom::ResizeQuality::High);
        window().create_image_bitmap_with_html_image_element_and_image_bitmap_options(&img, &to)?
    };
    Ok(Got {
        natural,
        vector,
        pixels: Pixels {
            w,
            h,
            data: Data::Bitmap(JsFuture::from(bitmap).await?.unchecked_into()),
        },
    })
}
local!(static PICTURES: RefCell<BTreeMap<usize, (dom::HtmlImageElement, bool)>> = RefCell::new(BTreeMap::new()));

async fn fetch_once(from: &str) -> Result<Vec<u8>, JsValue> {
    let answer: dom::Response = JsFuture::from(window().fetch_with_str(from)).await?.unchecked_into();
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

impl Module {
    async fn load(data: &[u8]) -> Result<Self, JsValue> {
        let made = JsFuture::from(js_sys::WebAssembly::instantiate_buffer(data, &js_sys::Object::new())).await?;
        let exports = js_sys::Reflect::get(&js_sys::Reflect::get(&made, &"instance".into())?, &"exports".into())?;
        let get = |name: &str| js_sys::Reflect::get(&exports, &name.into());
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

local!(static SKETCH: RefCell<Option<dom::CanvasRenderingContext2d>> = RefCell::new(None));
/// A scratch canvas, for what only the browser can draw.
fn sketch<R>(f: impl FnOnce(&dom::CanvasRenderingContext2d) -> Option<R>) -> Option<R> {
    SKETCH.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_none() {
            let canvas: dom::HtmlCanvasElement = document().create_element("canvas").ok()?.unchecked_into();
            let often = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&often, &"willReadFrequently".into(), &true.into());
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
fn advance(s: &str) -> Option<f32> {
    sketch(|c| {
        c.set_font(&format!("100px {SYSTEM_FONTS}"));
        Some(c.measure_text(s).ok()?.width() as f32 / 100.0)
    })
}
fn draw(s: &str, px: f32, weight: u16, width: f32) -> Option<Mask> {
    sketch(|c| {
        let (w, h, base) = (
            libm::ceilf(width + px * 0.2) as u32,
            libm::ceilf(px * 1.6) as u32,
            libm::ceilf(px * 1.2),
        );
        let canvas = c.canvas()?;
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

fn media(query: &str) -> Option<dom::MediaQueryList> {
    window().match_media(query).ok().flatten()
}

/// Whether the reader has pinched in. The browser does that zooming, by enlarging what's drawn.
fn zoomed() -> bool {
    window().visual_viewport().is_some_and(|v| v.scale() > 1.01)
}

/// How many go in a unit.
fn real_pixels() -> f32 {
    window().device_pixel_ratio() as f32 * FOREIGN
}
/// Reads everything the page knows about its surroundings.
fn measure(old: Window) -> Window {
    let w = window();
    let matches = |q| media(q).is_some_and(|m| m.matches());
    // The page keeps its size however far someone zooms in, which is the browser's business. Only an
    // on-screen keyboard makes less of it visible.
    let (vw, vh) = document()
        .document_element()
        .map_or((0.0, 0.0), |e| (e.client_width() as f32, e.client_height() as f32));
    let coarse = matches("(pointer: coarse)");
    let vh = match w.visual_viewport() {
        Some(_) if coarse && zoomed() => old.h * FOREIGN,
        Some(v) if coarse && (v.height() as f32 - vh).abs() > 2.0 => v.height() as f32,
        _ => vh,
    };
    let css = document()
        .document_element()
        .and_then(|e| w.get_computed_style(&e).ok().flatten());
    let pixels = |name: &str| {
        css.as_ref()
            .and_then(|c| c.get_property_value(name).ok())
            .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
    };
    let hash = w.location().hash().unwrap_or_default();
    Window {
        w: vw / FOREIGN,
        h: vh / FOREIGN,
        text_scale: pixels("font-size").unwrap_or(16.0) / 16.0,
        safe: ["--oi-left", "--oi-top", "--oi-right", "--oi-bottom"].map(|n| pixels(n).unwrap_or(0.0) / FOREIGN),
        dark: matches("(prefers-color-scheme: dark)"),
        reduced_motion: matches("(prefers-reduced-motion: reduce)"),
        address: format!(
            "{}{}",
            w.location().origin().unwrap_or_default(),
            w.location().pathname().unwrap_or_default()
        )
        .into(),
        route: hash.trim_start_matches('#').into(),
        ..old
    }
}

fn on<E: JsCast + 'static>(target: &dom::EventTarget, name: &str, f: impl Fn(E) + 'static) {
    let c = Closure::<dyn Fn(JsValue)>::new(move |e: JsValue| f(e.unchecked_into()));
    let options = dom::AddEventListenerOptions::new();
    options.set_passive(false);
    tried(target.add_event_listener_with_callback_and_add_event_listener_options(
        name,
        c.as_ref().unchecked_ref(),
        &options,
    ));
    // The host lives as long as the page.
    c.forget();
}

fn listen() {
    let Some((pad, over, scroller, mirror, offer, end)) = host(|h| {
        (
            h.pad.clone(),
            h.apart.all.clone(),
            h.apart.scroller.clone(),
            h.mirror.clone(),
            h.offer.clone(),
            h.end.clone(),
        )
    }) else {
        return;
    };
    on(&offer, "click", |_: dom::Event| {
        save(TOLD, "on");
        host(|h| {
            h.reflect(true);
            let _ = h.mirror.focus();
        });
    });
    let touch = |e: &dom::PointerEvent| e.pointer_type() == "touch";
    let at = |e: &dom::PointerEvent| {
        (
            e.pointer_id(),
            e.client_x() as f32 / FOREIGN,
            e.client_y() as f32 / FOREIGN,
        )
    };
    // The clock is the same as for frames, but some browsers have got that wrong.
    let when = |e: &dom::PointerEvent| {
        let (at, now) = (e.time_stamp(), now());
        if (0.0..5000.0).contains(&(now - at)) { at } else { now }
    };
    // Fingers land on the page's own text fields, which cover the drawn ones, so the system opens its
    // keyboard and offers its paste menu, loupe and selection handles as it would anywhere.
    // While something here is pressed, the page's own elements would take the pointer when it passes over them. A frame never gives it back.
    let hold = |on: bool| {
        if let Some(b) = document().body() {
            let _ = if on {
                b.class_list().add_1("oi-held")
            } else {
                b.class_list().remove_1("oi-held")
            };
        }
    };
    for target in [&pad, &over, &mirror] {
        let c = pad.clone();
        on(target, "pointerdown", move |e: dom::PointerEvent| {
            if e.button() == 0 {
                // In a frame, or keys would go on to the page around it.
                if !document().has_focus().unwrap_or(true) {
                    let _ = window().focus();
                }
                // Keys go where focus is on the page, which may be a field or a frame that has nothing to do with this.
                if document()
                    .active_element()
                    .is_some_and(|a| is_outside(&a) || a.id() == "oi-accessibility")
                {
                    let _quiet = Quiet::new();
                    focus(&c)
                }
                if id_of(e.target()).is_none() {
                    let _ = c.set_pointer_capture(e.pointer_id());
                }
                let (id, x, y) = at(&e);
                // The first finger down means none were, whatever we last heard.
                if e.is_primary() {
                    host(|h| {
                        h.stage.release(now());
                        h.touched = h.stage.focused().map(|f| f.id)
                    });
                }
                hold(true);
                let event = Event::Down {
                    id,
                    x,
                    y,
                    touch: touch(&e),
                    shift: e.shift_key(),
                };
                send_from(event, when(&e))
            }
        });
        on(target, "pointermove", move |e: dom::PointerEvent| {
            let (id, x, y) = at(&e);
            let event = Event::Move {
                id,
                x,
                y,
                touch: touch(&e),
            };
            send_from(event, when(&e))
        });
        on(target, "pointerup", move |e: dom::PointerEvent| {
            let (id, x, y) = at(&e);
            hold(false);
            // What lies over a field may be gone once it's pressed.
            host(|h| h.lifted = h.stage.field_at(x, y));
            let event = Event::Up {
                id,
                x,
                y,
                touch: touch(&e),
            };
            send_from(event, when(&e));
        });
        // Fingers that stay put are ours to notice, and the page's own menu would only be in the way.
        on(target, "contextmenu", |e: dom::MouseEvent| {
            // The key for it, which went to what has focus.
            if MENU_KEY.with(|k| k.replace(false)) {
                return e.prevent_default();
            }
            let (x, y) = (e.client_x() as f32 / FOREIGN, e.client_y() as f32 / FOREIGN);
            if host(|h| h.stage.has_menu(x, y)) != Some(true) {
                return;
            }
            e.prevent_default();
            if !host(|h| h.stage.window.peek().touch).unwrap_or(false) {
                send(Event::Menu { x, y })
            }
        });
        on(target, "pointercancel", move |e: dom::PointerEvent| {
            hold(false);
            send(Event::Cancel { id: e.pointer_id() })
        });
    }
    for target in [&pad, &over] {
        on(target, "pointerleave", |e: dom::PointerEvent| {
            // From one to the other it's still here.
            let to = e.related_target().and_then(|t| t.dyn_into::<dom::Element>().ok());
            if !to.is_some_and(|t| t.closest("#oi-pad,#oi-over").ok().flatten().is_some()) {
                send(Event::Leave)
            }
        });
        // Focus is ours to move, and there are no compatibility mouse events to want.
        on(target, "mousedown", |e: dom::Event| e.prevent_default());
        on(target, "touchend", let_go);
    }
    on(&scroller, "scroll", |_: dom::Event| {
        let by = host(|h| h.apart.moved());
        if let Some((dx, dy)) = by.flatten() {
            send(Event::Scrolled { dx, dy })
        }
    });
    // A finger that was scrolling, or pressed something drawn over the field, didn't mean the field.
    on(&mirror, "touchend", |e: dom::Event| {
        if e.cancelable() && host(|h| h.lifted.is_some_and(|f| h.stage.tapped(f))) != Some(true) {
            e.prevent_default()
        }
    });
    on(&document(), "keydown", |e: dom::KeyboardEvent| {
        // While an input method is composing, keys belong to it. Tab moves DOM focus, which comes back as `Focus`.
        if e.is_composing() || e.key_code() == 229 {
            return;
        }
        let field = e
            .target()
            .and_then(|t| t.dyn_into::<dom::Element>().ok())
            .filter(|e| input_of(e).is_some());
        let long = field.as_ref().is_some_and(|e| e.tag_name() == "TEXTAREA");
        let key = e.key();
        // The browser would offer to save the page.
        if (e.ctrl_key() || e.meta_key())
            && !e.alt_key()
            && !e.shift_key()
            && (key.eq_ignore_ascii_case("s") || !key.is_ascii() && e.code() == "KeyS")
            && host(|h| h.stage.saver().is_some()) == Some(true)
        {
            e.prevent_default();
            return if !e.repeat() {
                send(Event::Key {
                    key: "s".into(),
                    shift: false,
                    word: true,
                })
            };
        }
        // The browser would break the line itself, but not indent it.
        let taken = long
            && (key == "Enter"
                || key == "Tab"
                    && !(e.ctrl_key() || e.alt_key() || e.meta_key())
                    && host(|h| h.stage.focused().is_some_and(|f| f.style.indent().is_some())) == Some(true));
        if taken {
            e.prevent_default()
        } else if plain(&e) && matches!(&*key, "Tab" | "Enter" | " ") && host(|h| !h.whole) == Some(true) {
            return unmirrored(&e, &key, field.is_some());
        }
        if field.is_none()
            && (key == "ContextMenu" || key == "F10" && e.shift_key())
            && host(|h| !h.whole && h.stage.focused().is_some()) == Some(true)
        {
            MENU_KEY.with(|k| k.set(true));
            e.prevent_default();
            return send(Event::Key {
                key: key.into(),
                shift: e.shift_key(),
                word: false,
            });
        }
        MENU_KEY.with(|k| k.set(false));
        let ours = taken
            || if field.is_some() {
                matches!(&*key, "Enter" | "Escape")
            } else {
                matches!(
                    &*key,
                    "Escape"
                        | "ArrowUp"
                        | "ArrowDown"
                        | "ArrowLeft"
                        | "ArrowRight"
                        | "Home"
                        | "End"
                        | "PageUp"
                        | "PageDown"
                )
            };
        let listened = |h: &mut Host| h.stage.wants_keys();
        // In a field the browser moves the caret itself, unless someone has another use for the key.
        if field.is_some() && !ours && (matches!(&*key, "ArrowUp" | "ArrowDown") || key == " " && e.ctrl_key()) {
            if host(listened) == Some(true) {
                send(Event::Offer {
                    key: key.into(),
                    shift: e.shift_key(),
                    word: e.ctrl_key() || e.alt_key() || e.meta_key(),
                });
                if host(|h| h.stage.took()) == Some(true) {
                    e.prevent_default()
                }
            }
            return;
        }
        // Tab, Enter and Space go by the element that has focus on the page.
        let ours = ours || !matches!(&*key, "Tab" | "Enter" | " ") && field.is_none() && host(listened) == Some(true);
        if ours && (taken || !e.meta_key()) {
            send(Event::Key {
                key: key.into(),
                shift: e.shift_key(),
                word: e.ctrl_key() || e.alt_key() || e.meta_key(),
            })
        }
    });
    on(&mirror, "input", |_: dom::Event| read_field());
    on(&document(), "selectionchange", |_: dom::Event| read_field());
    on(&mirror, "click", |e: dom::Event| {
        if let Some(id) = id_of(e.target()) {
            send(Event::Activate(id))
        }
    });
    on(&mirror, "focusin", |e: dom::Event| {
        if !SYNCING.with(Cell::get)
            && let Some(id) = id_of(e.target())
        {
            send(Event::Focus(id))
        }
    });
    for of in [&mirror, &pad] {
        on(of, "focusout", |e: dom::FocusEvent| {
            if !SYNCING.with(Cell::get) {
                match e.related_target().and_then(|t| t.dyn_into::<dom::Element>().ok()) {
                    Some(to) => {
                        if is_outside(&to) {
                            host(|h| {
                                h.stage.step_out();
                                if !h.whole {
                                    h.end.set_tab_index(0)
                                }
                            });
                            schedule()
                        }
                    }
                    None => {
                        if document().has_focus().unwrap_or(true) {
                            send(Event::Blur)
                        }
                    }
                }
            }
        });
    }
    on(&end, "focus", |_: dom::Event| {
        let Some(pad) = host(|h| {
            h.offered = true;
            h.stage.step_out();
            h.pad.clone()
        }) else {
            return;
        };
        {
            let _quiet = Quiet::new();
            focus(&pad)
        }
        send(Event::Key {
            key: "Tab".into(),
            shift: true,
            word: false,
        })
    });

    on(&document(), "visibilitychange", |_: dom::Event| reopen());
    // Browsers can hold on to the graphics of a page that's gone, and a refresh then has to start next to it.
    on(&window(), "pagehide", |_: dom::Event| {
        host(|h| {
            if let Some(s) = h.screen.take() {
                s.gpu.device().destroy()
            }
        });
    });
    on(&window(), "pageshow", |_: dom::Event| reopen());

    let resized = |_: dom::Event| {
        host(|h| {
            let new = measure((*h.stage.window.peek()).clone());
            if new != *h.stage.window.peek() {
                h.stage.window.set(new)
            }
            h.stage.set_real_pixels(real_pixels());
        });
        // Draw now, so the canvas never shows a stretched old frame.
        frame(now());
    };
    on(&window(), "resize", resized);
    on(&window(), "hashchange", resized);
    // Only for on-screen keyboards. Zooming in is no reason to do anything.
    if let Some(v) = window()
        .visual_viewport()
        .filter(|_| media("(any-pointer: coarse)").is_some_and(|m| m.matches()))
    {
        on(&v, "resize", move |e| {
            if !zoomed() {
                resized(e)
            }
        });
        // Browsers scroll to reveal a focused input; the canvas already shows it.
        on(&v, "scroll", |_: dom::Event| {
            if !zoomed() {
                window().scroll_to_with_x_and_y(0.0, 0.0)
            }
        });
    }
    for q in ["(prefers-color-scheme: dark)", "(prefers-reduced-motion: reduce)"] {
        if let Some(m) = media(q) {
            on(&m, "change", resized)
        }
    }
}

/// A finger has left.
fn let_go(e: dom::Event) {
    if e.cancelable() {
        e.prevent_default()
    }
    // A field this tap brought up. Some phones only open a keyboard for focus given right here.
    host(|h| {
        if h.stage
            .focused()
            .is_some_and(|f| f.edit.is_some() && h.touched != Some(f.id))
        {
            {
                let _quiet = Quiet::new();
                if let Some(a) = active() {
                    let _ = a.blur();
                }
            }
            h.sync_focus();
            h.touched = h.stage.focused().map(|f| f.id)
        }
    });
}
/// Turns of a wheel, and of a trackpad. Its glide comes from the system, whose fingers it knows and we would have to guess, so
/// lists go exactly as far as it says and stop at their edges.
fn wheel(e: dom::WheelEvent) {
    if !e.ctrl_key() {
        let before = writes();
        let unit = match e.delta_mode() {
            1 => 4.0,
            2 => 100.0,
            _ => 1.0 / FOREIGN,
        };
        let (x, y) = (e.client_x() as f32 / FOREIGN, e.client_y() as f32 / FOREIGN);
        let dy = e.delta_y() as f32 * unit;
        let dx = e.delta_x() as f32 * unit;
        send(Event::Wheel { x, y, dx, dy });
        // Zoomed in, whatever the interface has no use for moves the view.
        if !zoomed() || writes() != before {
            e.prevent_default()
        }
    }
}

/// Where it's remembered that someone wants everything described.
const TOLD: &str = "oi-accessibility";
/// How long after it last moved something is done scrolling.
const RESTS: f64 = 120.0;
local!(static MENU_KEY: Cell<bool> = const { Cell::new(false) });
/// Whether something is the page's own.
fn is_outside(e: &dom::Element) -> bool {
    !e.has_attribute("data-oi")
        && e.tag_name() != "BODY"
        && !matches!(
            &*e.id(),
            "oi-pad" | "oi-over" | "oi-scroll" | "oi-end" | "oi-accessibility"
        )
        && e.closest("[data-oi],#oi-mirror").ok().flatten().is_none()
}
fn focus(e: &dom::HtmlElement) {
    let o = dom::FocusOptions::new();
    o.set_prevent_scroll(true);
    let _ = e.focus_with_options(&o);
}
fn plain(e: &dom::KeyboardEvent) -> bool {
    !(e.ctrl_key() || e.alt_key() || e.meta_key())
}
/// Tab, Enter and Space while the page has no elements of its own for them to go by.
fn unmirrored(e: &dom::KeyboardEvent, key: &str, field: bool) {
    let Some((pad, offer, offered, idle)) =
        host(|h| (h.pad.clone(), h.offer.clone(), h.offered, h.stage.focused().is_none()))
    else {
        return;
    };
    let Some(on) = e.target().and_then(|t| t.dyn_into::<dom::Element>().ok()) else {
        return;
    };
    let (offering, nowhere) = (on.id() == offer.id(), on.id() == pad.id() || on.tag_name() == "BODY");
    // Something of the page's own, which we've no part in.
    if !offering && !nowhere && id_of(Some(on.into())).is_none() {
        return;
    }
    let go = || {
        send(Event::Key {
            key: key.into(),
            shift: e.shift_key(),
            word: false,
        })
    };
    if key != "Tab" {
        if offering || field && key == " " {
            return;
        }
        e.prevent_default();
        if key == "Enter" || !e.repeat() || idle {
            go()
        }
        return;
    }
    host(|h| h.end.set_tab_index(0));
    if offering && e.shift_key() {
        return;
    }
    let to_offer = || {
        host(|h| h.offered = true);
        e.prevent_default();
        let _ = offer.focus();
    };
    if nowhere && idle && !offered && !e.shift_key() {
        return to_offer();
    }
    host(|h| h.offered = true);
    go();
    if host(|h| h.stage.focused().is_some()) == Some(true) {
        e.prevent_default();
        if offering {
            let _ = offer.blur();
        }
    } else if e.shift_key() {
        to_offer()
    }
    // It goes on from the last thing here, past what's only there for coming back.
    else {
        host(|h| h.end.set_tab_index(-1));
        let _quiet = Quiet::new();
        focus(&pad)
    }
}

fn id_of(t: Option<dom::EventTarget>) -> Option<u32> {
    t?.dyn_ref::<dom::Element>()?.get_attribute("data-oi")?.parse().ok()
}

/// Text positions: the DOM counts UTF-16 units, we count bytes.
fn to_bytes(s: &str, units: u32) -> usize {
    let mut n = 0;
    s.char_indices()
        .find(|(_, c)| {
            let here = n >= units;
            n += c.len_utf16() as u32;
            here
        })
        .map_or(s.len(), |(i, _)| i)
}
fn to_units(s: &str, bytes: usize) -> u32 {
    s[..s.floor_char_boundary(bytes)].encode_utf16().count() as u32
}

fn active() -> Option<dom::HtmlInputElement> {
    let e = document().active_element()?;
    input_of(&e).cloned()
}

/// Passes the focused input's text and selection on, if either moved.
fn read_field() {
    if SYNCING.with(Cell::get) {
        return;
    }
    let Some(input) = active() else { return };
    let value = input.value();
    let (a, b) = (
        input.selection_start().ok().flatten().unwrap_or(0),
        input.selection_end().ok().flatten().unwrap_or(0),
    );
    let (a, b) = (to_bytes(&value, a), to_bytes(&value, b));
    let backward = input
        .selection_direction()
        .ok()
        .flatten()
        .is_some_and(|d| d == "backward");
    let (anchor, focus) = if backward { (b, a) } else { (a, b) };
    let known = host(|h| {
        let known = h.stage.focused().is_some_and(|f| {
            let edit = f.edit.as_ref();
            f.style.value().is_some_and(|v| *v.peek() == *value)
                && edit.is_some_and(|e| *e.at.peek() == (anchor, focus))
        });
        if !known {
            h.agreed = None
        }
        known
    });
    if known == Some(false) {
        send(Event::Edit {
            value: value.into(),
            anchor,
            focus,
        })
    }
}

/// The browser tells of a new selection a moment after it's made. Whatever comes in between has to know, or would undo it.
fn catch_up() {
    let news = host(|h| {
        let (id, value, at, given) = h.agreed.as_ref()?;
        let f = h.stage.focused().filter(|f| f.id == *id)?;
        let same = *f.edit.as_ref()?.at.peek() == *at && *f.style.value()?.peek() == *value;
        // While the browser goes from one field to another, it's already in the next.
        let has = document()
            .active_element()
            .filter(|e| h.nodes.get(id).is_some_and(|(n, _)| e.is_same_node(Some(n))))?;
        // What the app has changed since counts for more.
        same.then(|| selected(input_of(&has)?).filter(|now| now != given))?
    });
    if news.flatten().is_some() {
        read_field()
    }
}
fn selected(i: &dom::HtmlInputElement) -> Option<(u32, u32)> {
    i.selection_start().ok()?.zip(i.selection_end().ok()?)
}

fn send(e: Event) {
    send_from(e, now())
}
/// Something that happened `at` some time before now.
fn send_from(e: Event, at: f64) {
    if !matches!(e, Event::Edit { .. }) {
        catch_up()
    }
    host(|h| {
        let (wheel, moves) = (
            matches!(e, Event::Wheel { .. } | Event::Scrolled { .. }),
            matches!(e, Event::Move { .. }),
        );
        h.stage.event_from(e, at, now());
        // A finger does too, and may well take longer than a frame for each.
        if wheel || moves && h.stage.is_scrolling() {
            h.wheeled = now()
        }
        if let Some(t) = crate::copied()
            && let Ok(done) = write_text(&t)
        {
            wasm_bindgen_futures::spawn_local(async {
                let _ = JsFuture::from(done).await;
            })
        }
        // Straight away, not next frame: phones only open a keyboard from inside the tap that asked,
        // and the next keystroke edits whatever the field holds by then.
        if h.stage.focused().map(|f| f.id) != h.synced.2 || !h.stage.is_dirty() && !h.stage.is_scrolling() {
            h.sync(now())
        } else {
            h.sync_focus()
        }
        if h.stage.is_dirty() {
            schedule()
        }
    });
    fetch_wanted();
}

/// A frame in a while.
fn after(ms: i32) {
    let _ = window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(Closure::once_into_js(schedule).unchecked_ref(), ms);
}

pub(crate) fn schedule() {
    if SCHEDULED.with(|s| s.replace(true)) {
        return;
    }
    window()
        .request_animation_frame(
            Closure::once_into_js(|t: f64| {
                SCHEDULED.with(|s| s.set(false));
                frame(t)
            })
            .unchecked_ref(),
        )
        .expect("a page can always ask for a frame");
}

fn frame(t: f64) {
    catch_up();
    host(|h| {
        if h.screen.is_none() {
            return;
        }
        let from = now();
        h.draw(t);
        h.place_foreign();
        h.times.longest = h.times.longest.max(now() - from);
        let moving = h.stage.is_dirty();
        // Describing every step of a movement would cost more than drawing it.
        // A wheel moves in steps, each of which looks like the last.
        let wheeling = t - h.wheeled < RESTS;
        // A finger that rests a moment isn't done either.
        let held = h.stage.is_scrolling();
        // Even now and then it costs a frame at 120 a second, which shows when the whole screen is scrolling, so that waits for the end.
        if !held && !wheeling && (!moving || t - h.synced.0 > 150.0) {
            h.sync(t);
            h.apart.settle()
        }
        // What's ahead goes on in there, also in between frames.
        if h.stage.has_more_ahead() {
            idle()
        }
        // Something the page asked about may have turned out to be broken.
        if moving || h.stage.is_dirty() {
            return schedule();
        }
        if wheeling {
            after(130)
        }
        // Idle, apart from a blinking caret.
        if !h.stage.has_more_ahead()
            && let Some(at) = h.stage.next_wake()
        {
            wake(at - t)
        }
    });
    fetch_wanted();
}
/// A frame for what's due.
fn wake(ms: f64) {
    after(ms.max(10.0) as i32)
}

/// Does some work of later frames in a task of its own, as the browser only shows a frame once the callback that drew it is done.
fn idle() {
    if AHEAD.with(|a| a.replace(true)) {
        return;
    }
    let task = Closure::once_into_js(|| {
        AHEAD.with(|a| a.set(false));
        host(|h| {
            let from = now();
            let next = h.stage.idle(from);
            h.times.ahead += now() - from;
            match next {
                Next::Draw => schedule(),
                Next::Idle => idle(),
                Next::At(at) => wake(at - from),
                Next::Wait => (),
            }
        });
        fetch_wanted();
    });
    let _ = window().set_timeout_with_callback(task.unchecked_ref());
}

impl Host {
    fn draw(&mut self, t: f64) {
        let Some(screen) = &mut self.screen else { return };
        let Some(d) = self.stage.draw(t) else { return };
        let gpu = &mut screen.gpu;
        let mut changed = !d.damage.is_empty() || d.moved.is_some();
        if changed {
            gpu.draw(&d)
        }
        let mut done = true;
        match &d.apart {
            Some(a) => {
                if let Err(not) = self.apart.show(a, gpu, &screen.instance, &screen.page.config) {
                    done = false;
                    if matches!(not, apart::Not::Ever) {
                        self.stage.stays_together()
                    }
                }
                changed |= self.apart.is_around(a)
            }
            None => self.apart.hide(),
        }
        if let Some(target) = gpu.target.clone().filter(|_| changed) {
            let zoom = self.stage.real_pixels_because("the canvas is made of them") / FOREIGN;
            let all = [0, 0, target.width(), target.height()];
            done &= screen.page.show(gpu, &target, all, zoom, |gpu, on| {
                if let Some(a) = &d.apart {
                    self.apart.go_around(a, gpu, on)
                }
            })
        }
        if !done {
            self.stage.redraw();
            schedule()
        }
    }

    /// Lays the page's own elements over the places kept for them.
    fn place_foreign(&mut self) {
        let now = self.stage.foreign();
        if now == self.foreign {
            return;
        }
        let find = |f: &Foreign| {
            document()
                .get_element_by_id(&f.name)
                .map(|e| e.unchecked_into::<dom::HtmlElement>())
        };
        for f in self.foreign.iter().filter(|f| !now.iter().any(|n| n.name == f.name)) {
            if let Some(e) = find(f) {
                property(&e, "visibility", "hidden")
            }
        }
        for f in &now {
            let Some(e) = find(f) else { continue };
            let (r, c) = (f.rect.times(FOREIGN), f.clip.times(FOREIGN));
            let _ = e.remove_attribute("hidden");
            let _ = e.set_attribute("data-oi-foreign", "");
            attribute(
                &e,
                "style",
                &format!(
                    "position:fixed;z-index:1;border:0;box-sizing:border-box;left:{}px;top:{}px;width:{}px;height:{}px;clip-path:inset({}px {}px {}px {}px round {}px)",
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    c.y - r.y,
                    r.right() - c.right(),
                    r.bottom() - c.bottom(),
                    c.x - r.x,
                    f.r * FOREIGN
                ),
            )
        }
        self.foreign = now
    }

    /// Brings the page in line with the interface: meaning, focus, selection, cursor and address.
    fn sync(&mut self, t: f64) {
        let written = writes();
        if written == self.synced.1 {
            return;
        }
        // What's in something that's being measured again stays as it was, so once that's done there's more to say.
        let keeps = self.stage.keeps();
        self.synced = (
            t,
            if keeps { u64::MAX } else { written },
            self.stage.focused().map(|f| f.id),
        );
        self.sync_mirror(keeps);
        self.sync_focus();
        let cursor = self.stage.cursor();
        if cursor != self.cursor {
            self.cursor = cursor;
            let name = match cursor {
                Cursor::Default => "default",
                Cursor::Pointer => "pointer",
                Cursor::Text => "text",
                Cursor::Columns => "col-resize",
            };
            property(&self.pad, "cursor", name);
            property(&self.apart.all, "cursor", name);
        }
        let (route, location) = (self.stage.window.peek().route.clone(), window().location());
        if location.hash().unwrap_or_default().trim_start_matches('#') != &*route {
            let _ = location.set_hash(&route);
        }
    }

    /// Mirrors everything, or only text fields.
    fn reflect(&mut self, whole: bool) {
        (self.whole, self.stage.lets_out, self.synced.1) = (whole, !whole, u64::MAX);
        self.stage.read_out(whole);
        self.end.set_tab_index(if whole { -1 } else { 0 });
        if whole {
            self.offer.remove()
        } else {
            tried(body().insert_before(&self.offer, body().first_child().as_ref()));
        }
        self.sync(now())
    }

    fn sync_mirror(&mut self, keeps: bool) {
        let _quiet = Quiet::new();
        // Tab goes past fields on their own, as we take it where the interface says. The buttons over a phone's keyboard go by the page.
        let mut now = if self.whole {
            semantics::nearby(&self.stage)
        } else {
            semantics::fields(&self.stage)
        };
        if !self.whole && !self.stage.native_fields {
            now.iter_mut().for_each(|n| n.stop = false)
        }
        let ids: alloc::collections::BTreeSet<u32> = now.iter().map(|n| n.id).collect();
        self.nodes.retain(|id, (e, _)| {
            let keep = keeps || ids.contains(id);
            if !keep {
                e.remove()
            }
            keep
        });
        self.follow(&now);
        let mut at = self.moved.first_child();
        for mut n in now {
            n.rect.x -= self.shift.0;
            n.rect.y -= self.shift.1;
            let (e, old) = self.nodes.entry(n.id).or_insert_with(|| (create(&n), None));
            // Only elements out of order move, so the focused one stays focused.
            // Not worth touching the page for what's only rounding.
            if let Some(o) = old
                && [
                    o.rect.x - n.rect.x,
                    o.rect.y - n.rect.y,
                    o.rect.w - n.rect.w,
                    o.rect.h - n.rect.h,
                ]
                .iter()
                .all(|d| d.abs() < 0.0125)
            {
                n.rect = o.rect
            }
            // Those that only stay for now aren't in the way.
            while keeps
                && let Some(a) = &at
                && a != e.as_ref()
                && !a
                    .dyn_ref::<dom::Element>()
                    .and_then(|a| id_of(Some(a.clone().into())))
                    .is_some_and(|id| ids.contains(&id))
            {
                at = a.next_sibling()
            }
            if at.as_ref() == Some(e.as_ref()) {
                at = e.next_sibling()
            } else {
                tried(self.moved.insert_before(e, at.as_ref()));
            }
            if old.as_ref() != Some(&n) {
                describe(e, &n, old.as_ref());
                *old = Some(n)
            }
        }
    }

    /// Goes along with whatever most of it did, so that scrolling moves one element rather than all of them.
    fn follow(&mut self, now: &[Node]) {
        let mut ways: BTreeMap<(i32, i32), (usize, (f32, f32))> = BTreeMap::new();
        let near = |s: (f32, f32)| (libm::roundf(s.0 * 32.0) as i32, libm::roundf(s.1 * 32.0) as i32);
        for n in now {
            let Some((_, Some(old))) = self.nodes.get(&n.id) else {
                continue;
            };
            let to = (n.rect.x - old.rect.x, n.rect.y - old.rect.y);
            ways.entry(near(to)).or_insert((0, to)).0 += 1;
        }
        let still = ways.get(&near(self.shift)).map_or(0, |w| w.0);
        let Some((_, to)) = ways.into_values().max_by_key(|w| w.0).filter(|w| w.0 > still) else {
            return;
        };
        self.shift = to;
        for (k, v) in [("left", to.0), ("top", to.1)] {
            property(&self.moved, k, &format!("{}px", v * FOREIGN))
        }
    }

    fn sync_focus(&mut self) {
        let _quiet = Quiet::new();
        // What has focus may have nothing on the page that could.
        let Some((f, (e, _))) = self.stage.focused().and_then(|f| Some((f, self.nodes.get(&f.id)?))) else {
            // Without anything of its own on the page it has the pad's, or keys would go to whatever had focus before.
            let keep = !self.whole && self.stage.focused().is_some();
            if let Some(a) = document().active_element().filter(|a| {
                a.has_attribute("data-oi")
                    || keep && matches!(&*a.id(), "oi-accessibility" | "oi-end")
                    || keep && a.tag_name() == "BODY"
            }) {
                if keep {
                    focus(&self.pad)
                } else {
                    let _ = a.unchecked_ref::<dom::HtmlElement>().blur();
                }
            }
            return;
        };
        if document().active_element().as_ref() != Some(e.as_ref()) {
            focus(e)
        }
        let (Some(input), Some(edit)) = (input_of(e), &f.edit) else {
            return;
        };
        let value = f.style.value().map(|v| (*v.peek()).clone()).unwrap_or_default();
        put(input, &value);
        let (a, b) = {
            let (a, b) = *edit.at.peek();
            (to_units(&value, a), to_units(&value, b))
        };
        let want = (a.min(b), a.max(b));
        if selected(input) != Some(want) {
            let _ = input.set_selection_range_with_direction(
                a.min(b),
                a.max(b),
                if b < a { "backward" } else { "forward" },
            );
        }
        self.agreed = Some((f.id, value, *edit.at.peek(), want))
    }
}

fn create(n: &Node) -> dom::HtmlElement {
    let (tag, role) = match n.role {
        Role::Button => ("button", ""),
        Role::Checkbox => ("button", "checkbox"),
        Role::Radio => ("button", "radio"),
        Role::Switch => ("button", "switch"),
        Role::Slider => ("button", "slider"),
        Role::Tab => ("button", "tab"),
        Role::MenuItem => ("button", "menuitem"),
        Role::Menu => ("div", "menu"),
        Role::Dialog => ("div", "dialog"),
        Role::Tooltip => ("span", "tooltip"),
        Role::Progress => ("span", "progressbar"),
        Role::Status => ("div", "status"),
        Role::Link => ("button", "link"),
        Role::TextField if n.field.as_ref().is_some_and(|f| f.multiline) => ("textarea", ""),
        Role::TextField => ("input", ""),
        Role::Heading => ("h2", ""),
        Role::List => ("div", "list"),
        Role::ListItem => ("div", "listitem"),
        Role::Image => ("span", "img"),
        Role::Text | Role::None => ("span", ""),
    };
    let e = make(tag);
    attribute(&e, "data-oi", &n.id.to_string());
    if !role.is_empty() {
        attribute(&e, "role", role)
    }
    if n.role == Role::TextField {
        if media("(pointer: coarse)").is_some_and(|m| m.matches()) {
            for (k, v) in [("pointer-events", "auto"), ("touch-action", "pinch-zoom")] {
                property(&e, k, v)
            }
        }
        let (multiline, code) = n.field.as_ref().map_or((false, false), |f| (f.multiline, f.code));
        for (k, v) in [
            ("dir", "auto"),
            ("autocomplete", "off"),
            if multiline { ("wrap", "soft") } else { ("type", "text") },
            ("enterkeyhint", if multiline { "enter" } else { "done" }),
        ] {
            attribute(&e, k, v)
        }
        if code {
            for (k, v) in [
                ("spellcheck", "false"),
                ("autocapitalize", "off"),
                ("autocorrect", "off"),
            ] {
                attribute(&e, k, v)
            }
        }
    }
    e
}

fn describe(e: &dom::HtmlElement, n: &Node, old: Option<&Node>) {
    // Phones zoom in on fields with text smaller than 16px, so those have it at 16 and are shrunk as a whole.
    let shrink = |n: &Node| n.field.as_ref().map_or(1.0, |f| (f.size * FOREIGN / 16.0).min(1.0));
    let k = shrink(n);
    let r = |n: &Node| n.rect.times(FOREIGN);
    let sides = |n: &Node| {
        [
            ("left", r(n).x),
            ("top", r(n).y),
            ("width", r(n).w / shrink(n)),
            ("height", r(n).h / shrink(n)),
        ]
    };
    match old.map(sides) {
        Some(b) => {
            for ((k, v), (_, was)) in sides(n).into_iter().zip(b) {
                if v != was {
                    property(e, k, &format!("{v}px"))
                }
            }
        }
        None => e.style().set_css_text(
            &sides(n)
                .iter()
                .map(|(k, v)| format!("{k}:{v}px;"))
                .chain(e.get_attribute("style"))
                .collect::<alloc::string::String>(),
        ),
    }
    if old.is_none_or(|o| o.label != n.label) {
        match n.role {
            Role::Text | Role::Heading | Role::Tooltip | Role::Status => e.set_text_content(Some(&n.label)),
            _ if !n.label.is_empty() => attribute(e, "aria-label", &n.label),
            _ => {}
        }
    }
    if let Some(f) = n.field.as_ref().filter(|_| old.is_none_or(|o| o.field != n.field)) {
        let px = |v: f32| v * FOREIGN / k;
        let [left, top, right, bottom] = f.pad.map(px);
        // One line sits in the middle by itself.
        let (top, bottom, height) = if f.multiline {
            (top, bottom, format!("{}px", px(f.height)))
        } else {
            (0.0, 0.0, "normal".into())
        };
        let all = [
            (
                "font",
                format!(
                    "{} {}px/{height} {}",
                    f.weight,
                    px(f.size),
                    match f.font {
                        "" => "oi,sans-serif".into(),
                        "mono" => "oi-mono,oi,monospace".into(),
                        n => format!("'oi-{n}',oi,sans-serif"),
                    }
                ),
            ),
            ("letter-spacing", format!("{}px", px(f.tracking))),
            ("padding", format!("{top}px {right}px {bottom}px {left}px")),
            ("transform", if k < 1.0 { format!("scale({k})") } else { "none".into() }),
            ("white-space", if f.wraps { "pre-wrap" } else { "pre" }.into()),
        ];
        for (k, v) in all {
            property(e, k, &v)
        }
        e.set_scroll_left(libm::roundf(px(f.shift)) as i32);
    }
    let said = |on: Option<bool>, was: fn(&Node) -> Option<bool>, name: &str| {
        if let Some(v) = on.filter(|_| old.is_none_or(|o| was(o) != on)) {
            attribute(e, name, if v { "true" } else { "false" })
        }
    };
    said(
        n.checked,
        |o| o.checked,
        if n.role == Role::Tab {
            "aria-selected"
        } else {
            "aria-checked"
        },
    );
    said(n.expanded, |o| o.expanded, "aria-expanded");
    if let Some(r) = n.range.filter(|_| old.is_none_or(|o| o.range != n.range)) {
        for (k, v) in [
            ("aria-valuemin", r.from),
            ("aria-valuemax", r.to),
            ("aria-valuenow", r.at),
        ] {
            attribute(e, k, &format!("{v}"))
        }
    }
    if n.stop != old.is_none_or(|o| o.stop) {
        if n.stop {
            let _ = e.remove_attribute("tabindex");
        } else if e.tag_name() == "BUTTON" || input_of(e).is_some() {
            attribute(e, "tabindex", "-1")
        }
    }
    if n.disabled != old.is_some_and(|o| o.disabled) {
        if n.disabled {
            attribute(e, "disabled", "")
        } else {
            let _ = e.remove_attribute("disabled");
        }
    }
    if let (Some(v), Some(i)) = (&n.value, input_of(e)) {
        put(i, v)
    }
}

/// An element as a text field, if it is one. The two kinds have everything we use in common.
fn input_of(e: &dom::Element) -> Option<&dom::HtmlInputElement> {
    matches!(&*e.tag_name(), "INPUT" | "TEXTAREA").then(|| e.unchecked_ref())
}
/// Changes what a field says. In a long one as if it had been typed, so the browser can still undo what came before.
fn put(i: &dom::HtmlInputElement, value: &str) {
    let old = i.value();
    if old == value {
        return;
    }
    if i.tag_name() == "TEXTAREA" && document().active_element().as_ref() == Some(i.as_ref()) {
        let front = old
            .chars()
            .zip(value.chars())
            .take_while(|(a, b)| a == b)
            .map(|c| c.0.len_utf8())
            .sum::<usize>();
        let back = old[front..]
            .chars()
            .rev()
            .zip(value[front..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|c| c.0.len_utf8())
            .sum::<usize>();
        let new = &value[front..value.len() - back];
        let _ = i.set_selection_range(to_units(&old, front), to_units(&old, old.len() - back));
        exec_command(if new.is_empty() { "delete" } else { "insertText" }, false, new);
    }
    if i.value() != value {
        i.set_value(value)
    }
}
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = document, js_name = execCommand)]
    fn exec_command(name: &str, ui: bool, text: &str) -> bool;
    #[wasm_bindgen(js_namespace = ["navigator", "clipboard"], js_name = writeText, catch)]
    fn write_text(text: &str) -> Result<js_sys::Promise, JsValue>;
}

/// The same text views the headless tools print, for agents driving a real browser: `oi("tree")`.
#[wasm_bindgen]
pub fn oi(command: &str) -> String {
    host(|h| {
        let (verb, rest) = command.split_once(' ').unwrap_or((command, ""));
        match verb {
            "tree" => crate::debug::tree(&h.stage),
            "see" => crate::debug::semantics(&h.stage),
            "why" => {
                let (id, prop) = rest.trim_start_matches('#').split_once('.').unwrap_or((rest, "w"));
                crate::debug::why(&h.stage, id.parse().unwrap_or(0), prop)
            }
            "changes" => {
                h.stage.window.update(|w| w.show_changes = rest != "off");
                schedule();
                rest.into()
            }
            "mirror" => {
                if rest == "off" {
                    forget(TOLD)
                }
                h.reflect(rest != "off");
                rest.into()
            }
            "lose" => {
                if let Some(s) = &h.screen {
                    s.gpu.device().destroy()
                }
                "destroyed the GPU device; it should recover automatically".into()
            }
            "times" => {
                let t = core::mem::take(&mut h.times);
                format!(r#"{{"longest":{},"ahead":{}}}"#, t.longest, t.ahead)
            }
            "fonts" => if font::loading() { "loading" } else { "ready" }.into(),
            "stats" => format!(
                "{}, {} last frame drew {:?} regions/quads, {} KiB of wasm memory",
                h.stage.describe(),
                image::describe(),
                h.screen.as_ref().map(|s| s.gpu.stats).unwrap_or_default(),
                core::arch::wasm32::memory_size(0) * 64
            ),
            _ => "tree · see · why #ID.PROP · changes off|on · stats · times · fonts · mirror off|on · lose".into(),
        }
    })
    .unwrap_or_default()
}

// Why wasm is about to stop, and whether the console knows.
crate::local!(static WHY: RefCell<Option<(Str, bool)>> = RefCell::new(None));
/// Stops with a trap, which `caught` catches.
pub(crate) fn trap(why: Str, is_known: bool) -> ! {
    WHY.with(|w| *w.borrow_mut() = Some((why, is_known)));
    core::arch::wasm32::unreachable()
}
#[wasm_bindgen]
extern "C" {
    /// Has the page call it, as only that can catch a trap. It's the plainest thing there is that calls something right away.
    #[wasm_bindgen(js_namespace = Reflect, js_name = apply, catch)]
    fn apply(f: &mut dyn FnMut(), this: &JsValue, with: &js_sys::Array) -> Result<(), JsValue>;
}
crate::local!(static NOTHING: js_sys::Array = js_sys::Array::new());
/// Runs `f`, and says why if it stopped halfway. Nothing it had going has been cleaned up then: see `fail.rs`.
pub(crate) fn caught(f: &mut dyn FnMut()) -> Result<(), (Str, bool)> {
    let mut f = || f();
    NOTHING.with(|n| apply(&mut f, &JsValue::UNDEFINED, n)).map_err(|e| {
        // It may also be the browser that stopped it, when it was in too deep.
        let theirs = || {
            (
                e.as_string().unwrap_or_else(|| "The browser stopped it".into()).into(),
                false,
            )
        };
        WHY.with(|w| w.borrow_mut().take()).unwrap_or_else(theirs)
    })
}

#[cfg(target_os = "none")]
mod runtime {
    use alloc::string::{String, ToString};
    use core::fmt::Write;
    #[global_allocator]
    static ALLOCATOR: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

    #[panic_handler]
    fn panic(info: &core::panic::PanicInfo) -> ! {
        let mut s = String::new();
        let _ = write!(s, "{info}");
        web_sys::console::error_1(&s.into());
        super::trap(info.message().to_string().into(), true)
    }
}
