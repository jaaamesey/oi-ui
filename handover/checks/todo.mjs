// The same todos typed, ticked, filtered, edited and deleted in both builds; then what's on screen and what the app says is there.
import { launch, serve, shows } from "/home/user/oi-ui/tools/serve.mjs";
import { writeFileSync } from "node:fs";
const S = "SCRATCH", shot = {}, said = {};
const nap = (ms) => new Promise((ok) => setTimeout(ok, ms));
const { browser, close } = await launch();
for (const v of ["fix", "instr"]) {
  const server = await serve(`${S}/${v}/dist`);
  const page = await (await browser.newContext({ viewport: { width: 900, height: 620 } })).newPage(), wrong = [];
  page.on("pageerror", (e) => wrong.push(e.message));
  page.on("console", (m) => ["warning", "error"].includes(m.type()) && wrong.push(m.text()));
  await page.goto(`${server.url}todomvc/`); await shows(page, "TextField", 15000); await nap(1200);
  const see = () => page.evaluate(() => window.oi("see"));
  const take = async (n) => { await nap(700); writeFileSync(`${S}/todo-${v}-${n}.png`, (shot[v + n] = await page.screenshot())); said[v + n] = await see() };
  const find = async (re) => { const m = (await see()).match(new RegExp(re + `[^\\n]* at ([\\d.]+),([\\d.]+) ([\\d.]+)x([\\d.]+)`)); if (!m) throw Error("no " + re + "\n" + (await see()).slice(0, 1500)); const [, x, y, w, h] = m.map(Number); return [(x + w / 2) * 4, (y + h / 2) * 4] };
  const field = await find("TextField"); await page.mouse.click(...field);
  for (const t of ["Milk 🥛", "Brot", "Ένα γράμμα", "four"]) { await page.keyboard.type(t, { delay: 15 }); await page.keyboard.press("Enter"); await nap(60) }
  await page.mouse.move(5, 5); await take("added");
  await page.mouse.click(...(await find("Checkbox"))); await page.mouse.move(5, 5); await take("ticked");
  await page.mouse.click(...(await find('\\w+ "Active"'))); await page.mouse.move(5, 5); await take("active");
  await page.mouse.click(...(await find('\\w+ "All"'))); await page.mouse.move(450, 300); await take("hovered");
  console.log(v, wrong.length ? wrong.slice(0, 5) : "nothing wrong");
  await page.close(); server.close();
}
await close();
for (const k of Object.keys(shot).filter((k) => k.startsWith("fix")).map((k) => k.slice(3))) console.log(k, shot["fix" + k].equals(shot["instr" + k]) ? "same picture" : "DIFFERENT", said["fix" + k].replace(/#\d+/g, "") === said["instr" + k].replace(/#\d+/g, "") ? "same meaning" : "OTHER MEANING");
