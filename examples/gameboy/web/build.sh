#!/bin/sh
# Puts the ROM in a page with an emulator, in dist/gameboy. Needs what ../build.sh does, and Emscripten (emcc).
set -e
cd "$(dirname "$0")/../../.."
examples/gameboy/build.sh
version=0.10.5
mgba=target/mgba-$version
if [ ! -e $mgba/LICENSE ]; then rm -rf $mgba; git clone -q -c advice.detachedHead=false --depth 1 -b $version https://github.com/mgba-emu/mgba.git $mgba; fi
out=dist/gameboy
mkdir -p $out
if [ ! -e $mgba/player.wasm ] || [ examples/gameboy/web/player.c -nt $mgba/player.wasm ]; then
  core=$(ls $mgba/src/arm/*.c $mgba/src/gba/*.c $mgba/src/gba/cart/*.c $mgba/src/gba/renderers/*.c $mgba/src/gba/sio/*.c $mgba/src/gba/cheats/*.c $mgba/src/core/*.c $mgba/src/util/*.c $mgba/src/util/vfs/vfs-mem.c $mgba/src/gb/audio.c $mgba/src/third-party/blip_buf/blip_buf.c $mgba/src/third-party/inih/ini.c \
    | grep -vE "/debugger|/test/|/renderers/gl|/core/(scripting|thread|library|rewind)|/util/(gui|gbk-table|ring|elf-read|image|convolve|sfo)")
  emcc -O3 -flto -D_GNU_SOURCE -DM_CORE_GBA -DMINIMAL_CORE=2 -DDISABLE_THREADING -DHAVE_STRDUP -DHAVE_STRNDUP -DHAVE_STRLCPY -DHAVE_LOCALTIME_R -DHAVE_LOCALE -w \
    -I$mgba/include -I$mgba/src examples/gameboy/web/player.c $core -o $mgba/player.js \
    -sMODULARIZE -sEXPORT_ES6 -sENVIRONMENT=web -sALLOW_MEMORY_GROWTH -sFILESYSTEM=0 -sEXPORTED_FUNCTIONS=_malloc -sEXPORTED_RUNTIME_METHODS=HEAPU8
fi
cp examples/gameboy/web/index.html target/gameboy.gba $mgba/player.js $mgba/player.wasm $out/
cp $mgba/LICENSE $out/mgba-LICENSE.txt
echo "$out: $(wc -c < $out/player.wasm) bytes of emulator, $(gzip -9c $out/player.wasm | wc -c) gzipped"
