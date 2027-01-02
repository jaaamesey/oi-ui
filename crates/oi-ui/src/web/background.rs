//! Workers for what's done in the background. Each has this same program in it, and a memory of its own.
use super::window;
use crate::background::{Call, Work, perform, wanted};
use alloc::{format, string::String, vec::Vec};
use core::cell::{OnceCell, RefCell};
use js_sys::{Array, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::*};
use web_sys as dom;

#[wasm_bindgen]
extern "C" {
    type Meta;
    #[wasm_bindgen(method, getter)]
    fn url(this: &Meta) -> String;
    /// Of the script that wasm-bindgen writes.
    #[wasm_bindgen(thread_local_v2, js_namespace = import, js_name = meta)]
    static META: Meta;
}

struct Worker {
    of: dom::Worker,
    does: Option<(Call, Work)>,
}
#[derive(Default)]
struct Crew {
    all: Vec<Worker>,
    /** What's for whoever is done first. */
    waiting: Vec<(Call, Work)>,
}
impl Crew {
    fn turn(&mut self) {
        self.waiting.extend(wanted());
        self.waiting.retain(|w| !w.0.is_over());
        // There's no other way to stop one.
        self.all.retain(|w| {
            let stays = w.does.as_ref().is_none_or(|d| !d.0.is_over());
            if !stays {
                w.of.terminate()
            }
            stays
        });
        for (call, work) in core::mem::take(&mut self.waiting) {
            let shared = self
                .all
                .iter()
                .filter_map(|w| w.does.as_ref())
                .filter(|d| !d.0.is_alone);
            if !call.is_alone && shared.count() >= window().navigator().hardware_concurrency().max(1.0) as usize {
                self.waiting.push((call, work));
                continue;
            }
            let free = self.all.iter().position(|w| w.does.is_none());
            let made = free.map_or_else(
                || {
                    self.all.push(Worker {
                        of: hire()?,
                        does: None,
                    });
                    Ok(self.all.len() - 1)
                },
                Ok,
            );
            let sent = made.and_then(|at| {
                let w = &mut self.all[at];
                w.of.post_message(&Array::of4(
                    &wasm_bindgen::module(),
                    &(call.run as usize).into(),
                    &call.f.into(),
                    &Uint8Array::from(&*call.with),
                ))?;
                Ok(w)
            });
            match sent {
                Ok(w) => w.does = Some((call, work)),
                Err(why) => work.answer(Err(said(&why))),
            }
        }
        // One stays for the next, as it takes a while to start.
        let mut free = 0;
        self.all.retain(|w| {
            free += w.does.is_none() as u32;
            let stays = w.does.is_some() || free == 1;
            if !stays {
                w.of.terminate()
            }
            stays
        })
    }
}
fn said(why: &JsValue) -> crate::Str {
    let why = why.as_string().unwrap_or_else(|| format!("{why:?}"));
    format!("Nothing can be done in the background: {why}").into()
}

crate::local!(static CREW: RefCell<Crew> = RefCell::default());
/// Has what's wanted done, and stops what isn't any more.
pub(super) fn turn() {
    CREW.with(|c| c.borrow_mut().turn())
}

crate::local!(static SCRIPT: OnceCell<String> = OnceCell::new());
/// Where there's a script that loads this same program and does what it's told.
fn script() -> Result<String, JsValue> {
    let script = format!(
        "const app = import({:?});
        let wasm;
        onmessage = async ({{ data: [module, run, f, given] }}) => {{
            try {{
                const js = await app;
                await (wasm ??= js.default({{ module_or_path: module }}));
                const done = js.oi_background(run, f, given);
                postMessage([done], [done.buffer]);
            }} catch (e) {{ postMessage([null, String(e?.message ?? e)]) }}
        }};",
        META.with(Meta::url)
    );
    // In a sandboxed frame a blob is from nowhere, and may not load anything.
    if window().origin() == "null" {
        Ok(format!(
            "data:text/javascript,{}",
            js_sys::encode_uri_component(&script)
        ))
    } else {
        let kind = dom::BlobPropertyBag::new();
        kind.set_type("text/javascript");
        let script = Array::of1(&script.into());
        dom::Url::create_object_url_with_blob(&dom::Blob::new_with_str_sequence_and_options(&script, &kind)?)
    }
}
fn hire() -> Result<dom::Worker, JsValue> {
    let url = match SCRIPT.with(|s| s.get().cloned()) {
        Some(url) => url,
        None => {
            let url = script()?;
            SCRIPT.with(|s| s.get_or_init(|| url).clone())
        }
    };
    let worker = dom::Worker::new(&url)?;
    HEARD.with(|h| {
        worker.set_onmessage(Some(h.as_ref().unchecked_ref()));
        worker.set_onerror(Some(h.as_ref().unchecked_ref()))
    });
    Ok(worker)
}
crate::local!(static HEARD: Closure<dyn Fn(JsValue)> = Closure::new(hear));
/// Hears what came of something, or that a worker couldn't even start.
fn hear(e: JsValue) {
    let e: dom::Event = e.unchecked_into();
    let Some(from) = e.target() else { return };
    let (done, failed) = match e.dyn_ref::<dom::MessageEvent>() {
        Some(e) => {
            let said: Array = e.data().unchecked_into();
            let done = said.get(0).dyn_into::<Uint8Array>();
            let why = || said.get(1).as_string().unwrap_or_default().as_str().into();
            (done.map(|d| d.to_vec()).map_err(|_| why()), false)
        }
        None => (Err(said(&"its worker didn't start".into())), true),
    };
    let work = CREW.with(|c| {
        let all = &mut c.borrow_mut().all;
        let at = all.iter().position(|w| dom::EventTarget::from(w.of.clone()) == from)?;
        let work = all[at].does.take();
        // After something went wrong in there, nobody knows what state it's in.
        if failed || done.is_err() {
            all.remove(at).of.terminate()
        }
        work
    });
    if let Some((_, work)) = work {
        work.answer(done)
    }
    turn()
}

/// What a worker is asked to do.
#[wasm_bindgen]
pub fn oi_background(run: usize, f: usize, with: &[u8]) -> Result<Vec<u8>, String> {
    #[expect(unsafe_code, reason = "only a number can come from a page")]
    // SAFETY: it's the number of a `Call::run`, and that's the same function here, as this is the same program.
    let run = unsafe {
        core::mem::transmute::<*const (), fn(usize, &[u8]) -> Vec<u8>>(core::ptr::with_exposed_provenance(run))
    };
    perform(run, f, with).map_err(|why| String::from(&*why))
}
