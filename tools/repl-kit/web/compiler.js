// Compiles programs in the page: rustc, on a thread of its own, fetched when it's first needed.
const kit = new URL("./kit/", import.meta.url);
const made = fetch(new URL("kit.json", kit), { cache: "no-cache" }).then((r) => r.json()).catch(() => ({ ready: [] }));
let worker, latest = 0;
/** What's asked for, by what's to be done: one of each at a time. */
const waiting = {};

/** Resolves to `{ wasm, errors }`: something for preview.js to run unless there are errors, which may also be mere warnings.
 *  Starting another gives up on the one before, which resolves to nothing. */
export const compile = (source, onProgress) => ask("compile", source, onProgress);
/** Resolves to `{ errors, names }`: what's wrong with it, and what each name in it is, as about.js has them. Compiling comes first. */
export const check = (source) => ask("check", source);
/** Resolves to the type that complete.js asks for in `source`. What it asks again while someone types on is only worked out once. */
export function type(source) {
  if (typed.source !== source) {
    typed = { source, answer: ask("type", source) };
    // One that failed may be asked again.
    typed.answer.catch(() => { if (typed.source === source) typed = {} });
  }
  return typed.answer;
}
let typed = {};

async function ask(what, source, onProgress) {
  const id = ++latest;
  waiting[what]?.resolve();
  const mine = waiting[what] = { id, onProgress };
  const answer = new Promise((resolve, reject) => { mine.resolve = resolve; mine.reject = reject });
  // The examples come compiled and checked, by the same compiler.
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(source));
  const name = Array.from(new Uint8Array(digest).subarray(0, 8), (b) => b.toString(16).padStart(2, "0")).join("");
  const { ready, host } = await made;
  if (what !== "type" && ready.includes(name)) {
    const r = await fetch(new URL(`ready/${name}.${what === "check" ? "json" : "wasm"}?${host}`, kit));
    const result = r.ok && (what === "check" ? await r.json() : { wasm: new Uint8Array(await r.arrayBuffer()), errors: [] });
    if (result && mine === waiting[what]) {
      // Or it'd still be told how the compiler gets on once that's fetched for something else.
      waiting[what] = null;
      return result;
    }
  }
  if (mine !== waiting[what]) return;
  if (!globalThis.crossOriginIsolated) throw new Error("SharedArrayBuffer isn't available. Try reloading the page, or another browser");
  if (!worker) {
    worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }) => {
      if (data.progress) return waiting.compile?.onProgress?.(data.progress);
      const of = waiting[data.what];
      if (data.id !== of?.id) return;
      if (data.error) of.reject(new Error(data.error)); else of.resolve(data.result);
      waiting[data.what] = null;
    };
    // Killed for its memory, most likely.
    worker.onerror = (e) => { e.preventDefault(); for (const what in waiting) { waiting[what]?.reject(new Error(e.message || "the compiler crashed, possibly out of memory")); waiting[what] = null } worker = null };
  }
  worker.postMessage({ id, what, source });
  return answer;
}
