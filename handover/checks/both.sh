#!/bin/bash
# Builds examples of a worktree: both.sh DIR TARGET demo...
S=SCRATCH; cd $S/$1; t=$2; shift 2
export CARGO_TARGET_DIR=$S/$t
sed "s#target/wasm32v1-none#$S/$t/wasm32v1-none#g" build-web.sh > build-here.sh; chmod +x build-here.sh
for p in $@; do ./build-here.sh $p > $S/w-$t-$p.txt 2>&1 || { grep -E "^error" -A9 $S/w-$t-$p.txt | head -40; exit 1; }; tail -1 $S/w-$t-$p.txt; done; rm build-here.sh
