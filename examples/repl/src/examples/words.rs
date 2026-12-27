use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        mut text := "The quick brown fox jumps over the lazy dog."
        words := text.split_whitespace().count()
        longest := text.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0)

        <page width=120>
            <text role=heading style=headline>"Word count"</>
            <v bg=surface r=xl shadow=2 pad=5>
                <textarea value={mut text} label="Text" min_h=30 />
            </>
            <h gap=3>
                <Stat name="Words" value="{words}" />
                <Stat name="Characters" value="{text.chars().count()}" />
                <Stat name="Longest word" value="{longest}" />
            </>
        </>

    Stat(name: Str, value: Str) =
        <v w=fill bg=primary_soft ink=on_primary_soft r=lg pad=4 gap=1>
            <text style=caption>{name}</>
            <text style=title>{value}</>
        </>
}
