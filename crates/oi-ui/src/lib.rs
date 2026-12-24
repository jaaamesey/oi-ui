//! oi-ui: Own Interface. Reactivity, layout and rendering as one graph.
#![no_std]
// Some of it is only for graphics cards and clipboards.
#![cfg_attr(all(target_os = "none", not(target_family = "wasm")), allow(dead_code))]
extern crate alloc;
#[cfg(not(any(target_family = "wasm", target_os = "none")))]
extern crate std;

/// Per-thread state with `std`, plain statics on what has only one thread: wasm, and machines without an OS.
#[cfg(not(any(target_family = "wasm", target_os = "none")))]
macro_rules! local {
    (static $n:ident: $t:ty = $e:expr) => { std::thread_local!(static $n: $t = $e;); };
}
#[cfg(any(target_family = "wasm", target_os = "none"))]
macro_rules! local {
    (static $n:ident: $t:ty = $e:expr) => { static $n: $crate::Local<$t> = $crate::Local::new(|| $e); };
}

pub(crate) use local;

#[cfg(any(target_family = "wasm", target_os = "none"))]
struct Local<T> { cell: core::cell::OnceCell<T>, init: fn() -> T }
// SAFETY: wasm without atomics has one thread, checked below. So has a machine without an OS, as long as nothing
// that interrupts it calls into here: see `bare`.
#[cfg(any(target_family = "wasm", target_os = "none"))]
#[expect(unsafe_code, reason = "only `std` has a safe way to keep what isn't `Sync` in a static")]
unsafe impl<T> Sync for Local<T> {}
#[cfg(all(target_family = "wasm", target_feature = "atomics"))]
compile_error!("oi-ui's runtime is single-threaded; build without wasm atomics");
#[cfg(any(target_family = "wasm", target_os = "none"))]
impl<T> Local<T> {
    const fn new(init: fn() -> T) -> Self { Local { cell: core::cell::OnceCell::new(), init } }
    fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R { f(self.cell.get_or_init(self.init)) }
}

pub mod animate;
pub mod debug;
pub mod element;
pub mod font;
#[cfg(not(any(oi_outline, all(target_os = "none", not(target_family = "wasm")))))]
pub mod gpu;
pub mod image;
pub mod grid;
mod indent;
mod input;
mod layout;
pub mod list;
pub mod morph;
pub mod paint;
pub mod raster;
pub mod reactive;
pub mod rows;
mod scroll;
mod slow;
#[cfg(any(feature = "headless", all(target_os = "none", not(target_family = "wasm"))))]
pub mod soft;
pub mod semantics;
pub mod stage;
mod str;
pub mod task;
pub mod text;
pub mod theme;
pub mod window;

#[cfg(feature = "headless")]
pub mod headless;
#[cfg(not(any(target_family = "wasm", target_os = "none")))]
pub mod native;
#[cfg(all(target_os = "none", not(target_family = "wasm")))]
pub mod bare;
#[cfg(all(target_os = "none", not(target_family = "wasm")))]
pub(crate) use bare::deep;
/// Elsewhere there's enough stack for anything.
#[cfg(not(all(target_os = "none", not(target_family = "wasm"))))]
#[inline(always)]
pub(crate) fn deep<R>(f: impl FnOnce() -> R) -> R { f() }
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_family = "wasm")]
#[cfg_attr(oi_outline, path = "outline.rs")]
pub mod web;

pub use font::Font;
pub use list::List;
pub use paint::{Inks, Marks};
pub use oi_ui_macros::ui;
pub use reactive::Signal;
pub use str::Str;
pub use theme::Color;

/// Everything an app needs in scope.
pub mod prelude {
    pub use crate::{Color, Inks, List, Marks, Signal, Str, copy, insert, rewrite, typing, ui, storage::{self, storage}};
    pub use crate::{animate::{Between, Motion, after, at_once, ease, ease_from, over, spring, thrown, turning}, element::{Align, Drag, Key, Pull, Spot, Len, Num, On, Role, Ui}, grid::{at_least, each, fr}, morph::{Area, Pose, arc}, image::{Src, tiled}, text::{bow, circle}, reactive::{batch, effect, on_cleanup, untrack}, task::{fetch, fetch_text}};
    pub use crate::{element::fade, theme::{Motions, Paint, Palette, Radii, TextStyle, Type, linear, radial, radial_at}, window::Window};
}

#[doc(hidden)]
pub use element::component as __component;

/// Makes this crate an app whose root is `$app`, which takes `window: Window`: a web page when built for
/// wasm, and otherwise a window, opened by the `main` this makes.
///
/// English comes built in and other scripts are fetched when needed. `launch!(App, fonts: [...])` puts
/// your own `Font`s first, in place of the built-in one.
#[macro_export]
macro_rules! launch {
    ($app:ident) => { $crate::launch!(@ $app, $crate::font::ENGLISH); };
    ($app:ident, fonts: [$($font:expr),* $(,)?]) => { $crate::launch!(@ $app, &[$($font),*]); };
    (@ $app:ident, $fonts:expr) => {
        #[cfg(target_family = "wasm")]
        #[unsafe(no_mangle)]
        #[allow(unsafe_code)] // A name of its own is what the page calls it by, and could clash with another's.
        pub extern "C" fn oi_main() { $crate::web::run($fonts, |window| { #[allow(unused_imports)] use $crate::element::NoWindow; $crate::__component($app::props().window(window)) }) }
        /// Opens the app in a window, until that's closed.
        #[cfg(not(any(target_family = "wasm", target_os = "none")))]
        pub fn main() { $crate::native::run(env!("CARGO_PKG_NAME"), concat!(env!("CARGO_MANIFEST_DIR"), "/web"), $fonts, |window| { #[allow(unused_imports)] use $crate::element::NoWindow; $crate::__component($app::props().window(window)) }) }
    };
}

fn log(message: &str) {
    #[cfg(target_family = "wasm")]
    web::warn(message);
    #[cfg(all(target_os = "none", not(target_family = "wasm")))]
    bare::warn(message);
    #[cfg(not(any(target_family = "wasm", target_os = "none")))]
    std::eprintln!("oi-ui: {message}");
}

local!(static COPIED: core::cell::RefCell<Option<Str>> = core::cell::RefCell::new(None));
/// Puts text on the clipboard. Browsers only allow it in answer to a click or a key.
pub fn copy(text: impl Into<Str>) { COPIED.with(|c| *c.borrow_mut() = Some(text.into())) }
/// What to put there, for hosts.
pub(crate) fn copied() -> Option<Str> { COPIED.with(|c| c.borrow_mut().take()) }

/// Something to do to whichever field has focus: type over what's selected, or say something else altogether with the caret there.
pub(crate) enum Edit { Insert(Str), Rewrite(Str, usize) }
local!(static INSERTED: core::cell::RefCell<alloc::vec::Vec<Edit>> = core::cell::RefCell::new(alloc::vec::Vec::new()));
/// Types into whichever text field has focus, over what's selected. For keys drawn on the screen.
pub fn insert(text: impl Into<Str>) { INSERTED.with(|c| c.borrow_mut().push(Edit::Insert(text.into()))) }
/// Replaces everything in whichever text field has focus, and puts the caret at `caret`. Undoing takes it back in one step.
pub fn rewrite(text: impl Into<Str>, caret: usize) { INSERTED.with(|c| c.borrow_mut().push(Edit::Rewrite(text.into(), caret))) }
/// Whether a text field has focus. What asks while it's built is brought up to date when that changes, like keys that only show then.
pub fn typing() -> bool { *animate::clocks().typing.it() }
pub(crate) fn inserted() -> alloc::vec::Vec<Edit> { INSERTED.with(|c| c.take()) }

/// Small values that outlive the app. The browser's local storage on the web, and a file
/// each in the user's data folder for an app with a window. Tests keep them in memory.
pub mod storage {
    #[cfg(all(target_os = "none", not(target_family = "wasm")))]
    use crate::bare as host;
    #[cfg(not(any(target_family = "wasm", target_os = "none")))]
    use crate::native as host;
    #[cfg(target_family = "wasm")]
    use crate::web as host;
    use crate::{Signal, Str, reactive::{effect, on_cleanup}};
    use alloc::rc::Rc;
    use core::cell::Cell;

    pub fn load(key: impl AsRef<str>) -> Option<Str> { host::load(key.as_ref()) }
    pub fn save(key: impl AsRef<str>, value: impl AsRef<str>) { host::save(key.as_ref(), value.as_ref()) }
    pub fn forget(key: impl AsRef<str>) { host::forget(key.as_ref()) }

    /// Text that's kept under `key`, and starts as `default`. When the key changes it goes over to what's kept there.
    pub fn storage(key: impl Into<Signal<Str>>, default: impl Into<Signal<Str>>) -> Signal<Str> {
        let (key, default) = (key.into(), default.into());
        // What was written last, and under which key: that of when it was written, which may have changed since.
        let (last, unsaved) = (Signal::new(None::<(Str, Str)>), Rc::new(Cell::new(false)));
        let put = { let unsaved = unsaved.clone(); move || if unsaved.take() && let Some((k, v)) = &*last.peek() { if *v == *default.peek() { forget(k) } else { save(k, v) } } };
        { let put = put.clone(); effect(move || { last.it(); put() }) }
        // Its effects don't run any more when it goes.
        on_cleanup(put.clone());
        let value = Signal::derive(move || match &*last.it() {
            Some((k, v)) if *k == *key.it() => v.clone(),
            _ => load(&*key.it()).unwrap_or_else(|| (*default.peek()).clone()),
        });
        value.written(move |v| { let k = (*key.peek()).clone(); if (*last.peek()).as_ref().is_some_and(|l| l.0 != k) { put() } unsaved.set(true); last.set(Some((k, v.clone()))) })
    }
}

/// The README's example has to compile.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;
