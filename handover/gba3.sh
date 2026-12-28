export RUSTUP_TOOLCHAIN=1.97.0
cd /home/user/oi-ui-bench; examples/gameboy/build.sh --features times > /tmp/gba-bench.build 2>&1 && cp target/gameboy.gba /tmp/ahead.gba && echo GBADONE || echo failed
