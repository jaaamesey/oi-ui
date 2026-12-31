//! The Wayland host: a window with everything drawn by us, and what the desktop needs to know about it for
//! cursors, input methods, the clipboard, screen readers and its light or dark mood.
//!
//! The app stays in the thread it was started in, and [`front`] has the window in another.
mod front;
use crate::{
    Font, Signal, Str,
    element::{Cursor, Role},
    font,
    gpu::{Backend, Gpu},
    native::{self, Compiled, Workers},
    reactive::writes,
    semantics::{self, Node},
    stage::{Drawn, Event, Next, Stage},
    text,
    window::{FOREIGN, Window},
};
use accesskit::{
    Action, ActionData, ActionRequest, NodeId, TextPosition, TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use core::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};
use front::{Ask, Pen, Shared};
use smithay_clipboard::Clipboard;
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::Instant,
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState, NamedKey, PhysicalKey},
    platform::wayland::{EventLoopBuilderExtWayland, WindowAttributesExtWayland},
    raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
    window::{CursorIcon, Theme, WindowId},
};

/// What reaches the app from other threads.
enum Note {
    Wake,
    Desktop(Desktop),
    Reader(accesskit_winit::Event),
    /// The window is there.
    Open(Arc<winit::window::Window>, Box<accesskit_winit::Adapter>),
    Window(WindowEvent),
    /// It's time to draw, as was asked for.
    Frame,
    Wheel {
        x: f32,
        y: f32,
        by: [f64; 2],
    },
    Pad {
        x: f32,
        y: f32,
        by: [f64; 2],
    },
    PadUp,
    /// What was drawn apart has been scrolled by so much already.
    Scrolled {
        of: u32,
        nth: u64,
        by: [f64; 2],
    },
    Failed(String),
    /// The window's thread is over.
    Gone,
}
/// A setting of the desktop's.
#[derive(Debug)]
enum Desktop {
    Dark(bool),
    Still(bool),
    Text(f32),
}

pub fn run(name: &'static str, fonts: &[Font], app: impl Fn(Signal<Window>) + 'static) -> Result<(), String> {
    font::install(fonts);
    font::seek_system(true);
    text::use_system(native::EMOJI);
    let (tell, notes) = channel();
    let ring = tell.clone();
    native::on_wake(move || {
        // It may be over already.
        let _ = ring.send(Note::Wake);
    });
    // Fonts for what's shown first travel while the window opens.
    let workers = Workers::new();
    workers.turn();
    let (shared, started) = (Arc::new(Shared::default()), Instant::now());
    let (ready, opened) = channel();
    let window = std::thread::spawn({
        let (tell, shared) = (tell.clone(), shared.clone());
        move || front::run(name, tell, shared, started, ready)
    });
    let front = opened
        .recv()
        .map_err(|_| "the window's thread stopped".to_string())
        .flatten()?;
    let mut stage = Stage::new(Window::default(), app);
    // Fingers come to the app like any other.
    stage.takes_apart(false);
    let host = Host {
        front: front.clone(),
        shared,
        workers,
        started,
        stage,
        shown: None,
        failed: None,
        heard: 0,
    };
    ask_desktop(tell);
    let failed = host.work(&notes);
    // The clipboard is gone by now, which has to be before the connection it uses.
    let _ = front.send_event(Ask::Over);
    if let Err(panic) = window.join() {
        std::panic::resume_unwind(panic)
    }
    failed.map_or(Ok(()), Err)
}

struct Host {
    front: EventLoopProxy<Ask>,
    shared: Arc<Shared>,
    workers: Workers,
    started: Instant,
    stage: Stage,
    shown: Option<Shown>,
    failed: Option<String>,
    /// How many scrolls by the window's thread have come in.
    heard: u64,
}
/// Everything that comes with having a window.
struct Shown {
    pen: Pen,
    reader: Box<accesskit_winit::Adapter>,
    clipboard: Clipboard,
    window: Arc<winit::window::Window>,
    front: EventLoopProxy<Ask>,
    mouse: (f32, f32),
    keys: ModifiersState,
    cursor: Cursor,
    /// The caret as the input method last heard, if there's a text field for it to write in.
    writing: Option<[f32; 4]>,
    /// How much had been written when screen readers were last told.
    told: u64,
    /// Where the app has been, for going back.
    trail: Vec<Str>,
}

impl Host {
    /// Deals with whatever comes in until it's over. If it failed, says why.
    fn work(mut self, notes: &Receiver<Note>) -> Option<String> {
        loop {
            let first = match self.settle() {
                Next::Draw => {
                    if let Some(s) = &self.shown {
                        self.shared.waits.store(true, Relaxed);
                        s.window.request_redraw()
                    }
                    notes.recv().ok()
                }
                Next::Wait => notes.recv().ok(),
                Next::Idle => notes.try_recv().ok(),
                Next::At(at) => {
                    let wait = at.max(self.now() + 5.0) - self.now();
                    notes.recv_timeout(Duration::from_secs_f64(wait / 1000.0)).ok()
                }
            };
            for note in first.into_iter().chain(notes.try_iter()) {
                if !self.hear(note) {
                    return self.failed;
                }
            }
            if self.failed.is_some() {
                return self.failed;
            }
        }
    }

    /// False if that was the last.
    fn hear(&mut self, note: Note) -> bool {
        match note {
            // `settle` does the rest.
            Note::Wake => {}
            Note::Open(window, reader) => match self.open(window, reader) {
                Ok(s) => self.shown = Some(s),
                Err(why) => self.failed = Some(why),
            },
            Note::Failed(why) => self.failed = Some(why),
            Note::Gone | Note::Window(WindowEvent::CloseRequested) => return false,
            Note::Window(e) => self.window_event(e),
            Note::Frame => self.draw(),
            Note::Wheel { x, y, by: [dx, dy] } => self.send(Event::Wheel {
                x,
                y,
                dx: dx as f32,
                dy: dy as f32,
            }),
            Note::Pad { x, y, by: [dx, dy] } => self.send(Event::Pad {
                x,
                y,
                dx: dx as f32,
                dy: dy as f32,
            }),
            Note::PadUp => self.send(Event::PadUp),
            Note::Scrolled { of, nth, by: [dx, dy] } => {
                self.heard = nth;
                if self.stage.apart() == Some(of) {
                    self.send(Event::Scrolled { dx, dy })
                }
            }
            Note::Desktop(d) => {
                if let (Desktop::Dark(dark), Some(s)) = (&d, &self.shown) {
                    let theme = if *dark { Theme::Dark } else { Theme::Light };
                    s.ask(move |w| w.set_theme(Some(theme)))
                }
                self.stage.window.update(|w| match d {
                    Desktop::Dark(on) => w.dark = on,
                    Desktop::Still(on) => w.reduced_motion = on,
                    Desktop::Text(by) => w.text_scale = by,
                })
            }
            Note::Reader(e) => match e.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    if let Some(s) = &mut self.shown {
                        s.told = u64::MAX
                    }
                    self.stage.read_out(true)
                }
                accesskit_winit::WindowEvent::ActionRequested(r) => self.asked(r),
                accesskit_winit::WindowEvent::AccessibilityDeactivated => self.stage.read_out(false),
            },
        }
        true
    }

    fn window_event(&mut self, e: WindowEvent) {
        let Some(s) = &mut self.shown else { return };
        s.reader.process_event(&s.window, &e);
        let scale = self.stage.real_pixels_because("winit says where things are in them");
        let (x, y) = s.mouse;
        match e {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let window = s.window.clone();
                // Screen readers point in real pixels, which can change without anything else doing so.
                s.told = u64::MAX;
                measure(&window, &mut self.stage);
            }
            WindowEvent::ModifiersChanged(m) => s.keys = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.key(event),
            WindowEvent::Ime(Ime::Preedit(text, at)) => {
                let at = at.map_or(text.len(), |a| a.1);
                self.send(Event::Compose { text: text.into(), at })
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.send(Event::Text(text.into())),
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(scale as f64);
                s.mouse = (p.x, p.y);
                self.send(Event::Move {
                    id: 0,
                    x: p.x,
                    y: p.y,
                    touch: false,
                })
            }
            WindowEvent::CursorLeft { .. } => self.send(Event::Leave),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => match button {
                MouseButton::Left => {
                    let shift = s.keys.shift_key();
                    self.send(Event::Down {
                        id: 0,
                        x,
                        y,
                        touch: false,
                        shift,
                    })
                }
                // As everywhere on Linux: selecting copies, and the middle button pastes that.
                MouseButton::Middle => {
                    let text = s.clipboard.load_primary().ok();
                    self.send(Event::Down {
                        id: 0,
                        x,
                        y,
                        touch: false,
                        shift: false,
                    });
                    self.send(Event::Up {
                        id: 0,
                        x,
                        y,
                        touch: false,
                    });
                    if let Some(t) = text {
                        self.paste(&t)
                    }
                }
                MouseButton::Right => self.send(Event::Menu { x, y }),
                MouseButton::Back => self.back(),
                _ => {}
            },
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(t) = self.stage.selected() {
                    s.clipboard.store_primary(&*t)
                }
                self.send(Event::Up {
                    id: 0,
                    x,
                    y,
                    touch: false,
                })
            }
            WindowEvent::Touch(t) => {
                let p = t.location.to_logical::<f32>(scale as f64);
                // The mouse is 0.
                let (id, x, y) = (t.id as i32 + 1, p.x, p.y);
                self.send(match t.phase {
                    TouchPhase::Started => Event::Down {
                        id,
                        x,
                        y,
                        touch: true,
                        shift: false,
                    },
                    TouchPhase::Moved => Event::Move { id, x, y, touch: true },
                    TouchPhase::Ended => Event::Up { id, x, y, touch: true },
                    TouchPhase::Cancelled => Event::Cancel { id },
                })
            }
            // Something else has the pointer now, and won't say when it's let go.
            WindowEvent::Focused(false) => {
                let now = self.now();
                self.stage.release(now)
            }
            _ => {}
        }
    }

    /// Everything that came in is dealt with, so now's the time to show it and say so.
    fn settle(&mut self) -> Next {
        self.workers.turn();
        let now = self.now();
        let Some(s) = &mut self.shown else { return Next::Wait };
        if s.pen.is_lost() {
            // Its connection to the window has to go before there can be another.
            *self.shared.screen() = None;
            *self.shared.pictures() = Default::default();
            match Pen::open(s.window.clone()) {
                Ok((pen, screen)) => {
                    s.pen = pen;
                    *self.shared.screen() = Some(screen);
                    self.stage.redraw()
                }
                Err(why) => {
                    self.failed = Some(why);
                    return Next::Idle;
                }
            }
        }
        let next = self.stage.idle(now);
        // Describing every step of a movement would cost more than drawing it.
        if !self.stage.is_dirty() {
            s.tell(&self.stage);
            // Something it's asked about may turn out to be broken.
            if self.stage.is_dirty() {
                return Next::Draw;
            }
        }
        next
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
    fn send(&mut self, e: Event) {
        let now = self.now();
        self.stage.event(e, now);
        if let Some(t) = crate::copied()
            && let Some(s) = &self.shown
        {
            s.clipboard.store(&*t)
        }
    }

    fn open(
        &mut self,
        window: Arc<winit::window::Window>,
        reader: Box<accesskit_winit::Adapter>,
    ) -> Result<Shown, String> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().map_err(|e| e.to_string())?.as_raw() else {
            return Err("this needs a Wayland desktop".into());
        };
        // SAFETY: the display stays open until the window's thread is over, which is only told to be once the host and its clipboard are gone.
        #[expect(unsafe_code, reason = "the clipboard library takes the display as a pointer")]
        let clipboard = unsafe { Clipboard::new(display.display.as_ptr()) };
        let (pen, screen) = Pen::open(window.clone())?;
        *self.shared.screen() = Some(screen);
        window.set_visible(true);
        measure(&window, &mut self.stage);
        let trail = alloc::vec![self.stage.window.peek().route.clone()];
        Ok(Shown {
            pen,
            reader,
            clipboard,
            window,
            front: self.front.clone(),
            mouse: (0.0, 0.0),
            keys: ModifiersState::empty(),
            cursor: Cursor::Default,
            writing: None,
            told: 0,
            trail,
        })
    }

    fn draw(&mut self) {
        let now = self.now();
        if let Some(d) = self.stage.draw(now)
            && let Some(s) = &mut self.shown
        {
            s.pen.draw(&d, self.heard, &self.shared);
            // Without a window there's nobody to tell, and that comes in by itself.
            let _ = self.front.send_event(Ask::Drawn);
        }
    }

    fn key(&mut self, e: KeyEvent) {
        let Some(s) = &mut self.shown else { return };
        let (shift, control, alt) = (s.keys.shift_key(), s.keys.control_key(), s.keys.alt_key());
        if s.keys.super_key() {
            return;
        }
        // Shortcuts go by the letter, or by where it is on keyboards without Latin ones.
        let letter = match (&e.logical_key, e.physical_key) {
            (Key::Character(c), _) if c.is_ascii() => c.to_lowercase(),
            (Key::Character(_), PhysicalKey::Code(c)) => {
                format!("{c:?}").strip_prefix("Key").unwrap_or_default().to_lowercase()
            }
            _ => String::new(),
        };
        if control && !alt {
            match &*letter {
                "c" | "x" => {
                    if let Some(t) = self.stage.selected() {
                        s.clipboard.store(&*t);
                        if letter == "x" {
                            self.send(Event::Text("".into()))
                        }
                    }
                    return;
                }
                "v" => {
                    let text = s.clipboard.load();
                    if let Ok(t) = text {
                        self.paste(&t)
                    }
                    return;
                }
                "" => {}
                _ => {
                    return self.send(Event::Key {
                        key: letter.into(),
                        shift,
                        word: true,
                    });
                }
            }
        }
        match e.logical_key {
            Key::Named(NamedKey::ArrowLeft) if alt => self.back(),
            Key::Named(NamedKey::Space) if control || !self.writing() => self.send(Event::Key {
                key: " ".into(),
                shift,
                word: control,
            }),
            // These have the names the web gives them.
            Key::Named(k) if k != NamedKey::Space => self.send(Event::Key {
                key: format!("{k:?}").into(),
                shift,
                word: control,
            }),
            _ => {
                if !control
                    && !alt
                    && let Some(t) = e.text.filter(|t| !t.chars().any(char::is_control))
                {
                    self.send(Event::Text((&*t).into()))
                }
            }
        }
    }
    fn writing(&self) -> bool {
        self.stage.focused().is_some_and(|f| f.edit.is_some())
    }
    fn paste(&mut self, text: &str) {
        let Some(f) = self.stage.focused().filter(|f| f.edit.is_some()) else {
            return;
        };
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = if f.multiline() {
            text
        } else {
            text.trim_end_matches('\n').replace('\n', " ")
        };
        self.send(Event::Text(text.into()))
    }
    fn back(&mut self) {
        let Some(s) = self.shown.as_mut().filter(|s| s.trail.len() > 1) else {
            return;
        };
        s.trail.pop();
        if let Some(to) = s.trail.last().cloned() {
            self.stage.window.update(|w| w.route = to)
        }
    }

    /// Does what a screen reader asks.
    fn asked(&mut self, r: ActionRequest) {
        let id = r.target_node.0 as u32;
        match (r.action, r.data) {
            (Action::Click, _) => self.send(Event::Activate(id)),
            (Action::Focus, _) => self.send(Event::Focus(id)),
            (by @ (Action::Increment | Action::Decrement), _) => {
                self.send(Event::Focus(id));
                self.send(Event::Key {
                    key: if by == Action::Increment {
                        "ArrowUp"
                    } else {
                        "ArrowDown"
                    }
                    .into(),
                    shift: false,
                    word: false,
                })
            }
            (Action::SetValue, Some(ActionData::Value(v))) => {
                self.send(Event::Focus(id));
                self.send(Event::Edit {
                    value: (&*v).into(),
                    anchor: v.len(),
                    focus: v.len(),
                })
            }
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(s))) => {
                self.send(Event::Focus(id));
                let Some(value) = self
                    .stage
                    .focused()
                    .and_then(|f| f.style.value().map(|v| v.peek().clone()))
                else {
                    return;
                };
                let byte = |p: TextPosition| value.char_indices().nth(p.character_index).map_or(value.len(), |c| c.0);
                let (anchor, focus) = (byte(s.anchor), byte(s.focus));
                self.send(Event::Edit {
                    value: (*value).clone(),
                    anchor,
                    focus,
                })
            }
            _ => {}
        }
    }
}

impl Shown {
    fn ask(&self, what: impl FnOnce(&winit::window::Window) + Send + 'static) {
        // If the window is gone, there's nothing to do it to.
        let _ = self.front.send_event(Ask::Do(Box::new(what)));
    }
    /// Brings the desktop in line with the interface.
    fn tell(&mut self, stage: &Stage) {
        let written = writes();
        if written == self.told {
            return;
        }
        // A screen reader would lose its place in what's only being measured again.
        let keeps = stage.keeps();
        self.told = if keeps { u64::MAX } else { written };
        let cursor = stage.cursor();
        if cursor != self.cursor {
            self.cursor = cursor;
            let icon = match cursor {
                Cursor::Default => CursorIcon::Default,
                Cursor::Pointer => CursorIcon::Pointer,
                Cursor::Text => CursorIcon::Text,
                Cursor::Columns => CursorIcon::ColResize,
            };
            self.ask(move |w| w.set_cursor(icon))
        }
        let caret = stage.caret().map(|r| [r.x, r.y, r.w, r.h]);
        if caret != self.writing {
            self.ask(move |window| {
                window.set_ime_allowed(caret.is_some());
                if let Some([x, y, w, h]) = caret {
                    window.set_ime_cursor_area(
                        LogicalPosition::new(x * FOREIGN, y * FOREIGN),
                        LogicalSize::new(w * FOREIGN, h * FOREIGN),
                    )
                }
            });
            self.writing = caret;
        }
        let route = stage.window.peek().route.clone();
        if self.trail.last() != Some(&route) {
            self.trail.push(route)
        }
        let scale = stage.real_pixels_because("screen readers point at things in them");
        if !keeps {
            self.reader.update_if_active(|| describe(stage, scale))
        }
    }
}

/// How large the window is.
fn measure(window: &winit::window::Window, stage: &mut Stage) {
    let (size, scale) = (window.inner_size(), window.scale_factor() as f32 * FOREIGN);
    stage.set_real_pixels(scale);
    stage
        .window
        .update(|w| (w.w, w.h) = (size.width as f32 / scale, size.height as f32 / scale))
}

/// The interface as screen readers have it: everything in the order it reads, in one window.
fn describe(stage: &Stage, scale: f32) -> TreeUpdate {
    const WINDOW: NodeId = NodeId(0);
    let all = semantics::nearby(stage);
    let mut top = accesskit::Node::new(accesskit::Role::Window);
    top.set_children(all.iter().map(|n| NodeId(n.id as u64)).collect::<Vec<_>>());
    let focus = all.iter().find(|n| n.focused).map_or(WINDOW, |n| NodeId(n.id as u64));
    let mut nodes = alloc::vec![(WINDOW, top)];
    for n in &all {
        let mut a = node(n, scale);
        if n.role == Role::TextField {
            let text = n.value.as_deref().unwrap_or_default();
            let place = |bytes: usize| TextPosition {
                node: run_of(n.id),
                character_index: text[..text.floor_char_boundary(bytes)].chars().count(),
            };
            a.set_children([run_of(n.id)]);
            if n.focused {
                a.set_text_selection(TextSelection {
                    anchor: place(n.selection.0),
                    focus: place(n.selection.1),
                })
            }
            let mut run = accesskit::Node::new(accesskit::Role::TextRun);
            run.set_value(text);
            run.set_character_lengths(text.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
            run.set_word_starts(
                text.chars()
                    .scan(true, |gap, c| {
                        let start = *gap && !c.is_whitespace();
                        *gap = c.is_whitespace();
                        Some(start)
                    })
                    .enumerate()
                    .filter(|w| w.1)
                    .map_while(|w| u8::try_from(w.0).ok())
                    .collect::<Vec<_>>(),
            );
            if let Some(b) = a.bounds() {
                run.set_bounds(b)
            }
            nodes.push((run_of(n.id), run));
        }
        nodes.push((NodeId(n.id as u64), a));
    }
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus,
    }
}
/// The text in a field, which counts as a thing of its own.
fn run_of(field: u32) -> NodeId {
    NodeId(1 << 32 | field as u64)
}
fn node(n: &Node, scale: f32) -> accesskit::Node {
    let mut a = accesskit::Node::new(match n.role {
        Role::Button => accesskit::Role::Button,
        Role::Checkbox => accesskit::Role::CheckBox,
        Role::Radio => accesskit::Role::RadioButton,
        Role::Switch => accesskit::Role::Switch,
        Role::Slider => accesskit::Role::Slider,
        Role::Tab => accesskit::Role::Tab,
        Role::Menu => accesskit::Role::Menu,
        Role::MenuItem => accesskit::Role::MenuItem,
        Role::Dialog => accesskit::Role::Dialog,
        Role::Tooltip => accesskit::Role::Tooltip,
        Role::Progress => accesskit::Role::ProgressIndicator,
        Role::Status => accesskit::Role::Status,
        Role::Link => accesskit::Role::Link,
        Role::TextField if n.field.as_ref().is_some_and(|f| f.multiline) => accesskit::Role::MultilineTextInput,
        Role::TextField => accesskit::Role::TextInput,
        Role::Heading => accesskit::Role::Heading,
        Role::List => accesskit::Role::List,
        Role::ListItem => accesskit::Role::ListItem,
        Role::Image => accesskit::Role::Image,
        Role::Text => accesskit::Role::Label,
        Role::None => accesskit::Role::GenericContainer,
    });
    // What a label says is its value.
    if n.role == Role::Text {
        a.set_value(&*n.label)
    } else {
        a.set_label(&*n.label)
    }
    if let Some(v) = &n.value {
        a.set_value(&**v)
    }
    if let Some(r) = n.range {
        a.set_numeric_value(r.at as f64);
        a.set_min_numeric_value(r.from as f64);
        a.set_max_numeric_value(r.to as f64)
    }
    if let Some(e) = n.expanded {
        a.set_expanded(e)
    }
    if n.role == Role::Status {
        a.set_live(accesskit::Live::Polite)
    }
    if let Some(on) = n.checked.filter(|_| n.role == Role::Tab) {
        a.set_selected(on)
    } else if let Some(on) = n.checked {
        a.set_toggled(if on { Toggled::True } else { Toggled::False })
    }
    let r = n.rect;
    let k = scale as f64;
    a.set_bounds(accesskit::Rect {
        x0: r.x as f64 * k,
        y0: r.y as f64 * k,
        x1: r.right() as f64 * k,
        y1: r.bottom() as f64 * k,
    });
    if n.disabled {
        a.set_disabled()
    } else if matches!(
        n.role,
        Role::Button
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::Slider
            | Role::Tab
            | Role::MenuItem
            | Role::Link
            | Role::TextField
    ) {
        a.add_action(Action::Focus);
        if n.role == Role::TextField {
            a.add_action(Action::SetValue);
            a.add_action(Action::SetTextSelection)
        } else if n.role == Role::Slider {
            a.add_action(Action::Increment);
            a.add_action(Action::Decrement)
        } else {
            a.add_action(Action::Click)
        }
    }
    a
}

/// Follows the desktop's settings, on a thread of its own as it may take a while to answer, or never do.
fn ask_desktop(to: Sender<Note>) {
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::{OwnedValue, Value},
    };
    /// Older desktops wrap the answer once more.
    fn bare(v: Value) -> Value {
        match v {
            Value::Value(v) => bare(*v),
            v => v,
        }
    }
    fn meaning(space: &str, key: &str, value: OwnedValue) -> Option<Desktop> {
        match (space, key, bare(value.into())) {
            ("org.freedesktop.appearance", "color-scheme", Value::U32(n)) => Some(Desktop::Dark(n == 1)),
            ("org.freedesktop.appearance", "reduced-motion", Value::U32(n)) => Some(Desktop::Still(n == 1)),
            ("org.gnome.desktop.interface", "enable-animations", Value::Bool(on)) => Some(Desktop::Still(!on)),
            ("org.gnome.desktop.interface", "text-scaling-factor", Value::F64(by)) => {
                Some(Desktop::Text((by as f32).clamp(0.5, 4.0)))
            }
            _ => None,
        }
    }
    let follow = move || -> zbus::Result<()> {
        let bus = Connection::session()?;
        let portal = Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )?;
        let changes = portal.receive_signal("SettingChanged")?;
        for (space, key) in [
            ("org.gnome.desktop.interface", "enable-animations"),
            ("org.gnome.desktop.interface", "text-scaling-factor"),
            ("org.freedesktop.appearance", "reduced-motion"),
            ("org.freedesktop.appearance", "color-scheme"),
        ] {
            if let Ok(v) = portal.call::<_, _, OwnedValue>("Read", &(space, key))
                && let Some(d) = meaning(space, key, v)
            {
                let _ = to.send(Note::Desktop(d));
            }
        }
        for m in changes {
            let body = m.body();
            let Ok((space, key, value)) = body.deserialize::<(String, String, OwnedValue)>() else {
                continue;
            };
            if let Some(d) = meaning(&space, &key, value)
                && to.send(Note::Desktop(d)).is_err()
            {
                return Ok(());
            }
        }
        Ok(())
    };
    std::thread::spawn(move || {
        let _ = follow();
    });
}
