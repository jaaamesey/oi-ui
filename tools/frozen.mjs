// Whether a list goes on scrolling while the app is busy, which only a real browser can say.
// Usage: ./build-web.sh virtualisation && node tools/frozen.mjs
import assert from "node:assert/strict";
import { launch, serve, shows } from "./serve.mjs";

const server = await serve("dist");
const { browser, close } = await launch();
const context = await browser.newContext({ viewport: { width: 900, height: 620 }, hasTouch: true });
const page = await context.newPage(), cdp = await context.newCDPSession(page);
const wrong = [];
page.on("pageerror", (e) => wrong.push(e.message));
const nap = (ms) => new Promise((ok) => setTimeout(ok, ms));
await page.goto(`${server.url}virtualisation/`);
await shows(page, 'Text "#', 30000);
await nap(1500);

// What's on the canvas, kept in the page under a name. `x` is a column of it that has rows and nothing else.
await page.evaluate(() => {
  window.kept = {};
  window.keep = (name) => {
    const c = document.querySelector("canvas");
    window.kept[name] = c.getContext("2d").getImageData(0, 0, c.width, c.height);
  };
  /** How far down what's in the list has gone from one to the other, or nothing if they have nothing in common. */
  window.went = (a, b, x = [200, 700], y = [150, 600]) => {
    const line = (p, y) => new Uint32Array(p.data.buffer, (y * p.width + x[0]) * 4, x[1] - x[0]);
    const same = (a, b) => a.every((v, i) => v === b[i]);
    a = window.kept[a]; b = window.kept[b];
    for (let by = 0; by < y[1] - y[0] - 60; by++) for (const d of [by, -by]) {
      const [from, to] = [Math.max(y[0], y[0] - d), Math.min(y[1], y[1] - d)];
      let all = true;
      for (let i = from; all && i < to; i++) all = same(line(a, i + d), line(b, i));
      if (all) return d;
    }
    return null;
  };
  window.odd = (a, b) => { let n = 0; a = window.kept[a].data; b = window.kept[b].data; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 6) n++; return n };
});
const keep = (name) => page.evaluate((n) => window.keep(n), name);
const went = (a, b) => page.evaluate(([a, b]) => window.went(a, b), [a, b]);
const see = () => page.evaluate(() => window.oi("see"));
/** The first row whose number is in view, and how far down that is, in units. */
const row = async () => {
  const all = [...(await see()).matchAll(/Text "#(\d+)[^"]*" at [\d.-]+,([\d.-]+)/g)].map((m) => [+m[1], +m[2]]);
  return all.find(([, y]) => y >= 30);
};
const press = async (name) => {
  const [, x, y, w, h] = (await see()).match(new RegExp(`\\w+ "${name}" at ([\\d.]+),([\\d.]+) ([\\d.]+)x([\\d.]+)`)).map(Number);
  await page.mouse.click((x + w / 2) * 4, (y + h / 2) * 4);
};
const FROZEN = 2500;
/** Freezes the app, and does something meanwhile. */
async function frozen(what, rest = 600) {
  await nap(rest);
  const busy = page.workers()[0].evaluate((ms) => { const t = performance.now(); while (performance.now() - t < ms); }, FROZEN), t = Date.now();
  await nap(100);
  await what();
  assert.ok(Date.now() - t < FROZEN, "that took longer than the app was frozen");
  await busy;
  await nap(800);
}
const touch = (type, x, y, timestamp) => cdp.send("Input.dispatchTouchEvent", { type: `touch${type}`, touchPoints: type === "End" ? [] : [{ x, y }], timestamp });
const mouse = (type, x, y, timestamp) => cdp.send("Input.dispatchMouseEvent", { type: { Start: "mousePressed", Move: "mouseMoved", End: "mouseReleased" }[type], x, y, button: "left", buttons: type === "End" ? 0 : 1, clickCount: 1, timestamp });
/** Nothing waits for one to arrive before it sends the next. They say themselves when they were, as a busy machine is late to ask. `held` comes
    before it's let go. */
async function drag(point, x, from, to, rest = 0, held) {
  const start = Date.now() / 1000, at = (i) => start + (rest + i * 16) / 1000;
  const sent = [point("Start", x, from, start)];
  await nap(rest);
  for (let i = 1; i <= 10; i++) { await nap(17); sent.push(point("Move", x, from + (to - from) * i / 10, at(i))) }
  await held?.();
  sent.push(point("End", x, to, held ? undefined : at(11)));
  await Promise.all(sent);
}
/** Where the bar is once `is` says so. The page takes input at once, but shows it with its next frame, and on a busy machine that can be a while. */
async function settles(is) {
  let at;
  for (let i = 0; i < 40 && !is(at = await thumb()); i++) await nap(25);
  return at;
}
const tests = {
  async "a wheel scrolls a frozen app's list"() {
    await page.mouse.move(450, 400);
    await keep("before");
    const was = await row();
    await frozen(async () => {
      for (let i = 0; i < 3; i++) { await page.mouse.wheel(0, 40); await nap(30) }
      await nap(100);
      await keep("during");
    });
    await keep("after");
    assert.equal(await went("before", "during"), 120);
    assert.equal(await went("during", "after"), 0, "the app has it somewhere else");
    assert.notDeepEqual(await row(), was);
  },
  async "a finger throws it, and what isn't drawn yet is blank"() {
    await keep("before");
    let end;
    await frozen(async () => {
      await drag(touch, 450, 500, 300);
      await nap(50);
      await keep("early");
      await nap(900);
      await keep("late");
      if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/frozen-blank.png` });
    });
    await nap(1500);
    end = await row();
    assert.ok((await went("before", "early")) > 180, "it didn't follow the finger");
    assert.equal(await went("before", "late"), null, "it should be far beyond what there was");
    assert.ok(end[0] > 3, `it only got to ${end}`);
  },
  async "a mouse pulls the bar of a frozen app's list"() {
    await page.mouse.move(893, 300); await nap(500);
    const was = await row();
    const top = await thumb();
    await frozen(async () => {
      await drag(mouse, 895, top, top + 240);
      const now = await settles((at) => Math.abs(at - top - 240) < 3);
      assert.ok(Math.abs(now - top - 240) < 3, `the bar went from ${top} to ${now}`);
    });
    const there = await row();
    assert.ok(there[0] - was[0] > 40_000 && there[0] - was[0] < 65_000, `${there[0] - was[0]} rows went by`);
    await nap(1000);
    assert.deepEqual(await row(), there, "a mouse puts it down");
    // With the app there as well it stays with the mouse, however long the rows turn out to be.
    const from = await thumb();
    let to, held;
    await drag(mouse, 895, from, from - 100, 0, async () => { await nap(500); [to, held] = [await thumb(), await row()] });
    assert.ok(Math.abs(to - from + 100) < 4, `the bar went from ${from} to ${to}`);
    await nap(500);
    assert.deepEqual(await row(), held, "it stays there when it's let go of");
  },
  async "a finger throws the bar"() {
    // From the top, so there's room.
    await press("5 new posts"); await press("Middle"); await nap(1500);
    const was = await row();
    // It only shows for a moment after it scrolled.
    await drag(touch, 450, 500, 300);
    const top = await thumb();
    await frozen(async () => {
      await drag(touch, 893, top, top + 80, 200);
      const now = await settles((at) => at - top >= 78);
      assert.ok(now - top >= 78, `the bar went from ${top} to ${now}`);
    }, 0);
    const now = await row();
    assert.ok(now[0] > was[0] + 10_000, `it went from ${was} to ${now}`);
    // In a list this long the bar hardly moves by itself, but the rows do.
    await drag(touch, 450, 500, 300);
    const at = await thumb();
    // Where on its canvas the page puts the list, from when the finger is up.
    const places = page.evaluate(() => new Promise((ok) => {
      const on = CanvasRenderingContext2D.prototype, draw = on.drawImage, all = new Set();
      addEventListener("pointerup", () => {
        on.drawImage = function (...a) { if (a.length === 9) all.add(a.slice(1).join()); return draw.apply(this, a) };
        setTimeout(() => { on.drawImage = draw; ok(all.size) }, 1500);
      }, { capture: true, once: true });
    }));
    await drag(touch, 893, at, at - 120, 200);
    assert.ok((await places) >= 10, `it was in ${await places} places after that`);
    await nap(1000);
  },
  async "a wheel scrolls a frozen spreadsheet sideways, and its bar goes along"() {
    await press("Sheet"); await page.mouse.move(450, 400); await nap(1500);
    try {
      const before = await thumb(true);
      let during;
      await keep("before");
      await frozen(async () => {
        for (let i = 0; i < 40; i++) { await page.mouse.wheel(200, 0); await nap(16) }
        await nap(100);
        during = await thumb(true);
        await keep("during");
      }, 0);
      const after = await thumb(true);
      assert.ok(during > before + 30, `the bar didn't go along: from ${before} to ${during}`);
      assert.ok(Math.abs(during - after) <= 2, `the app has the bar at ${after}, and the page at ${during}`);
      await keep("after");
      assert.ok((await page.evaluate(() => window.odd("before", "after"))) > 1000, "it's still where it was");
    } finally { await press("Feed"); await page.mouse.move(450, 400); await nap(1500) }
  },
  async "it looks the same as when it's drawn in one"() {
    await page.mouse.move(450, 400); await nap(1500);
    await keep("apart");
    await press("Async scrolling o[nf]+"); await page.mouse.move(450, 400); await nap(1500);
    await keep("one");
    // All but the button itself, and the bar, which comes and goes.
    const odd = await page.evaluate(() => {
      for (const { data, width } of Object.values(window.kept)) for (let i = 0; i < data.length; i += 4) if (i < 60 * width * 4 || (i / 4) % width > width - 10) data.fill(0, i, i + 4);
      return window.odd("apart", "one");
    });
    assert.equal(odd, 0, `${odd} pixels differ`);
  },
  async "nothing moves while that's off, or this couldn't tell"() {
    await keep("before");
    await frozen(async () => { await page.mouse.wheel(0, 120); await nap(200); await keep("during") });
    await keep("after");
    assert.equal(await went("before", "during"), 0);
    assert.equal(await went("before", "after"), 120);
  },
};
/** Where the middle of the bar at the right is, or of the one at the bottom: the longest dark stretch there. */
const thumb = (bottom = false) => page.evaluate((bottom) => {
  const c = document.querySelector("canvas"), on = c.getContext("2d");
  const all = (bottom ? on.getImageData(0, c.height - 4, c.width, 1) : on.getImageData(c.width - 4, 0, 1, c.height)).data;
  let best = [0, 0];
  for (let y = 0, from = 0; y <= all.length / 4; y++) {
    if (y < all.length / 4 && all[y * 4] < 215) continue;
    if (y - from > best[1] - best[0]) best = [from, y];
    from = y + 1;
  }
  return (best[0] + best[1]) / 2;
}, bottom);
let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  try { await test(); console.log("ok", name) } catch (e) { failed++; console.log("FAILED", name, "\n  ", e.message); await page.screenshot({ path: `${process.env.SHOTS ?? "shots"}/frozen-${failed}.png` }) }
}
assert.deepEqual(wrong, []);
await close();
server.close();
process.exit(failed ? 1 : 0);
