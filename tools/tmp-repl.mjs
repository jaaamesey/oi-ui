// Serves a built example and drives it in headless Chromium with software WebGPU.
// Checks what headless Rust can't: real text input, focus, the accessibility mirror and the canvas itself.
// Usage: node tools/browser.mjs [outdir] [url]
import { existsSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import assert from "node:assert/strict";
import { launch, serve } from "./serve.mjs";

const out = process.argv[2] ?? "shots";
await mkdir(out, { recursive: true });
const server = await serve("dist");
const url = process.argv[3] ?? `${server.url}todomvc/`;
const gallery = process.argv[3] ? `${url}gallery/` : `${server.url}gallery/`;
const { browser, close } = await launch();
const seen = new Set();

// The page's mirror catches up once things stop moving, so this waits for it.
async function until(check, what) {
  for (let i = 0; i < 120; i++) { if (await check()) return; await new Promise((ok) => setTimeout(ok, 25)) }
  assert.fail(what);
}
const click_ = (page, at) => page.mouse.click(...at);
const count = (l, n) => until(async () => (await l.count()) === n, `expected ${n} of ${l}`);

// A canvas can be blank while everything around it works, so every picture must differ from the last.
async function shot(page, name) {
  await page.waitForTimeout(350);
  const png = await page.screenshot({ path: `${out}/${name}.png` });
  const key = png.toString("base64");
  assert(!seen.has(key), `${name} looks the same as an earlier picture`);
  assert(await page.evaluate(async (src) => {
    const i = new Image(); i.src = "data:image/png;base64," + src; await i.decode();
    const x = new OffscreenCanvas(i.width, i.height).getContext("2d"); x.drawImage(i, 0, 0);
    return new Set(new Uint32Array(x.getImageData(0, 0, i.width, i.height).data.buffer)).size > 20;
  }, key), `${name} is blank`);
  seen.add(key);
}

async function open(options, at = url, ready = "TextField", prepare = () => {}) {
  const page = await (await browser.newContext(options)).newPage();
  await prepare(page);
  await page.addInitScript(() => {
    const focus = HTMLElement.prototype.focus;
    window.focused = 0;
    HTMLElement.prototype.focus = function (o) { window.focused++; focus.call(this, o) };
  });
  page.on("console", (m) => { if (["error", "warning"].includes(m.type())) console.log(`[${m.type()}]`, m.text()) });
  page.on("pageerror", (e) => console.log("[pageerror]", e.message));
  await page.goto(at);
  await page.waitForFunction((w) => window.oi?.("see").includes(w), ready, { timeout: 20000 });
  const centre = async (l) => { const b = await l.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2] };
  return { page, centre, see: () => page.evaluate(() => window.oi("see")) };
}

try {
  // The REPL, with stand-ins for the compiler and for what it makes. Not everything that's tested has one yet.
  if (process.argv[3] || !existsSync("dist/repl")) console.log("no REPL here, so not testing it");
  else for (const small of [true]) {
    const stub = async (page) => {
      await page.route("**/compiler.js", (r) => r.fulfill({ contentType: "text/javascript", body: `export async function compile(source, tell) {
        tell({ stage: "Fetching", done: 1, total: 2 });
        await new Promise((ok) => setTimeout(ok, 100));
        if (source.includes("oops")) return { errors: [{ line: 2, col: 1, endLine: 2, endCol: 5, level: "error", message: "no such thing" }] };
        return { wasm: new TextEncoder().encode(source.slice(0, 40)) };
      }` }));
      await page.route("**/preview.html", (r) => r.fulfill({ contentType: "text/html", body: `<body style="background:#def">nothing<script>
        let runs = 0;
        addEventListener("message", (e) => { document.body.textContent = ++runs + ": " + new TextDecoder().decode(e.data.wasm); e.source.postMessage({ running: true }, "*") });
        setTimeout(() => parent.postMessage({ ready: true }, "*"), 200)</script>` }));
    };
    const { page, centre } = await open(small ? { viewport: { width: 390, height: 780 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true } : { viewport: { width: 1200, height: 800 }, deviceScaleFactor: 2 }, `${server.url}repl/`, "Your code", stub);
    const press = async (l) => small ? page.touchscreen.tap(...(await centre(l))) : click_(page, await centre(l));
    const code = page.getByRole("textbox", { name: "Your code" }), hole = page.locator("#preview");
    const shows = (t) => until(async () => (await page.frameLocator("#preview").locator("body").textContent()).includes(t), `the preview shows ${t}`);
    await shows("1: use oi_ui");
    if (small) { assert(!(await hole.isVisible()), "the code covers a phone"); await press(page.getByRole("radio", { name: "Preview" })) }
    await until(() => hole.isVisible(), "the preview is there");
    const [at, want] = [await hole.boundingBox(), await page.evaluate(() => [innerWidth, innerHeight])];
    assert(at.width > want[0] * 0.4 && at.x + at.width <= want[0] && at.y + at.height <= want[1], JSON.stringify(at));
    await shot(page, small ? "repl-phone-preview" : "repl");
    if (small) await press(page.getByRole("radio", { name: "Code" }));
    await press(code);
    await until(() => code.evaluate((e) => e === document.activeElement), "the code has focus");
    // The invisible field lies exactly over what's drawn, so the browser's caret goes where ours does.
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("fn a() {");
    await page.keyboard.press("Enter");
    await page.keyboard.type("oops");
    await until(async () => (await code.inputValue()) === "fn a() {\n    oops", "Enter indents");
    if (small) { await press(page.getByRole("button", { name: "&", exact: true })); await until(async () => (await code.inputValue()).endsWith("oops&"), "keys on the screen type"); assert(await code.evaluate((e) => e === document.activeElement), "and leave the keyboard up") }
    await shot(page, small ? "repl-phone-typing" : "repl-typing");
    await press(page.getByRole("button", { name: "Run" }));
    const issue = page.getByRole("button", { name: "Line 2: no such thing" });
    await count(issue, 1);
    await shot(page, small ? "repl-phone-problem" : "repl-problem");
    await press(issue);
    await until(() => code.evaluate((e) => e.selectionStart === 9), "a problem leads to its place");
    await page.keyboard.press("ControlOrMeta+z");
    await until(async () => !(await code.inputValue()).endsWith(small ? "&" : "oops"), "undo");
    await press(page.getByRole("button", { name: "Copy a link" }));
    await until(async () => (await page.evaluate(() => location.hash)).startsWith("#code="), "the link is in the address");
    // Every run gets a page of its own, in the same place, since a program can't be unloaded.
    await page.evaluate(() => { window.ev = []; for (const t of ["pointerdown","touchstart","touchend","click","focusin","focusout","blur"]) addEventListener(t, (e) => ev.push([Math.round(performance.now()), t, e.target.tagName ?? "WIN", e.target.getAttribute?.("aria-label"), e.touches?.[0] && [Math.round(e.touches[0].clientX), Math.round(e.touches[0].clientY)].join()].join(" ")), true) });
   for (const next of Array.from({ length: 14 }, (_, i) => "fn n" + i + "() {}")) {
      // The preview goes a frame after the tap, sooner than a finger could be back.
      if (small) { await press(page.getByRole("radio", { name: "Code" })); await until(async () => !(await hole.isVisible()), "the preview makes way") }
      await page.evaluate(() => { ev.length = 0 }); await press(code); await page.waitForTimeout(400);
      if (!(await code.evaluate((e) => e === document.activeElement))) { console.log(next, "NOT FOCUSED", (await page.evaluate(() => ev)).join("\n"), (await page.evaluate(()=>window.oi("see"))).match(/TextField.*?x\d+/)[0], await code.boundingBox()); throw 1 }
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type(next);
      await press(page.getByRole("button", { name: "Run" }));
      await until(() => hole.isVisible(), "a run shows the preview");
      await shows("1: " + next);
      assert.deepEqual(await hole.boundingBox(), at);
    }
    if (small) await press(page.getByRole("radio", { name: "Code" }));
    const typed = await code.inputValue();
    await page.reload();
    await page.waitForFunction(() => window.oi?.("see").includes("Your code"));
    await until(async () => (await code.inputValue()) === typed, "a reload keeps the code");
    await page.close();
  }

console.log("fine")} finally { await close(); server.close() }
