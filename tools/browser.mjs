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
async function until(check, what, tries = 120) {
  for (let i = 0; i < tries; i++) { if (await check()) return; await new Promise((ok) => setTimeout(ok, 25)) }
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

async function open(options, at = url, ready = "TextField") {
  const page = await (await browser.newContext(options)).newPage();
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
  const { page, centre, see } = await open({ viewport: { width: 1000, height: 720 }, deviceScaleFactor: 2 });
  const field = page.getByRole("textbox", { name: "What needs to be done?" });
  const click = async (l) => page.mouse.click(...(await centre(l)));
  await shot(page, "web-empty");
  assert(await field.evaluate((e) => e === document.activeElement), "the new-todo field starts focused");
  for (const t of ["Buy milk", "Walk the dog", "Ring Åsa — café at 3 🎉"]) { await page.keyboard.type(t); await page.keyboard.press("Enter") }
  await count(page.getByRole("checkbox"), 3);
  assert.equal(await field.inputValue(), "");

  await click(page.getByRole("checkbox", { name: "Buy milk" }));
  await until(async () => (await page.getByRole("checkbox", { name: "Buy milk" }).getAttribute("aria-checked")) === "true", "ticked");
  assert.match(await see(), /2 items left/);
  await shot(page, "web-list");

  await page.mouse.dblclick(...(await centre(page.getByText("Walk the dog", { exact: true }))));
  const edit = page.getByRole("textbox", { name: "Edit todo" });
  assert(await edit.evaluate((e) => e === document.activeElement), "double-click opens a focused editor");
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
  // A trackpad pushing past the top stretches the page, which then springs back.
  // Asked of the app itself: the mirror may lag while things move.
  const title = () => page.evaluate(() => Number(window.oi("see").match(/"todos" at -?\d+,(-?\d+)/)[1]));
  await page.setViewportSize({ width: 1000, height: 300 });
  await page.waitForTimeout(300);
  await page.mouse.move(500, 200);
  // The browser takes its time to decide that a wheel has stopped. Heard any later, that's fingers leaving.
  await page.evaluate(() => {
    const pad = document.querySelector("#oi-pad"), once = (name) => new Promise((ok) => pad.addEventListener(name, ok, { once: true }));
    window.stopped = once("wheel").then(() => once("scroll")).then(() => once("scrollend"));
  });
  await page.mouse.wheel(0, -5000);
  await page.evaluate(() => window.stopped);
  // Pushing on any sooner would be the same push, coasting.
  await page.waitForTimeout(800);
  const home = await title();
  const stretched = await page.evaluate(async () => {
    const pad = document.querySelector("#oi-pad"), top = () => Number(window.oi("see").match(/"todos" at -?\d+,(-?\d+)/)[1]);
    // Fingers waver. A steady push that slows with the machine would be a glide.
    for (let i = 0; i < 20; i++) {
      pad.dispatchEvent(new WheelEvent("wheel", { deltaY: i % 2 ? -16 : -24, clientX: 500, clientY: 200, bubbles: true, cancelable: true }));
      await new Promise((ok) => setTimeout(ok, 16));
    }
    const pulled = top();
    // Fingers resting on the pad say nothing.
    await new Promise((ok) => setTimeout(ok, 700));
    const held = top();
    // The browser says when they've left, as it does for anything that scrolls.
    pad.scrollTop -= 400;
    return [pulled, held];
  });
  assert(stretched[0] > home + 40 && stretched[0] === stretched[1], `pulled from ${home} to ${stretched[0]}, then ${stretched[1]}`);
  // Drawing in software, a frame here takes longer than the app will jump in one, so this runs slow.
  await until(async () => (await title()) === home, "it springs back", 200);
  // Moving the pad back ends in a `scrollend` of its own, so that waits until there's little room left.
  assert(await page.evaluate(() => document.querySelector("#oi-pad").scrollTop) < 1000000, "the pad stays where it was left");
  await page.evaluate(() => { document.querySelector("#oi-pad").scrollTop = 1000 });
  await until(() => page.evaluate(() => document.querySelector("#oi-pad").scrollTop === 1000000), "the pad is ready for more");
  await page.setViewportSize({ width: 1000, height: 720 });
  // Assistive tech clicks the mirror directly.
  await page.getByRole("button", { name: "Clear completed" }).evaluate((e) => e.click());
  await count(page.getByRole("checkbox"), 2);
  await page.reload();
  await page.waitForFunction(() => window.oi?.("see").includes("Walk both dogs"));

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

  // The REPL, with stand-ins for the compiler and for what it makes. Not everything that's tested has one yet.
  if (process.argv[3] || !existsSync("dist/repl")) console.log("no REPL here, so not testing it");
  else for (const small of [false, true]) {
    // From the server, as neither the service worker nor the sandboxed frame lets the test step in.
    const fake = await serve("dist", {
      "/repl/compiler.js": `export async function compile(source, tell) {
        tell({ stage: "Fetching", done: 1, total: 2 });
        await new Promise((ok) => setTimeout(ok, 100));
        if (source.includes("oops")) return { errors: [{ line: 2, col: 1, endLine: 2, endCol: 5, level: "error", message: "no such thing" }] };
        return { wasm: new TextEncoder().encode(source.slice(0, 40)) };
      }`,
      "/repl/preview.js": `
        let runs = 0;
        document.body.style.background = "#def"; document.body.textContent = "nothing";
        addEventListener("message", (e) => { document.body.textContent = ++runs + ": " + new TextDecoder().decode(e.data.wasm); parent.postMessage({ running: true }, "*") });
        setTimeout(() => parent.postMessage({ ready: true }, "*"), 200)`,
    });
    const { page, centre } = await open(small ? { viewport: { width: 390, height: 780 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true } : { viewport: { width: 1200, height: 800 }, deviceScaleFactor: 2 }, `${fake.url}repl/`, "Your code");
    const press = async (l) => small ? page.touchscreen.tap(...(await centre(l))) : click_(page, await centre(l));
    const code = page.getByRole("textbox", { name: "Your code" }), hole = page.locator("#preview");
    const toCode = async () => { await press(page.getByRole("radio", { name: "Code" })); await until(async () => !(await hole.isVisible()), "the preview makes way") };
    const shows = (t) => until(async () => (await page.frameLocator("#preview").locator("body").textContent()).includes(t), `the preview shows ${t}`);
    await shows("1: use oi_ui");
    if (small) { assert(!(await hole.isVisible()), "the code covers a phone"); await press(page.getByRole("radio", { name: "Preview" })) }
    await until(() => hole.isVisible(), "the preview is there");
    const [at, want] = [await hole.boundingBox(), await page.evaluate(() => [innerWidth, innerHeight])];
    assert(at.width > want[0] * 0.4 && at.x + at.width <= want[0] && at.y + at.height <= want[1], JSON.stringify(at));
    await shot(page, small ? "repl-phone-preview" : "repl");
    if (small) await toCode();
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
    for (const next of ["fn first() {}", "fn second() {}"]) {
      // The preview goes a frame after the tap, sooner than a finger could be back.
      if (small) await toCode();
      await press(code);
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type(next);
      await press(page.getByRole("button", { name: "Run" }));
      await until(() => hole.isVisible(), "a run shows the preview");
      await shows("1: " + next);
      assert.deepEqual(await hole.boundingBox(), at);
    }
    if (small) await toCode();
    // Saving tidies, in a step the browser can undo, and the browser doesn't offer to save the page.
    await press(code);
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.insertText("fn a(){\nb( );\n}\n");
    await page.evaluate(() => addEventListener("keydown", (e) => { if (e.key === "s") setTimeout(() => { window.stopped = e.defaultPrevented }) }));
    await code.press("Control+s");
    await until(async () => (await code.inputValue()) === "fn a() {\n    b( );\n}\n", "saving tidies");
    await until(() => page.evaluate(() => window.stopped), "the page isn't saved");
    await code.press("Control+z");
    await until(async () => (await code.inputValue()) === "fn a(){\nb( );\n}\n", "undo takes that back");
    const typed = await code.inputValue();
    await page.reload();
    await page.waitForFunction(() => window.oi?.("see").includes("Your code"));
    await until(async () => (await code.inputValue()) === typed, "a reload keeps the code");
    await page.close();
    fake.close();
  }

  // An app in a sandboxed frame has no storage, which mustn't stop it.
  {
    const page = await (await browser.newContext()).newPage();
    await page.route("**/*", async (r) => { const got = await r.fetch(); await r.fulfill({ response: got, headers: { ...got.headers(), "access-control-allow-origin": "*" } }) });
    await page.route("**/outside.html", (r) => r.fulfill({ contentType: "text/html", body: `<iframe src="${url}" sandbox="allow-scripts" style="width:600px;height:400px">` }));
    await page.goto(new URL("/outside.html", url).href);
    await count(page.frameLocator("iframe").getByRole("textbox", { name: "What needs to be done?" }), 1);
    await page.close();
  }

  // Other scripts are fetched when some text needs them, and not before.
  const world = await open({ viewport: { width: 390, height: 700 }, deviceScaleFactor: 2, colorScheme: "dark" });
  const fetched = [];
  world.page.on("request", (r) => fetched.push(r.url().split("/").pop()));
  const add = async (t) => { await world.page.keyboard.insertText(t); await world.page.keyboard.press("Enter"); await count(world.page.getByText(t, { exact: true }), 1); await world.page.waitForTimeout(300); await world.page.waitForLoadState("networkidle") };
  await click(world.page.getByRole("textbox"));
  await add("Plain English, café & all");
  assert.deepEqual(fetched, []);
  await add("Party 🎉 👨‍👩‍👧 🇸🇪 👍🏽 ❤️");
  assert.deepEqual(fetched, [], "emoji come from the system");
  await add("牛乳を買って、駅で友達に会う");
  assert(fetched.includes("index.gz") && fetched.length < 12 && !fetched.includes("shaper.wasm"), `${fetched}`);
  await add("اشترِ الحليب والخبز من السوق");
  assert(fetched.includes("shaper.wasm") && fetched.includes("arabic.ttf.gz"), `${fetched}`);
  await add("नमस्ते दुनिया 한국어 ภาษาไทย שלום ✓");
  await until(() => world.page.evaluate(() => !window.oi("fonts").includes("loading")), "every font arrives");
  await shot(world.page, "web-scripts");
  console.log("fetched", fetched.length, "files for Japanese and Arabic");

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
  await phone.page.evaluate(() => addEventListener("touchend", () => { window.before = window.focused }, { capture: true }));
  await tap(text); await tap(text);
  // This field didn't exist when the finger landed, so focus has to come from inside the touch.
  assert(await phone.page.evaluate(() => window.focused > window.before), "focused during touchend");
  const editor = phone.page.getByRole("textbox", { name: "Edit todo" });
  assert(await editor.evaluate((e) => e === document.activeElement), "a double tap opens a focused editor");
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
    for (const f of ["getCurrentTexture", "configure"]) { const p = GPUCanvasContext.prototype, was = p[f]; p[f] = function (...a) { window.touched.push(f); return was.apply(this, a) } }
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
  await phone.page.waitForTimeout(1000);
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
  for (let i = 1; i <= 8; i++) { await touch("touchMove", i * 10); await phone.page.waitForTimeout(16) }
  await touch("touchEnd");
  await until(async () => (await top()) < from - 40, "it scrolls");
  assert.equal(await phone.page.evaluate(() => document.activeElement.tagName), "BODY");
  console.log("ok", await phone.page.evaluate(() => window.oi("stats")));
} finally {
  await close();
  server.close();
}
