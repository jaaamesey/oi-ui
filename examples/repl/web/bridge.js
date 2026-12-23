// Between the interface and the two things that aren't oi: the compiler, and the page that runs what it makes.
let latest = 0, tell = () => {};

// A program can't be taken out of a page again, so each gets a page of its own.
let page, used;
function open() {
  const old = document.getElementById("preview"), frame = old.cloneNode();
  page = { frame, ready: new Promise((ok) => { frame.onready = ok }) };
  used = false;
  old.replaceWith(frame);
}
open();

export async function build(source, to) {
  const mine = ++latest;
  const say = (...news) => { if (mine === latest) to(...news) };
  tell = say;
  try {
    const { compile } = await import("./compiler.js");
    const { wasm, errors } = await compile(source, ({ stage, done, total }) => say("building", stage, [done, total]));
    if (mine !== latest) return;
    for (const e of errors ?? []) say("problem", e.message, [e.line, e.col, e.endLine, e.endCol, e.level === "error" ? 1 : 0]);
    if (!wasm) return say("failed", "", []);
    say("starting", "", []);
    if (used) open();
    await page.ready;
    if (mine !== latest) return;
    used = true;
    page.frame.contentWindow.postMessage({ wasm }, "*");
  } catch (e) { say("stopped", `The compiler didn't start: ${e?.message ?? e}`, []) }
}

addEventListener("message", ({ source, data }) => {
  if (source !== page.frame.contentWindow) return;
  if (data.ready) page.frame.onready();
  if (data.running) tell("running", "", []);
  if (data.panicked) tell("stopped", data.panicked, []);
});
