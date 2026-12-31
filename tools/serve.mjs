// Shared by the browser tools: a static server, and a Chromium that really shows WebGPU without a GPU.
import { createRequire } from "node:module";
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
const { chromium } = createRequire(import.meta.url)("playwright");
const types = { html: "text/html", js: "text/javascript", css: "text/css", wasm: "application/wasm" };

/** `instead` has what to say for some paths rather than what's in the folder. */
export async function serve(dir, instead = {}) {
  const server = createServer(async (q, r) => {
    const path = q.url.split("?")[0].replace(/\/$/, "/index.html");
    try {
      const body = instead[path] ?? (await readFile(join(dir, path)));
      r.writeHead(200, { "content-type": types[path.split(".").pop()] ?? "text/plain", "access-control-allow-origin": "*" }).end(body);
    } catch { r.writeHead(404).end() }
  });
  await new Promise((ok) => server.listen(0, ok));
  return { url: `http://localhost:${server.address().port}/`, close: () => server.close() };
}

// Headless Chromium shows software WebGPU canvases as blank, so this runs a headed one on a virtual display.
export async function launch(args = []) {
  let xvfb;
  if (process.platform === "linux" && !process.env.DISPLAY) {
    xvfb = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", "2400x2400x24"], { stdio: ["ignore", "ignore", "ignore", "pipe"] });
    process.env.DISPLAY = ":" + (await new Promise((ok, no) => { xvfb.on("error", no); xvfb.stdio[3].once("data", (d) => ok(String(d).trim())) }));
  }
  const browser = await chromium.launch({
    headless: false,
    args: ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--use-vulkan=swiftshader", "--enable-features=Vulkan", ...args],
  });
  return { browser, close: async () => { await browser.close(); if (xvfb) { xvfb.kill(); delete process.env.DISPLAY } } };
}

/** Waits until the app in `page` says it shows `what`. `waitForFunction` would take a promise for a yes. */
export async function shows(page, what, patience = 20000) {
  const end = Date.now() + patience;
  // Nothing answers in a page that's about to load again.
  while (!(await page.evaluate(() => window.oi?.("see")).catch(() => ""))?.includes(what)) {
    if (Date.now() > end) throw new Error(`the app doesn't show ${what}`);
    await page.waitForTimeout(50);
  }
}
