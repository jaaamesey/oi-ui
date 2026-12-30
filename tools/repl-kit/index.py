"""What the REPL says about a name of oi-ui's when a pointer is on it: how it's written, what it's for and where it is.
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

if __name__ == "__main__": json.dump(index(sys.argv[1], sys.stdin), open(sys.argv[2], "w"), ensure_ascii=False, separators=(",", ":"))
