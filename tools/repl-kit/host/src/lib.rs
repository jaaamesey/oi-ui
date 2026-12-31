//! What a program written in the REPL runs in: all of oi-ui, ready built, and a loader for the program.
#![no_std]
extern crate alloc;
pub use {oi_ui, oi_ui_kit};
pub mod place;

#[cfg(target_family = "wasm")]
mod run {
    use crate::place::{Host, place};
    use alloc::{format, string::String, vec::Vec};
    use js_sys::{
        Array, Function, Object, Promise, Reflect, Uint8Array,
        WebAssembly::{Global, Instance, Module, Table},
    };
    use wasm_bindgen::{JsCast, JsValue, prelude::wasm_bindgen};

    struct Page {
        exports: JsValue,
        table: Table,
    }
    impl Page {
        fn get(&self, name: &str) -> Option<JsValue> {
            Reflect::get(&self.exports, &name.into())
                .ok()
                .filter(|v| !v.is_undefined())
        }
    }
    impl Host for Page {
        fn address(&self, name: &str) -> Option<u32> {
            Some(self.get(name)?.dyn_into::<Global>().ok()?.value().as_f64()? as i32 as u32)
        }
        fn room(&self, size: u32, align: u32) -> Option<u32> {
            // It's never freed, as programs aren't unloaded: the page around them is.
            let room: &'static mut [u8] = alloc::vec![0; size.checked_add(align)? as usize].leak();
            (room.as_ptr() as u32).checked_next_multiple_of(align)
        }
        fn slots(&self, n: u32) -> Option<u32> {
            self.table.grow(n).ok()
        }
    }

    /// Runs a program: the object file rustc makes of it. That's in a worker, which is what the page has call this again. It's done once the
    /// program has started.
    #[wasm_bindgen]
    pub fn run(object: &[u8]) -> Result<Promise, JsValue> {
        if let Some(started) = oi_ui::web::elsewhere("run", &Array::of1(&Uint8Array::from(object))) {
            return Ok(started);
        }
        let page = Page {
            exports: wasm_bindgen::exports(),
            table: wasm_bindgen::function_table().unchecked_into(),
        };
        let placed = place(object, &page).map_err(|why| JsValue::from_str(&why))?;
        let env = Object::new();
        let mut missing: Vec<String> = Vec::new();
        for name in &placed.wants {
            let host = match &**name {
                "__linear_memory" => "memory",
                "__indirect_function_table" => {
                    Reflect::set(&env, &name.into(), &page.table)?;
                    continue;
                }
                n => n,
            };
            match page.get(host).or_else(|| page.get(&placed.ours(host))) {
                Some(v) => {
                    Reflect::set(&env, &name.into(), &v)?;
                }
                None => missing.push(name.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(JsValue::from_str(&format!(
                "missing from oi-ui: {}",
                missing.join(", ")
            )));
        }
        let imports = Object::new();
        Reflect::set(&imports, &"env".into(), &env)?;
        let instance = Instance::new(&Module::new(&Uint8Array::from(&*placed.module))?, &imports)?;
        Reflect::get(&instance.exports(), &"oi_main".into())?
            .dyn_into::<Function>()
            .map_err(|_| "Missing `oi_ui::launch!(App)`")?
            .apply(&JsValue::NULL, &Array::new())?;
        Ok(Promise::resolve(&JsValue::UNDEFINED))
    }
}
