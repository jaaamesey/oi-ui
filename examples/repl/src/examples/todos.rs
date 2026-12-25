use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    App() =
        todos := ["Buy milk", "Walk the dog", "Water the plants"]
        draft := ""
        add := || {
            if !draft.is_empty() {
                todos.push(draft);
                draft = ""
            }
        }

        <page width=100>
            <text role=heading style=headline>"Todos"</>
            <v bg=surface r=xl shadow=2 clip>
                <h px=4 py=3 gap=2>
                    <input value={draft} placeholder="Add a todo" w=fill py=2 onEnter={add} />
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
        gone := ease(done, 220)

        <h px=2 py=1 gap=1>
            <check value={done} label={name} />
            <text strike={gone} opacity={1.0 - gone * 0.5}>{name}</>
        </>
}
