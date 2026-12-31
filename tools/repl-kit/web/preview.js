// Runs one program, posted here as `{ wasm }`. A program can't be taken back out, so another one needs this page anew.
const tell = (what) => parent.postMessage(what, "*");
let running = false;
const stopped = (e) => tell({ panicked: String(e?.message ?? e) });
// oi-ui says so here when it stops, which it does in a worker of its own.
addEventListener("error", (e) => stopped(e.error ?? e));
addEventListener("unhandledrejection", (e) => stopped(e.reason));
addEventListener("message", async ({ data }) => {
  if ("changes" in data) { if (running) oi(data.changes ? "changes" : "changes off"); return }
  if (!data.wasm) return;
  try { await run(data.wasm); running = true; tell({ running: true }) } catch (e) { stopped(e) }
});
// By what's in it, so a program never meets a host from before the last deploy that a cache still had.
const { host } = await (await fetch(new URL("./kit/kit.json", import.meta.url), { cache: "no-cache" })).json();
const { default: init, oi, run } = await import(`./kit/host/oi.js?${host}`);
await init({ module_or_path: new URL(`./kit/host/oi_bg.wasm?${host}`, import.meta.url) });
window.oi = oi;
tell({ ready: true });
