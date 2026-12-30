//! Drives the gallery from the command line: `cargo run -p gallery --features headless -- help`
fn main() {
    // Pictures are found the way a page would find them.
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/web")).expect("run where it was built");
    oi_ui::headless::cli(|window| oi_ui::element::component(gallery::App::props().window(window)))
}
