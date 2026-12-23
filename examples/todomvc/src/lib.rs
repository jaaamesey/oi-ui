//! TodoMVC, built with oi-ui.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use oi_ui::prelude::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Todo { pub id: u32, pub title: Str, pub done: bool }

/// Which todos are listed. Lives in the route, so back, reload and links work.
#[derive(Clone, Copy, PartialEq)]
pub enum Show { All, Active, Completed }

impl Show {
    fn of(route: &str) -> Self { match route { "/active" => Show::Active, "/completed" => Show::Completed, _ => Show::All } }
    fn route(self) -> Str { match self { Show::All => "/", Show::Active => "/active", Show::Completed => "/completed" }.into() }
    fn name(self) -> Str { match self { Show::All => "All", Show::Active => "Active", Show::Completed => "Completed" }.into() }
    fn admits(self, t: &Todo) -> bool { match self { Show::All => true, Show::Active => !t.done, Show::Completed => t.done } }
}

fn load() -> List<Todo> {
    let saved = storage::load("todos").unwrap_or_default();
    let todo = |(i, line): (usize, &str)| line.split_at_checked(1).map(|(done, title)| Todo { id: i as u32, title: title.into(), done: done == "x" });
    saved.lines().enumerate().filter_map(todo).collect()
}
fn save(todos: &[Todo]) {
    let lines: Vec<String> = todos.iter().map(|t| format!("{}{}", if t.done { 'x' } else { '-' }, t.title)).collect();
    storage::save("todos", &lines.join("\n"))
}
fn next_id(todos: List<Todo>) -> u32 { todos.snapshot().iter().map(|t| t.id + 1).max().unwrap_or(0) }

const CROSS: &str = "M7 7 L17 17 M17 7 L7 17";
const CHECK_ALL: &str = "M1.5 12.5 L6.5 17.5 L15.5 7.5 M11.5 16.5 L12.5 17.5 L22 7.5";

oi_ui::launch!(App);

ui! {
    App(window: Window) =
        todos := load()
        effect(|| save(&todos.snapshot()))
        safe := window.insets()

        <provide {if window.dark { Palette::dark() } else { Palette::light() }}>
            <v scroll h=fill bg=background ink=on_surface pl={4.0 + safe[0]} pt={12.0 + safe[1]} pr={4.0 + safe[2]} pb={16.0 + safe[3]}>
                <v w=fill max_w=150 place=center gap=6>
                    <text role=heading style=display color=primary place=center>"todos"</>
                    <Card todos window />
                    <text style=caption color=on_surface_faint place=center>{if window.touch { "Double-tap a todo to edit it" } else { "Double-click a todo to edit it" }}</>
                </>
            </>
        </>

    Card(todos: List<Todo>, window: Window) =
        show := Show::of(&window.route)
        visible := todos.filter(|t| show.admits(t))
        left := todos.filter(|t| !t.done).len()

        <v bg=surface r=xl shadow=2 clip>
            <NewTodo todos left />
            for t in visible key t.id {
                <v h=hairline bg=edge />
                <Row t onRemove={|| todos.retain(|x| x.id != t.id)} />
            }
            if visible.is_empty() && !todos.is_empty() {
                <v h=hairline bg=edge />
                <text py=8 place=center color=on_surface_faint>{if show == Show::Active { "Nothing left to do" } else { "Nothing completed yet" }}</>
            }
            if !todos.is_empty() {
                <v h=hairline bg=edge />
                <Footer todos left show onShow={|s: Show| window.route = s.route()} />
            }
        </>

    NewTodo(todos: List<Todo>, left: usize) =
        draft := ""
        focused := true
        add := || {
            if !draft.trim().is_empty() {
                todos.push(Todo { id: next_id(todos), title: draft.trim().into(), done: false });
                draft = ""
            }
        }

        <h px=3 py=3 gap=2>
            if todos.is_empty() {
                <v w=10 />
            } else {
                <ToggleAll todos left />
            }
            <input value={draft} placeholder="What needs to be done?" style=title weight=regular w=fill h=12 py=2.5
                focus={focused} onEnter={add} />
        </>

    ToggleAll(todos: List<Todo>, left: usize) =
        pal := use_ctx(Palette)
        all_done := left == 0
        <IconBtn path={CHECK_ALL} label="Mark all as complete" ink={if all_done { pal.primary } else { pal.on_surface_faint }}
            onClick={|| { let done = !all_done; todos.each(|t| t.done = done) }} />

    Row(t: Todo, on_remove: On) =
        pal := use_ctx(Palette)
        hovered := false
        editing := false
        draft := ""
        gone := use_ease(if t.done { 1.0 } else { 0.0 }, 220)
        commit := || {
            if editing {
                editing = false;
                if draft.trim().is_empty() { on_remove() } else { t.title = draft.trim().into() }
            }
        }

        <h role=listitem px=3 py=2 gap=2 bg={if hovered { pal.surface_low } else { pal.surface }} hover={hovered}>
            <Check value={t.done} label={t.title} />
            if editing {
                <input value={draft} label="Edit todo" w=fill h=10 py=2 px=3 r=md bg=surface border=0.5 border_color=primary
                    focus={editing} onEnter={commit} onBlur={commit} onEscape={|| editing = false} />
            } else {
                <v w=fill py=2 onDoubleClick={|| { draft = t.title; editing = true }}>
                    <text strike={gone} color={pal.on_surface.mix(pal.on_surface_faint, gone)}>{t.title}</>
                </>
            }
            <v opacity={if hovered { 1.0 } else { 0.55 }}>
                <IconBtn path={CROSS} label="Delete {t.title}" onClick={on_remove} />
            </>
        </>

    Footer(todos: List<Todo>, left: usize, show: Show, on_show: On<Show>) =
        // The words depend on the room, not on the screen.
        roomy := space.w > 148
        noun := if left == 1 { "item" } else { "items" }
        any_done := left < todos.len()
        clear := || todos.retain(|t| !t.done)

        <v px=4 py=3 gap=3>
            <h justify=between gap=2>
                // Equal fills either side keep the filters in the middle.
                <text w=fill style=label weight=regular color=on_surface_dim>{if roomy { "{left} {noun} left" } else { "{left} left" }}</>
                if roomy { <Filters show onShow /> }
                <h w=fill justify=end opacity={if any_done { 1.0 } else { 0.0 }}>
                    <btn look={Look::Plain} disabled={!any_done} onClick={clear}>{if roomy { "Clear completed" } else { "Clear done" }}</>
                </>
            </>
            if !roomy { <v place=center><Filters show onShow /></> }
        </>

    Filters(show: Show, on_show: On<Show>) =
        <h gap=1>
            for s in [Show::All, Show::Active, Show::Completed] {
                <btn look={if s == show { Look::Soft } else { Look::Plain }} onClick={|| on_show(s)}>{s.name()}</>
            }
        </>
}
