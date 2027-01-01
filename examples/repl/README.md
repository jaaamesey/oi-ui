# oi repl

An in-browser editor, compiler and preview for oi-ui. There's no server; everything runs in the page: https://jaaamesey.github.io/oi-ui/repl/

- `src/lib.rs` is the UI, itself an oi-ui app. `src/examples/` has the example programs.
- **Run** compiles and runs the code. Ctrl+Enter does the same.
- Ctrl+S or Cmd+S formats the code (`src/tidy.rs`), then runs it.
- What's wrong shows as you type, before you run anything. Click an error to jump to its line.
- It suggests what could come next while you type: tags, their props and what those take, names, and after a dot what the type has. Arrow keys choose, Enter or Tab picks, Escape closes, and Ctrl+Space asks for them.
- Stay on a name with the mouse to see what it is, what it's for and where it comes from. While there are errors it only tells about those.
- The button with two frames shows what each frame of the program draws.
- The link button copies a URL containing the compressed code. Opening one adds a **Shared** tab.
- Edits are saved per tab.

`cargo run -p repl` opens the UI natively for development. It has no compiler or preview, and only checks for unmatched brackets.

`web/bridge.js` connects the UI to `compiler.js`, in the worker that both are in, and `web/frame.js` has the frame that programs run in, whose script is `preview.js`. The compiler and that are in [`tools/repl-kit`](../../tools/repl-kit).

## How it compiles

`tools/repl-kit/build.py && ./build-web.sh repl` builds everything into `dist/repl`.

- The compiler is rustc, compiled to wasm. It's a 25 MB download the first time you edit code, then cached. The examples are precompiled.
- rustc outputs an object file. There's no linker: `host/src/place.rs` loads the object into a running copy of oi-ui.
- rustc only sees an outline of oi-ui (`crates/oi-ui/src/outline.rs`) without the graphics and browser code.
- `rustc` checks the program in a fraction of the time that compiling takes, and lists the type and place of every expression in it. `about.js` makes what's shown for each name out of that, and `kit/about.json`, which `index.py` makes from oi-ui's source. `complete.js` works out suggestions from what's before the caret and `kit/suggest.json`. For what comes after a dot it has `rustc` look for something there that nothing has, as it then says what type that would be of.
- Programs run in a sandboxed iframe, with no access to the page or its storage.
- The compiler's threads need `SharedArrayBuffer`, which requires headers GitHub Pages can't send. A service worker adds them, so the page reloads once on the first visit.

Known limitations:

- Images from other sites only load if those sites allow it (CORS or `Cross-Origin-Resource-Policy`).
- An infinite loop may freeze the page.
- Only the `oi_ui`, `oi_ui_kit`, `core` and `alloc` crates are available.

## Credits

The REPL is built on these projects, and the site serves copies of them:

- [rust-playground-inbrowser](https://github.com/ryancbuckley/rust-playground-inbrowser) by ryancbuckley: rustc built for wasm. Apache-2.0. It includes [rustc](https://github.com/rust-lang/rust) (MIT or Apache-2.0), [Cranelift](https://github.com/bytecodealliance/wasmtime) (Apache-2.0 with LLVM exception), [rustc_codegen_cranelift](https://github.com/rust-lang/rustc_codegen_cranelift), and patches by bjorn3. All its licences are in `kit/licenses.html`.
- [browser-kernel](https://github.com/ryancbuckley/browser-kernel) by ryancbuckley: the filesystem, processes and threads rustc runs on. Apache-2.0, in `kit/kernel/LICENSE`.
- Metadata for `core` and `alloc`, from the Rust project. MIT or Apache-2.0.

`tools/repl-kit/build.py` downloads them from pinned commits and verifies their checksums.
