use oi_ui::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        count := 0
        doubled := count * 2

        <page width=90>
            <text role=heading style=headline>"Counter"</>
            <v bg=surface r=xl shadow=2 pad=6 gap=5>
                <text style=display color=primary place=center>{count}</>
                <text color=on_surface_dim place=center>"Twice that is {doubled}"</>
                <h gap=2 justify=center>
                    <btn look={Look::Soft} onClick={|| count -= 1}>"Less"</>
                    <btn onClick={|| count += 1}>"More"</>
                </>
            </>
        </>
}
