// What mirroring the interface to the DOM costs: the same chores with it on and off by turns, in one page.
// Usage: node tools/mirror-cost.mjs [rows=1000]
import { launch, serve } from "./serve.mjs";
const n = Number(process.argv[2] ?? 1000);
const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const server = await serve("dist/todomvc");
const { browser, close } = await launch();
const page = await browser.newPage({ viewport: { width: 1000, height: 720 } });
const cdp = await page.context().newCDPSession(page);
await cdp.send("Performance.enable", { timeDomain: "threadTicks" });
const cpu = async () => (await cdp.send("Performance.getMetrics")).metrics.find((m) => m.name === "TaskDuration").value * 1000;
await page.addInitScript((s) => localStorage.setItem("todos", s), Array.from({ length: n }, (_, i) => `-Todo number ${i}`).join("\n"));
await page.goto(server.url);
await page.waitForFunction(() => window.oi?.("see").includes("TextField"));
await page.evaluate(() => window.oi("mirror on"));
await sleep(500);
const b = await page.getByRole("checkbox", { name: "Todo number 1", exact: true }).boundingBox();
const all = {
  "nothing": async () => {},
  "type a letter": () => page.keyboard.press("a"),
  "toggle one": () => page.mouse.click(b.x + 5, b.y + 5),
  // Sent from inside the page, at the pace of a real wheel, however slowly this machine draws.
  "scroll 60 steps": (i) => page.evaluate(async (dy) => {
    for (let k = 0; k < 60; k++) { document.querySelector("#oi-pad").dispatchEvent(new WheelEvent("wheel", { deltaY: dy, clientX: 500, clientY: 400, bubbles: true, cancelable: true })); await new Promise((ok) => setTimeout(ok, 16)) }
  }, i % 4 < 2 ? 60 : -60),
  "switch filter": (i) => page.evaluate((h) => { location.hash = h }, i % 4 < 2 ? "#/active" : "#/"),
};
// Up to a minute each: `node tools/mirror-cost.mjs 1000 scroll`
const chores = Object.fromEntries(Object.entries(all).filter(([k]) => k.includes(process.argv[3] ?? "")));
console.log(`${n} todos, ms of main-thread CPU, ${await page.evaluate(() => document.querySelectorAll("[data-oi]").length)} mirrored elements`);
for (const [name, act] of Object.entries(chores)) {
  const got = { on: [], off: [] };
  for (let i = 0; i < (name.startsWith("scroll") ? 12 : 20); i++) {
    const way = i % 2 ? "off" : "on";
    await page.evaluate((w) => window.oi("mirror " + w), way);
    await act(i - 1); await sleep(180); // Settles into this way of working first.
    const from = await cpu();
    await act(i);
    await sleep(220);
    got[way].push(await cpu() - from);
  }
  console.log(name.padEnd(18), ...Object.entries(got).map(([k, v]) => `${k} ${median(v).toFixed(2)}`.padEnd(12)));
}
await close(); server.close();
