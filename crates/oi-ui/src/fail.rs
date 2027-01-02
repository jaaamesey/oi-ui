//! Keeps what goes wrong in one part of an app from stopping the rest: `failed` in markup.
//!
//! Whatever panics, or has a `?` that comes to nothing, is given up on right there. The nearest `failed` around it shows instead of all it's
//! around, and what that was is thrown away, as nobody knows what state it's in. Trying again makes it anew. All that's outside goes on as
//! if nothing had happened. A callback that fails has broken nothing that shows, so what's around it is only covered, and is back as it was.
//!
//! An app is around everything in it, so there's always something to go to. The library shows a plain notice for that.
//!
//! How it's done: whatever runs an app's code does so in a `guard`, and has nothing of the library's half done outside of that. Natively a
//! panic unwinds to there. In a browser it stops wasm with a trap, which goes through the page like any other exception, so that's where the
//! guard catches it. Nothing cleans up after itself on the way then. So a guard remembers how the graph was and puts that back, wherever it
//! runs, and nothing may be locked while an app's code runs. What a trap leaves behind is never freed, which only matters if it happens
//! all day. Without an operating system it's the same, but for how little memory
//! there may be, and `bare::Host::caught` is what gets back to a guard. Running out of memory while the graph is locked is still the end.
use crate::{
    Signal, Str,
    element::Notice,
    reactive::{Id, Mark, Scope, ailing, batch, effect_now, log_once, mark, news, reset, watch},
};
#[cfg(native)]
use alloc::boxed::Box;
use alloc::{rc::Rc, vec::Vec};
use core::cell::{Cell, RefCell};

crate::local!(static PASSED: RefCell<Option<Said>> = RefCell::new(None));
/// What it was part of, and what it went by.
type Said = (Option<Scope>, Vec<Id>);
/// What went wrong, and where.
pub(crate) struct Fault {
    why: Str,
    /// Whether the console has heard of it. A panic is always reported there, with where it was.
    is_known: bool,
    said: Said,
}

/// Gives up on what's going on. It goes to the nearest `failed`.
pub(crate) fn throw(why: Str, is_known: bool) -> ! {
    #[cfg(native)]
    std::panic::resume_unwind(Box::new(Thrown(why.as_ref().into(), is_known)));
    #[cfg(target_family = "wasm")]
    crate::web::trap(why, is_known);
    #[cfg(bare)]
    {
        // Whoever hears of a panic there logs it.
        let _ = is_known;
        panic!("{why}")
    }
}
#[cfg(native)]
struct Thrown(alloc::string::String, bool);

/// What's in there, or on to the nearest `failed` with why there's nothing: a `?` in `ui!`.
#[doc(hidden)]
pub fn or_fail<O: crate::task::Outcome>(of: O) -> O::Good {
    match of.good() {
        Ok(v) => v,
        Err(why) => throw(why, false),
    }
}

/// Runs `f`, and says what went wrong if it didn't get to the end.
pub(crate) fn guard<R>(f: impl FnOnce() -> R) -> Result<R, Fault> {
    let was: Mark = mark();
    let (mut f, mut out) = (Some(f), None);
    let ran = caught(&mut || out = f.take().map(|f| f()));
    match (ran, out) {
        (Ok(()), Some(v)) => Ok(v),
        (ran, _) => {
            let (why, is_known) = ran.err().unwrap_or_default();
            let said = reset(was);
            // When it was only passed on, it's still about where it came from.
            let said = PASSED.with(|p| p.borrow_mut().take()).unwrap_or(said);
            Err(Fault { why, is_known, said })
        }
    }
}
#[cfg(native)]
fn caught(f: &mut dyn FnMut()) -> Result<(), (Str, bool)> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| {
        let e = match e.downcast::<Thrown>() {
            Ok(t) => return (t.0.as_str().into(), t.1),
            Err(e) => e,
        };
        let why = e
            .downcast_ref::<&'static str>()
            .map(|s| Str::from(*s))
            .or_else(|| e.downcast_ref::<alloc::string::String>().map(|s| s.as_str().into()));
        (why.unwrap_or_default(), true)
    })
}
#[cfg(bare)]
use crate::bare::caught;
#[cfg(target_family = "wasm")]
use crate::web::caught;

impl Fault {
    pub fn why(self) -> Str {
        self.why
    }
    /// What it went by.
    pub fn by(&self) -> &[Id] {
        &self.said.1
    }
    pub fn throw(self) -> ! {
        PASSED.with(|p| *p.borrow_mut() = Some(self.said));
        throw(self.why, self.is_known)
    }
    /// Has the nearest `failed` show it, around where it was written. One that shows something already is what failed, so then it's for the
    /// next. With none left there's no app any more. If `is_whole` nothing that shows has broken, so there it stops.
    ///
    /// Where it was written may be gone by now, or never have been in an app. Then it's for `or`. Without that nothing can show it, and
    /// nothing that shows has to go, so only the console hears of it.
    pub fn settle(self, is_whole: bool, or: Option<Scope>) {
        let has = |s: &Scope| s.boundary(None).is_some();
        let mut at = self.said.0.filter(has).or(or.filter(has));
        if at.is_none() {
            return self.log();
        }
        while let Some(b) = at.and_then(|s| s.boundary(None)) {
            if b.takes(&self, is_whole) || is_whole {
                return;
            }
            // There's no app without this one.
            if b.is_outermost {
                break;
            }
            at = Some(b.home)
        }
        self.throw()
    }
    /// The same if there's a `failed` further in than `scope`. Otherwise it's passed on.
    pub fn settle_in(self, scope: Scope) {
        match self.said.0.and_then(|s| s.boundary(Some(scope))) {
            Some(b) if b.takes(&self, false) => {}
            _ => self.throw(),
        }
    }
    fn log(&self) {
        if !self.is_known {
            log_once(&self.why)
        }
    }
}

/// Runs a callback that was written in `home`. One that's called by another is part of that. If that isn't in an app, as with what's kept
/// outside of its UI, it's for the app that it's called in.
pub(crate) fn call(home: Scope, f: impl FnOnce()) {
    if crate::reactive::is_called() {
        return f();
    }
    if let Err(e) = guard(|| crate::reactive::calling(f)) {
        let is_outside = home.is_live() && home.boundary(None).is_none();
        e.settle(true, if is_outside { Scope::current() } else { Some(home) })
    }
}
/// Runs an effect.
pub(crate) fn run(f: impl FnOnce()) {
    if let Err(e) = guard(f) {
        e.settle(false, None)
    }
}
/// Runs what cleans up after something that's going. There's nothing left that could show what went wrong.
pub(crate) fn clean_up(f: impl FnOnce()) {
    if let Err(e) = guard(f) {
        e.log()
    }
}

/// How often something may try again by itself before there are any news. More than one thing it goes by may change, one after the other.
const TRIES: u32 = 10;

/// Something came back, or is due, that `of` waited for. That's news for everything but what it's in: if that's what breaks each time, it
/// would go on asking for ever.
pub(crate) fn is_news_from(of: Scope) {
    let before = news();
    crate::reactive::is_news();
    for b in of.boundaries() {
        let (then, many) = b.tried.get();
        if then == before {
            b.tried.set((news(), many))
        }
    }
}

/// What's inside something with a `failed`.
pub(crate) struct Boundary {
    /// What it's in itself.
    home: Scope,
    pub why: Signal<Option<Str>>,
    /// Whether what was there is thrown away.
    pub is_gone: Signal<bool>,
    /// Whether it's the one around the whole app, which the app never asked for.
    is_outermost: bool,
    /// Looks out for what it failed by.
    watch: Cell<Option<Scope>>,
    /// How often it has tried again by itself, and what `news` there was then.
    tried: Cell<(u64, u32)>,
}
impl Boundary {
    pub fn new(home: Scope, is_outermost: bool) -> Self {
        Boundary {
            home,
            why: Signal::new(None),
            is_gone: Signal::new(false),
            is_outermost,
            watch: Cell::new(None),
            tried: Cell::default(),
        }
    }
    /// Shows why it failed. Not if it does so already: then that's what failed.
    pub fn takes(self: &Rc<Self>, e: &Fault, is_whole: bool) -> bool {
        if *self.is_gone.peek() || is_whole && self.why.peek().is_some() {
            return false;
        }
        if self.is_outermost {
            e.log()
        }
        // Before anything else happens, as that may already be what makes it right.
        if !is_whole {
            self.look_out(e.said.1.clone())
        }
        // At once, or something that runs in between could find it half done.
        ailing(self.home, || {
            batch(|| {
                self.why.sync(Some(e.why.clone()));
                self.is_gone.sync(!is_whole)
            })
        });
        true
    }
    /// What it failed by may well be right once that's something else, such as another page. So it tries again by itself then.
    ///
    /// But trying may be what changes it, like when something counts what's there. There'd be no end to that, so without any news it's soon
    /// left to whoever presses "Try again".
    fn look_out(self: &Rc<Self>, by: Vec<Id>) {
        let Some(scope) = self.home.is_live().then(|| self.home.run(Scope::new)) else {
            return;
        };
        let (me, first) = (Rc::downgrade(self), Cell::new(true));
        if let Some(was) = self.watch.replace(Some(scope)) {
            was.dispose()
        }
        scope.run(|| {
            effect_now(move || {
                watch(&by);
                if !first.replace(false)
                    && let Some(b) = me.upgrade()
                    && b.may_try()
                {
                    b.again()
                }
            })
        })
    }
    fn may_try(&self) -> bool {
        let (now, (then, many)) = (news(), self.tried.get());
        let many = if now == then { many } else { 0 };
        self.tried.set((now, many + 1));
        many < TRIES
    }
    pub fn again(&self) {
        batch(|| {
            self.is_gone.sync(false);
            self.why.sync(None)
        });
        // What asked may be that itself, and it's not done yet.
        if let Some(s) = self.watch.take() {
            crate::reactive::dispose_later(s.id())
        }
    }
}

/// What shows where nothing else was asked for.
pub(crate) const APP: Notice = Notice {
    what: "Something went wrong",
};
pub(crate) const PART: Notice = Notice {
    what: "This didn’t load",
};
