//! Write oi-ui in the browser: an editor, a compiler, and what you made next to it.
#![no_std]
extern crate alloc;
use alloc::vec::Vec;
use oi_ui::prelude::*;

mod compiler;
mod rust;
pub mod share;
use compiler::{Problem, Status, build};

/// Each is a program of its own, ready to run.
pub const EXAMPLES: [(&str, &str); 5] = [
    ("Counter", include_str!("examples/counter.rs")),
    ("Todos", include_str!("examples/todos.rs")),
    ("Layout", include_str!("examples/layout.rs")),
    ("Motion", include_str!("examples/motion.rs")),
    ("Words", include_str!("examples/words.rs")),
];
/// Where code from a link goes.
const SHARED: &str = "Shared";
/// Where the REPL is, for links made in a window.
const HOME: &str = "https://jaaamesey.github.io/oi-ui/repl/";
/// What a phone's keyboard hides away.
const KEYS: [&str; 13] = ["{", "}", "(", ")", "<", ">", "/", "=", ":", "\"", "|", "&", "_"];

const PLAY: &str = "M7 4.5 L19 12 L7 19.5 Z";
const LINK: &str = "M10 14 a4 4 0 0 0 6 0.4 l3 -3 a4 4 0 0 0 -5.6 -5.6 l-1.5 1.5 M14 10 a4 4 0 0 0 -6 -0.4 l-3 3 a4 4 0 0 0 5.6 5.6 l1.5 -1.5";
const TICK: &str = "M5 12.5 L10 17.5 L19 7.5";
const BACK: &str = "M4 9 H14 a5.5 5.5 0 0 1 0 11 H8 M8 5 L4 9 L8 13";
const INDENT: &str = "M4 5 V19 M8 12 H20 M15 7 L20 12 L15 17";

fn example(tab: Str) -> &'static str { EXAMPLES.iter().find(|e| tab == e.0).map_or("", |e| e.1) }
fn tabs(open: Str) -> Vec<Str> {
    let shared = open == SHARED || storage::load("code/Shared").is_some();
    EXAMPLES.iter().map(|e| e.0).chain(shared.then_some(SHARED)).map(Str::from).collect()
}

oi_ui::launch!(App);

ui! {
    App(window: Window) =
        tab := use_storage("tab", "Counter")
        source := use_storage("code/{tab}", example(tab))
        followed := use_storage("link", "")
        built := ""
        status := Status::Idle
        view := "Code"
        wide := space.w > 200

        // Goes to the preview when there's something to see, if someone asked for it.
        start := |asked: bool| {
            built = source;
            build(source, |now| {
                if asked && !matches!(now, Status::Building(..)) { view = if matches!(now, Status::Failed(_)) { "Code" } else { "Preview" } }
                status = now
            })
        }
        run := || start(true)
        copied := ""
        share := || {
            window.route = share::write(source);
            followed = window.route;
            copy("{if window.address.is_empty() { HOME.into() } else { window.address }}#{window.route}");
            copied = source
        }
        // A link opens in a tab of its own, once. After that, what was changed since is what counts.
        effect(|| if window.route != followed {
            followed = window.route;
            if let Some(code) = share::read(window.route) { storage::save("code/{SHARED}", &code); tab = SHARED; source = code; run() }
        })
        // The examples come ready built, so they can start by themselves.
        effect(|| if source == example(tab) { start(false) })

        <v h=fill bg=background ink=on_surface pt={window.insets()[1]} pb={window.insets()[3]}>
            <Bar tab source view wide shared={copied == source && !source.is_empty()} onShare={share} doing={status.doing()} fresh={source == built} onRun={run} />
            <h h=fill align=stretch gap=2 px=2 pb=2>
                if wide || view == "Code" { <Code window source problems={status.problems()} fresh={source == built} onRun={run} /> }
                if wide || view == "Preview" { <Preview status /> }
            </>
        </>

    Bar(tab: Str, source: Str, view: Str, wide: bool, shared: bool, on_share: On, doing: Str, fresh: bool, on_run: On) =
        edited := tab != SHARED && source != example(tab)

        <h px=3 py=2 gap=2 wrap>
            if wide { <text style=title color=primary role=heading>"oi"</> }
            <Tabs names={tabs(tab)} value={tab} />
            if edited { <IconBtn path={BACK} label="Undo all changes to {tab}" size=8 onClick={|| source = example(tab).into()} /> }
            <h w=fill justify=end gap=2>
                if !wide { <Tabs names={["Code", "Preview"]} value={view} /> <v w=fill /> }
                <IconBtn path={if shared { TICK } else { LINK }} label={if shared { "Link copied" } else { "Copy a link to this" }} size=8 onClick={on_share} />
                <btn look={if fresh { Look::Soft } else { Look::Filled }} disabled={!doing.is_empty()} onClick={on_run}><icon path={PLAY} size=4 stroke=2 />{if doing.is_empty() { "Run" } else { doing }}</>
            </>
        </>

    Code(window: Window, source: Str, problems: Vec<Problem>, fresh: bool, on_run: On) =
        pal := use_ctx(Palette)
        selection := (0, 0)
        typing := false

        <v w=fill r=lg clip bg=surface border=hairline border_color=edge>
            <CodeEditor value={source} selection={selection} focused={typing} label="Your code" onEnter={on_run}
                inks={rust::colours(source, window.dark)} marks={if fresh { underline(problems, pal.danger) } else { Marks::default() }} />
            if !problems.is_empty() {
                <v scroll max_h=40 bg=danger_soft>
                    for p in problems { <Issue p onClick={|| { selection = (p.at.start, p.at.start); typing = true }} /> }
                </>
            }
            if window.touch && typing { <Keys /> }
        </>

    Issue(p: Problem, on_click: On) =
        <h px=3 py=2 gap=3 align=start role=button label="Line {p.line}: {p.message}" onClick={on_click}>
            <text style=caption color=danger>{p.line}</>
            <text style=label w=fill>{p.message}</>
        </>

    /// Types what a phone's keyboard hides away.
    Keys() =
        <h bg=surface_high>
            <Key onClick={|| insert("    ")}><icon path={INDENT} size=4 stroke=2 /></>
            for k in KEYS { <Key onClick={|| insert(k)}><text>{k}</></> }
        </>
    Key(on_click: On) = <v w=fill h=9 justify=center align=center style=code focusable=false onClick={on_click}>{children}</>

    Preview(status: Status) =
        <v w=fill r=lg clip bg=surface border=hairline border_color=edge>
            match status {
                Status::Idle => <Note>"Press Run to see it here."</>,
                Status::Building(stage, done) => <Note>
                    {stage}
                    <v w=40 h=1 r=full bg=surface_high clip><v w={done * 40.0} h=1 bg=primary /></>
                </>,
                Status::Starting | Status::Running => <v h=fill foreign="preview"><Note>"It runs here, in a browser."</></>,
                Status::Failed(_) => <Note>"It didn't compile."</>,
                Status::Stopped(why) => <Note><text color=danger>{why}</></>,
            }
        </>
    Note() = <v h=fill pad=6 gap=3 align=center justify=center ink=on_surface_dim>{children}</>
}

fn underline(problems: Vec<Problem>, color: Color) -> Marks { problems.into_iter().map(|p| (p.at, color)).collect() }
