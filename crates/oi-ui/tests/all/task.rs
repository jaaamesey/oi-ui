//! `await` in components, and the fallbacks that wait for it.
#![cfg(feature = "headless")]
use oi_ui::{font, headless::Harness, prelude::*, task, window::Window};
use std::{cell::RefCell, rc::Rc};

fn show(app: impl FnOnce() + 'static) -> Harness {
    Harness::slow(
        Window {
            w: 100.0,
            h: 75.0,
            ..Default::default()
        },
        font::ENGLISH,
        |_| app(),
    )
}

/// Answers one request, and says what else is wanted by then.
struct Net(Vec<task::Want>);
impl Net {
    fn asked(&mut self) -> Vec<String> {
        self.0.extend(task::wanted());
        let mut a: Vec<_> = self.0.iter().map(|w| w.from.to_string()).collect();
        a.sort();
        a
    }
    fn answer(&mut self, h: &mut Harness, from: &str, with: &str) {
        self.asked();
        let i = self
            .0
            .iter()
            .position(|w| *w.from == *from)
            .unwrap_or_else(|| panic!("nobody asked for {from}"));
        self.0.remove(i).answer(Some(with.into()));
        h.wait(20.0);
    }
}

ui! {
    Name(id: i32) =
        name := await fetch_text("name/{id}")
        <text>{name.unwrap_or_default()}</>

    /// Two that don't depend on each other, with something in between, and one that needs the first.
    Friend() =
        id := await fetch_text("id")
        greeting := "Hi"
        mood := await async { fetch_text("mood").await.unwrap_or_default() }
        key := id.unwrap()
        place := await fetch_text("place/{key}")
        <text>"{greeting}, {mood} {place.unwrap()}"</>

    Page2() =
        <v fallback={<text>"One moment"</>}>
            <text>"Heading"</>
            <Name id=1 />
            <h><Name id=2 /></>
            <Friend />
            <v fallback={<text>"Inner"</>}><Name id=3 /></>
        </>
}

#[test]
fn everything_loads_side_by_side() {
    let mut h = show(|| oi_ui::element::component(Page2::props()));
    let mut net = Net(Vec::new());
    assert_eq!(
        net.asked(),
        ["id", "mood", "name/1", "name/2", "name/3"],
        "only what needs an answer first is left"
    );
    net.answer(&mut h, "id", "7");
    assert_eq!(net.asked(), ["mood", "name/1", "name/2", "name/3", "place/7"]);
    for (from, with) in [("name/1", "Ada"), ("mood", "sunny"), ("name/2", "Grace")] {
        net.answer(&mut h, from, with);
        assert!(
            h.find("One moment").is_some() && h.find("Heading").is_none(),
            "after {from}"
        );
    }
    net.answer(&mut h, "place/7", "Oslo");
    assert!(
        h.find("One moment").is_none()
            && h.find("Heading").is_some()
            && h.find("Ada").is_some()
            && h.find("Grace").is_some()
    );
    assert!(h.find("Hi, sunny Oslo").is_some());
    assert!(h.find("Inner").is_some(), "the inner one has its own wait");
    net.answer(&mut h, "name/3", "Joan");
    assert!(h.find("Inner").is_none() && h.find("Joan").is_some());
}

#[test]
fn a_change_loads_again_and_shows_nothing_old_meanwhile() {
    ui! {
        Pick(id: i32) =
            <v fallback={<text>"One moment"</>}><Name id /></>
    }
    let id: Rc<RefCell<Option<Signal<i32>>>> = Rc::default();
    let mut h = show({
        let id = id.clone();
        move || {
            let s = Signal::new(1);
            *id.borrow_mut() = Some(s);
            oi_ui::element::component(Pick::props().id(s))
        }
    });
    let (id, mut net) = (id.borrow().unwrap(), Net(Vec::new()));
    net.answer(&mut h, "name/1", "Ada");
    assert!(h.find("Ada").is_some());
    id.set(2);
    h.wait(20.0);
    id.set(3);
    h.wait(20.0);
    assert!(h.find("Ada").is_none() && h.find("One moment").is_some());
    net.answer(&mut h, "name/3", "Joan");
    assert!(h.find("Joan").is_some());
    net.answer(&mut h, "name/2", "too late");
    assert!(h.find("Joan").is_some(), "an answer to an old question is ignored");
}

/// What came with one `id` never shows next to another, whether that's said in the same component or around it. Nor does anything in there
/// go by such a mix, or ask for something by it.
#[test]
fn nothing_shows_two_different_answers_at_once() {
    ui! {
        Person(id: i32, seen: Rc<RefCell<Vec<Str>>>) =
            name := await fetch_text("name/{id}")
            place := await fetch_text("place/{id}/{name:?}")
            mut opened := 0
            effect(|| {
                seen.borrow_mut()
                    .push(format!("{} {}", id, name.clone().unwrap_or_default()).into())
            })
            <text>"{id} is {name.unwrap_or_default()} in {place.unwrap_or_default()}"</>
            <v role=button label="Open" onClick={|| opened += 1} w=20 h=10 />
            <text>"opened {opened}"</>
        Around(id: i32, seen: Rc<RefCell<Vec<Str>>>) =
            <v>
                <text>"Person {id}"</>
                <Person id seen />
            </>
    }
    let (id, seen) = (oi_ui::reactive::root(|| Signal::new(1)), Rc::default());
    let mut h = show({
        let seen = Rc::clone(&seen);
        move || oi_ui::element::component(Around::props().id(id).seen(seen))
    });
    let mut net = Net(Vec::new());
    net.answer(&mut h, "name/1", "Ada");
    net.answer(&mut h, "place/1/Some(\"Ada\")", "London");
    h.get("1 is Ada in London");
    h.click("Open");
    h.wait(20.0);
    id.set(2);
    h.wait(20.0);
    h.get("Person 2");
    assert!(
        h.find("1 is Ada in London").is_none() && h.find("2 is Ada in London").is_none() && h.find("Open").is_none()
    );
    assert_eq!(net.asked(), ["name/2"], "where is only asked once it's known who");
    net.answer(&mut h, "name/2", "Grace");
    assert!(h.find("2 is Grace in London").is_none());
    net.answer(&mut h, "place/2/Some(\"Grace\")", "New York");
    h.get("2 is Grace in New York");
    h.get("opened 1");
    assert_eq!(*seen.borrow(), ["1 Ada", "2 Grace"]);
}

#[test]
fn leaving_cancels() {
    struct Told(Rc<RefCell<bool>>);
    impl Drop for Told {
        fn drop(&mut self) {
            *self.0.borrow_mut() = true
        }
    }
    ui! {
        Maybe(on: bool, told: Rc<RefCell<bool>>) =
            <v>if on { <Slow told /> }</>
        Slow(told: Rc<RefCell<bool>>) =
            done := await {
                let t = Told(told.clone());
                async move {
                    fetch("never").await;
                    drop(t);
                    1
                }
            }
            <text>"{done}"</>
    }
    let (told, on) = (
        Rc::new(RefCell::new(false)),
        Rc::new(RefCell::new(None::<Signal<bool>>)),
    );
    let mut h = show({
        let (told, on) = (told.clone(), on.clone());
        move || {
            let s = Signal::new(true);
            *on.borrow_mut() = Some(s);
            oi_ui::element::component(Maybe::props().on(s).told(told))
        }
    });
    assert!(!*told.borrow());
    let on = on.borrow().unwrap();
    on.set(false);
    h.wait(20.0);
    assert!(*told.borrow());
    let mut net = Net(Vec::new());
    net.answer(&mut h, "never", "");
}

#[test]
fn work_can_finish_on_another_thread() {
    static WORKER: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);
    ui! {
        Far() =
            <v fallback={<text>"One moment"</>}><Sum /></>
        Sum() =
            sum := await {
                let (tell, told) = std::sync::mpsc::channel();
                let waker: std::sync::Arc<std::sync::Mutex<Option<std::task::Waker>>> = Default::default();
                let w = waker.clone();
                *WORKER.lock().unwrap() = Some(std::thread::spawn(move || {
                    loop {
                        if let Some(w) = w.lock().unwrap().take() {
                            tell.send(42).unwrap();
                            w.wake();
                            break;
                        }
                        std::thread::yield_now()
                    }
                }));
                std::future::poll_fn(move |cx| match told.try_recv() {
                    Ok(n) => std::task::Poll::Ready(n),
                    Err(_) => {
                        *waker.lock().unwrap() = Some(cx.waker().clone());
                        std::task::Poll::Pending
                    }
                })
            }
            <text>"{sum}"</>
    }
    let mut h = show(|| oi_ui::element::component(Far::props()));
    WORKER
        .lock()
        .unwrap()
        .take()
        .expect("the work has started")
        .join()
        .unwrap();
    h.wait(17.0);
    assert!(h.find("42").is_some() && h.find("One moment").is_none());
}

ui! {
    Remote(url: Str) =
        text := await fetch_text("{url}")
        <text>{text.unwrap_or("nothing".into())}</>
}

#[test]
fn native_builds_fetch_over_the_network() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = server.local_addr().unwrap();
    std::thread::spawn(move || {
        for c in server.incoming() {
            let (mut c, mut asked) = (c.unwrap(), Vec::new());
            while !asked.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                if c.read(&mut b).unwrap() == 0 {
                    break;
                }
                asked.push(b[0])
            }
            let (status, body) = if asked.starts_with(b"GET /here ") {
                ("200 OK", "from afar")
            } else {
                ("404 Not Found", "lost")
            };
            write!(
                c,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    for (path, want) in [("here", "from afar"), ("gone", "nothing")] {
        let mut h = Harness::new(Window::default(), move |_| {
            oi_ui::element::component(Remote::props().url(Str::from(format!("http://{at}/{path}"))))
        });
        h.wait(20.0);
        h.get(want);
    }
}
