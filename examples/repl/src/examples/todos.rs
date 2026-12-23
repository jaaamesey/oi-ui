use oi_ui::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        todos := List::from(["Read the code", "Change something", "Press Run"])
        draft := ""
        add := || if !draft.is_empty() { todos.push(draft); draft = "" }

        <page width=100>
            <text role=heading style=headline>"Things to do"</>
            <v bg=surface r=xl shadow=2 clip>
                <h px=4 py=3 gap=2>
                    <input value={draft} placeholder="What else?" w=fill py=2 onEnter={add} />
                    <btn onClick={add} disabled={draft.is_empty()}>"Add"</>
                </>
                for todo in todos {
                    <divider />
                    <Todo name={todo} />
                }
            </>
        </>

    Todo(name: Str) =
        done := false
        gone := use_ease(if done { 1.0 } else { 0.0 }, 220)

        <h px=2 py=1 gap=1>
            <check value={done} label={name} />
            <text strike={gone} opacity={1.0 - gone * 0.5}>{name}</>
        </>
}
