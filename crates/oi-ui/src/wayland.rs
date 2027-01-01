//! The Wayland host: a window with everything drawn by us, and what the desktop needs to know about it for
//! cursors, input methods, the clipboard, screen readers and its light or dark mood.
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
    format,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use core::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};
use smithay_clipboard::Clipboard;
use std::time::Instant;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState, NamedKey, PhysicalKey},
    platform::wayland::{EventLoopBuilderExtWayland, WindowAttributesExtWayland},
    raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
    window::{CursorIcon, Theme, WindowId},
};

/// What reaches the window from other threads.
enum Note {
    Wake,
    Desktop(Desktop),
    Reader(accesskit_winit::Event),
}
impl From<accesskit_winit::Event> for Note {
    fn from(e: accesskit_winit::Event) -> Self {
        Note::Reader(e)
    }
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
    let events = EventLoop::<Note>::with_user_event()
        .with_wayland()
        .build()
        .map_err(|e| format!("this needs a Wayland desktop ({e})"))?;
    let proxy = events.create_proxy();
    let ring = std::sync::Mutex::new(proxy.clone());
    native::on_wake(move || {
        if let Ok(ring) = ring.lock() {
            let _ = ring.send_event(Note::Wake);
        }
    });
    // Fonts for what's shown first travel while the window opens.
    let workers = Workers::new();
    workers.turn();
    let mut host = Host {
        name,
        proxy,
        workers,
        started: Instant::now(),
        stage: Stage::new(Window::default(), app),
        shown: None,
        failed: None,
    };
    ask_desktop(host.proxy.clone());
    events.run_app(&mut host).map_err(|e| e.to_string())?;
    host.failed.map_or(Ok(()), Err)
}

struct Host {
    name: &'static str,
    proxy: EventLoopProxy<Note>,
    workers: Workers,
    started: Instant,
    stage: Stage,
    shown: Option<Shown>,
    failed: Option<String>,
}
/// Everything that comes with having a window. The surface goes before the window it's on.
struct Shown {
    screen: Option<Screen>,
    reader: accesskit_winit::Adapter,
    clipboard: Clipboard,
    window: Arc<winit::window::Window>,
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

/// The graphics device, and its connection to the window.
struct Screen {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    lost: Arc<AtomicBool>,
}

impl Screen {
    fn open(window: Arc<winit::window::Window>) -> Result<Self, String> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    compatible_surface: Some(&surface),
                    ..Default::default()
                })
                .await
                .map_err(|_| "no graphics driver with Vulkan".to_string())?;
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    required_features: adapter.features() & Compiled::NEEDS,
                    ..Default::default()
                })
                .await
                .map_err(|e| e.to_string())?;
            let lost = Arc::new(AtomicBool::new(false));
            let tell = lost.clone();
            device.set_device_lost_callback(move |_, _| {
                tell.store(true, Relaxed);
                native::wake()
            });
            let mut config = surface
                .get_default_config(&adapter, 1, 1)
                .ok_or("no compatible window format")?;
            config.format = config.format.remove_srgb_suffix();
            config.usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT;
            config.present_mode = wgpu::PresentMode::AutoVsync;
            config.desired_maximum_frame_latency = 1;
            let compiled = Compiled::open(&adapter, &device);
            let gpu = Gpu::new(device, queue, config.format, compiled.as_ref().map(|c| &c.cache));
            if let Some(c) = compiled {
                c.save()
            }
            Ok(Screen {
                gpu,
                surface,
                config,
                lost,
            })
        })
    }

    /// Draws what changed, and puts the whole picture on screen. False if that has to be tried again.
    fn show(&mut self, drawn: Option<&Drawn>, window: &winit::window::Window) -> bool {
        if let Some(d) = drawn {
            self.gpu.draw(d)
        }
        let Some(target) = &self.gpu.target else { return true };
        let size = (target.width(), target.height());
        if (self.config.width, self.config.height) != size {
            (self.config.width, self.config.height) = size;
            self.surface.configure(self.gpu.device(), &self.config);
        }
        use wgpu::CurrentSurfaceTexture::*;
        let texture = match self.surface.get_current_texture() {
            Success(t) | Suboptimal(t) => t,
            _ => {
                self.surface.configure(self.gpu.device(), &self.config);
                return false;
            }
        };
        let mut e = self.gpu.device().create_command_encoder(&Default::default());
        e.copy_texture_to_texture(target.as_image_copy(), texture.texture.as_image_copy(), target.size());
        self.gpu.queue().submit([e.finish()]);
        window.pre_present_notify();
        self.gpu.queue().present(texture);
        true
    }
}

impl ApplicationHandler<Note> for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.shown.is_some() {
            return;
        }
        match self.open(events) {
            Ok(s) => self.shown = Some(s),
            Err(why) => {
                self.failed = Some(why);
                events.exit()
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, note: Note) {
        match note {
            // `about_to_wait` does the rest.
            Note::Wake => {}
            Note::Desktop(d) => {
                if let (Desktop::Dark(dark), Some(s)) = (&d, &self.shown) {
                    s.window.set_theme(Some(if *dark { Theme::Dark } else { Theme::Light }))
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
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(s) = &mut self.shown else { return };
        s.reader.process_event(&s.window, &e);
        let scale = self.stage.real_pixels_because("winit says where things are in them");
        let (x, y) = s.mouse;
        match e {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => self.draw(),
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
            WindowEvent::MouseWheel { delta, phase, .. } => match delta {
                MouseScrollDelta::LineDelta(0.0, dy) if s.keys.shift_key() => self.send(Event::Wheel {
                    x,
                    y,
                    dx: dy * -25.0,
                    dy: 0.0,
                }),
                MouseScrollDelta::LineDelta(dx, dy) => self.send(Event::Wheel {
                    x,
                    y,
                    dx: dx * -25.0,
                    dy: dy * -25.0,
                }),
                MouseScrollDelta::PixelDelta(d) => {
                    let d = d.to_logical::<f32>(scale as f64);
                    let (dx, dy) = (-d.x, -d.y);
                    if (dx, dy) != (0.0, 0.0) {
                        self.send(Event::Pad { x, y, dx, dy })
                    }
                    if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                        self.send(Event::PadUp)
                    }
                }
            },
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
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.workers.turn();
        let now = self.now();
        let Some(s) = &mut self.shown else { return };
        if s.screen.as_ref().is_none_or(|g| g.lost.load(Relaxed)) {
            s.screen = None;
            match Screen::open(s.window.clone()) {
                Ok(g) => {
                    s.screen = Some(g);
                    self.stage.redraw()
                }
                Err(why) => {
                    self.failed = Some(why);
                    return events.exit();
                }
            }
        }
        let mut next = self.stage.idle(now);
        // Describing every step of a movement would cost more than drawing it.
        if !self.stage.is_dirty() {
            s.tell(&self.stage);
            // Something it's asked about may turn out to be broken.
            if self.stage.is_dirty() {
                next = Next::Draw
            }
        }
        events.set_control_flow(match next {
            Next::Draw => {
                s.window.request_redraw();
                ControlFlow::Wait
            }
            Next::Idle => ControlFlow::Poll,
            Next::At(at) => ControlFlow::WaitUntil(self.started + Duration::from_secs_f64(at.max(now + 5.0) / 1000.0)),
            Next::Wait => ControlFlow::Wait,
        });
    }
}

impl Host {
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

    fn open(&mut self, events: &ActiveEventLoop) -> Result<Shown, String> {
        let look = winit::window::Window::default_attributes()
            .with_title(self.name)
            .with_name(self.name, "")
            .with_visible(false)
            .with_inner_size(LogicalSize::new(200.0 * FOREIGN, 175.0 * FOREIGN))
            .with_min_inner_size(LogicalSize::new(50.0 * FOREIGN, 37.5 * FOREIGN));
        let window = Arc::new(events.create_window(look).map_err(|e| e.to_string())?);
        let RawDisplayHandle::Wayland(display) = window.display_handle().map_err(|e| e.to_string())?.as_raw() else {
            return Err("this needs a Wayland desktop".into());
        };
        // SAFETY: the display stays open until the event loop is gone, which outlives the host's window and clipboard.
        #[expect(unsafe_code, reason = "the clipboard library takes the display as a pointer")]
        let clipboard = unsafe { Clipboard::new(display.display.as_ptr()) };
        let reader = accesskit_winit::Adapter::with_event_loop_proxy(events, &window, self.proxy.clone());
        let screen = Some(Screen::open(window.clone())?);
        window.set_visible(true);
        measure(&window, &mut self.stage);
        window.request_redraw();
        let trail = alloc::vec![self.stage.window.peek().route.clone()];
        Ok(Shown {
            screen,
            reader,
            clipboard,
            window,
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
        let drawn = self.stage.draw(now);
        let Some(s) = &mut self.shown else { return };
        if let Some(g) = &mut s.screen
            && drawn.is_some()
            && !g.show(drawn.as_ref(), &s.window)
        {
            self.stage.redraw();
            s.window.request_redraw()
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
            self.window.set_cursor(match cursor {
                Cursor::Default => CursorIcon::Default,
                Cursor::Pointer => CursorIcon::Pointer,
                Cursor::Text => CursorIcon::Text,
                Cursor::Columns => CursorIcon::ColResize,
            });
        }
        let caret = stage.caret().map(|r| [r.x, r.y, r.w, r.h]);
        if caret != self.writing {
            if caret.is_some() != self.writing.is_some() {
                self.window.set_ime_allowed(caret.is_some())
            }
            if let Some([x, y, w, h]) = caret {
                self.window.set_ime_cursor_area(
                    LogicalPosition::new(x * FOREIGN, y * FOREIGN),
                    LogicalSize::new(w * FOREIGN, h * FOREIGN),
                )
            }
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
fn ask_desktop(to: EventLoopProxy<Note>) {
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
                let _ = to.send_event(Note::Desktop(d));
            }
        }
        for m in changes {
            let body = m.body();
            let Ok((space, key, value)) = body.deserialize::<(String, String, OwnedValue)>() else {
                continue;
            };
            if let Some(d) = meaning(&space, &key, value)
                && to.send_event(Note::Desktop(d)).is_err()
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
