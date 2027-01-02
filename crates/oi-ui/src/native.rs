//! What a native app needs besides a window: files, the network, pictures, storage, and the system's fonts.
//! The web has all of it built in.
use crate::{
    Font, Signal, Str,
    background::{self, Call, Work},
    font::{self, Want},
    image::{self, Data, Got, Pixels, Src},
    task,
    window::Window,
};
use alloc::{
    boxed::Box,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::cell::{OnceCell, RefCell};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Mutex, OnceLock,
        mpsc::{Receiver, Sender, channel},
    },
};

/// Opens an app in a window, and returns once that's closed. `launch!` makes a `main` that calls this.
///
/// `name` is the folder its storage goes in, and `files` is where it finds fonts and pictures while it's
/// being worked on. Installed, they belong next to the program or in `share/{name}`.
pub fn run(name: &'static str, files: &'static str, fonts: &[Font], app: impl Fn(Signal<Window>) + 'static) {
    let _ = APP.set((name, files));
    #[cfg(target_os = "linux")]
    if let Err(why) = crate::wayland::run(name, fonts, app) {
        std::eprintln!("{name}: {why}");
        std::process::exit(1)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (fonts, app);
        std::eprintln!("{name}: windows only open on Linux with Wayland so far");
        std::process::exit(1)
    }
}
static APP: OnceLock<(&str, &str)> = OnceLock::new();

/// Milliseconds since some time.
pub(crate) fn clock() -> f64 {
    static FROM: OnceLock<std::time::Instant> = OnceLock::new();
    FROM.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Has the host look again, from any thread.
pub(crate) fn wake() {
    if let Some(w) = WAKE.get() {
        w()
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn on_wake(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(f));
}

/// Something asked for, in a form that can go to another thread, and what came of it.
enum Job {
    Font(Want, String),
    Picture(usize, Result<String, &'static [u8]>, (f32, f32)),
    File(u32, String),
    Call(u32, Call),
}
enum Done {
    Font(Want, Option<Vec<u8>>),
    Picture(usize, Option<Got>),
    File(u32, Option<Vec<u8>>),
    /** `None` if it was over before it began. */
    Call(u32, Option<Result<Vec<u8>, String>>),
}

#[derive(Default)]
struct Asked {
    files: BTreeMap<u32, task::Want>,
    works: BTreeMap<u32, Work>,
    made: u32,
}
local!(static ASKED: RefCell<Asked> = RefCell::default());

fn jobs() -> Vec<Job> {
    let mut out: Vec<Job> = font::wanted()
        .into_iter()
        .map(|(what, from)| Job::Font(what, from))
        .collect();
    out.extend(image::wanted().into_iter().map(|w| {
        Job::Picture(
            w.ix,
            match w.src {
                Src::At(s) => Ok(s.to_string()),
                Src::Bytes(b) => Err(b),
            },
            w.room,
        )
    }));
    ASKED.with(|a| {
        let a = &mut *a.borrow_mut();
        for w in task::wanted() {
            a.made += 1;
            out.push(Job::File(a.made, w.from.to_string()));
            a.files.insert(a.made, w);
        }
        for (call, w) in background::wanted() {
            a.made += 1;
            out.push(Job::Call(a.made, call));
            a.works.insert(a.made, w);
        }
    });
    out
}
fn perform(j: Job) -> Done {
    match j {
        Job::Font(Want::Shaper, _) => Done::Font(Want::Shaper, Some(Vec::new())),
        Job::Font(Want::System(c), _) => Done::Font(
            Want::System(c),
            system_font(&format!("sans-serif:color=false:charset={:x}", c as u32)),
        ),
        Job::Font(what, from) => Done::Font(what, fetch(&from)),
        Job::Picture(ix, src, room) => Done::Picture(
            ix,
            match src {
                Ok(from) => fetch(&from),
                Err(b) => Some(b.to_vec()),
            }
            .and_then(|d| caught(|| decode(&d, room))),
        ),
        Job::File(id, from) => Done::File(id, fetch(&from)),
        Job::Call(id, c) => Done::Call(
            id,
            (!c.is_over()).then(|| background::perform(c.run, c.f, &c.with).map_err(|why| why.to_string())),
        ),
    }
}
fn deliver(d: Done) {
    match d {
        Done::Font(what, data) => font::deliver(what, data),
        Done::Picture(ix, got) => image::deliver(ix, got),
        Done::File(id, data) => {
            if let Some(w) = ASKED.with(|a| a.borrow_mut().files.remove(&id)) {
                w.answer(data)
            }
        }
        Done::Call(id, done) => {
            let work = ASKED.with(|a| a.borrow_mut().works.remove(&id));
            if let Some((w, done)) = work.zip(done) {
                w.answer(done.map_err(Into::into))
            }
        }
    }
}

/// Hands over everything that's been asked for, there and then. False if there was nothing to do.
pub fn serve() -> bool {
    let all = jobs();
    let any = !all.is_empty();
    for j in all {
        // What's done in the background finds nothing of the app there.
        let done = match j {
            Job::Call(..) => {
                std::thread::scope(|s| s.spawn(|| perform(j)).join()).expect("it says so itself if it fails")
            }
            _ => perform(j),
        };
        deliver(done)
    }
    any
}

/// Does the same on other threads, several at a time, and wakes the host as things arrive.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Workers {
    /** What mostly waits for a network or a disk. */
    fetch: Sender<Job>,
    /** What keeps a processor busy, which nothing else is to wait for. There's none until there's something to do. */
    think: OnceCell<Sender<Job>>,
    tell: Sender<Done>,
    back: Receiver<Done>,
}
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Workers {
    pub fn new() -> Self {
        let (tell, back) = channel();
        Workers {
            fetch: Self::crew(8, &tell),
            think: OnceCell::new(),
            tell,
            back,
        }
    }
    fn crew(many: usize, tell: &Sender<Done>) -> Sender<Job> {
        let (out, todo) = channel::<Job>();
        let todo = std::sync::Arc::new(Mutex::new(todo));
        for _ in 0..many {
            let (todo, tell) = (todo.clone(), tell.clone());
            std::thread::spawn(move || {
                loop {
                    let Some(job) = todo.lock().ok().and_then(|t| t.recv().ok()) else {
                        return;
                    };
                    if tell.send(perform(job)).is_err() {
                        return;
                    }
                    wake();
                }
            });
        }
        out
    }
    /// Passes on what's wanted and takes in what has come.
    pub fn turn(&self) {
        self.back.try_iter().for_each(deliver);
        for j in jobs() {
            let to = match &j {
                // Done after that one, it's gone.
                Job::Call(_, c) if c.is_alone => &Self::crew(1, &self.tell),
                Job::Call(..) => self.think.get_or_init(|| Self::crew(cores(), &self.tell)),
                _ => &self.fetch,
            };
            let _ = to.send(j);
        }
    }
}

/// Gets an address from the network, or a file: from the app's own folders, the working directory, or the fonts
/// that come with the library.
fn fetch(from: &str) -> Option<Vec<u8>> {
    let data = if from.starts_with("http://") || from.starts_with("https://") {
        download(from)?
    } else {
        let mut places: Vec<PathBuf> = Vec::new();
        if let Some((name, files)) = APP.get() {
            if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
                places.extend([dir.to_path_buf(), dir.join("../share").join(name)])
            }
            places.push(files.into());
        }
        places.push("".into());
        let ours = from
            .strip_prefix("fonts/")
            .map(|f| Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/web").join(f));
        places
            .into_iter()
            .map(|p| p.join(from))
            .chain(ours)
            .find_map(|p| std::fs::read(p).ok())?
    };
    if !data.starts_with(&[0x1f, 0x8b]) {
        return Some(data);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&data[..]).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Tries a few times, as networks come and go. An answer of "no" is final.
fn download(from: &str) -> Option<Vec<u8>> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(core::time::Duration::from_secs(15)))
            .build()
            .into()
    });
    for pause in [500, 3000, 0] {
        match agent.get(from).call() {
            Ok(mut answer) => {
                if let Ok(d) = answer.body_mut().with_config().limit(512 << 20).read_to_vec() {
                    return Some(d);
                }
            }
            Err(ureq::Error::StatusCode(400..500)) => return None,
            Err(_) => {}
        }
        if pause > 0 {
            std::thread::sleep(core::time::Duration::from_millis(pause))
        }
    }
    None
}

/// The best installed font for a fontconfig pattern, on its own even if it's kept in a collection.
fn system_font(pattern: &str) -> Option<Vec<u8>> {
    let found = Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}", pattern])
        .output()
        .ok()?;
    let found = String::from_utf8(found.stdout).ok()?;
    let (file, index) = found.split_once('\n')?;
    // The upper half of the index is for named styles.
    alone(
        std::fs::read(file).ok()?,
        index.trim().parse::<u32>().unwrap_or(0) as usize & 0xffff,
    )
}
/// One font out of a collection, as a file of its own.
fn alone(all: Vec<u8>, index: usize) -> Option<Vec<u8>> {
    if !all.starts_with(b"ttcf") {
        return Some(all);
    }
    let long = |at: usize| Some(u32::from_be_bytes(all.get(at..at + 4)?.try_into().ok()?) as usize);
    let head = long(12 + index * 4)?;
    let tables = u16::from_be_bytes(all.get(head + 4..head + 6)?.try_into().ok()?) as usize;
    let mut out = all.get(head..head + 12 + tables * 16)?.to_vec();
    for t in 0..tables {
        let at = 12 + t * 16;
        let (from, len) = (long(head + at + 8)?, long(head + at + 12)?);
        let to = out.len() as u32;
        out[at + 8..at + 12].copy_from_slice(&to.to_be_bytes());
        out.extend(all.get(from..from + len)?);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

local!(static STORE: RefCell<BTreeMap<String, Str>> = RefCell::default());
/// This app's folder in one of the desktop's, if it is an app rather than a test.
fn folder(name: &str, usual: &str) -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let all = set(name).or_else(|| Some(set("HOME")?.join(usual)));
    Some(all?.join(APP.get()?.0))
}
/// Written beside the old one first, so a crash can't leave half of it.
fn write(file: &Path, data: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("new");
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?
    }
    std::fs::write(&new, data)?;
    std::fs::rename(&new, file)
}

/// Shaders as the graphics driver compiled them, kept for the next time the app starts.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Compiled {
    pub(crate) cache: wgpu::PipelineCache,
    file: PathBuf,
    had: Vec<u8>,
}
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Compiled {
    /// What the adapter has to be asked for, if it can do this.
    pub(crate) const NEEDS: wgpu::Features = wgpu::Features::PIPELINE_CACHE;

    pub(crate) fn open(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(Self::NEEDS) {
            return None;
        }
        let file = folder("XDG_CACHE_HOME", ".cache")?.join(wgpu::util::pipeline_cache_key(&adapter.get_info())?);
        let had = std::fs::read(&file).ok().and_then(Self::whole).unwrap_or_default();
        #[expect(
            unsafe_code,
            reason = "the driver may trust what it's given, so that's only what an earlier run wrote, and still adds up"
        )]
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: None,
                data: (!had.is_empty()).then_some(&had),
                // Another driver, or another version of it, starts afresh.
                fallback: true,
            })
        };
        Some(Compiled { cache, file, had })
    }
    /// Once everything has been compiled.
    pub(crate) fn save(self) {
        let Some(data) = self.cache.get_data().filter(|d| *d != self.had) else {
            return;
        };
        // It's only quicker with it.
        let _ = write(&self.file, &[&Self::sum(&data)[..], &data].concat());
    }
    /// The file without its checksum, if that's right.
    fn whole(mut file: Vec<u8>) -> Option<Vec<u8>> {
        let data = (file.len() > 4).then(|| file.split_off(4))?;
        (file == Self::sum(&data)).then_some(data)
    }
    fn sum(data: &[u8]) -> [u8; 4] {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        crc.sum().to_le_bytes()
    }
}

/// Where a stored value lives.
fn stored(key: &str) -> Option<PathBuf> {
    // Whatever is in the key, the file stays in its folder.
    let file: String = key
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c.to_string()
            } else {
                format!("%{:x}", c as u32)
            }
        })
        .collect();
    Some(folder("XDG_DATA_HOME", ".local/share")?.join(file))
}
pub fn load(key: &str) -> Option<Str> {
    STORE
        .with(|s| s.borrow().get(key).cloned())
        .or_else(|| std::fs::read_to_string(stored(key)?).ok().map(Into::into))
}
pub fn forget(key: &str) {
    STORE.with(|s| s.borrow_mut().remove(key));
    if let Some(file) = stored(key) {
        let _ = std::fs::remove_file(file);
    }
}
pub fn save(key: &str, value: &str) {
    if STORE
        .with(|s| s.borrow_mut().insert(key.into(), value.into()))
        .is_some_and(|old| *old == *value)
    {
        return;
    }
    let Some(file) = stored(key) else { return };
    if let Err(why) = write(&file, value.as_bytes()) {
        crate::reactive::warn(format!("couldn't save {key:?}: {why}"))
    }
}

fn premultiply(rgba: &mut [u8]) {
    rgba.chunks_mut(4).for_each(|p| {
        for c in 0..3 {
            p[c] = ((p[c] as u32 * p[3] as u32 + 127) / 255) as u8
        }
    })
}

/// What `f` gives, or `None` if it panics. Decoders are other people's code, and a panic in one would take its thread along,
/// so that the picture was never heard of again. An app built with `panic = "abort"` still goes down with it.
fn caught<T>(f: impl FnOnce() -> Option<T> + std::panic::UnwindSafe) -> Option<T> {
    std::panic::catch_unwind(f).unwrap_or(None)
}

fn decode(data: &[u8], room: (f32, f32)) -> Option<Got> {
    if data.starts_with(b"\x89PNG") || data.starts_with(b"\xff\xd8") {
        let (w, h, all) = if data[0] == 0xff {
            use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
            let mut d = zune_jpeg::JpegDecoder::new_with_options(
                ZCursor::new(data),
                DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA),
            );
            let pixels = d.decode().ok()?;
            let (w, h) = d.dimensions()?;
            (w, h, pixels)
        } else {
            let p = resvg::tiny_skia::Pixmap::decode_png(data).ok()?;
            (p.width() as usize, p.height() as usize, p.take())
        };
        let natural = (w as f32, h as f32);
        let (sw, sh) = image::size(natural, false, room);
        return Some(Got {
            natural,
            vector: false,
            pixels: Pixels {
                w: sw,
                h: sh,
                data: Data::Bytes(image::shrink(&all, (w, h), (sw as usize, sh as usize))),
            },
        });
    }
    use resvg::{
        tiny_skia::{Pixmap, Transform},
        usvg,
    };
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let natural = (tree.size().width(), tree.size().height());
    let (w, h) = image::size(natural, true, room);
    let mut to = Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        Transform::from_scale(w as f32 / natural.0, h as f32 / natural.1),
        &mut to.as_mut(),
    );
    Some(Got {
        natural,
        vector: true,
        pixels: Pixels {
            w,
            h,
            data: Data::Bytes(to.take()),
        },
    })
}

/// The system's emoji font, where it's one made of pictures, as Noto's and Apple's are.
pub use emoji::SYSTEM as EMOJI;
mod emoji {
    use crate::{raster::Mask, text::System};
    use oi_ui_shaper::Shaper;

    pub const SYSTEM: System = System {
        advance: |_| None,
        draw,
    };
    // The font, and the shaper with it.
    local!(static FONT: core::cell::OnceCell<Option<(&'static [u8], core::cell::RefCell<Shaper>)>> = const { core::cell::OnceCell::new() });
    fn font() -> Option<(&'static [u8], core::cell::RefCell<Shaper>)> {
        let data = super::system_font("emoji").or_else(|| {
            std::fs::read("/System/Library/Fonts/Apple Color Emoji.ttc")
                .ok()
                .and_then(|d| super::alone(d, 0))
        })?;
        let mut shaper = Shaper::default();
        shaper.add(0, data.clone());
        Some((data.leak(), shaper.into()))
    }

    fn draw(s: &str, px: f32, _: u16, width: f32) -> Option<Mask> {
        FONT.with(|f| picture(f.get_or_init(font).as_ref()?, s, px, width))
    }
    fn picture(
        (data, shaper): &(&'static [u8], core::cell::RefCell<Shaper>),
        s: &str,
        px: f32,
        width: f32,
    ) -> Option<Mask> {
        // Flags and families are ligatures.
        let id = shaper
            .borrow_mut()
            .shape(s, &alloc::vec![[0; 2]; s.chars().count()], "wght=400 |")
            .1
            .first()?
            .id;
        let face = ttf_parser::Face::parse(data, 0).ok()?;
        let image = face.glyph_raster_image(ttf_parser::GlyphId(id as u16), u16::MAX)?;
        let mut d = png::Decoder::new(std::io::Cursor::new(image.data));
        d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut r = d.read_info().ok()?;
        let mut pixels = alloc::vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut pixels).ok()?;
        if info.color_type != png::ColorType::Rgba {
            return None;
        }
        let (iw, ih) = (info.width as usize, info.height as usize);
        // As wide as leaves a little room either side, sitting a little below the baseline.
        let w = (width * 0.94) as usize;
        let h = (w * ih / iw).max(1);
        super::premultiply(&mut pixels);
        let out = crate::image::shrink(&pixels, (iw, ih), (w, h));
        Some(Mask {
            left: (width * 0.03) as i32,
            top: -((h as f32 + 0.72 * px) / 2.0) as i32,
            w: w as u32,
            h: h as u32,
            data: out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoder_that_panics_only_loses_its_picture() {
        assert_eq!(caught(|| Some(1)), Some(1));
        assert_eq!(caught(|| -> Option<i32> { panic!("a bad picture") }), None);
    }

    #[test]
    fn a_damaged_picture_is_no_picture() {
        let photo = include_bytes!("../../../examples/gallery/web/pictures/dawn.jpg");
        assert!(decode(photo, (16.0, 16.0)).is_some());
        assert!(decode(&photo[..20], (16.0, 16.0)).is_none());
        assert!(decode(b"\x89PNG and nothing more", (16.0, 16.0)).is_none());
    }

    /// Every place is taken by what waits for the last one, which has to get by without.
    #[test]
    fn what_goes_alone_waits_for_no_other() {
        use core::{
            future::Future,
            pin::Pin,
            task::{Context, Poll, Waker},
        };
        use std::time::Duration;
        static OPEN: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());
        fn waits((): ()) -> bool {
            let all = OPEN.0.lock().expect("nobody panics with it");
            let (is, _) = OPEN
                .1
                .wait_timeout_while(all, Duration::from_secs(60), |is| !*is)
                .expect("nobody panics with it");
            *is
        }
        fn opens((): ()) -> bool {
            *OPEN.0.lock().expect("nobody panics with it") = true;
            OPEN.1.notify_all();
            true
        }
        let workers = Workers::new();
        let mut cx = Context::from_waker(Waker::noop());
        let mut all: Vec<_> = (0..cores()).map(|_| background::background(waits, ())).collect();
        all.push(background::background(opens, ()).alone());
        while !all.is_empty() {
            all.retain_mut(|b| match Pin::new(b).poll(&mut cx) {
                Poll::Ready(opened) => {
                    assert!(opened, "it waited for the others");
                    false
                }
                Poll::Pending => true,
            });
            workers.turn();
            std::thread::yield_now()
        }
    }
}
