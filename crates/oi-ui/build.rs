//! Names for what there is to run on, besides `target_family = "wasm"` for a browser.
use std::env::var;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(native, bare)");
    let (web, none) = (
        var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|f| f == "wasm"),
        var("CARGO_CFG_TARGET_OS").is_ok_and(|o| o == "none"),
    );
    // An operating system, with files, windows and a graphics driver.
    if !web && !none {
        println!("cargo::rustc-cfg=native")
    }
    // Neither that nor a browser: `bare.rs` says what's left.
    if !web && none {
        println!("cargo::rustc-cfg=bare")
    }
}
