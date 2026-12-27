//! Drives the REPL from the command line: `cargo run -p repl --features headless --bin repl-agent -- help`
fn main() {
    oi_ui::headless::cli(|window| oi_ui::element::component(repl::App::props().window(oi_ui::reactive::Mut(window))))
}
