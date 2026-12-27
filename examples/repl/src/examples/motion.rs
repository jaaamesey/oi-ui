use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        pal := ctx(Palette)
        mut on := false

        <page width=100>
            <text role=heading style=headline>"Animation"</>
            <v h=60 bg=surface r=xl shadow=2 pad=6 align=start>
                <v
                    w=12
                    h=12
                    r={on.ease(6, 2, 600)}
                    bg={on.ease(pal.primary, pal.danger, 600)}
                    dx={on.ease(0, 60, 600)}
                    dy={on.ease(0, 30, spring(600, 0.4))}
                />
            </>
            <h gap=3>
                <check value={mut on} label="Animate" />
                <text>"{on.ease(0, 100, 600):.0}%"</>
            </>
        </>
}
