//! Write oi-ui in the browser: an editor, a compiler, and what you made next to it.
#![no_std]
extern crate alloc;
use alloc::{format, vec::Vec};
use oi_ui_kit::prelude::*;

mod compiler;
mod rust;
pub mod share;
pub mod tidy;
use compiler::{Found, Offered, Problem, Status, build, check, complete, show_changes};

/// Each is a program of its own, ready to run.
pub const EXAMPLES: [(&str, &str); 8] = [
    ("Counter", include_str!("examples/counter.rs")),
    ("Todos", include_str!("examples/todos.rs")),
    ("Functions", include_str!("examples/functions.rs")),
    ("Orders", include_str!("examples/orders.rs")),
    ("Layout", include_str!("examples/layout.rs")),
    ("Motion", include_str!("examples/motion.rs")),
    ("Words", include_str!("examples/words.rs")),
    ("Deferred", include_str!("examples/deferred.rs")),
];
/// Where code from a link goes.
const SHARED: &str = "Shared";
/// Where the REPL is, for links made in a window.
const HOME: &str = "https://jaaamesey.github.io/oi-ui/repl/";
/// Only the web has a compiler and a preview.
const WEB: bool = cfg!(target_family = "wasm");
/// What a phone's keyboard hides away.
const KEYS: [&str; 13] = ["{", "}", "(", ")", "<", ">", "/", "=", ":", "\"", "|", "&", "_"];

const PLAY: &str = "M7 4.5 L19 12 L7 19.5 Z";
const LINK: &str = "M10 14 a4 4 0 0 0 6 0.4 l3 -3 a4 4 0 0 0 -5.6 -5.6 l-1.5 1.5 M14 10 a4 4 0 0 0 -6 -0.4 l-3 3 a4 4 0 0 0 5.6 5.6 l1.5 -1.5";
/// Two frames that overlap.
const REDRAWN: &str = "M4 4 H15 V13 H4 Z M9 13 V20 H20 V9 H15";
const TICK: &str = "M5 12.5 L10 17.5 L19 7.5";
const BACK: &str = "M4 9 H14 a5.5 5.5 0 0 1 0 11 H8 M8 5 L4 9 L8 13";
const INDENT: &str = "M4 5 V19 M8 12 H20 M15 7 L20 12 L15 17";

fn example(tab: Str) -> &'static str {
    EXAMPLES.iter().find(|e| tab == e.0).map_or("", |e| e.1)
}
fn tabs(shared: bool) -> Vec<Str> {
    EXAMPLES
        .iter()
        .map(|e| e.0)
        .chain(shared.then_some(SHARED))
        .map(Str::from)
        .collect()
}

/// Components were in `oi_ui` itself once. Code from then goes on working.
pub fn updated(code: Str) -> Str {
    if code.contains("oi_ui_kit") {
        code
    } else {
        code.replace("use oi_ui::prelude::*;", "use oi_ui_kit::prelude::*;")
            .into()
    }
}
fn update_saved() {
    for tab in tabs(true) {
        let key = format!("code/{tab}");
        if let Some(old) = storage::load(&key) {
            let new = updated(old.clone());
            if new != old {
                storage::save(&key, &new)
            }
        }
    }
}

oi_ui::launch!(App);

ui! {
    App(mut window: Window) =
        effect(|| update_saved())
        mut tab := storage("tab", "Counter")
        mut source := storage("code/{tab}", example(tab))
        mut followed := storage("link", "")
        mut built := ""
        mut status := Status::Idle
        mut found := Found::default()
        mut changes := false
        effect(|| show_changes(changes))
        mut view := "Code"
        mut selection := (0, 0)
        mut typing := false
        mut asked: Option<Asked> := None
        mut offered := Offered::default()
        effect(|| {
            if let Some(a) = asked {
                complete(a, |o| offered = o)
            }
        })
        suggestions := if asked.is_some_and(|a| a.of == offered.of && a.at == offered.at) {
            offered.all
        } else {
            Vec::new()
        }
        wide := space.w > 200
        // How much of the width the code gets.
        mut part: f32 := storage::load("part").and_then(|p| p.parse().ok()).unwrap_or(0.5)
        effect(|| storage::save("part", "{part}"))

        // Once built, goes to where there's something to see, if someone asked for it.
        start := |asked: bool| {
            status = Status::Building("Compiling".into(), 0.0);
            build(built, |now| {
                if asked && status.is_building() && !now.is_building() {
                    view = if matches!(now, Status::Failed(_)) { "Code" } else { "Preview" }
                }
                status = now
            })
        }
        run := || {
            built = source;
            start(true)
        }
        // Lays the code out and runs it, but stays with it.
        save := || {
            built = source;
            if let Some((tidied, caret)) = tidy::tidy(&source, selection.1) {
                built = tidied;
                if typing { rewrite(built, caret) } else { source = built }
            }
            start(false)
        }
        mut copied := ""
        share := || {
            window.route = share::write(source);
            followed = window.route;
            copy("{window.address.or(HOME)}#{window.route}");
            copied = source
        }
        // A link opens in a tab of its own, once. After that, what was changed since is what counts.
        effect(|| {
            if window.route != followed {
                followed = window.route;
                if let Some(code) = share::read(window.route).map(updated) {
                    storage::save("code/{SHARED}", &code);
                    tab = SHARED;
                    source = code;
                    run()
                }
            }
        })
        // Once nobody has typed for a moment. The examples come checked.
        effect(|| {
            if found.of != source {
                after(if source == example(tab) { 1 } else { 400 }, || {
                    check(source, |f| found = f)
                })
            }
        })
        // Nothing that was found out about what was there before.
        problems := if found.of == source {
            found.problems
        } else if source == built {
            status.problems()
        } else {
            Vec::new()
        }
        about := |at: usize| if found.of == source { found.about(at) } else { None }

        // The examples come ready built, so they can start by themselves.
        effect(|| {
            if source == example(tab) {
                built = source;
                start(false)
            }
        })

        <v h=fill bg=background ink=on_surface pt={window.safe[1]} pb={window.safe[3]} onSave={save}>
            <Bar
                mut tab
                mut source
                mut view
                wide
                shared={copied == source && !source.is_empty()}
                onShare={share}
                doing={status.doing()}
                fresh={source == built}
                onRun={run}
                mut changes
            />
            <v h=fill px=2 pb=2>
                if wide {
                    <split at={mut part} label="Resize the code" aside={<Preview status />}>
                        <Code
                            window
                            mut source
                            mut selection
                            mut typing
                            problems={problems}
                            about={about}
                            suggestions={suggestions}
                            mut asked
                            onRun={run}
                        />
                    </>
                } else if view == "Code" {
                    <Code
                        window
                        mut source
                        mut selection
                        mut typing
                        problems={problems}
                        about={about}
                        suggestions={suggestions}
                        mut asked
                        onRun={run}
                    />
                } else {
                    <Preview status />
                }
            </>
        </>

    Bar(
        mut tab: Str,
        mut source: Str,
        mut view: Str,
        wide: bool,
        shared: bool,
        on_share: On,
        doing: Str,
        fresh: bool,
        on_run: On,
        mut changes: bool,
    ) =
        edited := tab != SHARED && source != example(tab)
        pal := ctx(Palette)

        <h px=3 py=2 gap=2 wrap>
            if wide { <text style=title color=primary role=heading>"oi"</> }
            <Tabs names={tabs(tab == SHARED || storage::load("code/{SHARED}").is_some())} value={mut tab} />
            if edited { <IconBtn path={BACK} label="Reset {tab}" size=8 onClick={|| source = example(tab)} /> }
            <h w=fill min_w={if wide { 0 } else { 75 }} justify=end gap=2>
                if !wide {
                    <v w=42><segments names={["Code", "Preview"]} value={mut view} label="Show" /></>
                    <v w=fill />
                }
                // A phone has room for one of them: whichever is for what it shows.
                if wide || view == "Code" {
                    <IconBtn
                        path={if shared { TICK } else { LINK }}
                        label={if shared { "Link copied" } else { "Copy link" }}
                        size=8
                        onClick={on_share}
                    />
                }
                if wide || view == "Preview" {
                    <IconBtn
                        path={REDRAWN}
                        label={if changes { "Hide what's redrawn" } else { "Show what's redrawn" }}
                        ink={if changes { pal.primary } else { pal.on_surface_dim }}
                        size=8
                        onClick={|| changes = !changes}
                    />
                }
                <btn look={if fresh { soft } else { filled }} disabled={!doing.is_empty()} onClick={on_run}>
                    <icon path={PLAY} size=4 stroke=2 />
                    {if doing.is_empty() { "Run" } else { doing }}
                </>
            </>
        </>

    Code(
        window: Window,
        mut source: Str,
        mut selection: (usize, usize),
        mut typing: bool,
        problems: Vec<Problem>,
        about: Fn(usize) -> Option<About>,
        suggestions: Vec<Suggestion>,
        mut asked: Option<Asked>,
        on_run: On,
    ) =
        pal := ctx(Palette)

        <v w=fill h=fill r=lg clip bg=surface border=hairline border_color=edge>
            <CodeEditor
                value={mut source}
                selection={mut selection}
                focused={mut typing}
                label="Code editor"
                onEnter={on_run}
                inks={rust::colours(source, window.dark)}
                marks={underline(problems, pal.danger, pal.on_surface_dim)}
                about={about}
                suggestions={suggestions}
                mut asked
            />
            if !problems.is_empty() {
                <v
                    scroll
                    max_h=40
                    bg={if problems.iter().any(|p| p.error) {
                        pal.danger_soft
                    } else {
                        pal.surface_high
                    }}
                >
                    for p in problems {
                        <Issue
                            p
                            onClick={|| {
                                selection = (p.at.start, p.at.start);
                                typing = true
                            }}
                        />
                    }
                </>
            }
            if window.touch && typing { <Keys /> }
        </>

    Issue(p: Problem, on_click: On) =
        <h px=3 py=2 gap=3 align=start role=button label="Line {p.line}: {p.message}" onClick={on_click}>
            <text style=caption color={if p.error { danger } else { on_surface_dim }}>{p.line}</>
            <text style=label w=fill>{p.message}</>
        </>

    /// Types what a phone's keyboard hides away.
    Keys() =
        <h bg=surface_high>
            <Key onClick={|| insert("    ")}><icon path={INDENT} size=4 stroke=2 /></>
            for k in KEYS { <Key onClick={|| insert(k)}><text>{k}</></> }
        </>
    Key(on_click: On) =
        <v w=fill h=9 justify=center align=center style=code focusable=false onClick={on_click}>{children}</>

    Preview(status: Status) =
        <v w=fill h=fill r=lg clip bg=surface border=hairline border_color=edge>
            match status {
                Status::Idle => <Note>"Press Run to see the preview."</>,
                Status::Building(stage, done) => <Note>
                    {stage}
                    <v w=40 h=1 r=full bg=surface_high clip>
                        <v w={done * 40.0} h=1 bg=primary />
                    </>
                </>,
                Status::Starting | Status::Running => <v h=fill foreign="preview">
                    if !WEB { <Note>"The preview only works on the web."</> }
                </>,
                Status::Failed(_) => <Note>"Compile error"</>,
                Status::Stopped(why) => <Note><text color=danger>{why}</></>,
            }
        </>
    Note() = <v h=fill pad=6 gap=3 align=center justify=center ink=on_surface_dim>{children}</>
}

fn underline(problems: Vec<Problem>, error: Color, warning: Color) -> Marks {
    let color = |p: &Problem| if p.error { error } else { warning };
    problems.into_iter().map(|p| (p.at.clone(), color(&p))).collect()
}
