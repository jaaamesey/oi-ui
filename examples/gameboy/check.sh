#!/bin/sh
# Adds todos in target/gameboy.gba, turns it off and on again, and goes through what was saved: it fails if anything panics on the way,
# as it does when it runs out of memory or stack. Needs: apt install libmgba-dev
set -e
cd "$(dirname "$0")/../.."
cc -O2 -o target/gba tools/gba.c -lmgba
at=$(mktemp -d) save=$at/todos.sav log=$at/log
trap 'rm -rf "$at"' EXIT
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
