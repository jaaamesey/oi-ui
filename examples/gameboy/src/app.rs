//! The TodoMVC there already is, with letters to pick from under it while a field has focus.
use alloc::string::String;
use oi_ui_kit::prelude::*;

/// The last is a space.
const KEYS: [&str; 3] = ["abcdefghijklm", "nopqrstuvwxyz", "0123456789.! "];
const ACROSS: usize = 13;

ui! {
    App(mut window: Window) =
        mut at := 0usize
        // The arrows go around the letters, and past the first and last row on to whatever is before or after the field.
        press := |k: Key| {
            if !typing() || k.shift {
                return;
            }
            let to = match &*k.key {
                "ArrowLeft" => at / ACROSS * ACROSS + (at + ACROSS - 1) % ACROSS,
                "ArrowRight" => at / ACROSS * ACROSS + (at + 1) % ACROSS,
                "ArrowUp" if at >= ACROSS => at - ACROSS,
                "ArrowDown" if at < ACROSS * 2 => at + ACROSS,
                "Enter" => {
                    insert(&KEYS[at / ACROSS][at % ACROSS..][..1]);
                    at
                }
                _ => return,
            };
            at = to;
            k.take()
        }

        <provide {Material::plain()}>
            <v h=fill bg=background onKey={press}>
                <v h=fill w=fill clip>
                    <todomvc::App mut window />
                </>
                if typing() { <Keys at /> }
            </>
        </>

    /// One row at a time, and all of that one text: there's little room, on the screen and in memory.
    Keys(at: usize) =
        pal := ctx(Palette)
        on := at % ACROSS * (1 + GAP.len())
        <v w=fill py=1 bg=surface align=center>
            <text
                wrap=false
                style=body
                color=on_surface_faint
                inks={[(on, pal.primary), (on + 1, pal.on_surface_faint)]}
            >
                {spread(KEYS[at / ACROSS])}
            </>
        </>
}

const GAP: &str = "   ";
fn spread(keys: &str) -> String {
    keys.chars()
        .flat_map(|c| [if c == ' ' { '_' } else { c }].into_iter().chain(GAP.chars()))
        .collect::<String>()
        .trim_end()
        .into()
}
