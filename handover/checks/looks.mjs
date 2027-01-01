// Plays the same with both builds, and compares what's on screen: node looks.mjs demo
import { launch, serve, shows } from "/home/user/oi-ui/tools/serve.mjs";
import { writeFileSync } from "node:fs";
const demo = process.argv[2] ?? "virtualisation", S = "SCRATCH";
const nap = (ms) => new Promise((ok) => setTimeout(ok, ms));
const shot = {};
const { browser, close } = await launch();
for (const v of (process.argv[3]??"fix,instr").split(",")) {
  const server = await serve(`${S}/${v}/dist`);
  const page = await (await browser.newContext({ viewport: { width: 900, height: 620 } })).newPage();
  const wrong = [];
  page.on("pageerror", (e) => wrong.push(e.message));
  page.on("console", (m) => ["warning", "error"].includes(m.type()) && wrong.push(m.text()));
  const t = Date.now();
  await page.goto(`${server.url}${demo}/`);
  try { await shows(page, demo === "virtualisation" ? 'Text "#' : "TextField", 15000) } catch (e) { wrong.push("never showed: " + e.message) }
  await nap(1500);
  const take = async (n) => writeFileSync(`${S}/look-${v}-${n}.png`, (shot[v + n] = await page.screenshot()));
  await take("start");
  await page.mouse.move(450, 400);
  for (let i = 0; i < 20; i++) { await page.mouse.wheel(0, 97); await nap(16) }
  await nap(1200);
  await take("scrolled");
  if (demo === "virtualisation") {
    const busy = page.workers()[0].evaluate(() => { const t = performance.now(); while (performance.now() - t < 1500); });
    await nap(100);
    for (let i = 0; i < 8; i++) { await page.mouse.wheel(0, 40); await nap(16) }
    await nap(300); await take("frozen"); await busy; await nap(800); await take("thawed");
  }
  console.log(v, wrong.length ? wrong.slice(0, 5) : "nothing wrong", await page.evaluate(() => window.oi?.("stats")));
  await page.close(); server.close();
}
await close();
if (shot.fixstart && shot.instrstart) for (const k of Object.keys(shot).filter((k) => k.startsWith("fix"))) console.log(k.slice(3), shot[k].equals(shot["instr" + k.slice(3)]) ? "the same picture" : "DIFFERENT");
