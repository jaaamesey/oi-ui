// Between the interface and the two things that aren't oi: the compiler, and the page that runs what it makes.
let latest = 0, tell = () => {};
const preview = () => document.getElementById("preview").contentWindow;

export async function build(source, to) {
  const mine = ++latest;
  tell = (...news) => { if (mine === latest) to(...news) };
  try {
    const { compile } = await import("./compiler.js");
    const { wasm, errors } = await compile(source, ({ stage, done, total }) => tell("building", stage, [done, total]));
    if (mine !== latest) return;
    for (const e of errors ?? []) tell("problem", e.message, [e.line, e.col, e.endLine, e.endCol, e.level === "error" ? 1 : 0]);
    if (!wasm) return tell("failed", "", []);
    tell("starting", "", []);
    preview().postMessage({ wasm }, "*");
  } catch (e) { tell("stopped", `The compiler didn't start: ${e?.message ?? e}`, []) }
}

addEventListener("message", ({ source, data }) => {
  if (source !== preview()) return;
  if (data.running) tell("running", "", []);
  if (data.panicked) tell("stopped", data.panicked, []);
});
