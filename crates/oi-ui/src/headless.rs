//! Runs an app with no window, for tests and for agents: act on things by name, read text, take pictures.
use crate::{
    Font, Signal, Str, debug, font,
    gpu::{Backend, Gpu},
    native,
    semantics::{self, Node},
    stage::{Drawn, Event, Stage},
    text,
    window::Window,
};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use std::path::Path;

pub struct Harness {
    pub stage: Stage,
    pub now: f64,
    gpu: Option<Gpu>,
    pub last: Option<Drawn>,
    /** Holds back whatever is fetched, as a slow network would. */
    pub slow: bool,
    /** What the app last copied. */
    pub clipboard: Option<Str>,
}

/// Every harness draws with the one device, which is there for as long as the process is: tests start and end them on
/// many threads at once, and the Vulkan loader can crash when devices come and go like that (Ubuntu's 1.4.341.0 does).
fn gpu() -> Gpu {
    static DEVICE: std::sync::OnceLock<(wgpu::Device, wgpu::Queue)> = std::sync::OnceLock::new();
    let (device, queue) = DEVICE.get_or_init(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("no GPU; on Linux install mesa-vulkan-drivers for a software one");
        pollster::block_on(adapter.request_device(&Default::default())).expect("no GPU device")
    });
    Gpu::new(device.clone(), queue.clone(), wgpu::TextureFormat::Rgba8Unorm)
}

impl Harness {
    pub fn new(window: Window, app: impl FnOnce(Signal<Window>) + 'static) -> Self {
        let mut h = Self::slow(window, font::ENGLISH, app);
        h.arrive();
        h
    }
    /// With fonts of its own, and nothing fetched until `arrive`.
    pub fn slow(window: Window, fonts: &[Font], app: impl FnOnce(Signal<Window>) + 'static) -> Self {
        font::install(fonts);
        font::hold(true);
        crate::slow::count();
        text::use_system(native::EMOJI);
        let mut h = Harness {
            stage: Stage::new(window, app),
            now: 1000.0,
            gpu: None,
            last: None,
            slow: true,
            clipboard: None,
        };
        h.wait(400.0);
        h
    }
    /// On a screen with so many of its own pixels to a unit, rather than 4.
    pub fn real_pixels(mut self, per_unit: f32) -> Self {
        self.stage.set_real_pixels(per_unit);
        self.frame();
        self
    }
    /// The pictures asked for since the last time, for tests to answer themselves.
    pub fn pictures(&self) -> Vec<crate::image::Want> {
        crate::image::wanted()
    }
    /// Hands one of them over, or `None` if it can't be had.
    pub fn deliver(&self, ix: usize, got: Option<crate::image::Got>) {
        crate::image::deliver(ix, got)
    }
    /// How many pictures are here, and how many are on their way.
    pub fn describe_pictures(&self) -> String {
        crate::image::describe()
    }
    /// As if there were only time for so many more rows of a list in a frame while it's scrolled. Otherwise there's always enough.
    pub fn rows_per_frame(&mut self, n: usize) {
        crate::slow::only(n)
    }
    /// Lets everything that was asked for arrive, and what follows arrive at once.
    pub fn arrive(&mut self) {
        self.slow = false;
        self.frame()
    }
    /// Advances time a frame at a time, drawing as a real host would.
    pub fn wait(&mut self, ms: f64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = (self.now + 1000.0 / 60.0).min(end);
            self.turn();
        }
    }
    /// Hosts draw nothing while nothing changes.
    fn turn(&mut self) {
        if self.last.is_none() || self.stage.is_dirty() || self.stage.next_wake().is_some_and(|at| at <= self.now) {
            self.frame()
        }
    }
    fn frame(&mut self) {
        self.draw();
        // A list of fonts leads to the fonts.
        while !self.slow {
            if !native::serve() {
                break;
            }
            self.draw();
        }
    }
    fn draw(&mut self) {
        let drawn = self.stage.draw(self.now);
        // Whatever the app and whatever just happened: what's shown is all there is to show, also if that was nothing new.
        #[cfg(debug_assertions)]
        if let Err(what) = self.stage.is_up_to_date() {
            panic!("{what}")
        }
        let Some(d) = drawn else { return };
        if let Some(g) = &mut self.gpu {
            g.draw(&d)
        }
        self.last = Some(d);
    }
    pub fn send(&mut self, e: Event) {
        self.stage.event(e, self.now);
        self.clipboard = crate::copied().or(self.clipboard.take());
        self.turn()
    }

    /// `#12`, an exact label, or part of one. A role narrows it: `Checkbox:milk`.
    pub fn find(&self, query: &str) -> Option<Node> {
        let all = semantics::semantics(&self.stage);
        if let Some(id) = query.strip_prefix('#').and_then(|i| i.parse().ok()) {
            return all.into_iter().find(|n| n.id == id);
        }
        let (role, name) = query.split_once(':').unwrap_or(("", query));
        let of_role: Vec<_> = all
            .into_iter()
            .filter(|n| role.is_empty() || format!("{:?}", n.role).eq_ignore_ascii_case(role))
            .collect();
        let hit = of_role.iter().find(|n| *n.label == *name).or_else(|| {
            of_role
                .iter()
                .find(|n| n.label.to_lowercase().contains(&name.to_lowercase()))
        });
        hit.cloned()
    }
    #[track_caller]
    pub fn get(&self, query: &str) -> Node {
        self.find(query)
            .unwrap_or_else(|| panic!("nothing called {query:?} in:\n{}", debug::semantics(&self.stage)))
    }
    /// Like `get`, but won't guess between several.
    #[track_caller]
    fn only(&self, query: &str) -> Node {
        let first = self.get(query);
        let (role, name) = query.split_once(':').unwrap_or(("", query));
        let exact = *first.label == *name;
        let also = semantics::semantics(&self.stage).into_iter().filter(|n| {
            (role.is_empty() || format!("{:?}", n.role).eq_ignore_ascii_case(role))
                && if exact {
                    *n.label == *name
                } else {
                    n.label.to_lowercase().contains(&name.to_lowercase())
                }
        });
        let names: Vec<_> = also.map(|n| format!("  #{} {:?}:{}", n.id, n.role, n.label)).collect();
        assert!(
            query.starts_with('#') || names.len() < 2,
            "{query:?} could be any of these; add its role or use its id:\n{}",
            names.join("\n")
        );
        first
    }

    /// Where to press something, once it's been scrolled into view.
    #[track_caller]
    fn center(&mut self, query: &str) -> (f32, f32) {
        let id = self.only(query).id;
        if let Some(el) = self.stage.by_id(id) {
            crate::scroll::reveal(&el)
        }
        self.turn();
        let r = self.get(&format!("#{id}")).rect;
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert!(
            self.stage.hit(x, y).contains(&id),
            "{query:?} (#{id}) can't be pressed: it's off screen or under something else at {x:.2},{y:.2}"
        );
        (x, y)
    }

    #[track_caller]
    pub fn click(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.click_at(x, y)
    }
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.send(Event::Move {
            id: 0,
            x,
            y,
            touch: false,
        });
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
    }
    #[track_caller]
    pub fn double_click(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.click_at(x, y);
        self.click_at(x, y)
    }
    #[track_caller]
    pub fn tap(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.send(Event::Down {
            id: 1,
            x,
            y,
            touch: true,
            shift: false,
        });
        self.send(Event::Up {
            id: 1,
            x,
            y,
            touch: true,
        });
    }
    #[track_caller]
    pub fn hover(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.send(Event::Move {
            id: 0,
            x,
            y,
            touch: false,
        })
    }
    /// A right click.
    #[track_caller]
    pub fn menu(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.send(Event::Move {
            id: 0,
            x,
            y,
            touch: false,
        });
        self.send(Event::Menu { x, y })
    }
    /// A finger that stays on something for a while.
    #[track_caller]
    pub fn hold(&mut self, query: &str) {
        let (x, y) = self.center(query);
        self.send(Event::Down {
            id: 1,
            x,
            y,
            touch: true,
            shift: false,
        });
        self.wait(600.0);
        self.send(Event::Up {
            id: 1,
            x,
            y,
            touch: true,
        });
    }
    /// Drags a finger over about 100ms, then lets go.
    pub fn swipe(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        self.send(Event::Down {
            id: 1,
            x,
            y,
            touch: true,
            shift: false,
        });
        for i in 1..=6 {
            self.wait(16.0);
            self.send(Event::Move {
                id: 1,
                x: x + dx * i as f32 / 6.0,
                y: y + dy * i as f32 / 6.0,
                touch: true,
            })
        }
        self.send(Event::Up {
            id: 1,
            x: x + dx,
            y: y + dy,
            touch: true,
        });
    }
    pub fn text(&mut self, t: &str) {
        self.send(Event::Text(t.into()))
    }
    /// A key by its DOM name. `Shift+` and `Ctrl+` prefixes work.
    pub fn key(&mut self, k: &str) {
        let (shift, word) = (k.contains("Shift+"), k.contains("Ctrl+"));
        self.send(Event::Key {
            key: Str::from(k.rsplit('+').next().unwrap()),
            shift,
            word,
        })
    }
    pub fn resize(&mut self, w: f32, h: f32) {
        self.stage.window.update(|v| (v.w, v.h) = (w, h));
        self.frame()
    }

    /// The current frame as RGBA. The first call starts the GPU, so tests that never look don't pay for it.
    pub fn pixels(&mut self) -> (u32, u32, Vec<u8>) {
        if self.gpu.is_none() {
            let mut g = gpu();
            let last = self.last.as_ref().expect("nothing drawn yet");
            let all = alloc::vec![crate::paint::Rect::new(0.0, 0.0, last.window.w, last.window.h)];
            g.draw(&Drawn {
                frame: last.frame.clone(),
                damage: all,
                window: last.window.clone(),
                scale: last.scale,
            });
            self.gpu = Some(g);
        }
        let g = self.gpu.as_ref().unwrap();
        let target = g.target.as_ref().unwrap();
        let (w, h) = (target.width(), target.height());
        let stride = (w * 4).next_multiple_of(256);
        let buffer = g.device().create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut e = g.device().create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        g.queue().submit([e.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        g.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        (
            w,
            h,
            data.chunks(stride as usize)
                .flat_map(|row| row[..(w * 4) as usize].to_vec())
                .collect(),
        )
    }
    pub fn shot(&mut self, path: impl AsRef<Path>) {
        let (w, h, data) = self.pixels();
        let mut e = png::Encoder::new(std::fs::File::create(path).unwrap(), w, h);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&data).unwrap();
    }

    /// Runs one command and returns what it has to say. `help` lists them.
    pub fn command(&mut self, line: &str) -> String {
        let (verb, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let n: Vec<f32> = rest.split([' ', ',', 'x']).filter_map(|v| v.parse().ok()).collect();
        let takes = match verb {
            "wheel" | "pad" | "swipe" => 3,
            "size" | "down" | "move" | "up" => 2,
            "wait" | "text-scale" => 1,
            "safe" => 4,
            _ => 0,
        };
        assert!(n.len() >= takes, "`{verb}` takes {takes} numbers. {HELP}");
        match verb {
            "click" => self.click(rest),
            "double" => self.double_click(rest),
            "tap" => self.tap(rest),
            "hover" => self.hover(rest),
            "hold" => self.hold(rest),
            // `\\n` starts a new line.
            "type" => self.text(&rest.replace("\\n", "\n")),
            "key" => self.key(rest),
            "wheel" => self.send(Event::Wheel {
                x: n[0],
                y: n[1],
                dx: n.get(3).copied().unwrap_or(0.0),
                dy: n[2],
            }),
            "pad" => self.send(Event::Pad {
                x: n[0],
                y: n[1],
                dx: n.get(3).copied().unwrap_or(0.0),
                dy: n[2],
            }),
            "menu" => self.menu(rest),
            "padup" => self.send(Event::PadUp),
            "swipe" => self.swipe(n[0], n[1], n.get(3).copied().unwrap_or(0.0), n[2]),
            "down" | "move" | "up" => {
                let (id, x, y, touch) = (1, n[0], n[1], self.stage.window.peek().touch);
                self.send(match verb {
                    "down" => Event::Down {
                        id,
                        x,
                        y,
                        touch,
                        shift: false,
                    },
                    "move" => Event::Move { id, x, y, touch },
                    _ => Event::Up { id, x, y, touch },
                })
            }
            "wait" => self.wait(n[0] as f64),
            "size" => self.resize(n[0], n[1]),
            "dark" => self.stage.window.update(|w| w.dark = rest != "off"),
            "touch" => self.stage.window.update(|w| w.touch = rest != "off"),
            "safe" => self.stage.window.update(|w| w.safe = [n[0], n[1], n[2], n[3]]),
            "text-scale" => self.stage.window.update(|w| w.text_scale = n[0]),
            "route" => self.stage.window.update(|w| w.route = rest.into()),
            "network" => {
                self.slow = rest == "off";
                self.frame()
            }
            "shot" => {
                self.wait(300.0);
                self.shot(rest);
                return format!("wrote {rest}\n");
            }
            "still" => {
                self.shot(rest);
                return format!("wrote {rest}\n");
            }
            "tree" => return debug::tree(&self.stage),
            "see" => return debug::semantics(&self.stage),
            "why" => {
                let (id, prop) = rest.trim_start_matches('#').split_once('.').unwrap_or((rest, "w"));
                return debug::why(&self.stage, id.parse().unwrap_or(0), prop);
            }
            "damage" => return format!("{:.1?}\n", self.last.as_ref().map(|d| &d.damage)),
            "stats" => return format!("{}\n", self.stage.describe()),
            "help" => return HELP.into(),
            _ => panic!("no command `{verb}`. {HELP}"),
        }
        self.frame();
        String::new()
    }
}

const HELP: &str = "\
click|double|tap|hover|menu|hold NAME · type TEXT · key KEY · wheel|pad|swipe X Y DY [DX] · padup · down|move|up X Y · wait MS
size WxH · dark|touch [off] · safe L T R B · text-scale N · route R
network off|on, for whether fonts and pictures arrive
shot FILE.png, or still FILE.png while things move · tree · see · why #ID.PROP · damage · stats
NAME is a label, part of one, #id, or Role:label. It's scrolled into view first.
Only rows of a list near the view exist, so scroll to find others. `tree` says how many there aren't.
";

/// Command-line entry: each argument is a command, run in order. `98x211@12` first sets the window: how many units, and how many pixels go in one.
pub fn cli(app: impl FnOnce(Signal<Window>) + 'static) {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let (mut window, mut real, mut warned) = (Window::default(), 4.0, 0);
    if let Some((size, scale)) = args
        .first()
        .and_then(|a| a.split_once('@'))
        .map(|(a, b)| (a.to_string(), b.to_string()))
        && let Some((w, h)) = size.split_once('x')
    {
        (window.w, window.h, real) = (w.parse().unwrap(), h.parse().unwrap(), scale.parse().unwrap());
        args.remove(0);
    }
    if args.is_empty() {
        args.push("help".into())
    }
    // Mistakes end the run with one plain line and a failing exit code.
    std::panic::set_hook(alloc::boxed::Box::new(|p| {
        std::eprintln!("error: {}", p.payload_as_str().unwrap_or("panicked"))
    }));
    let mut h = Harness::new(window, app).real_pixels(real);
    for a in args {
        std::print!("{}", h.command(&a));
        for w in crate::reactive::warnings().iter().skip(warned) {
            std::println!("warning: {w}")
        }
        warned = crate::reactive::warnings().len();
    }
}
