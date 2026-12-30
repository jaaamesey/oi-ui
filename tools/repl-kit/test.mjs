// Whether the browser's compiler says what's wrong with a program, and what each name in one is. node test.mjs dist/repl
import assert from "node:assert/strict";
import { load } from "./ready.mjs";

const { check } = await load(process.argv[2]);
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
console.log("it knows what's what");
process.exit(0);
