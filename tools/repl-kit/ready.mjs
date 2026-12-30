// Compiles the REPL's examples with the very compiler the browser gets, so they run at once. node ready.mjs dist/repl a.rs b.rs
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Worker } from "node:worker_threads";

/** The compiler that's in `out`. */
export async function load(out) {
  const at = (path) => resolve(out, path), { loadRustc } = await import(pathToFileURL(at("rustc.js")));
  return loadRustc({
    packs: JSON.parse(readFileSync(at("kit/kit.json"))).packs, read: async (name) => new Uint8Array(readFileSync(at(`kit/${name}`))), limits: [16384], pool: 2,
    createWorker() {
      const w = new Worker(at("kit/kernel/thread-worker.js"));
      return { postMessage: (m) => w.postMessage(m), onMessage: (f) => w.on("message", f), terminate: () => w.terminate() };
    },
  });
}
if (import.meta.main ?? process.argv[1] === fileURLToPath(import.meta.url)) await make(...process.argv.slice(2));

async function make(out, ...examples) {
  const at = (path) => resolve(out, path), kit = JSON.parse(readFileSync(at("kit/kit.json")));
  const { compile, check } = await load(out);
  mkdirSync(at("kit/ready"), { recursive: true });
  let failed = false;
  // What a program can be placed into, or it would only turn out in the browser that something isn't there.
  const host = new Set(WebAssembly.Module.exports(new WebAssembly.Module(readFileSync(at("kit/host/oi_bg.wasm")))).map((e) => e.name.replace(/^.*?(?=7___rustc)/, "")));
  const ours = new Set(["__linear_memory", "__indirect_function_table"]);
  for (const path of examples) {
    const source = readFileSync(path, "utf8"), start = performance.now();
    const { wasm, errors } = await compile(source);
    // Someone would see its warnings as well.
    if (errors.length) failed = true;
    for (const e of errors) console.log(`${path}:${e.line}:${e.col}: ${e.level}: ${e.message}`);
    if (!wasm) { failed = true; continue }
    const missing = WebAssembly.Module.imports(new WebAssembly.Module(wasm)).map((i) => i.name).filter((n) => !ours.has(n) && !host.has(n.replace(/^.*?(?=7___rustc)/, "")));
    if (missing.length) { failed = true; console.log(`${path}: missing from the host: ${missing.join(", ")}`); continue }
    const name = createHash("sha256").update(source).digest("hex").slice(0, 16);
    writeFileSync(at(`kit/ready/${name}.wasm`), wasm);
    writeFileSync(at(`kit/ready/${name}.json`), JSON.stringify(await check(source)));
    kit.ready.push(name);
    console.log(`${path}: ${wasm.length} bytes in ${Math.round(performance.now() - start)} ms`);
}
  writeFileSync(at("kit/kit.json"), JSON.stringify(kit));
  process.exit(failed ? 1 : 0);
}
