//! Components that run in a thread of their own. What one draws goes to whoever has the screen, which shows it in an element like any other:
//! what scrolls in there is a scroller here, so it goes on whatever the component is doing.
use crate::{
    paint::{
        Cmd, Drawing,
        sent::{Heard, Pane},
    },
    prelude::*,
};
use alloc::{rc::Rc, vec::Vec};
use core::ops::Range;

/// Something that scrolls and what's in it, after what's drawn before that. The last has nothing but that.
#[derive(Clone, PartialEq)]
struct Part {
    before: Drawing,
    pane: Option<(Pane, Rc<[Part]>)>,
}
impl Part {
    fn id(&self) -> u32 {
        self.pane.as_ref().map_or(0, |p| p.0.id)
    }
}
/// Takes commands `at` apart into those, where `from` is their corner. In `panes`, each comes before what it's in.
fn parts(found: &[Rc<Cmd>], panes: &[Pane], at: Range<usize>, from: (f64, f64)) -> Rc<[Part]> {
    let (mut all, mut end, mut pane) = (Vec::new(), at.end, None);
    let drawn = |of: Range<usize>| Drawing {
        cmds: found[of].into(),
        from,
    };
    // From the last to the first, so that whatever is in one of them is past by then.
    for (i, p) in panes.iter().enumerate().rev() {
        if p.at.start >= at.start && p.at.end < end {
            // Its scroll bars come right after it, and those are made here.
            let (before, kids) = (
                drawn(p.at.end + 1..end),
                parts(found, &panes[..i], p.at.clone(), p.from),
            );
            all.push(Part { before, pane });
            pane = Some((p.clone(), kids));
            end = p.at.start
        }
    }
    let before = drawn(at.start..end);
    all.push(Part { before, pane });
    all.reverse();
    all.into()
}

ui! {
    /// What a component in another thread has drawn, in something of this `size`.
    Parts(all: Rc<[Part]>, size: (f32, f32), from: (f64, f64)) =
        for part in all.to_vec() key=part.id() eager {
            <v inert pin=start w={size.0} h={size.1} drawing={part.before} />
            if let Some((p, kids)) = part.pane.clone() {
                <v
                    pin=start
                    dx={(p.rect.x as f64 - from.0) as f32}
                    dy={(p.rect.y as f64 - from.1) as f32}
                    w={p.rect.w}
                    h={p.rect.h}
                    r={p.r}
                    squircle={p.smooth}
                    scroll={p.ways}
                >
                    <v w={p.all.0} h={p.all.1}>
                        <Parts all={kids} size={p.all} from={p.from} />
                    </>
                </>
            }
        }
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use crate::{
        headless::Harness,
        paint::sent::{Heard, Told, panes},
        sent::{Sent, bytes},
        stage::Event,
    };
    extern crate std;

    const W: f32 = 60.0;
    const H: f32 = 80.0;
    fn window() -> Window {
        Window {
            w: W,
            h: H,
            ..Window::default()
        }
    }
    ui! {
        Lists() =
            <v w=fill h=fill pad=3 gap=2 bg={linear(120, ["#123456", "#fedcba"])}>
                <text>"Above"</>
                <v w=50 h=55 r=4 scroll=y bg="#ffffff" gap=1>
                    <text>"First"</>
                    <v w=40 h=25 scroll=y bg="#ddeeff" r=3>
                        for i in 0..40 { <text>"Inner {i}"</> }
                    </>
                    for i in 0..40 { <text>"Outer {i}"</> }
                </>
                <text>"Below"</>
            </>

        Page(all: Rc<[Part]>) =
            <Parts all size={(W, H)} from={(0.0, 0.0)} />
    }
    fn wheel(y: f32, dy: f32) -> Event {
        Event::Wheel {
            x: 20.0,
            y,
            dx: 0.0,
            dy,
        }
    }

    /// The component does nothing at all after the first frame, and what's in it scrolls as if it did.
    #[test]
    fn lists_scroll_while_it_is_frozen() {
        let steps = [(30.0, 3.0), (30.0, 2.25), (62.0, 5.0), (62.0, 1.75)];
        let (send, sent) = std::sync::mpsc::channel::<Vec<u8>>();
        let (tell, told) = std::sync::mpsc::channel::<Vec<u8>>();
        let there = std::thread::spawn(move || {
            let first = sent.recv().expect("there's a frame");
            let (from, mut heard) = (&mut &*first, Heard::default());
            heard.hear(from).expect("it makes sense");
            let panes = Vec::<Pane>::get(from).expect("so do those");
            let all = parts(&heard.found, &panes, 0..heard.found.len(), (0.0, 0.0));
            let mut h = Harness::new(window(), move |_| {
                let all = Signal::new(all);
                crate::__component(Page::props().all(all))
            })
            .exact();
            tell.send(h.pixels().2).expect("it's still there");
            for (y, dy) in steps {
                h.send(wheel(y, dy));
                h.wait(500.0);
                tell.send(h.pixels().2).expect("it's still there")
            }
        });
        let mut h = Harness::new(window(), |_| crate::__component(Lists::props())).exact();
        let frame = h.last.as_ref().expect("it has drawn").frame.clone();
        let mut all = Vec::new();
        Told::default().tell(frame.found(), &mut all);
        all.extend(bytes(&panes(&frame)));
        send.send(all).expect("it's still there");
        let is_same = |h: &mut Harness, what: &str| {
            let (w, _, here) = h.pixels();
            let there = told.recv().expect("it says what it shows");
            let off: Vec<_> = (0..here.len()).filter(|i| here[*i].abs_diff(there[*i]) > 2).collect();
            let at = off.first().map(|i| (i / 4 % w as usize, i / 4 / w as usize));
            assert!(off.is_empty(), "{what}: {} off, from {at:?}", off.len())
        };
        is_same(&mut h, "at first");
        for (y, dy) in steps {
            h.send(wheel(y, dy));
            h.wait(500.0);
            is_same(&mut h, &alloc::format!("after {dy} at {y}"))
        }
        there.join().expect("it went well")
    }
}
