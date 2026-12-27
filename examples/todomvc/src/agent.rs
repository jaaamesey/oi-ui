//! Drives TodoMVC from the command line: `cargo run -p todomvc --features headless -- help`
fn main() {
    oi_ui::headless::cli(|window| oi_ui::element::component(todomvc::App::props().window(oi_ui::reactive::Mut(window))))
}
