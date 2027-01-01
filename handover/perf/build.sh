#!/bin/bash
# Builds each design from a clean export of its commit (git archive), all the same way, into dist/<design>/<example>.
# Usage: build.sh [designs, such as "old a a2"]
export PATH=SCRATCH/perf/bin:$PATH; unset CARGO_TARGET_DIR
for n in ${1:-old a a2}; do cd SCRATCH/perf/src/$n; for e in virtualisation todomvc; do CARGO_BUILD_JOBS=3 nice ./build-web.sh $e || exit 1; done; mkdir -p SCRATCH/perf/dist; ln -sfn SCRATCH/perf/src/$n/dist SCRATCH/perf/dist/$n; done
