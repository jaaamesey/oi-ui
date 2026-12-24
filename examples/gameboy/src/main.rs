//! TodoMVC on a Game Boy Advance. `./build.sh` makes a ROM of it, and `./build-dmg.sh` one for the first Game Boy.
#![cfg_attr(all(target_os = "none", not(target_family = "wasm")), no_std, no_main)]
extern crate alloc;
#[cfg(any(feature = "headless", target_os = "none"))]
mod app;
#[cfg(any(feature = "headless", target_os = "none"))]
mod console;
#[cfg(all(target_os = "none", not(target_family = "wasm")))]
mod gba;
#[cfg(all(feature = "headless", not(target_os = "none")))]
mod preview;
#[cfg(all(feature = "headless", not(target_os = "none")))]
mod dmg;

#[cfg(all(feature = "headless", not(target_os = "none")))]
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "dmg") { dmg::main(args.get(1).map(|a| &**a)) } else { preview::main() }
}
#[cfg(not(any(feature = "headless", target_os = "none")))]
fn main() { println!("`examples/gameboy/build.sh` makes a ROM, and `--features headless` draws the same thing here") }
