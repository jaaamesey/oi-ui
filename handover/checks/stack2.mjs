import { open, serve, sleep } from "../perf/lib.mjs";
import { readdirSync, readFileSync } from "node:fs";
import { execSync } from "node:child_process";
const s = await serve(process.argv[2], true), b = await open();
await b.page.goto(s.url + "virtualisation/"); await sleep(3000);
const gpu = b.processes().find((p) => p.type === "gpu-process").pid;
const ms = (t) => +readFileSync(`/proc/${gpu}/task/${t}/schedstat`, "utf8").split(" ")[0] / 1e6;
await b.page.mouse.move(300, 400);
const ids = readdirSync(`/proc/${gpu}/task`), a = new Map(ids.map((t) => [t, ms(t)]));
let stop = false; const scroll = (async () => { while (!stop) { await b.page.mouse.wheel(0, 40); await sleep(16) } })();
await sleep(1000);
const top = ids.filter((t) => readFileSync(`/proc/${gpu}/task/${t}/comm`, "utf8").trim() === "chrome").map((t) => [t, ms(t) - a.get(t)]).sort((x, y) => y[1] - x[1]).slice(0, 3);
console.log(top);
for (let i = 0; i < 6; i++) {
  const t = top[0][0];
  const out = execSync(`gdb -p ${t} -batch -ex "info proc" -ex "thread find LWP ${t}" -ex "thread apply all -q bt 7" 2>&1 || true`, { maxBuffer: 1 << 28 }).toString();
  const at = out.indexOf(`LWP ${t})`, out.indexOf("Thread", out.indexOf("process")));
  const lines = out.split("\n"); const k = lines.findIndex((l) => l.startsWith("Thread ") && l.includes(`LWP ${t})`));
  console.log(lines.slice(k, k + 8).join("\n"));
}
stop = true; await scroll;
console.log(execSync(`grep -E "swiftshader|libvk" /proc/${gpu}/maps | head -4`).toString());
await b.close(); s.close();
