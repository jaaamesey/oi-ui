// What every test uses: a server, a browser on a screen of its own, and ways to see from outside what it does.
// Nothing here knows how a design works. Only which examples there are, and where things are on the screen.
import { createRequire } from "node:module";
import { createServer } from "node:http";
import { spawn, execSync } from "node:child_process";
import { readFileSync, readdirSync, mkdtempSync, rmSync, openSync, readSync, closeSync } from "node:fs";
const { chromium } = createRequire("/opt/node-tools/node_modules/")("playwright");
export const P = new URL(".", import.meta.url).pathname;
export const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
export const now = () => Number(process.hrtime.bigint()) / 1e6; // The same clock as eye's.
const types = { html: "text/html", js: "text/javascript", wasm: "application/wasm", svg: "image/svg+xml", gz: "application/gzip" };

const PLAIN = `@fragment fn fs(o: Out) -> @location(0) vec4f {
    if (o.p.x < o.bounds.x || o.p.y < o.bounds.y || o.p.x > o.bounds.z || o.p.y > o.bounds.w || o.shape.z > 0.0) { discard; }
    if (o.shape.w == 0.0 && o.extra.y <= 0.0) { return o.color * textureLoad(atlas, vec2i(floor(o.texel)), 0).r; }
    return vec4f(o.color.rgb * o.color.a, o.color.a);`;
/** `plain` has the shader only do letters and plain boxes, without round corners and shadows, so that software pretending to be a GPU gets in the way less. */
export async function serve(dir, plain) {
  const files = new Map();
  const server = createServer((q, r) => {
    const path = q.url.split(/[?#]/)[0].replace(/\/$/, "/index.html");
    try {
      if (!files.has(path)) {
        const b = readFileSync(dir + path);
        if (plain && path.endsWith(".wasm")) {
          const from = b.indexOf("@fragment fn fs(o: Out)"), to = b.indexOf("\n}", from);
          if (from >= 0) b.write(PLAIN.padEnd(to - from), from); else if (path.includes("app_bg")) throw new Error("no shader");
        }
        files.set(path, b);
      }
      r.writeHead(200, { "content-type": types[path.split(".").pop()] ?? "text/plain", "cache-control": "max-age=600" }).end(files.get(path));
    } catch { r.writeHead(404).end() }
  });
  await new Promise((ok) => server.listen(0, ok));
  return { url: `http://localhost:${server.address().port}/`, close: () => { server.closeAllConnections(); server.close() } };
}

const stat = (path) => { try { return Number(readFileSync(path, "utf8").split(" ")[0]) / 1e6 } catch { return 0 } };
/** Everything running but idle that isn't ours, and that would disturb a run. In ms of processor per pid. */
const ours = new Set();
function others() {
  const all = new Map(), parent = new Map();
  for (const p of readdirSync("/proc").filter((d) => /^\d+$/.test(d))) try {
    const s = readFileSync(`/proc/${p}/stat`, "utf8"), v = s.slice(s.lastIndexOf(")") + 2).split(" ");
    parent.set(+p, +v[1]);
    all.set(+p, [(+v[11] + +v[12]) * 10, s.slice(s.indexOf("(") + 1, s.lastIndexOf(")"))]);
  } catch { /* gone */ }
  const mine = (p) => { for (; p > 1; p = parent.get(p) ?? 0) if (p === process.pid || ours.has(p)) return true; return false };
  return new Map([...all].filter(([p]) => !mine(p)));
}

/** The library whose code a thread was started in, which says what it's for, as its name may just be the one of whatever started it. That's the
    outermost code on its stack that isn't the C library's. */
function born(pid, t) {
  const maps = readFileSync(`/proc/${pid}/maps`, "utf8").trim().split("\n").map((l) => { const [, a, b, how, name] = l.match(/^(\w+)-(\w+) (\S+) \S+ \S+ \S+\s*(.*)$/); return { a: parseInt(a, 16), b: parseInt(b, 16), how, name } });
  for (let i = 0; i < 200; i++) {
    const v = readFileSync(`/proc/${pid}/task/${t}/syscall`, "utf8").trim().split(" ");
    if (v[0] === "running") continue;
    const sp = parseInt(v.at(-2), 16), { b: end } = maps.find((m) => sp >= m.a && sp < m.b), s = Buffer.alloc(Math.min(end - sp, 1 << 20)), f = openSync(`/proc/${pid}/mem`, "r");
    const n = readSync(f, s, 0, s.length, sp);
    closeSync(f);
    for (let at = n - (n % 8) - 8; at >= 0; at -= 8) {
      const to = Number(s.readBigUInt64LE(at)), m = to && maps.find((m) => to >= m.a && to < m.b && m.how.includes("x"));
      if (m && m.name && !/\/libc\.so|\/ld-linux|vdso/.test(m.name)) return m.name.split("/").at(-1);
    }
    return "?";
  }
  return null; // It never stopped working. The next look may tell.
}

export const W = 900, H = 700;
/** Opens the browser. `bad` is run in the page before anything else, to make it worse on purpose. */
export async function open({ profile, bad, touch, args = [] } = {}) {
  const fb = mkdtempSync("/dev/shm/perf-fb-"), mine = !profile;
  profile ??= mkdtempSync("/dev/shm/perf-profile-");
  const x = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", `${W}x${H}x24`, "-fbdir", fb], { stdio: ["ignore", "ignore", "ignore", "pipe"] });
  ours.add(x.pid);
  const display = ":" + (await new Promise((ok, no) => { x.on("error", no); x.stdio[3].once("data", (d) => ok(String(d).trim())) }));
  const context = await chromium.launchPersistentContext(profile, {
    headless: false, viewport: null, env: { ...process.env, DISPLAY: display }, ignoreDefaultArgs: ["--enable-automation"],
    args: ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--use-vulkan=swiftshader", "--enable-features=Vulkan", "--kiosk", `--window-size=${W},${H}`, "--window-position=0,0", ...args],
  });
  const page = context.pages()[0], cdp = await context.newCDPSession(page);
  if (bad) await page.addInitScript(bad);
  if (touch) await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  const root = Number(execSync(`pgrep -f -- '--user-data-dir=${profile}( |$)' | head -1`, { shell: "/bin/bash" }));
  ours.add(root);
  const wrong = [];
  page.on("pageerror", (e) => wrong.push(e.message));
  page.on("console", (m) => { if (m.type() === "error") wrong.push(m.text()) });

  /** The browser's processes, by what they're for. The page's is the one that has worked the most of its kind. */
  const processes = () => {
    const found = [];
    for (const p of readdirSync("/proc").filter((d) => /^\d+$/.test(d))) try {
      const cmd = readFileSync(`/proc/${p}/cmdline`, "utf8");
      const up = Number(readFileSync(`/proc/${p}/stat`, "utf8").split(") ")[1].split(" ")[1]);
      if (cmd.includes("chrome-linux64/chrome")) found.push({ pid: +p, up, type: cmd.includes("--top-chrome-webui") ? "ui" : cmd.match(/--type=([\w-]+)/)?.[1] ?? "browser" });
    } catch { /* gone */ }
    const under = new Set([root]);
    for (let n = -1; n !== under.size;) { n = under.size; for (const f of found) if (under.has(f.up)) under.add(f.pid) }
    return found.filter((f) => under.has(f.pid));
  };
  /** ms of processor so far, by part. `fake` is the software that pretends to be a GPU. */
  const from = new Map();
  const threads = () => {
    const all = new Map();
    for (const { pid, type } of processes()) try {
      for (const t of readdirSync(`/proc/${pid}/task`)) {
        const name = readFileSync(`/proc/${pid}/task/${t}/comm`, "utf8").trim();
        const part = type === "renderer" ? (t == pid ? "page" : /Dedicated|Worker/.test(name) ? "worker" : "pageRest")
          : type === "gpu-process" ? null : "browser";
        all.set(`${pid}/${t}`, { part, name, ms: stat(`/proc/${pid}/task/${t}/schedstat`) });
      }
    } catch { /* gone */ }
    // Whatever was started in the software GPU is that. `queue` is what the first table had under `gpu` by mistake, going by names.
    for (const [k, v] of all) if (!v.part) {
      try { if (!from.get(k)) from.set(k, born(...k.split("/"))) } catch { /* gone */ }
      v.part = !/swiftshader/.test(from.get(k)) ? "gpu" : /^Thread</.test(v.name) ? "fake" : "queue";
    }
    return all;
  };
  /** What doing `act`, and then `rest` ms, took the processor, by part. */
  const cost = async (act, rest = 0) => {
    const a = threads(), t = now(); await act(); if (rest) await sleep(rest);
    const b = threads(), sum = { page: 0, worker: 0, pageRest: 0, gpu: 0, queue: 0, fake: 0, browser: 0 };
    for (const [k, v] of b) sum[v.part] += v.ms - (a.get(k)?.ms ?? 0);
    sum.wall = now() - t;
    return sum;
  };
  /** Watches part of the screen, and the page's and the workers' threads, until it's told to stop. */
  const watch = async (x, y, w, h) => {
    const r = renderer();
    const workers = [...threads()].filter(([k, v]) => k.startsWith(`${r}/`) && v.part === "worker").map(([k]) => k.split("/")[1]);
    const out = `${fb}/eye-${Math.random()}`;
    const e = spawn(`${P}eye`, [`${fb}/Xvfb_screen0`, x, y, w, h, out, `/proc/${r}/task/${r}/schedstat`, ...workers.map((t) => `/proc/${r}/task/${t}/schedstat`)].map(String), { stdio: ["pipe", "ignore", "inherit"] });
    await sleep(30);
    return async () => {
      e.stdin.end(); await new Promise((ok) => e.once("exit", ok));
      const frames = [], ticks = [];
      for (const l of readFileSync(out, "utf8").split("\n")) {
        const [k, t, ...v] = l.split(" ");
        if (k === "f") frames.push({ t: +t, rows: v });
        if (k === "c") ticks.push({ t: +t, page: +v[0], worker: v.slice(1).reduce((s, n) => s + +n, 0) });
      }
      rmSync(out);
      return { frames, ticks };
    };
  };
  const renderer = () => processes().filter((p) => p.type === "renderer").map((p) => [p.pid, stat(`/proc/${p.pid}/schedstat`)]).sort((a, b) => b[1] - a[1])[0][0];
  /** Slows down all of the page's process, its workers as well, until it's told to stop. DevTools only slows down the page's own thread. */
  const slow = (rate) => {
    const e = spawn("nice", ["-n", "-15", `${P}slow`, renderer(), rate].map(String), { stdio: ["pipe", "ignore", "inherit"] });
    return async () => { e.stdin.end(); await new Promise((ok) => e.once("exit", ok)) };
  };
  const memory = () => {
    const sum = { page: 0, gpu: 0 };
    for (const { pid, type } of processes()) {
      const part = type === "renderer" ? "page" : type === "gpu-process" ? "gpu" : null;
      if (!part) continue;
      const mb = Number(readFileSync(`/proc/${pid}/smaps_rollup`, "utf8").match(/^Pss:\s+(\d+)/m)[1]) / 1024;
      sum[part] = Math.max(sum[part], mb);
    }
    return sum;
  };
  const noise = others(), t0 = now();
  /** How much of one core others used meanwhile, and who the most. Ours and what talks to us aside. */
  const disturbed = () => {
    const end = others(), used = [...end].map(([p, [ms, name]]) => [ms - (noise.get(p)?.[0] ?? 0), name]).sort((a, b) => b[0] - a[0]);
    return { cores: used.reduce((s, u) => s + u[0], 0) / (now() - t0), who: used.slice(0, 2).map((u) => `${u[1]} ${Math.round(u[0])}`).join(", ") };
  };
  const shot = (name) => execSync(`python3 - "${fb}/Xvfb_screen0" "${name}" <<'E'
import sys,struct
from PIL import Image
b=open(sys.argv[1],'rb').read();h=struct.unpack('>25I',b[:100])
Image.frombytes('RGB',(h[4],h[5]),b[h[0]+h[19]*12:],'raw','BGRX',h[12]).save(sys.argv[2])
E`, { shell: "/bin/bash" });
  const close = async () => { await context.close().catch(() => {}); x.kill(); rmSync(fb, { recursive: true, force: true }); if (mine) rmSync(profile, { recursive: true, force: true, maxRetries: 5 }) };
  return { context, page, cdp, processes, threads, cost, watch, slow, memory, disturbed, shot, close, wrong };
}
export const median = (v) => { const s = [...v].sort((a, b) => a - b), at = s.length >> 1; return s.length ? (s.length % 2 ? s[at] : (s[at - 1] + s[at]) / 2) : NaN };
