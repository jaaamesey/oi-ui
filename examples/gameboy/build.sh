#!/bin/sh
# Makes target/gameboy.gba, or with `--features times` one that logs how long each frame took. Needs: rustup component add rust-src, and apt install gcc-arm-none-eabi
set -e
cd "$(dirname "$0")/../.."
here=examples/gameboy
# Letters, shadows and icons, drawn here as that takes the console seconds.
cargo run -q --release -p gameboy --features headless -- pack
# The processor has no numbers with a point in them. GCC's own way of doing without is much the fastest, so it comes before Rust's.
floats=$(arm-none-eabi-gcc -marm -march=armv4t -print-libgcc-file-name)
# There's no ready-made `core` for this processor, and stable Rust only builds one if told that it may.
RUSTC_BOOTSTRAP=1 CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_TARGET_ARMV4T_GBA_RUSTFLAGS="-Zpre-link-arg=$floats -Clink-arg=-T$PWD/$here/gba.ld -Clink-arg=--gc-sections" \
  cargo build -p gameboy --release --target $here/armv4t-gba.json -Zjson-target-spec -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem "$@"
root=$(rustc --print sysroot)
LD_LIBRARY_PATH=$root/lib "$root/lib/rustlib/$(rustc -vV | sed -n 's/host: //p')/bin/rust-objcopy" -O binary target/armv4t-gba/release/gameboy target/gameboy.gba
echo "target/gameboy.gba: $(wc -c < target/gameboy.gba) bytes"
