// Compiles programs in the page: rustc, on a thread of its own, fetched when it's first needed.
const kit = new URL("./kit/", import.meta.url);
const made = fetch(new URL("kit.json", kit), { cache: "no-cache" }).then((r) => r.json()).catch(() => ({ ready: [] }));
let worker, latest = 0, waiting;

/** Resolves to `{ wasm, errors }`: something for preview.js to run unless there are errors, which may also be mere warnings.
 *  Starting another gives up on the one before, which resolves to `{ errors: [] }`. */
export async function compile(source, onProgress) {
  const id = ++latest;
  waiting?.resolve({ errors: [] });
  waiting = null;
  // The examples come compiled, by the same compiler.
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(source));
  const name = Array.from(new Uint8Array(digest).subarray(0, 8), (b) => b.toString(16).padStart(2, "0")).join("");
  const { ready, host } = await made;
  if (ready.includes(name)) {
    const r = await fetch(new URL(`ready/${name}.wasm?${host}`, kit)), wasm = r.ok && new Uint8Array(await r.arrayBuffer());
    if (wasm && id === latest) return { wasm, errors: [] };
  }
  if (id !== latest) return { errors: [] };
  if (!globalThis.crossOriginIsolated) throw new Error("SharedArrayBuffer isn't available. Try reloading the page, or another browser");
  if (!worker) {
    worker = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }) => {
      if (data.progress) return waiting?.onProgress?.(data.progress);
      if (data.id !== waiting?.id) return;
      if (data.error) waiting.reject(new Error(data.error)); else waiting.resolve(data.result);
      waiting = null;
    };
    // Killed for its memory, most likely.
    worker.onerror = (e) => { e.preventDefault(); waiting?.reject(new Error(e.message || "the compiler crashed, possibly out of memory")); worker = waiting = null };
  }
  return new Promise((resolve, reject) => { waiting = { id, resolve, reject, onProgress }; worker.postMessage({ id, source }) });
}
