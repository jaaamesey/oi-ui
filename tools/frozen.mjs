// Whether a list goes on scrolling while the app is busy, which only a real browser can say.
// Usage: ./build-web.sh virtualisation && node tools/frozen.mjs
import assert from "node:assert/strict";
import { launch, serve } from "./serve.mjs";

const server = await serve("dist");
const { browser, close } = await launch();
const page = await browser.newPage({ viewport: { width: 900, height: 620 }, hasTouch: true });
const wrong = [];
page.on("pageerror", (e) => wrong.push(e.message));
const nap = (ms) => new Promise((ok) => setTimeout(ok, ms));
await page.goto(`${server.url}virtualisation/`);
await page.waitForSelector("#oi-over", { state: "attached" });
await nap(4000);

// What's on screen, as the browser puts it together. The page has no part in that, so it can be frozen.
const cdp = await page.context().newCDPSession(page);
let last, frames = 0;
cdp.on("Page.screencastFrame", (f) => { last = f.data; frames += 1; cdp.send("Page.screencastFrameAck", { sessionId: f.sessionId }) });
await cdp.send("Page.startScreencast", { format: "png" });

const FROZEN = 3000;
/** Freezes the page and scrolls it by `how`: whether what's on screen changes before it's over. */
async function moves(how) {
  await page.mouse.move(450, 400);
  await nap(800);
  await page.evaluate((ms) => setTimeout(() => { const t = performance.now(); while (performance.now() - t < ms); }, 30), FROZEN);
  await nap(300);
  const [before, t] = [last, Date.now()];
  const done = how();
  let did = false;
  while (Date.now() - t < FROZEN - 1000) { await nap(50); did ||= last !== before }
  await done;
  await nap(1200);
  return did;
}
// Of all simulated input, this alone goes the way that real input does. A finger's doesn't scroll any frozen page, so that takes a real phone.
const wheel = () => cdp.send("Input.synthesizeScrollGesture", { x: 450, y: 400, yDistance: -300, gestureSourceType: "mouse", speed: 800 });
async function swipe(rest = 1500) {
  const touch = (type, y) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: y ? [{ x: 450, y }] : [] });
  await touch("touchStart", 420);
  for (let i = 1; i <= 12; i++) { await nap(16); await touch("touchMove", 420 - i * 20) }
  await touch("touchEnd");
  await nap(rest);
}
const place = () => page.evaluate(() => document.getElementById("oi-scroll").scrollTop);
const turn = async () => { await page.mouse.click(810, 24); await nap(1500) };

// It's on by itself.
assert.notEqual(await page.evaluate(() => document.getElementById("oi-over").style.display), "none", "it isn't on");
await turn();
assert.equal(await moves(wheel), false, "nothing should move while it's off, or this can't tell");
await turn();
const from = await place();
assert.equal(await moves(wheel), true, "a wheel didn't scroll the frozen page");
assert.ok(Math.abs((await place()) - from - 300) < 2, "the app and the browser scrolled it to different places");
const middle = await place();
await swipe();
assert.ok((await place()) > middle + 100, "a finger didn't scroll it");
/** The first row whose number is in view, and how far down that is, in units. In a list this long, how far the browser says it has scrolled starts
 *  over now and then. */
const row = () => page.evaluate(() => {
  const top = document.getElementById("oi-over").getBoundingClientRect().top / 4;
  const all = [...window.oi("see").matchAll(/Text "#(\d+)[^"]*" at [\d.-]+,([\d.-]+)/g)].map((m) => [+m[1], +m[2] - top]);
  return all.find(([, y]) => y >= 0);
});
/** Takes the bar at the right with a finger or a mouse, pulls it down and lets go: how many rows that took, and how many more went by after, with a half for less
 *  than a row. */
async function pull(finger) {
  const point = (type, y) => finger ? cdp.send("Input.dispatchTouchEvent", { type: `touch${type}`, touchPoints: type === "End" ? [] : [{ x: 893, y }] })
    : cdp.send("Input.dispatchMouseEvent", { type: { Start: "mousePressed", Move: "mouseMoved", End: "mouseReleased" }[type], x: 893, y, button: "left", buttons: type === "End" ? 0 : 1, clickCount: 1 });
  // A finger only finds it while it shows, which is just after it scrolled.
  if (finger) await swipe(200);
  else { await page.mouse.move(893, 300); await nap(500) }
  const was = await row();
  const thumb = await page.evaluate(() => {
    const b = document.querySelector(".oi-bar:not(.oi-x)").getBoundingClientRect();
    return b.y + b.height / 2;
  });
  assert.ok(thumb > 0, "there's no bar to take");
  await point("Start", thumb);
  await nap(200);
  // Nothing waits for one to arrive before it sends the next.
  const sent = [];
  for (let i = 1; i <= 10; i++) { sent.push(point("Move", thumb + i * 24)); await nap(16) }
  sent.push(point("End", thumb + 240));
  await Promise.all(sent);
  const there = await row();
  await nap(3500);
  const end = await row();
  return [there[0] - was[0], end[0] - there[0] + (end[1] === there[1] ? 0 : 0.5)];
}
for (const finger of [true, false]) {
  const [pulled, on] = await pull(finger), how = finger ? "a finger" : "a mouse";
  // That's a bit over two fifths of the way down 100,000 rows.
  assert.ok(pulled > 35_000 && pulled < 55_000, `${how} pulled the bar, and ${pulled} rows went by`);
  assert.ok(finger ? on > 0 : on === 0, `${how} let go of the bar, and ${on} more rows went by`);
}
// The spreadsheet's bar at the bottom goes along with it. That of a list this long hardly moves.
await page.mouse.click(124, 24);
// Its bars show as soon as it's there, as it was a mouse that opened it.
await nap(1500);
/** Where the bar at the bottom starts and ends. */
const bar = (png) => page.evaluate(async (png) => {
  const b = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
  const on = new OffscreenCanvas(b.width, b.height).getContext("2d");
  on.drawImage(b, 0, 0);
  const row = on.getImageData(0, b.height - 5, b.width, 1).data;
  // It's the longest stretch that isn't light, as letters and lines are thin.
  let best = [0, 0];
  for (let x = 0, from = 0; x <= b.width; x++) {
    if (x < b.width && row[x * 4] < 185) continue;
    if (x - from > best[1] - best[0]) best = [from, x];
    from = x + 1;
  }
  return best;
}, png);
const start = last;
let there;
assert.equal(await moves(async () => {
  const done = cdp.send("Input.synthesizeScrollGesture", { x: 450, y: 400, xDistance: -6000, gestureSourceType: "mouse", speed: 8000 });
  await nap(1500);
  there = last;
  return done;
}), true, "a wheel didn't scroll the frozen spreadsheet");
const [before, during, after] = [await bar(start), await bar(there), await bar(last)];
assert.ok(during[0] > before[0] + 30, `the bar didn't go along: from ${before} to ${during}`);
assert.ok(Math.abs(during[0] - after[0]) <= 1 && Math.abs(during[1] - after[1]) <= 1, `the app has the bar at ${after}, and the browser at ${during}`);
assert.ok(frames > 5);
assert.deepEqual(wrong, []);
await turn();
assert.equal(await page.evaluate(() => document.getElementById("oi-over").style.display), "none");
console.log("it goes on while the app is frozen");
await close();
server.close();
