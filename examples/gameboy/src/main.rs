//! TodoMVC on a Game Boy Advance. `./build.sh` makes a ROM of it.
#![cfg_attr(all(target_os = "none", not(target_family = "wasm")), no_std, no_main)]
extern crate alloc;
#[cfg(any(feature = "headless", target_os = "none"))]
#[cfg_attr(feature = "breaks", path = "breaks.rs")]
mod app;
#[cfg(any(feature = "headless", target_os = "none"))]
mod console;
#[cfg(all(target_os = "none", not(target_family = "wasm")))]
mod gba;
#[cfg(all(feature = "headless", not(target_os = "none")))]
mod preview;
#[cfg(any(feature = "headless", target_os = "none"))]
mod soft;

#[cfg(all(feature = "headless", not(target_os = "none")))]
fn main() {
    preview::main()
}
#[cfg(not(any(feature = "headless", target_os = "none")))]
fn main() {
    println!("`examples/gameboy/build.sh` makes a ROM, and `--features headless` draws the same thing here")
}
