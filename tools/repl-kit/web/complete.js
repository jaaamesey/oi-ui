// What someone could be about to write: from what's before the caret, from kit/suggest.json, which index.py makes of oi-ui and std, and after
// a dot from rustc, as only that knows what type something has.

const WORD = /[\p{L}\p{N}_]/u, KEYWORDS = ["if", "else", "for", "in", "match", "mut", "let", "enum", "struct", "fn", "return", "true", "false", "as", "while", "loop", "break", "continue", "move"];
const TYPES = ["bool", "i32", "u8", "u32", "u64", "usize", "f32", "f64", "char", "str", "Vec", "Option", "Result"];
/** What people mostly want of something, which goes before the rest of what it has. */
const COMMON = ("push len is_empty iter map filter collect max min clamp abs contains get first last insert remove retain pop sort join enumerate any all find sum rev take skip zip"
  + " trim split chars lines replace starts_with to_uppercase to_lowercase unwrap_or is_some is_none ok clone into").split(" ");
/** What stands in for a name when rustc is asked what it's a name in. */
const HOLE = "__oi";

const snake = (s) => s.replace(/(?<=.)[A-Z]/g, "_$&").toLowerCase(), camel = (s) => s.replace(/_(\w)/g, (_, c) => c.toUpperCase());
/** Where the bracket that opens at `at` closes, or the end. */
function closing(code, at) {
  for (let deep = 0, i = at; i < code.length; i++) {
    if (code[i] === '"') { i = pastText(code, i) - 1; continue }
    if ("([{<".includes(code[i])) deep++;
    if (")]}".includes(code[i]) || code[i] === ">" && !"-=".includes(code[i - 1])) if (--deep === 0) return i;
  }
  return code.length;
}
function pastText(code, at) {
  for (let i = at + 1; i < code.length; i++) if (code[i] === "\\") i++; else if (code[i] === '"') return i + 1;
  return code.length;
}
/** `text` where commas split it, unless they're in brackets. */
function parts(text) {
  const out = [""];
  let deep = 0, last = "";
  for (const c of text) {
    if ("([{<".includes(c)) deep++;
    if (")]}".includes(c) || c === ">" && !"-=".includes(last)) deep--;
    if (c === "," && deep === 0) out.push(""); else out[out.length - 1] += c;
    last = c;
  }
  return out.map((p) => p.trim()).filter(Boolean);
}
/** `mut a: i32 = 0, b: T` as what each is called, has for a type, and looks like. */
const params = (text) => parts(text).map((p) => {
  const [, mut, name, type, start] = p.match(/^(mut\s+)?(\w+)\s*(?::\s*(.*?))?(?:\s*=\s*([^=].*))?$/s) ?? [];
  return name && { name, mut: !!mut, title: p.replace(/\s+/g, " "), type: type ?? (/^(true|false)$/.test(start) ? "bool" : /^"/.test(start) ? "Str" : "Num") };
}).filter(Boolean);
/** The names a pattern gives to things. */
const named = (pattern) => [...pattern.replace(/"[^"]*"/g, "").replace(/(\{[^}]*\})|(?<!:):(?!:)[^,|)]+/g, (all, inside) => inside ? inside.replace(/\w+\s*:/g, "") : "").matchAll(/(\bmut\s+)?(?<![\w:.])([a-z_]\w*)\b(?!\s*(::|\())/g)]
  .filter((m) => !KEYWORDS.includes(m[2]) && m[2] !== "_").map((m) => ({ name: m[2], mut: !!m[1] }));

/** Goes through `code` up to `end`, and says what's open there, innermost last, and what has a name in each of those.
 *  `wrong` is whether something closed that wasn't open. */
export function scan(code, end = code.length) {
  const open = [{ is: "file", names: [] }];
  let next = [], wrong = false, i = 0, line = 0;
  const top = () => open[open.length - 1];
  const push = (is, more) => open.push({ is, at: i, names: [], ...more });
  /** Closes the nearest `is`, and with it what someone left open inside. */
  const pop = (...is) => {
    const at = open.findLastIndex((o) => is.includes(o.is));
    if (at < 0 || at < open.length - 1) wrong = true;
    if (at > 0) open.length = at;
  };
  const name = (names, title, more) => { for (const n of names) top().names.push({ title, ...n, ...more }) };
  const lineAt = (at) => code.slice(code.lastIndexOf("\n", at - 1) + 1, (code.indexOf("\n", at) + 1 || code.length + 1) - 1).trim();
  while (i < end) {
    const c = code[i], rest = code.slice(i, i + 400), o = top();
    if (o.is === "text") {
      if (c === "\\") i += 2;
      else if (c === '"') { pop("text"); i++ }
      else if (rest.startsWith("{{") || rest.startsWith("}}")) i += 2;
      else if (c === "{") { push("slot"); i++ }
      else i++;
      continue;
    }
    if (c === "\n") {
      line = i + 1;
      const [, component, , after] = ["ui", "body"].includes(o.is) && code.slice(line, line + 400).match(/^(?: {4}|\t)?(?:pub )?([A-Z]\w*)\s*(?:(\()|(=)[^=>])/) || [];
      if (component) {
        if (o.is === "body") pop("body");
        push("body", { names: [] });
        const from = code.indexOf("(", line);
        if (!after) name(params(code.slice(from + 1, closing(code, from))));
      }
      i++;
    } else if (rest.startsWith("//") || rest.startsWith("/*")) {
      const to = rest[1] === "/" ? code.indexOf("\n", i) : code.indexOf("*/", i) + 1 && code.indexOf("*/", i) + 2;
      if (to <= 0 || to > end || rest[1] === "/" && to === end) { if (end < code.length || rest[1] === "*" && to <= 0 || to === end) push("remark"); return { open, wrong } }
      i = to;
    } else if (c === '"') { push("text"); i++ }
    else if (c === "'") i += rest.match(/^'(\\u\{\w*\}|\\.|[^\\'])'/u)?.[0].length ?? 1;
    else if (WORD.test(c)) {
      const word = rest.match(/^[\p{L}\p{N}_]+/u)[0], before = code.slice(line, i);
      let m;
      if (o.is === "tag" && code[i - 1] !== "=" && !/^\d/.test(word) && word !== "mut" && i + word.length < end) o.props.push(snake(word));
      if (word === "ui" && rest[2] === "!") next.is = "ui";
      else if (word === "let" && (m = rest.match(/^let\s+([^=;]+?)\s*=/))) {
        const names = named(m[1]).map((n) => ({ ...n, title: lineAt(i) }));
        if (/\b(if|while|&&)\s*$/.test(before)) next.push(...names); else name(names);
      } else if (word === "for" && (m = rest.match(/^for\s+(.+?)\s+in\b/))) next.push(...named(m[1]).map((n) => ({ ...n, title: lineAt(i) })));
      else if (word === "fn" && (m = rest.match(/^fn\s+\w+[^(]*\(/))) next.push(...params(code.slice(i + m[0].length, closing(code, i + m[0].length - 1))));
      i += word.length;
      // Whatever it's called has a name from the next line on.
      if (o.is !== "tag" && (m = code.slice(i, i + 200).match(/^(\s*:\s*[^=;\n]+?)?\s*:=/)) && !/[.\w]$/.test(before)) name([{ name: word, mut: /\bmut\s+$/.test(before), after: line }], lineAt(i));
    } else if (rest.startsWith(":=") && code[i - 1 - (code[i - 1] === " ")] === ")") {
      name(named(code.slice(line, i)), lineAt(i));
      i += 2;
    } else if (c === "|" && /(^|[(,={[>|&]|\bmove)\s*$/.test(code.slice(line, i))) {
      const to = rest.indexOf("|", 1);
      if (to < 0) { i++; continue }
      const names = named(rest.slice(1, to)).map((n) => ({ ...n, title: rest.slice(0, to + 1) }));
      if (/^\s*\{/.test(rest.slice(to + 1))) next.push(...names);
      // Without brackets of its own it's over by the end of the line, at the latest.
      else name(names, undefined, { line });
      i = Math.min(end, i + to + 1);
    } else if (rest.startsWith("=>")) {
      let from = i, deep = 0;
      for (; from > line; from--) {
        const b = code[from - 1];
        if (")}]".includes(b)) deep++;
        if ("([{".includes(b) && --deep < 0 || b === "," && deep === 0) break;
      }
      const arm = code.slice(from, i);
      o.names = o.names.filter((n) => !n.arm);
      name(named(arm.replace(/\bif\b.*/s, "")), arm.trim(), { arm: true });
      i += 2;
    } else if (o.is === "tag" && (c === ">" || rest.startsWith("/>"))) {
      const { names } = o;
      pop("tag");
      if (c === ">") push("kids", { names });
      i += c === ">" ? 1 : 2;
    } else if (c === "<" && /^<[\p{L}/]/u.test(rest) && !/[\w:]$/.test(code.slice(line, i)) && open.some((o) => o.is === "ui")) {
      if (rest[1] === "/") {
        const to = code.indexOf(">", i);
        if (to < 0 || to >= end) { push("ending"); return { open, wrong } }
        pop("kids");
        i = to + 1;
      } else { const name = rest.match(/^<([\w:]+)/)?.[1] ?? ""; push("tag", { name, props: [] }); i = Math.min(end, i + 1 + name.length) }
    } else if ("([{".includes(c)) {
      const params = c === "(" && (/\bfn\s+\w+[^(]*$/.test(code.slice(line, i)) || o.is === "body" && /^(\s{4}|\t)?(pub )?[A-Z]\w*$/.test(code.slice(line, i)));
      push(c === "{" ? next.is ?? "{" : c, { names: c === "{" ? [...next] : [], params, declares: c === "{" && (o.declares || /\b(struct|enum)\s+\w[^;{]*$/.test(code.slice(line, i))) });
      if (c === "{") next = [];
      i++;
    } else if (")]".includes(c)) { pop(c === ")" ? "(" : "["); i++ }
    else if (c === "}") { if (o.is === "body") pop("body"); pop("{", "slot", "ui"); i++ }
    // What comes after it says how a number is written, not what it is.
    else if (c === ":" && o.is === "slot" && code[i + 1] !== ":" && code[i - 1] !== ":") { o.written = true; i++ }
    else i++;
  }
  return { open, wrong };
}
const whole = (code) => { const { open, wrong } = scan(code); return !wrong && open.length === 1 };

/** What rustc is to check to find out what's before the dot at `from`: something it can read, even if someone's in the middle of a line. */
export function asking(code, from, to) {
  const before = code.slice(0, from) + HOLE, after = code.slice(to);
  if (whole(before + after) || !/^[ \t)}>\]"/]*(\n|$)/.test(after)) return before + after;
  const line = before.lastIndexOf("\n") + 1, { open } = scan(before);
  const ends = { "{": "}", slot: "}", "(": ")", "[": "]", text: '"', tag: " />", kids: "</>" };
  const closed = open.filter((o) => o.at >= line).reverse().map((o) => ends[o.is] ?? "").join("");
  const at = after.indexOf("\n");
  return [before + closed + after, before + closed + (at < 0 ? "" : after.slice(at))].find(whole) ?? before + after;
}
/** The type that's in what rustc says about that. */
export const answer = (errors) => errors.map((e) => (e.message.match(new RegExp(`\`${HOLE}\`[^\`]*\`([^\`]+)\``)) ?? e.message.match(/^`([^`]+)` is a primitive type/))?.[1]).find(Boolean);

const all = new WeakMap();
/** Where `about` has what oi-ui exports, by its name alone. */
function called(about) {
  if (!all.has(about)) all.set(about, new Map(Object.keys(about).filter((k) => k.startsWith("oi_ui::") && !/::(kw|kind)::|\{/.test(k) && /^(const |fn |struct |enum |type |trait )/.test(about[k][0])).reverse().map((k) => [k.split("::").pop(), k])));
  return all.get(about);
}

/** Someone's own types and functions. */
function own(code) {
  const of = {}, names = [];
  for (const m of code.matchAll(/^[ \t]*(?:pub )?(struct|enum) (\w+)[^{;(\n]*(\{|\()?/gm)) {
    const [all, kind, type, bracket] = m, at = m.index + all.length - 1, has = of[type] ??= {};
    names.push({ name: type, title: `${kind} ${type}`, type: true });
    if (!bracket) continue;
    for (const p of parts(code.slice(at + 1, closing(code, at)).replace(/\/\/.*|#\[.*?\]/g, ""))) {
      const name = p.match(/^(?:pub )?(\w+)/)?.[1];
      if (name) has[name] = [kind === "enum" ? `${type}::${p.replace(/\s+/g, " ")}` : p, "", kind === "struct"];
    }
  }
  for (const m of code.matchAll(/^([ \t]*)impl(?:<.*?>)? (?:\w+ for )?(\w+).*\{$/gm)) {
    const body = code.slice(m.index, closing(code, m.index + m[0].length - 1));
    for (const f of body.matchAll(/^\s*(?:pub )?(fn (\w+).*?) ?\{/gm)) (of[m[2]] ??= {})[f[2]] = [f[1], "", /\(&?(mut )?self\b/.test(f[1])];
  }
  for (const m of code.matchAll(/^(?: {4})?(?:pub )?((?:const )?fn (\w+)[^{]*?|const (\w+)[^;{]*?) ?[{;=]/gm)) names.push({ name: m[2] ?? m[3], title: m[1].replace(/\s+/g, " ") });
  const components = [...code.matchAll(/^(?: {4}|\t)?(?:pub )?([A-Z]\w*)\s*(\(|=[^=>])/gm)].map((m) => {
    const inside = m[2] === "(" ? code.slice(m.index + m[0].length, closing(code, m.index + m[0].length - 1)).replace(/\/\/.*/g, "") : "";
    return { name: m[1], title: `${m[1]}(${inside.trim().replace(/\s+/g, " ").replace(/,$/, "")})`, props: params(inside) };
  });
  return { of, names, components };
}

/** What there is to write at `at`: `{ from, items }`, each `{ name, title, docs, from, put, caret }`, where `put` takes the place of all from
 *  `from` to `at`, and the caret goes to `caret` in it. `typeOf` says what type something in a program has. `byHand` is whether someone
 *  asked, rather than only typed. Resolves to nothing where there's nothing to say. */
export async function complete(code, at, { about, suggest }, typeOf, byHand = false) {
  const part = code.slice(0, at).match(/[\p{L}\p{N}_]*$/u)[0], from = at - part.length, before = code.slice(0, from), line = before.slice(before.lastIndexOf("\n") + 1), here = from - line.length;
  const { open } = scan(code, from), top = open[open.length - 1];
  if (/^\d/.test(part) || ["text", "remark", "ending"].includes(top.is) || top.written) return;
  const mine = own(code), after = code.slice(at), items = new Map();
  const add = (name, title, docs = "", from = "", put = name, caret = put.length) => { if (!items.has(name)) items.set(name, { name, title, docs, from, put, caret }) };
  const place = (file) => file?.replace(/^crates\/([\w-]+)\/src\//, "$1, ") ?? "";
  const known = (key) => about[key] && [about[key][0], about[key][1], place(about[key][2])];
  /** Something that may take brackets, unless they're there already. */
  const call = (name, title, docs, from) => {
    const f = title.match(/^(?:const )?fn \w+(?:<.*?>)?\((?:&?(?:'\w+ )?(?:mut )?self(?:, )?)?(\)?)/) ?? title.match(new RegExp(`::${name}\\(()`));
    const put = f && !/^[({]/.test(after) && !/^\w/.test(after) ? `${name}()` : name;
    // What's before the dot is there already.
    add(name, title.replace(/\((?:&(?:'\w+ )?)?(?:mut )?self(?:, )?/, "("), docs, from, put, put.length - (put !== name && !f[1] ? 1 : 0));
  };
  /** All that a type has, its own before what it has from others. */
  const has = (type, dot) => {
    const seen = [], go = (t) => {
      if (seen.includes(t)) return;
      seen.push(t);
      for (const [name, [title, docs, is]] of Object.entries({ ...suggest.of[t], ...mine.of[t] })) if (is === dot) call(name, title, docs);
      if (dot) for (const o of suggest.after[t] ?? []) go(o);
    };
    go(type);
    if (dot && !seen.includes("Iterator")) go("");
  };
  const variants = (type) => Object.entries({ ...suggest.of[type], ...mine.of[type] }).filter(([n, v]) => !v[2] && /^[A-Z]/.test(n));

  if (/(^|[^.])\.$/.test(before)) {
    // That's as likely a number with more to come.
    if (!part && /(^|[^\w.])\d+\.$/.test(before)) return;
    let type = await typeOf(asking(code, from, at + after.match(/^[\p{L}\p{N}_]*/u)[0].length));
    if (!type) return;
    for (let was; was !== type; ) { was = type; type = type.replace(/^&\s*('\w+ )?(mut )?/, "").replace(/^(?:\w+::)*(?:Held|NotMut|Signal|Rc|Box|Mut)<(.*)>$/, "$1") }
    // A number that could still be of any size has nothing of its own yet, only what's in a trait.
    type = { "{integer}": "Ord", "{float}": "" }[type] ?? type;
    if (type.startsWith("(")) parts(type.slice(1, -1)).forEach((t, i) => add(`${i}`, `${i}: ${t.replace(/\b(\w+::)+/g, "")}`));
    has(type.startsWith("[") ? "slice" : /^impl .*Iterator/.test(type) ? "Iterator" : type.replace(/<.*/s, "").split("::").pop(), true);
  } else if (/\w::$/.test(before)) has(before.match(/(\w+)::$/)[1], false);
  else if (/<$/.test(before) && open.some((o) => o.is === "ui") && !/[\w:]<$/.test(before)) {
    for (const c of mine.components) add(c.name, c.title);
    for (const key in about) {
      const name = key.match(/^<(\w+)>$/)?.[1];
      // Those without a word about them are the kit's own business.
      if (name && about[key][1]) add(/^[A-Z]/.test(part) ? name : name[0].toLowerCase() + name.slice(1), ...known(key));
    }
  } else if (top.is === "tag") {
    const component = mine.components.find((c) => c.name === top.name) ?? (about[`<${top.name[0]?.toUpperCase()}${top.name.slice(1)}>`] && !about[`<${top.name}>`]?.[0].startsWith("<")
      ? { props: params(about[`<${top.name[0].toUpperCase()}${top.name.slice(1)}>`][0].replace(/^\w+\(|\)$/g, "")) } : undefined);
    const props = component ? component.props : Object.keys(about).filter((k) => k.startsWith("prop ")).map((k) => ({ name: k.slice(5), title: about[k][0], docs: about[k][1], type: about[k][0].split(": ")[1] }));
    const set = before.match(/(\w+)=$/)?.[1];
    if (set) {
      const type = props.find((p) => p.name === snake(set))?.type ?? "";
      if (type === "bool") ["true", "false"].forEach((v) => add(v, v));
      for (const [name] of variants(type)) if (component) add(snake(name), `${type}::${name}`);
      for (const k in about) {
        const [, name, of] = k.startsWith("oi_ui::element::kw::") && about[k][0].match(/^const (\w+): (\w+)/) || [];
        if (name && snake(set) !== "r" && (of === type && (type !== "Num" || snake(set) === "weight"))) add(name, ...known(k));
      }
      const words = { Color: "Palette", Paint: "Palette", TextStyle: "Type", ...(snake(set) === "r" && { Len: "Radii" }) }[type];
      for (const [name, [title, docs, dot]] of Object.entries(suggest.of[words] ?? {})) if (dot && !title.startsWith("fn")) add(name, title, docs);
    } else if (/(^|[\s"}])$/.test(before) && !/\bmut\s+$/.test(before)) {
      for (const { name, title, docs = "", type, mut } of props) {
        if (top.props.includes(name)) continue;
        const put = camel(name), bare = after.startsWith("=") || type === "bool" && !mut;
        const [start, end] = bare ? ["", ""] : mut || title.startsWith("mut ") ? ["={mut ", "}"] : /^On\b|^Fn\b/.test(type) ? [/^(On|Fn\(\))$/.test(type) ? "={|| " : "={|it| ", "}"] : type === "Str" ? ['="', '"'] : ["=", ""];
        add(put, title, docs, "", put + start + end, put.length + start.length);
      }
    }
  } else if (top.is === "ui" || /\b(let|for|fn|enum|struct|const)\s+$/.test(line)) return;
  else {
    // `a: ` is of a type, but in what makes a struct, `T { a: `, it's a value.
    const declared = /(^|[^:]):\s*$/.test(line) && (top.is !== "{" || top.declares || /\b(let|const)\s[^=]*$|(^|[(,={[>&]|\bmove)\s*\|[^|]*$/.test(line));
    const typed = declared || /->\s*$|\w<$|\bas\s+$|\w<[^>;(]*,\s*$/.test(line);
    if (top.params && !typed) return;
    // Only something that's `mut` can be lent.
    const lent = /\{\s*mut\s+$/.test(line) && open[open.length - 2]?.is === "tag";
    if (/\bmut\s+$/.test(line) && !lent || !part && !byHand) return;
    if (!top.params && !typed) for (const o of [...open].reverse()) for (const n of [...o.names].reverse()) if ((!lent || n.mut) && (n.line === undefined || n.line === here) && n.after !== here) add(n.name, n.title ?? n.name);
    if (!lent) {
      for (const n of mine.names) if (n.type || !typed) call(n.name, n.title);
      if (typed) TYPES.forEach((t) => add(t, t));
      for (const name of suggest.names) {
        if (typed && !/^[A-Z]/.test(name)) continue;
        const key = called(about).get(name);
        if (key) call(name, ...known(key)); else if (suggest.of[name]) add(name, `struct ${name}`);
      }
      if (!typed) {
        KEYWORDS.forEach((k) => add(k, k));
        for (const t of ["Vec", "Some", "None", "Ok", "Err"]) call(t, /^(Some|Ok|Err)$/.test(t) ? `Option::${t}(value)`.replace(/Option(?=::(Ok|Err))/, "Result") : t);
      }
    }
  }
  /** What a type is made of, then what's common. */
  const order = ({ name, title }) => !/^fn /.test(title) || !/\.$/.test(before) ? -1 : COMMON.indexOf(name) < 0 ? COMMON.length : COMMON.indexOf(name);
  const low = part.toLowerCase().replace(/_/g, "");
  /** What's written just so first, then what starts like it, then what has a word in it that does. */
  const rank = ({ name }) => name === part ? 0 : name.startsWith(part) ? 1 : name.toLowerCase().replace(/_/g, "").startsWith(low) ? 2
    : name.split(/_|(?=[A-Z])/).some((w) => w.toLowerCase().startsWith(low)) ? 3 : 9;
  const found = [...items.values()].map((item, i) => ({ item, i, rank: rank(item) })).filter((f) => f.rank < 9).sort((a, b) => a.rank - b.rank || order(a.item) - order(b.item) || a.i - b.i).map((f) => f.item).slice(0, 200);
  // Nothing to add to what's there already.
  if (!found.length || found[0].put === part && found.length === 1) return;
  return { from, items: found };
}
