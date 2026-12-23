# Working on oi-ui

- `./target/debug/agent help` drives TodoMVC headlessly. `see` prints what's on screen by name, `tree` the elements, `why #ID.PROP` where a size came from, `shot F.png` a picture. Look at the picture.
- Tests: `cargo test --workspace --features oi-ui/headless,todomvc/headless`. Native pictures need a Vulkan driver (`mesa-vulkan-drivers`).
- Browser: `./build-web.sh && node tools/browser.mjs shots`. It needs Playwright, and Xvfb on Linux: headless Chromium shows software WebGPU as blank.
- Performance: `cargo run --release -p todomvc --features headless --bin bench -- check`. Only `save` a worse baseline on purpose.
- The library is `no_std`. Check with `cargo check -p oi-ui --target wasm32v1-none`.
- Layout must stay single-pass. A property may only read ones earlier in the order at the top of `layout.rs`.
- Global signals belong to the stage (`Clocks` in `animate.rs`). One made lazily belongs to whichever node asked first, and dies with it.
- The formatting is deliberate and dense; `cargo fmt` is off.
