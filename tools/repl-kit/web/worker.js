// The compiler's own thread: fetches it, keeps it, and gives it one program at a time.
import { loadRustc } from "./rustc.js";
import { createBrowserWorker } from "./kit/kernel/browser-host.js";

// rustc needs 120 to 260 MiB. What it may grow to is reserved up front, which is free but in Safari and on phones.
const { userAgent, deviceMemory = 8 } = navigator;
const safari = /AppleWebKit/.test(userAgent) && !/Chrome\/|Chromium\//.test(userAgent);
const phone = /Android|iPhone|iPod|Mobi/.test(userAgent);
const thrifty = safari || phone || deviceMemory < 4;
const limits = (phone ? [384, 256] : thrifty ? [768, 512, 384, 256] : [1024, 512]).map((mib) => mib * 16);

const base = new URL("./kit/", import.meta.url);
const kit = fetch(new URL("kit.json", base), { cache: "no-cache" }).then((r) => r.json());
let done = 0, total = 0;
const tell = (stage) => postMessage({ progress: { stage, done, total } });

/** A file of the kit's. The big ones are named by what's in them, so one that's been here before is never fetched again. */
async function read(name) {
  const url = new URL(name, base), kept = name.endsWith(".lzma") && (await caches.open("oi-repl").catch(() => null));
  const had = kept && (await kept.match(url));
  const response = had || (await fetch(url, kept ? {} : { cache: "no-cache" }));
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  if (!kept) return response.arrayBuffer();
  const bytes = new Uint8Array((await kit).packs.find((p) => p.url === name).size);
  let at = 0;
  for await (const piece of pieces(response.body)) { bytes.set(piece, at); at += piece.length; done += piece.length; tell(had ? "Loading compiler" : "Downloading compiler") }
  if (at !== bytes.length) throw new Error(`${name}: download incomplete`);
  // Full disks and private windows may refuse, which only means fetching it again.
  if (!had) kept.put(url, new Response(bytes)).catch(() => {});
  return bytes;
}
async function* pieces(body) { const r = body.getReader(); for (let p; !(p = await r.read()).done; ) yield p.value }

async function load() {
  const { packs } = await kit;
  total = packs.reduce((n, p) => n + p.size, 0);
  const ready = await loadRustc({
    packs, read, limits, createWorker: createBrowserWorker,
    pool: thrifty ? 0 : 4,
    // Safari can't stop a thread that's busy, nor free its memory, so there they run on to their next system call.
    retireTimeout: safari ? null : 1000,
  });
  if (!thrifty) ready.kernel.keepWarm(ready.rustc);
  // Older versions of the big files.
  const kept = await caches.open("oi-repl").catch(() => null);
  for (const r of (await kept?.keys()) ?? []) if (!packs.some((p) => r.url.endsWith(p.url))) kept.delete(r);
  return ready;
}

// What's wanted: the last of each kind that was asked for, and which goes first.
const KINDS = ["compile", "type", "check"];
let ready, running, busy;
const wanted = {};
onmessage = async ({ data }) => {
  wanted[data.what] = data;
  // What it's working on is out of date, or can wait until this is compiled. Safari has to let it finish.
  const old = running;
  if (old && !safari && KINDS.indexOf(data.what) <= KINDS.indexOf(busy.what)) (await ready).kernel.kill(old);
  if (busy) return;
  const first = () => KINDS.map((k) => wanted[k]).find(Boolean);
  while ((busy = first())) {
    const { id, what, source } = busy, now = () => first()?.id === id;
    try {
      const rustc = await (ready ??= load());
      if (!now()) continue;
      if (what === "compile") tell("Compiling");
      const result = await rustc[what](source, (p) => { running = p }, now);
      if (now()) { wanted[what] = null; postMessage({ id, what, result }) }
    } catch (e) { if (now()) { wanted[what] = null; postMessage({ id, what, error: String(e?.message ?? e) }) } }
    if (!running) ready = undefined; // It didn't load; next time may go better.
    running = undefined;
  }
};
