#!/bin/sh
# Makes target/gameboy.gb, for the first Game Boy. Needs: apt install sdcc binutils-arm-none-eabi. Trying every button takes minutes.
set -e
cd "$(dirname "$0")/../.."
sdasgb -o target/dmg.rel examples/gameboy/dmg.s
sdldgb -i target/dmg.ihx target/dmg.rel
arm-none-eabi-objcopy -I ihex -O binary target/dmg.ihx target/dmg.bin
cargo run -q --release -p gameboy --features headless -- dmg
