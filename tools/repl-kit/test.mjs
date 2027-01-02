// Whether the browser's compiler says what's wrong with a program, what each name in one is, and what could be written in it. node test.mjs dist/repl
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { load } from "./ready.mjs";

const kit = (path) => resolve(process.argv[2], path), { check, type } = await load(process.argv[2]);
const { complete, scan } = await import(pathToFileURL(kit("complete.js")));
const program = `use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

/// Doubles it.
fn twice(n: i32) -> i32 { n * 2 }

ui! {
    enum Order { New, Cooking(i32) }
    App() =
        mut order := Order::New
        mut names := ["🍜", "Bo"].map(Str::from).to_vec()
        many := twice(names.len() as i32)
        <page width=90>
            <btn onClick={|| { names.push("Cy".into()); order = Order::Cooking(many) }}>"All {many} of them"</>
            for name in names { <Row name bold /> }
            match order {
                Order::New => <text align=center>"New"</>,
                Order::Cooking(n) => <text>{n.max(3)}</>,
            }
        </>
    /// One of them.
    Row(name: Str, bold = false) = <v><Tabs /><text weight={if bold { 700 } else { 400 }}>{name}</></>
    Tabs = <text>"mine"</>
}
`;
const { errors, names } = await check(program);
assert.deepEqual(errors, []);
const lines = program.split("\n");
// The other macro there is.
const heavy = await check(`use oi_ui_kit::prelude::*;
oi_ui::launch!(App);
#[derive(Clone, PartialEq, oi_ui::Sent)]
enum Found { None, Some { at: i32 } }
ui! {
    App() =
        want := 3
        found := await background(|| if want > 2 { Found::Some { at: want } } else { Found::None })
        <page><text>{if found == Found::None { "no" } else { "yes" }}</></>
}
`);
assert.deepEqual(heavy.errors, []);
/** What it says of the first \`word\` in the line that has \`where\`. */
const about = (where, word) => {
  const line = lines.findIndex((l) => l.includes(where)), col = [...lines[line].slice(0, lines[line].search(new RegExp(`\\b${word}\\b`)))].length;
  const n = names.find((n) => n.line === line + 1 && n.col === col + 1);
  return n && [n.title, n.docs.split(".")[0], n.from.replace(/:.*/, "")];
};
for (const [where, word, ...want] of [
  ["mut order :=", "order", "mut order: Order", "", "line 11"],
  ["mut order :=", "New", "Order::New: Order", "", ""],
  ["match order", "order", "mut order: Order", "", "line 11"],
  ["many :=", "twice", "fn twice(n: i32) -> i32", "Doubles it", "line 6"],
  ["many :=", "names", "mut names: Vec<Str>", "", "line 12"],
  ["All {many}", "many", "many: i32", "", "line 13"],
  ["All {many}", "btn", "Btn(on_click: On = || {}, look: Look = Look::Filled, disabled = false)", "A button", "oi-ui-kit, buttons.rs"],
  ["All {many}", "onClick", "on_click: On = || {}", "", "oi-ui-kit, buttons.rs"],
  ["<page", "width", "width = 150", "", "oi-ui-kit, shows.rs"],
  ["<Row", "Row", "Row(name: Str, bold = false)", "One of them", "line 23"],
  ["<Row", "bold", "bold = false", "", "line 23"],
  ["<Row", "name", "name: Str", "", "line 16"],
  ["align=center", "align", "align: Align", "", "oi-ui, element.rs"],
  ["align=center", "center", "const center: Align", "", "oi-ui, element.rs"],
  ["Cooking(n)", "n", "n: i32", "", "line 19"],
  ["Row(name", "v", "<v>", "A column: what's in it goes from top to bottom", "oi-ui, element.rs"],
  ["Row(name", "Tabs", "Tabs", "", "line 24"],
  ["Row(name", "Str", "struct Str", "", "oi-ui, str.rs"],
]) assert.deepEqual(about(where, word), want, `${word} in ${where}`);

// Errors and warnings, each where it is, and nothing about names that may be anything.
const broken = await check(program.replace("many) }}", "manny) }}"));
assert.deepEqual(broken.errors.map((e) => [e.level, e.line]), [["error", 15]]);
assert.deepEqual(broken.names, []);
const odd = await check(program.replace("        many :=", "        mut few := 1\n        many :="));
assert.ok(odd.errors.length && odd.errors.every((e) => e.level === "warning" && e.line === 13), JSON.stringify(odd.errors));

// What's suggested, where `§` is the caret and `^` where it goes. Every one of these programs is in the middle of being written.
const [todos, functions, orders] = ["todos", "functions", "orders"].map((n) => readFileSync(new URL(`../../examples/repl/src/examples/${n}.rs`, import.meta.url), "utf8"));
for (const code of [todos, functions, orders, program]) assert.deepEqual([scan(code).wrong, scan(code).open.length], [false, 1], "everything that opens closes");
const library = Object.fromEntries(["about", "suggest"].map((n) => [n, JSON.parse(readFileSync(kit(`kit/${n}.json`)))]));
/** What's put there for each, the first few of them at least. */
async function offers(code, was, now, byHand) {
  assert.ok(code.includes(was), was);
  const typed = code.replace(was, () => now), at = typed.indexOf("§"), found = await complete(typed.replace("§", ""), at, library, type, byHand);
  return found?.items.map((i) => `${i.put.slice(0, i.caret)}^${i.put.slice(i.caret)}`);
}
for (const [code, was, now, ...want] of [
  // Tags, and what they have.
  [todos, "<divider />", "<di§", "dialog^", "divider^", "dial^"],
  [todos, "<divider />", "<textar§", "textarea^"],
  [todos, "<divider />", "<To§", "Todo^", "Toast^"],
  [todos, "<h px=4", "<h al§ px=4", "align=^"],
  [todos, "<btn onClick={add} disabled", "<btn onC§ disabled", "onClick={|| ^}"],
  [todos, "<Todo name={todo} />", "<Todo n§ />", 'name="^"'],
  [functions, "place=center", "place=c§", "center^"],
  [functions, "look=soft", "look=§", "filled^", "soft^", "outline^"],
  [functions, "color=primary", "color=on_s§", "on_surface^", "on_surface_dim^"],
  [functions, "style=display", "style=§", "display^", "headline^"],
  // Whatever has a name there, and nothing that hasn't.
  [todos, "todos.push(draft)", "to§", "todos^"],
  [todos, "<Todo name={todo} />", "{to§}", "todo^", "todos^"],
  [todos, "value={mut draft}", "value={mut d§}", "draft^"],
  [orders, '"{seconds - gone} s left"', '"{sec§}"', "seconds^"],
  [functions, "bill * percent as f32", "per§", "percent^"],
  [functions, "Choices(all: Vec<i32>", "Choices(all: V§", "Vec^"],
  [todos, "App() =", "App() =\n        items := 0\n        x: i§", "i32^"],
  // What's in a struct has a type where that's declared, and a value where one is made.
  [todos, "App() =", "struct T { a: i§ }\n    App() =", "i32^"],
  [orders, "stars: usize", "stars: us§", "usize^"],
  [todos, "todos.push(draft)", "let t = T { a: dr§ }", "draft^"],
  [todos, "todos.push(draft)", "let t = T {\n                a: dr§,\n                b: 1,\n            }", "draft^"],
  [todos, "<btn onClick={add} disabled", "<btn onClick={|| todos.push(T { a: 1, b: dr§ })} disabled", "draft^"],
  [todos, "todos.push(draft)", "let f = || T { a: dr§ }", "draft^"],
  [todos, "todos.push(draft)", "match 1 { 1 | 2 => T { a: dr§ } }", "draft^"],
  [todos, "todos.push(draft)", "{ let f = |n: us§| n }", "usize^"],
  [todos, "todos.push(draft)", "let t: V§", "Vec^"],
  [functions, "bill := 84.0", "bill := 5.ma§", "max(^)"],
  [todos, "<h px=4", "<h r=§ px=4", "none^", "xs^"],
  [functions, "bill * percent as f32", "ctx(Pal§", "Palette^"],
  [orders, "order = Order::Eaten { stars: 5 }", "order = Order::§", "Cooking^", "Eaten^"],
  // After a dot, by the type rustc says that has, whatever else is wrong, and whether or not the line is done.
  [todos, "todos.push(draft)", "todos.pu§", "push(^)"],
  [todos.replace("ease(done, 220)", "ease(dne, 220)"), "todos.push(draft)", "draft.tr§", "trim()^"],
  [todos, '<btn onClick={add} disabled={draft.is_empty()}>"Add"</>', "<btn onClick={|| todos.§", "push(^)", "len()^", "is_empty()^"],
  [todos, '"Add"</>', '"Add {draft.le§}"</>', "len()^"],
  [orders, "{order.0}", "{order.§}", "0^", "1^"],
  [functions, "for choice in all {", "for choice in all.iter().fi§ {", "filter(^)", "find(^)"],
  [functions, "bill := 84.0", "bill := (84.0f32).ab§", "abs()^"],
  // One that could still be of any size only has what's in a trait.
  [functions, "bill := 84.0", "bill := (84).ma§", "max(^)"],
]) assert.deepEqual((await offers(code, was, now))?.slice(0, want.length), want, now);
for (const [code, was, now] of [
  [functions, '"Split the bill"', '"Spl§"'], [functions, "/// It's handed", "/// to§"], [functions, '"${amount:.2}"', '"${amount:.§}"'],
  [todos, "mut draft :=", "mut dr§"], [functions, "Choices(all: Vec<i32>", "Choices(al§"], [functions, "bill := 84.0", "bill := 84.§"],
  [functions, "bill := 84.0", "bill := (84).ab§"], [functions, "bill := 84.0", "bill := (84.0).ma§"], [functions, "bill := 84.0", "bill := bil§"],
  // No program has these, as there's no std.
  [todos, "todos.push(draft)", "draft.to_st§"], [todos, "todos.push(draft)", "Strin§"],
  // Enter at the end of these is for a new line.
  [todos, "add := || {", "add := §"], [todos, "App() =", "App() =§"], [todos, "todos.push(draft)", "todos§"],
  [todos, '"Todos"</>', "</§"],
]) assert.equal(await offers(code, was, now), undefined, now);
assert.ok((await offers(todos, "todos.push(draft)", "§", true)).includes("draft^"), "asked for, it says all there is");
console.log("it knows what's what");
process.exit(0);
