// Bundles each app into dist/bench/<name>, minified, as you'd ship it.
import { build } from "esbuild";
import { transformAsync } from "@babel/core";
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";

const solid = { name: "solid", setup: (b) => b.onLoad({ filter: /solid\.jsx$/ }, async ({ path }) =>
  ({ contents: (await transformAsync(await readFile(path, "utf8"), { presets: ["solid"], configFile: false })).code })) };
for (const app of ["react", "solid"]) {
  const out = `../dist/bench/${app}`;
  await mkdir(out, { recursive: true });
  await build({ entryPoints: [`apps/${app}.jsx`], outfile: `${out}/app.js`, bundle: true, minify: true, format: "esm", jsx: "automatic",
    define: { "process.env.NODE_ENV": '"production"' }, plugins: app === "solid" ? [solid] : [] });
  await copyFile("node_modules/todomvc-app-css/index.css", `${out}/app.css`);
  await writeFile(`${out}/index.html`, `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${app}</title><link rel="stylesheet" href="app.css"><body><div id="app"></div><script type="module" src="app.js"></script></body></html>`);
}
