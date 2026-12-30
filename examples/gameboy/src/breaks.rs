//! What breaks in all kinds of ways, to see that everything else goes on. It logs what `check.sh` looks for.
#![expect(unused_mut, reason = "the console lends its window to whatever app it has")]
use crate::gba::log;
use alloc::vec;
use oi_ui_kit::prelude::*;

fn say(what: Str) {
    log(&what)
}

/// So much that there's never enough.
fn room(much: usize) -> usize {
    vec![0u8; much].len()
}

ui! {
    App(mut window: Window) =
        mut outside := 0
        effect(|| say("outside {outside}"))
        <v bg=background>
            <Press label="Outside {outside}" onClick={|| outside += 1} />
            <v failed={|why, retry| <Failed why retry />}><Part /></>
            <text>"{window.w}"</>
        </>
    Failed(why: Str, retry: On) =
        effect(|| say("failed: {why}"))
        <Press label="Again" onClick={retry} />
    Part() =
        mut inside := 0
        mut much := 0
        effect(|| say("inside {inside}"))
        <Press label={["Far", "Further"][inside]} onClick={|| inside += 1} />
        <Press label="Much" onClick={|| much = 1 << 20} />
        <Press label="Callback" onClick={|| log(["too far"][inside + 1])} />
        <text>"{room(much)}"</>
    Press(label: Str, on_click: On) =
        <v role=button label={label} onClick={on_click}>
            <text>{label}</>
        </>
}
