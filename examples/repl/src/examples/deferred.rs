use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

const WORDS: &str = "is one of many, and all of them are measured again when their size changes";

ui! {
    App() =
        pal := ctx(Palette)
        mut deferred := true
        mut size := 4.0
        mut slow := false
        // Goes back and forth for good, unless something holds up the frame.
        swing := ease_from(
            0.0,
            1.0,
            Motion::new(|ms| {
                let t = (ms / 1000.0 % 2.0 - 1.0).abs();
                Some(t * t * (3.0 - 2.0 * t))
            }),
        )

        <page width=120>
            <text role=heading style=headline>"Expensive layout"</>
            <v w=60 h=6 r=full bg={pal.surface_high} align=start>
                <v w=6 h=6 r=full bg=primary dx={swing * 54.0} />
            </>
            <text>"Drag the slider. Without `deferred` the ball stops while 3,000 lines are measured."</>
            <h gap=3>
                <text>"Deferred"</>
                <switch value={mut deferred} label="Deferred" />
                <slider value={mut size} min=3 max=7 label="Text size" />
            </>
            <text style=label color=on_surface_dim>{if slow { "Measuring…" } else { "Up to date" }}</>
            <v h=90 bg=surface r=lg shadow=1 clip>
                <v scroll h=fill pad=4>
                    if deferred {
                        <v deferred keepOld busy={mut slow} fallback={<text>"One moment"</>}>
                            <Lines size />
                        </>
                    } else {
                        <Lines size />
                    }
                </>
            </>
        </>

    // `eager` has all of them there at once. Without it a list only makes those near the view, and needs none of this.
    Lines(size: f32) =
        <v gap=2>for i in 0..3000 eager { <text size={size}>"Line {i} {WORDS}"</> }</>
}
