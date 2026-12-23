use oi_ui::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        on := false
        t := use_ease(if on { 1.0 } else { 0.0 }, 600)

        <page width=100>
            <text role=heading style=headline>"Motion"</>
            <v h=60 bg=surface r=xl shadow=2 pad=6 align=start>
                <v w=12 h=12 r={6.0 - t * 4.0} bg=primary dx={t * 60.0} dy={t * 30.0} />
            </>
            <h gap=3>
                <check value={on} label="Away" />
                <text>"{t * 100.0:.0}% of the way there"</>
            </>
        </>
}
