// Which threads of the graphics process work during a fling. Not a measurement to compare by: it's to find where the time goes.
import { open, serve, sleep } from "../perf/lib.mjs";
import { readdirSync, readFileSync } from "node:fs";
import { execSync } from "node:child_process";
const [dir] = process.argv.slice(2);
const s = await serve(dir, true), b = await open();
await b.page.goto(s.url + "virtualisation/"); await sleep(3000);
const gpu = b.processes().find((p) => p.type === "gpu-process").pid;
const all = () => new Map(readdirSync(`/proc/${gpu}/task`).map((t) => [t, [readFileSync(`/proc/${gpu}/task/${t}/comm`, "utf8").trim(), +readFileSync(`/proc/${gpu}/task/${t}/schedstat`, "utf8").split(" ")[0] / 1e6]]));
await b.page.mouse.move(300, 400); 
const a = all(); let stop = false;
const scroll = (async () => { while (!stop) { await b.page.mouse.wheel(0, 40); await sleep(16) } })();
const stacks = {};
await sleep(1500);
const z = all();
for (let i = 0; i < 12; i++) {
  const out = execSync(`gdb -p ${gpu} -batch -ex "thread apply all bt 14" 2>/dev/null || true`, { maxBuffer: 1 << 28 }).toString();
  for (const t of out.split(/\nThread /).slice(1)) {
    const f = [...t.matchAll(/^#\d+\s+(?:0x\w+ in )?(.+?) \(/gm)].map((m) => m[1]);
    if (!f.length || /epoll_wait|futex|poll|cond_wait|__syscall_cancel|select|syscall/.test(f.slice(0, 3).join())) continue;
    const k = t.match(/"([^"]*)"/)?.[1] + ": " + f.slice(0, 8).join(" < "); stacks[k] = (stacks[k] ?? 0) + 1
  }
}
stop = true; await scroll;
const d = [...z].map(([t, [n, ms]]) => [n, t, +(ms - (a.get(t)?.[1] ?? 0)).toFixed(0)]).filter((x) => x[2] > 3).sort((x, y) => y[2] - x[2]);
console.log(dir, "main", gpu); for (const x of d.slice(0, 14)) console.log(x.join("\t"));
console.log(Object.entries(stacks).sort((x, y) => y[1] - x[1]).slice(0, 12).map(([k, n]) => n + " " + k).join("\n"));
await b.close(); s.close();
