//! oi-ui: Own Interface. Reactivity, layout and rendering as one graph.
#![no_std]
// Some of it is only for graphics cards and clipboards.
#![cfg_attr(bare, allow(dead_code))]
extern crate alloc;
// What `#[derive(Sent)]` writes goes by this name, in here too.
#[cfg(not(bare))]
extern crate self as oi_ui;
#[cfg(native)]
#[doc(hidden)]
pub extern crate std;

/// Per-thread state with `std`, plain statics on what has only one thread: wasm, and machines without an OS.
#[cfg(native)]
macro_rules! local {
    (static $n:ident: $t:ty = $e:expr) => {
        std::thread_local!(
            static $n: $t = $e;
        );
    };
}
#[cfg(not(native))]
macro_rules! local {
    (static $n:ident: $t:ty = $e:expr) => {
        static $n: $crate::Local<$t> = $crate::Local::new(|| $e);
    };
}

pub(crate) use local;

/// A signal that never changes, made the first time it's needed and then shared by everything that gets here: what a prop is unless it's
/// given.
#[doc(hidden)]
#[cfg(native)]
#[macro_export]
macro_rules! constant {
    ($t:ty, $e:expr) => {{
        $crate::std::thread_local!(
            static ONE: $crate::reactive::Constant<$t> = const { $crate::reactive::Constant::new() };
        );
        ONE.with(|c| c.get(|| $crate::reactive::given::<$t>($e)))
    }};
}
#[doc(hidden)]
#[cfg(not(native))]
#[macro_export]
macro_rules! constant {
    ($t:ty, $e:expr) => {{
        static ONE: $crate::Local<$crate::reactive::Constant<$t>> = $crate::Local::new($crate::reactive::Constant::new);
        ONE.with(|c| c.get(|| $crate::reactive::given::<$t>($e)))
    }};
}

#[cfg(not(native))]
#[doc(hidden)]
pub struct Local<T> {
    cell: core::cell::OnceCell<T>,
    init: fn() -> T,
}
// SAFETY: wasm without atomics has one thread, checked below. So has a machine without an OS, as long as nothing
// that interrupts it calls into here: see `bare`.
#[cfg(not(native))]
#[expect(
    unsafe_code,
    reason = "only `std` has a safe way to keep what isn't `Sync` in a static"
)]
unsafe impl<T> Sync for Local<T> {}
#[cfg(all(target_family = "wasm", target_feature = "atomics"))]
compile_error!("oi-ui's runtime is single-threaded; build without wasm atomics");
#[cfg(not(native))]
impl<T> Local<T> {
    pub const fn new(init: fn() -> T) -> Self {
        Local {
            cell: core::cell::OnceCell::new(),
            init,
        }
    }
    pub fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R {
        f(self.cell.get_or_init(self.init))
    }
}

pub mod animate;
pub mod background;
pub mod blocks;
pub mod debug;
pub mod element;
#[doc(hidden)]
pub mod fail;
pub mod font;
#[cfg(not(any(oi_outline, bare)))]
pub mod gpu;
pub mod grid;
pub mod image;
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
pub mod semantics;
pub mod sent;
mod slow;
pub mod stage;
mod str;
pub mod task;
pub mod text;
pub mod theme;
#[cfg(not(bare))]
mod threaded;
pub mod window;

#[cfg(bare)]
pub mod bare;
#[cfg(feature = "headless")]
pub mod headless;
#[cfg(native)]
pub mod native;
#[cfg(bare)]
pub(crate) use bare::deep;
/// Elsewhere there's enough stack for anything.
#[cfg(not(bare))]
#[inline(always)]
pub(crate) fn deep<R>(f: impl FnOnce() -> R) -> R {
    f()
}
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_family = "wasm")]
#[cfg_attr(oi_outline, path = "outline.rs")]
pub mod web;

pub use font::Font;
pub use list::List;
pub use oi_ui_macros::{Sent, ui};
pub use paint::{Inks, Marks};
pub use reactive::Signal;
pub use sent::Sent;
pub use str::Str;
pub use theme::Color;

/// Everything an app needs in scope.
pub mod prelude {
    pub use crate::{
        Color, Inks, List, Marks, Sent, Signal, Str, copy, insert, rewrite,
        storage::{self, storage},
        typing, ui,
    };
    pub use crate::{
        animate::{Between, Motion, after, at_once, ease, ease_from, every, over, spring, thrown, turning},
        background::background,
        element::{Align, Drag, Key, Len, Num, On, Pull, Role, Spot, Ui, Word},
        grid::{at_least, each, fr},
        image::{Src, tiled},
        morph::{Area, Pose, arc},
        reactive::{Mut, batch, effect, on_cleanup, untrack},
        task::{fetch, fetch_text},
        text::{bow, circle},
    };
    pub use crate::{
        element::fade,
        theme::{Motions, Paint, Palette, Radii, TextStyle, Type, linear, radial, radial_at},
        window::Window,
    };
    /// Which only programs with all of `std` have by themselves.
    pub use alloc::vec::Vec;
}

#[doc(hidden)]
pub use alloc::vec::Vec as __Vec;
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
        pub extern "C" fn oi_main() { $crate::web::run($fonts, |window| { #[allow(unused_imports)] use $crate::element::NoWindow; $crate::__component($app::props().window($crate::element::Root(window))) }) }
        /// Opens the app in a window, until that's closed.
        #[cfg(not(any(target_family = "wasm", target_os = "none")))]
        pub fn main() { $crate::native::run(env!("CARGO_PKG_NAME"), concat!(env!("CARGO_MANIFEST_DIR"), "/web"), $fonts, |window| { #[allow(unused_imports)] use $crate::element::NoWindow; $crate::__component($app::props().window($crate::element::Root(window))) }) }
    };
}

fn log(message: &str) {
    #[cfg(target_family = "wasm")]
    web::warn(message);
    #[cfg(bare)]
    bare::warn(message);
    #[cfg(native)]
    std::eprintln!("oi-ui: {message}");
}

local!(static COPIED: core::cell::RefCell<Option<Str>> = core::cell::RefCell::new(None));
/// Puts text on the clipboard. Browsers only allow it in answer to a click or a key.
pub fn copy(text: impl Into<Str>) {
    if !reactive::spoil() {
        COPIED.with(|c| *c.borrow_mut() = Some(text.into()))
    }
}
/// What to put there, for hosts.
pub(crate) fn copied() -> Option<Str> {
    COPIED.with(|c| c.borrow_mut().take())
}

/// Something to do to whichever field has focus: type over what's selected, or say something else altogether with the caret there.
pub(crate) enum Edit {
    Insert(Str),
    Rewrite(Str, usize),
}
local!(static INSERTED: core::cell::RefCell<alloc::vec::Vec<Edit>> = core::cell::RefCell::new(alloc::vec::Vec::new()));
/// Types into whichever text field has focus, over what's selected. For keys drawn on the screen.
pub fn insert(text: impl Into<Str>) {
    if !reactive::spoil() {
        INSERTED.with(|c| c.borrow_mut().push(Edit::Insert(text.into())))
    }
}
/// Replaces everything in whichever text field has focus, and puts the caret at `caret`. Undoing takes it back in one step.
pub fn rewrite(text: impl Into<Str>, caret: usize) {
    if !reactive::spoil() {
        INSERTED.with(|c| c.borrow_mut().push(Edit::Rewrite(text.into(), caret)))
    }
}
/// Whether a text field has focus. What asks while it's built is brought up to date when that changes, like keys that only show then.
pub fn typing() -> bool {
    *animate::clocks().typing.it()
}
pub(crate) fn inserted() -> alloc::vec::Vec<Edit> {
    INSERTED.with(|c| c.take())
}

/// Small values that outlive the app. The browser's local storage on the web, and a file
/// each in the user's data folder for an app with a window. Tests keep them in memory.
pub mod storage {
    #[cfg(bare)]
    use crate::bare as host;
    #[cfg(native)]
    use crate::native as host;
    #[cfg(target_family = "wasm")]
    use crate::web as host;
    use crate::{
        Signal, Str,
        reactive::{Scope, effect, on_end, put_back, spoil},
    };
    use alloc::{collections::BTreeMap, rc::Rc, string::String};
    use core::cell::{Cell, RefCell};

    crate::local!(static DRAFTS: RefCell<BTreeMap<String, Option<Str>>> = RefCell::default());
    /// What a row that's only made ready keeps is there for as long as that's being made, and never gets to the host.
    fn draft(key: &str, value: Option<&str>) {
        let key = String::from(key);
        let was = DRAFTS.with(|d| d.borrow_mut().insert(key.clone(), value.map(Str::from)));
        put_back(move || {
            DRAFTS.with(|d| match was {
                Some(v) => d.borrow_mut().insert(key, v),
                None => d.borrow_mut().remove(&key),
            });
        })
    }

    pub fn load(key: impl AsRef<str>) -> Option<Str> {
        // Nothing tells when it changes.
        if spoil()
            && let Some(v) = DRAFTS.with(|d| d.borrow().get(key.as_ref()).cloned())
        {
            return v;
        }
        host::load(key.as_ref())
    }
    pub fn save(key: impl AsRef<str>, value: impl AsRef<str>) {
        if spoil() {
            return draft(key.as_ref(), Some(value.as_ref()));
        }
        host::save(key.as_ref(), value.as_ref())
    }
    pub fn forget(key: impl AsRef<str>) {
        if spoil() {
            return draft(key.as_ref(), None);
        }
        host::forget(key.as_ref())
    }

    /// Text that's kept under `key`, and starts as `default`. When the key changes it goes over to what's kept there.
    pub fn storage(key: impl Into<Signal<Str>>, default: impl Into<Signal<Str>>) -> Signal<Str> {
        let (key, default) = (key.into(), default.into());
        // What was written last, and under which key: that of when it was written, which may have changed since.
        let (last, unsaved) = (Signal::new(None::<(Str, Str)>), Rc::new(Cell::new(false)));
        let put = {
            let unsaved = unsaved.clone();
            move || {
                if unsaved.take()
                    && let Some((k, v)) = &*last.peek()
                {
                    if *v == *default.peek() { forget(k) } else { save(k, v) }
                }
            }
        };
        // It's kept even while effects in here wait, as they do in an arm that `keep` has put away, and as it all goes.
        let saver = Scope::outermost().map_or_else(Scope::new, |s| s.run(Scope::new));
        {
            let put = put.clone();
            saver.run(|| {
                effect(move || {
                    last.it();
                    put()
                })
            })
        }
        {
            let put = put.clone();
            on_end(move || {
                put();
                saver.dispose()
            })
        }
        let value = Signal::derive(move || match &*last.it() {
            Some((k, v)) if *k == *key.it() => v.clone(),
            _ => load(&*key.it()).unwrap_or_else(|| (*default.peek()).clone()),
        });
        value.written(move |v| {
            let k = (*key.peek()).clone();
            // What saves it isn't in the row, so it wouldn't notice.
            if !spoil() {
                if (*last.peek()).as_ref().is_some_and(|l| l.0 != k) {
                    put()
                }
                unsaved.set(true)
            }
            last.set(Some((k, v.clone())))
        })
    }
}

/// The README's example has to compile.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;
