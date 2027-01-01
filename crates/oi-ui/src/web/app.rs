//! The app, in a worker of its own. It hears from the page what happens, and hands it pictures of itself. However long it takes for one, the
//! page goes on showing the last, and scrolling what's in it.
use super::{
    system::{self, fetch},
    wire::{Ask, Given, Note, Now, Patch, Picture, Start, Wire, bytes},
    *,
};
use crate::{
    element::{Cursor, El},
    font::{self, Want},
    gpu::{self, Gpu},
    image::{self, Data, Got, Pixels, Src},
    reactive::writes,
    roll::{News, Placed},
    semantics::{self, Node},
    stage::{Drawn, Event, Foreign, Next, Stage},
    text,
    window::Window,
};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    rc::Rc,
    string::ToString,
    sync::Arc,
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// How much earlier the other place may be that a throw's speed goes by. Less than what the app looks back.
const THROWN_MS: f64 = 40.0;

struct Host {
    stage: Stage,
    /// `None` while the browser has taken the graphics device away.
    screen: Option<Screen>,
    /// Where each pointer went, when, and how many things the page told that with. It waits for what else has come, as a busy app only needs the
    /// latest.
    went: Vec<(i32, Event, f64, u64)>,
    /// How many things the page has told, and the last of its scrolls among them.
    heard: u64,
    scrolled: u64,
    /// Whether the page waits to hear what has focus.
    owes: bool,
    /// Whether the page mirrors everything, or only text fields.
    whole: bool,
    nodes: Vec<Node>,
    now: Now,
    /// When the last frame was.
    framed: f64,
    /// The pointer, and whether that moved since the page heard what's there.
    pointer: (f32, f32),
    pointed: bool,
    /// The field with the focus and what the page has in it, as far as it has said. And what it was given since.
    theirs: Option<(u32, Str, (usize, usize))>,
    given: VecDeque<Given>,
    /// How many times it has been given something.
    gave: u64,
    /// When the page was last told, how much had been written by then, and what had focus.
    synced: (f64, u64, Option<u32>),
    /// When a wheel last turned, and whether that scrolled something since the page heard where its fields are: here, or there.
    wheeled: f64,
    turned: bool,
    rolled: bool,
    /// The page's own elements that show inside the interface, and where.
    foreign: Vec<Foreign>,
    times: Times,
    /// How many pictures the page has been sent and hasn't said it has. A busy page would otherwise have ever more of them waiting.
    untaken: u32,
}
/// What the longest frame took since that was last asked, and what was done for later ones in between. In milliseconds, for benchmarks.
#[derive(Default)]
struct Times {
    longest: f64,
    ahead: f64,
}

/// The graphics device, and what's drawn with it: what's behind the list that the page scrolls, that list, and what's in front of it. Mostly
/// there's only the first.
struct Screen {
    gpu: Gpu,
    pictures: [gpu::Canvas; 3],
    /** Gives the page what's drawn on it, and starts over. */
    board: dom::OffscreenCanvas,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /** Whether the device has been taken away, which can be before it's ever used. */
    lost: Arc<AtomicBool>,
    due: Arc<Due>,
}
/// What the graphics card has yet to draw. Nobody waits for a picture that isn't on a screen, so otherwise a slow one would fall ever further
/// behind.
#[derive(Default)]
struct Due {
    frames: AtomicU32,
    /** Whether there's to be another frame once it's done with one. */
    waits: AtomicBool,
}
/// One is being shown while the next is drawn.
const AT_ONCE: u32 = 2;
impl Screen {
    async fn open() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let board = dom::OffscreenCanvas::new(1, 1).map_err(|_| "no canvas".to_string())?;
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(board.clone()))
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
        config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        let gpu = Gpu::new(device, queue, config.format, None);
        if let Ok(b) = dot().await {
            gpu.copy(&b);
        }
        Ok(Screen {
            gpu,
            pictures: Default::default(),
            board,
            surface,
            config,
            lost,
            due: Arc::default(),
        })
    }
    /// Waits until the device has done all that was asked of it. That's first of all to compile every shader, which a frame shouldn't have to wait for.
    fn ready(&self) -> impl Future<Output = ()> + use<> {
        let done = Promise::new(&mut |done, _| {
            self.gpu.queue().on_submitted_work_done(move || {
                let _ = done.call0(&JsValue::NULL);
            })
        });
        async {
            let _ = JsFuture::from(done).await;
        }
    }
    /// Draws what changed, and gives that to the page. Nothing if it has to be tried again.
    fn draw(&mut self, d: &Drawn) -> Option<Vec<(Patch, Bitmap)>> {
        // The page puts what's behind right on the screen if nothing goes over it, and otherwise needs all of it once.
        let whole = self.pictures[1].target.is_some() != d.apart.is_some();
        let parts = [
            Some(d),
            d.apart.as_ref().map(|a| &*a.inside),
            d.apart.as_ref().and_then(|a| a.front.as_deref()),
        ];
        let mut new = Vec::new();
        for (of, part) in parts.into_iter().enumerate() {
            let Some(part) = part else {
                self.pictures[of] = Default::default();
                continue;
            };
            self.gpu.draw_on(&mut self.pictures[of], part);
            let Some(from) = self.pictures[of].target.clone() else {
                continue;
            };
            let size = [from.width(), from.height()];
            let all = (whole && of == 0).then_some([0, 0, size[0], size[1]]);
            if let Some(at) = all.or(self.gpu.touched) {
                new.push((Patch { of, size, at }, self.take(&from, at)?))
            }
        }
        let due = self.due.clone();
        due.frames.fetch_add(1, Relaxed);
        self.gpu.queue().on_submitted_work_done(move || {
            due.frames.fetch_sub(1, Relaxed);
            if due.waits.swap(false, Relaxed) {
                schedule()
            }
        });
        Some(new)
    }
    /// Cuts out part of a picture. None if that has to be tried again.
    fn take(&mut self, from: &wgpu::Texture, [x, y, w, h]: [u32; 4]) -> Option<Bitmap> {
        let device = self.gpu.device();
        if (self.config.width, self.config.height) != (w, h) {
            (self.config.width, self.config.height) = (w, h);
            self.board.set_width(w);
            self.board.set_height(h);
            self.surface.configure(device, &self.config);
        }
        use wgpu::CurrentSurfaceTexture::*;
        let (Success(to) | Suboptimal(to)) = self.surface.get_current_texture() else {
            self.surface.configure(device, &self.config);
            return None;
        };
        let mut e = device.create_command_encoder(&Default::default());
        let part = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..from.as_image_copy()
        };
        e.copy_texture_to_texture(part, to.texture.as_image_copy(), to.texture.size());
        self.gpu.queue().submit([e.finish()]);
        self.gpu.queue().present(to);
        self.board.transfer_to_image_bitmap().ok()
    }
}

/// The smallest picture there is.
async fn dot() -> Result<Pixels, JsValue> {
    let made = bitmap_of(&dom::ImageData::new_with_sw(1, 1)?)?;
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
    if host(|h| h.screen.is_none()) != Some(true) {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        let Ok(screen) = Screen::open().await else { return };
        screen.ready().await;
        host(|h| {
            if h.screen.is_none() {
                h.screen = Some(screen);
                h.stage.redraw()
            }
        });
        replace_lost();
        frame(now());
    });
}

local!(static HOST: RefCell<Option<Host>> = RefCell::new(None));
local!(static SCHEDULED: Cell<bool> = Cell::new(false));
local!(static SOON: Cell<bool> = Cell::new(false));
local!(static AHEAD: Cell<bool> = Cell::new(false));
// What's kept for later visits, which the page has and this only has a copy of.
local!(static KEPT: RefCell<BTreeMap<String, Str>> = RefCell::new(BTreeMap::new()));
// The pictures whose files the page has.
local!(static THEIRS: RefCell<BTreeSet<usize>> = RefCell::new(BTreeSet::new()));
local!(static BASE: RefCell<Str> = RefCell::new("".into()));

fn host<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(f)))
}
/// Something changed. Within an event or a frame that's seen to, so only what the app's own code does asks for one.
pub(super) fn changed() {
    if HOST.with(|h| h.try_borrow().is_ok_and(|h| h.is_some())) {
        schedule()
    }
}
fn tell(what: Ask) {
    tell_with(what, &[])
}
/// Along with what goes over as it is, and is gone here.
fn tell_with(what: Ask, along: &[&JsValue]) {
    let (message, moved) = message(&bytes(&what), along);
    tried(post(&message, &moved))
}

pub(super) fn load(key: &str) -> Option<Str> {
    KEPT.with(|k| k.borrow().get(key).cloned())
}
pub(super) fn keep(key: &str, value: Option<&str>) {
    let value = value.map(Str::from);
    KEPT.with(|k| match value.clone() {
        Some(v) => k.borrow_mut().insert(key.into(), v),
        None => k.borrow_mut().remove(key),
    });
    tell(Ask::Keep(key.into(), value))
}

/// Says so if something goes wrong that nothing catches.
pub(super) fn watch() {
    let stopped = Closure::<dyn Fn(JsValue)>::new(|e: JsValue| {
        let of = |e: &JsValue, name: &str| js_sys::Reflect::get(e, &name.into()).ok().filter(|v| !v.is_undefined());
        // Whatever the browser calls it says less than what we stopped for.
        let why = WHY.with(|w| w.borrow_mut().take()).map(|w| w.0.to_string());
        let theirs = || {
            let why = of(&e, "reason").unwrap_or(e.clone());
            of(&why, "message")
                .unwrap_or(why)
                .as_string()
                .unwrap_or_else(|| "the browser stopped it".into())
        };
        tell(Ask::Stopped(why.unwrap_or_else(theirs).into()))
    });
    for name in ["error", "unhandledrejection"] {
        listen_to(name, stopped.as_ref().unchecked_ref())
    }
    stopped.forget()
}
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = postMessage, catch)]
    fn post(message: &Array, moved: &Array) -> Result<(), JsValue>;
}

pub(super) fn open(start: Start, fonts: &[Font], app: Box<dyn Fn(Signal<Window>)>) {
    SHIFT.with(|s| s.set(PERFORMANCE.with(|p| p.time_origin()) - start.began));
    KEPT.with(|k| {
        k.borrow_mut()
            .extend(start.kept.iter().map(|(k, v)| (k.to_string(), v.clone())))
    });
    BASE.with(|b| *b.borrow_mut() = start.base.clone());
    font::install(fonts);
    text::use_system(text::System {
        advance: system::advance,
        draw: system::draw,
    });
    // Whatever is needed from the start travels alongside the graphics device.
    fetch_wanted();
    for ix in 0..fonts.len() {
        share_font(ix)
    }
    wasm_bindgen_futures::spawn_local(async {
        if let Err(why) = begin(start, app).await {
            tell(Ask::Failed(why.into()))
        }
    });
}

async fn begin(start: Start, app: Box<dyn Fn(Signal<Window>)>) -> Result<(), String> {
    let screen = Screen::open().await?;
    // Only waited for once everything else is there, which takes a while too.
    let ready = screen.ready();
    let mut stage = Stage::new(start.window, app);
    stage.set_real_pixels(start.real_pixels);
    stage.native_fields = start.touches;
    stage.lets_out = !start.whole;
    stage.takes_apart();
    stage.read_out(start.whole);
    ready.await;
    let route = stage.window.peek().route.clone();
    HOST.with(|h| {
        *h.borrow_mut() = Some(Host {
            stage,
            screen: Some(screen),
            heard: 0,
            scrolled: 0,
            owes: true,
            whole: start.whole,
            nodes: Vec::new(),
            now: Now {
                heard: 0,
                scrolls: false,
                rolls: false,
                draws: true,
                focus: None,
                field: None,
                cursor: Cursor::Default,
                menu: false,
                under: None,
                near: false,
                saves: false,
                listens: false,
                indents: false,
                leaves: [false; 2],
                route,
            },
            framed: 0.0,
            went: Vec::new(),
            pointer: (-1.0, -1.0),
            pointed: false,
            theirs: None,
            given: VecDeque::new(),
            gave: 0,
            synced: (0.0, u64::MAX, None),
            wheeled: 0.0,
            turned: false,
            rolled: false,
            foreign: Vec::new(),
            times: Times::default(),
            untaken: 0,
        })
    });
    let hear = Closure::<dyn Fn(dom::MessageEvent)>::new(|e: dom::MessageEvent| {
        if let Some((said, along)) = said(&e.data()) {
            hear(&said, &along)
        }
    });
    listen_to("message", hear.as_ref().unchecked_ref());
    // It's there for as long as the app is.
    hear.forget();
    tell(Ask::Ready);
    replace_lost();
    frame(now());
    Ok(())
}

/// Gives the page a font of ours, so carets and handles in its fields fall where the drawn letters are.
fn share_font(ix: usize) {
    if let Some((data, covers, name)) = font::ready(ix) {
        let name = if name.is_empty() {
            "oi".into()
        } else {
            format!("oi-{name}")
        };
        tell(Ask::Font(name.into(), covers.into(), data.into()))
    }
}

/// Where something is that's said from the page.
fn at(from: &str) -> String {
    BASE.with(|b| dom::Url::new_with_base(from, &b.borrow()).map_or_else(|_| from.into(), |u| u.href()))
}
/// Gets whatever text and pictures have asked for since last time.
fn fetch_wanted() {
    for w in crate::task::wanted() {
        wasm_bindgen_futures::spawn_local(async move {
            let data = fetch(&at(&w.from)).await;
            w.answer(data)
        });
    }
    // Only the page can decode every kind there is.
    for w in image::wanted() {
        let (from, data) = match &w.src {
            Src::At(from) => (Some(from.clone()), Vec::new()),
            // It keeps those, so the whole file goes over once.
            Src::Bytes(_) if THEIRS.with(|t| t.borrow().contains(&w.ix)) => (None, Vec::new()),
            Src::Bytes(b) => (None, b.to_vec()),
        };
        tell(Ask::Decode(w.ix, from, data, w.room))
    }
    for (what, from) in font::wanted() {
        wasm_bindgen_futures::spawn_local(async move {
            let mut got = fetch(&at(&from)).await;
            if let (Want::Shaper, Some(data)) = (what, &got) {
                got = system::shape_with(data).await.then(Vec::new)
            }
            font::deliver(what, got);
            if let Want::Font(ix) = what {
                share_font(ix)
            }
            frame(now());
        });
    }
}

/// Something the page has told.
fn hear(mut said: &[u8], along: &Array) {
    let Some(note) = Note::get(&mut said) else { return };
    if let Note::Event(e @ Event::Move { id, .. }, at) = note {
        // What has come by now is heard before this.
        if host(|h| h.goes(id, e, at)) == Some(true) {
            set_timeout(Closure::once_into_js(hear_went).unchecked_ref(), 0)
        }
        return;
    }
    hear_went();
    host(|h| h.heard += 1);
    let does = matches!(
        note,
        Note::Event(..)
            | Note::Entered { .. }
            | Note::Edit { .. }
            | Note::Offer { .. }
            | Note::Typed { .. }
            | Note::Paste(_)
    );
    hear_of(note, along);
    if does {
        soon()
    }
}
fn hear_went() {
    for (_, e, at, n) in host(|h| core::mem::take(&mut h.went)).unwrap_or_default() {
        host(|h| h.heard += n);
        send_from(e, at);
        soon()
    }
}
/// The text field that has focus.
fn field() -> Option<Rc<El>> {
    host(|h| h.stage.focused().filter(|f| f.edit.is_some()).cloned()).flatten()
}
fn hear_of(note: Note, along: &Array) {
    match note {
        Note::Event(e, at) => send_from(e, at),
        Note::Release => {
            host(|h| h.stage.release(now()));
            send_on(true)
        }
        Note::Offer { key, shift, word } => {
            let e = Event::Offer {
                key: key.clone(),
                shift,
                word,
            };
            send(e);
            // The page left it to us, so what a field does with it is too.
            if host(|h| h.stage.took()) == Some(false) {
                send(Event::Key { key, shift, word })
            }
        }
        Note::Has(nth) => {
            host(|h| h.has(nth));
        }
        Note::Kept(key, value) => KEPT.with(|k| match (key, value) {
            (Some(key), Some(v)) => drop(k.borrow_mut().insert(key.to_string(), v)),
            (Some(key), None) => drop(k.borrow_mut().remove(&*key)),
            (None, _) => k.borrow_mut().clear(),
        }),
        Note::Entered { of, value, at } => {
            host(|h| {
                if h.stage.focused().is_some_and(|f| f.id == of) {
                    h.theirs = Some((of, value.clone(), at))
                }
            });
            let added = "".into();
            hear_of(Note::Edit { of, value, at, added }, along)
        }
        Note::Edit { of, value, at, added } => {
            if let Some((value, [anchor, focus])) = host(|h| h.typed(of, value, at)).flatten() {
                send(Event::Edit { value, anchor, focus })
            }
            // The focus has moved on, which the page is yet to hear. So that's where it was meant to go.
            else if !added.is_empty() && field().is_some() {
                send(Event::Text(added))
            } else {
                send_on(true)
            }
        }
        Note::Typed { key, shift, word } => match (&*key, field()) {
            ("c" | "x", Some(_)) if word => {
                if let Some(t) = host(|h| h.stage.selected()).flatten() {
                    tell(Ask::Copy(t));
                    if &*key == "x" {
                        return send(Event::Text("".into()));
                    }
                }
                send_on(true)
            }
            (k, Some(_)) if !word && k.chars().count() == 1 => send(Event::Text(key)),
            _ => {
                let tab = &*key == "Tab";
                send(Event::Key { key, shift, word });
                if tab && host(|h| h.stage.lets_out && h.stage.focused().is_none()) == Some(true) {
                    tell(Ask::Left(shift))
                }
            }
        },
        Note::Paste(text) => match field() {
            Some(f) => send(Event::Text(f.pasted(&text))),
            None => send_on(true),
        },
        Note::Took => {
            let next = host(|h| {
                h.untaken = h.untaken.saturating_sub(1);
                h.screen.as_ref().is_some_and(|s| s.due.waits.swap(false, Relaxed))
            });
            if next == Some(true) {
                schedule()
            }
        }
        Note::Rolled(news) => {
            let event = host(|h| {
                if let News::Scrolled { nth, .. } = news {
                    h.scrolled = nth
                }
                news.event(h.stage.apart())
            });
            match event.flatten() {
                Some(e) => send(e),
                // It still has to hear that this was dealt with.
                None => schedule(),
            }
        }
        Note::Around(new, real_pixels, elsewhere) => {
            host(|h| {
                let old = (*h.stage.window.peek()).clone();
                let route = if elsewhere {
                    new.route.clone()
                } else {
                    old.route.clone()
                };
                if elsewhere {
                    h.now.route = route.clone()
                }
                let new = Window {
                    route,
                    touch: old.touch,
                    ahead: old.ahead,
                    async_scroll: old.async_scroll,
                    show_changes: old.show_changes,
                    ..new
                };
                if new != old {
                    h.stage.window.set(new)
                }
                h.stage.set_real_pixels(real_pixels);
                h.owes = true
            });
            // Draw now, so there's no old frame to be seen for longer than need be.
            frame(now())
        }
        Note::StepOut => {
            host(|h| h.stage.step_out());
            send_on(true);
            schedule()
        }
        Note::Read(on) => {
            host(|h| {
                (h.whole, h.stage.lets_out, h.synced.1, h.owes) = (on, !on, u64::MAX, true);
                h.nodes.clear();
                h.stage.read_out(on);
                h.sync(now())
            });
            schedule()
        }
        Note::Picture(ix, got) => {
            let got = got.and_then(|(natural, vector)| {
                let b: Bitmap = along.get(0).dyn_into().ok()?;
                Some(Got {
                    natural,
                    vector,
                    pixels: Pixels {
                        w: b.width(),
                        h: b.height(),
                        data: Data::Bitmap(b),
                    },
                })
            });
            if got.is_some() {
                THEIRS.with(|t| t.borrow_mut().insert(ix));
            }
            image::deliver(ix, got);
            frame(now())
        }
        Note::Asked(nth, what) => tell(Ask::Answer(nth, answer(&what).into())),
        Note::Seen(true) => reopen(),
        Note::Afresh => {
            host(|h| h.stage.redraw());
            schedule()
        }
        Note::Seen(false) => {
            host(|h| {
                if let Some(s) = h.screen.take() {
                    s.gpu.device().destroy()
                }
            });
        }
    }
}

fn send(e: Event) {
    send_from(e, now())
}
/// Something that happened `at` some time before now.
fn send_from(e: Event, at: f64) {
    // Those that can move the focus, or what's in a field.
    let counts = !matches!(
        e,
        Event::Move { .. } | Event::Wheel { .. } | Event::Scrolled { .. } | Event::Leave
    );
    host(|h| {
        let (wheel, moves) = (
            matches!(e, Event::Wheel { .. } | Event::Scrolled { .. }),
            matches!(e, Event::Move { .. }),
        );
        if let Event::Down { x, y, .. } | Event::Move { x, y, .. } = e {
            (h.pointer, h.pointed) = ((x, y), true)
        }
        if let Event::Down { x, y, .. } = e {
            let fields = h.nodes.iter().filter(|n| n.field.is_some() && !n.disabled);
            h.now.near = h.stage.is_by_field(x, y, &fields.map(|n| n.rect).collect::<Vec<_>>())
        }
        h.turned |= matches!(e, Event::Wheel { .. });
        h.rolled |= matches!(e, Event::Scrolled { .. });
        h.stage.event_from(e, at, now());
        // A finger does too, and may well take longer than a frame for each.
        if wheel || moves && h.stage.is_scrolling() {
            h.wheeled = now()
        }
    });
    if let Some(t) = crate::copied() {
        tell(Ask::Copy(t))
    }
    send_on(counts)
}
/// Tells the page what came of something it told.
fn send_on(counts: bool) {
    host(|h| {
        h.owes |= counts;
        // Straight away, not next frame: the next keystroke edits whatever the field holds by then.
        if h.stage.focused().map(|f| f.id) != h.synced.2 || !h.stage.is_dirty() && !h.stage.is_scrolling() {
            h.sync(now())
        } else {
            h.tell_now()
        }
        if h.stage.is_dirty() {
            schedule()
        }
    });
    fetch_wanted();
}

/// A frame in a while.
fn after(ms: i32) {
    set_timeout(Closure::once_into_js(schedule).unchecked_ref(), ms)
}

/// What someone does after a rest shows a frame earlier if this doesn't wait for the browser to ask for one. First comes whatever else the page
/// has to say of it.
fn soon() {
    let rested = host(|h| now() - h.framed > 15.0) == Some(true);
    if rested && SCHEDULED.with(Cell::get) && !SOON.with(|s| s.replace(true)) {
        let task = Closure::once_into_js(|| {
            SOON.with(|s| s.set(false));
            frame(now())
        });
        set_timeout(task.unchecked_ref(), 0)
    }
}
pub(super) fn schedule() {
    if SCHEDULED.with(|s| s.replace(true)) {
        return;
    }
    request_frame(
        Closure::once_into_js(|_: f64| {
            SCHEDULED.with(|s| s.set(false));
            frame(now())
        })
        .unchecked_ref(),
    )
}

fn frame(t: f64) {
    host(|h| {
        if h.is_behind() {
            return;
        }
        let from = now();
        h.framed = from;
        h.draw(t);
        h.times.longest = h.times.longest.max(now() - from);
        let moving = h.stage.is_dirty();
        // Describing every step of a movement would cost more than drawing it.
        // A wheel moves in steps, each of which looks like the last.
        let wheeling = t - h.wheeled < RESTS;
        // A finger that rests a moment isn't done either.
        let held = h.stage.is_scrolling();
        // Even now and then it costs a frame at 120 a second, which shows when the whole screen is scrolling, so that waits for the end.
        if !held && !wheeling && (!moving || t - h.synced.0 > 150.0) {
            h.sync(t)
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
    // Timers only count whole ones, and one that's early would find nothing to do.
    after(libm::ceil(ms.max(0.0)) as i32)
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
    set_timeout(task.unchecked_ref(), 0)
}

/// How long after it last moved something is done scrolling.
const RESTS: f64 = 120.0;

impl Host {
    /// Whether the graphics card or the page is still busy with earlier frames. Then there's another frame by itself once it's not.
    fn is_behind(&self) -> bool {
        let Some(s) = &self.screen else { return true };
        let behind = s.due.frames.load(Relaxed).max(self.untaken) >= AT_ONCE;
        s.due.waits.store(behind, Relaxed);
        behind
    }
    fn draw(&mut self, t: f64) {
        let Some(screen) = &mut self.screen else { return };
        let Some(d) = self.stage.draw(t) else { return };
        let Some(new) = screen.draw(&d) else {
            self.stage.redraw();
            return schedule();
        };
        let foreign = self.stage.foreign();
        let (new, along): (Vec<_>, Vec<_>) = new.into_iter().unzip();
        let picture = Picture {
            heard: self.heard,
            new,
            real_pixels: d.real_pixels_because("the page's canvas is made of them"),
            apart: d.apart.as_ref().map(|a| Placed::new(a, self.scrolled)),
            foreign: (foreign != self.foreign).then(|| foreign.clone()),
        };
        self.foreign = foreign;
        self.untaken += 1;
        let along: Vec<&JsValue> = along.iter().map(AsRef::as_ref).collect();
        tell_with(Ask::Drawn(picture), &along)
    }

    /// Brings the page in line with the interface: meaning, focus, selection, cursor and address.
    fn sync(&mut self, t: f64) {
        (self.turned, self.rolled) = (false, false);
        let written = writes();
        if written == self.synced.1 {
            return self.tell_now();
        }
        // What's in something that's being measured again stays as it was, so once that's done there's more to say.
        let keeps = self.stage.keeps();
        // Tab goes past fields on their own, as we take it where the interface says. The buttons over a phone's keyboard go by the page.
        let mut nodes = if self.whole {
            semantics::nearby(&self.stage)
        } else {
            semantics::fields(&self.stage)
        };
        if !self.whole && !self.stage.native_fields {
            nodes.iter_mut().for_each(|n| n.stop = false)
        }
        if nodes != self.nodes {
            self.nodes.clone_from(&nodes);
            tell(Ask::Nodes(nodes, keeps))
        }
        (self.now.saves, self.now.leaves) = (self.stage.saver().is_some(), self.stage.leaves());
        self.synced = (
            t,
            if keeps { u64::MAX } else { written },
            self.stage.focused().map(|f| f.id),
        );
        self.pointed = true;
        self.owes = true;
        self.tell_now()
    }

    /// Tells the page what it goes by meanwhile, if any of that changed or it waits to hear.
    fn tell_now(&mut self) {
        let was = self.now.clone();
        let (x, y) = self.pointer;
        if core::mem::take(&mut self.pointed) {
            self.now.menu = self.stage.has_menu(x, y);
            // A finger that stops something isn't on a field.
            self.now.under = self.stage.field_at(x, y).filter(|_| !self.stage.is_scrolling())
        }
        let s = &self.stage;
        (self.now.scrolls, self.now.rolls) = (s.is_scrolling() || self.turned, self.rolled);
        self.now.draws = s.is_dirty();
        self.now.cursor = s.cursor();
        self.now.listens = s.wants_keys();
        self.now.route = s.window.peek().route.clone();
        self.now.focus = s.focused().map(|f| f.id);
        self.now.indents = s.focused().is_some_and(|f| f.style.indent().is_some());
        let field = s.focused().and_then(|f| {
            let value = f.style.value().map(|v| (*v.peek()).clone()).unwrap_or_default();
            Some((f.id, value, *f.edit.as_ref()?.at.peek()))
        });
        self.now.field = self.give(field);
        self.now.heard = self.heard;
        let new = Now {
            heard: was.heard,
            ..self.now.clone()
        };
        if core::mem::take(&mut self.owes) || new != was {
            tell(Ask::Now(self.now.clone()))
        }
    }

    /// What the page still has to put in the field that has focus, which is to be this.
    fn give(&mut self, field: Option<(u32, Str, (usize, usize))>) -> Option<Given> {
        if self.theirs.as_ref().map(|t| t.0) != field.as_ref().map(|f| f.0) {
            self.theirs = None;
            self.given.clear()
        }
        let (id, value, at) = field?;
        let last = self.given.back().map(|g| (&g.value, g.at));
        if last.or(self.theirs.as_ref().map(|t| (&t.1, t.2))) != Some((&value, at)) {
            self.gave += 1;
            // Until the page says more, it has there what it was told of all fields.
            let told = || self.nodes.iter().find(|n| n.id == id).and_then(|n| n.value.clone());
            self.theirs
                .get_or_insert_with(|| (id, told().unwrap_or_default(), (0, 0)));
            let nth = self.gave;
            self.given.push_back(Given { nth, value, at })
        }
        self.given.back().cloned()
    }
    /// Two places are enough to tell how fast a pointer was thrown, as long as one is from a little earlier. Whether that's the first there is.
    fn goes(&mut self, id: i32, e: Event, at: f64) -> bool {
        let mut same = (0..self.went.len()).rev().filter(|i| self.went[*i].0 == id);
        let n = match (same.next(), same.next()) {
            (Some(last), Some(before)) => {
                let is_near = at - self.went[before].2 <= THROWN_MS;
                self.went.remove(if is_near { last } else { before }).3
            }
            _ => 0,
        };
        self.went.push((id, e, at, n + 1));
        self.went.len() == 1
    }
    /// The page has put in everything it was given up to there.
    fn has(&mut self, nth: u64) {
        while let Some(g) = self.given.pop_front_if(|g| g.nth <= nth) {
            if let Some((_, value, at)) = &mut self.theirs {
                (*value, *at) = (g.value, g.at)
            }
        }
    }
    /// What a field is to say, now that someone typed in it or moved the caret. More may have been done to it than the page knew.
    fn typed(&mut self, of: u32, value: Str, at: (usize, usize)) -> Option<(Str, [usize; 2])> {
        let f = self.stage.focused().filter(|f| f.id == of)?;
        let ours = f.style.value().map(|v| (*v.peek()).clone()).unwrap_or_default();
        let have = *f.edit.as_ref()?.at.peek();
        let theirs = self.theirs.as_ref().filter(|t| t.0 == of);
        let (base, had) = theirs.map_or((&ours, have), |t| (&t.1, t.2));
        let (new, places) = crate::input::rebase((base, had), (&ours, have), &value, [at.0, at.1]);
        self.theirs = Some((of, value, at));
        self.owes = true;
        Some((new.into(), places))
    }
}

/// What `oi` has to say.
fn answer(command: &str) -> String {
    host(|h| {
        h.stage.catch_up_apart(now());
        let (verb, rest) = command.split_once(' ').unwrap_or((command, ""));
        match verb {
            "tree" => crate::debug::tree(&h.stage),
            "see" => crate::debug::semantics(&h.stage),
            // A press goes by what has been drawn, so whatever sends one by itself waits for this.
            "still" => if h.stage.is_dirty() { "no" } else { "yes" }.into(),
            "why" => {
                let (id, prop) = rest.trim_start_matches('#').split_once('.').unwrap_or((rest, "w"));
                crate::debug::why(&h.stage, id.parse().unwrap_or(0), prop)
            }
            // The page has seen to that, and this comes after.
            "mirror" => rest.into(),
            "changes" => {
                h.stage.window.update(|w| w.show_changes = rest != "off");
                schedule();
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
            _ => "tree · see · still · why #ID.PROP · changes off|on · stats · times · fonts · mirror off|on · lose"
                .into(),
        }
    })
    .unwrap_or_default()
}
