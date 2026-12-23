// Runs one program, posted here as `{ wasm }`. A program can't be taken back out, so another one needs this page anew.
import init, { oi, run } from "./kit/host/oi.js";
const tell = (what) => parent.postMessage(what, "*");
let said = "";
const error = console.error;
console.error = (...what) => { said = String(what[0]); error(...what) }; // Where oi-ui says why, just before it stops.
addEventListener("error", (e) => tell({ panicked: said || e.message }));
addEventListener("unhandledrejection", (e) => tell({ panicked: said || String(e.reason?.message ?? e.reason) }));
addEventListener("message", ({ data }) => {
  if (!data.wasm) return;
  try { run(data.wasm); tell({ running: true }) } catch (e) { tell({ panicked: said || String(e?.message ?? e) }) }
});
await init();
window.oi = oi;
tell({ ready: true });
