// What the same TodoMVC chores take the processor in each app, in real Chromium with real input. See BENCHMARKS.md.
// Usage: node bench/bench.mjs [rows=100,1000] [apps=oi,solid,react]
import { readFileSync, readdirSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { launch, serve } from "../tools/serve.mjs";

const rows = (process.argv[2] ?? "100,1000").split(",").map(Number);
const apps = (process.argv[3] ?? "oi,solid,react").split(",");
const dir = (a) => fileURLToPath(new URL(a === "oi" ? "../dist/todomvc" : `../dist/bench/${a}`, import.meta.url));
const median = (v) => { const s = [...v].sort((a, b) => a - b), at = s.length >> 1; return s.length % 2 ? s[at] : (s[at - 1] + s[at]) / 2 };
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

const todos = (n) => Array.from({ length: n }, (_, i) => `${i % 3 ? "-" : "x"}Todo number ${i}`).join("\n");

/** Our app with a shader that only does a colour. The software GPU is so slow with the real one that most frames of what moves would be left out, and
    with them what the processor does for those. */
function light() {
  const all = readFileSync(`${dir("oi")}/app_bg.wasm`), from = all.indexOf("@fragment fn fs(o: Out)"), to = all.indexOf("\n}", from);
  if (from < 0 || to < 0) throw new Error("the shader isn't where it was");
  all.write("@fragment fn fs(o: Out) -> @location(0) vec4f { return o.color;".padEnd(to - from), from);
  return { "/app_bg.wasm": all };
}

/** How long it is until something is on the screen, drawn by the software GPU with the real shader: on the first visit, and on the next. */
async function shows(app, n) {
  const server = await serve(dir(app)), { browser, close } = await launch(), out = {};
  const page = await browser.newPage({ viewport: { width: 1000, height: 720 } }), cdp = await page.context().newCDPSession(page);
  await page.addInitScript((s) => localStorage.setItem("todos", s), todos(n));
  let seen;
  cdp.on("Page.screencastFrame", ({ metadata, data, sessionId }) => { seen.push([metadata.timestamp * 1000, data.length]); cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => {}) });
  for (const visit of ["first", "next", "next", "next"]) {
    await page.goto("about:blank");
    await sleep(400);
    seen = [];
    await cdp.send("Page.startScreencast", { format: "png" });
    await page.goto(server.url);
    await sleep(2000);
    await cdp.send("Page.stopScreencast");
    const from = await page.evaluate(() => performance.timeOrigin), most = Math.max(...seen.map((s) => s[1]));
    (out[`${visit} visit until it shows`] ??= []).push(seen.find((s) => s[0] > from && s[1] > most * 0.6)[0] - from);
  }
  await close();
  server.close();
  return out;
}

async function measure(app, n) {
  const server = await serve(dir(app), app === "oi" ? light() : {});
  const { browser, close } = await launch(["--js-flags=--expose-gc"]);
  const page = await browser.newPage({ viewport: { width: 1000, height: 720 } });
  page.setDefaultTimeout(5000);
  const session = await browser.newBrowserCDPSession();
  // What each thread of the page's process has run for, in ms. That's script, style, layout, working out what to draw, and our worker.
  // Drawing itself is in the GPU process for all of them, and isn't counted: there's no GPU here, and how long it takes to pretend says nothing.
  const threads = async () => {
    const all = new Map();
    for (const { id } of (await session.send("SystemInfo.getProcessInfo")).processInfo.filter((p) => p.type === "renderer")) for (const t of readdirSync(`/proc/${id}/task`)) try {
      all.set(t, Number(readFileSync(`/proc/${id}/task/${t}/schedstat`, "utf8").split(" ")[0]) / 1e6);
    } catch { /* It ended meanwhile. */ }
    return all;
  };
  const took = async (act, rest) => {
    const from = await threads();
    await act();
    await sleep(rest);
    return [...(await threads())].reduce((sum, [t, ms]) => sum + ms - (from.get(t) ?? 0), 0);
  };
  await page.addInitScript((s) => localStorage.setItem("todos", s), todos(n));

  const out = {};
  for (let i = 0; i < 4; i++) {
    await page.goto("about:blank");
    // The one before is still being cleared away.
    await sleep(400);
    (out[i ? "next visit" : "first visit"] ??= []).push(await took(() => page.goto(server.url), 2000));
  }
  const op = async (name, turns, act, rest = 350) => {
    out[name] = [];
    for (let i = 0; i < turns; i++) {
      await sleep(60);
      out[name].push(await took(() => act(i), rest));
    }
  };
  // Ours has nothing on the page to look for, so it's asked where things are, in units of 4 pixels.
  const find = async (role, name) => {
    if (app !== "oi") return (role === "text" ? page.getByText(name, { exact: true }).first() : page.getByRole(role, { name, exact: true })).boundingBox();
    const line = (await page.evaluate(() => window.oi("see"))).split("\n").find((l) => l.toLowerCase().includes(` ${role} "${name.toLowerCase()}" at `));
    const [x, y, width, height] = line.match(/ at (\S+),(\S+) ([\d.]+)x([\d.]+)/).slice(1).map((n) => n * 4);
    return { x, y, width, height };
  };
  const at = (b) => [b.x + b.width / 2, b.y + b.height / 2];
  const spot = (b) => () => page.mouse.click(...at(b));

  await page.keyboard.type("x");
  await op("blink the caret for 2.5 s", 2, async () => {}, 2500);
  await op("type a letter", 7, () => page.keyboard.press("a"));
  await op("add a todo", 5, async (i) => { await page.keyboard.type("b"); await page.keyboard.press("Enter") });
  await op("toggle one", 6, spot(await find("checkbox", "Todo number 1")));
  // While some are done and others aren't, or there'd be nothing to change.
  let turn = 0;
  await op("switch filter", 4, async () => { await page.evaluate((h) => { location.hash = h }, turn++ % 2 ? "#/" : "#/active") });
  const all = app === "oi" ? await find("button", "Mark all as complete") : await page.locator("label[for=toggle-all]").boundingBox();
  await op("toggle all", 4, spot(all));
  // The DOM apps' stylesheet only shows this button while its row is hovered.
  await page.mouse.move(...at(await find("text", "Todo number 2")));
  const bin = at(await find("button", "Delete Todo number 2"));
  await op("delete one", 5, async () => { await page.mouse.move(...bin); await page.mouse.click(...bin) });
  await page.mouse.move(500, 400);
  await op("turn the wheel 30 times", 3, async (i) => { for (let k = 0; k < 30; k++) { await page.mouse.wheel(0, i % 2 ? -60 : 60); await sleep(8) } });

  await page.evaluate(() => { gc(); gc() });
  await sleep(300);
  const wasm = await page.evaluate(() => window.oi?.("stats")).then((s) => Number(s?.match(/(\d+) KiB/)?.[1] ?? 0) / 1024);
  const { processInfo } = await session.send("SystemInfo.getProcessInfo");
  const priv = (id) => Number(readFileSync(`/proc/${id}/smaps_rollup`, "utf8").match(/Private_Dirty:\s+(\d+)/)[1]) / 1024;
  out["wasm memory MB"] = [wasm];
  out["page process MB"] = [Math.max(...processInfo.filter((p) => p.type === "renderer").map((p) => priv(p.id)))];
  out["GPU process MB"] = [priv(processInfo.find((p) => p.type === "GPU").id)];
  await close();
  server.close();
  return out;
}

async function weigh(app) {
  let raw = 0, gz = 0;
  // What it takes to start. Fonts, pictures and the shaper come later, if at all.
  for (const f of (await readdir(dir(app), { withFileTypes: true })).filter((f) => f.isFile() && f.name !== "shaper.wasm").map((f) => f.name)) { const b = readFileSync(`${dir(app)}/${f}`); raw += b.length; gz += gzipSync(b, { level: 9 }).length }
  return [Math.round(raw / 1024), Math.round(gz / 1024)];
}

for (const a of apps) { const [raw, gz] = await weigh(a); console.log(`${a}: ${raw} KiB, ${gz} KiB gzipped`) }
// The median, and from the least to the most.
const says = (v) => (v.some(Number.isNaN) ? "–" : `${median(v).toFixed(1)} (${Math.min(...v).toFixed(0)}–${Math.max(...v).toFixed(0)})`);
for (const n of rows) {
  const got = apps.map(() => ({}));
  // One at a time, so they never compete for the processor, and each three times, as a browser may have a bad day.
  for (let i = 0; i < 3; i++) for (const [a, all] of apps.map((a, i) => [a, got[i]])) for (const [k, v] of Object.entries({ ...(await shows(a, n)), ...(await measure(a, n)) })) (all[k] ??= []).push(...v);
  console.log(`\n| ${n} todos | ${apps.join(" | ")} |\n|---|${apps.map(() => "---:|").join("")}`);
  for (const k of Object.keys(got[0])) console.log(`| ${k} | ${got.map((g) => says(g[k])).join(" | ")} |`);
}
process.exit(0);
