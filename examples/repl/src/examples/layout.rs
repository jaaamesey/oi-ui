use oi_ui::prelude::*;

oi_ui::launch!(App);

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

ui! {
    App() =
        <page width=200>
            <text role=heading style=headline>"The room decides"</>
            // Shapes itself by the room it's given, not by the window's width.
            <Week />
            <h gap=4 align=stretch>
                <v w=40%><Week /></>
                <v w=fill><Week /></>
            </>
        </>

    Week() =
        roomy := space.w > 90

        <v bg=surface r=lg shadow=1 pad=4 gap=3>
            <text style=label color=on_surface_dim>"{space.w} units wide"</>
            <h wrap gap=2>
                for day in DAYS {
                    <v w=fill min_w={if roomy { 10 } else { 16 }} py=2 r=md bg=primary_soft ink=on_primary_soft>
                        <text style=label place=center>{day}</>
                    </>
                }
            </>
        </>
}
