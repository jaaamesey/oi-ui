//! Every component of the kit, as it's used.
#![no_std]
extern crate alloc;
use alloc::{vec, vec::Vec};
use oi_ui_kit::prelude::*;
oi_ui::launch!(App);

const PLUS: &str = "M12 5 V19 M5 12 H19";
const STAR: &str = "M12 3 L14.7 8.8 L21 9.6 L16.4 14 L17.6 20.3 L12 17.2 L6.4 20.3 L7.6 14 L3 9.6 L9.3 8.8 Z";
const PIN: &str = "M12 21 C7 15.5 5 12.5 5 9.5 A7 7 0 0 1 19 9.5 C19 12.5 17 15.5 12 21 Z M12 7 V12";
const HEART: &str = "M12 20 C4 14.5 3 11 3 8.5 A4.6 4.6 0 0 1 12 7 A4.6 4.6 0 0 1 21 8.5 C21 11 20 14.5 12 20 Z";

const CROSS: &str = "M7 7 L17 17 M17 7 L7 17";
struct Place {
    name: &'static str,
    from: u32,
    to: u32,
}
impl Place {
    fn paint(&self) -> Paint {
        linear(160, [Color::rgb(self.from), Color::rgb(self.to)])
    }
}
const VIEWS: [Place; 4] = [
    Place {
        name: "Sintra",
        from: 0x2b7a5a,
        to: 0xbfe3a1,
    },
    Place {
        name: "Cabo da Roca",
        from: 0x1f5fbf,
        to: 0xffb27a,
    },
    Place {
        name: "Arrábida",
        from: 0x0f8f9f,
        to: 0xf3e3a1,
    },
    Place {
        name: "Óbidos",
        from: 0x8a4fbf,
        to: 0xffc0cb,
    },
];

ui! {
    App(window: Window) =
        mut saved := false
        mut deleting := false
        mut brand := "Cobalt"
        mut dark := window.dark
        mut mono := false
        mut round := 1.0
        mut dense := 1.0
        colour := match &*brand {
            "Moss" => 0x4a7c2f,
            "Rust" => 0xb0522a,
            "Plum" => 0x8a3f8f,
            _ => 0x3a45ff,
        }
        <provide
            {if dark { Palette::dark() } else { Palette::light() }.around(Color::rgb(colour))}
            {Radii::default().scaled(round)}
            {Sizes::default().scaled(dense)}
            {Type::default().font(if mono { "mono" } else { "" })}
        >
            <Page width=240 gap=5 title="Components">
                <text color=on_surface_dim>"Everything in oi-ui-kit, to press and drag."</>
                <layout by={masonry(80)} gap=5>
                    <Theme mut brand mut dark mut mono mut round mut dense />
                    <Buttons saved={mut saved} deleting={mut deleting} />
                    <Choices />
                    <Fields />
                    <Showing />
                    <Months />
                    <Sliding />
                    <Zooming />
                    <Coming />
                    <Paging />
                    <Rows />
                    <Liquid />
                    <Masks />
                    <Effects />
                    <Lettering />
                    <Counting />
                    <Breaking />
                </>
            </>
            <dialog open={mut deleting} title="Delete this trip?">
                <text color=on_surface_dim>"Its 24 photos go too. This can't be undone."</>
                <h justify=end gap=2>
                    <btn look=plain onClick={|| deleting = false}>"Keep it"</>
                    <btn look=danger onClick={|| deleting = false}>"Delete"</>
                </>
            </>
            <toast open={mut saved} text="Trip saved">
                <btn look=plain onClick={|| saved = false}>
                    <text color=on_inverse>"Undo"</>
                </>
            </>
        </>

    Group(title: Str) =
        <card gap=4>
            <text role=heading style=title>{title}</>
            {children}
        </>

    /// Everything above comes from tokens, so this changes all of it.
    Theme(mut brand: Str, mut dark: bool, mut mono: bool, mut round: f32, mut dense: f32) =
        <Group title="Theme">
            <segments names={["Cobalt", "Moss", "Rust", "Plum"]} value={mut brand} label="Colour" />
            <h wrap gap=2>
                <chip label="Dark" on={mut dark} />
                <chip label="Monospace" on={mut mono} />
            </>
            <v>
                <text style=label>"Roundness"</>
                <slider value={mut round} max=2 step=0.1 label="Roundness" />
            </>
            <v>
                <text style=label>"Size"</>
                <slider value={mut dense} min=0.8 max=1.3 step=0.05 label="Size" />
            </>
        </>

    Buttons(mut saved: bool, mut deleting: bool) =
        mut liked := false
        mut open := false
        pal := ctx(Palette)
        <Group title="Buttons">
            <h wrap gap=2>
                <btn onClick={|| saved = true}>"Save"</>
                <btn look=soft>"Share"</>
                <btn look=outline>"Edit"</>
                <btn look=plain>"Skip"</>
                <btn look=danger onClick={|| deleting = true}>"Delete"</>
                <btn disabled>"Sent"</>
            </>
            <h gap=2>
                <tip text="Something new"><iconBtn path={PLUS} label="Add" /></>
                <iconBtn
                    path={HEART}
                    label="Like"
                    ink={if liked { pal.danger } else { pal.on_surface_dim }}
                    onClick={|| liked = !liked}
                />
                <btn look=soft onClick={|| open = true}>
                    "More"
                    <menu mut open label="More">
                        <menuItem>"Rename"</>
                        <menuItem>"Duplicate"</>
                        <divider />
                        <menuItem danger onClick={|| deleting = true}>"Delete"</>
                    </>
                </>
            </>
        </>

    Choices() =
        mut wifi := true
        mut quiet := false
        mut terms := true
        mut size := "Medium"
        mut span := "Week"
        mut walks := true
        mut food := false
        <Group title="Choices">
            <v gap=2>
                <h>
                    <text w=fill>"Wi-Fi"</>
                    <switch value={mut wifi} label="Wi-Fi" />
                </>
                <h>
                    <text w=fill>"Do not disturb"</>
                    <switch value={mut quiet} label="Do not disturb" />
                </>
            </>
            <segments names={["Day", "Week", "Month"]} value={mut span} label="Span" />
            <h align=start>
                <v w=fill><radios options={["Small", "Medium", "Large"]} value={mut size} label="Size" /></>
                <v w=fill gap=2>
                    <h gap=1>
                        <check value={mut terms} label="Terms" />
                        <text>"I agree"</>
                    </>
                    <h wrap gap=2>
                        <chip label="Walks" on={mut walks} />
                        <chip label="Food" on={mut food} />
                    </>
                </>
            </>
        </>

    Fields() =
        mut name := ""
        mut place := "Lisbon"
        mut volume := 60.0
        <Group title="Fields">
            <field
                value={mut name}
                label="Name"
                placeholder="Who's going?"
                error={if name.len() > 12 { "That's a long one" } else { "" }}
            />
            <select options={["Lisbon", "Oslo", "Kyoto", "Accra"]} value={mut place} label="Where" />
            <v>
                <h>
                    <text w=fill style=label>"Budget"</>
                    <text style=label color=on_surface_dim>"£{volume * 10.0:.0}"</>
                </>
                <slider value={mut volume} label="Budget" step=5 />
            </>
        </>

    Showing() =
        mut done := 0.6
        <Group title="Progress">
            <progress value={done} />
            <h gap=5>
                <dial value={done} size=14>
                    <text style=caption>"{done * 100.0:.0}%"</>
                </>
                <spinner />
                <v w=fill />
                <btn look=soft onClick={|| done = if done > 0.95 { 0.0 } else { done + 0.2 }}>"Next"</>
            </>
            <h gap=2 wrap>
                <badge text="New" />
                <badge text="3" look=filled />
                <badge text="Late" look=danger />
                <badge text="Draft" look=plain />
            </>
        </>

    /// The more there are to go through, the longer it takes. Everything else goes on meanwhile.
    Counting() =
        mut zeros := 3
        <Group title="Counting">
            <v failed={|why, _| <text color=danger>"{why}"</>} fallback={<text>"Counting"</>}>
                <Primes below={10u32.pow(zeros)} />
            </>
            <v keepOld><Zeros many={zeros} /></>
            <h gap=2>
                <btn look=soft onClick={|| zeros += 1}>"Ten times as many"</>
                <btn look=soft onClick={|| zeros = 3}>"Only a few"</>
            </>
        </>
    /// It doesn't wait for the other, even if there's only one core.
    Zeros(many: u32) =
        text := await background(|| "0".repeat(many as usize)).alone()
        <text color=on_surface_dim>"1{text}"</>
    Primes(below: u32) =
        many := await background(|| {
            assert!(below <= 10_000_000, "That's too many to count");
            (2..below)
                .filter(|n| (2..).take_while(|d| d * d <= *n).all(|d| n % d != 0))
                .count()
        })
        <text>"{many} primes below {below}"</>

    /// Someone forgot where the list ends. That only takes what's inside, and the rest of the page goes on.
    Breaking() =
        <Group title="Breaking">
            <v failed={|why, retry| <Broken why retry />}><Stops /></>
            <v failed={|why, retry| <Broken why retry />}><Destination /></>
        </>
    Broken(why: Str, retry: On) =
        <v gap=2 align=start>
            <text color=danger>"{why}"</>
            <btn look=soft onClick={retry}>"Start over"</>
        </>
    Stops() =
        mut at := 0
        <h gap=2>
            <text>"Stop {at + 1}: {VIEWS[at].name}"</>
            <v w=fill />
            <btn look=soft onClick={|| at += 1}>"Next stop"</>
        </>
    Destination() =
        mut asked := false
        if asked {
            <Last />
        } else {
            <btn look=soft onClick={|| asked = true}>"Where does it end?"</>
        }
    Last() =
        name := await last_stop()
        <text>"At {name}"</>

    Rows() =
        mut on := 0
        <card pad=2 gap=1>
            for i in 0..2 {
                <entry
                    title={["Serra de Sintra", "Cabo da Roca"][i]}
                    detail={["Forest, 6 km", "Cliffs, 9 km"][i]}
                    on={on == i}
                    onClick={|| on = i}
                >
                    <badge text={["Easy", "Hard"][i]} look=plain />
                </>
            }
        </>
        <accordion at="What to bring">
            <expand title="What to bring">
                <text style=label color=on_surface_dim>"Water, a hat, and shoes that don't mind mud."</>
            </>
            <expand title="Getting there">
                <text style=label color=on_surface_dim>"The 434 bus, every half hour from the station."</>
            </>
            <expand title="If it rains">
                <text style=label color=on_surface_dim>"Go anyway. The forest is better for it."</>
            </>
        </>

    /// The dial Airbnb had, which PanGui copied to show itself off.
    Months() =
        mut months := 3.0
        <Group title="How long for?">
            <v align=center>
                <knob value={mut months} label="Months" min=1 max=12 step=1 size=64>
                    <v align=center>
                        <text style=display size=16 leading=16 features="tnum">"{months}"</>
                        <text style=label color=on_surface_dim>{if months == 1.0 { "month" } else { "months" }}</>
                    </>
                </>
            </>
        </>

    /// Sheets, slides and what comes up on a right click or a long press.
    Sliding() =
        mut open := false
        mut note := "Right click or hold this"
        <Group title="Moving about">
            <carousel of=4 show=1.15 label="Places">
                for i in 0..4 {
                    <slide>
                        <v h=36 r=xl squircle justify=end pad=4 bg={VIEWS[i].paint()} ink="#ffffff">
                            <text style=title>{VIEWS[i].name}</>
                        </>
                    </>
                }
            </>
            <context
                menu={
                    <menuItem onClick={|| note = "Copied"}>"Copy"</>
                    <menuItem onClick={|| note = "Shared"}>"Share"</>
                    <divider />
                    <menuItem danger onClick={|| note = "Gone"}>"Delete"</>
                }
            >
                <v h=16 r=lg squircle justify=center align=center bg=surface_high>
                    <text style=label color=on_surface_dim>{note}</>
                </>
            </>
            <btn look=soft onClick={|| open = true}>"All places"</>
            <sheet mut open title="Places nearby">
                for i in 0..30 {
                    <entry title={["Sintra", "Cascais", "Sesimbra", "Tomar", "Évora"][i % 5]} detail="{12 + i * 7} km">
                        <badge text="{i + 1}" look=plain />
                    </>
                }
            </>
        </>

    /// One thing turns into another that has its name, and can be thrown back where it came from.
    Zooming() =
        mut picked: Option<usize> := None
        // While it's dragged, and once it's let go: how far it has shrunk, and where the finger has it.
        mut to := (1.0, 0.0, 0.0)
        mut held := false
        go := if held { at_once() } else { spring(380, 0.1) }
        t: f32 := ease(to.0, go)
        x: f32 := ease(to.1, go)
        y: f32 := ease(to.2, go)
        untracked mut was: Option<usize> := None
        effect(|| {
            if !held && to.0 == 0.0 && t <= 0.001 {
                picked = was;
                to = (1.0, 0.0, 0.0)
            }
        })
        <Group title="Up close">
            <v
                h=68
                on={picked}
                t={t}
                keep
                motion={spring(420, 0.15)}
                flight={|a, b, t| a.to(b, t).shift(x, y)}
                onDrag={|d| {
                    if !held && d.moved && !d.done && picked.is_some() {
                        was = picked;
                        held = true;
                        picked = None
                    }
                    if held {
                        let far = (d.dx.0 * d.dx.0 + d.dy.0 * d.dy.0) / (d.h.0 * d.h.0);
                        let away = d.done && (far > 0.1 || d.vy.0.abs() + d.vx.0.abs() > 120.0);
                        to = if !d.done {
                            ((far * 1.5).min(0.7), d.dx.0, d.dy.0)
                        } else {
                            (if away { 1.0 } else { 0.0 }, 0.0, 0.0)
                        };
                        held = !d.done
                    }
                }}
            >
                match picked {
                    None => <grid h=fill cols=2 rows=1 gap=2>
                        for i in 0..4 { <View i={i} onClick={|| picked = Some(i)} /> }
                    </>,
                    Some(i) => <v
                        h=fill
                        shared="view{i}"
                        r=lg
                        squircle
                        clip
                        bg=surface_high
                        onClick={|| picked = None}
                        role=button
                        label="Back"
                    >
                        <v h=fill justify=end pad=5 bg={VIEWS[i].paint()} ink="#ffffff">
                            <text shared="name{i}" style=display>{VIEWS[i].name}</>
                        </>
                        <v pad=5>
                            <text color=on_surface_dim>
                                "Press it to go back, or drag it away. Whatever has the same name in both places moves from the one to the other."
                            </>
                        </>
                    </>,
                }
            </>
        </>
    View(i: usize, on_click: On) =
        <v
            h=fill
            shared="view{i}"
            r=lg
            squircle
            clip
            justify=end
            pad=4
            bg={VIEWS[i].paint()}
            ink="#ffffff"
            role=button
            label={VIEWS[i].name}
            onClick={on_click}
        >
            <text shared="name{i}" style=title>{VIEWS[i].name}</>
        </>

    /// Rows that move out of the way, and ones that fade although they're gone.
    Coming() =
        mut rows: Vec<usize> := vec![0, 1, 2, 3]
        mut next := 4
        <Group title="Coming and going">
            <v h=52 clip gap=2 on={rows} motion={spring(380, 0.2)}>
                for i in rows key=i {
                    <h
                        shared="row{i}"
                        h=11
                        gap=3
                        px=4
                        r=md
                        squircle
                        bg=surface_high
                        enter={|t| Pose::new().fade(t).scale(t.between(0.8, 1))}
                        leave={|t| Pose::new().fade(t).slide(t - 1, 0).blur(t.between(2, 0))}
                    >
                        <v w=3 h=3 r=full bg={VIEWS[i % 4].paint()} />
                        <text w=fill>"Number {i + 1}"</>
                        <iconBtn
                            path={CROSS}
                            size=8
                            label="Remove {i + 1}"
                            onClick={|| rows = rows.iter().copied().filter(|r| *r != i).collect()}
                        />
                    </>
                }
            </>
            <h gap=2>
                <btn
                    look=soft
                    onClick={|| {
                        rows = [&[next][..], &rows[..]].concat().into_iter().take(4).collect();
                        next = next + 1
                    }}
                >
                    "Add"
                </>
                <btn look=soft onClick={|| rows = rows.iter().rev().copied().collect()}>"Turn round"</>
            </>
        </>

    /// Pages that a finger pulls back from the left edge.
    Paging() =
        mut deep := 0
        mut picked := 0
        <card pad=0>
            <v h=64 r=xl squircle clip>
                <pages at={mut deep}>
                    match deep {
                        0 => <v h=fill bg=surface pt=4 gap=1>
                            <text px=4 role=heading style=title>"Places"</>
                            <v scroll h=fill px=4 pb=4 gap=1>
                                for i in 0..4 {
                                    <entry
                                        title={VIEWS[i].name}
                                        onClick={|| {
                                            picked = i;
                                            deep = 1
                                        }}
                                    />
                                }
                            </>
                        </>,
                        _ => <v h=fill pad=5 justify=end bg={VIEWS[picked].paint()} ink="#ffffff">
                            <text style=display w=fill>{VIEWS[picked].name}</>
                            <text style=label>"Drag from the left edge to go back."</>
                            <btn look=soft onClick={|| deep = 0}>"Back"</>
                        </>,
                    }
                </>
            </>
        </>

    /// Drops that part and join.
    Liquid() =
        mut open := false
        out := ease(open, spring(420, 0.35))
        late := ease(open, spring(620, 0.3))
        <v r=xl squircle h=44 clip bg={linear(140, ["#ff5f6d", "#ff9966", "#ffd86b"])} ink="#ffffff">
            <v pad=6>
                <text style=display>"Liquid"</>
                <text style=label>"Press the plus."</>
            </>
            <v pin=start w=30 h=30 r=full dx=66 dy=-8 bg="#ffffff55" />
            <v pin={(stretch, start)} h=12 dy=26 fuse=4>
                for (i, path, label) in [(1, HEART, "Like"), (2, STAR, "Star"), (3, PIN, "Pin")] {
                    <Drop
                        path={path}
                        label={label}
                        x={6.0 + i as f32 * 17.0 * if i == 3 { late } else { out }}
                        t={out}
                        onClick={|| open = false}
                    />
                }
                <Drop path={PLUS} label={if open { "Close" } else { "Do more" }} x=6 t=1 onClick={|| open = !open} />
            </>
        </>
    Drop(path: Str, label: Str, x: f32, t: f32, on_click: On) =
        <h
            pin=start
            w=12
            h=12
            r=full
            dx={x}
            glass=4
            bg="#ffffff40"
            justify=center
            inert={t < 0.5}
            role=button
            label={label}
            onClick={on_click}
        >
            <icon path={path} size=5 stroke=2 color={Color::rgb(0xffffff).alpha(t.clamp(0.0, 1.0))} />
        </>

    /// What's inside shows only where the mask is, and that can be anything: text, or a shape that moves.
    Masks() =
        turn := ease_from(0.0, 1.0, turning(8000))
        <v r=xl squircle h=44 clip bg="#0d0d14" ink="#ffffff">
            <v h=fill>
                <mask>
                    <v w=fill h=fill justify=center align=center>
                        <text size=20 leading=20 weight=900 tracking={-0.6}>"through"</>
                    </>
                </>
                <v pin=start w=60 h=60 r=full dx={60.0 * sway(turn) - 10.0} dy=-8 blur=5 bg="#ff3d81" />
                <v pin=start w=60 h=60 r=full dx={50.0 - 60.0 * sway(turn)} dy=-10 blur=5 bg="#3d8bff" />
                <v pin=start w=40 h=40 r=full dx={20.0 + 20.0 * sway(turn + 0.25)} dy=10 blur=5 bg="#ffd23d" />
            </>
        </>

    /// What text can do.
    Lettering() =
        turn := ease_from(0.0, 1.0, turning(20000))
        mut on := false
        mut read := false
        drawn := ease(on, 300)
        <Group title="Type">
            <text wrap=balance style=headline color={linear(100, ["#3a45ff", "#c0389e", "#ff7a3d"])}>
                "Headings whose lines come out much the same length"
            </>
            <text wrap=pretty align=stretch color=on_surface_dim>
                "Text to read has its breaks chosen "
                <text weight=bold color=on_surface>"over the whole para\u{ad}graph"</>
                ", so its edge is even and its last line isn't a " <text slant=12>"single"</> " "
                <text underline color=primary>"word"</> ". Long words may hy\u{ad}phen\u{ad}ate. "
                <text underline color=primary onClick={|| read = !read}>
                    {if read {
                        "Links are part of it, and this one was pressed"
                    } else {
                        "Links are part of it, wherever their lines break"
                    }}
                </>
                "."
            </>
            <text lines=1 color=on_surface_faint>
                "Too long for one line, so it ends in an ellipsis rather than running off the edge"
            </>
            <h gap=4 align=center>
                <v w=27 h=27 align=center justify=center>
                    <text pin=start path={circle(11.0, 2.5)} from={turn} weight=bold size=2.9 tracking=0.34>
                        "ROUND AND ROUND IT GOES • "
                    </>
                    <text style=headline trim stroke=0.22>"oi"</>
                </>
                <v gap=1>
                    <text features="tnum" style=title>"1,111.10"</>
                    <text features="tnum" style=title>"9,898.48"</>
                    <v onClick={|| on = !on}><text style=label strike={drawn}>"Cross this off"</></>
                </>
            </>
        </>

    /// A lens to drag about.
    Effects() =
        turn := ease_from(0.0, 1.0, turning(9000))
        mut x := 12.0
        mut y := 14.0
        untracked mut from := (0.0, 0.0)
        mut held := false
        t := ease(held, spring(400, 0.4))
        <v r=xl squircle h=64 clip bg={linear(120, ["#1b2cff", "#0a7ce0", "#7ad7f0"])} ink="#ffffff">
            <v pin=start w=36 h=36 r=full dx={14.0 + 16.0 * sway(turn)} dy=22 bg={radial(["#fff3d6", "#ffd08a00"])} />
            <v pad=6>
                <text style=display>"Bend me"</>
                <text style=label>
                    "Drag the glass. It bends what's behind it, blue more than red, as a real lens does."
                </>
            </>
            <text pin={(center, start)} dy=33 size=30 leading=28 weight=800 tracking={-1.0} glass=3>"9:41"</>
            <v
                pin=start
                w={t.between(34, 38)}
                h={t.between(24, 27)}
                dx={x - t * 2.0}
                dy={y - t * 1.5}
                r=10
                glass=6
                shadow=3
                role=slider
                label="Lens"
                onDrag={|d| {
                    if !held {
                        from = (x, y)
                    }
                    held = !d.done;
                    x = (from.0 + d.dx.0).clamp(-10.0, 90.0);
                    y = (from.1 + d.dy.0).clamp(-8.0, 46.0)
                }}
            />
        </>
}
/// The same mistake, once something has loaded.
async fn last_stop() -> &'static str {
    let names: Vec<_> = VIEWS.iter().map(|v| Str::from(v.name)).collect();
    fetch_text("index.html").await;
    let many = names.into_iter().filter(|n| !n.is_empty()).count();
    VIEWS[many].name
}
/// Back and forth.
fn sway(turn: f32) -> f32 {
    let x = (turn % 1.0) * 2.0 - 1.0;
    let x = x.abs();
    x * x * (3.0 - 2.0 * x)
}
