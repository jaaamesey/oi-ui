//! JPEG, PNG and SVG in every shape of box.
#![no_std]
extern crate alloc;
use oi_ui_kit::prelude::*;

const PHOTOS: [(&str, &str); 3] = [
    ("Dawn", "pictures/dawn.jpg"),
    ("Noon", "pictures/noon.jpg"),
    ("Dusk", "pictures/dusk.jpg"),
];

oi_ui::launch!(App);

ui! {
    App(window: Window) =
        mut open := 0
        <page width=180 gap=4>
            <h gap=3>
                <img src="pictures/compass.svg" w=12 h=12 />
                <text role=heading style=title>"Pictures"</>
            </>
            <v gap=3 fallback={<Dots />}>
                <Photo name={PHOTOS[open].0} src={PHOTOS[open].1} />
            </>
            <h gap=3>
                for i in 0..PHOTOS.len() {
                    <Thumb name={PHOTOS[i].0} src={PHOTOS[i].1} on={open == i} onClick={|| open = i} />
                }
            </>
            <h wrap gap=3>
                <Tile name="PNG with transparency">
                    <img src="pictures/glass.png" alt="A glass ball" h=32 fit=contain />
                </>
                <Tile name="SVG"><img src="pictures/compass.svg" alt="A compass" h=32 fit=contain /></>
                <Tile name="JPEG, cropped to a circle">
                    <img src="pictures/dusk.jpg" alt="Dusk, cropped" h=32 w=32 r=full place=center />
                </>
            </>
        </>

    Photo(name: Str, src: Str) =
        <img src={src} alt={name} h={space.w * 2 / 3} r=xl shadow=2 bg=surface />
        <Story of={name} />

    Story(of: Str) =
        story := await fetch_text("pictures/{of}.txt")
        <text color=on_surface_dim place=center>{story.unwrap_or_default()}</>

    Thumb(name: Str, src: Str, on: bool, on_click: On) =
        mut focus_ring := false
        <v w=fill r=lg clip role=button label={name} onClick={on_click} mut focusRing>
            <img src={src} h=18 />
            if on || focus_ring { <stroke w=0.75 color=primary /> }
        </>

    Tile(name: Str) =
        <v w=fill min_w=50 bg=surface r=xl pad=4 gap=3>
            {children}
            <text style=caption color=on_surface_dim place=center>{name}</>
        </>

    Dots() =
        <h gap=2 label="Loading">
            for _i in 0..3 { <v w=2 h=2 r=full bg=on_surface_faint /> }
        </>
}
