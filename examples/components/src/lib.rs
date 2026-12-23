//! Every component of the kit, as it's used.
#![no_std]
extern crate alloc;
use oi_ui_kit::prelude::*;
oi_ui::launch!(App);

const PLUS: &str = "M12 5 V19 M5 12 H19";
const STAR: &str = "M12 3 L14.7 8.8 L21 9.6 L16.4 14 L17.6 20.3 L12 17.2 L6.4 20.3 L7.6 14 L3 9.6 L9.3 8.8 Z";
const PIN: &str = "M12 21 C7 15.5 5 12.5 5 9.5 A7 7 0 0 1 19 9.5 C19 12.5 17 15.5 12 21 Z M12 7 V12";
const HEART: &str = "M12 20 C4 14.5 3 11 3 8.5 A4.6 4.6 0 0 1 12 7 A4.6 4.6 0 0 1 21 8.5 C21 11 20 14.5 12 20 Z";

ui! {
    App(window: Window) =
        saved := false
        deleting := false
        brand := "Cobalt"
        dark := window.dark
        mono := false
        round := 1.0
        dense := 1.0
        colour := match &*brand { "Moss" => 0x4a7c2f, "Rust" => 0xb0522a, "Plum" => 0x8a3f8f, _ => 0x3a45ff }
        <provide
            {if dark { Palette::dark() } else { Palette::light() }.around(Color::rgb(colour))}
            {Radii::default().scaled(round)}
            {Sizes::default().scaled(dense)}
            {Type::default().font(if mono { "mono" } else { "" })}>
        <Page width=240 gap=5 title="Components">
            <text color=on_surface_dim>"Everything in oi-ui-kit, to press and drag."</>
            <layout by={masonry(80)} gap=5>
                <Theme brand dark mono round dense />
                <Buttons saved={saved} deleting={deleting} />
                <Choices />
                <Fields />
                <Showing />
                <Months />
                <Sliding />
                <Rows />
                <Liquid />
                <Masks />
                <Effects />
                <Lettering />
            </>
        </>
        <dialog open={deleting} title="Delete this trip?">
            <text color=on_surface_dim>"Its 24 photos go too. This can't be undone."</>
            <h justify=end gap=2>
                <btn look=plain onClick={|| deleting = false}>"Keep it"</>
                <btn look=danger onClick={|| deleting = false}>"Delete"</>
            </>
        </>
        <toast open={saved} text="Trip saved"><btn look=plain onClick={|| saved = false}><text color=on_inverse>"Undo"</></></>
        </>

    Group(title: Str) =
        <card gap=4><text role=heading style=title>{title}</>{children}</>

    /// Everything above comes from tokens, so this changes all of it.
    Theme(brand: Str, dark: bool, mono: bool, round: f32, dense: f32) =
        <Group title="Theme">
            <segments names={["Cobalt", "Moss", "Rust", "Plum"]} value={brand} label="Colour" />
            <h wrap gap=2><chip label="Dark" on={dark} /><chip label="Monospace" on={mono} /></>
            <v><text style=label>"Roundness"</><slider value={round} max=2 step=0.1 label="Roundness" /></>
            <v><text style=label>"Size"</><slider value={dense} min=0.8 max=1.3 step=0.05 label="Size" /></>
        </>

    Buttons(saved: bool, deleting: bool) =
        liked := false
        open := false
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
                <iconBtn path={HEART} label="Like" ink={if liked { pal.danger } else { pal.on_surface_dim }} onClick={|| liked = !liked} />
                <btn look=soft onClick={|| open = true}>
                    "More"
                    <menu open={open} label="More">
                        <menuItem>"Rename"</>
                        <menuItem>"Duplicate"</>
                        <divider />
                        <menuItem danger onClick={|| deleting = true}>"Delete"</>
                    </>
                </>
            </>
        </>

    Choices() =
        wifi := true
        quiet := false
        terms := true
        size := "Medium"
        span := "Week"
        walks := true
        food := false
        <Group title="Choices">
            <v gap=2>
                <h><text w=fill>"Wi-Fi"</><switch value={wifi} label="Wi-Fi" /></>
                <h><text w=fill>"Do not disturb"</><switch value={quiet} label="Do not disturb" /></>
            </>
            <segments names={["Day", "Week", "Month"]} value={span} label="Span" />
            <h align=start>
                <v w=fill><radios options={["Small", "Medium", "Large"]} value={size} label="Size" /></>
                <v w=fill gap=2>
                    <h gap=1><check value={terms} label="Terms" /><text>"I agree"</></>
                    <h wrap gap=2><chip label="Walks" on={walks} /><chip label="Food" on={food} /></>
                </>
            </>
        </>

    Fields() =
        name := ""
        place := "Lisbon"
        volume := 60.0
        <Group title="Fields">
            <field value={name} label="Name" placeholder="Who's going?" error={if name.len() > 12 { "That's a long one" } else { "" }} />
            <select options={["Lisbon", "Oslo", "Kyoto", "Accra"]} value={place} label="Where" />
            <v>
                <h><text w=fill style=label>"Budget"</><text style=label color=on_surface_dim>"£{volume * 10.0:.0}"</></>
                <slider value={volume} label="Budget" step=5 />
            </>
        </>

    Showing() =
        done := 0.6
        <Group title="Progress">
            <progress value={done} />
            <h gap=5>
                <dial value={done} size=14><text style=caption>"{done * 100.0:.0}%"</></>
                <spinner />
                <v w=fill />
                <btn look=soft onClick={|| done = if done > 0.95 { 0.0 } else { done + 0.2 }}>"Next"</>
            </>
            <h gap=2 wrap><badge text="New" /><badge text="3" look=filled /><badge text="Late" look=danger /><badge text="Draft" look=plain /></>
        </>

    Rows() =
        on := 0
        <card pad=2 gap=1>
            for i in 0..2 {
                <entry title={["Serra de Sintra", "Cabo da Roca"][i]} detail={["Forest, 6 km", "Cliffs, 9 km"][i]} on={on == i} onClick={|| on = i}><badge text={["Easy", "Hard"][i]} look=plain /></>
            }
        </>
        <accordion at="What to bring">
            <expand title="What to bring"><text style=label color=on_surface_dim>"Water, a hat, and shoes that don't mind mud."</></>
            <expand title="Getting there"><text style=label color=on_surface_dim>"The 434 bus, every half hour from the station."</></>
            <expand title="If it rains"><text style=label color=on_surface_dim>"Go anyway. The forest is better for it."</></>
        </>

    /// The dial Airbnb had, which PanGui copied to show itself off.
    Months() =
        months := 3.0
        <Group title="How long for?">
            <v align=center><knob value={months} label="Months" min=1 max=12 step=1 size=64>
                <v align=center><text style=display size=16 leading=16 features="tnum">"{months}"</><text style=label color=on_surface_dim>{if months == 1.0 { "month" } else { "months" }}</></>
            </></>
        </>

    /// Sheets, slides and what comes up on a right click or a long press.
    Sliding() =
        open := false
        note := "Right click or hold this"
        views := [("Sintra", 0x2b7a5a, 0xbfe3a1), ("Cabo da Roca", 0x1f5fbf, 0xffb27a), ("Arrábida", 0x0f8f9f, 0xf3e3a1), ("Óbidos", 0x8a4fbf, 0xffc0cb)]
        <Group title="Moving about">
            <carousel of=4 show=1.15 label="Places">
                for (name, a, b) in views {
                    <slide><v h=36 r=xl squircle justify=end pad=4 bg={linear(160, [Color::rgb(a), Color::rgb(b)])} ink="#ffffff"><text style=title>{name}</></></>
                }
            </>
            <context menu={<menuItem onClick={|| note = "Copied"}>"Copy"</><menuItem onClick={|| note = "Shared"}>"Share"</><divider /><menuItem danger onClick={|| note = "Gone"}>"Delete"</>}>
                <v h=16 r=lg squircle justify=center align=center bg=surface_high><text style=label color=on_surface_dim>{note}</></>
            </>
            <btn look=soft onClick={|| open = true}>"All places"</>
            <sheet open={open} title="Places nearby">
                for i in 0..30 { <entry title={["Sintra", "Cascais", "Sesimbra", "Tomar", "Évora"][i % 5]} detail="{12 + i * 7} km"><badge text="{i + 1}" look=plain /></> }
            </>
        </>

    /// Drops that part and join.
    Liquid() =
        open := false
        out := ease(open, spring(420, 0.35))
        late := ease(open, spring(620, 0.3))
        <v r=xl squircle h=44 clip bg={linear(140, ["#ff5f6d", "#ff9966", "#ffd86b"])} ink="#ffffff">
            <v h=0><v pad=6><text style=display>"Liquid"</><text style=label>"Press the plus."</></></>
            <v h=0><v w=30 h=30 r=full dx=66 dy=-8 bg="#ffffff55" /></>
            <v h=0 dy=26><grid h=12 rows=1 fuse=4>
                for (i, path, label) in [(1, HEART, "Like"), (2, STAR, "Star"), (3, PIN, "Pin")] {
                    <Drop path={path} label={label} x={6.0 + i as f32 * 17.0 * if i == 3 { late } else { out }} t={out} onClick={|| open = false} />
                }
                <Drop path={PLUS} label={if open { "Close" } else { "Do more" }} x=6 t=1 onClick={|| open = !open} />
            </></>
        </>
    Drop(path: Str, label: Str, x: f32, t: f32, on_click: On) =
        <h col=0 row=0 place=start w=12 h=12 r=full dx={x} glass=4 bg="#ffffff40" justify=center inert={t < 0.5} role=button label={label} onClick={on_click}><icon path={path} size=5 stroke=2 color={Color::rgb(0xffffff).alpha(t.clamp(0.0, 1.0))} /></>

    /// What's inside shows only where the mask is, and that can be anything: text, or a shape that moves.
    Masks() =
        turn := ease_from(0.0, 1.0, turning(8000))
        <v r=xl squircle h=44 clip bg="#0d0d14" ink="#ffffff">
            <v h=0 w=fill h=44>
                <mask><v w=fill h=44 justify=center align=center><text size=20 leading=20 weight=900 tracking={-0.6}>"through"</></></>
                <v h=0><v w=60 h=60 r=full dx={-10.0 + 60.0 * sway(turn)} dy=-8 blur=5 bg="#ff3d81" /></>
                <v h=0><v w=60 h=60 r=full dx={50.0 - 60.0 * sway(turn)} dy=-10 blur=5 bg="#3d8bff" /></>
                <v h=0><v w=40 h=40 r=full dx={20.0 + 20.0 * sway(turn + 0.25)} dy=10 blur=5 bg="#ffd23d" /></>
            </>
        </>

    /// What text can do.
    Lettering() =
        turn := ease_from(0.0, 1.0, turning(20000))
        on := false
        drawn := ease(if on { 1.0 } else { 0.0 }, 300)
        <Group title="Type">
            <text wrap=balance style=headline color={linear(100, ["#3a45ff", "#c0389e", "#ff7a3d"])}>"Headings whose lines come out much the same length"</>
            <text wrap=pretty align=stretch color=on_surface_dim>
                "Text to read has its breaks chosen "<text weight=bold color=on_surface>"over the whole para\u{ad}graph"</>", so its edge is even and its last line isn't a "
                <text slant=12>"single"</>" "<text underline color=primary>"word"</>". Long words may hy\u{ad}phen\u{ad}ate."
            </>
            <text lines=1 color=on_surface_faint>"Too long for one line, so it ends in an ellipsis rather than running off the edge"</>
            <h gap=4 align=center>
                <v w=27 h=27 align=center justify=center>
                    <v h=0 w=0 align=start><v dx={-13.5} dy={-13.5}><text path={circle(11.0, 2.5)} from={turn} weight=bold size=2.9 tracking=0.34>"ROUND AND ROUND IT GOES • "</></></>
                    <text style=headline trim stroke=0.22>"oi"</>
                </>
                <v gap=1>
                    <text features="tnum" style=title>"1,111.10"</><text features="tnum" style=title>"9,898.48"</>
                    <v onClick={|| on = !on}><text style=label strike={drawn}>"Cross this off"</></>
                </>
            </>
        </>

    /// A lens to drag about.
    Effects() =
        turn := ease_from(0.0, 1.0, turning(9000))
        x := 12.0
        y := 14.0
        from := (0.0, 0.0)
        held := false
        size := ease(if held { 1.0 } else { 0.0 }, spring(400, 0.4))
        <v r=xl squircle h=64 clip bg={linear(120, ["#1b2cff", "#0a7ce0", "#7ad7f0"])} ink="#ffffff">
            <v h=0><v w=36 h=36 r=full dx={14.0 + 16.0 * sway(turn)} dy=22 bg={radial(["#fff3d6", "#ffd08a00"])} /></>
            <v h=0><v pad=6><text style=display>"Bend me"</><text style=label>"Drag the glass. It bends what's behind it, blue more than red, as a real lens does."</></></>
            <v h=0 align=center dy=33><text size=30 leading=28 weight=800 tracking={-1.0} glass=3>"9:41"</></>
            <v h=0><v w={34.0 + size * 4.0} h={24.0 + size * 3.0} dx={x - size * 2.0} dy={y - size * 1.5} r=10 glass=6 shadow=3 role=slider label="Lens"
                onDrag={|d| {
                    if !held { from = (x, y) }
                    held = !d.done;
                    x = (from.0 + d.dx.0).clamp(-10.0, 90.0);
                    y = (from.1 + d.dy.0).clamp(-8.0, 46.0)
                }} /></>
        </>
}
/// Back and forth.
fn sway(turn: f32) -> f32 { let x = (turn % 1.0) * 2.0 - 1.0; let x = x.abs(); x * x * (3.0 - 2.0 * x) }
