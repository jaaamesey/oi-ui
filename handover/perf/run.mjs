// One run of one part, in a browser of its own. Prints a line of JSON.
// Usage: node run.mjs URL-FOLDER PART [plain|real] [bad1|bad2]       PART: work, list, slow4, slow6, todo, start
import { mkdtempSync, rmSync } from "node:fs";
import { open, serve, sleep, now, median, P } from "./lib.mjs";
import { follow } from "./follow.mjs";
const [dir, part, shader = "plain", worse] = process.argv.slice(2);
const TICK = 1000 / 60, out = {};
const put = (name, v) => { out[name] = Array.isArray(v) ? v.map((n) => +n.toFixed(3)) : +(+v).toFixed(3) };
const parts = ["page", "worker", "pageRest", "gpu", "queue", "fake", "browser"];
/** Notes what something cost for each of `n`. */
const note = (name, c, n) => { for (const p of parts) put(`${name}.${p}`, c[p] / n); put(`${name}.work`, parts.filter((p) => p !== "fake" && p !== "queue").reduce((s, p) => s + c[p], 0) / n) };

// Made worse on purpose, to see that the tests tell.
const bads = {
  // The page works 6 ms more for each frame, its worker 5 ms more for each message, both waste 50 ms a second, and they hold on to 64 MB and 64 MB of the GPU's.
  bad1: () => {
    const spin = (ms) => { const t = performance.now(); while (performance.now() - t < ms); };
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (f) => raf((t) => { spin(6); f(t) });
    setInterval(() => spin(5), 100);
    window.held = new Uint8Array(64 << 20).fill(7);
    navigator.gpu?.requestAdapter().then((a) => a.requestDevice()).then((d) => { window.heldToo = [d, d.createBuffer({ size: 64 << 20, usage: GPUBufferUsage.COPY_DST })]; d.queue.writeBuffer(heldToo[1], 0, held) });
  },
  // No more work, but every frame comes two frames late, and every 12th leaves out four.
  bad2: () => {
    const raf = window.requestAnimationFrame.bind(window), draw = CanvasRenderingContext2D.prototype.drawImage; let n = 0;
    window.requestAnimationFrame = (f) => { let wait = ++n % 12 ? 2 : 6; const go = (t) => (wait-- > 0 ? raf(go) : f(t)); return raf(go) };
  },
};
const server = await serve(`${P}dist/${dir}`, shader === "plain");
const go = async (b, example, at) => { await b.page.goto("about:blank"); await sleep(300); await b.page.goto(server.url + example + "/"); await sleep(at) };
const spin = (ms) => { const t = performance.now(); while (performance.now() - t < ms); };
/** Runs something where the app runs: its worker, or the page if it has none. */
const inApp = (b, f, a) => (b.page.workers()[0] ?? b.page).evaluate(f, a);
const LIST = [180, 106, 540, 590];

/** A finger that throws the list up. Its events say themselves when they were, so that every run is the same throw. */
async function swipe(b, from = 620, by = -400) {
  const send = (type, y, at) => b.cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x: 60, y }], timestamp: start + at / 1000 }).catch(() => {});
  const start = Date.now() / 1000, all = [send("touchStart", from, 0)];
  for (let i = 1; i <= 8; i++) { await sleep(16); all.push(send("touchMove", from + (by * i) / 8, i * 16)) }
  await sleep(16);
  const up = now();
  all.push(send("touchEnd", from + by, 9 * 16));
  return { up, done: Promise.all(all) };
}
/** Throws the list and says how that looked: how many frames were missed once it went by itself, the longest stand-still, how much was blank. */
async function fling(b, name, lasts, { cost = true } = {}) {
  const stop = await b.watch(...LIST);
  let up, all;
  const c = await b.cost(async () => { const s = await swipe(b); up = s.up; all = s.done; await sleep(lasts) });
  const seen = await stop();
  const f = follow(seen.frames, up, up + lasts - 100);
  for (const [k, v] of Object.entries(f)) put(`${name}.${k}`, v);
  // How much of each 1/60 s the page's own thread worked, while the list moved.
  const busy = seen.ticks.slice(1).map((t, i) => [t.t, t.page - seen.ticks[i].page, t.worker - seen.ticks[i].worker]).filter(([t]) => t > up && t < up + f.moved).sort((a, b) => a[1] - b[1]);
  put(`${name}.pageMost`, busy.length ? busy[Math.floor(busy.length * 0.95)][1] : 0);
  put(`${name}.shown`, seen.frames.filter((f) => f.t > up - 160).length);
  if (cost) { note(name, c, Math.max(out[`${name}.shown`], 1)); put(`${name}.all`, parts.filter((p) => p !== "fake" && p !== "queue").reduce((s, p) => s + c[p], 0)) }
  await all;
}

async function steps(b, n = 40, every = 50) {
  await b.page.mouse.move(60, 400); await sleep(300);
  const stop = await b.watch(...LIST), all = [];
  const c = await b.cost(async () => { for (let i = 0; i < n; i++) { all.push(b.page.mouse.wheel(0, 60)); await sleep(every) } await Promise.all(all) }, 400);
  const { frames, ticks } = await stop();
  note("step", c, n);
  put("step.shown", (frames.length - 1) / n);
  const busy = ticks.slice(1).map((t, i) => t.page - ticks[i].page).sort((a, b) => a - b);
  put("step.pageMost", busy[Math.floor(busy.length * 0.98)]);
}

/** Only what the processor does. */
async function work(b) {
  await go(b, "virtualisation", 3000);
  await steps(b);
  await fling(b, "fling", 3000);
  await sleep(1500);
  note("idle", await b.cost(async () => {}, 4000), 4);
  if (process.env.SHOT) b.shot(`${process.env.SHOT}-work.png`);
}

async function list(b) {
  await go(b, "virtualisation", 3000);
  await steps(b);
  await fling(b, "fling", 3500); await sleep(300);
  // The app works 40 ms out of every 50.
  await inApp(b, `window_or_self = self; self.hard = setInterval(() => { const t = performance.now(); while (performance.now() - t < 40); }, 50); 0`);
  await sleep(300);
  await fling(b, "hard", 3500, { cost: false });
  await inApp(b, "clearInterval(self.hard); 0"); await sleep(800);
  // The app's own button, which has it do nothing else for some seconds.
  await b.page.mouse.click(655, 26, { noWaitAfter: true }).catch(() => {});
  await sleep(250);
  await fling(b, "frozen", 1000, { cost: false });
  await sleep(5000);
  note("idle", await b.cost(async () => {}, 5000), 5);
  const m = b.memory(); put("memory.page", m.page); put("memory.gpu", m.gpu);
  if (process.env.SHOT) b.shot(`${process.env.SHOT}-list.png`);
}

async function slowed(b, rate) {
  await go(b, "virtualisation", 3000);
  const stop = b.slow(rate);
  await sleep(300);
  await steps(b, 25, 100);
  await fling(b, "fling", 3500); await sleep(300);
  await stop();
}

const todos = Array.from({ length: 1000 }, (_, i) => `${i % 3 ? "-" : "x"}Todo number ${i}`).join("\n");
const CARD = [152, 130, 590, 560];
async function todo(b) {
  await b.page.addInitScript((s) => { if (location.protocol !== "about:") localStorage.setItem("todos", s) }, todos);
  await go(b, "todomvc", 2500);
  /** Does something a few times: what it costs, and how long after it the screen first changes. */
  const op = async (name, n, rest, act, count = n) => {
    const lag = [], stop = await b.watch(...CARD), at = [];
    const c = await b.cost(async () => { for (let i = 0; i < n; i++) { at.push(now()); const p = act(i); await sleep(rest); await p } });
    const { frames, ticks } = await stop();
    for (const t of at) { const f = frames.find((f) => f.t > t && f.t < t + rest); if (f) lag.push(f.t - t) }
    note(name, c, count); if (lag.length > n / 2) put(`${name}.until`, median(lag));
    put(`${name}.shown`, (frames.length - 1) / n);
  };
  await b.page.mouse.click(450, 160); await sleep(500);
  await op("letter", 12, 250, () => b.page.keyboard.press("a"));
  await op("caret", 1, 4000, async () => {}, 4);
  await op("add", 6, 300, () => b.page.keyboard.press("Enter").then(() => b.page.keyboard.type("b")));
  await op("toggle", 6, 450, () => b.page.mouse.click(182, 280));
  await op("hover", 20, 150, (i) => b.page.mouse.move(500, 224 + 56 * (i % 8)));
  await op("delete", 6, 400, () => b.page.mouse.click(718, 336));
  await op("filter", 6, 400, (i) => b.page.evaluate((h) => { location.hash = h }, i % 2 ? "#/" : "#/active"));
  await op("toggleAll", 4, 600, () => b.page.mouse.click(182, 160));
  const m = b.memory(); put("memory.page", m.page); put("memory.gpu", m.gpu);
  await b.page.mouse.move(60, 400); await sleep(400);
  if (process.env.SHOT) b.shot(`${process.env.SHOT}-todo.png`);
}

/** A first visit in a browser that has never seen it, and one after it was closed and opened again. */
async function start() {
  const profile = mkdtempSync("/dev/shm/perf-profile-");
  let worst = { cores: 0, who: "" };
  for (const visit of ["first", "second"]) {
    const b = await open({ profile, bad: bads[worse] });
    await b.page.addInitScript((s) => { if (location.protocol !== "about:") localStorage.setItem("todos", s) }, todos);
    await b.page.goto("about:blank"); await sleep(1500);
    const stop = await b.watch(152, 200, 590, 480);
    let t;
    const c = await b.cost(async () => { t = now(); await b.page.goto(server.url + "todomvc/") }, 2500);
    const { frames } = await stop(), last = frames.at(-1).rows;
    const same = (f) => f.rows.filter((r, i) => r === last[i]).length / last.length > 0.95;
    note(visit, c, 1);
    put(`${visit}.shows`, frames.find((f) => f.t > t && same(f)).t - t);
    const d = b.disturbed(); if (d.cores > worst.cores) worst = d;
    await sleep(500); await b.close();
  }
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  return worst;
}

let disturbed, wrong = [];
if (part === "start") disturbed = await start();
else {
  const b = await open({ bad: bads[worse], touch: part !== "todo" });
  try {
    await { work, list, todo, slow4: (b) => slowed(b, 4), slow6: (b) => slowed(b, 6) }[part](b);
    disturbed = b.disturbed(); wrong = b.wrong;
  } finally { await b.close() }
}
server.close();
console.log(JSON.stringify({ dir, part, shader, worse, disturbed, wrong, ...out }));
process.exit(0);
