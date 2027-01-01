// Whether the fixed build goes to rest, and how often each half asks for a frame and sends something while something goes on.
import { launch, serve, shows } from "/home/user/oi-ui/tools/serve.mjs";
const S = "SCRATCH", nap = (ms) => new Promise((ok) => setTimeout(ok, ms));
const { browser, close } = await launch();
const server = await serve(`${S}/${process.argv[2]}/dist`);
const count = () => {
  self.did = { raf: 0, sent: 0 };
  const raf = self.requestAnimationFrame.bind(self); self.requestAnimationFrame = (f) => { did.raf++; return raf(f) };
  const own = typeof Window === "undefined" ? self : Worker.prototype, post = own.postMessage;
  own.postMessage = function (...a) { did.sent++; return post.apply(this, a) };
};
for (const demo of ["virtualisation", "todomvc"]) {
  const page = await (await browser.newContext({ viewport: { width: 900, height: 620 } })).newPage(), wrong = [];
  page.on("pageerror", (e) => wrong.push(e.message));
  page.on("console", (m) => ["warning", "error"].includes(m.type()) && wrong.push(m.text()));
  await page.goto(`${server.url}${demo}/`); await shows(page, demo === "todomvc" ? "TextField" : 'Text "#', 15000); await nap(2500);
  const w = page.workers()[0]; await page.evaluate(count); await w.evaluate(count);
  const get = async (n, t) => { await nap(t); console.log(demo, n.padEnd(22), "page", JSON.stringify(await page.evaluate(() => { const d = did; did = { raf: 0, sent: 0 }; return d })), "app", JSON.stringify(await w.evaluate(() => { const d = did; did = { raf: 0, sent: 0 }; return d }))) };
  if (demo === "todomvc") {
    await get("nothing for 1 s", 1000); await page.keyboard.type("a"); await get("a letter, 200 ms", 200); await page.keyboard.type("b"); await page.keyboard.press("Enter"); await get("letter and Enter, 600 ms", 600);
    await page.mouse.move(450, 300); await get("hover, 400 ms", 400); await page.mouse.down(); await page.mouse.up(); await get("click, 600 ms", 600);
  } else { await get("nothing for 1 s", 1000); await page.mouse.move(450, 400); await get("moved there", 400); for (let i = 0; i < 20; i++) { await page.mouse.wheel(0, 60); await nap(16) } await get("20 wheel steps", 500); await get("nothing for 1 s", 1000) }
  console.log(demo, wrong.length ? wrong : "nothing wrong");
}
await close(); process.exit(0);
