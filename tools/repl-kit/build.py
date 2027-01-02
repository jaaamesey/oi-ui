#!/usr/bin/env python3
"""Builds what the REPL needs to compile and run oi-ui programs in a browser, into dist/repl.
Usage: tools/repl-kit/build.py [example.rs ...]    (the examples come ready compiled)
Needs rustup, node, xz, objcopy, nm and wasm-bindgen (same version as Cargo.lock), and optionally wasm-opt.

  kit/rustc-*   rustc itself, compiled to wasm by ryancbuckley: https://github.com/ryancbuckley/rust-playground-inbrowser
  kit/std-*     what it has to know about core and alloc
  kit/oi-*      what it has to know about oi-ui (see crates/oi-ui/src/outline.rs), and `ui!` compiled to wasm
  kit/host/     oi-ui itself, ready built, which programs are placed into (see host/src/place.rs)
"""
import functools, glob, gzip, hashlib, json, os, re, shutil, subprocess, sys, urllib.request
from pathlib import Path
from index import index, suggestions

ROOT = Path(__file__).resolve().parents[2]
WORK = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "repl-kit"
OUT = ROOT / "dist/repl"
KIT = OUT / "kit"

# The browser's rustc and this official one are built from the same commit, so they understand each other's files
# but for the version they say. To move on, take a new rustc.wasm, and the nightly of the commit it's built from.
NIGHTLY = "nightly-2026-10-19"
VERSIONS = (b",rustc 1.101.0-nightly (b6eeb93c9 2026-10-18)", b"\x11rustc 1.101.0-dev")
# What the two put in the names of rustc's own symbols, for the same reason.
HASHES = (b"Cs7c4fZWoqHJ1_7___rustc", b"CsbOwsw4zHH1Z_7___rustc")

PLAYGROUND = "https://raw.githubusercontent.com/ryancbuckley/rust-playground-inbrowser/f5298630dda0f2dc2b44f6ae1b54add7a77d8316/"
SITE = "https://raw.githubusercontent.com/ryancbuckley/rust-playground-inbrowser-site/47377dd2ff6b725548e7847e7bd9a37efeed2c96/"
KERNEL = "https://raw.githubusercontent.com/ryancbuckley/browser-kernel/a2cdcb3f69bb735ec8bb0269cd1299d85460c29e/"
SUMS = {
    "rustc.wasm.gz": "57a83e028447192f4d7216afb02f3f2fcd0f124c2f0d0c6c3e28d909ba640f57",
    "licenses.html": "aa6a601f373699fd60988e73fbf0ea9fd216f9429f09ddb8cdb8b4781d0a97b2",
    "0007-Support-arbitrary-closures-for-proc-macros-on-the-se.patch": "8bb95c622f7865423f5121293930df1ebde4c3c4e9c4fa3c3c51ac1347270727",
    "0008-WIP-Implement-wasm-proc-macro-support.patch": "37c01baeba45b3b8e4905c64d8cc8ea580d6fdc216a270e1261d21ff69304b91",
    "0010-Show-wasm-proc-macro-panic-messages.patch": "c9796393f072c5f49b3819ce8a1bab632a13b4fc05bac5c596801951a2bc441f",
    "kernel.js": "69966f3c73dbd008a3adb2f7ccce03d0af96b3cf1ac234cb49e03dae27d74afd",
    "fs.js": "ad25ce898e25bf67229d78981278f61b0a0dbb29964c946f46d0fb35632ce3c0",
    "thread-worker.js": "3b7f7eacc8acf852bec18dcb0f6dabad7390551a25b90da8edb4071ceb1b5920",
    "browser-host.js": "9f5d82cbe4befe7a130e25d06856899a42687f1d29292f715bd1673143e159c1",
    "LICENSE": "62c7a1e35f56406896d7aa7ca52d0cc0d272ac022b5d2796e7d6905db8a3636a",
}

def run(*command, **options):
    done = subprocess.run([str(c) for c in command], **options)
    if done.returncode: sys.exit(f"{command[0]} failed: {' '.join(map(str, command[1:9]))} ...")
    return done

def fetch(url):
    """A third party's file, exactly as it was when we looked at it."""
    name = url.rsplit("/", 1)[1]
    to = WORK / "fetched" / f"{SUMS[name][:12]}-{name}"
    if not to.exists():
        with urllib.request.urlopen(url) as r: data = r.read()
        if hashlib.sha256(data).hexdigest() != SUMS[name]: sys.exit(f"{url} isn't the file we know")
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(data)
    return to

# ---- Reading and writing just enough wasm: https://webassembly.github.io/spec/core/binary/

def number(b, at):
    n = shift = 0
    while True:
        n |= (b[at] & 127) << shift; shift += 7; at += 1
        if b[at - 1] < 128: return n, at
def leb(n):
    out = b""
    while n > 127: out += bytes([n & 127 | 128]); n >>= 7
    return out + bytes([n])
def text(s): return leb(len(s)) + s
def section(id, body): return bytes([id]) + leb(len(body)) + body
def sections(b):
    at = 8
    while at < len(b):
        size, start = number(b, at + 1)
        yield b[at], b[start:start + size]
        at = start + size
def exports(b):
    body = next(body for id, body in sections(b) if id == 7)
    count, at = number(body, 0)
    for _ in range(count):
        size, at = number(body, at)
        yield body[at:at + size].decode()
        _, at = number(body, at + size + 1)

# ---- Making what the official rustc wrote readable by the browser's

def readable(metadata):
    """Says it's by the browser's rustc. Nothing may move, so what's left of the longer name stays, unread."""
    end = b"\xc1"  # rustc ends its strings with this.
    assert VERSIONS[0] + end in metadata, "not by the rustc we expected"
    return metadata.replace(VERSIONS[0] + end, (VERSIONS[1] + end).ljust(len(VERSIONS[0]) + 1, b"\0")).replace(*HASHES)

def macro(native, wasm):
    """The browser's rustc runs `ui!` as wasm. Its description is the one the host was built with, so that the two agree."""
    described = WORK / "macro.rmeta"
    run("objcopy", "-O", "binary", "--only-section=.rustc", "--set-section-flags", ".rustc=alloc", native, described)
    host = next(l for l in run("rustc", f"+{NIGHTLY}", "-vV", capture_output=True, text=True).stdout.splitlines() if l.startswith("host: "))[6:].encode()
    metadata, ours = readable(described.read_bytes()), b"wasm32-wasip1"
    assert metadata.count(text(host)) == 1
    length = bytes([len(ours) | 128]).ljust(len(text(host)) - len(ours) - 1, b"\x80") + b"\0"  # As long as before, so nothing moves.
    metadata = metadata.replace(text(host), length + ours)
    name = re.search(rb"__rustc_proc_macro_decls_\w+__", run("nm", "-D", native, capture_output=True).stdout)[0]
    b = wasm.read_bytes()
    body = b"".join(section(id, c.replace(text(b"DECLS"), text(name)) if id == 7 else c) for id, c in sections(b) if id != 0)
    return b[:8] + body + section(0, text(b".rustc") + metadata)

# ---- The parts

def macro_code():
    """`ui!` as a wasm module. Only the patched rustc can make one in one step, so this spells out what it'd do."""
    dir, src = WORK / "macro", Path(sysroot()) / "lib/rustlib/src/rust"
    shutil.rmtree(dir / "library", True)
    shutil.copytree(src / "library/proc_macro", dir / "library/proc_macro")
    for patch in SUMS:
        if patch.endswith(".patch"):
            run("git", "apply", "--include=library/proc_macro/*", fetch(PLAYGROUND + "patches/rust/" + patch), cwd=dir, env={**os.environ, "GIT_DIR": "/nowhere"})
    escaper = [a for f in glob.glob(f"{sysroot()}/lib/rustlib/wasm32-wasip1/lib/librustc_literal_escaper-*") for a in ("--extern", f"rustc_literal_escaper={f}")]
    run("rustc", f"+{NIGHTLY}", dir / "library/proc_macro/src/lib.rs", "--crate-name=proc_macro", "--edition=2024", "--crate-type=rlib", "--target=wasm32-wasip1",
        "-Copt-level=3", "-Cpanic=abort",
        "-Zforce-unstable-if-unmarked", "-Zembed-metadata=yes", "--cap-lints=allow", "-Cmetadata=oi", *escaper, "--out-dir", dir,
        env={**os.environ, "RUSTC_BOOTSTRAP": "1"})
    ours = ROOT / "crates/oi-ui-macros"
    shutil.rmtree(dir / "src", True)
    shutil.copytree(ours / "src", dir / "src")
    lib = (ours / "src/lib.rs").read_text()
    marked = re.compile(r"#\[proc_macro(?:_derive\(\w+\))?\]\npub fn (\w+)")
    names = marked.findall(lib)  # In the order they're written, which is how rustc numbers them.
    clients = ", ".join(f"proc_macro::bridge::client::Client::expand1({n})" for n in names)
    # On the first line, so that everything else keeps its place.
    (dir / "src/lib.rs").write_text("#![feature(proc_macro_internals)] #![allow(internal_features)] " + marked.sub(r"\npub fn \1", lib)
        + f"\n#[unsafe(no_mangle)] static DECLS: &[proc_macro::bridge::client::Client] = &[{clients}];\n")
    manifest = re.sub(r"\n\[lints\]\n.*", "", (ours / "Cargo.toml").read_text(), flags=re.S).replace("proc-macro = true", 'crate-type = ["cdylib"]')
    manifest = re.sub(r"\n(\w+)\.workspace = true", "", manifest).replace("[package]", '[package]\nversion = "0.0.0"\nedition = "2024"')
    (dir / "Cargo.toml").write_text(manifest + '\n[profile.release]\nopt-level = 3\nlto = true\npanic = "abort"\ncodegen-units = 1\n[workspace]\n')
    shutil.copy(ROOT / "Cargo.lock", dir / "Cargo.lock")
    calls = ["DECLS", *(f"__rustc_proc_macro_{n}" for n in ("alloc_buffer", "buffer_replace", "buffer_ptr", "buffer_len", "call_client"))]
    flags = [f"--extern=proc_macro={dir}/libproc_macro.rlib", f"-Ldependency={dir}", *(f"-Clink-arg=--export={c}" for c in calls)]
    run("cargo", f"+{NIGHTLY}", "build", "-q", "--release", "--target=wasm32-wasip1", cwd=dir,
        env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags), "CARGO_TARGET_DIR": str(dir / "target")})
    return dir / "target/wasm32-wasip1/release/oi_ui_macros.wasm"

def outlining(command):
    """As cargo's stand-in for rustc: before oi-ui itself, compiles its outline, which passes for it but knows no graphics or browser.
    Then the kit, once with each. The outline goes first because cargo starts on the kit as soon as it hears of oi-ui's metadata."""
    def real(): sys.exit(subprocess.run(command, close_fds=False).returncode)
    if "wasm32v1-none" not in command or command[command.index("--crate-name") + 1] not in ("oi_ui", "oi_ui_kit"): real()
    out, rest = [], iter(command)
    for a in rest:
        if a == "--extern":
            crate = next(rest)
            if crate.startswith("oi_ui="): crate = re.sub(r"/(?=[^/]+$)", "/outline/", crate)
            if not re.match(r"(\w+:)?(wgpu|web_sys|js_sys|wasm_bindgen|bytemuck|dlmalloc)", crate): out += [a, crate]
        elif a == "--out-dir": out += [a, next(rest) + "/outline"]
        elif a.startswith("--emit="): out.append("--emit=metadata,link")  # Without `link` it leaves out the insides of generic functions.
        elif not a.startswith(("--json", "--error-format", "--diagnostic-width")): out.append(a)
    done = subprocess.run([*out, "--cfg=oi_outline", "-Zembed-metadata=yes", "-Awarnings"], env={k: v for k, v in os.environ.items() if "MAKEFLAGS" not in k}).returncode
    if done: sys.exit(done)
    # What the editor says about its names goes by the same outline.
    crate = command[command.index("--crate-name") + 1]
    tree = subprocess.Popen([*(a for a in out if not a.startswith("--emit=")), "--cfg=oi_outline", "-Awarnings", "-Zunpretty=hir-tree"], stdout=subprocess.PIPE, text=True,
        env={k: v for k, v in os.environ.items() if "MAKEFLAGS" not in k})
    (Path(out[out.index("--out-dir") + 1]) / f"{crate}.json").write_text(json.dumps(index(crate, tree.stdout)))
    if tree.wait(): sys.exit(tree.returncode)
    real()

def host():
    """oi-ui as a running program that others can be placed into. Returns the files each crate was compiled to."""
    stage = WORK / "host"
    env = {**os.environ, "CARGO_TARGET_DIR": str(stage), "RUSTC_WRAPPER": str(Path(__file__).resolve()), "OI_RUSTC_HASH": "_RNv" + HASHES[0].decode().removesuffix("7___rustc"),
           "CARGO_PROFILE_RELEASE_LTO": "false", "CARGO_PROFILE_RELEASE_STRIP": "false"}
    def build(*link):
        out = run("cargo", f"+{NIGHTLY}", "rustc", "-q", "--message-format=json-render-diagnostics",
                  "-p", "repl-host", "--lib", "--crate-type=cdylib", "--release", "--target=wasm32v1-none", "--",
                  # Whole, because the host itself uses nothing of the kit, and what nobody uses is left out.
                  "-Zpre-link-args=--whole-archive", "-Clink-arg=--growable-table", "-Clink-arg=--export-table", *(f"-Clink-arg={a}" for a in link), cwd=ROOT, env=env, stdout=subprocess.PIPE).stdout
        made = {}
        for m in map(json.loads, out.splitlines()):
            if m["reason"] == "compiler-artifact": made.setdefault(m["target"]["name"].replace("-", "_"), []).extend(map(Path, m["filenames"]))
        return made
    # Programs may call any function of oi-ui's, so all of them are kept, but nothing that's only there for the browser.
    wasm = stage / "wasm32v1-none/release/repl_host.wasm"
    build("--export-all", "--no-gc-sections")
    private = re.compile(r"wbindgen|wbg|jspi|^memory$|6js_sys|7web_sys|4wgpu|10wgpu_types|12wasm_bindgen|20wasm_bindgen_futures|20raw_window_handle")
    (WORK / "exports").write_text("\n".join(f"--export-if-defined={n}" for n in exports(wasm.read_bytes()) if not private.search(n)))
    made = build(f"@{WORK}/exports")
    to = KIT / "host"
    run("wasm-bindgen", "--target=web", "--no-typescript", "--out-name=oi", f"--out-dir={to}", wasm)
    if shutil.which("wasm-opt"):
        run("wasm-opt", "-Os", "--enable-bulk-memory", "--enable-nontrapping-float-to-int", "--enable-sign-ext", "--enable-mutable-globals",
            to / "oi_bg.wasm", "-o", to / "oi_bg.wasm")
    return made

@functools.cache
def sysroot(): return run("rustc", f"+{NIGHTLY}", "--print=sysroot", capture_output=True, text=True).stdout.strip()

def pack(name, files):
    """Several files as one, packed a third smaller than gzip would, and named by what's in it so it can be kept forever."""
    data = b"".join(b for _, b in files)
    key = hashlib.sha256(data).hexdigest()[:12]
    packed = WORK / "packed" / f"{name}-{key}.lzma"
    if not packed.exists():
        packed.parent.mkdir(exist_ok=True)
        packed.with_suffix(".part").write_bytes(run("xz", "--format=lzma", "--lzma1=preset=6,dict=32MiB", input=data, stdout=subprocess.PIPE).stdout)
        packed.with_suffix(".part").rename(packed)
    shutil.copy(packed, KIT)
    return {"url": packed.name, "size": packed.stat().st_size, "files": [[path, len(b)] for path, b in files]}

def main(examples):
    WORK.mkdir(parents=True, exist_ok=True)
    shutil.rmtree(KIT, True)
    (KIT / "kernel").mkdir(parents=True)
    run("rustup", "toolchain", "install", NIGHTLY, "--profile=minimal", "--no-self-update",
        "-c", "rust-src", "-t", "wasm32v1-none", "-t", "wasm32-wasip1", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    made = host()
    def metadata(crate): return next(f for f in made[crate] if f.suffix == ".rmeta")
    known = [("crates/" + metadata(c).name, readable(metadata(c).read_bytes())) for c in ("smallvec", "ttf_parser", "libm", "core_maths")]
    for c in ("oi_ui", "oi_ui_kit"): known.append((f"crates/lib{c}.rmeta", readable((metadata(c).parent / "outline" / metadata(c).name).read_bytes())))
    native = next(f for f in made["oi_ui_macros"] if f.suffix == ".so")
    known.append((f"crates/{native.name[3:-3]}.wasm", macro(native, macro_code())))
    lib = "lib/rustlib/wasm32v1-none/lib"
    std = [(f"sysroot/{lib}/{f.name}", readable(f.read_bytes())) for f in sorted((Path(sysroot()) / lib).glob("*.rmeta"))]
    packs = [pack("rustc", [("rustc.wasm", gzip.decompress(fetch(SITE + "dist/rustc.wasm.gz").read_bytes()))]), pack("std", std), pack("oi", known)]

    run("cargo", f"+{NIGHTLY}", "build", "-q", "-p", "repl-unpack", "--release", "--target=wasm32v1-none",
        cwd=ROOT, env={**os.environ, "CARGO_TARGET_DIR": str(WORK / "unpack")})
    shutil.copy(WORK / "unpack/wasm32v1-none/release/repl_unpack.wasm", KIT / "unpack.wasm")
    for f in ("kernel.js", "fs.js", "thread-worker.js", "browser-host.js", "LICENSE"): shutil.copy(fetch(KERNEL + f), KIT / "kernel" / f)
    shutil.copy(fetch(SITE + "dist/licenses.html"), KIT / "licenses.html")
    said = [json.loads((metadata(c).parent / "outline" / f"{c}.json").read_text()) for c in ("oi_ui", "oi_ui_kit")]
    (KIT / "about.json").write_text(json.dumps(said[0] | said[1], ensure_ascii=False, separators=(",", ":")))
    (KIT / "suggest.json").write_text(json.dumps(suggestions(Path(sysroot()) / "lib/rustlib/src/rust/library"), ensure_ascii=False, separators=(",", ":")))
    (KIT / "kit.json").write_text(json.dumps({"packs": packs, "ready": [], "host": hashlib.sha256((KIT / "host/oi_bg.wasm").read_bytes()).hexdigest()[:12]}))
    shutil.copytree(Path(__file__).with_name("web"), OUT, dirs_exist_ok=True)
    run("node", Path(__file__).with_name("ready.mjs"), OUT, *examples)
    for f in sorted(p for p in KIT.rglob("*") if p.is_file()): print(f"{f.stat().st_size:>10}  {f.relative_to(OUT)}")

if __name__ == "__main__":
    if len(sys.argv) > 1 and re.search(r"rustc(\.exe)?$", sys.argv[1]): outlining(sys.argv[1:])
    main(sys.argv[1:] or sorted(map(str, ROOT.glob("examples/repl/src/examples/*.rs"))))
