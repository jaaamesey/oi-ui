//! The browser host, in two halves. The page has the one canvas there is, takes all input, and scrolls: that's `page.rs`. The app runs in a
//! worker and says what there is to draw: that's `app.rs`. So however long the app is busy, what's on screen still answers. They share nothing, and talk
//! in messages: see `wire.rs`.
mod app;
mod page;
mod system;
mod screen;
pub(crate) mod wire;
use crate::{
    Font, Signal, Str,
    window::{FOREIGN, Window},
};
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::cell::{Cell, RefCell};
use js_sys::{Array, Function, Promise, Uint8Array};
pub(crate) use system::{shape, shaper_font};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;
use web_sys as dom;
use wire::Wire;

/// A picture the browser has decoded.
pub use web_sys::ImageBitmap as Bitmap;

// What pages and workers both have.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(f: &Function, ms: i32);
    #[wasm_bindgen(js_name = requestAnimationFrame)]
    fn request_frame(f: &Function);
    #[wasm_bindgen(js_name = fetch)]
    fn get(from: &str) -> Promise;
    #[wasm_bindgen(js_name = createImageBitmap, catch)]
    fn bitmap_of(data: &dom::ImageData) -> Result<Promise, JsValue>;
    #[wasm_bindgen(js_name = addEventListener)]
    fn listen_to(name: &str, f: &Function);
    #[wasm_bindgen(thread_local_v2, js_name = performance)]
    static PERFORMANCE: dom::Performance;
}

local!(static START: RefCell<Option<wire::Start>> = RefCell::new(None));
// How far this clock is ahead of the page's, as every worker has its own.
local!(static SHIFT: Cell<f64> = Cell::new(0.0));

/// Runs an app over the whole page. `launch!` calls this, first on the page and then again in the worker that makes.
pub fn run(fonts: &[Font], app: impl Fn(Signal<Window>) + 'static) {
    open(fonts, Box::new(app))
}
/// Not generic, so that an app doesn't compile all this again.
pub fn open(fonts: &[Font], app: Box<dyn Fn(Signal<Window>)>) {
    match START.with(|s| s.borrow_mut().take()) {
        Some(start) => app::open(start, fonts, app),
        // Should it stop before it has started, the browser says so, as nobody else has asked.
        None => drop(page::open("oi_main", &Array::new())),
    }
}
/// For whatever starts apps in a way of its own. On a page, it has a worker call what this module exports under that name, with these, and is
/// done once the app has started. In the worker there's nothing, as that's where to go on.
pub fn elsewhere(name: &str, with: &Array) -> Option<Promise> {
    START.with(|s| s.borrow().is_none()).then(|| page::open(name, with))
}
/// What the worker hears first: what the app starts with.
#[wasm_bindgen]
pub fn oi_start(start: &[u8]) {
    let start = wire::Start::get(&mut &*start).expect("the page has the same build");
    START.with(|s| *s.borrow_mut() = Some(start));
    app::watch()
}

fn message(bytes: &[u8], along: &[&JsValue]) -> (Array, Array) {
    let (all, moved, bytes) = (Array::new(), Array::new(), Uint8Array::from(bytes));
    all.push(&"oi".into());
    moved.push(&bytes.buffer());
    all.push(&bytes);
    for it in along {
        all.push(it);
        moved.push(it);
    }
    (all, moved)
}
/// What's in a message and what came along, unless it's the app's own.
fn said(data: &JsValue) -> Option<(Vec<u8>, Array)> {
    let all: &Array = data.dyn_ref()?;
    if all.get(0).as_string()? != "oi" {
        return None;
    }
    Some((
        all.get(1).dyn_into::<Uint8Array>().ok()?.to_vec(),
        all.slice(2, all.length()),
    ))
}

/// What the browser refuses is one thing that's wrong, so it's said, and the app goes on.
fn tried<T>(it: Result<T, JsValue>) {
    if let Err(why) = it {
        warn(&format!("the browser refused something: {why:?}"))
    }
}
/// The time, by the page's clock.
pub(crate) fn now() -> f64 {
    PERFORMANCE.with(|p| p.now()) + SHIFT.with(Cell::get)
}
pub(crate) fn warn(message: &str) {
    dom::console::warn_1(&format!("oi-ui: {message}").into())
}
pub(crate) fn changed() {
    app::changed()
}
pub(crate) fn schedule() {
    app::schedule()
}
pub fn load(key: &str) -> Option<Str> {
    app::load(key)
}
pub fn forget(key: &str) {
    app::keep(key, None)
}
pub fn save(key: &str, value: &str) {
    app::keep(key, Some(value))
}

/// The same text views the headless tools print, for agents driving a real browser: `await oi("tree")`.
#[wasm_bindgen]
pub fn oi(command: &str) -> Promise {
    page::ask(command)
}
/// Where the app runs, for a page that has something of its own to tell it.
#[wasm_bindgen]
pub fn worker() -> Option<dom::Worker> {
    page::worker()
}

// Why wasm is about to stop, and whether the console knows.
local!(static WHY: RefCell<Option<(Str, bool)>> = RefCell::new(None));
/// Stops with a trap, which `caught` catches.
pub(crate) fn trap(why: Str, is_known: bool) -> ! {
    WHY.with(|w| *w.borrow_mut() = Some((why, is_known)));
    core::arch::wasm32::unreachable()
}
#[wasm_bindgen]
extern "C" {
    /// Has the browser call it, as only that can catch a trap. It's the plainest thing there is that calls something right away.
    #[wasm_bindgen(js_namespace = Reflect, js_name = apply, catch)]
    fn apply(f: &mut dyn FnMut(), this: &JsValue, with: &Array) -> Result<(), JsValue>;
}
crate::local!(static NOTHING: Array = Array::new());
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
