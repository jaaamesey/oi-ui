# oi repl

Write oi-ui in the browser: an editor, a compiler and what you made, with no server. The interface is an ordinary oi-ui app.

- `src/lib.rs` is the interface, `src/examples/` what it opens with. A file there is a whole program.
- **Run** is Ctrl+Enter too. Problems lead to where they are.
- The link button copies a link with the code in it, compressed. Opening one adds a **Shared** tab.
- Every tab keeps its edits.

In a window (`cargo run -p repl`) a stand-in only checks brackets, which is enough to work on the interface.

`web/bridge.js` is all there is between the interface and `web/compiler.js`, which compiles, and `web/preview.html`, which runs the result.

## Credits

Compiling Rust in a browser builds on [rust-playground-inbrowser](https://github.com/ryancbuckley/rust-playground-inbrowser) by ryancbuckley, under the Apache License 2.0.
