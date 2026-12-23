#!/bin/sh
# Builds an example for the web into dist/<name>. Needs: rustup target add wasm32v1-none,
# cargo install wasm-bindgen-cli (same version as Cargo.lock), and optionally wasm-opt.
set -e
cd "$(dirname "$0")"
name=${1:-todomvc}
out=dist/$name
cargo build -p "$name" --lib --release --target wasm32v1-none
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-name app --out-dir "$out" "target/wasm32v1-none/release/$name.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals "$out/app_bg.wasm" -o "$out/app_bg.wasm"
fi
cp "examples/$name/web/index.html" "$out/"
# Only fetched when some text needs them: the full shaper, and fonts beyond English.
cargo build -p oi-ui-shaper --lib --release --target wasm32v1-none
cp target/wasm32v1-none/release/oi_ui_shaper.wasm "$out/shaper.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals "$out/shaper.wasm" -o "$out/shaper.wasm"
fi
rm -rf "$out/fonts"
cp -r crates/oi-ui/fonts/web "$out/fonts"
cp crates/oi-ui/fonts/OFL.txt "$out/fonts/"
echo "$out: $(wc -c < "$out/app_bg.wasm") bytes of wasm, $(gzip -9c "$out/app_bg.wasm" | wc -c) gzipped"
