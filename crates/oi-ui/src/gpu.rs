//! The wgpu renderer: one pipeline, one instanced draw per damaged region, into a texture that keeps
//! the last frame. Everything else only sees `Backend`, so another rasterizer can take its place.
use crate::{
    Str,
    image::{self, Data, Pixels},
    morph::{Form, STILL},
    paint::{Clip, Cmd, Haze, Item, Layer, Moved, Rect, shadows},
    raster::Path,
    stage::Drawn,
    text::{self, Make, Part, Picture, Placed},
    theme::{Color, Gradient, Paint, Shape},
};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

pub trait Backend {
    /// Draws one frame. Once what's `moved` is where it goes, only `damage` may differ from the last one.
    fn draw(&mut self, frame: &Drawn);
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    clip: [f32; 4],
    shape: [f32; 4],
    bounds: [f32; 4],
    extra: [f32; 4],
    more: [f32; 4],
}
/// Lines thinner than a pixel still show: as the last one before what's after them, which would cover them otherwise. At the very
/// start of what they're in there's none before, so there it's the first. In real pixels.
fn thin([x, y, w, h]: [f32; 4], inside: [f32; 4]) -> (f32, f32, f32, f32) {
    let along = |at: f32, long: f32, start: f32| {
        if long >= 1.0 {
            (at, long)
        } else {
            (if at == start { at } else { at + long - 1.0 }, 1.0)
        }
    };
    let ((x, w), (y, h)) = (along(x, w, inside[0]), along(y, h, inside[1]));
    (x, y, w, h)
}
/// Where a line at an angle starts so that it ends in the far corner of a box, and how much of it each pixel is.
fn line(degrees: f32, [x, y, w, h]: [f32; 4]) -> ([f32; 2], [f32; 2]) {
    let (sin, cos) = libm::sincosf(degrees.to_radians());
    let long = (w * sin).abs() + (h * cos).abs();
    (
        [x + w / 2.0 - sin * long / 2.0, y + h / 2.0 + cos * long / 2.0],
        [sin / long.max(1.0), -cos / long.max(1.0)],
    )
}
/// The nearest whole pixel. What's in the middle goes to the next, even if it's a hair off, so that everything goes the same way when it's
/// moved by whole pixels.
fn snap(v: f32, scale: f32) -> f32 {
    libm::floorf(v * scale + 0.501)
}
/// Finds room for something in an atlas this wide, and as high.
fn on_shelf(shelf: &mut (u32, u32, u32), size: u32, w: u32, h: u32) -> Option<(u32, u32)> {
    let (mut x, mut y, mut tall) = *shelf;
    if x + w + 1 > size {
        (x, y, tall) = (SHELF.0, y + tall + 1, 0)
    }
    if x + w + 1 > size || y + h + 1 > size {
        return None;
    }
    *shelf = (x + w + 1, y, tall.max(h));
    Some((x, y))
}
impl Quad {
    /// Whether it's a picture that goes where a pose says.
    fn poses(&self) -> bool {
        self.extra[1] >= 2.0
    }
    /// Whether it's drawn by glass.wgsl.
    fn is_glass(&self) -> bool {
        if self.poses() {
            false
        } else if self.extra[2] >= SHEETS as f32 {
            self.shape[1] > 0.0
        } else {
            self.shape[3] > 0.0 && self.more[3] < 0.0
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
enum Mask {
    /// `sub` is how many quarters of a pixel it's off by.
    Glyph {
        font: u16,
        make: Make,
        id: u32,
        size: u32,
        sub: u8,
        part: u32,
    },
    Icon {
        path: Str,
        size: u32,
        stroke: u32,
    },
}
#[derive(Clone, Copy)]
struct Spot {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    colored: bool,
    /** How far inside a letter's field goes. */
    deep: f32,
    /** The last frame that had a use for it. */
    seen: u32,
}

/// Sizes to begin with. They double if a frame needs more.
const ATLAS: u32 = 2048;
const COLORS: u32 = 1024;
/// How many steps a gradient has, and how many there can be in a frame.
const STEPS: u32 = 256;
const RAMPS: u32 = 64;
const QUADS: usize = 4096;
/// Textures drawn on the way to a frame count from here. Below are pictures.
const SHEETS: u32 = 1 << 20;

/// Where the first of them goes, and how tall those next to it are. There's a pixel of nothing around each, for those that are drawn between pixels.
const SHELF: (u32, u32, u32) = (1, 1, 0);

/// What small pictures are kept in: masks, those with colours, and gradients.
#[derive(Clone, Copy, PartialEq)]
enum Full {
    Atlas,
    Colors,
    Ramps,
}
/// What a frame comes to, in order.
enum Op {
    Region([u32; 4]),
    /// Takes away all there is in this quad.
    Clear(u32),
    Quads(Range<u32>),
    /// Everything from here on goes on a sheet of its own, until it's closed.
    Open(usize),
    Close,
    /// Keeps only as much of what's being drawn on as this quad has of a sheet.
    Mask(u32),
    /// Blurs parts of what's being drawn on, or of the sheet that was just closed.
    Blur(Blurs),
    /// Puts together, on a sheet of its own, what's behind something that's drawn on another: these quads, of which each is of one, and only in there.
    Behind(usize, Range<u32>, [u32; 4]),
}
/// What's drawn on a sheet of its own for now, which began with the command `at`.
struct Opened {
    sheet: usize,
    at: usize,
    behind: Option<usize>,
}
/// Scrolls by whole pixels.
fn whole(scale: f32) -> impl Fn(f64) -> f64 + Copy {
    move |v| libm::round(v * scale as f64) / scale as f64
}
/// How what began there is posed in the end.
fn ending(frame: &crate::paint::Frame, at: usize) -> Form {
    let mut deep = 0;
    for c in frame.cmds().skip(at) {
        match c.layer.as_deref().copied() {
            Some(Layer::Open) => deep += 1,
            Some(_) => deep -= 1,
            None => {}
        }
        if deep == 0 {
            return if let Some(Layer::Pose(f, _)) = c.layer.as_deref().copied() {
                f
            } else {
                STILL
            };
        }
    }
    STILL
}
/// Blurs that can all be done at once, since nothing's drawn between them that one of them would show. Going from one texture
/// to another costs a lot more than what's drawn there does, so the first step of each is on the same sheet, then the second, and so on.
#[derive(Default)]
struct Blurs {
    from: Option<usize>,
    steps: Vec<Step>,
}
/// Quads that go on one sheet, and where on it the next one would. They're counted apart from those of the frame.
struct Step {
    quads: Vec<Quad>,
    sheet: usize,
    shelf: (u32, u32, u32),
}
/// A corner's radius and exponent. By going a little further along the sides and being less round there, it's within half a percent
/// of Apple's for 1. There has to be room for that: the less there is, the more it's a circle.
fn corner(r: f32, smooth: f32, w: f32, h: f32) -> (f32, f32) {
    let half = w.min(h) / 2.0;
    let r = r.min(half);
    if smooth <= 0.0 || r <= 0.0 {
        return (r, 2.0);
    }
    let far = (r * (1.0 + 0.23 * smooth)).min(half);
    // The middle of the corner stays where a circle has it.
    (
        far,
        -core::f32::consts::LN_2 / libm::logf(1.0 - (1.0 - core::f32::consts::FRAC_1_SQRT_2) * r / far),
    )
}
/// A clip's corner in one number: see `cut` in shader.wgsl.
fn cut(c: &Clip, scale: f32) -> f32 {
    if c.r <= 0.0 {
        return 0.0;
    }
    let (r, n) = corner(c.r * scale, c.smooth, c.shape.w * scale, c.shape.h * scale);
    libm::roundf(r * 16.0).max(1.0) + ((n - 2.0) / 2.0).clamp(0.0, 0.98)
}
/// Every pipeline there is. They're all compiled at the start, as doing so later would hold up whichever frame first needed one.
/// Browsers and drivers may leave some of that for the first draw, so `new` also draws with each, and has no other way to make one.
struct Pipelines {
    plain: wgpu::RenderPipeline,
    /** Halves a picture, or blurs one along a line. */
    step: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    clear: wgpu::RenderPipeline,
    /** Over what's there, and adding up with it. */
    pose: [wgpu::RenderPipeline; 2],
}
impl Pipelines {
    /// What's bound is for those draws, which are of a single quad each and go on a sheet that's then thrown away.
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layouts: [&wgpu::BindGroupLayout; 2],
        binds: [&wgpu::BindGroup; 2],
        quads: &wgpu::Buffer,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shader.wgsl"), include_str!("glass.wgsl")).into()),
        });
        let sheet = Gpu::texture(device, (2, 2), format).create_view(&Default::default());
        // Something that all of them would show.
        let quad = Quad {
            rect: [0.0, 0.0, 2.0, 2.0],
            color: [1.0, 0.0, 0.0, 1.0],
            shape: [1.0, 1.0, 0.0, 0.0],
            bounds: [0.0, 0.0, 2.0, 2.0],
            ..bytemuck::Zeroable::zeroed()
        };
        queue.write_buffer(quads, 0, bytemuck::bytes_of(&quad));
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = Gpu::pass(&mut encoder, &sheet, true);
        pass.set_vertex_buffer(0, quads.slice(..));
        for (i, bind) in binds.into_iter().enumerate() {
            pass.set_bind_group(i as u32, bind, &[])
        }
        let mut make = |laid: &[_], vs, fs, blend| {
            let pipeline = Gpu::pipeline(device, &shader, laid, [vs, fs], format, blend, cache);
            pass.set_pipeline(&pipeline);
            pass.draw(0..4, 0..1);
            pipeline
        };
        let blend = |src_factor, dst_factor| {
            let c = wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            Some(wgpu::BlendState { color: c, alpha: c })
        };
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let keep = blend(wgpu::BlendFactor::Zero, wgpu::BlendFactor::SrcAlpha);
        let add = blend(wgpu::BlendFactor::One, wgpu::BlendFactor::One);
        let both = layouts.map(Some);
        let most = &both[..1];
        let all = Pipelines {
            plain: make(most, "vs", "fs", over),
            step: make(most, "vs_step", "fs_step", None),
            glass: make(&both, "vs", "fs_glass", over),
            mask: make(most, "vs", "fs_mask", keep),
            clear: make(most, "vs", "fs", None),
            pose: [over, add].map(|blend| make(most, "vs_pose", "fs_pose", blend)),
        };
        drop(pass);
        queue.submit([encoder.finish()]);
        all
    }
}
struct Sheet {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    used: bool,
    /** Whether what comes next can draw over it. */
    free: bool,
    /** The last frame it was. */
    last: u32,
}

/// A picture that's drawn on, frame after frame. A [`Gpu`] has one of its own, and can draw on others.
#[derive(Default)]
pub struct Canvas {
    pub target: Option<wgpu::Texture>,
    sheets: Vec<Sheet>,
}

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Pipelines,
    /// This frame's shapes that run together, three to each, and where glass finds them.
    drops: Vec<[f32; 4]>,
    given: (wgpu::Buffer, wgpu::BindGroup),
    given_as: wgpu::BindGroupLayout,
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    screen: wgpu::Buffer,
    /// The part of the picture that the last frame changed: its corner, how wide it is and how high.
    pub(crate) touched: Option<[u32; 4]>,
    /// How large the picture is that this last said.
    size: (u32, u32),
    atlas: wgpu::Texture,
    /// Glyphs with colours of their own.
    colors: wgpu::Texture,
    ramps: wgpu::Texture,
    gradients: Vec<Gradient>,
    sheets: Vec<Sheet>,
    quads: wgpu::Buffer,
    format: wgpu::TextureFormat,
    pub target: Option<wgpu::Texture>,
    masks: BTreeMap<Mask, Spot>,
    /// What had no room for something.
    full: Option<Full>,
    shelf: (u32, u32, u32),
    color_shelf: (u32, u32, u32),
    sampler: wgpu::Sampler,
    /// Pictures, each a texture of its own.
    pictures: BTreeMap<u32, (wgpu::TextureView, wgpu::BindGroup)>,
    /// Which frame this is.
    now: u32,
    /// What's to be sent all at once, for someone who asked for that.
    pub(crate) held: Option<Vec<wgpu::CommandBuffer>>,
    /// Regions and quads drawn last frame, for tests.
    pub stats: (usize, usize),
    /// Whether what scrolls goes by parts of a pixel too, to compare what has scrolled there some other way.
    #[cfg(feature = "headless")]
    pub(crate) exact: bool,
}

impl Gpu {
    /// `cache` has what was compiled before, where that can be kept. Browsers see to it themselves.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let part = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                part(
                    0,
                    both,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                part(1, both, picture),
                part(2, both, picture),
                part(3, both, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                part(4, both, picture),
            ],
        });
        let given_as = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[part(
                0,
                wgpu::ShaderStages::FRAGMENT,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )],
        });
        let given = Self::given(&device, &given_as, 1);
        let screen = Self::uniform(&device);
        let atlas = Self::texture(&device, (ATLAS, ATLAS), wgpu::TextureFormat::R8Unorm);
        // Only grows once there's an emoji to put in it.
        let colors = Self::texture(&device, (1, 1), wgpu::TextureFormat::Rgba8Unorm);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let ramps = Self::texture(&device, (STEPS, RAMPS), wgpu::TextureFormat::Rgba8Unorm);
        let bind = Self::bind(
            &device,
            &layout,
            &screen,
            &atlas,
            &colors.create_view(&Default::default()),
            &sampler,
            &ramps,
        );
        let quads = Self::buffer(&device, QUADS);
        queue.write_buffer(&screen, 0, bytemuck::cast_slice(&[2.0f32, 2.0, 0.0, 0.0]));
        let pipelines = Pipelines::new(
            &device,
            &queue,
            [&layout, &given_as],
            [&bind, &given.1],
            &quads,
            format,
            cache,
        );
        Gpu {
            touched: None,
            device,
            queue,
            pipelines,
            drops: Vec::new(),
            given,
            given_as,
            layout,
            bind,
            screen,
            size: (0, 0),
            atlas,
            colors,
            ramps,
            gradients: Vec::new(),
            full: None,
            sheets: Vec::new(),
            quads,
            format,
            target: None,
            masks: BTreeMap::new(),
            shelf: SHELF,
            color_shelf: SHELF,
            sampler,
            pictures: BTreeMap::new(),
            now: 0,
            held: None,
            stats: (0, 0),
            #[cfg(feature = "headless")]
            exact: false,
        }
    }
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }
    /// From now on what's drawn doesn't show in any texture until `let_go`, and then all of it does at once. Another thread can go on
    /// showing them until then.
    #[cfg(any(target_os = "linux", feature = "headless"))]
    pub(crate) fn hold(&mut self) {
        self.held = Some(Vec::new())
    }
    #[cfg(any(target_os = "linux", feature = "headless"))]
    pub(crate) fn let_go(&mut self) {
        self.queue.submit(self.held.iter_mut().flat_map(|h| h.drain(..)));
    }
    fn send(&mut self, what: wgpu::CommandBuffer) {
        match &mut self.held {
            Some(held) => held.push(what),
            None => {
                self.queue.submit([what]);
            }
        }
    }
    /// Has what's sent from here on find this in there, and what was before it still what was in there then.
    fn write(&mut self, to: &wgpu::Buffer, what: &[u8]) {
        if self.held.is_none() {
            return self.queue.write_buffer(to, 0, what);
        }
        let from = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: what.len() as u64,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Nothing else has this one, so it can be filled at any time.
        self.queue.write_buffer(&from, 0, what);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&from, 0, to, 0, what.len() as u64);
        self.send(encoder.finish())
    }

    fn pipeline(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        binds: &[Option<&wgpu::BindGroupLayout>],
        [vs, fs]: [&str; 2],
        format: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
        cache: Option<&wgpu::PipelineCache>,
    ) -> wgpu::RenderPipeline {
        let attributes: Vec<_> = (0..8)
            .map(|i| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: i * 16,
                shader_location: i as u32,
            })
            .collect();
        let laid = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: binds,
            ..Default::default()
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&laid),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vs),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache,
        })
    }
    /// Starts drawing on something: on what it already has, unless that's to be cleared first.
    fn pass(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, clear: bool) -> wgpu::RenderPass<'static> {
        encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime()
    }
    /// Room for that many shapes of glass, or a few more.
    fn given(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, many: usize) -> (wgpu::Buffer, wgpu::BindGroup) {
        let drops = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (many as u64 * 16).next_multiple_of(48 * 16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: drops.as_entire_binding(),
            }],
        });
        (drops, bind)
    }

    fn texture(device: &wgpu::Device, (width, height): (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            // Browsers copy pictures in by drawing them.
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                // Small ones move to another once theirs is full.
                | wgpu::TextureUsages::COPY_SRC
                | if format == wgpu::TextureFormat::R8Unorm {
                    wgpu::TextureUsages::empty()
                } else {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                },
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }
    fn uniform(device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    fn bind(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        screen: &wgpu::Buffer,
        atlas: &wgpu::Texture,
        colors: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        ramps: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: screen.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(colors),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&ramps.create_view(&Default::default())),
                },
            ],
        })
    }
    fn binding(&self, colors: &wgpu::TextureView) -> wgpu::BindGroup {
        Self::bind(
            &self.device,
            &self.layout,
            &self.screen,
            &self.atlas,
            colors,
            &self.sampler,
            &self.ramps,
        )
    }
    fn rebind(&mut self) {
        self.bind = self.binding(&self.colors.create_view(&Default::default()))
    }
    /// Makes room in what ran full, by letting go of what was used longest ago. If even that wasn't enough for one frame it gets twice
    /// as large, until it can't. What stays is moved rather than drawn again, which would hold up the frame.
    fn make_room(&mut self, what: Full, larger: bool) -> bool {
        let most = self.device.limits().max_texture_dimension_2d;
        let old = match what {
            Full::Atlas => &self.atlas,
            Full::Colors => &self.colors,
            Full::Ramps => &self.ramps,
        }
        .clone();
        let by = if larger { 2 } else { 1 };
        if old.height() * by > most {
            return false;
        }
        let width = if what == Full::Ramps { STEPS } else { old.width() * by };
        let new = Self::texture(&self.device, (width, old.height() * by), old.format());
        match what {
            Full::Ramps => {
                self.gradients.clear();
                self.ramps = new
            }
            Full::Atlas => {
                self.shelf = self.move_spots(false, &old, &new);
                self.atlas = new
            }
            Full::Colors => {
                self.color_shelf = self.move_spots(true, &old, &new);
                self.colors = new
            }
        }
        // These were made with the old one.
        self.rebind();
        for i in 0..self.sheets.len() {
            self.sheets[i].bind = self.binding(&self.sheets[i].view)
        }
        let mut pictures = core::mem::take(&mut self.pictures);
        for (view, bind) in pictures.values_mut() {
            *bind = self.binding(view)
        }
        self.pictures = pictures;
        true
    }
    /// Takes the latest over from one atlas to the next, until that's half full, and forgets the rest. Says where there's room after them.
    fn move_spots(&mut self, colored: bool, old: &wgpu::Texture, new: &wgpu::Texture) -> (u32, u32, u32) {
        let mut spots: Vec<_> = self
            .masks
            .iter_mut()
            .filter(|(_, s)| s.colored == colored && s.w > 0)
            .collect();
        spots.sort_by_key(|(_, s)| core::cmp::Reverse(s.seen));
        let mut left = new.width() * new.height() / 2;
        let stay = spots
            .iter()
            .take_while(|(_, s)| {
                let takes = (s.w + 1) * (s.h + 1);
                left.checked_sub(takes).inspect(|l| left = *l).is_some()
            })
            .count();
        let mut gone: Vec<Mask> = spots.drain(stay..).map(|(k, _)| k.clone()).collect();
        // Next to others as tall, they take the least room.
        spots.sort_by_key(|(_, s)| core::cmp::Reverse(s.h));
        let (mut shelf, mut encoder) = (SHELF, self.device.create_command_encoder(&Default::default()));
        for (k, s) in spots {
            let Some((x, y)) = on_shelf(&mut shelf, new.width(), s.w, s.h) else {
                gone.push(k.clone());
                continue;
            };
            let at = |texture, x, y| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            };
            let size = wgpu::Extent3d {
                width: s.w,
                height: s.h,
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(at(old, s.x, s.y), at(new, x, y), size);
            (s.x, s.y) = (x, y)
        }
        self.queue.submit([encoder.finish()]);
        for k in gone {
            self.masks.remove(&k);
        }
        shelf
    }
    /// A texture to draw on during this frame, by number. They're kept for the next one.
    fn sheet(&mut self, w: u32, h: u32) -> usize {
        if let Some(i) = self
            .sheets
            .iter()
            .position(|s| (!s.used || s.free) && (s.texture.width(), s.texture.height()) == (w, h))
        {
            let s = &mut self.sheets[i];
            (s.used, s.free, s.last) = (true, false, self.now);
            return i;
        }
        let texture = Self::texture(&self.device, (w, h), self.format);
        let view = texture.create_view(&Default::default());
        self.sheets.push(Sheet {
            bind: self.binding(&view),
            texture,
            view,
            used: true,
            free: false,
            last: self.now,
        });
        self.sheets.len() - 1
    }
    /// The row a gradient's colours are in. `None` if there are too many.
    fn ramp(&mut self, g: &Gradient) -> Option<usize> {
        if let Some(i) = self.gradients.iter().position(|o| o.stops == g.stops) {
            return Some(i);
        }
        let i = self.gradients.len();
        if i == self.ramps.height() as usize {
            self.full = Some(Full::Ramps);
            return None;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.ramps,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: i as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            g.ramp(STEPS as usize).as_flattened(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(STEPS * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: STEPS,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.gradients.push(g.clone());
        Some(i)
    }
    /// Blurs what's in `area` as much as a haze over `rect` does at each point. That's a few quads one over the other if it's more
    /// at one end: twice as much in each as in the last, and each only where it's about right. They're all in the same steps.
    fn haze(&mut self, all: &mut Blurs, area: [u32; 4], rect: [f32; 4], haze: Haze, scale: f32) -> Vec<Quad> {
        let most = haze.most() * scale;
        if haze.from == haze.to {
            return alloc::vec![self.blur(all, area, most)];
        }
        // Where it starts and how much more there is with each pixel.
        let (from, slope) = line(haze.degrees, rect);
        let more = (haze.to - haze.from) * scale;
        let [mut x, mut y] = from;
        // From wherever it would be none.
        let k = slope[0] * slope[0] + slope[1] * slope[1];
        (x, y) = (
            x - slope[0] * haze.from * scale / (more * k),
            y - slope[1] * haze.from * scale / (more * k),
        );
        let along = [x, y, slope[0] * more, slope[1] * more];
        let levels: Vec<f32> = [8.0, 4.0, 2.0, 1.0]
            .iter()
            .map(|by| most / by)
            .filter(|s| *s >= 0.4)
            .collect();
        levels
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let below = if i > 0 { levels[i - 1] } else { 0.0 };
                let above = levels.get(i + 1).copied().unwrap_or(f32::MAX);
                let mut q = self.blur(all, area, *s);
                (q.more, q.color) = (along, [below, *s, above, 1.0]);
                q
            })
            .collect()
    }
    /// Blurs what's in `area`, in device pixels, and returns a quad that shows it there. It's shrunk until the blur is a
    /// few pixels wide, which is then cheap however wide it was.
    fn blur(&mut self, all: &mut Blurs, area: [u32; 4], sigma: f32) -> Quad {
        let mut halvings = libm::ceilf(libm::log2f(sigma / 2.5)).clamp(0.0, 8.0) as u32;
        // Lined up the same way wherever the area starts, or what's in it would shimmer as it moves.
        let cell = 1 << halvings;
        let (x, y) = (area[0] / cell * cell, area[1] / cell * cell);
        let (mut w, mut h) = (
            (area[0] + area[2] - x).next_multiple_of(cell),
            (area[1] + area[3] - y).next_multiple_of(cell),
        );
        // Where it is in the step before, and what of that counts: nothing outside the area, as it may not have been drawn.
        let mut at = [x as f32, y as f32];
        let mut inside = [area[0], area[1], area[0] + area[2], area[1] + area[3]].map(|v| v as f32);
        let mut n = 0;
        let mut step = |gpu: &mut Self, w: u32, h: u32, by: u32, extra: [f32; 4]| {
            let ([x, y], [sw, sh]) = gpu.place(all, n, w, h);
            // One pixel more all around, as what shows it looks between pixels.
            let k = by as f32;
            all.steps[n].quads.push(Quad {
                rect: [x - 1.0, y - 1.0, w as f32 + 2.0, h as f32 + 2.0],
                uv: [at[0] - k, at[1] - k, k, k],
                color: [0.0; 4],
                clip: [0.0; 4],
                shape: [sw, sh, 0.0, 0.0],
                bounds: inside,
                extra,
                more: [0.0; 4],
            });
            (at, inside) = ([x, y], [x, y, x + w as f32, y + h as f32]);
            n += 1;
        };
        while halvings > 0 {
            let by = if halvings > 1 { 4 } else { 2 };
            (w, h, halvings) = (w / by, h / by, halvings - by / 2);
            step(self, w, h, by, [0.0; 4]);
        }
        let sigma = sigma / cell as f32;
        step(self, w, h, 1, [1.0, 0.0, sigma, 0.0]);
        step(self, w, h, 1, [0.0, 1.0, sigma, 0.0]);
        let last = all.steps[n - 1].sheet;
        let size = &self.sheets[last].texture;
        let (tw, th, cell, area) = (
            size.width() as f32,
            size.height() as f32,
            cell as f32,
            area.map(|v| v as f32),
        );
        let uv = [
            (at[0] + (area[0] - x as f32) / cell) / tw,
            (at[1] + (area[1] - y as f32) / cell) / th,
            area[2] / cell / tw,
            area[3] / cell / th,
        ];
        Quad {
            rect: area,
            uv,
            color: [1.0; 4],
            clip: area,
            shape: [0.0, 0.0, 0.0, 2.0],
            bounds: [area[0], area[1], area[0] + area[2], area[1] + area[3]],
            extra: [0.0, 0.0, (SHEETS + last as u32) as f32, 0.0],
            more: [0.0; 4],
        }
    }
    /// Room for something on the `n`th sheet of some blurs, and how large that is. There's a pixel to spare around it.
    fn place(&mut self, all: &mut Blurs, n: usize, w: u32, h: u32) -> ([f32; 2], [f32; 2]) {
        let (w, h) = (w + 2, h + 2);
        if n == all.steps.len() {
            // Sizes that come up again, as they're kept from one frame to the next. Whatever comes after may be put there too.
            let most = self.device.limits().max_texture_dimension_2d;
            let size = |v: u32, least: u32| v.next_multiple_of(256).max(least).min(most.max(v));
            let sheet = self.sheet(size(w, 512), size(h, 256));
            all.steps.push(Step {
                quads: Vec::new(),
                sheet,
                shelf: (0, 0, 0),
            });
        }
        let s = &mut all.steps[n];
        let t = &self.sheets[s.sheet].texture;
        let (mut x, mut y, mut tall) = s.shelf;
        if x + w > t.width() {
            (x, y, tall) = (0, y + tall, 0)
        }
        s.shelf = (x + w, y, tall.max(h));
        ([x as f32 + 1.0, y as f32 + 1.0], [t.width() as f32, t.height() as f32])
    }
    /// Whether there's room for one more of these on every sheet, or a first one.
    fn has_room(&self, all: &Blurs, area: [u32; 4], sigma: f32) -> bool {
        let by = if sigma > 5.0 {
            4
        } else if sigma > 2.5 {
            2
        } else {
            1
        };
        all.steps.iter().all(|s| {
            let t = &self.sheets[s.sheet].texture;
            // The first step is the largest. Lining it up can add a cell or two.
            let (w, h) = (area[2] / by + 72, area[3] / by + 72);
            let (x, y, tall) = s.shelf;
            (x + w <= t.width() && y + h.max(tall) <= t.height()) || (w <= t.width() && y + tall + h <= t.height())
        })
    }
    fn buffer(device: &wgpu::Device, quads: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (quads * size_of::<Quad>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Finds a mask in its atlas, drawing it there first if needed. `None` means the atlas is full.
    fn spot(&mut self, key: Mask, make: impl FnOnce() -> Option<Picture>) -> Option<Spot> {
        if let Some(s) = self.masks.get_mut(&key) {
            s.seen = self.now;
            return Some(*s);
        }
        let Some(Picture { mask: m, colored, deep }) = make() else {
            let s = Spot {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                left: 0,
                top: 0,
                colored: false,
                deep: 0.0,
                seen: self.now,
            };
            self.masks.insert(key, s);
            return Some(s);
        };
        if colored && self.colors.width() == 1 {
            self.colors = Self::texture(&self.device, (COLORS, COLORS), wgpu::TextureFormat::Rgba8Unorm);
            self.rebind();
        }
        let (atlas, shelf, size, bytes) = if colored {
            (&self.colors, &mut self.color_shelf, self.colors.width(), 4)
        } else {
            (&self.atlas, &mut self.shelf, self.atlas.width(), 1)
        };
        let Some((x, y)) = on_shelf(shelf, size, m.w, m.h) else {
            self.full = Some(if colored { Full::Colors } else { Full::Atlas });
            return None;
        };
        if m.w > 0 && m.h > 0 {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &m.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(m.w * bytes),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: m.w,
                    height: m.h,
                    depth_or_array_layers: 1,
                },
            );
        }
        let s = Spot {
            x,
            y,
            w: m.w,
            h: m.h,
            left: m.left,
            top: m.top,
            colored,
            deep,
            seen: self.now,
        };
        self.masks.insert(key, s);
        Some(s)
    }

    /// Finds a picture's texture, copying it over the first time.
    fn picture(&mut self, ix: usize, room: (f32, f32)) -> Option<u32> {
        let (id, p) = image::print(ix, room)?;
        if self.pictures.contains_key(&id) {
            return Some(id);
        }
        let view = self.copy(&p).create_view(&Default::default());
        let bind = self.binding(&view);
        self.pictures.insert(id, (view, bind));
        Some(id)
    }
    /// Browsers have a shader of their own for this, so `web.rs` does it once at the start to have that compiled too.
    pub(crate) fn copy(&self, p: &Pixels) -> wgpu::Texture {
        let texture = Self::texture(&self.device, (p.w, p.h), wgpu::TextureFormat::Rgba8Unorm);
        match &p.data {
            Data::Bytes(b) => self.queue.write_texture(
                texture.as_image_copy(),
                b,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(p.w * 4),
                    rows_per_image: None,
                },
                texture.size(),
            ),
            #[cfg(target_family = "wasm")]
            Data::Bitmap(b) => self.queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo {
                    source: wgpu::ExternalImageSource::ImageBitmap(b.clone()),
                    origin: wgpu::Origin2d::ZERO,
                    flip_y: false,
                },
                texture
                    .as_image_copy()
                    .to_tagged(wgpu::PredefinedColorSpace::Srgb, true),
                texture.size(),
            ),
            #[cfg(target_family = "wasm")]
            Data::There => {}
        }
        texture
    }

    /// Where a gradient starts in a box and how much further along each pixel is, or its middle and how far it reaches.
    /// Then its row, below zero for the second.
    fn line(&mut self, colors: &Gradient, [x, y, w, h]: [f32; 4]) -> Option<([f32; 4], f32)> {
        let row = self.ramp(colors)? as f32 + 1.0;
        Some(match colors.shape {
            Shape::Linear(degrees) => {
                let (a, b) = line(degrees, [x, y, w, h]);
                ([a[0], a[1], b[0], b[1]], row)
            }
            Shape::Radial(cx, cy) => (
                [
                    x + w * cx,
                    y + h * cy,
                    1.0 / (w * cx.max(1.0 - cx)).max(1.0),
                    1.0 / (h * cy.max(1.0 - cy)).max(1.0),
                ],
                -row,
            ),
        })
    }
    /// What text and icons are filled with: a colour, and the line and row of a gradient if it's one.
    fn ink(&mut self, p: &Paint, paint: impl Fn(Color) -> [f32; 4], at: [f32; 4]) -> Option<([f32; 4], [f32; 4], f32)> {
        Some(match p {
            Paint::Flat(c) => (paint(*c), [0.0; 4], 0.0),
            Paint::Gradient(g) => {
                let (line, row) = self.line(g, at)?;
                (paint(Color::rgb(0)), line, row)
            }
        })
    }
    /// A letter in the atlas, `sub` quarters of a pixel along. It's never turned there, as that would be another for each frame that turns it.
    fn glyph(&mut self, g: &Placed, size: f32, sub: u8, part: Part) -> Option<Spot> {
        let key = Mask::Glyph {
            font: g.font,
            make: g.make,
            id: g.id,
            size: size.to_bits(),
            sub,
            part: match part {
                Part::Fill => 0,
                Part::Stroke(w) => w.to_bits(),
                Part::Field => u32::MAX,
            },
        };
        self.spot(key, || {
            text::draw(&Placed { turn: 0.0, ..*g }, size, (sub as f32 / 4.0, 0.0), part)
        })
    }

    /// Turns one element's items into device-pixel quads. False if something ran `full`.
    fn encode(&mut self, c: &Cmd, scale: f32, behind: &[Quad], out: &mut Vec<Quad>) -> bool {
        let snap = |v: f32| snap(v, scale);
        let clip = c.clip;
        let mut base = Quad {
            rect: [0.0; 4],
            uv: [0.0; 4],
            color: [0.0; 4],
            clip: [
                snap(clip.shape.x),
                snap(clip.shape.y),
                snap(clip.shape.right()) - snap(clip.shape.x),
                snap(clip.shape.bottom()) - snap(clip.shape.y),
            ],
            shape: [0.0; 4],
            bounds: [
                snap(clip.rect.x),
                snap(clip.rect.y),
                snap(clip.rect.right()),
                snap(clip.rect.bottom()),
            ],
            extra: [cut(&clip, scale), 0.0, 0.0, 0.0],
            more: [0.0; 4],
        };
        let paint = |c_: Color| [c_.r, c_.g, c_.b, c_.a * c.opacity];
        // The part of what was blurred that's right behind something.
        let part = |b: &Quad, [x, y, w, h]: [f32; 4]| {
            let k = [b.uv[2] / b.rect[2], b.uv[3] / b.rect[3]];
            [
                b.uv[0] + (x - b.rect[0]) * k[0],
                b.uv[1] + (y - b.rect[1]) * k[1],
                w * k[0],
                h * k[1],
            ]
        };
        for item in c.items.iter() {
            match item {
                Item::Clip(rect) => {
                    let r = rect.at(c.x, c.y).intersect(clip.rect);
                    base.bounds = [snap(r.x), snap(r.y), snap(r.right()), snap(r.bottom())];
                }
                Item::Box { color, .. } if color.a <= 0.0 => {}
                Item::Box {
                    rect,
                    r,
                    color,
                    stroke,
                    blur,
                    smooth,
                } => {
                    let q = rect.at(c.x, c.y);
                    // Edges land on whole pixels, so boxes that touch never show a seam.
                    let (x, y, right, bottom) = if *blur > 0.0 {
                        (q.x * scale, q.y * scale, q.right() * scale, q.bottom() * scale)
                    } else {
                        (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()))
                    };
                    let (w, h) = (right - x, bottom - y);
                    let (x, y, w, h) = if *blur > 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
                        (x, y, w, h)
                    } else {
                        thin([x, y, w, h], base.bounds)
                    };
                    let line = if *stroke > 0.0 {
                        libm::roundf(stroke * scale).max(1.0)
                    } else {
                        0.0
                    };
                    let (r, n) = corner(r * scale, *smooth, w, h);
                    out.push(Quad {
                        rect: [x, y, w, h],
                        color: paint(*color),
                        shape: [r, line, blur * scale, n],
                        ..base
                    })
                }
                Item::Gradient {
                    rect,
                    r,
                    colors,
                    stroke,
                    smooth,
                } => {
                    let q = rect.at(c.x, c.y);
                    let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                    let (x, y, w, h) = if rect.w <= 0.0 || rect.h <= 0.0 {
                        (x, y, right - x, bottom - y)
                    } else {
                        thin([x, y, right - x, bottom - y], base.bounds)
                    };
                    let Some((line, row)) = self.line(colors, [x, y, w, h]) else {
                        return false;
                    };
                    let (r, n) = corner(r * scale, *smooth, w, h);
                    out.push(Quad {
                        rect: [x, y, w, h],
                        uv: line,
                        color: [1.0, 1.0, 1.0, c.opacity],
                        shape: [
                            r,
                            if *stroke > 0.0 {
                                libm::roundf(stroke * scale).max(1.0)
                            } else {
                                0.0
                            },
                            0.0,
                            n,
                        ],
                        extra: [base.extra[0], 0.0, 0.0, row],
                        ..base
                    })
                }
                Item::Arc {
                    rect,
                    line,
                    from,
                    sweep,
                    color,
                } => {
                    let q = rect.at(c.x, c.y);
                    let (from, sweep) = if *sweep < 0.0 {
                        (from + sweep, -sweep)
                    } else {
                        (*from, *sweep)
                    };
                    let rect = [q.x * scale, q.y * scale, q.w * scale, q.h * scale];
                    let Some((color, more, row)) = self.ink(color, paint, rect) else {
                        return false;
                    };
                    if sweep > 0.0 {
                        out.push(Quad {
                            rect,
                            uv: [from, sweep, 0.0, 0.0],
                            color,
                            shape: [0.0, (line * scale).max(1.0), 0.0, 2.0],
                            extra: [base.extra[0], -1.0, 0.0, row],
                            more,
                            ..base
                        })
                    }
                }
                Item::Backdrop {
                    rect,
                    glass,
                    letters: Some(text),
                    ..
                } => {
                    if let Some(&b) = behind.first() {
                        let mut fits = true;
                        text.glyphs(|g| {
                            if !fits {
                                return;
                            }
                            let size = g.size * scale;
                            // Smooth enough to draw larger than it was made.
                            let made = libm::ceilf(size.min(192.0) / 16.0) * 16.0;
                            let Some(s) = self.glyph(&g, made, 0, Part::Field) else {
                                fits = false;
                                return;
                            };
                            if s.w == 0 {
                                return;
                            }
                            let (by, w, h) = (size / made, s.w as f32 / 4.0, s.h as f32);
                            let (x, y) = (
                                (c.x + rect.x + g.x) * scale + s.left as f32 * by,
                                (c.y + rect.y + g.y) * scale + s.top as f32 * by,
                            );
                            let rect = [x, y, w * by, h * by];
                            out.push(Quad {
                                rect,
                                uv: part(&b, rect),
                                color: [scale, 1.0, 1.0, c.opacity],
                                shape: [s.deep * by, glass * scale, 0.0, 2.0],
                                extra: [base.extra[0], 0.0, b.extra[2], 0.0],
                                more: [s.x as f32, s.y as f32, w, h],
                                ..base
                            })
                        });
                        if !fits {
                            return false;
                        }
                    }
                }
                Item::Backdrop {
                    rect, r, glass, smooth, ..
                } => {
                    let q = rect.at(c.x, c.y);
                    let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                    let (w, h) = (right - x, bottom - y);
                    let (r, n) = corner(r * scale, *smooth, w, h);
                    for b in behind {
                        let color = if *glass > 0.0 {
                            [scale, 1.0, 1.0, c.opacity]
                        } else {
                            [b.color[0], b.color[1], b.color[2], c.opacity]
                        };
                        out.push(Quad {
                            rect: [x, y, w, h],
                            uv: part(b, [x, y, w, h]),
                            color,
                            shape: [r, glass * scale, 0.0, n],
                            extra: [base.extra[0], 0.0, b.extra[2], 0.0],
                            more: b.more,
                            ..base
                        })
                    }
                }
                Item::Fused {
                    shapes,
                    by,
                    glass,
                    shadow,
                    ..
                } => {
                    if let Some(&b) = behind.first() {
                        let mut push = |dy: f32, larger: f32, spread: f32, color: Color, own: Quad| {
                            let first = self.drops.len() / 3;
                            let mut all: Option<Rect> = None;
                            for d in shapes {
                                let q = d.rect.grow(larger.max(-d.rect.w.min(d.rect.h) / 4.0)).at(c.x, c.y + dy);
                                // On whole pixels like any box would be, or they'd shift on being drawn as one.
                                let (x, y, right, bottom) = if spread > 0.0 {
                                    (q.x * scale, q.y * scale, q.right() * scale, q.bottom() * scale)
                                } else {
                                    (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()))
                                };
                                let q = Rect::new(x, y, right - x, bottom - y);
                                let (r, n) = corner((d.r + larger).max(0.0) * scale, d.smooth, q.w, q.h);
                                self.drops.extend([
                                    [q.x, q.y, q.w, q.h],
                                    [r, n, q.w.min(q.h) / 2.0, 0.0],
                                    [d.color.r, d.color.g, d.color.b, d.color.a],
                                ]);
                                all = Some(all.map_or(q, |a| a.union(q)));
                            }
                            let q = all.expect("there are letters in it");
                            let rect = [q.x, q.y, q.w, q.h];
                            out.push(Quad {
                                rect,
                                color: paint(color),
                                shape: [0.0, 0.0, spread * scale, 2.0],
                                more: [first as f32, shapes.len() as f32, 0.0, -by * scale],
                                ..own
                            });
                        };
                        if let Some((depth, color)) = shadow {
                            for (dy, spread, a, larger) in shadows(*depth, false) {
                                push(
                                    dy,
                                    larger,
                                    spread,
                                    color.alpha(a),
                                    Quad {
                                        extra: [base.extra[0], 0.0, 0.0, 0.0],
                                        ..base
                                    },
                                )
                            }
                        }
                        push(
                            0.0,
                            0.0,
                            0.0,
                            Color::rgb(0),
                            Quad {
                                extra: [base.extra[0], 0.0, b.extra[2], 0.0],
                                ..base
                            },
                        );
                        let glassy = out.last_mut().expect("it was just put there");
                        (glassy.uv, glassy.color, glassy.shape[1]) =
                            (part(&b, glassy.rect), [scale, 1.0, 1.0, c.opacity], glass * scale);
                    }
                }
                Item::Text {
                    text,
                    x,
                    y,
                    color: ink,
                    stroke,
                    inks,
                } => {
                    let Some((color, line, ramp)) = self.ink(
                        ink,
                        paint,
                        [snap(c.x + x), snap(c.y + y), text.width() * scale, text.height * scale],
                    ) else {
                        return false;
                    };
                    // Only lines in sight: the rest of a long text costs nothing.
                    let top = c.clip.rect.y - c.y - y;
                    let mut fits = true;
                    text.glyphs_in(top..top + c.clip.rect.h, |g| {
                        let color = inks
                            .partition_point(|i| i.0 <= g.at)
                            .checked_sub(1)
                            .map_or(color, |i| paint(inks[i].1));
                        if !fits {
                            return;
                        }
                        // Drawn twice as large if it's turned, so that each pixel is the average of four.
                        let k = if g.turn == 0.0 { 1.0 } else { 2.0 };
                        // Others stand on whole pixels, and on quarters along the line.
                        let along = snap((c.x + x + g.x) * 4.0) as i32;
                        let part = if *stroke > 0.0 {
                            Part::Stroke(stroke * scale * k)
                        } else {
                            Part::Fill
                        };
                        let sub = if g.turn == 0.0 { along.rem_euclid(4) as u8 } else { 0 };
                        let Some(s) = self.glyph(&g, g.size * scale * k, sub, part) else {
                            fits = false;
                            return;
                        };
                        if s.w > 0 {
                            let q = if g.turn == 0.0 {
                                let (x, y) = (along.div_euclid(4) + s.left, snap(c.y + y + g.y) as i32 + s.top);
                                s.quad(x as f32, y as f32, color, base)
                            } else {
                                s.turned((c.x + x + g.x) * scale, (c.y + y + g.y) * scale, g.turn, k, color, base)
                            };
                            out.push(Quad {
                                extra: [q.extra[0], q.extra[1], 0.0, if s.colored { 0.0 } else { ramp }],
                                more: line,
                                ..q
                            })
                        }
                    });
                    if !fits {
                        return false;
                    }
                }
                Item::Image {
                    ix,
                    rect,
                    crop,
                    fit,
                    pixelated,
                    r,
                    smooth,
                    ..
                } => {
                    if let Some(id) = self.picture(*ix, image::room(rect, crop, scale)) {
                        let q = rect.at(c.x, c.y);
                        let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                        let (w, h) = (right - x, bottom - y);
                        let (r, n) = corner(r * scale, *smooth, w, h);
                        // Tiles are whole pixels, so that they're all alike.
                        let ([across, down], room) = (fit.repeats(), image::room(rect, crop, scale));
                        let shows = |on: bool, all: f32, one: f32, part: f32| {
                            if on { all / libm::roundf(one).max(1.0) } else { part }
                        };
                        out.push(Quad {
                            rect: [x, y, w, h],
                            uv: [
                                crop.x,
                                crop.y,
                                shows(across, w, room.0, crop.w),
                                shows(down, h, room.1, crop.h),
                            ],
                            color: [1.0, 1.0, 1.0, c.opacity],
                            shape: [r, 0.0, 0.0, n],
                            extra: [base.extra[0], 0.0, id as f32, 0.0],
                            more: [*pixelated as u8 as f32, 0.0, 0.0, 0.0],
                            ..base
                        })
                    }
                }
                Item::Icon {
                    path,
                    x,
                    y,
                    size,
                    stroke,
                    color,
                } => {
                    let px = size * scale;
                    let spot = self.spot(
                        Mask::Icon {
                            path: path.clone(),
                            size: px.to_bits(),
                            stroke: stroke.to_bits(),
                        },
                        || {
                            Some(Picture {
                                mask: Path::icon(path, px, *stroke)?,
                                colored: false,
                                deep: 0.0,
                            })
                        },
                    );
                    let Some(s) = spot else { return false };
                    let Some((color, line, ramp)) = self.ink(color, paint, [snap(c.x + x), snap(c.y + y), px, px])
                    else {
                        return false;
                    };
                    if s.w > 0 {
                        let q = s.quad(snap(c.x + x) + s.left as f32, snap(c.y + y) + s.top as f32, color, base);
                        out.push(Quad {
                            extra: [q.extra[0], 0.0, 0.0, ramp],
                            more: line,
                            ..q
                        })
                    }
                }
            }
        }
        true
    }
}

impl Spot {
    fn quad(&self, x: f32, y: f32, color: [f32; 4], base: Quad) -> Quad {
        let (w, h) = (self.w as f32, self.h as f32);
        Quad {
            rect: [x, y, w, h],
            uv: [self.x as f32, self.y as f32, w, h],
            color,
            extra: [base.extra[0], self.colored as u8 as f32, 0.0, 0.0],
            ..base
        }
    }
    /// One that's `k` times too large, turned around where its letter starts.
    fn turned(&self, x: f32, y: f32, turn: f32, k: f32, color: [f32; 4], base: Quad) -> Quad {
        let (sin, cos) = libm::sincosf(turn);
        // Half a pixel of the nothing around it too, which is what makes its edges smooth.
        let (left, top) = ((self.left as f32 - 0.5) / k, (self.top as f32 - 0.5) / k);
        let (w, h) = (self.w as f32 + 1.0, self.h as f32 + 1.0);
        Quad {
            rect: [x + left * cos - top * sin, y + left * sin + top * cos, w / k, h / k],
            uv: [self.x as f32 - 0.5, self.y as f32 - 0.5, w, h],
            shape: [cos, sin, 0.0, 0.0],
            ..self.quad(x, y, color, base)
        }
    }
}

impl Backend for Gpu {
    fn draw(&mut self, frame: &Drawn) {
        let scale = frame.real_pixels_because("this makes what shaders draw");
        let (width, height) = (
            libm::roundf(frame.window.w * scale).max(1.0) as u32,
            libm::roundf(frame.window.h * scale).max(1.0) as u32,
        );
        if self
            .target
            .as_ref()
            .is_none_or(|t| (t.width(), t.height()) != (width, height))
        {
            self.target = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }));
            // Most are as large as that.
            self.sheets.clear()
        }
        self.measure((width, height));
        self.now += 1;
        // Something that comes and goes would have them made again each time, so what wasn't used is kept, latest first, for as long as all of
        // that is no larger than the screen.
        self.sheets.sort_by_key(|s| core::cmp::Reverse(s.last));
        let mut spare = width as u64 * height as u64;
        self.sheets.retain(|s| {
            let size = s.texture.width() as u64 * s.texture.height() as u64;
            if !s.used && size <= spare {
                spare -= size;
                return true;
            }
            s.used
        });
        if let Some(m) = &frame.moved {
            self.shift(m, scale, (width, height))
        }
        if !self.pictures.is_empty() {
            let held = image::held();
            self.pictures.retain(|id, _| held.contains(id))
        }
        let (mut quads, mut ops) = (Vec::new(), Vec::new());
        let mut emptied = Vec::new();
        let mut last = false;
        loop {
            quads.clear();
            ops.clear();
            for s in &mut self.sheets {
                (s.used, s.free) = (false, false)
            }
            self.drops.clear();
            self.full = None;
            let fits = frame
                .damage
                .iter()
                .all(|d| self.region(frame, d, (width, height), &mut quads, &mut ops, last));
            let Some(what) = self.full.filter(|_| !fits && !last) else {
                break;
            };
            // Then there's only what this frame needs in it.
            last = !self.make_room(what, emptied.contains(&what));
            if last {
                crate::reactive::warn("something is too large to draw, or there's too much of it at once".into())
            }
            emptied.push(what);
        }
        // The steps of blurs go after what's drawn with them.
        let all = quads.len();
        for o in &ops {
            if let Op::Blur(b) = o {
                for s in &b.steps {
                    quads.extend(&s.quads)
                }
            }
        }
        if !self.drops.is_empty() {
            if self.given.0.size() < (self.drops.len() * 16) as u64 {
                self.given = Self::given(&self.device, &self.given_as, self.drops.len())
            }
            let drops = core::mem::take(&mut self.drops);
            self.write(&self.given.0.clone(), bytemuck::cast_slice(&drops));
            self.drops = drops
        }
        if self.quads.size() < (quads.len() * size_of::<Quad>()) as u64 {
            self.quads = Self::buffer(&self.device, quads.len().next_power_of_two())
        }
        self.write(&self.quads.clone(), bytemuck::cast_slice(&quads));
        self.stats = (ops.iter().filter(|o| matches!(o, Op::Region(_))).count(), quads.len());
        let done = self.run(&quads, all as u32, &ops);
        self.send(done)
    }
}

/// The most parts that are put over a picture at once.
#[cfg(any(target_os = "linux", feature = "headless"))]
const LAYERS: usize = 4;
/// What can go over something else.
#[cfg(any(target_os = "linux", feature = "headless"))]
pub(crate) enum Over<'a> {
    /// Part of a picture. That's where it is in there, and then where it's to go: its corner, how wide it is and how high.
    Part(&'a wgpu::Texture, [u32; 2], [u32; 4]),
    /// A scroll bar, cut off at what it's in.
    Bar {
        rect: Rect,
        color: Color,
        inside: Rect,
        scale: f32,
    },
}
#[cfg(any(target_os = "linux", feature = "headless"))]
impl<'a> Over<'a> {
    /// What goes over what's behind something that's scrolled apart, from the bottom up. `scale` is how many real pixels are in a unit.
    pub fn all(
        roll: &crate::roll::Roll,
        inside: &'a wgpu::Texture,
        front: Option<&'a wgpu::Texture>,
        scale: f32,
    ) -> Vec<Self> {
        let part = roll.part((inside.width(), inside.height()), scale as f64);
        let over = front.and_then(|f| Some((f, roll.front((f.width(), f.height()), scale)?)));
        let cut = roll.placed().map(|p| p.view);
        let bars = roll.bars().into_iter().zip(core::iter::repeat(cut));
        part.map(|(from, to)| Over::Part(inside, from, to))
            .into_iter()
            .chain(bars.filter_map(|((rect, color), inside)| {
                let inside = inside?;
                Some(Over::Bar {
                    rect,
                    color,
                    inside,
                    scale,
                })
            }))
            .chain(over.map(|(front, at)| Over::Part(front, [at[0], at[1]], at)))
            .collect()
    }
}
#[cfg(any(target_os = "linux", feature = "headless"))]
impl Over<'_> {
    fn picture(&self) -> Option<&wgpu::Texture> {
        match self {
            Over::Part(from, ..) => Some(from),
            Over::Bar { .. } => None,
        }
    }
    fn quad(&self) -> Quad {
        match self {
            Over::Part(from, [x, y], at) => {
                let ([w, h], at) = ([from.width() as f32, from.height() as f32], at.map(|v| v as f32));
                Quad {
                    rect: at,
                    uv: [*x as f32 / w, *y as f32 / h, at[2] / w, at[3] / h],
                    color: [1.0; 4],
                    clip: at,
                    shape: [0.0, 0.0, 0.0, 2.0],
                    bounds: [at[0], at[1], at[0] + at[2], at[1] + at[3]],
                    extra: [0.0, 0.0, SHEETS as f32, 0.0],
                    more: [0.0; 4],
                }
            }
            Over::Bar {
                rect,
                color,
                inside,
                scale,
            } => {
                let edges = |r: &Rect| [r.x, r.y, r.right(), r.bottom()].map(|v| snap(v, *scale));
                let ([x, y, right, bottom], bounds) = (edges(rect), edges(inside));
                let (w, h) = (right - x, bottom - y);
                let (r, n) = corner(rect.w.min(rect.h) / 2.0 * scale, 0.0, w, h);
                Quad {
                    rect: [x, y, w, h],
                    uv: [0.0; 4],
                    color: [color.r, color.g, color.b, color.a],
                    clip: [bounds[0], bounds[1], bounds[2] - bounds[0], bounds[3] - bounds[1]],
                    shape: [r, 0.0, 0.0, n],
                    bounds,
                    extra: [0.0; 4],
                    more: [0.0; 4],
                }
            }
        }
    }
}
/// Puts what has been drawn over something else.
#[cfg(any(target_os = "linux", feature = "headless"))]
pub(crate) struct Layers {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    screen: wgpu::Buffer,
    sampler: wgpu::Sampler,
    quads: wgpu::Buffer,
    /** In place of the letters and gradients, of which there are none. */
    none: wgpu::Texture,
}
#[cfg(any(target_os = "linux", feature = "headless"))]
impl Layers {
    /// From the bottom up. There can be `LAYERS` of them.
    pub fn put(&self, to: &wgpu::Texture, layers: &[Over]) {
        let size = [to.width() as f32, to.height() as f32, 0.0, 0.0];
        self.queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&size));
        let quads: Vec<Quad> = layers.iter().map(Over::quad).collect();
        self.queue.write_buffer(&self.quads, 0, bytemuck::cast_slice(&quads));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = Gpu::pass(&mut encoder, &to.create_view(&Default::default()), false);
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.quads.slice(..));
        for (i, layer) in layers.iter().enumerate() {
            let from = layer.picture().unwrap_or(&self.none);
            let bind = Gpu::bind(
                &self.device,
                &self.layout,
                &self.screen,
                &self.none,
                &from.create_view(&Default::default()),
                &self.sampler,
                &self.none,
            );
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..4, i as u32..i as u32 + 1)
        }
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}

impl Gpu {
    /// Draws on something else than what's on screen.
    pub fn draw_on(&mut self, canvas: &mut Canvas, frame: &Drawn) {
        self.touched = None;
        let swap = |g: &mut Self, c: &mut Canvas| {
            core::mem::swap(&mut g.target, &mut c.target);
            core::mem::swap(&mut g.sheets, &mut c.sheets)
        };
        if frame.damage.is_empty() && frame.moved.is_none() {
            return;
        }
        swap(self, canvas);
        self.draw(frame);
        swap(self, canvas)
    }
    /// What puts these over each other, which any thread can do.
    #[cfg(any(target_os = "linux", feature = "headless"))]
    pub(crate) fn layers(&self) -> Layers {
        Layers {
            device: self.device.clone(),
            queue: self.queue.clone(),
            pipeline: self.pipelines.plain.clone(),
            layout: self.layout.clone(),
            screen: Self::uniform(&self.device),
            sampler: self.sampler.clone(),
            quads: Self::buffer(&self.device, LAYERS),
            none: Self::texture(&self.device, (1, 1), wgpu::TextureFormat::Rgba8Unorm),
        }
    }
    /// How large what's drawn on is from now on.
    fn measure(&mut self, size: (u32, u32)) {
        if core::mem::replace(&mut self.size, size) != size {
            let size = [size.0 as f32, size.1 as f32, 0.0, 0.0];
            self.write(&self.screen.clone(), bytemuck::cast_slice(&size))
        }
    }
    fn touch(&mut self, [x, y, w, h]: [u32; 4]) {
        let [left, top, wide, high] = self.touched.unwrap_or([x, y, w, h]);
        let (l, t) = (x.min(left), y.min(top));
        self.touched = Some([l, t, (x + w).max(left + wide) - l, (y + h).max(top + high) - t])
    }
    /// Moves part of the last frame. That's by way of a sheet, as nothing can be copied to where it is itself.
    fn shift(&mut self, m: &Moved, scale: f32, (width, height): (u32, u32)) {
        let by = m.by(whole(scale));
        let along = |at: f32, end: f32, by: f32, most: u32| {
            let (at, end, by) = (
                snap(at, scale).max(0.0) as i32,
                (snap(end, scale) as i32).min(most as i32),
                libm::roundf(by * scale) as i32,
            );
            // Where it goes, how long it is there, and where that was.
            let to = at + by.max(0);
            (to as u32, (end - at - by.abs()).max(0) as u32, (to - by) as u32)
        };
        let (x, w, left) = along(m.area.x, m.area.right(), by.0, width);
        let (y, h, top) = along(m.area.y, m.area.bottom(), by.1, height);
        if w == 0 || h == 0 {
            return;
        }
        for s in &mut self.sheets {
            s.used = false
        }
        self.touch([x, y, w, h]);
        let sheet = self.sheet(width, height);
        let at = |texture, x, y| wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        };
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let (screen, by) = (
            self.target.as_ref().expect("there is a frame by now"),
            &self.sheets[sheet].texture,
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(at(screen, left, top), at(by, 0, 0), size);
        encoder.copy_texture_to_texture(at(by, 0, 0), at(screen, x, y), size);
        self.send(encoder.finish())
    }
    /// Encodes everything there is in one damaged region. False if something ran `full`, unless it's to draw what it can `anyway`.
    fn region(
        &mut self,
        frame: &Drawn,
        d: &Rect,
        (width, height): (u32, u32),
        quads: &mut Vec<Quad>,
        ops: &mut Vec<Op>,
        anyway: bool,
    ) -> bool {
        let scale = frame.real_pixels_because("this makes what shaders draw");
        // Device pixels, no further than the edges.
        #[cfg(feature = "headless")]
        let exact = self.exact;
        #[cfg(not(feature = "headless"))]
        let exact = false;
        let whole = |v| if exact { v } else { whole(scale)(v) };
        let more = if frame.frame.scrolls() { 1.0 / scale } else { 0.0 };
        let pixels = |d: Rect| {
            let d = d.grow(more);
            let (x, y) = (
                libm::floorf(d.x * scale).max(0.0) as u32,
                libm::floorf(d.y * scale).max(0.0) as u32,
            );
            let (r, b) = (
                (libm::ceilf(d.right() * scale) as u32).min(width),
                (libm::ceilf(d.bottom() * scale) as u32).min(height),
            );
            (r > x && b > y).then(|| [x, y, r - x, b - y])
        };
        let Some(at) = pixels(*d) else { return true };
        self.touch(at);
        ops.push(Op::Region(at));
        let mut from = quads.len() as u32;
        let page = at.map(|v| v as f32);
        quads.push(Quad {
            rect: page,
            uv: [0.0; 4],
            color: [if frame.see_through { 0.0 } else { 1.0 }; 4],
            clip: page,
            shape: [0.0, 0.0, 0.0, 2.0],
            bounds: [0.0, 0.0, width as f32, height as f32],
            extra: [0.0; 4],
            more: [0.0; 4],
        });
        if frame.see_through {
            ops.push(Op::Clear(from));
            from += 1
        }
        let near = d.grow(0.25 + more);
        // What has been drawn so far goes ahead of whatever needs it.
        let flush = |quads: &Vec<Quad>, ops: &mut Vec<Op>, from: &mut u32| {
            if quads.len() as u32 > *from {
                ops.push(Op::Quads(*from..quads.len() as u32))
            }
            *from = quads.len() as u32
        };
        // Where each begins, and what's behind it if that has been asked for.
        let mut open: Vec<Option<Opened>> = Vec::new();
        // The last blurs of what's behind something, and what has been drawn since. Whatever has none of that behind it can join them.
        let mut last: Option<(usize, Vec<Rect>)> = None;
        for (n, c) in frame.frame.cmds_by(whole).enumerate() {
            let c = &*c;
            let inside = c
                .whole
                .or(c.layer.as_ref().map(|_| c.bounds))
                .is_none_or(|w| w.intersect(*d).area() > 0.0);
            match c.layer.as_deref().copied() {
                Some(Layer::Open) => {
                    last = None;
                    let shows = inside && open.last().is_none_or(|o| o.is_some());
                    open.push(shows.then(|| {
                        flush(quads, ops, &mut from);
                        let s = self.sheet(width, height);
                        ops.push(Op::Open(s));
                        Opened {
                            sheet: s,
                            at: n,
                            behind: None,
                        }
                    }));
                    continue;
                }
                Some(Layer::Mask(out)) => {
                    last = None;
                    if let Some(Some(Opened { sheet, behind, .. })) = open.pop() {
                        if let Some(b) = behind {
                            self.sheets[b].free = true
                        }
                        flush(quads, ops, &mut from);
                        ops.push(Op::Close);
                        // Wherever the mask has nothing, there's to be nothing.
                        let uv = [
                            page[0] / width as f32,
                            page[1] / height as f32,
                            page[2] / width as f32,
                            page[3] / height as f32,
                        ];
                        ops.push(Op::Mask(quads.len() as u32));
                        quads.push(Quad {
                            rect: page,
                            uv,
                            color: [out as u8 as f32, 0.0, 0.0, 1.0],
                            clip: page,
                            shape: [0.0; 4],
                            bounds: [0.0; 4],
                            extra: [0.0, 0.0, (SHEETS + sheet as u32) as f32, 0.0],
                            more: [0.0; 4],
                        });
                        from = quads.len() as u32;
                    }
                    continue;
                }
                Some(Layer::Close(blur)) => {
                    last = None;
                    if let Some(Some(Opened { sheet, behind, .. })) = open.pop() {
                        if let Some(b) = behind {
                            self.sheets[b].free = true
                        }
                        flush(quads, ops, &mut from);
                        ops.push(Op::Close);
                        let whole = c.whole.unwrap_or(c.bounds);
                        let Some(area) = pixels(whole) else { continue };
                        // All of the sheet as it is, there.
                        let (a, size) = (area.map(|v| v as f32), [width as f32, height as f32]);
                        let plain = Quad {
                            rect: a,
                            uv: [a[0] / size[0], a[1] / size[1], a[2] / size[0], a[3] / size[1]],
                            color: [1.0; 4],
                            clip: a,
                            shape: [0.0, 0.0, 0.0, 2.0],
                            bounds: a,
                            extra: [0.0, 0.0, (SHEETS + sheet as u32) as f32, 0.0],
                            more: [0.0; 4],
                        };
                        let mut all = Blurs {
                            from: Some(sheet),
                            steps: Vec::new(),
                        };
                        let mut blurred = if blur.most() > 0.0 {
                            self.haze(
                                &mut all,
                                area,
                                [whole.x, whole.y, whole.w, whole.h].map(|v| v * scale),
                                blur,
                                scale,
                            )
                        } else {
                            alloc::vec![plain]
                        };
                        if !all.steps.is_empty() {
                            ops.push(Op::Blur(all))
                        }
                        // As it is, where there's hardly any.
                        if blurred.len() > 1 {
                            let first = blurred[0];
                            blurred.insert(
                                0,
                                Quad {
                                    color: [-1e9, 0.0, first.color[1], 1.0],
                                    more: first.more,
                                    ..plain
                                },
                            );
                        }
                        let (clip, snap) = (c.clip, |v: f32| snap(v, scale));
                        for mut q in blurred {
                            q.clip = [
                                snap(clip.shape.x),
                                snap(clip.shape.y),
                                snap(clip.shape.right()) - snap(clip.shape.x),
                                snap(clip.shape.bottom()) - snap(clip.shape.y),
                            ];
                            q.bounds = [
                                snap(clip.rect.x),
                                snap(clip.rect.y),
                                snap(clip.rect.right()),
                                snap(clip.rect.bottom()),
                            ];
                            (q.extra[0], q.color[3]) = (cut(&clip, scale), c.opacity);
                            quads.push(q);
                        }
                        self.sheets[sheet].free = true;
                    }
                    continue;
                }
                Some(Layer::Pose(form, blur)) => {
                    last = None;
                    if let Some(Some(Opened { sheet, behind, .. })) = open.pop() {
                        if let Some(b) = behind {
                            self.sheets[b].free = true
                        }
                        flush(quads, ops, &mut from);
                        ops.push(Op::Close);
                        // A pixel more, so that its edges are smooth where it's turned.
                        let Some(area) = pixels(c.bounds.grow(1.0 / scale)) else {
                            continue;
                        };
                        let a = area.map(|v| v as f32);
                        let mut q = Quad {
                            rect: a,
                            uv: [
                                a[0] / width as f32,
                                a[1] / height as f32,
                                a[2] / width as f32,
                                a[3] / height as f32,
                            ],
                            color: [1.0; 4],
                            clip: a,
                            shape: [0.0; 4],
                            bounds: a,
                            extra: [0.0, 0.0, (SHEETS + sheet as u32) as f32, 0.0],
                            more: [0.0; 4],
                        };
                        if blur > 0.0 {
                            let mut all = Blurs {
                                from: Some(sheet),
                                steps: Vec::new(),
                            };
                            q = self.blur(&mut all, area, (blur * scale).max(0.4));
                            ops.push(Op::Blur(all))
                        }
                        let (clip, snap) = (c.clip, |v: f32| snap(v, scale));
                        let form = form.scaled(scale);
                        quads.push(Quad {
                            color: form.m,
                            shape: [form.to[0], form.to[1], form.far[0], form.far[1]],
                            clip: [
                                snap(clip.shape.x),
                                snap(clip.shape.y),
                                snap(clip.shape.right()) - snap(clip.shape.x),
                                snap(clip.shape.bottom()) - snap(clip.shape.y),
                            ],
                            bounds: [
                                snap(clip.rect.x),
                                snap(clip.rect.y),
                                snap(clip.rect.right()),
                                snap(clip.rect.bottom()),
                            ],
                            extra: [cut(&clip, scale), if form.adds { 3.0 } else { 2.0 }, q.extra[2], 0.0],
                            more: [c.opacity, 0.0, 0.0, 0.0],
                            ..q
                        });
                        self.sheets[sheet].free = true;
                    }
                    continue;
                }
                None => {}
            }
            if open.last().is_some_and(|o| o.is_none()) || c.bounds.intersect(near).area() <= 0.0 {
                continue;
            }
            let mut behind = Vec::new();
            if let Some(whole) = c.whole.filter(|_| inside)
                && let Some(area) = pixels(whole)
                && let Some((rect, blur)) = c.items.iter().find_map(Item::behind)
            {
                // Three more at most, each of which is halved as much or less.
                let (sigma, room) = if blur.from == blur.to {
                    (blur.most() * scale, area)
                } else {
                    (0.0, [area[0], area[1], area[2] * 4, area[3]])
                };
                let joins = last.as_ref().is_some_and(|(i, since)| {
                    since.iter().all(|r| r.intersect(whole).area() <= 0.0)
                        && matches!(&ops[*i], Op::Blur(all) if self.has_room(all, room, sigma))
                });
                if !joins {
                    flush(quads, ops, &mut from);
                    let mut on = None;
                    if !open.is_empty() {
                        let sheets: Vec<(usize, usize)> = open.iter().flatten().map(|o| (o.sheet, o.at)).collect();
                        let sheet = open
                            .last()
                            .and_then(|o| o.as_ref()?.behind)
                            .unwrap_or_else(|| self.sheet(width, height));
                        if let Some(Some(o)) = open.last_mut() {
                            o.behind = Some(sheet)
                        }
                        // Everything as it would be before it's posed, from the closest to the frame itself.
                        let (all, mut to, mut found) =
                            ([0.0, 0.0, width as f32, height as f32], Some(STILL), Vec::new());
                        for i in (0..=sheets.len()).rev() {
                            let Some(f) = to else { break };
                            let of = if i > 0 {
                                (SHEETS + sheets[i - 1].0 as u32) as f32
                            } else {
                                0.0
                            };
                            found.push(Quad {
                                rect: all,
                                uv: [0.0, 0.0, 1.0, 1.0],
                                color: f.m,
                                clip: all,
                                shape: [f.to[0], f.to[1], f.far[0], f.far[1]],
                                bounds: all,
                                extra: [0.0, 2.0, of, 0.0],
                                more: [1.0, 0.0, 0.0, 0.0],
                            });
                            if i > 0 {
                                to = ending(&frame.frame, sheets[i - 1].1)
                                    .scaled(scale)
                                    .undo()
                                    .map(|u| u.then(&f))
                            }
                        }
                        let first = quads.len() as u32;
                        quads.extend(found.into_iter().rev());
                        from = quads.len() as u32;
                        ops.push(Op::Behind(sheet, first..from, area));
                        on = Some(sheet);
                    }
                    last = Some((ops.len(), Vec::new()));
                    ops.push(Op::Blur(Blurs {
                        from: on,
                        steps: Vec::new(),
                    }));
                } else if let Some(i) = last.as_ref().expect("there was one to join").0.checked_sub(1)
                    && let Op::Behind(.., a) = &mut ops[i]
                {
                    let (x, y) = (a[0].min(area[0]), a[1].min(area[1]));
                    *a = [
                        x,
                        y,
                        (a[0] + a[2]).max(area[0] + area[2]) - x,
                        (a[1] + a[3]).max(area[1] + area[3]) - y,
                    ];
                }
                let Op::Blur(all) = &mut ops[last.as_ref().expect("there was one to join, or it was just made").0]
                else {
                    unreachable!()
                };
                let r = rect.at(c.x, c.y);
                behind = self.haze(all, area, [r.x, r.y, r.w, r.h].map(|v| v * scale), blur, scale);
            }
            // A bit more, as a frame's edge is a pixel's.
            if let Some((_, since)) = &mut last {
                since.push(c.bounds.grow(0.25))
            }
            if !self.encode(c, scale, &behind, quads) && !anyway {
                return false;
            }
        }
        flush(quads, ops, &mut from);
        true
    }

    /// `all` of the quads are of the frame itself, and the rest of the blurs in it.
    fn run(&self, quads: &[Quad], all: u32, ops: &[Op]) -> wgpu::CommandBuffer {
        let target = self.target.as_ref().expect("there is a frame by now");
        let view = target.create_view(&Default::default());
        // The frame itself, as something to blur.
        let whole = ops
            .iter()
            .any(|o| matches!(o, Op::Behind(..)) || matches!(o, Op::Blur(b) if b.from.is_none()))
            .then(|| self.binding(&view));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let begin = |encoder: &mut wgpu::CommandEncoder,
                     view: &wgpu::TextureView,
                     clear: bool,
                     pipeline: &wgpu::RenderPipeline| {
            let mut pass = Self::pass(encoder, view, clear);
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, self.quads.slice(..));
            pass
        };
        let (mut region, mut open, mut pass): ([u32; 4], Vec<usize>, Option<wgpu::RenderPass>) =
            ([0; 4], Vec::new(), None);
        let mut at = all;
        for op in ops {
            match op {
                Op::Region(at) => {
                    region = *at;
                    if let Some(p) = &mut pass {
                        p.set_scissor_rect(at[0], at[1], at[2], at[3])
                    }
                }
                Op::Open(sheet) => {
                    drop(pass.take());
                    open.push(*sheet);
                    drop(begin(
                        &mut encoder,
                        &self.sheets[*sheet].view,
                        true,
                        &self.pipelines.plain,
                    ))
                }
                Op::Close => {
                    drop(pass.take());
                    open.pop();
                }
                Op::Mask(quad) => {
                    drop(pass.take());
                    let mut p = begin(
                        &mut encoder,
                        open.last().map_or(&view, |s| &self.sheets[*s].view),
                        false,
                        &self.pipelines.mask,
                    );
                    p.set_scissor_rect(region[0], region[1], region[2], region[3]);
                    p.set_bind_group(
                        0,
                        &self.sheets[(quads[*quad as usize].extra[2] as u32 - SHEETS) as usize].bind,
                        &[],
                    );
                    p.draw(0..4, *quad..quad + 1);
                }
                Op::Clear(quad) => {
                    drop(pass.take());
                    let mut p = begin(&mut encoder, &view, false, &self.pipelines.clear);
                    p.set_scissor_rect(region[0], region[1], region[2], region[3]);
                    p.set_bind_group(0, &self.bind, &[]);
                    p.draw(0..4, *quad..quad + 1);
                }
                Op::Blur(b) => {
                    drop(pass.take());
                    let mut of = match b.from.or(open.last().copied()) {
                        Some(s) => &self.sheets[s].bind,
                        None => whole.as_ref().expect("the whole frame is bound if anything blurs it"),
                    };
                    for s in &b.steps {
                        let mut p = begin(&mut encoder, &self.sheets[s.sheet].view, true, &self.pipelines.step);
                        p.set_bind_group(0, of, &[]);
                        p.draw(0..4, at..at + s.quads.len() as u32);
                        at += s.quads.len() as u32;
                        of = &self.sheets[s.sheet].bind;
                    }
                }
                Op::Behind(sheet, of, area) => {
                    drop(pass.take());
                    let mut p = begin(&mut encoder, &self.sheets[*sheet].view, true, &self.pipelines.pose[0]);
                    p.set_scissor_rect(area[0], area[1], area[2], area[3]);
                    for i in of.clone() {
                        let id = quads[i as usize].extra[2] as u32;
                        p.set_bind_group(
                            0,
                            if id >= SHEETS {
                                &self.sheets[(id - SHEETS) as usize].bind
                            } else {
                                whole.as_ref().expect("the whole frame is bound if anything shows it")
                            },
                            &[],
                        );
                        p.draw(0..4, i..i + 1);
                    }
                }
                Op::Quads(range) => {
                    let p = pass.get_or_insert_with(|| {
                        let mut p = begin(
                            &mut encoder,
                            open.last().map_or(&view, |s| &self.sheets[*s].view),
                            false,
                            &self.pipelines.plain,
                        );
                        p.set_scissor_rect(region[0], region[1], region[2], region[3]);
                        p
                    });
                    // One draw, unless there are pictures to change textures for.
                    let mut from = range.start;
                    for run in quads[range.start as usize..range.end as usize].chunk_by(|a, b| {
                        a.extra[2] == b.extra[2]
                            && a.is_glass() == b.is_glass()
                            && (a.extra[1] == b.extra[1] || !a.poses() && !b.poses())
                    }) {
                        let id = run[0].extra[2] as u32;
                        let bind = if id >= SHEETS {
                            &self.sheets[(id - SHEETS) as usize].bind
                        } else {
                            self.pictures.get(&id).map_or(&self.bind, |p| &p.1)
                        };
                        let (first, all) = (&run[0], &self.pipelines);
                        if first.is_glass() {
                            p.set_pipeline(&all.glass);
                            p.set_bind_group(1, &self.given.1, &[])
                        } else if first.poses() {
                            p.set_pipeline(&all.pose[(first.extra[1] > 2.0) as usize])
                        } else {
                            p.set_pipeline(&all.plain)
                        }
                        p.set_bind_group(0, bind, &[]);
                        p.draw(0..4, from..from + run.len() as u32);
                        from += run.len() as u32;
                    }
                }
            }
        }
        drop(pass);
        encoder.finish()
    }
}
