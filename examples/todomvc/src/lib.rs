//! TodoMVC, built with oi-ui.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use oi_ui_kit::prelude::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Todo {
    pub title: Str,
    pub done: bool,
}

fn load() -> List<Todo> {
    let saved = storage::load("todos").unwrap_or_default();
    saved
        .lines()
        .filter_map(|l| l.split_at_checked(1))
        .map(|(done, title)| Todo {
            title: title.into(),
            done: done == "x",
        })
        .collect()
}
fn save(todos: &[Todo]) {
    let lines: Vec<String> = todos
        .iter()
        .map(|t| format!("{}{}", if t.done { 'x' } else { '-' }, t.title))
        .collect();
    storage::save("todos", lines.join("\n"))
}

/// What can be listed, and the route that lists it, so back, reload and links work.
const FILTERS: [(&str, &str); 3] = [("All", "/"), ("Active", "/active"), ("Completed", "/completed")];
const CROSS: &str = "M7 7 L17 17 M17 7 L7 17";
const CHECK_ALL: &str = "M1.5 12.5 L6.5 17.5 L15.5 7.5 M11.5 16.5 L12.5 17.5 L22 7.5";

oi_ui::launch!(App);

ui! {
    App(mut window: Window) =
        mut todos := load()
        effect(|| save(&todos.snapshot()))

        <page>
            <text role=heading style=display color=primary place=center>"todos"</>
            <Card mut todos mut window />
            <text style=caption color=on_surface_faint place=center>
                "Double-" {if window.touch { "tap" } else { "click" }} " a todo to edit it"
            </>
        </>

    Card(mut todos: List<Todo>, mut window: Window) =
        active := window.route == "/active"
        completed := window.route == "/completed"
        visible := todos.filter(|t| if active { !t.done } else { t.done || !completed })
        left := todos.filter(|t| !t.done).len()

        <v bg=surface r=xl shadow=2 clip>
            <NewTodo mut todos left />
            for mut t in visible {
                <divider />
                <Row mut t onRemove={|| todos.remove(t)} />
            }
            if visible.is_empty() && !todos.is_empty() {
                <divider />
                <text py=8 place=center color=on_surface_faint>
                    {if active { "Nothing left to do" } else { "Nothing completed yet" }}
                </>
            }
            if !todos.is_empty() {
                <divider />
                <Footer mut todos left mut window />
            }
        </>

    NewTodo(mut todos: List<Todo>, left: usize) =
        mut draft := ""
        mut focused := true
        add := || {
            if !draft.trim().is_empty() {
                todos.push(Todo {
                    title: draft.trim().into(),
                    done: false,
                });
                draft = ""
            }
        }

        <h px=3 py=3 gap=2>
            if todos.is_empty() {
                <v w=10 />
            } else {
                <ToggleAll mut todos left />
            }
            <input
                value={mut draft}
                placeholder="What needs to be done?"
                style=title
                weight=regular
                w=fill
                py=2.5
                focus={mut focused}
                onEnter={add}
            />
        </>

    ToggleAll(mut todos: List<Todo>, left: usize) =
        pal := ctx(Palette)
        all_done := left == 0
        <IconBtn
            path={CHECK_ALL}
            label="Mark all as complete"
            ink={if all_done { pal.primary } else { pal.on_surface_faint }}
            onClick={|| {
                let done = !all_done;
                todos.each(|t| t.done = done)
            }}
        />

    Row(mut t: Todo, on_remove: On) =
        pal := ctx(Palette)
        mut hover := false
        mut editing := false
        mut draft := ""
        gone := ease(t.done, 220)
        commit := || {
            if editing {
                editing = false;
                if draft.trim().is_empty() {
                    on_remove()
                } else {
                    t.title = draft.trim().into()
                }
            }
        }

        <h role=listitem px=3 py=2 gap=2 bg={if hover { pal.surface_low } else { pal.surface }} mut hover>
            <Check value={mut t.done} label={t.title} />
            if editing {
                <input
                    value={mut draft}
                    label="Edit todo"
                    w=fill
                    py=2
                    px=3
                    r=md
                    bg=surface
                    border=0.5
                    border_color=primary
                    focus={mut editing}
                    onEnter={commit}
                    onBlur={commit}
                    onEscape={|| editing = false}
                />
            } else {
                <v
                    w=fill
                    py=2
                    onDoubleClick={|| {
                        draft = t.title;
                        editing = true
                    }}
                >
                    <text strike={gone} color={pal.on_surface.mix(pal.on_surface_faint, gone)}>{t.title}</>
                </>
            }
            <v opacity={if hover { 1.0 } else { 0.55 }}>
                <IconBtn path={CROSS} label="Delete {t.title}" onClick={on_remove} />
            </>
        </>

    Footer(mut todos: List<Todo>, left: usize, mut window: Window) =
        // The words depend on the room, not on the screen.
        roomy := space.w > 148
        noun := if left == 1 { "item" } else { "items" }
        any_done := left < todos.len()
        clear := || todos.retain(|t| !t.done)

        <v px=4 py=3 gap=3>
            <h justify=between gap=2>
                // Equal fills either side keep the filters in the middle.
                <text w=fill style=label weight=regular color=on_surface_dim>
                    {if roomy { "{left} {noun} left" } else { "{left} left" }}
                </>
                if roomy { <Filters mut window /> }
                <h w=fill justify=end opacity={if any_done { 1.0 } else { 0.0 }}>
                    <btn look=plain disabled={!any_done} onClick={clear}>
                        {if roomy { "Clear completed" } else { "Clear done" }}
                    </>
                </>
            </>
            if !roomy { <v place=center><Filters mut window /></> }
        </>

    Filters(mut window: Window) =
        route := if window.route.is_empty() { "/" } else { window.route }
        <h gap=1>
            for f in FILTERS {
                <btn look={if route == f.1 { soft } else { plain }} onClick={|| window.route = "{f.1}"}>{f.0}</>
            }
        </>
}
