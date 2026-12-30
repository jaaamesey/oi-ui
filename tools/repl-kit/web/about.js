// What each name in a program is, and where it comes from: from rustc's `-Zunpretty=thir-flat`, which has the type and the place of every
// expression, and from kit/about.json, which index.py makes of oi-ui itself.

/** The block that starts on line `at`: what's in it by name, each as the lines it takes up. */
function fields(lines, at) {
  const deep = lines[at].search(/\S/) + 4, out = {};
  let i = at + 1, name;
  for (; i < lines.length; i++) {
    const l = lines[i], d = l.search(/\S/);
    if (d < deep) break;
    const m = d === deep && l.match(/^ *(\w+): (.*)$/);
    if (m) { name = m[1]; out[name] = [m[2]] } else if (name) out[name].push(l.trim());
  }
  return out;
}
const PLACE = /^\/work\/main\.rs:(\d+):(\d+): (\d+):(\d+) /, LOCAL = /HirId\((.*?\)\.\d+)\)/, DEF = /DefId\(\d+:\d+ ~ (\w+)\[\w+\]::([^)]*)\)/;
/** A type as someone would write it. */
const short = (type) => type.replace(/,?$/, "").replace(/, [\w:]*alloc::Global/g, "").replace(/'\{erased\} ?/g, "").replace(/\b(?:\w+::)+(?=\w)/g, "").replace(/(\d)_\w+/g, "$1").replace(/<\(\)(, \(\))*>/g, "")
  .replace(/^NotMut<(.*)>$|^Held<(.*)>$/, "$1$2");
const unwrapped = (type) => type.match(/^Signal<(.*)>$/)?.[1] ?? type;

/** Lists `{ line, col, endLine, endCol, title, docs, from }`: what's to say about each name in `source`. */
export function about(thir, source, library) {
  // rustc counts letters, and to JavaScript an emoji is two.
  const lines = thir.split("\n"), code = source.replace(/[\u{10000}-\u{10ffff}]/gu, "□").split("\n"), found = new Map(), locals = new Map(), uses = [], returns = new Map();
  /** One name, unless something is known of it already. What's said first is what's surest. */
  const say = (line, col, length, what) => {
    const key = `${line}:${col}`;
    if (what && !found.has(key)) found.set(key, { line, col, endLine: line, endCol: col + length, docs: "", from: "", ...what });
  };
  /** Where something of the program's own is written, and the remarks above it. */
  const own = (name, start) => {
    const at = code.findIndex((l) => start.test(l));
    if (at < 0) return;
    const remarks = [];
    for (let i = at - 1; i >= 0 && /^\s*(\/\/\/|#\[)/.test(code[i]); i--) if (!code[i].includes("#[")) remarks.unshift(code[i].trim().slice(3).trim());
    const all = code.slice(at, at + 30).join("\n").trimStart(), type = all.match(/^(pub )?(struct|enum) [^;{]*(;|\{[^}]*(\{[^}]*\}[^}]*)*\})/)?.[0].replace(/\s+/g, " ");
    if (type?.length < 160) return { title: type.replace(/;$/, ""), docs: remarks.join(" "), from: `line ${at + 1}` };
    let deep = 0, text = "";
    // As far as the brackets go, up to what it's made of.
    for (const c of all) {
      if (deep === 0 && (c === "=" || c === "{" || c === ";")) break;
      if ("([".includes(c)) deep++;
      if (")]".includes(c)) deep--;
      text += c;
    }
    return { title: text.replace(/\s+/g, " ").trim(), docs: remarks.join(" "), from: `line ${at + 1}` };
  };
  const component = (name) => own(name, new RegExp(`^\\s+(pub )?${name}\\s*(\\(|=)`)) ?? entry(`<${name}>`);
  const entry = (key) => {
    const e = library[key];
    return e && { title: e[0], docs: e[1], from: e[2].replace(/^crates\/([\w-]+)\/src\//, "$1, ") };
  };
  const types = new Map(Object.entries(library).filter(([, e]) => /^(struct|enum|trait|type) /.test(e[0])).map(([k]) => [k.split("::").pop(), k]));

  const text = (p) => p.line === p.endLine ? code[p.line - 1]?.slice(p.col - 1, p.endCol - 1) ?? "" : "";
  const place = (span) => {
    const m = span?.[0].match(PLACE);
    return m && { line: +m[1], col: +m[2], endLine: +m[3], endCol: +m[4] };
  };
  const names = [];
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (/^\s*(\w+: )?Pat \{$/.test(l)) {
      const { ty, kind, span } = fields(lines, i), p = place(span);
      if (!p || kind?.[0] !== "Binding {") continue;
      const id = kind.join(" ").match(LOCAL)?.[1], name = text(p).match(/\w+$/)?.[0];
      // Most of what `ui!` adds is all over something else, and not one name.
      if (id && kind[1] === `name: "${name}",` && /^(mut |ref |untracked )*\w+$/.test(text(p))) locals.set(id, { name, type: short(ty[0]), ...p });
    } else if (l === "        Expr {") {
      const { ty, kind, span } = fields(lines, i), p = place(span);
      if (!p || !kind) continue;
      const all = kind.join(" "), what = kind[0], type = ty.join(" "), at = `${p.line}:${p.col}`;
      if (/^(VarRef|UpvarRef) /.test(what)) uses.push({ p, id: [...all.matchAll(new RegExp(LOCAL, "g"))].pop()?.[1] });
      else if (what.startsWith("Call ")) {
        const f = all.match(/fn_span: \/work\/main\.rs:(\d+:\d+):/)?.[1];
        if (f && !returns.has(f)) returns.set(f, short(type));
        names.push({ p, type });
      } else if (what.startsWith("ZstLiteral") && type.startsWith("FnDef(")) {
        const [, crate, path] = type.match(DEF) ?? [], of = path?.endsWith("element::component") && type.match(/value: \[ ([\w:]+)/)?.[1];
        names.push({ p, at, crate, path, of });
      } else if (what.startsWith("NamedConst")) { const [, crate, path] = all.match(DEF) ?? []; names.push({ p, at, crate, path }) }
      else if (/^(Field|Adt)/.test(what)) names.push({ p, type });
    }
  }

  const local = (l) => {
    const line = code[l.line - 1], word = text(l);
    // `mut count := 0` says more than the type by itself.
    return { title: `${/^mut /.test(word) || /\bmut $/.test(line.slice(0, l.col - 1)) ? "mut " : ""}${l.name}: ${unwrapped(l.type)}`, docs: "", from: `line ${l.line}: ${line.trim()}` };
  };
  // A row is looked at before there's a signal of it.
  const signals = (l) => l.type.startsWith("Signal<") ? 0 : 1;
  for (const l of [...locals.values()].sort((a, b) => signals(a) - signals(b))) say(l.line, l.endCol - l.name.length, l.name.length, { ...local(l), from: `line ${l.line}` });
  for (const { p, id } of uses) {
    const l = locals.get(id), t = text(p);
    if (!l) continue;
    if (t === l.name) say(p.line, p.col, t.length, local(l));
    // In a string all there is to go by is that it's somewhere in there.
    else if (t.startsWith('"')) for (const m of t.matchAll(new RegExp(`\\{(${l.name})\\b`, "g"))) say(p.line, p.col + m.index + 1, l.name.length, local(l));
  }
  for (const { p, at, crate, path, of } of names) {
    if (!path) continue;
    const word = text(p).match(/^(?:\w+(?:::<.*>)?::)*(\w+)$/)?.[1], last = path.split("::").pop();
    if (!word) continue;
    const col = p.endCol - word.length, name = last.replace(/\{.*/, "");
    if (of) { say(p.line, col, word.length, component(of.split("::").pop())); continue }
    // Only what's written there itself, not what `ui!` does with it.
    if (word.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`) !== name && word !== name) continue;
    const on = returns.get(at)?.replace(/<.*/, "");
    if (crate === "repl") say(p.line, col, word.length, own(name, new RegExp(`^\\s*(pub )?(const )?fn ${name}\\b`)) ?? (on && propOf(on, name)));
    else say(p.line, col, word.length, entry(`<${on}.${name}>`) ?? (path.startsWith("element::{impl") && on === "Props" ? entry(`prop ${name}`) : null) ?? entry(`${crate}::${path}`)
      ?? { title: `${name}(..)${on && on !== "()" ? ` -> ${returns.get(at)}` : ""}`, from: `${crate}::${path.replace(/::\{impl#\d+\}/, "")}` });
  }
  function propOf(on, name) {
    const of = component(on), prop = of?.title.match(new RegExp(`[(,] ?((?:mut )?${name}\\b[^,)]*)`))?.[1];
    return prop && { title: prop, from: of.from };
  }
  for (const { p, type } of names) {
    const t = text(p);
    if (!type || !/^[\w.:]+$/.test(t) || !/[.:]/.test(t)) continue;
    const word = t.match(/\w+$/)?.[0];
    if (word) say(p.line, p.endCol - word.length, word.length, { title: `${t}: ${unwrapped(short(type))}` });
  }
  // What no expression is made of: elements, words like `center`, and types.
  code.forEach((l, i) => {
    for (const m of l.matchAll(/"(?:[^"\\]|\\.)*"|\/\/.*|(<\/?)?\b([A-Za-z_]\w*)/g)) {
      const word = m[2];
      if (!word) continue;
      const col = m.index + 1 + (m[1]?.length ?? 0);
      if (m[1]) say(i + 1, col, word.length, /^[A-Z]/.test(word) ? component(word) : entry(`<${word}>`));
      else if (l[m.index - 1] === "=") say(i + 1, col, word.length, entry(`oi_ui::element::kw::${word}`));
      else if (/^[A-Z]/.test(word)) say(i + 1, col, word.length, own(word, new RegExp(`^\\s*(pub )?(struct|enum|type|trait) ${word}\\b`)) ?? own(word, new RegExp(`^    ${word}\\(`)) ?? (types.has(word) ? entry(types.get(word)) : null));
    }
  });
  return [...found.values()];
}
