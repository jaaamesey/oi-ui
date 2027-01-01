//! The thread that has the window. It passes on what comes in, puts on screen what the app has drawn, and scrolls what was drawn apart, without
//! waiting for the app.
use super::*;
use crate::{
    gpu::{Canvas, Layers, Over},
    roll::{Placed, Roll},
};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc::Sender};

/// What the app's thread tells this one.
pub(super) enum Ask {
    /// There's something new to put on screen.
    Drawn,
    /// Something for the window. From this thread it reaches the desktop right away, and from any other only once something else does.
    Do(Box<dyn FnOnce(&winit::window::Window) + Send>),
    /// That was all.
    Over,
    /// This only passes through, as screen readers are told about where the app is.
    Reader(accesskit_winit::Event),
}
impl From<accesskit_winit::Event> for Ask {
    fn from(e: accesskit_winit::Event) -> Self {
        Ask::Reader(e)
    }
}

/// What both threads work with.
#[derive(Default)]
pub(super) struct Shared {
    /// This thread has it while it puts something up, which can take a while. The app only needs it to open a window, or the graphics again.
    screen: Mutex<Option<Screen>>,
    /// Neither keeps these for longer than it takes to hand over what the graphics card is to do.
    pictures: Mutex<Pictures>,
    /// Whether the app draws when the next frame starts.
    pub waits: AtomicBool,
}
impl Shared {
    pub fn screen(&self) -> MutexGuard<'_, Option<Screen>> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn pictures(&self) -> MutexGuard<'_, Pictures> {
        self.pictures.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What draws, which stays with the app.
pub(super) struct Pen {
    gpu: Gpu,
    lost: Arc<AtomicBool>,
    inside: Canvas,
    front: Canvas,
}

/// The connection to the window.
pub(super) struct Screen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    layers: Layers,
}
/// The latest that the app has drawn.
#[derive(Default)]
pub(super) struct Pictures {
    drawn: Option<wgpu::Texture>,
    apart: Option<Pieces>,
}
/// What's drawn apart.
struct Pieces {
    at: Placed,
    /** How many real pixels go in a unit there. */
    scale: f32,
    inside: wgpu::Texture,
    front: Option<wgpu::Texture>,
}

impl Pen {
    pub fn open(window: Arc<winit::window::Window>) -> Result<(Self, Screen), String> {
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
            let mut gpu = Gpu::new(device, queue, config.format, compiled.as_ref().map(|c| &c.cache));
            if let Some(c) = compiled {
                c.save()
            }
            gpu.hold();
            let screen = Screen {
                device: gpu.device().clone(),
                queue: gpu.queue().clone(),
                surface,
                config,
                layers: gpu.layers(),
            };
            let pen = Pen {
                gpu,
                lost,
                inside: Canvas::default(),
                front: Canvas::default(),
            };
            Ok((pen, screen))
        })
    }
    pub fn is_lost(&self) -> bool {
        self.lost.load(Relaxed)
    }

    /// Draws what changed, for the window's thread to put on screen. `heard` is the last scroll of its that this has in it.
    pub fn draw(&mut self, d: &Drawn, heard: u64, shared: &Shared) {
        self.gpu.draw(d);
        match &d.apart {
            Some(a) => {
                self.gpu.draw_on(&mut self.inside, &a.inside);
                match &a.front {
                    Some(f) => self.gpu.draw_on(&mut self.front, f),
                    None => self.front = Canvas::default(),
                }
            }
            None => (self.inside, self.front) = (Canvas::default(), Canvas::default()),
        }
        let apart = d.apart.as_ref().and_then(|a| {
            Some(Pieces {
                at: Placed::new(a, heard),
                scale: a.inside.real_pixels_because("it's which part of a picture to show"),
                inside: self.inside.target.clone()?,
                front: self.front.target.clone(),
            })
        });
        // Until here the window's thread could go on scrolling what there was. Now it's all new at once, or what's apart would be where it
        // no longer is.
        let mut pictures = shared.pictures();
        self.gpu.let_go();
        *pictures = Pictures {
            drawn: self.gpu.target.clone(),
            apart,
        }
    }
}

impl Screen {
    /// Puts the whole picture on screen, with what's apart where it has been scrolled to. False if that has to be tried again.
    fn show(&mut self, roll: &mut Roll, shared: &Shared, window: &winit::window::Window) -> bool {
        let long = |t: &wgpu::Texture| (t.width(), t.height());
        let Some(size) = shared.pictures().drawn.as_ref().map(long) else {
            return true;
        };
        if (self.config.width, self.config.height) != size {
            (self.config.width, self.config.height) = size;
            self.surface.configure(&self.device, &self.config);
        }
        use wgpu::CurrentSurfaceTexture::*;
        // This can wait for the screen, and the app shouldn't have to as well.
        let texture = match self.surface.get_current_texture() {
            Success(t) | Suboptimal(t) => t,
            _ => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
        };
        let pictures = shared.pictures();
        let Some(target) = pictures.drawn.as_ref().filter(|t| long(t) == size) else {
            return false;
        };
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_texture(target.as_image_copy(), texture.texture.as_image_copy(), target.size());
        self.queue.submit([e.finish()]);
        // Wherever it was last, this picture is what says how far the app has it.
        roll.place(pictures.apart.as_ref().map(|p| p.at.clone()));
        if let Some(p) = &pictures.apart {
            let layers = Over::all(roll, &p.inside, p.front.as_ref(), p.scale);
            self.layers.put(&texture.texture, &layers)
        }
        drop(pictures);
        window.pre_present_notify();
        self.queue.present(texture);
        true
    }
}

/// Opens the window and stays with it until it's closed. `ready` hears how to reach this thread, or why there's no window.
pub(super) fn run(
    name: &'static str,
    app: Sender<Note>,
    shared: Arc<Shared>,
    started: Instant,
    ready: Sender<Result<EventLoopProxy<Ask>, String>>,
) {
    let events = EventLoop::<Ask>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build();
    let events = match events {
        Ok(e) => e,
        Err(e) => {
            let _ = ready.send(Err(format!("this needs a Wayland desktop ({e})")));
            return;
        }
    };
    let proxy = events.create_proxy();
    let _ = ready.send(Ok(proxy.clone()));
    let mut front = Front {
        name,
        proxy,
        app,
        shared,
        started,
        window: None,
        roll: Roll::default(),
        mouse: (0.0, 0.0),
        shift: false,
        others: false,
        put_up: false,
        due: false,
    };
    if let Err(e) = events.run_app(&mut front) {
        front.tell(Note::Failed(e.to_string()))
    }
}

struct Front {
    name: &'static str,
    proxy: EventLoopProxy<Ask>,
    app: Sender<Note>,
    shared: Arc<Shared>,
    started: Instant,
    window: Option<Arc<winit::window::Window>>,
    roll: Roll,
    mouse: (f32, f32),
    shift: bool,
    /// Whether the fingers on the trackpad are moving something else.
    others: bool,
    /// Whether this frame has been put on screen already. If so, whatever comes is for the next.
    put_up: bool,
    due: bool,
}
impl Drop for Front {
    fn drop(&mut self) {
        // However it came to be over, the app shouldn't wait for more.
        self.tell(Note::Gone)
    }
}

impl ApplicationHandler<Ask> for Front {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let look = winit::window::Window::default_attributes()
            .with_title(self.name)
            .with_name(self.name, "")
            .with_visible(false)
            .with_inner_size(LogicalSize::new(200.0 * FOREIGN, 175.0 * FOREIGN))
            .with_min_inner_size(LogicalSize::new(50.0 * FOREIGN, 37.5 * FOREIGN));
        match events.create_window(look) {
            Ok(w) => {
                let window = Arc::new(w);
                let reader = accesskit_winit::Adapter::with_event_loop_proxy(events, &window, self.proxy.clone());
                self.window = Some(window.clone());
                self.tell(Note::Open(window, Box::new(reader)))
            }
            Err(e) => self.tell(Note::Failed(e.to_string())),
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, ask: Ask) {
        match ask {
            Ask::Drawn => {
                let at = self.shared.pictures().apart.as_ref().map(|p| p.at.clone());
                self.roll.place(at);
                if self.put_up { self.later() } else { self.show() }
            }
            Ask::Do(what) => {
                if let Some(w) = &self.window {
                    what(w)
                }
            }
            Ask::Over => events.exit(),
            Ask::Reader(e) => self.tell(Note::Reader(e)),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match &e {
            WindowEvent::RedrawRequested => return self.frame(),
            WindowEvent::MouseWheel { delta, phase, .. } => return self.wheel(*delta, *phase),
            WindowEvent::ModifiersChanged(m) => self.shift = m.state().shift_key(),
            WindowEvent::CursorMoved { position, .. } => {
                let to = position.to_logical::<f32>(self.scale());
                let to = (to.x / FOREIGN, to.y / FOREIGN);
                // Nobody moves the pointer while scrolling.
                if core::mem::replace(&mut self.mouse, to) != to {
                    self.others = false;
                    if self.roll.is_padding() {
                        self.roll.pad_up(self.now());
                        self.later()
                    }
                }
            }
            WindowEvent::KeyboardInput { .. } => self.roll.stop(self.now()),
            _ => {}
        }
        // What it scrolls with isn't for the app as well, which hears what comes of it.
        let ours = self.point(&e);
        self.pass_on();
        if !ours {
            self.tell(Note::Window(e))
        }
    }
}

impl Front {
    fn tell(&self, note: Note) {
        // If nobody's there any more, this is about to be over too.
        let _ = self.app.send(note);
    }
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
    fn scale(&self) -> f64 {
        self.window.as_ref().map_or(1.0, |w| w.scale_factor())
    }
    /// Shows it with the next frame.
    fn later(&mut self) {
        self.due = true;
        if let Some(w) = &self.window {
            w.request_redraw()
        }
    }
    fn frame(&mut self) {
        self.put_up = false;
        if self.shared.waits.swap(false, Relaxed) {
            self.tell(Note::Frame)
        }
        let more = self.roll.go_on(self.now());
        self.pass_on();
        if self.due || more {
            self.show()
        }
        if more {
            self.later()
        }
    }
    fn show(&mut self) {
        let Some(w) = &self.window else { return };
        let mut screen = self.shared.screen();
        let Some(s) = screen.as_mut() else { return };
        self.due = false;
        if s.show(&mut self.roll, &self.shared, w) {
            self.put_up = true
        } else {
            drop(screen);
            self.later()
        }
    }
    /// The app hears what it did, and draws more of the list when it can.
    fn pass_on(&mut self) {
        for news in self.roll.news() {
            self.later();
            self.tell(Note::Rolled(news))
        }
    }
    /// Whether something that a pointer does is only for what's scrolled here.
    fn point(&mut self, e: &WindowEvent) -> bool {
        let now = self.now();
        let ours = match e {
            WindowEvent::MouseInput { state, button, .. } => match (state, button) {
                (ElementState::Pressed, MouseButton::Left) => self.roll.down(0, self.mouse, false, now),
                (ElementState::Released, MouseButton::Left) => self.roll.up(0, now),
                _ => {
                    self.roll.stop(now);
                    false
                }
            },
            WindowEvent::CursorMoved { .. } => self.roll.moved(0, self.mouse, now),
            WindowEvent::Touch(t) => {
                let p = t.location.to_logical::<f32>(self.scale());
                let (id, at) = (t.id as i32 + 1, (p.x / FOREIGN, p.y / FOREIGN));
                match t.phase {
                    TouchPhase::Started => self.roll.down(id, at, true, now),
                    TouchPhase::Moved => self.roll.moved(id, at, now),
                    TouchPhase::Ended => self.roll.up(id, now),
                    TouchPhase::Cancelled => {
                        self.roll.cancel(id, now);
                        false
                    }
                }
            }
            // Something else has the pointer now, and won't say when it's let go.
            WindowEvent::Focused(false) => {
                self.roll.stop(now);
                false
            }
            _ => false,
        };
        // It may be on its way from here on, or be about to. A pointer that only passes over it changes nothing.
        let passes = matches!(e, WindowEvent::CursorMoved { .. })
            || matches!(e, WindowEvent::Touch(t) if t.phase == TouchPhase::Moved);
        if ours || !passes {
            self.later()
        }
        ours
    }
    fn wheel(&mut self, delta: MouseScrollDelta, phase: TouchPhase) {
        let ((x, y), now) = (self.mouse, self.now());
        match delta {
            MouseScrollDelta::LineDelta(dx, dy) => {
                let (dx, dy) = if self.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
                let by = [dx as f64 * -25.0, dy as f64 * -25.0];
                if !self.roll.wheel(x, y, by, now) {
                    self.tell(Note::Wheel { x, y, by })
                }
            }
            MouseScrollDelta::PixelDelta(d) => {
                let d = d.to_logical::<f64>(self.scale());
                let by = [-d.x / FOREIGN as f64, -d.y / FOREIGN as f64];
                if by != [0.0; 2] {
                    if self.roll.is_padding() || !self.others && self.roll.takes(x, y, by) {
                        self.roll.pad(by, now);
                        self.later()
                    } else {
                        self.others = true;
                        self.tell(Note::Pad { x, y, by })
                    }
                }
                if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    if core::mem::take(&mut self.others) {
                        self.tell(Note::PadUp)
                    }
                    self.roll.pad_up(now);
                    self.later()
                }
            }
        }
        self.pass_on()
    }
}
