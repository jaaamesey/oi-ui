#!/usr/bin/env python3
"""Makes crates/oi-ui/fonts/web: the fonts that are only fetched when some text needs them.

Takes unpacked @fontsource-variable packages (Noto and JetBrains Mono, as Google slices them for the web):
  npm pack @fontsource-variable/noto-sans{,-arabic,-hebrew,-thai,-devanagari,-jp,-kr} @fontsource-variable/jetbrains-mono
  tools/fonts.py DIR   with each unpacked to DIR/<name>. Needs fonttools and brotli.
"""
import gzip, io, json, pathlib, shutil, sys
from concurrent.futures import ProcessPoolExecutor
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = pathlib.Path(__file__).parent.parent / "crates/oi-ui/fonts/web"
SINGLE = {"latin": "noto-sans", "latin-ext": "noto-sans", "vietnamese": "noto-sans", "greek": "noto-sans", "greek-ext": "noto-sans", "cyrillic": "noto-sans", "cyrillic-ext": "noto-sans", "arabic": "noto-sans-arabic", "hebrew": "noto-sans-hebrew", "thai": "noto-sans-thai", "devanagari": "noto-sans-devanagari", "mono": "jetbrains-mono"}
# These are too big for one file, so they come in slices, with only the weights the type styles use. Korean
# only has its own letters: it borrows Chinese ones from Japanese.
SLICED = {"japanese": ("noto-sans-jp", None), "korean": ("noto-sans-kr", [(0x3131, 0x318e), (0x3200, 0x321e), (0x3260, 0x327f), (0xac00, 0xd7a3)])}
DROP = {"DSIG", "gasp", "MVAR", "STAT", "VORG", "vhea", "vmtx", "VVAR", "BASE", "meta"}

def pack(job):
    src, dst, sliced, only = job
    f = TTFont(src)
    if only:
        s = subset.Subsetter(subset.Options(notdef_outline=True, layout_features=[]))
        s.populate(unicodes=only); s.subset(f)
    if sliced:
        f = instancer.instantiateVariableFont(f, {"wght": (400, 700)})
        for t in ("GSUB", "GPOS", "GDEF"):
            if t in f: del f[t]
    for t in DROP & set(f.keys()): del f[t]
    f["name"].names = [n for n in f["name"].names if n.nameID in (0, 1, 13, 14)]
    f.flavor = None
    raw = io.BytesIO(); f.save(raw)
    data = gzip.compress(raw.getvalue(), 9, mtime=0)
    dst.parent.mkdir(parents=True, exist_ok=True); dst.write_bytes(data)
    return dst.name, len(raw.getvalue()), len(data)

def chars(css): return {c for r in css.replace("U+", "").split(",") for a, _, b in [r.partition("-")] for c in range(int(a, 16), int(b or a, 16) + 1)}
def ranges(chars):
    out = []
    for c in sorted(chars):
        if out and out[-1][1] == c - 1: out[-1][1] = c
        else: out.append([c, c])
    return ",".join(f"{a:x}" if a == b else f"{a:x}-{b:x}" for a, b in out)

if __name__ == "__main__":
    src = pathlib.Path(sys.argv[1])
    shutil.rmtree(OUT, ignore_errors=True)
    file = lambda family, part: src / family / "files" / f"{family}-{'latin' if part == 'mono' else part}-wght-normal.woff2"
    jobs = [(file(family, part), OUT / f"{part}.ttf.gz", False, None) for part, family in SINGLE.items()]
    for script, (family, letters) in SLICED.items():
        index = []
        for name, covers in json.loads((src / family / "unicode.json").read_text()).items():
            if not name.startswith("["): continue  # Latin and the like come from the main font.
            n = name.strip("[]")
            only = letters and {c for c in chars(covers) if any(a <= c <= b for a, b in letters)}
            if letters and not only: continue
            jobs.append((file(family, n), OUT / script / f"{n}.ttf.gz", True, only))
            index.append(f"{n}.ttf.gz {ranges(only) if only else covers.replace('U+', '').lower()}")
        (OUT / script).mkdir(parents=True)
        (OUT / script / "index.gz").write_bytes(gzip.compress("\n".join(index).encode(), 9, mtime=0))
    with ProcessPoolExecutor() as p: done = list(p.map(pack, jobs, chunksize=4))
    for d in done[:len(SINGLE)]: print(*d)
    for script in SLICED:
        of = [d for j, d in zip(jobs, done) if j[1].parent.name == script]
        print(script, len(of), "files", sum(d[1] for d in of), "bytes,", sum(d[2] for d in of), "packed; index", (OUT / script / "index.gz").stat().st_size)
