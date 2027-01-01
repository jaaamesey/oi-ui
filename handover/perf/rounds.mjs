// Runs parts of designs in turns, each round in a new order, and does any run again that others disturbed.
// Usage: node rounds.mjs OUT.jsonl ROUNDS "a2 a2x b" "work todo" [plain|real]
import { appendFileSync } from "node:fs";
import { execFileSync, execSync } from "node:child_process";
const P = new URL(".", import.meta.url).pathname, [out, rounds, designs, parts, shader = "plain"] = process.argv.slice(2);
const mixed = (v) => v.map((x) => [Math.random(), x]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
for (let round = 1; round <= +rounds; round++) for (const part of mixed(parts.split(" "))) for (const d of mixed(designs.split(" "))) for (let turn = 1; turn <= 4; turn++) {
  let r;
  try { r = JSON.parse(execFileSync("node", [`${P}run.mjs`, d, part, shader], { encoding: "utf8", timeout: 90000, env: { ...process.env, SHOT: `${P}shots/${d}-${shader}-${round}` } }).trim().split("\n").at(-1)) }
  catch (e) { appendFileSync(`${out}.failed`, `${d} ${part} ${round}: ${String(e.stderr || e).slice(-500)}\n`); continue }
  const ok = r.disturbed.cores <= 0.15;
  appendFileSync(ok ? out : `${out}.disturbed`, JSON.stringify({ round, ...r }) + "\n");
  if (ok) break;
}
appendFileSync(`${out}.log`, "done\n");
