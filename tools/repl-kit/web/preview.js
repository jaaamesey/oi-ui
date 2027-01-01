// Runs one program, posted here as `{ wasm }`. A program can't be taken back out, so another one needs this page anew.
const tell = (what) => parent.postMessage(what, "*");
let said = "", running = false;
const error = console.error;
console.error = (...what) => { said = String(what[0]); error(...what) }; // Where oi-ui says why, just before it stops.
addEventListener("error", (e) => tell({ panicked: said || e.message }));
addEventListener("unhandledrejection", (e) => tell({ panicked: said || String(e.reason?.message ?? e.reason) }));
addEventListener("message", ({ data }) => {
  if ("changes" in data) { if (running) oi(data.changes ? "changes" : "changes off"); return }
  if (!data.wasm) return;
  try { run(data.wasm); running = true; tell({ running: true }) } catch (e) { tell({ panicked: said || String(e?.message ?? e) }) }
});
// By what's in it, so a program never meets a host from before the last deploy that a cache still had.
const { host } = await (await fetch(new URL("./kit/kit.json", import.meta.url), { cache: "no-cache" })).json();
const { default: init, oi, run } = await import(`./kit/host/oi.js?${host}`);
await init({ module_or_path: new URL(`./kit/host/oi_bg.wasm?${host}`, import.meta.url) });
window.oi = oi;
tell({ ready: true });
