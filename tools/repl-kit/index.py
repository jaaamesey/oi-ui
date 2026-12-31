"""What the REPL says about a name of oi-ui's when a pointer is on it: how it's written, what it's for and where it is. And what it suggests
while someone types: what each type has, of oi-ui's and of what comes with Rust.
rustc tells which definitions there are and where, on `-Zunpretty=hir-tree`. What `ui!` and `props!` make is all in one place to it, so that's
read from the source."""
import json, re, sys
from functools import cache
from pathlib import Path

OWNER = re.compile(r"^( *)owner_id: DefId\(\d+:\d+ ~ (\w+)\[\w+\]::(.*)\),$")
SPAN = re.compile(r"^( *)span: (crates/\S+?\.rs):(\d+):(\d+): \d+:\d+ \(#(\d+)\),$")
NAME, OPEN, CLOSE = re.compile(r"\w+"), "([{<", ")]}>"

@cache
def lines(file): return Path(file).read_text().split("\n")

def docs(file, line):
    """The `///` right above a line, counted from 1."""
    out, all = [], lines(file)
    for l in reversed(all[:line - 1]):
        l = l.strip()
        if l.startswith("///"): out.append(l[3:].strip())
        elif not l.startswith("#[") and not l.endswith(")]"): break
    return " ".join(reversed(out))

def until(text, ends, angles=True):
    """`text` up to the first of `ends` that's in no brackets."""
    deep, last = 0, ""
    for i, c in enumerate(text):
        if deep == 0 and c in ends: return text[:i]
        if c in OPEN and (angles or c != "<"): deep += 1
        if c in CLOSE and (angles or c != ">") and not (c == ">" and last in "-="): deep -= 1
        last = c
    return text

def tidy(text): return re.sub(r"\s+", " ", re.sub(r"//.*", "", text)).strip().replace("( ", "(").replace(", )", ")").replace(" )", ")")

def definitions(tree):
    """What there is by its path, and where, from rustc's tree."""
    at = {}
    for l in tree:
        if m := OWNER.match(l): at[len(m[1])] = f"{m[2]}::{m[3]}"
        elif (m := SPAN.match(l)) and (path := at.pop(len(m[1]), None)) and m[5] == "0": yield path, m[2], int(m[3]), int(m[4])

def written(file, line, col):
    text = "\n".join([lines(file)[line - 1][col - 1:], *lines(file)[line:line + 40]])
    if not re.match(r"pub (?!\(|use |mod )", text): return
    text = text[4:]
    return tidy(until(text, "=;" if re.match(r"(const (?!fn)|static |type )", text) else "{;(" if text.startswith("struct ") else "{;"))

def components(file):
    """Those declared in `ui!`: `Name(props) =`."""
    text = "\n".join(lines(file))
    for block in re.finditer(r"^ui! \{\n(.*?)^\}", text, re.S | re.M):
        for m in re.finditer(r"^    (?:pub )?([A-Z]\w*)\(", block[1], re.M):
            inside = until(block[1][m.end():], ")")
            line = text.count("\n", 0, block.start(1) + m.start()) + 1
            yield m[1], f"{m[1]}({tidy(inside)})", docs(file, line), f"{file}:{line}"
            while inside.strip():
                prop = until(inside, ",")
                inside = inside[len(prop) + 1:]
                if name := re.match(r"\s*(?:mut )?(\w+)", prop): yield f"{m[1]}.{name[1]}", tidy(prop), "", f"{file}:{line}"

def props(file):
    """Those of every element, each with the remark right above the line it's on."""
    all = lines(file)
    at, remark = all.index("props! { {") + 1, []
    while not all[at].startswith("} }"):
        l = all[at].strip()
        if l.startswith("//"): remark.append(l[2:].strip())
        else:
            while m := re.match(r"\s*(\w+): ", l):
                kind = until(l[m.end():], ",")
                yield m[1], f"{m[1]}: {kind}", " ".join(remark), f"{file}:{at + 1}"
                l = l[m.end() + len(kind) + 1:]
            remark = []
        at += 1

def elements(file):
    """`v`, `h` and so on, which are the kinds there are."""
    all = lines(file)
    at = all.index("pub enum Kind {") + 1
    while all[at] != "}":
        if name := re.match(r"    (\w+),$", all[at]): yield name[1].lower(), f"<{name[1].lower()}>", all[at - 1].strip(" /*"), f"{file}:{at + 1}"
        if name and name[1] == "Input": yield "textarea", "<textarea>", "Text to edit, of any number of lines.", f"{file}:{at + 1}"
        at += 1

def index(crate, tree):
    out = {}
    for path, file, line, col in definitions(tree):
        if (text := written(file, line, col)) and len(text) < 400: out[path] = [text, docs(file, line), f"{file}:{line}"]
    if crate == "oi_ui":
        all = "crates/oi-ui/src/element.rs"
        out.update((f"prop {n}", rest) for n, *rest in props(all))
        out.update((f"<{n}>", rest) for n, *rest in elements(all))
    for file in sorted(map(str, Path("crates", crate.replace("_", "-"), "src").rglob("*.rs"))):
        out.update((f"<{n}>", rest) for n, *rest in components(file))
    return out

# ---- What there is to suggest

IMPL = re.compile(r"(?:unsafe )?impl\b(?:<.*?>(?= ))? ?(?:(?:const )?([\w:]+)(?:<.*>)? for )?(\S.*?)(?: where.*)? ?\{?$")
# What only has its methods written in a macro, by what each of them is for.
NUMBERS = {"int_macros.rs": "i", "uint_macros.rs": "u"}
STD = ["alloc/src/vec/mod.rs", "alloc/src/slice.rs", "alloc/src/str.rs", "alloc/src/string.rs", "alloc/src/collections/btree/map.rs", "alloc/src/collections/btree/set.rs", "alloc/src/collections/vec_deque/mod.rs",
    "core/src/slice/mod.rs", "core/src/str/mod.rs", "core/src/option.rs", "core/src/result.rs", "core/src/char/methods.rs", "core/src/bool.rs", "core/src/num/f32.rs", "core/src/num/f64.rs",
    "core/src/num/int_macros.rs", "core/src/num/uint_macros.rs", "core/src/iter/traits/iterator.rs", "core/src/iter/traits/collect.rs",
    "core/src/clone.rs", "core/src/convert/mod.rs", "core/src/cmp.rs"]
# What has which trait of those that are of use after a dot, as far as that's not found below.
HAS = {**{n: [n[0], "Ord"] for n in ("i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize")}, "char": ["Ord"], "bool": ["Ord"], "Vec": ["slice", "IntoIterator"],
    "slice": ["IntoIterator"], "BTreeMap": ["IntoIterator"], "BTreeSet": ["IntoIterator"], "VecDeque": ["IntoIterator"], "Option": ["IntoIterator"], "": ["Clone", "Into"]}
# Pointers and allocators, which nobody gets anywhere with here.
DEEP = re.compile(r"\*const|\*mut|NonNull|Allocat|\bA\b|Pin<|unsafe|_unchecked|MaybeUninit|self: |Box<")

def named(type):
    """`&'a mut Vec<T>` as `Vec`, and `[T]` as `slice`."""
    type = re.sub(r"^&('\w+ )?(mut )?", "", type.strip())
    return "slice" if type.startswith("[") else m[1] if (m := re.match(r"(?:\w+::)*(\w+)", type)) else ""

def first(text):
    """The first sentence, without links."""
    text = re.sub(r"\[([^\]]*)\](\[[^\]]*\]|\([^)]*\))?", r"\1", text)
    return re.split(r"(?<=[.:])\s", text)[0][:200]

def remarks(file, line):
    """The attributes above a line, and the first paragraph of the `///` there."""
    all, at, said = lines(file), line - 2, []
    while at >= 0 and (l := all[at].strip()) and (l.startswith(("///", "#", ")]", "//")) or all[at].startswith("   ") and not l.endswith(("}", "{", ";", ","))):
        said.append(l)
        at -= 1
    said.reverse()
    docs = []
    for l in said:
        if l.startswith("///"):
            if not l[3:].strip() and docs: break
            docs.append(l[3:].strip())
    return " ".join(said), first(" ".join(docs))

def members(file, std):
    """Yields what each type or trait has: `(type, name, how it's written, what it's for, whether it goes after a dot)`."""
    all = lines(file)
    whose = NUMBERS.get(Path(file).name) if std else None
    of, trait, deep = whose, None, "        " if whose else "    "
    for i, l in enumerate(all):
        if not whose:
            if l.startswith("}"): of = None
            # Everything about it is before the first line that ends in a brace.
            if m := re.match(r"(?:unsafe )?impl\b|pub (?:const )?(?:unsafe )?(struct|enum|trait) (\w+)", l):
                head = " ".join(x.strip() for x in all[i:next((j for j in range(i, min(i + 12, len(all))) if all[j].rstrip().endswith(("{", ";", "}"))), i) + 1])
                kind, trait = m[1], None
                if l.rstrip().endswith((";", "}")) or kind == "trait" and not std: continue
                if kind: of = [m[2]]
                elif h := IMPL.match(head): of, trait = [named(h[2])], h[1]
                if trait and trait.split("::")[-1] == "Deref" and (to := re.search(r"type Target = (.*?);", "\n".join(all[i:i + 6]))): yield of[0], "*", named(to[1]), "", False
                if trait and trait.split("::")[-1] == "Iterator": yield of[0], "*", "Iterator", "", False
        if not of or not l.startswith(deep) or l[len(deep)] in " }/#": continue
        if whose is None and kind == "struct":
            if m := re.match(r"    pub (\w+): (.*?),?$", l): yield of[0], m[1], f"{m[1]}: {m[2]}", remarks(file, i + 1)[1], True
        elif whose is None and kind == "enum":
            for m in re.finditer(r"(?:^|, )(\w+)( ?[({][^)}]*[)}])?(?=,|$)", re.sub(r"#\[.*?\] ?", "", l.strip())) if re.match(r"    [A-Z]", l) else (): yield of[0], m[1], f"{of[0]}::{m[1]}{m[2] or ''}", remarks(file, i + 1)[1], False
        elif trait is None and (m := re.match(deep + (r"(?:const )?fn (\w+)" if not whose and kind == "trait" else r"pub (?:const )?fn (\w+)"), l)):
            attributes, docs = remarks(file, i + 1)
            if std and ("#[stable" not in attributes or "#[unstable" in attributes) or "deprecated" in attributes or "doc(hidden)" in attributes: continue
            text = tidy(until("\n".join(x[len(deep):] for x in all[i:i + 14]).split("where\n")[0], "{;", False))
            text = re.sub(r"^(pub )?(const )?|\[?const\]? (?=[A-Z])|~const |#\[\w+\] ?", "", text)
            if DEEP.search(text): continue
            for o in of: yield o, m[1], text.replace("$UnsignedT", "Self as unsigned").replace("$SignedT", "Self as signed"), docs, bool(re.match(r"fn \w+(<.*?>)?\((&('\w+ )?)?(mut )?self\b", text))

def suggestions(std):
    """`of` is what each type has, `after` what else counts as one, and `names` what a program has in scope."""
    of, after = {}, {k: list(v) for k, v in HAS.items()}
    ours = [str(f) for c in ("oi-ui", "oi-ui-kit") for f in sorted(Path("crates", c, "src").rglob("*.rs"))]
    for file in [*(f"{std}/{f}" for f in STD), *ours]:
        for type, name, text, docs, dot in members(file, file not in ours):
            if name == "*": after.setdefault(type, []).append(text)
            else: of.setdefault(type, {}).setdefault(name, [text, docs, dot])
    # Those that std makes with macros of its own.
    walks = {"Range", "RangeInclusive"}
    for file in Path(std, "core/src").rglob("*.rs"):
        for m in re.finditer(r"^(?:unsafe )?impl<.*?> (?:const )?(?:Double\w+)?Iterator for (\w+)|^\w*iterator! ?\{\s*struct (\w+)", file.read_text(), re.M): walks.add(m[1] or m[2])
    for file in Path(std, "alloc/src").rglob("*.rs"):
        for m in re.finditer(r"^impl<.*?> Iterator for (\w+)", file.read_text(), re.M): walks.add(m[1])
    for w in walks: after.setdefault(w, []).append("Iterator")
    palette = "\n".join(lines("crates/oi-ui/src/theme.rs"))
    for m in re.finditer(r"tokens!\((?:[^{]*?\s)?(\w+): (\w+) \{(.*?)\}\);", palette, re.S):
        for name in re.findall(r"\w+", re.sub(r"//.*", "", m[3])): of.setdefault(m[1], {})[name] = [f"{name}: {m[2]}", "", True]
    prelude = re.search(r"pub mod prelude \{(.*?)\n\}", "\n".join(lines("crates/oi-ui/src/lib.rs")), re.S)[1]
    names = set(re.findall(r"\w+(?!\w|::)", re.sub(r"//.*|pub use|self", "", prelude)))
    # A program only comes by what it can name, by what the kit has for it, and by std's.
    theirs = {"Iterator", "IntoIterator", "Clone", "Into", "Ord", "String", "BTreeMap", "BTreeSet", "VecDeque", "Option", "Result", "slice", "str", "char", "bool", "f32", "f64", "i", "u"}
    kit = "\n".join("\n".join(lines(f)) for f in ours if "oi-ui-kit" in f)
    known = names | theirs | set(re.findall(r"pub (?:struct|enum) (\w+)", kit)) | {"Scroll", "Wrap", "Fit", "Edge", "Cursor", "Side", "Axis"}
    return {"of": {k: v for k, v in of.items() if k in known}, "after": {k: sorted(set(v)) for k, v in after.items()}, "names": sorted(names | {"ctx"})}

if __name__ == "__main__": json.dump(index(sys.argv[1], sys.stdin), open(sys.argv[2], "w"), ensure_ascii=False, separators=(",", ":"))
