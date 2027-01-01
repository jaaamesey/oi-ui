//! The page's half of the browser host. It has the one canvas there is, and puts on it whatever the app last drew, scrolled to wherever it is by
//! now. Over it lie invisible text inputs, which are the real ones, so keyboards, input methods, dictation, autocorrect and the clipboard all
//! work natively. Screen readers also find a button there. Pressing it mirrors the rest of what the interface means to the DOM.
use super::{
    system::fetch,
    wire::{Ask, Note, Now, Patch, Picture, Start, Wire, bytes},
    *,
};
use crate::{
    element::{Cursor, Role},
    image,
    paint::Rect,
    roll::{News, Roll},
    semantics::Node,
    stage::{Event, Foreign, STRAY, TWICE},
};
use alloc::collections::{BTreeMap, BTreeSet};

struct Page {
    worker: dom::Worker,
    /// Who waits for the app to start.
    started: Option<[Function; 2]>,
    /// Whether the app has begun, and hears what it's told.
    hears: bool,
    /// Whether something went wrong before that, so it may never.
    stopped: bool,
    /// What to tell it once it does.
    early: Vec<Note>,
    /// How many things it has been told, and the last of those that can change what has focus, what's in a field, or the address.
    told: u64,
    /// The last of those that scrolled.
    rolled: u64,
    counts: u64,
    /// The last of those that decide where what's typed next goes.
    decides: u64,
    /// An undo or redo that came before the field had all that was typed, and whatever was typed after that.
    later: Vec<Note>,
    /// The last of those that there's nothing more to show of.
    shown: u64,
    now: Option<Now>,
    asked: BTreeMap<u32, Function>,
    questions: u32,

    screen: Board,
    /// What's behind the list that's scrolled here, that list, and what's in front of it. Those that there's nothing for have no size. Without a
    /// list it all goes right on the screen.
    pictures: [Board; 3],
    /// How many real pixels go in a unit there.
    scale: f32,
    roll: Roll,
    /// Where there's something new to show, in real pixels, and whether a frame has been asked for.
    due: Option<Rect>,
    waits: bool,

    window: Window,
    real_pixels: f32,
    /// Lies over the canvas and takes the input.
    pad: dom::HtmlElement,
    /// A field that nobody sees. An iPhone only opens its keyboard for a field that gets the focus during a tap, or from another field. What a
    /// tap is for is only known once the app says so, so until then this has it. Only for a double tap, or one that's near a field, as it may
    /// show the bar that goes over the keyboard.
    between: dom::HtmlElement,
    /// When a finger last tapped, and where.
    tapped: (f64, (f32, f32)),
    /// Whether the page mirrors everything, or only text fields. That's until someone presses `offer`, which is there for screen readers.
    whole: bool,
    offer: dom::HtmlElement,
    /// Focus gets here when it comes back from what's after the app.
    end: dom::HtmlElement,
    /// Whether Tab has been to `offer`, which nobody can see, so it goes there once.
    offered: bool,
    /// Whether it has left the app and only has to get to what comes after that, as the browser wasn't asked at the time.
    leaving: bool,
    mirror: dom::HtmlElement,
    /// Holds what's in the mirror, and moves it all at once when it scrolls. Where that is, and what's in it is placed from there.
    moved: dom::HtmlElement,
    shift: (f32, f32),
    nodes: BTreeMap<u32, (dom::HtmlElement, Option<Node>)>,
    /// The page's own elements that show inside the interface, and where.
    foreign: Vec<Foreign>,

    /// What's down.
    down: BTreeSet<i32>,
    press: Press,
    /// Whether the page's own elements are kept from taking the pointer.
    holds: bool,
    /// The field with the focus, and its text and selection as the app knows them, or is about to.
    agreed: Option<(u32, Str, (usize, usize))>,
    /// How much of what the app gave that field is in it.
    has: u64,
    /// That field as it was last looked at, by its number.
    read: Option<(u32, Raw)>,
}
/// The last time something was pressed: where, whether by a finger, whether that went somewhere since, and which of the things told it was.
#[derive(Default)]
struct Press {
    from: (f32, f32),
    touch: bool,
    strayed: bool,
    nth: u64,
}

local!(static PAGE: RefCell<Option<Page>> = RefCell::new(None));
// Set while this side moves DOM focus, so the resulting events aren't taken for the user's.
local!(static SYNCING: Cell<bool> = Cell::new(false));
// The field that an input method is halfway through something in. One that's gone doesn't say so when that ends.
local!(static COMPOSES: Cell<Option<u32>> = Cell::new(None));
local!(static MENU_KEY: Cell<bool> = Cell::new(false));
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
#[wasm_bindgen]
extern "C" {
    type Field;
    /// The browser's own text, rather than a copy.
    #[wasm_bindgen(method, getter, js_name = value)]
    fn text(this: &Field) -> JsValue;
    type Meta;
    #[wasm_bindgen(method, getter)]
    fn url(this: &Meta) -> String;
    /// Of the script that wasm-bindgen writes.
    #[wasm_bindgen(thread_local_v2, js_namespace = import, js_name = meta)]
    static META: Meta;
    #[wasm_bindgen(js_name = reportError)]
    fn report(e: &js_sys::Error);
    #[wasm_bindgen(js_namespace = document, js_name = execCommand)]
    fn exec_command(name: &str, ui: bool, text: &str) -> bool;
    #[wasm_bindgen(js_namespace = ["navigator", "clipboard"], js_name = writeText, catch)]
    fn write_text(text: &str) -> Result<Promise, JsValue>;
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
fn attribute(e: &dom::Element, name: &str, value: &str) {
    tried(e.set_attribute(name, value))
}
fn property(e: &dom::HtmlElement, name: &str, value: &str) {
    tried(e.style().set_property(name, value))
}
fn page<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(f)))
}
fn tell(note: Note) {
    page(|p| p.tell(note));
}
fn store() -> Option<dom::Storage> {
    window().local_storage().ok().flatten()
}
fn kept(key: &str) -> Option<String> {
    store()?.get_item(key).ok()?
}

/// Has a worker load this same module and call what it exports under that name.
fn hire(name: &str, with: &Array, start: &Start) -> Result<dom::Worker, JsValue> {
    // It hears of what goes wrong through `watch`, once there is that.
    let script = format!(
        "const app = import({:?});
        onmessage = async ({{ data: [module, start, name, given] }}) => {{
            onmessage = null;
            try {{
                var {{ default: init, ...js }} = await app;
                var wasm = await init({{ module_or_path: module }});
            }} catch (e) {{ return setTimeout(() => {{ throw e }}) }}
            js.oi_start(start);
            (js[name] ?? wasm[name])(...given);
        }};",
        META.with(Meta::url)
    );
    // A page may do without `data:`, and in a sandboxed frame only that gets the graphics card: a blob there doesn't count as secure.
    let url = if window().origin() == "null" {
        format!("data:text/javascript,{}", js_sys::encode_uri_component(&script))
    } else {
        let kind = dom::BlobPropertyBag::new();
        kind.set_type("text/javascript");
        dom::Url::create_object_url_with_blob(&dom::Blob::new_with_str_sequence_and_options(
            &Array::of1(&script.into()),
            &kind,
        )?)?
    };
    // The address stays for as long as the page does, as some browsers only look there later.
    let worker = dom::Worker::new(&url)?;
    let start = Uint8Array::from(&*bytes(start));
    worker.post_message(&Array::of4(&wasm_bindgen::module(), &start, &name.into(), with))?;
    Ok(worker)
}

/// Starts the app in a worker, and settles once that has begun, or can't.
pub(super) fn open(name: &str, with: &Array) -> Promise {
    let mut ends = None;
    let done = Promise::new(&mut |ok, no| ends = Some([ok, no]));
    let coarse = media("(pointer: coarse)").is_some_and(|m| m.matches());
    // From here on it goes by what was last pointed with.
    let window = measure(Window {
        touch: coarse,
        ..Window::default()
    });
    let all = store().map_or(Vec::new(), |s| {
        let keys = (0..s.length().unwrap_or(0)).filter_map(|i| s.key(i).ok().flatten());
        keys.filter_map(|k| Some((Str::from(&*k), Str::from(s.get_item(&k).ok()??))))
            .collect()
    });
    let start = Start {
        window: window.clone(),
        real_pixels: real_pixels(),
        touches: coarse,
        // Whoever needed it once needs it every time.
        whole: kept(TOLD).is_some(),
        kept: all,
        base: document().base_uri().ok().flatten().unwrap_or_default().into(),
        began: PERFORMANCE.with(|p| p.time_origin()),
    };
    let made = hire(name, with, &start).and_then(|worker| Page::new(worker, &start, ends.clone()));
    match made {
        Ok(p) => {
            PAGE.with(|h| *h.borrow_mut() = Some(p));
            listen()
        }
        Err(why) => {
            sorry(&format!("This app couldn't start ({why:?})."));
            if let Some([_, no]) = ends {
                tried(no.call1(&JsValue::NULL, &why))
            }
        }
    }
    done
}
/// There won't be an app, so nobody is to wait for one, and nothing of it is to be in the way.
fn fail(why: &str) {
    sorry(why);
    let Some(p) = PAGE.with(|h| h.borrow_mut().take()) else {
        return;
    };
    p.worker.terminate();
    for e in [&p.screen.0, &p.pad, &p.between, &p.offer, &p.end, &p.mirror] {
        e.remove()
    }
    for f in p.asked.values() {
        tried(f.call1(&JsValue::NULL, &"".into()))
    }
    if let Some([_, no]) = p.started {
        tried(no.call1(&JsValue::NULL, &js_sys::Error::new(why)))
    }
}
fn sorry(why: &str) {
    let p = make("p");
    attribute(
        &p,
        "style",
        "font:16px system-ui;max-width:32em;margin:20vh auto;padding:0 24px",
    );
    p.set_text_content(Some(why));
    tried(body().append_child(&p))
}

/// Something to draw on, which has no size yet: it would be black until there's a picture.
type Board = (dom::HtmlCanvasElement, dom::CanvasRenderingContext2d);
fn board(style: &str, see_through: bool) -> Result<Board, JsValue> {
    let canvas: dom::HtmlCanvasElement = make("canvas").unchecked_into();
    attribute(&canvas, "style", style);
    canvas.set_width(0);
    canvas.set_height(0);
    let look = js_sys::Object::new();
    js_sys::Reflect::set(&look, &"alpha".into(), &see_through.into())?;
    let on = canvas.get_context_with_context_options("2d", &look)?;
    Ok((canvas, on.ok_or("no canvas")?.unchecked_into()))
}

impl Page {
    fn new(worker: dom::Worker, start: &Start, started: Option<[Function; 2]>) -> Result<Self, JsValue> {
        let make = |tag: &str, style: &str| {
            let e = make(tag);
            attribute(&e, "style", style);
            e
        };
        let body = body();
        let screen = board("position:fixed;left:0;top:0;pointer-events:none", false)?;
        attribute(&screen.0, "aria-hidden", "true");
        tried(body.append_child(&screen.0));
        let style = self::make("style");
        // What's selected is drawn on the canvas.
        let rules = ".oi-held [data-oi-foreign]{pointer-events:none!important}[data-oi]::selection{background:transparent}[data-oi]{position:absolute;margin:0;padding:0;border:0;background:none;color:transparent;caret-color:transparent;outline:none;font:16px sans-serif;box-sizing:border-box;overflow:hidden;white-space:nowrap;resize:none;tab-size:1;transform-origin:0 0;pointer-events:none}";
        style.set_text_content(Some(rules));
        tried(body.append_child(&style));
        let pad = make(
            "div",
            "position:fixed;inset:0;touch-action:pinch-zoom;outline:none;-webkit-user-select:none;user-select:none",
        );
        for (k, v) in [("id", "oi-pad"), ("aria-hidden", "true"), ("tabindex", "-1")] {
            attribute(&pad, k, v)
        }
        tried(body.append_child(&pad));
        let between = make(
            "input",
            "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;border:0;padding:0;font-size:16px;pointer-events:none",
        );
        for (k, v) in [
            ("id", "oi-between"),
            ("aria-hidden", "true"),
            ("tabindex", "-1"),
            ("inputmode", "none"),
            ("autocomplete", "off"),
        ] {
            attribute(&between, k, v)
        }
        tried(body.append_child(&between));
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
        Ok(Page {
            worker,
            started,
            hears: false,
            stopped: false,
            early: Vec::new(),
            told: 0,
            rolled: 0,
            counts: 0,
            decides: 0,
            later: Vec::new(),
            shown: 0,
            now: None,
            asked: BTreeMap::new(),
            questions: 0,
            screen,
            pictures: [board("", true)?, board("", true)?, board("", true)?],
            scale: 1.0,
            roll: Roll::default(),
            due: None,
            waits: false,
            window: start.window.clone(),
            real_pixels: start.real_pixels,
            pad,
            between,
            tapped: (f64::NEG_INFINITY, (0.0, 0.0)),
            whole: start.whole,
            offer,
            end,
            offered: false,
            leaving: false,
            mirror,
            moved,
            shift: (0.0, 0.0),
            nodes: BTreeMap::new(),
            foreign: Vec::new(),
            down: BTreeSet::new(),
            holds: false,
            press: Press::default(),
            agreed: None,
            has: 0,
            read: None,
        })
    }

    fn tell(&mut self, note: Note) {
        // It isn't there yet, and starts from what was so when it was made. Whoever asks something waits for the answer, and what's kept may
        // have changed since.
        if !self.hears {
            if matches!(note, Note::Asked(..) | Note::Kept(..)) {
                self.early.push(note)
            }
            return;
        }
        self.tell_with(note, None)
    }
    /// Along with something that may be gone here afterwards.
    fn tell_with(&mut self, note: Note, it: Option<&JsValue>) {
        self.told += 1;
        let (counts, decides) = match &note {
            Note::Offer { .. } | Note::Typed { .. } | Note::Paste(_) => (true, true),
            Note::Event(e, _) => match e {
                Event::Move { .. } | Event::Wheel { .. } | Event::Leave => (false, false),
                Event::Down { .. } | Event::Up { .. } | Event::Cancel { .. } => (true, true),
                Event::Key { .. } | Event::Activate(_) => (true, true),
                _ => (true, false),
            },
            Note::Release | Note::Edit { .. } | Note::Entered { .. } | Note::StepOut | Note::Around(_, _, true) => {
                (true, false)
            }
            _ => (false, false),
        };
        if counts {
            self.counts = self.told
        }
        if decides {
            self.decides = self.told
        }
        // What's undone was in the field that had the focus, which may now be another.
        if decides && !matches!(note, Note::Typed { .. } | Note::Paste(_)) {
            for n in core::mem::take(&mut self.later) {
                if undoes(&n).is_none() {
                    self.tell(n)
                }
            }
        }
        let (message, moved) = message(&bytes(&note), it.as_slice());
        tried(self.worker.post_message_with_transfer(&message, &moved))
    }
    /// Whether it's not clear yet where something typed now goes.
    fn is_undecided(&self) -> bool {
        !self.later.is_empty() || self.now.as_ref().is_some_and(|n| n.heard < self.decides)
    }
    /// What's next of what had to wait. It's undone by the browser, which first needs all that came before it.
    fn next_later(&mut self) -> Option<Note> {
        let waits = undoes(self.later.first()?).is_some() && self.now.as_ref().is_none_or(|n| n.heard < self.counts);
        (!waits).then(|| self.later.remove(0))
    }

    /// What the app has to say.
    fn hear(&mut self, ask: Ask, along: &Array) {
        match ask {
            Ask::Ready => {
                self.hears = true;
                if self.whole {
                    self.reflect(true)
                }
                self.look_around();
                for note in core::mem::take(&mut self.early) {
                    self.tell(note)
                }
                if let Some([ok, _]) = self.started.take() {
                    tried(ok.call0(&JsValue::NULL))
                }
            }
            Ask::Drawn(new) => {
                self.take(new, along);
                self.tell(Note::Took)
            }
            Ask::Nodes(nodes, keeps) => self.sync_mirror(nodes, keeps),
            Ask::Now(now) => self.follow_app(now),
            Ask::Keep(key, value) => {
                if let Some(s) = store() {
                    tried(match value {
                        Some(v) => s.set_item(&key, &v),
                        None => s.remove_item(&key),
                    })
                }
            }
            Ask::Copy(text) => {
                if let Ok(done) = write_text(&text) {
                    wasm_bindgen_futures::spawn_local(async {
                        let _ = JsFuture::from(done).await;
                    })
                }
            }
            Ask::Decode(ix, from, data, room) => wasm_bindgen_futures::spawn_local(async move {
                let made = decode(ix, from, data, room).await.ok();
                let note = Note::Picture(ix, made.as_ref().map(|m| (m.1, m.2)));
                page(|p| match &made {
                    Some(m) => p.tell_with(note, Some(&m.0)),
                    None => p.tell(note),
                });
            }),
            // Carets and handles in fields fall where the drawn letters are.
            Ask::Font(name, covers, data) => {
                let of = dom::FontFaceDescriptors::new();
                of.set_weight("100 900");
                of.set_unicode_range(&covers);
                if let Ok(f) = dom::FontFace::new_with_u8_array_and_descriptors(&name, &data, &of) {
                    let _ = document().fonts().add(&f);
                }
            }
            // Unless they've gone somewhere else on the page by now.
            Ask::Left(back) if !document().active_element().is_some_and(|e| is_outside(&e)) => {
                let _quiet = Quiet::new();
                (self.offered, self.leaving) = (true, !back);
                focus(if back { &self.offer } else { &self.pad })
            }
            Ask::Left(_) => {}
            Ask::Answer(nth, text) => {
                if let Some(f) = self.asked.remove(&nth) {
                    tried(f.call1(&JsValue::NULL, &(&*text).into()))
                }
            }
            // That's the end of this, so it's seen to before.
            Ask::Failed(_) => {}
            Ask::Stopped(why) => {
                // It may never get to what it's asked, if it hasn't by now.
                if !self.hears {
                    self.stopped = true;
                    self.early.retain(|n| !matches!(n, Note::Asked(..)));
                    for f in core::mem::take(&mut self.asked).into_values() {
                        tried(f.call1(&JsValue::NULL, &"".into()))
                    }
                }
                let e = js_sys::Error::new(&why);
                match self.started.take() {
                    Some([_, no]) => tried(no.call1(&JsValue::NULL, &e)),
                    None => report(&e),
                }
            }
        }
    }

    /// What there is to see of the list, but for what's in it.
    fn looks(&self) -> Option<impl PartialEq + use<>> {
        let at = self.roll.placed()?;
        Some((
            at.view,
            at.corner,
            at.ready,
            at.front,
            self.roll.travelled(),
            self.roll.bars(),
        ))
    }
    /// Something new to show. What's apart in it is wherever it has been scrolled to by now.
    fn take(&mut self, new: Picture, along: &Array) {
        let over = |p: &Self| p.roll.placed().and_then(|at| at.front).map(|f| f.scaled(p.scale));
        let (before, view, was_over) = (self.looks(), self.view(), over(self));
        self.shown = new.heard;
        self.scale = new.real_pixels;
        self.roll.place(new.apart);
        if self.looks() != before {
            self.dirty(view);
            self.dirty(self.view())
        }
        let is_apart = self.roll.placed().is_some();
        let is_over = over(self).is_some();
        if !is_over {
            self.dirty(was_over)
        }
        // They're large, so nobody waits for the browser to notice.
        for ((p, _), used) in self.pictures.iter().zip([is_apart, is_apart, is_over]) {
            if !used {
                p.set_width(0)
            }
        }
        for (Patch { of, size, at }, b) in new.new.into_iter().zip(along.iter()) {
            if of == 0 {
                self.resize(size)
            }
            let (on, c) = if is_apart { &self.pictures[of] } else { &self.screen };
            if [on.width(), on.height()] != size {
                on.set_width(size[0]);
                on.set_height(size[1])
            }
            let b: Bitmap = b.unchecked_into();
            let [x, y, w, h] = at.map(f64::from);
            c.clear_rect(x, y, w, h);
            tried(c.draw_image_with_image_bitmap(&b, x, y));
            b.close();
            let rect = |[x, y, w, h]: [u32; 4]| Rect::new(x as f32, y as f32, w as f32, h as f32);
            let part = self.roll.part(size.into(), self.scale as f64);
            self.dirty(match part {
                _ if of != 1 => Some(rect(at)),
                Some(([sx, sy], to)) => {
                    let to = rect(to);
                    Some(rect(at).at(to.x - sx as f32, to.y - sy as f32).intersect(to))
                }
                None => None,
            })
        }
        if let Some(f) = new.foreign {
            self.place_foreign(f)
        }
        self.show();
        // Whoever held on to something that's gone no longer does.
        self.pass_on()
    }
    fn resize(&self, [w, h]: [u32; 2]) {
        let on = &self.screen.0;
        // Zooming in the browser changes how large its pixels are, but not how many there are.
        if (on.width(), on.height()) != (w, h) {
            on.set_width(w);
            on.set_height(h);
        }
        for (k, v) in [("width", w), ("height", h)] {
            let v = format!("{}px", v as f32 * FOREIGN / self.scale);
            if on.style().get_property_value(k).ok().as_ref() != Some(&v) {
                property(on, k, &v)
            }
        }
    }
    /// Puts together what's new, if it's in parts.
    fn show(&mut self) {
        let Some(due) = self.due.take() else { return };
        let (Some(at), [behind, inside, front]) = (self.roll.placed(), &self.pictures) else {
            return;
        };
        let (on, scale) = (&self.screen.1, self.scale as f64);
        let put = |(p, _): &Board, from: [u32; 2], to: [u32; 4]| {
            let ([sx, sy], [x, y, w, h]) = (from.map(f64::from), to.map(f64::from));
            tried(
                on.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                    p, sx, sy, w, h, x, y, w, h,
                ),
            )
        };
        let size = |(p, _): &Board| (p.width(), p.height());
        let ([x, y], [right, bottom]) = (
            [due.x, due.y].map(libm::floorf),
            [due.right(), due.bottom()].map(libm::ceilf),
        );
        on.save();
        on.begin_path();
        on.rect(x as f64, y as f64, (right - x) as f64, (bottom - y) as f64);
        on.clip();
        let (w, h) = size(behind);
        put(behind, [0, 0], [0, 0, w, h]);
        if let Some((from, to)) = self.roll.part(size(inside), scale) {
            put(inside, from, to)
        }
        let sides = |r: Rect| [r.x, r.y, r.w, r.h].map(|v| v as f64 * scale);
        for (bar, c) in self.roll.bars().into_iter().filter(|b| b.1.a > 0.0) {
            on.save();
            let ([x, y, w, h], [r, g, b]) = (sides(at.view), [c.r, c.g, c.b].map(|v| v * 255.0));
            on.begin_path();
            on.rect(x, y, w, h);
            on.clip();
            on.set_fill_style_str(&format!("rgb({r} {g} {b} / {})", c.a));
            on.begin_path();
            let [x, y, w, h] = sides(bar);
            tried(on.round_rect_with_f64(x, y, w, h, w.min(h) / 2.0));
            on.fill();
            on.restore()
        }
        if let Some(at) = self.roll.front(size(front), self.scale) {
            put(front, [at[0], at[1]], at)
        }
        on.restore()
    }
    /// The list has gone somewhere, or its bar has.
    fn rolls(&mut self) {
        self.dirty(self.view());
        self.later()
    }
    /// What it's seen through, in real pixels.
    fn view(&self) -> Option<Rect> {
        self.roll.placed().map(|p| p.view.scaled(self.scale))
    }
    fn dirty(&mut self, more: Option<Rect>) {
        self.due = match (self.due, more) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        }
    }
    fn later(&mut self) {
        if !core::mem::replace(&mut self.waits, true) {
            request_frame(Closure::once_into_js(frame).unchecked_ref());
        }
    }
    /// The app hears what was done here, and draws more of the list when it can.
    fn pass_on(&mut self) {
        for news in self.roll.news() {
            self.rolls();
            let scrolled = matches!(news, News::Scrolled { .. });
            self.tell(Note::Rolled(news));
            if scrolled {
                self.rolled = self.told
            }
        }
    }
    /// Whether the page's own field that was pressed may still be where it was before something was scrolled. Then only the app can tell which one
    /// is meant.
    fn is_behind(&self) -> bool {
        let is = |n: &Now| n.scrolls || (n.rolls || n.heard < self.rolled) && self.roll.has(self.press.from);
        self.now.as_ref().is_some_and(is)
    }
    /// Tells of whatever changed around the app.
    fn look_around(&mut self) {
        // It hears of all that's different once it's there.
        if !self.hears {
            return;
        }
        let (new, real_pixels) = (measure(self.window.clone()), real_pixels());
        if (&new, real_pixels) != (&self.window, self.real_pixels) {
            let elsewhere = new.route != self.window.route;
            (self.window, self.real_pixels) = (new.clone(), real_pixels);
            self.tell(Note::Around(new, real_pixels, elsewhere))
        }
    }

    /// Brings the page in line with the interface: focus, what's in the field that has it, cursor and address.
    fn follow_app(&mut self, now: Now) {
        if self.now.as_ref().is_none_or(|n| n.cursor != now.cursor) {
            let name = match now.cursor {
                Cursor::Default => "default",
                Cursor::Pointer => "pointer",
                Cursor::Text => "text",
                Cursor::Columns => "col-resize",
            };
            property(&self.pad, "cursor", name)
        }
        // It doesn't know everything yet that these go by, and says more once it does.
        if now.heard >= self.counts {
            if now.route != self.window.route {
                self.window.route = now.route.clone();
                tried(window().location().set_hash(&now.route))
            }
            self.sync_focus(&now)
        }
        if !now.draws {
            self.shown = now.heard
        }
        self.now = Some(now)
    }

    /// Mirrors everything, or only text fields.
    fn reflect(&mut self, whole: bool) {
        self.whole = whole;
        self.end.set_tab_index(if whole { -1 } else { 0 });
        if whole {
            self.offer.remove()
        } else {
            tried(body().insert_before(&self.offer, body().first_child().as_ref()));
        }
    }

    fn sync_mirror(&mut self, now: Vec<Node>, keeps: bool) {
        let _quiet = Quiet::new();
        let ids: BTreeSet<u32> = now.iter().map(|n| n.id).collect();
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

    fn sync_focus(&mut self, now: &Now) {
        let _quiet = Quiet::new();
        let left = self.agreed.as_ref().map(|a| a.0).filter(|id| now.focus != Some(*id));
        self.focus_on(now);
        // What it said last may never have been put in there.
        if let Some((e, Some(n))) = left.and_then(|id| self.nodes.get(&id)) {
            fill(e, n)
        }
    }
    fn focus_on(&mut self, now: &Now) {
        // What has focus may have nothing on the page that could.
        let Some((id, (e, _))) = now.focus.and_then(|id| Some((id, self.nodes.get(&id)?))) else {
            // Without anything of its own on the page it has the pad's, or keys would go to whatever had focus before.
            let keep = !self.whole && now.focus.is_some();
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
            if document().active_element().as_ref() == Some(self.between.as_ref()) {
                focus(&self.pad)
            }
            self.agreed = None;
            return;
        };
        if document().active_element().as_ref() != Some(e.as_ref()) {
            focus(e)
        }
        let Some(input) = input_of(e) else {
            self.agreed = None;
            return;
        };
        // It would take away from under an input method what that's working on, so it waits until that's done.
        if let Some(g) = now
            .field
            .as_ref()
            .filter(|g| g.nth > self.has && COMPOSES.with(Cell::get) != Some(id))
        {
            put(input, &g.value);
            let (a, b) = (to_units(&g.value, g.at.0), to_units(&g.value, g.at.1));
            if selected(input) != Some((a.min(b), a.max(b))) {
                let way = if b < a { "backward" } else { "forward" };
                let _ = input.set_selection_range_with_direction(a.min(b), a.max(b), way);
            }
            self.has = g.nth;
            // As the browser has it, which may count otherwise.
            let (value, at) = held(input);
            self.agreed = Some((id, value, at));
            // The same may be typed again, which is news then.
            self.read = None;
            self.tell(Note::Has(self.has))
        } else if self.agreed.as_ref().is_none_or(|a| a.0 != id) {
            let (value, at) = held(input);
            self.agreed = Some((id, value, at))
        }
    }

    /// Lays the page's own elements over the places kept for them.
    fn place_foreign(&mut self, now: Vec<Foreign>) {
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
}

fn frame() {
    page(|p| {
        p.waits = false;
        let more = p.roll.go_on(now());
        p.pass_on();
        if more {
            p.rolls()
        }
        p.show()
    });
}

/// Makes a picture at the size asked for, and says how large it is by itself and whether it can be of any size. The page keeps the original, still
/// packed, for next time.
async fn decode(
    ix: usize,
    from: Option<Str>,
    data: Vec<u8>,
    room: (f32, f32),
) -> Result<(Bitmap, (f32, f32), bool), JsValue> {
    let (img, vector) = match PICTURES.with(|p| p.borrow().get(&ix).cloned()) {
        Some(p) => p,
        None => {
            let data = match &from {
                Some(from) => fetch(from).await.ok_or(JsValue::NULL)?,
                None => data,
            };
            let vector = data
                .iter()
                .find(|b| !b.is_ascii_whitespace() && !matches!(b, 0xef | 0xbb | 0xbf))
                == Some(&b'<');
            let kind = dom::BlobPropertyBag::new();
            if vector {
                kind.set_type("image/svg+xml")
            }
            let blob =
                dom::Blob::new_with_u8_array_sequence_and_options(&Array::of1(&Uint8Array::from(&data[..])), &kind)?;
            let url = dom::Url::create_object_url_with_blob(&blob)?;
            let img = dom::HtmlImageElement::new()?;
            img.set_src(&url);
            let done = JsFuture::from(img.decode()).await;
            dom::Url::revoke_object_url(&url)?;
            done?;
            PICTURES.with(|p| p.borrow_mut().insert(ix, (img.clone(), vector)));
            (img, vector)
        }
    };
    // An SVG needn't say how big it is.
    let natural = match (img.natural_width(), img.natural_height()) {
        (0, _) | (_, 0) => (300.0, 150.0),
        (w, h) => (w as f32, h as f32),
    };
    let (w, h) = image::size(natural, vector, room);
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
    Ok((JsFuture::from(bitmap).await?.unchecked_into(), natural, vector))
}
local!(static PICTURES: RefCell<BTreeMap<usize, (dom::HtmlImageElement, bool)>> = RefCell::new(BTreeMap::new()));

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

/// Something that happened, to whatever the app has there.
fn send(e: Event) {
    send_from(e, now())
}
fn send_from(e: Event, at: f64) {
    // The browser tells of a new selection a moment after it's made. Whatever comes in between has to know.
    read_field();
    tell(Note::Event(e, at))
}
/// Which finger it is, or none for a mouse, where, and when.
struct Point {
    id: i32,
    at: (f32, f32),
    touch: bool,
    when: f64,
}
impl From<&dom::PointerEvent> for Point {
    fn from(e: &dom::PointerEvent) -> Self {
        // The clock is the same as for frames, but some browsers have got that wrong.
        let (at, now) = (e.time_stamp(), now());
        Point {
            id: e.pointer_id(),
            at: (e.client_x() as f32 / FOREIGN, e.client_y() as f32 / FOREIGN),
            touch: e.pointer_type() == "touch",
            when: if (0.0..5000.0).contains(&(now - at)) { at } else { now },
        }
    }
}
/// While something here is pressed, the page's own elements would take the pointer when it passes over them. A frame never gives it back.
fn hold() {
    page(|p| p.holds = true);
    tried(body().class_list().add_1("oi-held"))
}
/// They take it again once nothing is. What was dragged may have moved them, so then they're to be where the app wants them first.
fn let_go() {
    let free = page(|p| {
        let free = p.holds && p.down.is_empty() && (!p.press.strayed || p.shown >= p.decides);
        p.holds &= !free;
        free
    });
    if free == Some(true) {
        tried(body().class_list().remove_1("oi-held"))
    }
}

/// A finger has left, and not from a field that was meant. The app may still give one the focus for it.
fn tapped(e: dom::Event) {
    if e.cancelable() {
        e.prevent_default()
    }
    page(|p| {
        let nowhere = document()
            .active_element()
            .is_none_or(|a| a.id() == "oi-pad" || a.tag_name() == "BODY");
        let (at, (x, y)) = core::mem::replace(&mut p.tapped, (e.time_stamp(), p.press.from));
        let twice = e.time_stamp() - at < TWICE && (x - p.press.from.0).abs().max((y - p.press.from.1).abs()) < STRAY;
        let near = p.now.as_ref().is_some_and(|n| n.near && n.heard >= p.press.nth);
        if (twice || near) && !p.press.strayed && nowhere && !p.whole {
            let _quiet = Quiet::new();
            p.between.unchecked_ref::<dom::HtmlInputElement>().set_value("");
            focus(&p.between)
        }
    });
}
fn pressed(e: dom::PointerEvent) {
    if e.button() != 0 {
        return;
    }
    // In a frame, or keys would go on to the page around it.
    if !document().has_focus().unwrap_or(true) {
        let _ = window().focus();
    }
    let Some(pad) = page(|p| p.pad.clone()) else { return };
    // Keys go where focus is on the page, which may be a field or a frame that has nothing to do with this.
    if document()
        .active_element()
        .is_some_and(|a| is_outside(&a) || a.id() == "oi-accessibility")
    {
        let _quiet = Quiet::new();
        focus(&pad)
    }
    if id_of(e.target()).is_none() {
        let _ = pad.set_pointer_capture(e.pointer_id());
    }
    hold();
    let Point { id, at, touch, when } = (&e).into();
    let ours = page(|p| {
        // The first finger down means none were, whatever we last heard.
        if e.is_primary() && !core::mem::take(&mut p.down).is_empty() {
            p.roll.stop(when);
            p.tell(Note::Release)
        }
        p.down.insert(id);
        let ours = p.roll.down(id, at, touch, when);
        p.press = Press {
            from: at,
            touch,
            strayed: ours,
            nth: p.told + 1,
        };
        p.later();
        p.pass_on();
        ours
    });
    if ours == Some(false) {
        let ((x, y), shift) = (at, e.shift_key());
        send_from(Event::Down { id, x, y, touch, shift }, when)
    }
}
/// The browser tells of a pointer once a frame, and with that of all the steps it took. A slow page's last frame alone wouldn't show whether a
/// finger threw something.
fn went(e: dom::PointerEvent) {
    let steps = e.get_coalesced_events();
    if e.pointer_type() != "touch" || steps.length() < 2 {
        return step(&e);
    }
    for e in steps.iter() {
        step(e.unchecked_ref())
    }
}
fn step(e: &dom::PointerEvent) {
    let Point {
        id,
        at: (x, y),
        touch,
        when,
    } = e.into();
    let ours = page(|p| {
        let (fx, fy) = p.press.from;
        p.press.strayed |= (x - fx).abs().max((y - fy).abs()) > STRAY;
        let ours = p.roll.moved(id, (x, y), when);
        p.pass_on();
        // Past its edge it goes along too, which isn't news to the app.
        if ours {
            p.rolls()
        }
        ours
    });
    if ours == Some(false) {
        send_from(Event::Move { id, x, y, touch }, when)
    }
}
fn lifted(e: dom::PointerEvent) {
    let Point {
        id,
        at: (x, y),
        touch,
        when,
    } = (&e).into();
    let ours = page(|p| {
        p.down.remove(&id);
        let ours = p.roll.up(id, when);
        p.pass_on();
        p.later();
        ours
    });
    if ours == Some(false) {
        send_from(Event::Up { id, x, y, touch }, when)
    }
    let_go()
}

fn listen() {
    let Some((worker, pad, mirror, offer, end, boards)) = page(|p| {
        (
            p.worker.clone(),
            p.pad.clone(),
            p.mirror.clone(),
            p.offer.clone(),
            p.end.clone(),
            [&p.screen]
                .into_iter()
                .chain(&p.pictures)
                .map(|b| b.0.clone())
                .collect::<Vec<_>>(),
        )
    }) else {
        return;
    };
    on(&worker, "message", |e: dom::MessageEvent| {
        if let Some((said, along)) = said(&e.data())
            && let Some(ask) = Ask::get(&mut &*said)
        {
            if let Ask::Failed(why) = ask {
                return fail(&format!(
                    "This app needs WebGPU, which isn't available ({why}). Try an up-to-date Chrome, Edge, Firefox, or Safari 26 or later."
                ));
            }
            // The browser only tells of a new selection a moment after it's made, and what the app says may be from before that.
            if matches!(&ask, Ask::Now(n) if n.field.is_some()) {
                read_field()
            }
            page(|p| p.hear(ask, &along));
            go_on_typing();
            let_go()
        }
    });
    // It couldn't even be loaded. Anything after that it says itself.
    on(&worker, "error", |e: dom::Event| {
        e.prevent_default();
        // One that isn't allowed to start doesn't say why.
        let why = js_sys::Reflect::get(&e, &"message".into())
            .ok()
            .and_then(|m| m.as_string());
        if page(|p| !p.hears && p.started.is_some()) == Some(true) {
            let why = why.unwrap_or_else(|| "its worker didn't".into());
            fail(&format!("This app couldn't start ({why})."))
        }
    });
    on(&offer, "click", |_: dom::Event| {
        if let Some(s) = store() {
            tried(s.set_item(TOLD, "on"))
        }
        page(|p| {
            p.reflect(true);
            p.tell(Note::Read(true));
            let _ = p.mirror.focus();
        });
    });
    // Fingers land on the page's own text fields, which cover the drawn ones, so the system opens its
    // keyboard and offers its paste menu, loupe and selection handles as it would anywhere.
    for target in [&pad, &mirror] {
        on(target, "pointerdown", pressed);
        on(target, "pointermove", went);
        on(target, "pointerup", lifted);
        // Fingers that stay put are ours to notice, and the page's own menu would only be in the way.
        on(target, "contextmenu", |e: dom::MouseEvent| {
            // The key for it, which went to what has focus.
            if MENU_KEY.with(|k| k.replace(false)) {
                return e.prevent_default();
            }
            let (has, touch) = page(|p| (p.now.as_ref().is_some_and(|n| n.menu), p.press.touch)).unwrap_or_default();
            if has {
                e.prevent_default();
                if !touch {
                    send(Event::Menu {
                        x: e.client_x() as f32 / FOREIGN,
                        y: e.client_y() as f32 / FOREIGN,
                    })
                }
            }
        });
        on(target, "pointercancel", |e: dom::PointerEvent| {
            let id = e.pointer_id();
            page(|p| {
                p.down.remove(&id);
                p.roll.cancel(id, now());
                p.pass_on();
                p.later()
            });
            send(Event::Cancel { id });
            let_go()
        });
        on(target, "wheel", wheel);
    }
    on(&pad, "pointerleave", |_: dom::PointerEvent| send(Event::Leave));
    // Focus is ours to move, and there are no compatibility mouse events to want.
    on(&pad, "mousedown", |e: dom::Event| e.prevent_default());
    on(&pad, "touchend", tapped);
    on(&mirror, "mousedown", |e: dom::Event| {
        if page(|p| p.is_behind()) == Some(true) {
            e.prevent_default()
        }
    });
    // A finger that was scrolling, or pressed something drawn over the field, didn't mean the field.
    on(&mirror, "touchend", |e: dom::Event| {
        let field = id_of(e.target());
        let meant = page(|p| {
            let knows = p.now.as_ref().filter(|n| n.heard >= p.press.nth);
            !p.press.strayed && knows.map_or(!p.is_behind(), |n| n.under == field)
        });
        if meant != Some(true) {
            tapped(e)
        }
    });
    on(&document(), "keydown", key);
    on(&mirror, "input", |_: dom::Event| read_field());
    on(&document(), "selectionchange", |_: dom::Event| read_field());
    on(&mirror, "compositionstart", |e: dom::Event| {
        COMPOSES.with(|c| c.set(id_of(e.target())))
    });
    on(&mirror, "compositionend", |_: dom::Event| {
        COMPOSES.with(|c| c.set(None));
        read_field();
        page(|p| {
            if let Some(now) = p.now.clone().filter(|n| n.heard >= p.counts) {
                p.sync_focus(&now)
            }
        });
    });
    on(&document(), "paste", |e: dom::ClipboardEvent| {
        let text = e.clipboard_data().and_then(|d| d.get_data("text/plain").ok());
        if let Some(text) = text.filter(|t| !t.is_empty() && is_undecided()) {
            e.prevent_default();
            let note = Note::Paste(text.into());
            page(|p| if p.later.is_empty() { p.tell(note) } else { p.later.push(note) });
        }
    });
    on(&mirror, "click", |e: dom::Event| {
        if let Some(id) = id_of(e.target()) {
            send(Event::Activate(id))
        }
    });
    on(&mirror, "focusin", |e: dom::Event| {
        if !SYNCING.with(Cell::get)
            && let Some(e) = e.target().and_then(|t| t.dyn_into::<dom::Element>().ok())
            && let Some(id) = id_of(Some(e.clone().into()))
        {
            // What's typed there from here on is news.
            let field = input_of(&e).map(held);
            page(|p| p.agreed = field.clone().map(|(value, at)| (id, value, at)));
            send(Event::Focus(id));
            if let Some((value, at)) = field {
                tell(Note::Entered { of: id, value, at })
            }
        }
    });
    for of in [&mirror, &pad] {
        on(of, "focusout", |e: dom::FocusEvent| {
            if SYNCING.with(Cell::get) {
                return;
            }
            match e.related_target().and_then(|t| t.dyn_into::<dom::Element>().ok()) {
                Some(to) if is_outside(&to) => {
                    page(|p| {
                        p.tell(Note::StepOut);
                        if !p.whole {
                            p.end.set_tab_index(0)
                        }
                    });
                }
                None if document().has_focus().unwrap_or(true) => send(Event::Blur),
                _ => {}
            }
        });
    }
    on(&end, "focus", |_: dom::Event| {
        let pad = page(|p| {
            p.offered = true;
            p.tell(Note::StepOut);
            p.pad.clone()
        });
        if let Some(pad) = pad {
            let _quiet = Quiet::new();
            focus(&pad)
        }
        press("Tab", true, false)
    });

    on(&document(), "visibilitychange", |_: dom::Event| {
        if !document().hidden() {
            tell(Note::Seen(true))
        }
    });
    // A canvas that lost what was on it is empty again, and the app only sends what changes.
    for c in boards {
        on(&c, "contextrestored", |_: dom::Event| tell(Note::Afresh))
    }
    // Browsers can hold on to the graphics of a page that's gone, and a refresh then has to start next to it.
    on(&window(), "pagehide", |_: dom::Event| tell(Note::Seen(false)));
    on(&window(), "pageshow", |_: dom::Event| tell(Note::Seen(true)));
    // From another page of the same site.
    on(&window(), "storage", |e: dom::StorageEvent| match e.key() {
        // What's there by now, as this page may have kept something itself since.
        Some(k) => {
            let now = kept(&k).map(Into::into);
            tell(Note::Kept(Some(k.into()), now))
        }
        None => tell(Note::Kept(None, None)),
    });

    let resized = |_: dom::Event| {
        page(Page::look_around);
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

fn wheel(e: dom::WheelEvent) {
    if e.ctrl_key() {
        return;
    }
    let unit = match e.delta_mode() {
        1 => 4.0,
        2 => 100.0,
        _ => 1.0 / FOREIGN as f64,
    };
    let (x, y) = (e.client_x() as f32 / FOREIGN, e.client_y() as f32 / FOREIGN);
    let by = [e.delta_x() * unit, e.delta_y() * unit];
    let ours = page(|p| {
        let ours = p.roll.wheel(x, y, by, now());
        p.pass_on();
        ours
    }) == Some(true);
    // Zoomed in, it moves the view if it doesn't scroll what's here.
    if ours || !zoomed() {
        e.prevent_default()
    }
    if !ours {
        let [dx, dy] = by.map(|v| v as f32);
        send(Event::Wheel { x, y, dx, dy })
    }
}

fn press(key: &str, shift: bool, word: bool) {
    let key = key.into();
    send(Event::Key { key, shift, word })
}
/// Whether the app has yet to deal with what someone pressed just now, which can move the focus or the caret. What they type on top of that is for
/// the app to put where it belongs.
fn is_undecided() -> bool {
    !document().active_element().is_some_and(|e| is_outside(&e)) && page(|p| p.is_undecided()) == Some(true)
}
/// What the app is to make of a key by itself: what it's called, and whether that's with Ctrl or Cmd. Nothing if that's up to the browser.
fn typed(e: &dom::KeyboardEvent, saves: bool) -> Option<(Str, bool)> {
    let key = e.key();
    let is_mac = window().navigator().platform().is_ok_and(|p| p.starts_with("Mac"));
    let (word, third) = (e.ctrl_key() || e.meta_key(), e.get_modifier_state("AltGraph"));
    let writes = key.chars().count() == 1;
    // A Mac has its third letters under Option.
    if writes && (third || !word && (!e.alt_key() || !key.is_ascii())) {
        return Some((key.into(), false));
    }
    // It also goes by words with that, and to the end of a line with Cmd. With Ctrl it has keys of its own.
    if is_mac && !e.ctrl_key() && matches!(&*key, "ArrowLeft" | "ArrowRight" | "Backspace" | "Delete") {
        return Some(match &*key {
            // As far as the start of the line, which is with Shift elsewhere.
            "Backspace" if e.meta_key() => (key.into(), true),
            "ArrowLeft" if e.meta_key() => ("Home".into(), false),
            "ArrowRight" if e.meta_key() => ("End".into(), false),
            _ => (key.into(), e.alt_key()),
        });
    }
    if e.alt_key() || third || is_mac && e.ctrl_key() {
        return None;
    }
    if !writes {
        let ours = matches!(
            &*key,
            "Enter" | "Tab" | "Escape" | "Backspace" | "Delete" | "Home" | "End"
        ) || key.starts_with("Arrow")
            || key.starts_with("Page");
        return ours.then(|| (key.into(), word));
    }
    // Shortcuts go by the letter, or by where it is on keyboards without Latin ones.
    let letter = if key.is_ascii() {
        key.to_lowercase()
    } else {
        e.code().trim_start_matches("Key").to_lowercase()
    };
    let ours = matches!(&*letter, "a" | "c" | "x" | "y") || letter == "s" && saves;
    (letter == "z" || ours && !e.shift_key()).then(|| (letter.into(), true))
}
/// What the browser calls it, if that's to undo something or to do it again.
fn undoes(note: &Note) -> Option<&'static str> {
    match note {
        Note::Typed { key, shift, word: true } => match &**key {
            "z" if !shift => Some("undo"),
            "z" | "y" => Some("redo"),
            _ => None,
        },
        _ => None,
    }
}
/// Goes on with what had to wait, as far as that goes by now.
fn go_on_typing() {
    while let Some(note) = page(Page::next_later).flatten() {
        match undoes(&note) {
            Some(what) if active().is_some() => {
                exec_command(what, false, "");
                read_field()
            }
            Some(_) => {}
            None => tell(note),
        }
    }
}
/// The page can't wait for what the app makes of a key, so it goes by what that last said.
fn key(e: dom::KeyboardEvent) {
    // While an input method is composing, keys belong to it. Tab moves DOM focus, which comes back as `Focus`.
    if e.is_composing() || e.key_code() == 229 {
        return;
    }
    let Some((whole, now)) = page(|p| {
        p.roll.stop(now());
        p.pass_on();
        (p.whole, p.now.clone())
    }) else {
        return;
    };
    let Some(now) = now else { return };
    let field = e
        .target()
        .and_then(|t| t.dyn_into::<dom::Element>().ok())
        .filter(|e| input_of(e).is_some() && e.id() != "oi-between");
    let long = field.as_ref().is_some_and(|e| e.tag_name() == "TEXTAREA");
    let key = e.key();
    let word = !plain(&e);
    if is_undecided()
        && let Some((key, word)) = typed(&e, now.saves)
    {
        e.prevent_default();
        // One that's held down presses a button once.
        if !e.repeat() || field.is_some() || !matches!(&*key, "Enter" | " " | "s") {
            read_field();
            // With Cmd it's as far as the start of the line. With Option it's a word, Shift or not.
            let shift = if &*key == "Backspace" {
                e.meta_key() || e.shift_key() && !e.alt_key()
            } else {
                e.shift_key()
            };
            let note = Note::Typed { key, shift, word };
            page(|p| {
                if field.is_some() && undoes(&note).is_some() || !p.later.is_empty() {
                    p.later.push(note)
                } else {
                    p.tell(note)
                }
            });
        }
        return;
    }
    // The browser would offer to save the page.
    if (e.ctrl_key() || e.meta_key())
        && !e.alt_key()
        && !e.shift_key()
        && (key.eq_ignore_ascii_case("s") || !key.is_ascii() && e.code() == "KeyS")
        && now.saves
    {
        e.prevent_default();
        return if !e.repeat() {
            press("s", false, true)
        };
    }
    // The browser would break the line itself, but not indent it.
    let taken = long && (key == "Enter" || key == "Tab" && !word && now.indents);
    if taken {
        e.prevent_default()
    } else if !word && !whole && matches!(&*key, "Tab" | "Enter" | " ") {
        return unmirrored(&e, &key, field.is_some(), &now);
    }
    if field.is_none() && (key == "ContextMenu" || key == "F10" && e.shift_key()) && !whole && now.focus.is_some() {
        MENU_KEY.with(|k| k.set(true));
        e.prevent_default();
        return press(&key, e.shift_key(), false);
    }
    MENU_KEY.with(|k| k.set(false));
    let ours = taken
        || match field {
            Some(_) => matches!(&*key, "Enter" | "Escape"),
            None => matches!(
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
            ),
        };
    // In a field the browser moves the caret itself, unless someone may have another use for the key. Then the app does either.
    if field.is_some() && !ours && (matches!(&*key, "ArrowUp" | "ArrowDown") || key == " " && e.ctrl_key()) {
        if now.listens {
            e.prevent_default();
            read_field();
            let (key, shift) = (key.into(), e.shift_key());
            tell(Note::Offer { key, shift, word })
        }
        return;
    }
    // Tab, Enter and Space go by the element that has focus on the page.
    let ours = ours || !matches!(&*key, "Tab" | "Enter" | " ") && field.is_none() && now.listens;
    if ours && (taken || !e.meta_key()) {
        press(&key, e.shift_key(), word)
    }
}

/// Where it's remembered that someone wants everything described.
const TOLD: &str = "oi-accessibility";
/// Whether something is the page's own.
fn is_outside(e: &dom::Element) -> bool {
    !e.has_attribute("data-oi")
        && e.tag_name() != "BODY"
        && !matches!(&*e.id(), "oi-pad" | "oi-between" | "oi-end" | "oi-accessibility")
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
fn unmirrored(e: &dom::KeyboardEvent, key: &str, field: bool, now: &Now) {
    let Some((pad, offer, offered)) = page(|p| (p.pad.clone(), p.offer.clone(), p.offered)) else {
        return;
    };
    let Some(on) = e.target().and_then(|t| t.dyn_into::<dom::Element>().ok()) else {
        return;
    };
    let (idle, shift) = (now.focus.is_none(), e.shift_key());
    let (offering, nowhere) = (
        on.id() == offer.id(),
        matches!(&*on.id(), "oi-pad" | "oi-between") || on.tag_name() == "BODY",
    );
    // Something of the page's own, which we've no part in.
    if !offering && !nowhere && id_of(Some(on.into())).is_none() {
        return;
    }
    if key != "Tab" {
        if offering || field && key == " " {
            return;
        }
        e.prevent_default();
        if key == "Enter" || !e.repeat() || idle {
            press(key, shift, false)
        }
        return;
    }
    // Whatever else was done since, it isn't about to leave any more.
    let leaving = page(|p| core::mem::take(&mut p.leaving)) == Some(true) && idle && nowhere && !shift;
    let to_end = |ix: i32| {
        page(|p| p.end.set_tab_index(ix));
    };
    to_end(if leaving { -1 } else { 0 });
    if leaving || offering && shift {
        return;
    }
    page(|p| p.offered = true);
    let leaves = now.leaves[shift as usize];
    if nowhere && idle && !offered && !shift || leaves && shift {
        if leaves {
            press(key, shift, false)
        }
        e.prevent_default();
        let _ = offer.focus();
        return;
    }
    press(key, shift, false);
    if !leaves {
        e.prevent_default();
        if offering {
            let _quiet = Quiet::new();
            focus(&pad)
        }
    }
    // It goes on from the last thing here, past what's only there for coming back.
    else {
        to_end(-1);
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

/// What a field says, and what's selected in it.
fn held(i: &dom::HtmlInputElement) -> (Str, (usize, usize)) {
    let value = i.value();
    let (a, b) = selected(i).unwrap_or_default();
    let (a, b) = (to_bytes(&value, a), to_bytes(&value, b));
    let backward = i.selection_direction().ok().flatten().is_some_and(|d| d == "backward");
    (value.into(), if backward { (b, a) } else { (a, b) })
}
fn selected(i: &dom::HtmlInputElement) -> Option<(u32, u32)> {
    i.selection_start().ok()?.zip(i.selection_end().ok()?)
}
/// The same as the browser has it, for finding out whether it's any different without going through it here.
type Raw = (JsValue, Option<(u32, u32)>, Option<String>);
fn raw(i: &dom::HtmlInputElement) -> Raw {
    let value = i.unchecked_ref::<Field>().text();
    (value, selected(i), i.selection_direction().ok().flatten())
}
/// Passes on what's in the field that has focus, and what's selected there, if either isn't what the app knows of.
fn read_field() {
    if SYNCING.with(Cell::get) {
        return;
    }
    let Some(input) = active() else { return };
    let Some(of) = input.get_attribute("data-oi").and_then(|id| id.parse().ok()) else {
        return;
    };
    // Mostly nothing has changed, and a long text takes a while to go through.
    let raw = raw(&input);
    if page(|p| p.read.as_ref().is_some_and(|r| *r == (of, raw.clone()))) == Some(true) {
        return;
    }
    let (value, at) = held(&input);
    page(|p| {
        p.read = Some((of, raw));
        let Some((_, old, was)) = p.agreed.as_ref().filter(|a| a.0 == of && (&a.1, a.2) != (&value, at)) else {
            return;
        };
        // What someone types goes where the caret was, or in place of what was selected, and has the caret after it.
        let from = was.0.min(was.1);
        let typed = **old != *value && old.get(..from) == value.get(..from);
        let added = value.get(from..at.1).filter(|_| typed).unwrap_or_default().into();
        p.agreed = Some((of, value.clone(), at));
        p.tell(Note::Edit { of, value, at, added })
    });
}
/// Asks the app, or does what only concerns the page. There's nothing to say of one that isn't there yet.
pub(super) fn ask(what: &str) -> Promise {
    Promise::new(&mut |ok, _| {
        let asked = page(|p| {
            if let Some(on) = what.strip_prefix("mirror").map(|w| w.trim() != "off") {
                if !on && let Some(s) = store() {
                    tried(s.remove_item(TOLD))
                }
                p.reflect(on);
                p.tell(Note::Read(on))
            }
            let waits = p.hears || !p.stopped;
            if waits {
                p.questions += 1;
                p.asked.insert(p.questions, ok.clone());
                p.tell(Note::Asked(p.questions, what.into()))
            }
            waits
        });
        if asked != Some(true) {
            let _ = ok.call1(&JsValue::NULL, &"".into());
        }
    })
}
pub(super) fn worker() -> Option<dom::Worker> {
    page(|p| p.worker.clone())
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
    // Someone may be typing in the one with the focus, so that goes by `sync_focus`.
    if document().active_element().as_ref() != Some(e.as_ref()) {
        fill(e, n)
    }
}
fn fill(e: &dom::HtmlElement, n: &Node) {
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
        let same = |(a, b): &(char, char)| a == b;
        let size = |(c, _): (char, char)| c.len_utf8();
        let front: usize = old.chars().zip(value.chars()).take_while(same).map(size).sum();
        let (a, b) = (&old[front..], &value[front..]);
        let back: usize = a.chars().rev().zip(b.chars().rev()).take_while(same).map(size).sum();
        let new = &value[front..value.len() - back];
        let _ = i.set_selection_range(to_units(&old, front), to_units(&old, old.len() - back));
        exec_command(if new.is_empty() { "delete" } else { "insertText" }, false, new);
    }
    if i.value() != value {
        i.set_value(value)
    }
}
