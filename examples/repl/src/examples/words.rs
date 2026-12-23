use oi_ui::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        text := "Every size, colour and glyph here follows from this text, and only what changed is worked out again."
        words := text.split_whitespace().count()
        longest := text.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0)

        <page width=120>
            <text role=heading style=headline>"Words"</>
            <v bg=surface r=xl shadow=2 pad=5>
                <textarea value={text} label="Your text" min_h=30 />
            </>
            <h gap=3>
                <Fact name="Words" value="{words}" />
                <Fact name="Letters" value="{text.len()}" />
                <Fact name="Longest word" value="{longest}" />
            </>
        </>

    Fact(name: Str, value: Str) =
        <v w=fill bg=primary_soft ink=on_primary_soft r=lg pad=4 gap=1>
            <text style=caption>{name}</>
            <text style=title>{value}</>
        </>
}
