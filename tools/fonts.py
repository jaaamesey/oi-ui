#!/usr/bin/env python3
"""Makes crates/oi-ui/fonts/web: the fonts that are only fetched when some text needs them.

Takes unpacked @fontsource-variable packages (Noto and JetBrains Mono, as Google slices them for the web):
  npm pack @fontsource-variable/noto-sans @fontsource-variable/noto-sans-arabic @fontsource-variable/noto-sans-jp @fontsource-variable/jetbrains-mono
  tools/fonts.py DIR   with each unpacked to DIR/<name>. Needs fonttools and brotli.
"""
import gzip, io, json, pathlib, shutil, sys
from concurrent.futures import ProcessPoolExecutor
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = pathlib.Path(__file__).parent.parent / "crates/oi-ui/fonts/web"
# Japanese is by far the biggest, so it only keeps the weights the type styles use.
SINGLE = {"latin": "noto-sans", "latin-ext": "noto-sans", "vietnamese": "noto-sans", "greek": "noto-sans", "greek-ext": "noto-sans", "cyrillic": "noto-sans", "cyrillic-ext": "noto-sans", "arabic": "noto-sans-arabic", "mono": "jetbrains-mono"}
DROP = {"DSIG", "gasp", "MVAR", "STAT", "VORG", "vhea", "vmtx", "VVAR", "BASE", "meta"}

def pack(job):
    src, dst, japanese = job
    f = TTFont(src)
    if japanese:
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

if __name__ == "__main__":
    src = pathlib.Path(sys.argv[1])
    shutil.rmtree(OUT, ignore_errors=True)
    file = lambda family, part: src / family / "files" / f"{family}-{'latin' if part == 'mono' else part}-wght-normal.woff2"
    jobs = [(file(family, part), OUT / f"{part}.ttf.gz", False) for part, family in SINGLE.items()]
    slices = json.loads((src / "noto-sans-jp/unicode.json").read_text())
    index = []
    for name, covers in slices.items():
        if not name.startswith("["): continue  # Latin and the like come from the main font.
        n = name.strip("[]")
        jobs.append((file("noto-sans-jp", n), OUT / f"japanese/{n}.ttf.gz", True))
        index.append(f"{n}.ttf.gz {covers.replace('U+', '').lower()}")
    with ProcessPoolExecutor() as p: done = list(p.map(pack, jobs, chunksize=4))
    (OUT / "japanese/index.gz").write_bytes(gzip.compress("\n".join(index).encode(), 9, mtime=0))
    for d in done[:len(SINGLE)]: print(*d)
    ja = done[len(SINGLE):]
    print("japanese", len(ja), "files", sum(d[1] for d in ja), "bytes,", sum(d[2] for d in ja), "packed; index", (OUT / "japanese/index.gz").stat().st_size)
