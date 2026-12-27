use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        mut count := 0
        doubled := count * 2

        <page width=90>
            <text role=heading style=headline>"Counter"</>
            <v bg=surface r=xl shadow=2 pad=6 gap=5>
                <text style=display color=primary place=center>{count}</>
                <text color=on_surface_dim place=center>"Double: {doubled}"</>
                <h gap=2 justify=center>
                    <btn look=soft onClick={|| count -= 1}>"-"</>
                    <btn onClick={|| count += 1}>"+"</>
                </>
            </>
        </>
}
