// Serves a built example and drives it in headless Chromium with software WebGPU.
// Needs dist/todomvc, dist/gallery and dist/components.
// Checks what headless Rust can't: real text input, focus, the accessibility mirror and the canvas itself.
// Usage: node tools/browser.mjs [outdir] [url, or - for what's in dist] [parts, such as todos,phone]
import { existsSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import assert from "node:assert/strict";
import { launch, serve, shows } from "./serve.mjs";

const out = process.argv[2] ?? "shots";
await mkdir(out, { recursive: true });
const server = await serve("dist");
const elsewhere = process.argv[3] === "-" ? undefined : process.argv[3], url = elsewhere ?? `${server.url}todomvc/`;
const gallery = elsewhere ? `${url}gallery/` : `${server.url}gallery/`;
const { browser, close } = await launch();
const seen = new Set();

// The page's mirror catches up once things stop moving, so this waits for it.
// How long that takes is up to the machine: on a busy one the REPL has needed 11 seconds to run something. The limit is only for what never comes.
async function until(check, what) {
  const end = Date.now() + (process.env.PATIENCE ?? 60) * 1000;
  while (Date.now() < end) { if (await check()) return; await new Promise((ok) => setTimeout(ok, 25)) }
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

/** Notes what an app draws with, in the worker where it does. */
function watch() {
  const shown = new Set();
  // Anything compiled once the app is there holds up a frame, such as one in the middle of a scroll.
  self.compiled = [];
  for (const what of ["createRenderPipeline", "createShaderModule"]) {
    const make = GPUDevice.prototype[what];
    GPUDevice.prototype[what] = function (d) { self.compiled.push([what, shown.size > 0]); return make.call(this, d) };
  }
  // Making one isn't enough: some of it may be left for the first draw. So what counts is what each device had drawn with, and
  // was done with, by its first frame. `cold` is what it hadn't, and a list for each device.
  const after = (of, name, then) => { const f = of.prototype[name]; of.prototype[name] = function (...a) { const r = f.apply(this, a); then.call(this, r, ...a); return r } };
  const made = new Map(), drawn = new Set(), done = new Set(), devices = new Map();
  let using;
  self.cold = [];
  after(GPUDevice, "createRenderPipeline", function (pipeline, how) { made.set(pipeline, [this, how.fragment.entryPoint]) });
  after(GPURenderPassEncoder, "setPipeline", (_, pipeline) => using = pipeline);
  after(GPURenderPassEncoder, "draw", () => drawn.add(using));
  after(GPUQueue, "copyExternalImageToTexture", function () { drawn.add(this) });
  after(GPUQueue, "onSubmittedWorkDone", (promise) => { const all = [...drawn]; promise.then(() => all.forEach((p) => done.add(p))) });
  after(GPUCanvasContext, "configure", function (_, { device }) { devices.set(this, device) });
  after(GPUCanvasContext, "getCurrentTexture", function () {
    const device = devices.get(this);
    if (shown.has(device)) return;
    shown.add(device);
    const cold = [...made].filter(([p, [of]]) => of === device && !done.has(p)).map(([, [, name]]) => name);
    self.cold.push(done.has(device.queue) ? cold : [...cold, "a picture"]);
  });
}
const drawing = (page) => page.workers()[0];
// The one the REPL's preview runs in, among all those it compiles with.
const preview = (page) => page.workers().find((w) => w.url().startsWith("data:"));

// Keeps it from doing anything else for so long.
const spin = (ms) => { const t = performance.now(); while (performance.now() - t < ms); };
const stall = (worker, ms) => worker.evaluate(spin, ms);
// Has the app's worker, whose script is made up by the page, run something before or after the rest of it.
const within = (page, before, after) => page.addInitScript(([before, after]) => {
  const Plain = Blob;
  window.Blob = class extends Plain { constructor(parts, how) { super(how?.type === "text/javascript" ? [before, ...parts, after] : parts, how) } };
}, [before, after]);
// The app only sends what changed, which has to add up to what it draws when it starts over. Nothing may move meanwhile, and carets blink.
async function addsUp(page) {
  const look = async () => (await page.waitForTimeout(700), (await page.screenshot()).toString("base64"));
  assert(await drawing(page).evaluate(() => self.compiled.length > 0 && self.compiled.every(([, late]) => !late)), "shaders are only compiled at boot");
  assert(await drawing(page).evaluate(() => self.cold.every((late) => !late.length)), "everything has been drawn with before the first frame");
  const devices = () => drawing(page).evaluate(() => self.cold.length);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.mouse.move(0, 0);
  await page.evaluate(() => document.activeElement.blur());
  const was = await look(), before = await devices();
  await page.evaluate(() => window.oi("lose"));
  await until(async () => (await devices()) === before + 1, "another graphics device takes the place of one that's lost");
  const off = await page.evaluate(async (all) => {
    const [a, b] = await Promise.all(all.map(async (png) => {
      const i = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob()), on = new OffscreenCanvas(i.width, i.height).getContext("2d");
      on.drawImage(i, 0, 0);
      return on.getImageData(0, 0, i.width, i.height).data;
    }));
    return a.reduce((most, v, i) => Math.max(most, Math.abs(v - b[i])), 0);
  }, [was, await look()]);
  assert(off <= 2, `what was drawn in parts is ${off} off from what's drawn at once`);
  await page.emulateMedia({ reducedMotion: null });
  // That one had to compile them again, as it should.
  await drawing(page).evaluate(() => { for (const one of self.compiled) one[1] = false });
}

async function open(options, at = url, ready = "TextField", mirrored = true) {
  const page = await (await browser.newContext(options)).newPage();
  await page.addInitScript(() => {
    const focus = HTMLElement.prototype.focus;
    window.focused = 0;
    HTMLElement.prototype.focus = function (o) { window.focused++; focus.call(this, o) };
  });
  await within(page, "", `(${watch})()`);
  page.on("console", (m) => { if (["error", "warning"].includes(m.type())) console.log(`[${m.type()}]`, m.text()) });
  page.on("pageerror", (e) => console.log("[pageerror]", e.message));
  await page.goto(at);
  await shows(page, ready);
  if (mirrored) await page.evaluate(() => window.oi("mirror on"));
  // Looked at last, once everything in it has been on screen.
  const close = page.close.bind(page);
  page.close = async () => {
    await addsUp(page);
    await close();
  };
  const centre = async (l) => { const b = await l.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2] };
  return { page, centre, see: () => page.evaluate(() => window.oi("see")) };
}

const parts = {
  async todos() {
    const { page, centre, see } = await open({ viewport: { width: 1000, height: 720 }, deviceScaleFactor: 2 });
    const field = page.getByRole("textbox", { name: "What needs to be done?" });
    const click = async (l) => page.mouse.click(...(await centre(l)));
    // `dblclick` sends everything at once, so what's there has to have been drawn first: until then a press can only find what was there before.
    const twice = async (l) => { await until(() => page.evaluate(async () => await window.oi("still") === "yes"), "it's all drawn"); await page.mouse.dblclick(...(await centre(l))) };
    await shot(page, "web-empty");
    assert(await field.evaluate((e) => e === document.activeElement), "the new-todo field starts focused");
    for (const t of ["Buy milk", "Walk the dog", "Ring Åsa — café at 3 🎉"]) { await page.keyboard.type(t); await page.keyboard.press("Enter") }
    await count(page.getByRole("checkbox"), 3);
    assert.equal(await field.inputValue(), "");

    await click(page.getByRole("checkbox", { name: "Buy milk" }));
    await until(async () => (await page.getByRole("checkbox", { name: "Buy milk" }).getAttribute("aria-checked")) === "true", "ticked");
    assert.match(await see(), /2 items left/);
    await shot(page, "web-list");

    const edit = page.getByRole("textbox", { name: "Edit todo" });
    // Phones and screen readers move focus themselves, and what's in the next field stays out of the last.
    for (const next of ["Later", ""]) {
      await field.fill(next);
      await twice(page.getByText("Walk the dog", { exact: true }));
      await count(edit, 1);
      await field.evaluate((e) => e.focus());
      await count(edit, 0);
      await count(page.getByText("Walk the dog", { exact: true }), 1);
      assert.equal(await field.inputValue(), next);
    }
    await twice(page.getByText("Walk the dog", { exact: true }));
    assert(await edit.evaluate((e) => e === document.activeElement), "double-click opens a focused editor");
    // The browser tells of a selection later than it makes it, and a frame in between mustn't undo it.
    assert.deepEqual(await edit.evaluate((e) => {
      e.select();
      document.getElementById("oi-pad").dispatchEvent(new PointerEvent("pointermove", { clientX: 5, clientY: 5, bubbles: true }));
      window.dispatchEvent(new Event("resize"));
      return new Promise((ok) => requestAnimationFrame(() => ok([e.selectionStart, e.selectionEnd])));
    }), [0, 12], "a selection stays");
    // But what's pressed after it counts for more.
    assert.deepEqual(await edit.evaluate((e) => {
      e.setSelectionRange(12, 12);
      return new Promise((ok) => setTimeout(() => {
        e.select();
        const { right, top, height } = e.getBoundingClientRect(), at = { clientX: right - 2, clientY: top + height / 2, bubbles: true, pointerId: 1, isPrimary: true, pointerType: "mouse" };
        for (const [what, buttons] of [["pointerdown", 1], ["pointerup", 0]]) document.getElementById("oi-pad").dispatchEvent(new PointerEvent(what, { ...at, buttons }));
        setTimeout(() => ok([e.selectionStart, e.selectionEnd]), 200);
      }, 200));
    }), [12, 12], "a press after it takes it away");
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("Walk both dogs");
    await shot(page, "web-edit");
    await page.keyboard.press("Enter");
    await count(page.getByText("Walk both dogs", { exact: true }), 1);

    await click(page.getByRole("button", { name: "Completed", exact: true }));
    await until(async () => (await page.evaluate(() => location.hash)) === "#/completed", "the address follows the filter");
    await count(page.getByRole("checkbox"), 1);
    await page.goBack();
    await count(page.getByRole("checkbox"), 3);

    await page.keyboard.press("Tab");
    await shot(page, "web-focus");
    // A trackpad moves the list by exactly what the browser says, glide and all, and stops at the edges.
    // Asked of the app itself: the mirror may lag while things move.
    await addsUp(page);
    // A canvas that the browser has lost comes back empty.
    await page.evaluate(() => {
      const canvas = document.querySelector("canvas");
      canvas.getContext("2d").fillRect(0, 0, 9999, 9999);
      canvas.dispatchEvent(new Event("contextrestored"));
    });
    await addsUp(page);
    await page.setViewportSize({ width: 1000, height: 300 });
    await page.waitForTimeout(300);
    const path = await page.evaluate(async () => {
      const under = document.elementFromPoint(500, 200), top = async () => Number((await window.oi("see")).match(/"todos" at -?[\d.]+,(-?[\d.]+)/)[1]);
      const push = async (deltaY) => {
        const e = new WheelEvent("wheel", { deltaY, clientX: 500, clientY: 200, bubbles: true, cancelable: true });
        under.dispatchEvent(e);
        return [await top(), e.defaultPrevented];
      };
      await push(-5000);
      const home = await top(), moves = [4, 12, 25, 18, 9, 3, 1, -8, -30, -60, -20];
      let at = 0;
      const steps = [];
      for (const dy of moves) { at = Math.max(at + dy / 4, 0); steps.push([home - at, ...await push(dy)]) }
      const rest = await top();
      await new Promise((ok) => setTimeout(ok, 500));
      return { steps, settled: (await top()) === rest && rest === home };
    });
    assert(path.steps.every(([want, got, ours]) => Math.abs(want - got) < 0.011 && ours) && path.settled, JSON.stringify(path));
    await addsUp(page);
    await page.setViewportSize({ width: 1000, height: 720 });
    // Assistive tech clicks the mirror directly.
    await page.getByRole("button", { name: "Clear completed" }).evaluate((e) => e.click());
    await count(page.getByRole("checkbox"), 2);
    await page.reload();
    await shows(page, "Walk both dogs");
    await shot(page, "web-refreshed");
    // A page lets its graphics go as it leaves, and gets them back if it's returned to.
    await page.evaluate(() => { dispatchEvent(new Event("pagehide")); dispatchEvent(new Event("pageshow")) });
    await until(() => drawing(page).evaluate(() => self.cold.length === 2), "it draws on another device");
    await page.keyboard.type("Back again");
    await shot(page, "web-returned");
    assert.deepEqual(await drawing(page).evaluate(() => self.cold), [[], []], "and before the first one on a device that takes the place of another");
    // A refresh can break off the first fetch of the app, so it tries again.
    let broken = 0;
    await page.route("**/app_bg.wasm", (r) => broken++ ? r.continue() : r.abort());
    await page.reload();
    await shows(page, "Walk both dogs");
    assert.equal(broken, 2);
    await page.unroute("**/app_bg.wasm");
  },
  async pictures() {
    // Pictures: all three kinds, seen by the page's own eyes.
    const pictures = await open({ viewport: { width: 900, height: 1100 }, deviceScaleFactor: 1 }, gallery, "Pictures");
    await until(async () => /([7-9]|\d\d) pictures, 0 on/.test(await pictures.page.evaluate(() => window.oi("stats"))), "every picture arrives");
    await shot(pictures.page, "web-pictures");
    const at = async (x, y) => pictures.page.evaluate(async ([src, x, y]) => {
      const i = new Image(); i.src = "data:image/png;base64," + src; await i.decode();
      const c = new OffscreenCanvas(i.width, i.height).getContext("2d"); c.drawImage(i, 0, 0);
      return [...c.getImageData(x, y, 1, 1).data];
    }, [(await pictures.page.screenshot()).toString("base64"), x, y]);
    const close_ = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < 24);
    const picture = async (name) => pictures.page.getByRole("img", { name, exact: true }).boundingBox();
    const dawn = await picture("Dawn");
    assert(close_(await at(dawn.x + dawn.width * 0.694, dawn.y + dawn.height * 0.467), [255, 250, 235, 255]), "the JPEG's sun is where it should be");
    const compass = await picture("A compass");
    assert(close_(await at(compass.x + compass.width / 2, compass.y + compass.height / 2), [255, 255, 255, 255]), "the SVG's hub is white");
    await pictures.page.close();
  },
  async components() {
    // Everything there is to draw with is on one page, from glass to masks. None of it may have to be compiled on the way down.
    if (!elsewhere) {
      const { page, centre, see } = await open({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2 }, `${server.url}components/`, "Components");
      await page.mouse.move(195, 400);
      for (let i = 0; i < 24; i++) { await page.mouse.wheel(0, 500); await page.waitForTimeout(60) }
      await shot(page, "web-components");
      // The app scrolls this by itself, so most of each picture is one that was moved.
      await addsUp(page);
      // What a panic takes with it on the web, where it stops WebAssembly for real: only what's in the nearest `failed`.
      await page.mouse.wheel(0, 9999);
      await page.evaluate(() => window.oi("mirror on"));
      const next = page.getByRole("button", { name: "Next stop" }), again = page.getByRole("button", { name: "Start over" });
      // `see` is ahead of the picture, and what's on the page for screen readers is behind it. Something that has just moved is only
      // pressed where it is once both have caught up.
      const press = async (l) => {
        await page.evaluate(async () => { for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame); await window.oi("mirror on") });
        await click_(page, await centre(l));
      };
      for (let i = 0; i < 3; i++) {
        for (let stop = 2; stop < 5; stop++) { await press(next); await until(async () => (await see()).includes(`Stop ${stop}`), "the next stop shows") }
        await press(next);
        await until(async () => (await see()).includes("index out of bounds"), "it says why it broke");
        await until(async () => (await next.count()) === 0, "what broke is gone");
        assert((await see()).includes("Breaking"), "what's around it isn't");
        await press(again);
        await until(async () => (await see()).includes("Stop 1"), "it starts over");
      }
      // Work that's awaited may have let go of things before it broke, so nothing may do that again. Starting over only sends that again.
      let broke = 0;
      page.on("console", (m) => broke += m.text().includes("index out of bounds"));
      await press(page.getByRole("button", { name: "Where does it end?" }));
      for (let i = 1; i <= 20; i++) {
        await until(async () => broke === i && (await again.count()) === 1, "it says that it broke");
        await press(again);
      }
      assert((await see()).includes("Stop 1"), "the rest is still there");
      await page.close();
    }
  },
  async repl() {
    // The REPL, with stand-ins for the compiler and for what it makes. Not everything that's tested has one yet.
    if (elsewhere || !existsSync("dist/repl")) console.log("no REPL here, so not testing it");
    else for (const small of [false, true]) {
      // From the server, as neither the service worker nor the sandboxed frame lets the test step in.
      const fake = await serve("dist", {
        "/repl/compiler.js": `export async function compile(source, tell) {
          tell({ stage: "Fetching", done: 1, total: 2 });
          await new Promise((ok) => setTimeout(ok, 100));
          if (source.includes("oops")) return { errors: [{ line: 2, col: 5, endLine: 2, endCol: 9, level: "error", message: "no such thing" }] };
          return { wasm: new TextEncoder().encode(source.slice(0, 40)) };
        }
        export async function check(source) {
          if (source.includes("oops")) return { errors: [{ line: 2, col: 5, endLine: 2, endCol: 9, level: "error", message: "no such thing" }], names: [] };
          return { errors: [], names: [{ line: 1, col: 1, endLine: 1, endCol: 3, title: "fn a()", docs: "", from: "line 1" }] };
        }`,
        "/repl/preview.js": `
          let runs = 0;
          document.body.style.background = "#def"; document.body.textContent = "nothing";
          addEventListener("message", (e) => { document.body.textContent = ++runs + ": " + new TextDecoder().decode(e.data.wasm); parent.postMessage({ running: true }, "*") });
          setTimeout(() => parent.postMessage({ ready: true }, "*"), 200)`,
      });
      const { page, centre } = await open(small ? { viewport: { width: 390, height: 780 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true } : { viewport: { width: 1200, height: 800 }, deviceScaleFactor: 2 }, `${fake.url}repl/`, "Code editor");
      const press = async (l) => small ? page.touchscreen.tap(...(await centre(l))) : click_(page, await centre(l));
      const code = page.getByRole("textbox", { name: "Code editor" }), hole = page.locator("#preview");
      // For a few frames more a slow browser still gives the preview its touches, so this may take another tap.
      const toCode = async () => { await press(page.getByRole("radio", { name: "Code" })); await until(async () => !(await hole.isVisible()), "the preview makes way") };
      const toField = () => until(async () => { await press(code); await page.waitForTimeout(50); return code.evaluate((e) => e === document.activeElement) }, "the code has focus");
      const previews = (t) => until(async () => (await page.frameLocator("#preview").locator("body").textContent()).includes(t), `the preview shows ${t}`);
      await previews("1: use oi_ui");
      if (small) { assert(!(await hole.isVisible()), "the code covers a phone"); await press(page.getByRole("radio", { name: "Preview" })) }
      await until(() => hole.isVisible(), "the preview is there");
      const [at, want] = [await hole.boundingBox(), await page.evaluate(() => [innerWidth, innerHeight])];
      assert(at.width > want[0] * 0.4 && at.x + at.width <= want[0] && at.y + at.height <= want[1], JSON.stringify(at));
      await shot(page, small ? "repl-phone-preview" : "repl");
      if (small) await toCode();
      await toField();
      // The invisible field lies exactly over what's drawn, so the browser's caret goes where ours does.
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type("fn a() {");
      await page.keyboard.press("Enter");
      // Typed on before the app has made anything of Enter, it ends up the same, but is taken back in the order it got there.
      if (!small) await until(async () => (await code.inputValue()) === "fn a() {\n    ", "a new line");
      await page.keyboard.type("oops");
      await until(async () => (await code.inputValue()) === "fn a() {\n    oops", "Enter indents");
      if (small) { await press(page.getByRole("button", { name: "&", exact: true })); await until(async () => (await code.inputValue()).endsWith("oops&"), "keys on the screen type"); assert(await code.evaluate((e) => e === document.activeElement), "and leave the keyboard up") }
      await shot(page, small ? "repl-phone-typing" : "repl-typing");
      const issue = page.getByRole("button", { name: "Line 2: no such thing" });
      await count(issue, 1);
      await press(page.getByRole("button", { name: "Run" }));
      await count(issue, 1);
      await shot(page, small ? "repl-phone-problem" : "repl-problem");
      await press(issue);
      await until(() => code.evaluate((e) => e.selectionStart === 13), "a problem leads to its place");
      await page.keyboard.press("ControlOrMeta+z");
      await until(async () => !(await code.inputValue()).endsWith(small ? "&" : "oops"), "undo");
      await press(page.getByRole("button", { name: "Copy link" }));
      await until(async () => (await page.evaluate(() => location.hash)).startsWith("#code="), "the link is in the address");
      // Every run gets a page of its own, in the same place, since a program can't be unloaded.
      for (const next of ["fn first() {}", "fn second() {}"]) {
        if (small) await toCode();
        await toField();
        await page.keyboard.press("ControlOrMeta+a");
        await page.keyboard.type(next);
        await press(page.getByRole("button", { name: "Run" }));
        await until(() => hole.isVisible(), "a run shows the preview");
        await previews("1: " + next);
        assert.deepEqual(await hole.boundingBox(), at);
      }
      if (small) await toCode();
      // Saving tidies, in a step the browser can undo, and the browser doesn't offer to save the page.
      await toField();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText("fn a(){\nb( );\n}\n");
      await page.evaluate(() => addEventListener("keydown", (e) => { if (e.key === "s") setTimeout(() => { window.stopped = e.defaultPrevented }) }));
      await code.press("Control+s");
      await until(async () => (await code.inputValue()) === "fn a() {\n    b( );\n}\n", "saving tidies");
      await until(() => page.evaluate(() => window.stopped), "the page isn't saved");
      await code.press("Control+z");
      await until(async () => (await code.inputValue()) === "fn a(){\nb( );\n}\n", "undo takes that back");
      const typed = await code.inputValue();
      // The app saves it, and that's a moment later.
      await until(() => page.evaluate((t) => Object.values(localStorage).some((v) => v.includes(t)), typed), "it's saved");
      await page.reload();
      await shows(page, "Code editor");
      await until(async () => (await code.inputValue()) === typed, "a reload keeps the code");
      await page.close();
      fake.close();
    }
  },
  async suggestions() {
    // A finger picks what's suggested over a field, which leaves the caret of the field where it's put.
    if (!elsewhere && existsSync("dist/repl/kit/suggest.json")) {
      const { page } = await open({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true }, `${server.url}repl/`, "Code editor");
      const code = page.getByRole("textbox", { name: "Code editor" }), item = (name) => page.evaluate(async (n) => (await window.oi("see")).match(new RegExp(`MenuItem "${n}" at ([\\d.]+),([\\d.]+) ([\\d.]+)x([\\d.]+)`))?.slice(1).map(Number), name);
      await code.focus();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText("ui! {\n    App() =\n        <v");
      await page.keyboard.type(" sty");
      await until(() => item("style"), "it offers style");
      await shot(page, "repl-phone-suggestions");
      const [x, y, w, h] = await item("style");
      await page.touchscreen.tap((x + w / 2) * 4, (y + h / 2) * 4);
      await until(() => item("title"), "it goes on to what style can be");
      assert.equal((await code.inputValue()).split("\n")[2], "        <v style=");
      await page.context().close();
    }
  },
  async live() {
    // And with the real ones: every example runs, and so does something that has yet to be compiled.
    if (!elsewhere && existsSync("dist/repl/kit/kit.json")) {
      const { page } = await open({ viewport: { width: 1200, height: 800 } }, `${server.url}repl/`, "Code editor");
      const says = async (what) => {
        const see = (f) => f.evaluate(() => window.oi?.("see")).catch(() => "");
        const all = async () => (await Promise.all(page.frames().slice(1).map(see))).join("\n");
        try { await until(async () => (await all()).includes(what), `the preview says ${what}`) }
        catch (e) { console.log(`The preview has:\n${(await all()).slice(0, 600)}\nThe REPL has:\n${(await see(page)).slice(-3000)}`); throw e }
      };
      for (const [name, what] of [["Counter", "Double: 0"], ["Todos", "Buy milk"], ["Layout", "Container queries"], ["Motion", "Animate"], ["Words", "Word count"], ["Functions", "Split the bill"], ["Orders", "Order"], ["Deferred", "Line 0"]]) {
        await page.getByRole("radio", { name, exact: true }).click({ force: true });
        await says(what);
      }
      // The handle in the middle goes both ways, over the preview too, which would take the pointer.
      const left = async () => (await page.locator("#preview").boundingBox()).x;
      for (const to of [820, 420]) {
        await page.mouse.move((await left()) - 4, 400);
        await page.mouse.down();
        await page.mouse.move(to, 400, { steps: 10 });
        await page.mouse.up();
        await until(async () => Math.abs((await left()) - 4 - to) < 2, `the middle goes to ${to}`);
      }
      await page.getByRole("textbox", { name: "Code editor" }).focus();
      // The first edit fetches the compiler, to check it. What there is to run can be run all the while.
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText("oops");
      await until(async () => (await page.evaluate(() => window.oi("see"))).includes('Button "Line 1: '), "it's checked");
      assert.match(await page.evaluate(() => window.oi("see")), /Button "Run" at [^\n]*\d$/m);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText('use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! { App() = mut on := true\n <page><switch value={mut on} label="Mine" /><segments names={["One", "Two"]} value="One" label="Which" /></> }\n');
      await page.keyboard.press("ControlOrMeta+Enter");
      await says("Mine");
      // Before anything runs: what's wrong, and then what a name is, by the real compiler.
      const code = page.getByRole("textbox", { name: "Code editor" }), see = () => page.evaluate(() => window.oi("see"));
      const type = async (text) => { await code.focus(); await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.insertText(text) };
      const program = "use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! {\n    App() =\n        mut count := 0\n        <btn onClick={|| count += 1}>\"Pressed {count}\"</>\n}\n";
      await type(program.replace("{count}", "{cuont}"));
      await until(async () => /Line 6: .*cuont/.test(await see()), "it says what's wrong");
      await shot(page, "repl-live-problem");
      // Going back while it's looking at something else doesn't leave it with nothing to say.
      await type(program);
      await page.waitForTimeout(500);
      await page.keyboard.press("ControlOrMeta+z");
      await until(async () => (await code.inputValue()).includes("cuont") && (await see()).includes("Line 6"), "it says it again");
      await type(program);
      await until(async () => !(await see()).includes("Line 6"), "and not any more");
      const field = await code.boundingBox();
      /** On a letter: each is 8.4 wide, and a line 22 high. */
      const point = async (line, col, says) => {
        await until(async () => { await page.mouse.move(field.x + (col - 0.5) * 8.4 + Math.random(), field.y + (line - 0.5) * 22); await page.waitForTimeout(600); return (await see()).includes(says) }, `it says ${says}`);
      };
      await point(6, 26, "mut count: i32");
      await shot(page, "repl-hover");
      await point(6, 10, "A button.");
      // What could be written, while someone does. Each letter by itself, as nothing else counts as typing.
      const offers = async (...names) => until(async () => { const s = await see(); return s.includes('Menu "Suggestions"') && names.every((n) => s.includes(`MenuItem "${n}"`)) }, `it offers ${names}`);
      const none = async () => until(async () => !(await see()).includes('Menu "Suggestions"'), "it offers nothing");
      /** Puts the caret at the end of `text`, by going there. */
      const at = async (text) => { await code.evaluate((e, to) => { e.focus(); e.setSelectionRange(to, to) }, (await code.inputValue()).indexOf(text) + text.length); await page.waitForTimeout(100) };
      const has = async (text) => until(async () => (await code.inputValue()).includes(text), `it has ${text}`);
      await at("<btn ");
      await page.keyboard.type("lo");
      await offers("look");
      await page.keyboard.press("Enter");
      await offers("filled", "soft", "outline");
      await shot(page, "repl-suggestions");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("Tab");
      await has("<btn look=softonClick");
      await none();
      await page.keyboard.type(" ");
      // After a dot it takes the compiler. The arrows go through what's offered, and leave the caret where it is.
      await at("mut count := 0");
      await page.keyboard.press("Enter");
      await page.keyboard.type("more := count.cl");
      await offers("clamp", "clone");
      await page.keyboard.press("Backspace");
      await page.keyboard.press("Backspace");
      await offers("max", "min", "clamp");
      await shot(page, "repl-suggestions-dot");
      await page.keyboard.type("ma");
      await offers("max");
      await page.keyboard.press("ArrowDown");
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("Enter");
      await page.keyboard.type("2");
      await has("more := count.max(2)");
      // Without any, they move the caret as always, and only once.
      await none();
      const before = (await code.evaluate((e) => e.selectionStart));
      await page.keyboard.press("ArrowUp");
      await until(async () => { const to = await code.evaluate((e) => e.value.slice(0, e.selectionStart).split("\n").length); return to === 5 }, `it's one line up from ${before}`);
      await at("more := count.max(2)");
      await page.keyboard.press("Control+Space");
      await offers("count");
      // Escape only closes them.
      await page.keyboard.press("Escape");
      await none();
      assert.equal(await page.evaluate(() => document.activeElement.tagName), "TEXTAREA");
      await page.keyboard.press("Control+Space");
      await offers("count");
      await page.mouse.click(...await page.evaluate(async () => { const [, x, y, w, h] = (await window.oi("see")).match(/MenuItem "count" at ([\d.]+),([\d.]+) ([\d.]+)x([\d.]+)/).map(Number); return [(x + w / 2) * 4, (y + h / 2) * 4] }));
      await has("count.max(2)count");
      await type(program);
      // What each frame of the program draws, and then not any more.
      await page.keyboard.press("ControlOrMeta+Enter");
      await says("Pressed 0");
      const program_ = page.locator("#preview"), pink = async () => page.evaluate(async (src) => {
        const i = new Image(); i.src = "data:image/png;base64," + src; await i.decode();
        const x = new OffscreenCanvas(i.width, i.height).getContext("2d"); x.drawImage(i, 0, 0);
        const d = x.getImageData(0, 0, i.width, i.height).data; let n = 0;
        for (let p = 0; p < d.length; p += 4) if (d[p] > 230 && d[p + 1] < 90 && d[p + 2] > 80 && d[p + 2] < 160) n++;
        return n;
      }, (await program_.screenshot()).toString("base64"));
      assert.equal(await pink(), 0);
      await page.getByRole("button", { name: "Show what's redrawn" }).click({ force: true });
      const frame = await program_.boundingBox();
      await page.mouse.click(frame.x + frame.width / 2, frame.y + 20);
      await says("Pressed 1");
      await until(async () => (await pink()) > 20, "it shows what it drew");
      await shot(page, "repl-changes");
      await page.getByRole("button", { name: "Hide what's redrawn" }).click({ force: true });
      await until(async () => (await pink()) === 0, "and not any more");
      // A field takes what's typed even while something else is being measured again.
      await page.getByRole("textbox", { name: "Code editor" }).focus();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText(`use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! { App() =\n mut n := 0\n mut name := ""\n <v align=start><v w=40 h=20 role=button label="Go" onClick={|| n += 1} /><v w=60 h=20><input value={mut name} label="Name" w=fill h=fill /></><text>"Hi {name}!"</><v h=40 w=fill scroll><v deferred>for i in 0..12000 eager { <text>"line {i} {n} has some words"</> }</></></> }\n`);
      await page.keyboard.press("ControlOrMeta+Enter");
      await says("line 1 0");
      const { x, y } = await page.locator("#preview").boundingBox();
      await page.mouse.click(x + 60, y + 40);
      await page.mouse.click(x + 100, y + 120);
      await page.keyboard.type("cd");
      await says("Hi cd!");
      await says("line 1 1");
      // Boxes that move on after each letter get them all, however fast they come: the page types into the one that had the focus last.
      await page.getByRole("textbox", { name: "Code editor" }).focus();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText(`use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! { App() =\n mut a := ""\n mut b := ""\n mut c := ""\n mut second := false\n mut third := false\n effect(|| if !a.is_empty() { second = true })\n effect(|| if !b.is_empty() { third = true })\n <v align=start><input value={mut a} label="A" w=60 h=10 /><input value={mut b} label="B" focus={mut second} w=60 h=10 /><input value={mut c} label="C" focus={mut third} w=60 h=10 /><text>"Code {a}-{b}-{c}."</></> }\n`);
      await page.keyboard.press("ControlOrMeta+Enter");
      await says("Code --.");
      await page.mouse.click(x + 60, y + 20);
      const inside = page.frames().at(-1);
      await until(() => inside.evaluate(() => document.activeElement.tagName === "INPUT"), "the first box has the focus");
      await page.waitForTimeout(300);
      const busy = stall(preview(page), 500);
      await page.keyboard.type("123");
      await busy;
      await says("Code 1-2-3.");
      // What lies over a list stays where it is and gets its clicks, while the list goes on under it with the app frozen.
      await page.getByRole("textbox", { name: "Code editor" }).focus();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText(`use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! { App() =\n mut n := 0\n mut moves := 0\n mut thrown := false\n mut place := "Oslo"\n <v h=fill w=fill bg=surface><v w=fill h=fill scroll>for i in 0..400 { <v px=4 py=2 w=fill><text>"Row {i}"</></> }</><v pin={(end, end)} pad=4 w=45><btn onClick={|| n += 1}>"Over {n}"</></><v pin={(end, start)} pad=4 w=60><select options={["Lisbon", "Oslo", "Kyoto"]} value={mut place} label="Where" /></><v pin={(start, end)} w=60 h=30 bg=surface onDrag={|d| { moves += 1; if d.done { thrown = d.vx > 20.0 } }}><text>"Moves {moves} {thrown}"</></></> }\n`);
      await page.keyboard.press("ControlOrMeta+Enter");
      await says("Over 0");
      await page.waitForTimeout(1500);
      const top = page.frames().at(-1), box = await page.locator("#preview").boundingBox();
      const where = async (what) => { const [, l, t, w, h] = (await top.evaluate(() => window.oi("see"))).match(new RegExp(`"${what}" at ([-\\d.]+),([-\\d.]+) ([\\d.]+)x([\\d.]+)`)).map(Number); return { x: box.x + l * 4, y: box.y + t * 4, width: w * 4, height: h * 4 }; };
      const button = await where("Over 0"), rows = { x: box.x + 10, y: box.y + 40, width: 120, height: 300 };
      const look = async (clip) => (await page.screenshot({ clip })).toString("base64");
      const still = { ...button, x: button.x + 6, y: button.y + 6, width: button.width - 12, height: button.height - 12 };
      // Right after Playwright has taken a picture, Chromium gives the page around a frame what's meant for the frame, for an event or two.
      const hover = async (x, y) => { for (const by of [3, 2, 1, 0]) { await page.mouse.move(x - by, y); await page.waitForTimeout(60); } };
      const [over, under] = [await look(still), await look(rows)];
      const frozen = stall(preview(page), 4000), from = Date.now();
      await hover(rows.x + 60, rows.y + 100);
      await page.mouse.wheel(0, 170);
      await until(async () => (await look(rows)) !== under, "the list goes on");
      assert.equal(await look(still), over, "the button over it stays");
      await shot(page, "overlaid-frozen");
      await hover(button.x + button.width / 2, button.y + button.height / 2);
      await page.mouse.down();
      await page.mouse.up();
      assert(Date.now() - from < 4000, "the app was frozen all along");
      await frozen;
      await says("Over 1");
      // An app that can't keep up with a pointer goes by where that is by now, and not by all the places it has been.
      const drag = await where("Moves 0 false");
      await hover(drag.x + 20, drag.y + 20);
      await page.mouse.down();
      const slow = stall(preview(page), 1500);
      // From inside the page, so that it's just as fast on any machine.
      await top.evaluate(([x, y]) => {
        const send = (type, x) => document.elementFromPoint(x, y).dispatchEvent(new PointerEvent(type, { pointerId: 1, pointerType: "mouse", isPrimary: true, bubbles: true, clientX: x, clientY: y, buttons: type === "pointerup" ? 0 : 1 }));
        for (let i = 1; i <= 50; i++) { send("pointermove", x + i * 3); const t = performance.now(); while (performance.now() - t < 5); }
        send("pointerup", x + 150);
      }, [drag.x - box.x + 20, drag.y - box.y + 20]);
      await page.mouse.up();
      await slow;
      await page.waitForTimeout(300);
      const moves = Number((await top.evaluate(() => window.oi("see"))).match(/Moves (\d+)/)[1]);
      await says(`Moves ${moves} true`);
      assert(moves > 0 && moves < 10, `it was told of ${moves} moves`);
      const select = await where("Where Oslo");
      await hover(select.x + select.width / 2, select.y + select.height / 2);
      await page.mouse.down();
      await page.mouse.up();
      await says('MenuItem "Kyoto"');
      await shot(page, "overlaid-menu");
      await page.close();
    }
  },
  async unmirrored() {
    // Until it's asked for, the page has nothing of the interface but its text fields, and Tab, Enter and Space work all the same.
    {
      const { page, see } = await open({ viewport: { width: 1000, height: 720 } }, url, "TextField", false);
      const mirrored = () => page.evaluate(() => [...document.querySelectorAll("[data-oi]")].map((e) => e.tagName).join());
      const at = () => page.evaluate(() => document.activeElement.id || document.activeElement.tagName);
      const on = async (what) => until(async () => (await see()).split("\n").some((l) => l.includes(what) && l.endsWith("focused")), `${what} has focus`);
      await until(async () => (await at()) === "INPUT", "the first field has focus");
      for (const t of ["One", "Two"]) { await page.keyboard.type(t); await page.keyboard.press("Enter") }
      await until(async () => (await see()).includes("2 items left"), "typing works");
      assert.equal(await mirrored(), "INPUT");
      for (let i = 0; i < 4 && (await at()) !== "oi-accessibility"; i++) { await page.keyboard.press("Shift+Tab"); await page.waitForTimeout(50) }
      await until(async () => (await at()) === "oi-accessibility", "before the first thing there's the way to turn it on");
      await page.keyboard.press("Tab");
      await on("Mark all as complete");
      await page.keyboard.press("Tab");
      await on("What needs to be done?");
      await page.keyboard.press("Tab");
      await on("Checkbox");
      await page.keyboard.press("Space");
      await until(async () => (await see()).includes("1 item left"), "Space ticks");
      await page.keyboard.press("Enter");
      await until(async () => (await see()).includes("2 items left"), "Enter does too");
      // Tab gets out of the end, rather than going round for good.
      let out = false;
      for (let i = 0; i < 30 && !out; i++) { await page.keyboard.press("Tab"); out = !(await see()).split("\n").some((l) => l.endsWith("focused")) }
      assert(out, "Tab leaves");
      assert.equal(await mirrored(), "INPUT");
      await page.getByRole("button", { name: "Enable accessibility" }).evaluate((e) => e.click());
      await count(page.getByRole("checkbox"), 2);
      await count(page.getByRole("button", { name: "Enable accessibility" }), 0);
      // Whoever needed it doesn't have to look for it again.
      await page.reload();
      await count(page.getByRole("button", { name: "Mark all as complete" }), 1);
      await count(page.getByRole("button", { name: "Enable accessibility" }), 0);
      await page.close();
    }
  },
  async keys() {
    // Keys go to what was pressed last, even with things of the page's own around the app.
    {
      const { page, see } = await open({ viewport: { width: 1000, height: 720 } }, url, "TextField", false);
      const at = () => page.evaluate(() => document.activeElement.id || document.activeElement.tagName);
      const line = async (what) => (await see()).split("\n").find((l) => l.includes(what));
      const on = async (what) => until(async () => (await line(what))?.endsWith("focused"), `${what} has focus`);
      const centre = async (what) => { const [x, y, w, h] = (await line(what)).match(/at (-?[\d.]+),(-?[\d.]+) .*?([\d.]+)[×x]([\d.]+)/).slice(1).map(Number); return [(x + w / 2) * 4, (y + h / 2) * 4] };
      await until(async () => (await at()) === "INPUT", "the first field has focus");
      await page.keyboard.type("One");
      await page.keyboard.press("Enter");
      await page.evaluate(() => {
        for (const [tag, id, css] of [["input", "theirs", "left:0"], ["iframe", "frame", "left:200px"], ["button", "after", "left:600px"]]) {
          const e = document.createElement(tag);
          e.id = id;
          e.style = `position:fixed;top:0;${css};width:150px;height:40px;z-index:2`;
          if (tag === "iframe") e.srcdoc = "<body tabindex=0>hello";
          document.body.append(e);
        }
      });
      const left = async (n) => until(async () => (await see()).includes(`${n} item${n === 1 ? "" : "s"} left`), `${n} left`);
      const box = await centre("Checkbox");
      for (const from of ["#theirs", "#frame"]) {
        await page.click(from);
        await until(async () => (await at()) === from.slice(1), `${from} has focus`);
        await page.mouse.click(...box);
        await left(0);
        await page.keyboard.press("Space");
        await left(1);
      }
      assert.equal(await page.inputValue("#theirs"), "");
      // The key for menus goes to what has focus, rather than to wherever the mouse is.
      await page.evaluate(() => window.addEventListener("keydown", (e) => window.taken = e.defaultPrevented));
      await page.keyboard.press("Shift+F10");
      assert.equal(await page.evaluate(() => window.taken), true);
      // Nor do they go to the button nobody sees.
      await page.evaluate(() => document.querySelector("#oi-accessibility").focus());
      await page.mouse.click(...box);
      await left(0);
      await page.keyboard.press("Space");
      await left(1);
      // From after the app Shift+Tab gets to the last thing in it, and Tab back out.
      await page.focus("#theirs");
      await page.keyboard.press("Shift+Tab");
      await until(async () => (await see()).split("\n").some((l) => l.endsWith("focused")), "it's back in the app");
      const last = (await see()).split("\n").find((l) => l.endsWith("focused"));
      assert(!last.includes("Mark all") && !last.includes("TextField"), last);
      await page.keyboard.press("Tab");
      assert.equal(await at(), "theirs");
      // And the same way back, now that it was Tab that left.
      await page.keyboard.press("Shift+Tab");
      await until(async () => (await see()).split("\n").find((l) => l.endsWith("focused")) === last, "Shift+Tab is back at the last thing");
      await page.keyboard.press("Tab");
      assert(!(await see()).split("\n").some((l) => l.endsWith("focused")), "nothing in the app has it any more");
    // A busy app gets what's typed meanwhile, where it goes by what was pressed before it.
    await page.click("#theirs");
    const field = await centre("TextField");
    const busy = stall(drawing(page), 700);
    await page.mouse.click(...field);
    await page.keyboard.type("Twp");
    await page.keyboard.press("Backspace");
    await page.keyboard.type("o words");
    await page.keyboard.press("Enter");
    await page.keyboard.type("more");
    await busy;
    await until(async () => (await see()).includes('"Two words"') && (await line("TextField")).includes('"more"'), "what was typed is where it should be");
    assert.equal(await page.inputValue("#theirs"), "");
      // So are keys that do something else there, in the order they came in.
      const again = stall(drawing(page), 900);
      await page.keyboard.press("Enter");
      await page.keyboard.type("ab");
      await page.keyboard.press("ArrowLeft");
      await page.keyboard.type("x");
      await page.keyboard.press("Enter");
      await page.keyboard.type("gone");
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type("stays");
      await page.keyboard.press("Home");
      await page.keyboard.press("Delete");
      await page.keyboard.press("Tab");
      await page.keyboard.type("zz");
      await again;
      await until(async () => (await see()).includes('"more"') && (await see()).includes('"axb"') && (await line("TextField")).includes('"tays"'), "every key did what it does, in order");
      assert(!(await line("TextField")).endsWith("focused"), "Tab went on");
      // Into a field by itself, the browser puts the caret at the end, which the app has yet to hear. What's selected and typed there still counts.
      await page.mouse.click(5, 700);
      await until(async () => !(await line("TextField")).endsWith("focused"), "it's left");
      const away = stall(drawing(page), 500);
      await page.waitForTimeout(50);
      await page.mouse.click(5, 700);
      await page.locator("input[data-oi]").first().focus();
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText("tays");
      await away;
      await until(async () => (await line("TextField")).includes('"tays" selection=(4, 4)'), "it's typed over what was selected");
      // What an input method writes goes over what was selected right before, which the page has yet to hear.
      await page.mouse.click(...field);
      const late = stall(drawing(page), 400);
      await page.mouse.click(...field);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.insertText("tays");
      await late;
      await until(async () => (await line("TextField")).includes('"tays"'), "it replaces all of it");
      // With the focus elsewhere the browser has what's in the field, and goes on from there.
      await page.mouse.click(...field);
      await page.keyboard.press("End");
      await page.keyboard.type("!");
      await until(async () => (await line("TextField")).includes('"tays!"'), "and it goes on from there");
      // A busy app has yet to get what was typed last, so undoing that waits for it, and so does what's typed after that.
      await page.mouse.click(...field);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type("abc");
      await until(async () => (await line("TextField")).includes('"abc"'), "the app has it");
      const undone = stall(drawing(page), 600);
      await page.waitForTimeout(100);
      await page.mouse.click(...field);
      await page.keyboard.press("Home");
      await page.keyboard.type("def");
      await page.keyboard.press("ControlOrMeta+z");
      await page.keyboard.type("x");
      await undone;
      await until(async () => (await line("TextField")).includes('"xabc" selection=(1, 1)'), "only what was typed last is undone");
      // The same again in a field that was emptied is as new as the first time.
      const holds = async (what) => until(async () => (await page.locator("input[data-oi]").first().inputValue()) === what, `the field has ${what || "nothing"} in it`);
      await page.mouse.click(...field);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.press("Delete");
      await holds("");
      for (let i = 1; i <= 2; i++) {
        await page.keyboard.type("q");
        await until(async () => (await line("TextField")).includes('"q"'), "the app has it");
        await page.keyboard.press("Enter");
        await until(async () => (await see()).split('Text "q"').length === i + 1, `${i} of them`);
        await holds("");
      }
      // An input method that's interrupted halfway doesn't keep the app from emptying the field later.
      const ime = await page.context().newCDPSession(page);
      await ime.send("Input.imeSetComposition", { text: "ni", selectionStart: 2, selectionEnd: 2 });
      await holds("ni");
      await page.mouse.click(5, 700);
      await until(async () => !(await line("TextField")).endsWith("focused"), "it's left");
      await page.mouse.click(...field);
      await page.keyboard.press("Enter");
      await until(async () => (await see()).includes('Text "ni"'), "it's added");
      await holds("");
      // A busy app says later that Tab left it. Then the next one gets to what comes after.
      await page.evaluate(() => { const e = document.createElement("button"); e.id = "end"; document.body.append(e) });
      for (let i = 0; i < 30 && (await see()).split("\n").some((l) => l.endsWith("focused")); i++) {
        const a = stall(drawing(page), 120);
        await page.keyboard.press("End");
        await page.keyboard.press("Escape");
        await page.mouse.click(...field);
        for (let k = 0; k <= i; k++) await page.keyboard.press("Tab");
        await a;
      }
      assert(!(await see()).split("\n").some((l) => l.endsWith("focused")), "Tab has left");
      await page.keyboard.press("Tab");
      await until(async () => ["theirs", "frame", "after", "end"].includes(await at()), "it gets to what's after");
      await page.close();
    }
  },
  async without() {
    // A browser without WebGPU is told so, and nobody waits for an app that won't come.
    const page = await (await browser.newContext()).newPage();
    await within(page, "", "Object.defineProperty(navigator, 'gpu', { value: undefined })");
    await page.goto(url);
    await count(page.getByText("This app needs WebGPU"), 1);
    assert.equal(await page.evaluate(() => window.oi("see")), "");
    assert.equal(await page.locator("canvas").count(), 0);
    await page.close();
  },
  async fields() {
    // A list of nothing but text fields, which the page has its own of, and which those have to keep up with.
    if (elsewhere || !existsSync("dist/repl/kit/kit.json")) return;
    const { page } = await open({ viewport: { width: 1200, height: 800 }, hasTouch: true }, `${server.url}repl/`, "Code editor");
    await page.getByRole("textbox", { name: "Code editor" }).focus();
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.insertText(`use oi_ui_kit::prelude::*;\noi_ui::launch!(App);\nui! {\n App() =\n mut find := ""\n <v h=fill w=fill bg=surface><input value={mut find} label="Search" w=60 h=10 /><v h=fill w=fill scroll>for i in 0..400 key=i { <Row i /> }</></>\n Row(i: usize) =\n mut draft := ""\n <input value={mut draft} label="Field {i}" w=60 h=10 />\n}\n`);
    await page.keyboard.press("ControlOrMeta+Enter");
    const see = async () => (await page.frames().at(-1).evaluate(() => window.oi?.("see")).catch(() => "")) ?? "";
    await until(async () => (await see()).includes('"Field 3"'), "the list is there");
    await page.waitForTimeout(1500);
    const box = await page.locator("#preview").boundingBox(), x = box.x + 60, y = box.y + 300;
    const fingers = await page.context().newCDPSession(page);
    const touch = (type, x, y, timestamp) => fingers.send("Input.dispatchTouchEvent", { type: `touch${type}`, touchPoints: type === "End" ? [] : [{ x, y }], timestamp });
    const tap = () => Promise.all([touch("Start", x, y), touch("End")]);
    // Just as fast on any machine, as it says itself when each step was.
    const drag = async (x, each, throws) => {
      const at = (i) => from + i * 0.008, from = Date.now() / 1000 - 0.1;
      await Promise.all([touch("Start", x, y + 200, at(0)), ...Array.from({ length: 10 }, (_, i) => touch("Move", x, y + 200 - (i + 1) * each, at(i + 1))), ...(throws ? [touch("End", x, y, at(11))] : [])]);
      if (!throws) { await page.waitForTimeout(200); await touch("End"); }
    };
    const inside = (what) => page.frames().at(-1).evaluate(what);
    const focused = async () => (await see()).split("\n").filter((l) => l.includes("TextField") && l.includes("focused"));
    // It's the one that's there, whatever it's called.
    const right = async (how) => {
      await until(async () => (await focused()).length === 1, `${how}: a field has the focus`);
      await page.waitForTimeout(700);
      const [[, name, top, h]] = (await focused()).map((l) => l.match(/"(Field \d+)" at [-\d.]+,([-\d.]+) [\d.]+x([\d.]+)/));
      const at = (y - box.y) / 4 - top;
      // Give or take a pixel, where two of them meet.
      assert(at >= -0.25 && at <= +h + 0.25, `${how}: ${name} has the focus, which is ${at} units off`);
      assert.equal(await inside(() => document.activeElement.getAttribute("aria-label")), name, `${how}: on the page too`);
      await inside(() => document.activeElement.blur());
      await until(async () => !(await focused()).length, "it's left again");
    };
    const freeze = async () => { const done = stall(preview(page), 2000); await page.waitForTimeout(50); return () => done; };
    // One outside the list gets a tap while that glides. An iPhone only opens its keyboard for a tap that goes through to the page's own field.
    await inside(() => addEventListener("touchend", (e) => { window.through = !e.defaultPrevented }));
    await drag(box.x + 400, 40, true);
    await page.waitForTimeout(100);
    await Promise.all([touch("Start", x, box.y + 20), touch("End")]);
    assert(await inside(() => window.through), "a field above a list that glides gets its tap");
    await until(async () => (await focused()).join().includes('"Search"'), "and the focus");
    await inside(() => document.activeElement.blur());
    await page.waitForTimeout(1500);
    // What starts beside the fields is scrolled by the page, and what starts on one by the app.
    for (const [who, from] of [["the page", box.x + 400], ["the app", x]]) for (const wait of [0, 100]) {
      await drag(from, 40, true);
      await page.waitForTimeout(wait);
      await tap();
      await page.waitForTimeout(1000);
      assert.deepEqual(await focused(), [], `a finger that stops what ${who} scrolls means nothing else`);
      await tap();
      await right("a tap once it's still");
    }
    for (const how of ["tap", "click"]) {
      const thaw = await freeze();
      if (how === "tap") await drag(box.x + 400, 13, false);
      else { await page.mouse.move(box.x + 400, y); await page.mouse.wheel(0, 170); }
      await page.waitForTimeout(200);
      await (how === "tap" ? tap() : page.mouse.click(x, y));
      await thaw();
      await right(`a ${how} after scrolling a frozen app`);
    }
    await page.close();
  },
  async early() {
    // What changes around the app while it starts is what it starts with.
    const page = await (await browser.newContext({ viewport: { width: 1000, height: 720 }, colorScheme: "light" })).newPage();
    await within(page, `(${spin})(1500);`, "");
    await page.goto(url);
    await until(() => page.workers().length > 0, "it starts");
    await page.waitForTimeout(300);
    await page.setViewportSize({ width: 600, height: 500 });
    await page.emulateMedia({ colorScheme: "dark" });
    await page.evaluate(() => { location.hash = "#/active" });
    await shows(page, "TextField");
    await page.waitForTimeout(500);
    // Without a caret, which blinks.
    const has = async () => (await page.evaluate(() => document.activeElement.blur()), await page.waitForTimeout(300), [(await page.evaluate(() => window.oi("tree"))).split("\n")[0], (await page.screenshot()).toString("base64")]);
    const first = await has();
    await page.reload();
    await shows(page, "TextField");
    await page.waitForTimeout(500);
    const again = await has();
    assert.equal(first[0], again[0], "it has the size the page has by now");
    assert.equal(first[1], again[1], "and looks like it had always been so");
    await page.close();
  },
  async sandboxed() {
    // An app in a sandboxed frame has no storage, which mustn't stop it.
    {
      const page = await (await browser.newContext()).newPage();
      await page.route("**/*", async (r) => { const got = await r.fetch(); await r.fulfill({ response: got, headers: { ...got.headers(), "access-control-allow-origin": "*" } }) });
      await page.route("**/outside.html", (r) => r.fulfill({ contentType: "text/html", body: `<iframe src="${url}" sandbox="allow-scripts" style="width:600px;height:400px">` }));
      await page.goto(new URL("/outside.html", url).href);
      await count(page.frameLocator("iframe").getByRole("textbox", { name: "What needs to be done?" }), 1);
      await page.close();
    }
  },
  async scripts() {
    // Other scripts are fetched when some text needs them, and not before.
    const world = await open({ viewport: { width: 390, height: 700 }, deviceScaleFactor: 2, colorScheme: "dark" });
    const fetched = [];
    world.page.on("request", (r) => fetched.push(r.url().split("/").pop()));
    const add = async (t) => { await world.page.keyboard.insertText(t); await world.page.keyboard.press("Enter"); await count(world.page.getByText(t, { exact: true }), 1); await world.page.waitForTimeout(300); await world.page.waitForLoadState("networkidle") };
    await click_(world.page, await world.centre(world.page.getByRole("textbox")));
    await add("Plain English, café & all");
    assert.deepEqual(fetched, []);
    await add("Party 🎉 👨‍👩‍👧 🇸🇪 👍🏽 ❤️");
    assert.deepEqual(fetched, [], "emoji come from the system");
    await add("牛乳を買って、駅で友達に会う");
    assert(fetched.includes("index.gz") && fetched.length < 12 && !fetched.includes("shaper.wasm"), `${fetched}`);
    await add("اشترِ الحليب والخبز من السوق");
    assert(fetched.includes("shaper.wasm") && fetched.includes("arabic.ttf.gz"), `${fetched}`);
    await add("नमस्ते दुनिया 한국어 ภาษาไทย שלום ✓");
    await until(() => world.page.evaluate(() => window.oi("fonts").then((f) => !f.includes("loading"))), "every font arrives");
    for (const f of ["hebrew", "thai", "devanagari"]) assert(fetched.includes(`${f}.ttf.gz`), `${f}: ${fetched}`);
    await shot(world.page, "web-scripts");
    console.log("fetched", fetched.length, "files for six scripts");
  },
  async phone() {
    const phone = await open({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true, colorScheme: "dark" });
    const tap = async (l) => phone.page.touchscreen.tap(...(await phone.centre(l)));
    // A phone opens its keyboard when a tap lands on a real field and the page lets it through. Nothing may
    // claim the field before that.
    assert.equal(await phone.page.evaluate(() => window.focused), 0);
    await phone.page.evaluate(() => {
      window.taps = [];
      addEventListener("click", (e) => window.taps.push(e.target.getAttribute("aria-label") ?? e.target.tagName));
    });
    for (const n of [1, 2]) {
      await tap(phone.page.getByRole("textbox"));
      await until(async () => (await phone.page.evaluate(() => window.taps.length)) === n, "the tap goes through");
    }
    assert.deepEqual(await phone.page.evaluate(() => window.taps), ["What needs to be done?", "What needs to be done?"]);
    for (const t of ["Water the plants", "Book the ferry to Gotland for the whole family, and ask about the dog"]) { await phone.page.keyboard.type(t); await phone.page.keyboard.press("Enter") }
    await tap(phone.page.getByRole("checkbox", { name: "Water the plants" }));
    assert.match(await phone.see(), /"1 left"/);
    const text = phone.page.getByText("Water the plants", { exact: true });
    await phone.page.touchscreen.tap(195, 700);
    await until(() => phone.page.evaluate(() => document.activeElement.tagName !== "INPUT"), "a tap on nothing leaves no field with the focus");
    await phone.page.evaluate(() => { window.fields = 0; addEventListener("focusin", (e) => { window.from = e.relatedTarget?.tagName; window.fields += e.target.tagName === "INPUT" }) });
    await phone.page.waitForTimeout(500);
    await phone.page.touchscreen.tap(195, 700);
    await phone.page.waitForTimeout(500);
    assert.equal(await phone.page.evaluate(() => window.fields), 0, "a single tap gives no field the focus, seen or not");
    // Sent all at once, as waiting for each to be done on a slow machine can take longer than a double tap may.
    const [tx, ty] = await phone.centre(text), fingers = await phone.page.context().newCDPSession(phone.page);
    await phone.page.evaluate(() => window.oi("mirror off"));
    await Promise.all(["touchStart", "touchEnd", "touchStart", "touchEnd"].map((type) => fingers.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchStart" ? [{ x: tx, y: ty }] : [] })));
    const editor = phone.page.getByRole("textbox", { name: "Edit todo" });
    await until(() => editor.evaluate((e) => e === document.activeElement), "a double tap opens a focused editor");
    // An iPhone only opens its keyboard for a field that has the focus from a tap, which this isn't any more, or from another field.
    assert.equal(await phone.page.evaluate(() => window.from), "INPUT", "the focus comes from a field");
    await phone.page.evaluate(() => window.oi("mirror on"));
    // The native caret lands where the drawn letters are.
    const box = await editor.boundingBox();
    await phone.page.waitForTimeout(500);
    await phone.page.touchscreen.tap(box.x + 12 + 48, box.y + box.height / 2);
    await phone.page.waitForTimeout(100);
    await shot(phone.page, "web-caret");
    assert.equal(await editor.evaluate((e) => e.value.slice(0, e.selectionStart).trim()), "Water");
    assert(await phone.page.evaluate(() => document.fonts.check("16px oi") && [...document.fonts].some((f) => f.family === "oi" && f.status === "loaded")), "fields use the drawn font");
    await phone.page.keyboard.press("Escape");
    await shot(phone.page, "web-phone");
    // Pinching in enlarges the picture and nothing else: same layout, still usable, and back out again.
    const cdp = await phone.page.context().newCDPSession(phone.page);
    // The gesture's fingers have to stay inside what's visible, which shrinks while zoomed.
    const pinch = async (scaleFactor) => {
      const [x, y] = await phone.page.evaluate(() => [visualViewport.width / 2, visualViewport.height / 2]);
      await cdp.send("Input.synthesizePinchGesture", { x, y, scaleFactor });
    };
    const zoom = () => phone.page.evaluate(() => visualViewport.scale);
    const before = await phone.see();
    // It's the browser's business: we don't touch the canvas.
    await phone.page.evaluate(() => {
      window.touched = [];
      const p = CanvasRenderingContext2D.prototype, was = p.drawImage;
      p.drawImage = function (...a) { window.touched.push("drawn"); return was.apply(this, a) };
      new MutationObserver(() => window.touched.push("canvas")).observe(document.querySelector("canvas"), { attributes: true });
    });
    await pinch(2);
    assert.deepEqual(await phone.page.evaluate(() => window.touched), [], "zooming leaves the canvas alone");
    assert(await zoom() > 1.5, "a pinch zooms in");
    await shot(phone.page, "web-zoomed");
    assert.equal(await phone.see(), before);
    await pinch(0.3);
    await until(async () => (await zoom()) === 1, "and back out");
    assert.equal(await phone.see(), before);
    // Phones take the graphics device from tabs in the background.
    await phone.page.evaluate(() => window.oi("lose"));
    await until(() => drawing(phone.page).evaluate(() => self.cold.length === 2), "another one takes its place");
    await tap(phone.page.getByRole("textbox"));
    await phone.page.keyboard.type("A long one that runs well past the edge of the field and must be cut off there");
    await shot(phone.page, "web-recovered");
    // Dragging from a field scrolls, and doesn't focus it.
    await tap(phone.page.getByText("Double-tap a todo to edit it"));
    await phone.page.setViewportSize({ width: 390, height: 300 });
    await phone.page.waitForTimeout(400);
    const top = async () => (await phone.page.getByRole("textbox").boundingBox()).y;
    const [from, [x, y]] = [await top(), await phone.centre(phone.page.getByRole("textbox"))];
    const touch = (type, dy) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y: y - dy }] });
    await touch("touchStart", 0);
    for (let i = 1; i <= 20; i++) {
      // Describing it all to screen readers costs frames, so that waits until it stops.
      if (i === 4) await phone.page.evaluate(() => { window.told = 0; new MutationObserver((m) => window.told += m.length).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["style", "data-oi"] }) });
      await touch("touchMove", i * 4);
      await phone.page.waitForTimeout(16);
    }
    assert.equal(await phone.page.evaluate(() => window.told), 0, "the mirror is left alone while scrolling");
    await touch("touchEnd");
    await until(async () => (await top()) < from - 40, "it scrolls");
    assert.equal(await phone.page.evaluate(() => document.activeElement.tagName), "BODY");
    console.log("ok", await phone.page.evaluate(() => window.oi("stats")));
    if (elsewhere) return;
    // A label isn't part of the page's own field, so the app gives that the focus once the tap is over.
    const { page, see } = await open({ viewport: { width: 1000, height: 1400 }, hasTouch: true }, `${server.url}components/`, "Name", false);
    const at = async (what) => (await see()).match(new RegExp(`${what} at ([\\d.]+),([\\d.]+) ([\\d.]+)x`)).slice(1).map((n) => n * 4);
    await page.evaluate(() => { window.went = []; addEventListener("focusin", (e) => window.went.push(e.target.id || e.target.tagName)) });
    const finger = await page.context().newCDPSession(page);
    const press = async (x, y) => { for (const type of ["touchStart", "touchEnd"]) { await finger.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchStart" ? [{ x, y }] : [] }); await page.waitForTimeout(type === "touchStart" ? 100 : 500) } };
    const name = await at('TextField "Name"'), save = await at('Button "Save"');
    await press(save[0] + 8, save[1] + 8);
    assert(!(await page.evaluate(() => window.went)).includes("oi-between"), "a button gives no field the focus");
    await press(name[0] + 8, name[1] - 8);
    assert.deepEqual((await page.evaluate(() => window.went)).slice(-2), ["oi-between", "INPUT"], "a field gets the focus from another when its label is tapped");
  },
};

// They share nothing, so any of them can run by itself, or next to others.
try {
  for (const name of process.argv[4]?.split(",") ?? Object.keys(parts)) {
    const from = Date.now();
    await parts[name]();
    console.log("ok", name, `${((Date.now() - from) / 1000).toFixed(1)} s`);
  }
} finally {
  await close();
  server.close();
}
