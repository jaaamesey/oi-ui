#!/bin/sh
# Adds todos in target/gameboy.gba, turns it off and on again, and goes through what was saved: it fails if anything panics on the way,
# as it does when it runs out of memory or stack. After `build.sh --features breaks` it's `check.sh breaks`, which goes the other way: things
# panic all the time, and the rest has to go on. Needs: apt install libmgba-dev
set -e
cd "$(dirname "$0")/../.."
cc -O2 -o target/gba tools/gba.c -lmgba
at=$(mktemp -d) save=$at/todos.sav log=$at/log
trap 'rm -rf "$at"' EXIT
if [ "$1" = breaks ]; then
  # An index too far, far more memory than there is, and a callback. After each it goes to what's outside, and then has the broken part start again.
  # What has focus goes with it, so every time that starts at the top.
  on='press vA wait 20 press vA wait 20'
  target/gba target/gameboy.gba "$save" wait 100 press vvAA wait 20 $on press vvvA wait 20 $on press vvvvA wait 20 $on press vA wait 20 > "$log" 2>&1
  for want in "failed: index out of bounds: the len is 2 but the index is 2" "failed: memory allocation of 1048576 bytes failed" \
    "failed: index out of bounds: the len is 1 but the index is 1" "outside 4"; do
    grep -aq "$want" "$log" || { cat "$log"; echo "it never said: $want"; exit 1; }
  done
  echo "whatever breaks, the rest goes on"
  exit
fi
for n in 1 4 16; do
  rm -f "$save"
  adds=$(printf 'AS%.0s' $(seq $n))
  target/gba target/gameboy.gba "$save" wait 200 press "$adds" wait 60 > "$log" 2>&1
  target/gba target/gameboy.gba "$save" wait 300 press RRRRRRRRRRLLLLLLLLLLAS wait 60 >> "$log" 2>&1
  if grep -a panicked -A 1 "$log"; then echo "$n todos: it stopped"; exit 1; fi
  # Without what was saved it would all be fine, and prove nothing.
  grep -aq todos "$save" || { echo "$n todos: nothing was saved"; exit 1; }
  echo "$n todos: fine"
done
