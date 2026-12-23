//! Every component of the kit, as it's used.
#![no_std]
extern crate alloc;
use oi_ui_kit::prelude::*;
oi_ui::launch!(App);

const PLUS: &str = "M12 5 V19 M5 12 H19";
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
        <Page width=240 gap=5>
            <v pb=3>
                <text role=heading style=display>"Components"</>
                <text color=on_surface_dim>"Everything in oi-ui-kit, to press and drag."</>
            </>
            <layout by={masonry(80)} gap=5>
                <Theme brand dark mono round dense />
                <Buttons saved={saved} deleting={deleting} />
                <Choices />
                <Fields />
                <Showing />
                <Rows />
                <Effects />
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
            <expand title="What to bring"><text style=label color=on_surface_dim>"Water, a hat, and shoes that don't mind mud."</></>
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
            <v h=0><v w=36 h=36 r=full dx={14.0 + 16.0 * sway(turn)} dy=10 bg={radial(["#fff3d6", "#ffd08a00"])} /></>
            <v h=0><v pad=6><text style=display>"Bend me"</><text style=label>"Drag the glass. It bends what's behind it, blue more than red, as a real lens does."</></></>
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
