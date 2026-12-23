//! The wgpu renderer: one pipeline, one instanced draw per damaged region, into a texture that keeps
//! the last frame. Everything else only sees `Backend`, so another rasterizer can take its place.
use crate::{Str, image::{self, Data}, paint::{Cmd, Item, Layer, Rect}, raster::Path, stage::Drawn, text::{self, Make, Part, Picture, Placed}, theme::{Color, Gradient, Paint, Shape}};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

pub trait Backend {
    /// Draws one frame. Only `damage` may differ from the last one.
    fn draw(&mut self, frame: &Drawn);
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad { rect: [f32; 4], uv: [f32; 4], color: [f32; 4], clip: [f32; 4], shape: [f32; 4], bounds: [f32; 4], extra: [f32; 4], more: [f32; 4] }

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
enum Mask {
    /// `sub` is how many quarters of a pixel it's off by, and `turn` is in 512ths of a radian.
    Glyph { font: u16, make: Make, id: u32, size: u32, sub: (u8, u8), turn: i16, part: u32 },
    Icon { path: Str, size: u32, stroke: u32 },
}
#[derive(Clone, Copy)]
struct Spot { x: u32, y: u32, w: u32, h: u32, left: i32, top: i32, colored: bool, /** How far inside a letter's field goes. */ deep: f32 }

const ATLAS: u32 = 2048;
const COLORS: u32 = 1024;
/// How many steps a gradient has, and how many there can be in a frame.
const STEPS: u32 = 256;
const RAMPS: u32 = 64;
/// Textures drawn on the way to a frame count from here. Below are pictures.
const SHEETS: u32 = 1 << 20;

/// What a frame comes to, in order.
enum Op {
    Region([u32; 4]),
    Quads(Range<u32>),
    /// Everything from here on goes on a sheet of its own, until it's closed.
    Open(usize), Close,
    /// Blurs part of what's being drawn on, or of the sheet that was just closed. Each step is a quad, from one sheet to the next.
    Blur { from: Option<usize>, steps: Vec<(u32, usize)>, spread: usize },
}
struct Sheet { texture: wgpu::Texture, view: wgpu::TextureView, bind: wgpu::BindGroup, used: bool }

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// Halves a picture, and blurs one along a line.
    halve: wgpu::RenderPipeline, spread: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    screen: wgpu::Buffer,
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
    shelf: (u32, u32, u32), color_shelf: (u32, u32, u32),
    sampler: wgpu::Sampler,
    /// Pictures, each a texture of its own.
    pictures: BTreeMap<u32, wgpu::BindGroup>,
    /// Regions and quads drawn last frame, for tests.
    pub stats: (usize, usize),
}

impl Gpu {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        const FLOATS: wgpu::VertexFormat = wgpu::VertexFormat::Float32x4;
        let attributes: Vec<_> = (0..8).map(|i| wgpu::VertexAttribute { format: FLOATS, offset: i * 16, shader_location: i as u32 }).collect();
        let part = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let picture = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            part(0, both, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            part(1, both, picture), part(2, both, picture), part(3, both, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)), part(4, both, picture),
        ] });
        let laid = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let pipeline = |vs, fs, blend| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&laid),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some(vs), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Quad>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some(fs), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let (pipeline, halve, spread) = (pipeline("vs", "fs", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)), pipeline("vs_step", "fs_halve", None), pipeline("vs_step", "fs_spread", None));
        let screen = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let atlas = Self::texture(&device, (ATLAS, ATLAS), wgpu::TextureFormat::R8Unorm);
        // Only grows once there's an emoji to put in it.
        let colors = Self::texture(&device, (1, 1), wgpu::TextureFormat::Rgba8Unorm);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let ramps = Self::texture(&device, (STEPS, RAMPS), wgpu::TextureFormat::Rgba8Unorm);
        let bind = Self::bind(&device, &layout, &screen, &atlas, &colors.create_view(&Default::default()), &sampler, &ramps);
        let quads = Self::buffer(&device, 256);
        Gpu { device, queue, pipeline, halve, spread, layout, bind, screen, atlas, colors, ramps, gradients: Vec::new(), sheets: Vec::new(), quads, format, target: None, masks: BTreeMap::new(), shelf: (0, 0, 0), color_shelf: (0, 0, 0), sampler, pictures: BTreeMap::new(), stats: (0, 0) }
    }
    pub fn device(&self) -> &wgpu::Device { &self.device }
    pub fn queue(&self) -> &wgpu::Queue { &self.queue }

    fn texture(device: &wgpu::Device, (width, height): (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format,
            // Browsers copy pictures in by drawing them.
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | if format == wgpu::TextureFormat::R8Unorm { wgpu::TextureUsages::empty() } else { wgpu::TextureUsages::RENDER_ATTACHMENT }, view_formats: &[], texture_binding_view_dimension: None,
        })
    }
    fn bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, screen: &wgpu::Buffer, atlas: &wgpu::Texture, colors: &wgpu::TextureView, sampler: &wgpu::Sampler, ramps: &wgpu::Texture) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(colors) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&ramps.create_view(&Default::default())) },
            ],
        })
    }
    fn binding(&self, colors: &wgpu::TextureView) -> wgpu::BindGroup { Self::bind(&self.device, &self.layout, &self.screen, &self.atlas, colors, &self.sampler, &self.ramps) }
    /// A texture to draw on during this frame, by number. They're kept for the next one.
    fn sheet(&mut self, w: u32, h: u32) -> usize {
        if let Some(i) = self.sheets.iter().position(|s| !s.used && (s.texture.width(), s.texture.height()) == (w, h)) { self.sheets[i].used = true; return i }
        let texture = Self::texture(&self.device, (w, h), self.format);
        let view = texture.create_view(&Default::default());
        self.sheets.push(Sheet { bind: self.binding(&view), texture, view, used: true });
        self.sheets.len() - 1
    }
    /// The row a gradient's colours are in. `None` if there are too many.
    fn ramp(&mut self, g: &Gradient) -> Option<usize> {
        if let Some(i) = self.gradients.iter().position(|o| o.stops == g.stops) { return Some(i) }
        let i = self.gradients.len();
        if i == RAMPS as usize { return None }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.ramps, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: i as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
            g.ramp(STEPS as usize).as_flattened(), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(STEPS * 4), rows_per_image: None },
            wgpu::Extent3d { width: STEPS, height: 1, depth_or_array_layers: 1 },
        );
        self.gradients.push(g.clone());
        Some(i)
    }
    /// Blurs what's in `area`, in device pixels, and returns a quad that shows it there. It's halved until the blur is a
    /// few pixels wide, which is then cheap however wide it was.
    fn blur(&mut self, from: Option<usize>, area: [u32; 4], sigma: f32, quads: &mut Vec<Quad>, ops: &mut Vec<Op>) -> Quad {
        let halvings = libm::ceilf(libm::log2f(sigma / 4.0)).clamp(0.0, 8.0) as u32;
        // Lined up the same way wherever the area starts, or what's in it would shimmer as it moves.
        let cell = 1 << halvings;
        let (x, y) = (area[0] / cell * cell, area[1] / cell * cell);
        let (mut w, mut h) = ((area[0] + area[2] - x).next_multiple_of(cell), (area[1] + area[3] - y).next_multiple_of(cell));
        let whole = [w as f32, h as f32];
        // Nothing outside the area counts, as it may not have been drawn.
        let mut inside = [area[0] as f32, area[1] as f32, (area[0] + area[2]) as f32, (area[1] + area[3]) as f32];
        let (mut at, mut steps) = ([x as f32, y as f32], Vec::new());
        let mut step = |gpu: &mut Self, w: u32, h: u32, by: [f32; 2], extra: [f32; 4], at: [f32; 2], inside: [f32; 4]| {
            let to = gpu.sheet(w, h);
            steps.push((quads.len() as u32, to));
            quads.push(Quad { rect: [0.0, 0.0, w as f32, h as f32], uv: [at[0], at[1], by[0], by[1]], color: [0.0; 4], clip: [0.0; 4], shape: [0.0; 4], bounds: inside, extra, more: [0.0; 4] })
        };
        for _ in 0..halvings {
            (w, h) = (w / 2, h / 2);
            step(self, w, h, [2.0, 2.0], [0.0; 4], at, inside);
            (at, inside) = ([0.0; 2], [0.0, 0.0, w as f32, h as f32]);
        }
        let sigma = sigma / cell as f32;
        step(self, w, h, [1.0, 1.0], [1.0, 0.0, sigma, 0.0], at, inside);
        step(self, w, h, [1.0, 1.0], [0.0, 1.0, sigma, 0.0], [0.0; 2], [0.0, 0.0, w as f32, h as f32]);
        let last = steps.last().unwrap().1;
        ops.push(Op::Blur { from, steps, spread: halvings as usize });
        let area = area.map(|v| v as f32);
        let uv = [(area[0] - x as f32) / whole[0], (area[1] - y as f32) / whole[1], area[2] / whole[0], area[3] / whole[1]];
        Quad { rect: area, uv, color: [1.0; 4], clip: area, shape: [0.0, 0.0, 0.0, 2.0], bounds: [area[0], area[1], area[0] + area[2], area[1] + area[3]], extra: [0.0, 0.0, (SHEETS + last as u32) as f32, 0.0], more: [0.0; 4] }
    }
    fn buffer(device: &wgpu::Device, quads: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (quads * size_of::<Quad>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    /// Finds a mask in its atlas, drawing it there first if needed. `None` means the atlas is full.
    fn spot(&mut self, key: Mask, make: impl FnOnce() -> Option<Picture>) -> Option<Spot> {
        if let Some(s) = self.masks.get(&key) { return Some(*s) }
        let Some(Picture { mask: m, colored, deep }) = make() else { let s = Spot { x: 0, y: 0, w: 0, h: 0, left: 0, top: 0, colored: false, deep: 0.0 }; self.masks.insert(key, s); return Some(s) };
        if colored && self.colors.width() == 1 {
            self.colors = Self::texture(&self.device, (COLORS, COLORS), wgpu::TextureFormat::Rgba8Unorm);
            self.bind = self.binding(&self.colors.create_view(&Default::default()));
        }
        let (atlas, shelf, size, bytes) = if colored { (&self.colors, &mut self.color_shelf, COLORS, 4) } else { (&self.atlas, &mut self.shelf, ATLAS, 1) };
        let (mut x, mut y, mut tall) = *shelf;
        if x + m.w + 1 > size { (x, y, tall) = (0, y + tall + 1, 0) }
        if x + m.w + 1 > size || y + m.h + 1 > size { return None }
        *shelf = (x + m.w + 1, y, tall.max(m.h));
        if m.w > 0 && m.h > 0 {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: atlas, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                &m.data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m.w * bytes), rows_per_image: None },
                wgpu::Extent3d { width: m.w, height: m.h, depth_or_array_layers: 1 },
            );
        }
        let s = Spot { x, y, w: m.w, h: m.h, left: m.left, top: m.top, colored, deep };
        self.masks.insert(key, s);
        Some(s)
    }

    /// Finds a picture's texture, copying it over the first time.
    fn picture(&mut self, ix: usize, room: (f32, f32)) -> Option<u32> {
        let (id, p) = image::print(ix, room)?;
        if self.pictures.contains_key(&id) { return Some(id) }
        let texture = Self::texture(&self.device, (p.w, p.h), wgpu::TextureFormat::Rgba8Unorm);
        match &p.data {
            Data::Bytes(b) => self.queue.write_texture(texture.as_image_copy(), b, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(p.w * 4), rows_per_image: None }, texture.size()),
            #[cfg(target_family = "wasm")]
            Data::Bitmap(b) => self.queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(b.clone()), origin: wgpu::Origin2d::ZERO, flip_y: false },
                texture.as_image_copy().to_tagged(wgpu::PredefinedColorSpace::Srgb, true), texture.size(),
            ),
        }
        let bind = self.binding(&texture.create_view(&Default::default()));
        self.pictures.insert(id, bind);
        Some(id)
    }

    /// Where a gradient starts in a box and how much further along each pixel is, or its middle and how far it reaches.
    /// Then its row, below zero for the second.
    fn line(&mut self, colors: &Gradient, [x, y, w, h]: [f32; 4]) -> Option<([f32; 4], f32)> {
        let row = self.ramp(colors)? as f32 + 1.0;
        Some(match colors.shape {
            Shape::Linear(degrees) => {
                let (sin, cos) = libm::sincosf(degrees.to_radians());
                let long = (w * sin).abs() + (h * cos).abs();
                ([x + w / 2.0 - sin * long / 2.0, y + h / 2.0 + cos * long / 2.0, sin / long.max(1.0), -cos / long.max(1.0)], row)
            }
            Shape::Radial(cx, cy) => ([x + w * cx, y + h * cy, 1.0 / (w * cx.max(1.0 - cx)).max(1.0), 1.0 / (h * cy.max(1.0 - cy)).max(1.0)], -row),
        })
    }
    /// What text and icons are filled with: a colour, and the line and row of a gradient if it's one.
    fn ink(&mut self, p: &Paint, paint: impl Fn(Color) -> [f32; 4], at: [f32; 4]) -> Option<([f32; 4], [f32; 4], f32)> {
        Some(match p { Paint::Flat(c) => (paint(*c), [0.0; 4], 0.0), Paint::Gradient(g) => { let (line, row) = self.line(g, at)?; (paint(Color::rgb(0)), line, row) } })
    }
    /// A letter in the atlas, `sub` quarters of a pixel along and down.
    fn glyph(&mut self, g: &Placed, size: f32, sub: (u8, u8), part: Part) -> Option<Spot> {
        // Closer than anyone can see.
        let turn = libm::roundf(g.turn * 512.0);
        let key = Mask::Glyph { font: g.font, make: g.make, id: g.id, size: size.to_bits(), sub, turn: turn as i16, part: match part { Part::Fill => 0, Part::Stroke(w) => w.to_bits(), Part::Field => u32::MAX } };
        self.spot(key, || text::draw(&Placed { turn: turn / 512.0, ..*g }, size, (sub.0 as f32 / 4.0, sub.1 as f32 / 4.0), part))
    }

    /// Turns one element's items into device-pixel quads. False if the atlas ran out.
    fn encode(&mut self, c: &Cmd, scale: f32, behind: Option<Quad>, out: &mut Vec<Quad>) -> bool {
        let snap = |v: f32| libm::roundf(v * scale);
        let clip = c.clip;
        let mut base = Quad {
            rect: [0.0; 4], uv: [0.0; 4], color: [0.0; 4],
            clip: [snap(clip.shape.x), snap(clip.shape.y), snap(clip.shape.right()) - snap(clip.shape.x), snap(clip.shape.bottom()) - snap(clip.shape.y)],
            shape: [0.0; 4],
            bounds: [snap(clip.rect.x), snap(clip.rect.y), snap(clip.rect.right()), snap(clip.rect.bottom())],
            extra: [clip.r * scale, 0.0, 0.0, 0.0],
            more: [0.0; 4],
        };
        let paint = |c_: Color| [c_.r, c_.g, c_.b, c_.a * c.opacity];
        for item in c.items.iter() {
            match item {
                Item::Clip(rect) => {
                    let r = rect.at(c.x, c.y).intersect(clip.rect);
                    base.bounds = [snap(r.x), snap(r.y), snap(r.right()), snap(r.bottom())];
                }
                Item::Box { rect, r, color, stroke, blur, squircle } => {
                    let q = rect.at(c.x, c.y);
                    // Edges land on whole pixels, so boxes that touch never show a seam.
                    let (x, y, right, bottom) = if *blur > 0.0 { (q.x * scale, q.y * scale, q.right() * scale, q.bottom() * scale) } else { (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom())) };
                    let (w, h) = (right - x, bottom - y);
                    // A hairline-thin box still shows.
                    let (w, h) = if rect.w > 0.0 && rect.h > 0.0 { (w.max(1.0), h.max(1.0)) } else { (w, h) };
                    let line = if *stroke > 0.0 { libm::roundf(stroke * scale).max(1.0) } else { 0.0 };
                    let corner = if *squircle { 4.0 } else { 2.0 };
                    // Continuous corners start earlier along the edge than circular ones.
                    let r = (r * scale * if *squircle { 1.3 } else { 1.0 }).min(w.min(h) / 2.0);
                    out.push(Quad { rect: [x, y, w, h], color: paint(*color), shape: [r, line, blur * scale, corner], ..base })
                }
                Item::Gradient { rect, r, colors, squircle } => {
                    let q = rect.at(c.x, c.y);
                    let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                    let (w, h) = (right - x, bottom - y);
                    let Some((line, row)) = self.line(colors, [x, y, w, h]) else { return false };
                    let (r, corner) = if *squircle { (r * 1.3, 4.0) } else { (*r, 2.0) };
                    out.push(Quad { rect: [x, y, w, h], uv: line, color: [1.0, 1.0, 1.0, c.opacity], shape: [(r * scale).min(w.min(h) / 2.0), 0.0, 0.0, corner], extra: [base.extra[0], 0.0, 0.0, row], ..base })
                }
                Item::Arc { rect, line, from, sweep, color } => {
                    let q = rect.at(c.x, c.y);
                    let (from, sweep) = if *sweep < 0.0 { (from + sweep, -sweep) } else { (*from, *sweep) };
                    if sweep > 0.0 { out.push(Quad { rect: [q.x * scale, q.y * scale, q.w * scale, q.h * scale], uv: [from, sweep, 0.0, 0.0], color: paint(*color), shape: [0.0, (line * scale).max(1.0), 0.0, 2.0], extra: [base.extra[0], -1.0, 0.0, 0.0], ..base }) }
                }
                Item::Backdrop { rect, glass, letters: Some(text), .. } => if let Some(b) = behind {
                    let k = [b.uv[2] / b.rect[2], b.uv[3] / b.rect[3]];
                    let mut fits = true;
                    text.glyphs(|g| {
                        if !fits { return }
                        let size = g.px * scale;
                        // Smooth enough to draw larger than it was made.
                        let made = libm::ceilf(size.min(192.0) / 16.0) * 16.0;
                        let Some(s) = self.glyph(&g, made, (0, 0), Part::Field) else { fits = false; return };
                        if s.w == 0 { return }
                        let (by, w, h) = (size / made, s.w as f32 / 4.0, s.h as f32);
                        let (x, y) = ((c.x + rect.x + g.x) * scale + s.left as f32 * by, (c.y + rect.y + g.y) * scale + s.top as f32 * by);
                        let uv = [b.uv[0] + (x - b.rect[0]) * k[0], b.uv[1] + (y - b.rect[1]) * k[1], w * by * k[0], h * by * k[1]];
                        out.push(Quad { rect: [x, y, w * by, h * by], uv, color: [scale, 1.0, 1.0, c.opacity], shape: [s.deep * by, glass * scale, 0.0, 2.0], extra: [base.extra[0], 0.0, b.extra[2], 0.0], more: [s.x as f32, s.y as f32, w, h], ..base })
                    });
                    if !fits { return false }
                },
                Item::Backdrop { rect, r, glass, squircle, .. } => if let Some(b) = behind {
                    let q = rect.at(c.x, c.y);
                    let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                    let (w, h) = (right - x, bottom - y);
                    let (r, corner) = if *squircle { (r * 1.3, 4.0) } else { (*r, 2.0) };
                    // The part of what was blurred that's right behind it.
                    let k = [b.uv[2] / b.rect[2], b.uv[3] / b.rect[3]];
                    let uv = [b.uv[0] + (x - b.rect[0]) * k[0], b.uv[1] + (y - b.rect[1]) * k[1], w * k[0], h * k[1]];
                    out.push(Quad { rect: [x, y, w, h], uv, color: [scale, 1.0, 1.0, c.opacity], shape: [(r * scale).min(w.min(h) / 2.0), glass * scale, 0.0, corner], extra: [base.extra[0], 0.0, b.extra[2], 0.0], ..base })
                },
                Item::Text { text, x, y, color: ink, stroke, inks } => {
                    let Some((color, line, ramp)) = self.ink(ink, paint, [snap(c.x + x), snap(c.y + y), text.width() * scale, text.height * scale]) else { return false };
                    // Only lines in sight: the rest of a long text costs nothing.
                    let top = c.clip.rect.y - c.y - y;
                    let mut fits = true;
                    text.glyphs_in(top..top + c.clip.rect.h, |g| {
                        let color = inks.partition_point(|i| i.0 <= g.at).checked_sub(1).map_or(color, |i| paint(inks[i].1));
                        if !fits { return }
                        // Letters stand on whole pixels, unless they're turned.
                        let quarters = |v: f32| { let q = libm::roundf(v * scale * 4.0) as i32; (q.div_euclid(4), q.rem_euclid(4) as u8) };
                        let ((px, sx), (py, sy)) = (quarters(c.x + x + g.x), if g.turn == 0.0 { (snap(c.y + y + g.y) as i32, 0) } else { quarters(c.y + y + g.y) });
                        let part = if *stroke > 0.0 { Part::Stroke(stroke * scale) } else { Part::Fill };
                        let Some(s) = self.glyph(&g, g.px * scale, (sx, sy), part) else { fits = false; return };
                        if s.w > 0 { let q = s.quad((px + s.left) as f32, (py + s.top) as f32, color, base); out.push(Quad { extra: [q.extra[0], q.extra[1], 0.0, if s.colored { 0.0 } else { ramp }], more: line, ..q }) }
                    });
                    if !fits { return false }
                }
                Item::Image { ix, rect, crop, r, squircle, .. } => if let Some(id) = self.picture(*ix, image::room(rect, crop, scale)) {
                    let q = rect.at(c.x, c.y);
                    let (x, y, right, bottom) = (snap(q.x), snap(q.y), snap(q.right()), snap(q.bottom()));
                    let (w, h) = (right - x, bottom - y);
                    let (r, corner) = if *squircle { (r * 1.3, 4.0) } else { (*r, 2.0) };
                    out.push(Quad { rect: [x, y, w, h], uv: [crop.x, crop.y, crop.w, crop.h], color: [1.0, 1.0, 1.0, c.opacity], shape: [(r * scale).min(w.min(h) / 2.0), 0.0, 0.0, corner], extra: [base.extra[0], 0.0, id as f32, 0.0], ..base })
                },
                Item::Icon { path, x, y, size, stroke, color } => {
                    let px = size * scale;
                    let spot = self.spot(Mask::Icon { path: path.clone(), size: px.to_bits(), stroke: stroke.to_bits() }, || {
                        // Icon paths are drawn in the usual 24-unit box.
                        let k = px / 24.0;
                        let p = Path::svg(path, k);
                        Some(Picture { mask: if *stroke > 0.0 { p.stroke(stroke * k) } else { p.fill() }?, colored: false, deep: 0.0 })
                    });
                    let Some(s) = spot else { return false };
                    let Some((color, line, ramp)) = self.ink(color, paint, [snap(c.x + x), snap(c.y + y), px, px]) else { return false };
                    if s.w > 0 { let q = s.quad(snap(c.x + x) + s.left as f32, snap(c.y + y) + s.top as f32, color, base); out.push(Quad { extra: [q.extra[0], 0.0, 0.0, ramp], more: line, ..q }) }
                }
            }
        }
        true
    }
}

impl Spot {
    fn quad(&self, x: f32, y: f32, color: [f32; 4], base: Quad) -> Quad {
        let (w, h) = (self.w as f32, self.h as f32);
        Quad { rect: [x, y, w, h], uv: [self.x as f32, self.y as f32, w, h], color, extra: [base.extra[0], self.colored as u8 as f32, 0.0, 0.0], ..base }
    }
}

impl Backend for Gpu {
    fn draw(&mut self, frame: &Drawn) {
        let scale = frame.window.scale;
        let (width, height) = (libm::roundf(frame.window.w * scale).max(1.0) as u32, libm::roundf(frame.window.h * scale).max(1.0) as u32);
        if self.target.as_ref().is_none_or(|t| (t.width(), t.height()) != (width, height)) {
            self.target = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: None, size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[], texture_binding_view_dimension: None,
            }));
            self.queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]));
        }
        if !self.pictures.is_empty() { let held = image::held(); self.pictures.retain(|id, _| held.contains(id)) }
        let (mut quads, mut ops) = (Vec::new(), Vec::new());
        for retry in [false, true] {
            quads.clear();
            ops.clear();
            for s in &mut self.sheets { s.used = false }
            let fits = frame.damage.iter().all(|d| self.region(frame, d, scale, (width, height), &mut quads, &mut ops));
            if fits || retry { break }
            // Start the atlases over with just what this frame needs.
            self.masks.clear();
            self.gradients.clear();
            (self.shelf, self.color_shelf) = ((0, 0, 0), (0, 0, 0));
        }
        // Whatever this frame had no use for.
        while self.sheets.last().is_some_and(|s| !s.used) { self.sheets.pop(); }
        if self.quads.size() < (quads.len() * size_of::<Quad>()) as u64 { self.quads = Self::buffer(&self.device, quads.len().next_power_of_two()) }
        self.queue.write_buffer(&self.quads, 0, bytemuck::cast_slice(&quads));
        self.stats = (ops.iter().filter(|o| matches!(o, Op::Region(_))).count(), quads.len());
        self.run(&quads, &ops);
    }
}

impl Gpu {
    /// Encodes everything there is in one damaged region. False if an atlas ran out.
    fn region(&mut self, frame: &Drawn, d: &Rect, scale: f32, (width, height): (u32, u32), quads: &mut Vec<Quad>, ops: &mut Vec<Op>) -> bool {
        // Device pixels, no further than the edges.
        let pixels = |d: Rect| {
            let (x, y) = (libm::floorf(d.x * scale).max(0.0) as u32, libm::floorf(d.y * scale).max(0.0) as u32);
            let (r, b) = ((libm::ceilf(d.right() * scale) as u32).min(width), (libm::ceilf(d.bottom() * scale) as u32).min(height));
            (r > x && b > y).then(|| [x, y, r - x, b - y])
        };
        let Some(at) = pixels(*d) else { return true };
        ops.push(Op::Region(at));
        let mut from = quads.len() as u32;
        let page = at.map(|v| v as f32);
        quads.push(Quad { rect: page, uv: [0.0; 4], color: [1.0; 4], clip: page, shape: [0.0, 0.0, 0.0, 2.0], bounds: [0.0, 0.0, width as f32, height as f32], extra: [0.0; 4], more: [0.0; 4] });
        let near = d.grow(1.0);
        // What has been drawn so far goes ahead of whatever needs it.
        let flush = |quads: &Vec<Quad>, ops: &mut Vec<Op>, from: &mut u32| { if quads.len() as u32 > *from { ops.push(Op::Quads(*from..quads.len() as u32)) } *from = quads.len() as u32 };
        let mut open: Vec<Option<usize>> = Vec::new();
        for c in &frame.frame.cmds {
            let inside = c.whole.is_none_or(|w| w.intersect(*d).area() > 0.0);
            match c.layer {
                Some(Layer::Open) => {
                    let shows = inside && open.last().is_none_or(|o| o.is_some());
                    open.push(shows.then(|| { flush(quads, ops, &mut from); let s = self.sheet(width, height); ops.push(Op::Open(s)); s }));
                    continue
                }
                Some(Layer::Close(blur)) => {
                    if let Some(Some(sheet)) = open.pop() {
                        flush(quads, ops, &mut from);
                        ops.push(Op::Close);
                        let Some(area) = c.whole.and_then(pixels) else { continue };
                        let mut q = self.blur(Some(sheet), area, blur * scale, quads, ops);
                        from = quads.len() as u32;
                        let (clip, snap) = (c.clip, |v: f32| libm::roundf(v * scale));
                        q.clip = [snap(clip.shape.x), snap(clip.shape.y), snap(clip.shape.right()) - snap(clip.shape.x), snap(clip.shape.bottom()) - snap(clip.shape.y)];
                        q.bounds = [snap(clip.rect.x), snap(clip.rect.y), snap(clip.rect.right()), snap(clip.rect.bottom())];
                        (q.extra[0], q.color[3]) = (clip.r * scale, c.opacity);
                        quads.push(q);
                    }
                    continue
                }
                None => {}
            }
            if open.last().is_some_and(|o| o.is_none()) || c.bounds.intersect(near).area() <= 0.0 { continue }
            let mut behind = None;
            if let Some(area) = c.whole.filter(|_| inside).and_then(pixels) && let Some(blur) = c.items.iter().find_map(|i| if let Item::Backdrop { blur, .. } = i { Some(*blur) } else { None }) {
                flush(quads, ops, &mut from);
                behind = Some(self.blur(None, area, blur * scale, quads, ops));
                from = quads.len() as u32;
            }
            if !self.encode(c, scale, behind, quads) { return false }
        }
        flush(quads, ops, &mut from);
        true
    }

    fn run(&self, quads: &[Quad], ops: &[Op]) {
        let target = self.target.as_ref().unwrap();
        let view = target.create_view(&Default::default());
        // The frame itself, as something to blur.
        let whole = ops.iter().any(|o| matches!(o, Op::Blur { from: None, .. })).then(|| self.binding(&view));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let begin = |encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, clear: bool, pipeline: &wgpu::RenderPipeline| {
            let load = if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            }).forget_lifetime();
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, self.quads.slice(..));
            pass
        };
        let (mut region, mut open, mut pass): ([u32; 4], Vec<usize>, Option<wgpu::RenderPass>) = ([0; 4], Vec::new(), None);
        for op in ops {
            match op {
                Op::Region(at) => { region = *at; if let Some(p) = &mut pass { p.set_scissor_rect(at[0], at[1], at[2], at[3]) } }
                Op::Open(sheet) => { drop(pass.take()); open.push(*sheet); drop(begin(&mut encoder, &self.sheets[*sheet].view, true, &self.pipeline)) }
                Op::Close => { drop(pass.take()); open.pop(); }
                Op::Blur { from, steps, spread } => {
                    drop(pass.take());
                    let mut of = match from.or(open.last().copied()) { Some(s) => &self.sheets[s].bind, None => whole.as_ref().unwrap() };
                    for (i, (quad, to)) in steps.iter().enumerate() {
                        let mut p = begin(&mut encoder, &self.sheets[*to].view, true, if i < *spread { &self.halve } else { &self.spread });
                        p.set_bind_group(0, of, &[]);
                        p.draw(0..4, *quad..quad + 1);
                        of = &self.sheets[*to].bind;
                    }
                }
                Op::Quads(range) => {
                    let p = pass.get_or_insert_with(|| {
                        let mut p = begin(&mut encoder, open.last().map_or(&view, |s| &self.sheets[*s].view), false, &self.pipeline);
                        p.set_scissor_rect(region[0], region[1], region[2], region[3]);
                        p
                    });
                    // One draw, unless there are pictures to change textures for.
                    let mut from = range.start;
                    for run in quads[range.start as usize..range.end as usize].chunk_by(|a, b| a.extra[2] == b.extra[2]) {
                        let id = run[0].extra[2] as u32;
                        let bind = if id >= SHEETS { &self.sheets[(id - SHEETS) as usize].bind } else { self.pictures.get(&id).unwrap_or(&self.bind) };
                        p.set_bind_group(0, bind, &[]);
                        p.draw(0..4, from..from + run.len() as u32);
                        from += run.len() as u32;
                    }
                }
            }
        }
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}
