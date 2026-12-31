// Runs rustc, which is itself a wasm program, on what ../build.py put in kit/.
import { Kernel, importedMemory } from "./kit/kernel/kernel.js";
import { about } from "./about.js";
import { answer } from "./complete.js";

/** Unpacks a file of the kit's a piece at a time, as `unpack.wasm` hands them out. */
export function* unpacked(unpacker, bytes) {
  const { memory, input, next, output } = new WebAssembly.Instance(unpacker, {}).exports;
  const at = input(bytes.length);
  new Uint8Array(memory.buffer, at, bytes.length).set(bytes);
  for (let n; (n = next()); ) {
    if (n < 0) throw new Error("the compiler download is corrupted");
    yield new Uint8Array(memory.buffer, output(), n).slice();
  }
}

/** `limits` are the most memory rustc may use, in 64 KiB pages: each is tried until the browser agrees to one. */
export async function loadRustc({ packs, read, limits, ...kernelOptions }) {
  const unpacker = await WebAssembly.compile(await read("unpack.wasm"));
  const kernel = new Kernel(kernelOptions), { fs } = kernel;
  const [program, ...libraries] = packs;

  // Compiled while it's unpacked, so that it never exists as a whole.
  const compiling = read(program.url).then((packed) => {
    const pieces = unpacked(unpacker, packed), first = pieces.next().value;
    const body = new ReadableStream({
      start(c) { c.enqueue(first) },
      pull(c) { const { value, done } = pieces.next(); if (done) c.close(); else c.enqueue(value) },
    });
    const limitsIn = importedMemory(first);
    return WebAssembly.compileStreaming(new Response(body, { headers: { "content-type": "application/wasm" } }))
      .then((module) => ({ module, limits: limitsIn, maxPages: limits }));
  });
  const library = read("about.json").then((bytes) => JSON.parse(new TextDecoder().decode(bytes)));
  const externs = [];
  const filling = libraries.map(async ({ url, files }) => {
    const pieces = unpacked(unpacker, await read(url));
    let left = new Uint8Array();
    for (const [path, size] of files) {
      const file = new Uint8Array(size);
      for (let at = 0; at < size; ) {
        if (!left.length) left = pieces.next().value;
        const n = Math.min(left.length, size - at);
        file.set(left.subarray(0, n), at);
        left = left.subarray(n); at += n;
      }
      fs.mkdirp(`/${path.slice(0, path.lastIndexOf("/"))}`);
      fs.writeFile(`/${path}`, file);
      const ours = path.match(/lib(oi_ui|oi_ui_kit)\.rmeta$/);
      if (ours) externs.push("--extern", `${ours[1]}=/${path}`);
    }
  });
  const [rustc] = await Promise.all([compiling, ...filling]);
  fs.mkdirp("/tmp");
  fs.mkdirp("/work");

  /** Runs rustc on a program, and gives what it had to say about it and what it wrote. `running` gets the process, to stop it with `kernel.kill`. */
  async function run(source, running, ...how) {
    fs.writeFile("/work/main.rs", source);
    let said = "", wrote = "";
    const text = new TextDecoder(), output = new TextDecoder();
    const rustcProcess = kernel.spawn(rustc, {
      args: ["rustc", "/work/main.rs", ...how, "--crate-type=lib", "--crate-name=repl", "--edition=2024",
        "--target=wasm32v1-none", "--sysroot=/sysroot", "-Cpanic=abort", "-Copt-level=1", "-Ccodegen-units=1", "-Zshare-generics=no",
        // What a real program would say at the top, without moving any lines.
        "-Zcrate-attr=no_std", "--extern=alloc",
        "-Zwasm-proc-macros", "-Zthreads=1", "-Ldependency=/crates", ...externs, "--error-format=json"],
      env: { HOME: "/tmp", TMPDIR: "/tmp" },
      stdout(bytes) { wrote += output.decode(bytes, { stream: true }) }, stderr(bytes) { said += text.decode(bytes, { stream: true }) },
    });
    running?.(rustcProcess);
    const code = await rustcProcess.exited;
    const errors = said.split("\n").filter((l) => l.startsWith("{")).map((l) => problem(JSON.parse(l))).filter(Boolean);
    // It ran out of memory, or has a bug of its own.
    if (code !== 0 && !errors.some((e) => e.level === "error")) throw new Error(said.trim().split("\n").pop() || `rustc stopped with code ${code}`);
    return { done: code === 0, errors, wrote };
  }
  /** Compiles a program to an object file, which kit/host/ can run. */
  async function compile(source, running) {
    if (fs.readFile("/work/main.o")) fs.remove("/work/main.o");
    const { done, errors } = await run(source, running, "-o", "/work/main.o", "--emit=obj");
    return { wasm: done ? fs.readFile("/work/main.o")?.slice() : undefined, errors };
  }
  /** What's wrong with a program, in a fraction of the time, and if that's nothing much, what each name in it is. Between
   *  the two it asks whether anyone still wants to know, as Safari has to let each finish. */
  async function check(source, running, wanted) {
    const { done, errors } = await run(source, running, "-o", "/work/main.rmeta", "--emit=metadata");
    if (!done || wanted && !wanted()) return { errors, names: [] };
    const { wrote } = await run(source, running, "-Zunpretty=thir-flat");
    return { errors, names: about(wrote, source, await library) };
  }
  /** What type something in a program has, which complete.js wrote for that. */
  async function type(source, running) {
    // Long types would go to a file.
    const { errors } = await run(source, running, "-o", "/work/main.rmeta", "--emit=metadata", "-Zwrite-long-types-to-disk=no");
    return answer(errors);
  }
  return { compile, check, type, kernel, rustc };
}

/** One of rustc's messages, in the terms of what was typed. */
function problem({ level, message, spans }) {
  if (level !== "error" && level !== "warning") return;
  let at = spans.find((s) => s.is_primary);
  const label = at?.label;
  // Where it's about code a macro wrote, that's where the macro was used.
  while (at?.expansion && at.file_name !== "/work/main.rs") at = at.expansion.span;
  if (!at) return; // "Aborting due to 2 previous errors", and the like.
  return {
    level, message: label && !message.includes(label) ? `${message}: ${label}` : message,
    line: at.line_start, col: at.column_start, endLine: at.line_end, endCol: at.column_end,
  };
}
