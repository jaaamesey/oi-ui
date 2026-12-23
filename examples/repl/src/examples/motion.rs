use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        pal := ctx(Palette)
        on := false
        t := ease(on, 600)

        <page width=100>
            <text role=heading style=headline>"Animation"</>
            <v h=60 bg=surface r=xl shadow=2 pad=6 align=start>
                <v w=12 h=12 r={t.between(6, 2)} bg={t.between(pal.primary, pal.danger)} dx={t.between(0, 60)} dy={t.between(0, 30)} />
            </>
            <h gap=3>
                <check value={on} label="Animate" />
                <text>"{t * 100.0:.0}%"</>
            </>
        </>
}
