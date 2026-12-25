//! Links it again when only where things go in memory has changed, which cargo doesn't know about.
fn main() {
    println!("cargo::rerun-if-changed=gba.ld");
}
