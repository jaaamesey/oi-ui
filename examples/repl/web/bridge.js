// Between the interface and the two things that aren't oi: the compiler, and the page that runs what it makes.
let latest = 0, tell = () => {};

// A program can't be taken out of a page again, so each gets a page of its own.
let page, used;
function open() {
  const old = document.getElementById("preview"), frame = old.cloneNode();
  page = { frame, ready: new Promise((ok) => { frame.onready = ok }) };
  used = false;
  old.replaceWith(frame);
}
open();

/** Says what's wrong with a program and what the names in it are, without running it. */
export async function check(source, to) {
  try {
    const found = await (await import("./compiler.js")).check(source);
    if (!found) return; // Something else is looked at by now.
    const { errors, names } = found;
    for (const e of errors) problem(e, to);
    for (const n of names) to("name", [n.title, n.docs, n.from].join("\0"), [n.line, n.col, n.endLine, n.endCol]);
    to("checked", "", []);
  } catch (e) { console.warn(`couldn't check: ${e?.message ?? e}`) }
}
const problem = (e, to) => to("problem", e.message, [e.line, e.col, e.endLine, e.endCol, e.level === "error" ? 1 : 0]);

let library, asked = 0;
/** Says what could be written at `at`: each by its name and what's to say about it, with how much of a word that takes the place of. */
export async function complete(source, at, byHand, to) {
  const mine = ++asked;
  try {
    const kit = (name) => fetch(new URL(`./kit/${name}.json`, import.meta.url)).then((r) => { if (!r.ok) throw new Error(`${name}: ${r.status}`); return r.json() });
    library ??= Promise.all([kit("about"), kit("suggest")]).then(([about, suggest]) => ({ about, suggest }));
    const [{ complete }, { type }] = await Promise.all([import("./complete.js"), import("./compiler.js")]);
    const found = await complete(source, at, await library, type, byHand);
    if (mine !== asked) return; // Something else is asked by now.
    const bytes = (text) => new TextEncoder().encode(text).length;
    for (const i of found?.items ?? []) to([i.name, i.put, i.title, i.docs, i.from].join("\0"), [bytes(source.slice(found.from, at)), bytes(i.put.slice(0, i.caret))]);
    to("", []);
  } catch (e) { library = undefined; console.warn(`couldn't suggest anything: ${e?.message ?? e}`) }
}

let changes = false;
/** Whether the program shows what each of its frames draws. Each new one has to be told. */
export function show(on) {
  if (on === changes) return;
  changes = on;
  tellPage();
}
const tellPage = () => page.frame.contentWindow.postMessage({ changes }, "*");

export async function build(source, to) {
  const mine = ++latest;
  const say = (...news) => { if (mine === latest) to(...news) };
  tell = say;
  try {
    const { compile } = await import("./compiler.js");
    const made = await compile(source, ({ stage, done, total }) => say("building", stage, [done, total]));
    if (mine !== latest || !made) return;
    const { wasm, errors } = made;
    for (const e of errors ?? []) problem(e, say);
    if (!wasm) return say("failed", "", []);
    say("starting", "", []);
    if (used) open();
    await page.ready;
    if (mine !== latest) return;
    used = true;
    page.frame.contentWindow.postMessage({ wasm }, "*");
  } catch (e) { say("stopped", `Compiler error: ${e?.message ?? e}`, []) }
}

addEventListener("message", ({ source, data }) => {
  if (source !== page.frame.contentWindow) return;
  if (data.ready) page.frame.onready();
  if (data.running) { if (changes) tellPage(); tell("running", "", []) }
  if (data.panicked) tell("stopped", data.panicked, []);
});
