# oi repl

Write oi-ui in the browser: an editor, a compiler and what you made, with no server. The interface is an ordinary oi-ui app.

- `src/lib.rs` is the interface, `src/examples/` what it opens with. A file there is a whole program.
- **Run** is Ctrl+Enter too. Problems lead to where they are.
- Ctrl+S or Cmd+S tidies the code (`src/tidy.rs`), then runs it.
- The link button copies a link with the code in it, compressed. Opening one adds a **Shared** tab.
- Every tab keeps its edits.

In a window (`cargo run -p repl`) a stand-in only checks brackets, which is enough to work on the interface.

`web/bridge.js` is all there is between the interface and `compiler.js`, which compiles, and `preview.js`, which runs the result. Those are in [`tools/repl-kit`](../../tools/repl-kit).

## How it compiles

`tools/repl-kit/build.py && ./build-web.sh repl` builds everything into `dist/repl`.

- The compiler is rustc itself, as a wasm program. It's fetched when you first change something (25 MB) and kept after that. The examples come compiled.
- It makes an object file of what you typed, and never links one: `host/src/place.rs` places it into an oi-ui that's already running.
- It only knows an outline of oi-ui (`crates/oi-ui/src/outline.rs`), without the graphics and browser parts.
- What you run is in a sandboxed frame, which can't reach the page around it or anything saved on the site.
- Its threads share memory, which takes headers GitHub Pages can't send. A service worker adds them, so the first visit loads twice before the interface starts.

Known limits:

- Pictures from other sites only load if those sites allow it (CORS or `Cross-Origin-Resource-Policy`).
- A program that never ends may freeze the page with it.
- No crates but `oi_ui`, `core` and `alloc`.

## Credits

Compiling Rust in a browser is the work of others. The site serves copies of:

- [rust-playground-inbrowser](https://github.com/ryancbuckley/rust-playground-inbrowser) by ryancbuckley: rustc built for wasm. Apache-2.0. It includes [rustc](https://github.com/rust-lang/rust) (MIT or Apache-2.0), [Cranelift](https://github.com/bytecodealliance/wasmtime) (Apache-2.0 with LLVM exception), [rustc_codegen_cranelift](https://github.com/rust-lang/rustc_codegen_cranelift), and patches by bjorn3. All its licences are in `kit/licenses.html`.
- [browser-kernel](https://github.com/ryancbuckley/browser-kernel) by ryancbuckley: the files, processes and threads rustc runs on. Apache-2.0, in `kit/kernel/LICENSE`.
- What rustc knows about `core` and `alloc`, from the Rust project. MIT or Apache-2.0.

`tools/repl-kit/build.py` fetches them from fixed commits and checks that they're the files we looked at.
