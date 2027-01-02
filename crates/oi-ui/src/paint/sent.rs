//! What there is to draw, as bytes, for a thread that shares no memory with the one that laid it out. Only what's different goes over.
use super::*;
use crate::{sent::Sent, text};

/// Something that scrolls, as whoever has the screen has to know it to do that by itself. What's in it are commands, and others of these.
#[derive(Clone, PartialEq, oi_ui_macros::Sent)]
pub(crate) struct Pane {
    pub id: u32,
    /** Its commands, as in [`Ride`]. */
    pub at: Range<usize>,
    pub rect: Rect,
    pub r: f32,
    pub smooth: f32,
    pub ways: Scroll,
    /** How large what's in it is, in all. */
    pub all: (f32, f32),
    /** Where that has its corner, as its commands have it. */
    pub from: (f64, f64),
}
/// Those in a frame, each before what it's in.
pub(crate) fn panes(f: &Frame) -> Vec<Pane> {
    let of = |r: &Ridden| {
        let (el, bars) = (&r.ride.el, &f.found[r.ride.at.end]);
        let (w, h) = (el.w(), el.h());
        Pane {
            id: el.id,
            at: r.ride.at.clone(),
            rect: Rect::new(bars.x, bars.y, w, h),
            r: el.radius(),
            smooth: el.style.smooth(),
            ways: val(el.style.scroll(), Scroll::Off),
            all: (w + scroll::max(el, X) as f32, h + scroll::max(el, Y) as f32),
            from: (bars.x as f64 - r.ride.from.0, bars.y as f64 - r.ride.from.1),
        }
    };
    untrack(|| f.rides.iter().map(of).collect())
}

/// What the other side has by now.
#[derive(Default)]
pub(crate) struct Told {
    found: Vec<Rc<Cmd>>,
    names: text::sent::Told,
}
impl Told {
    /// Has the other side end up with just these.
    pub(crate) fn tell(&mut self, new: &[Rc<Cmd>], to: &mut Vec<u8>) {
        let was: BTreeMap<*const Cmd, usize> = self.found.iter().enumerate().map(|(i, c)| (Rc::as_ptr(c), i)).collect();
        let mut all = Vec::new();
        new.len().put(&mut all);
        let mut rest = new;
        while let Some(c) = rest.first() {
            // Mostly it's a long run of what was there already.
            let at = was.get(&Rc::as_ptr(c)).copied();
            let same = |at: usize| {
                let pairs = rest.iter().zip(&self.found[at..]);
                pairs.take_while(|(a, b)| Rc::ptr_eq(a, b)).count()
            };
            let run = at.map(|at| (at, same(at)));
            run.put(&mut all);
            if run.is_none() {
                c.items.iter().filter_map(Item::text).for_each(|t| self.names.needs(t));
                (**c).put(&mut all)
            }
            rest = &rest[run.map_or(1, |r| r.1)..]
        }
        self.names.tell(to);
        to.append(&mut all);
        self.found = new.to_vec()
    }
}

/// The same, where it's drawn.
#[derive(Default)]
pub(crate) struct Heard {
    pub found: Vec<Rc<Cmd>>,
    names: text::sent::Heard,
}
impl Heard {
    /// Nothing if it makes no sense.
    pub(crate) fn hear(&mut self, from: &mut &[u8]) -> Option<()> {
        self.names.hear(from)?;
        let many = usize::get(from)?;
        let mut new = Vec::new();
        while new.len() < many {
            if let Some((at, n)) = Option::<(usize, usize)>::get(from)? {
                new.extend_from_slice(self.found.get(at..)?.get(..n)?)
            } else {
                let mut c = Cmd::get(from)?;
                for t in Rc::get_mut(&mut c.items)?.iter_mut().filter_map(Item::text_mut) {
                    self.names.rename(Rc::get_mut(t)?)?
                }
                new.push(Rc::new(c))
            }
        }
        self.found = new;
        Some(())
    }
}
impl Item {
    fn text(&self) -> Option<&Rc<Shaped>> {
        match self {
            Item::Text { text, .. } => Some(text),
            Item::Backdrop { letters, .. } => letters.as_ref(),
            _ => None,
        }
    }
    fn text_mut(&mut self) -> Option<&mut Rc<Shaped>> {
        match self {
            Item::Text { text, .. } => Some(text),
            Item::Backdrop { letters, .. } => letters.as_mut(),
            _ => None,
        }
    }
}

#[cfg(all(test, feature = "headless"))]
mod tests {
    use super::*;
    use crate::{headless::Harness, prelude::*, stage::Event};
    extern crate std;

    ui! {
        Mixed() =
            mut n := 0
            <v w=fill h=fill pad=3 gap=2 bg={linear(120, ["#123456", "#fedcba"])}>
                <text size=5>"Plain, **not** and 🙂 {n}"</>
                <h gap=2>
                    <v w=10 h=10 r=3 bg="#ff0000" shadow=2 />
                    <v w=10 h=10 r=5 bg="#00ff00" blur=1 />
                </>
                <v w=40 h=20 scroll=y bg="#ffffff">
                    for i in 0..30 { <text>"Row {i}"</> }
                </>
                <v role=button onClick={|| n += 1}>
                    <text>"More"</>
                </>
            </>
    }
    ui! {
        Nothing() =
            <v />
    }
    /// It's drawn by another thread, which has nothing but the bytes, and has to look just the same there.
    #[test]
    fn it_looks_the_same_in_another_thread() {
        let window = || Window {
            w: 60.0,
            h: 80.0,
            ..Window::default()
        };
        let (send, sent) = std::sync::mpsc::channel::<(Vec<u8>, Vec<u8>)>();
        let there = std::thread::spawn(move || {
            let mut h = Harness::new(window(), |_| crate::__component(Nothing::props()));
            let mut heard = Heard::default();
            for (bytes, pixels) in sent {
                let from = &mut &*bytes;
                heard.hear(from).expect("it makes sense");
                assert!(from.is_empty(), "all of it was for this");
                let last = h.last.as_mut().expect("it has drawn");
                last.frame = Rc::new(Frame {
                    found: heard.found.clone(),
                    ..Frame::default()
                });
                assert!(h.pixels_of_last().2 == pixels, "it looks different")
            }
        });
        let mut h = Harness::new(window(), |_| crate::__component(Mixed::props())).exact();
        let mut told = Told::default();
        let mut go = |h: &mut Harness| {
            let frame = h.last.as_ref().expect("it has drawn").frame.clone();
            let all: Vec<_> = (0..frame.found.len())
                .map(|i| match frame.placed(i, |v| v) {
                    Cow::Borrowed(_) => frame.found[i].clone(),
                    Cow::Owned(c) => Rc::new(c),
                })
                .collect();
            let mut bytes = Vec::new();
            told.tell(&all, &mut bytes);
            let n = bytes.len();
            send.send((bytes, h.pixels_of_last().2)).expect("it's still there");
            n
        };
        let first = go(&mut h);
        h.click("More");
        h.wait(500.0);
        let second = go(&mut h);
        h.send(Event::Wheel {
            x: 10.0,
            y: 40.0,
            dx: 0.0,
            dy: 7.0,
        });
        h.wait(500.0);
        go(&mut h);
        drop(send);
        there.join().expect("it looks the same");
        std::println!("{first} bytes, then {second}")
    }
}
