//! The wgpu renderer: one pipeline, one instanced draw per damaged region, into a texture that keeps
//! the last frame. Everything else only sees `Backend`, so another rasterizer can take its place.
use crate::{Str, image::{self, Data}, paint::{Cmd, Item}, raster::Path, stage::Drawn, text::{self, Picture}, theme::Color};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;

pub trait Backend {
    /// Draws one frame. Only `damage` may differ from the last one.
    fn draw(&mut self, frame: &Drawn);
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad { rect: [f32; 4], uv: [f32; 4], color: [f32; 4], clip: [f32; 4], shape: [f32; 4], bounds: [f32; 4], extra: [f32; 4] }

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
enum Mask {
    /// `sub` is the quarter-pixel offset.
    Glyph { font: u16, weight: u16, id: u32, size: u32, sub: u8 },
    Icon { path: Str, size: u32, stroke: u32 },
}
#[derive(Clone, Copy)]
struct Spot { x: u32, y: u32, w: u32, h: u32, left: i32, top: i32, colored: bool }

const ATLAS: u32 = 2048;
const COLORS: u32 = 1024;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    screen: wgpu::Buffer,
    atlas: wgpu::Texture,
    /// Glyphs with colours of their own.
    colors: wgpu::Texture,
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
        let attributes: Vec<_> = (0..7).map(|i| wgpu::VertexAttribute { format: FLOATS, offset: i * 16, shader_location: i as u32 }).collect();
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Quad>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let screen = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let atlas = Self::texture(&device, (ATLAS, ATLAS), wgpu::TextureFormat::R8Unorm);
        // Only grows once there's an emoji to put in it.
        let colors = Self::texture(&device, (1, 1), wgpu::TextureFormat::Rgba8Unorm);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let bind = Self::bind(&device, &pipeline, &screen, &atlas, &colors, &sampler);
        let quads = Self::buffer(&device, 256);
        Gpu { device, queue, pipeline, bind, screen, atlas, colors, quads, format, target: None, masks: BTreeMap::new(), shelf: (0, 0, 0), color_shelf: (0, 0, 0), sampler, pictures: BTreeMap::new(), stats: (0, 0) }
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
    fn bind(device: &wgpu::Device, pipeline: &wgpu::RenderPipeline, screen: &wgpu::Buffer, atlas: &wgpu::Texture, colors: &wgpu::Texture, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&colors.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        })
    }
    fn buffer(device: &wgpu::Device, quads: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (quads * size_of::<Quad>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    /// Finds a mask in its atlas, drawing it there first if needed. `None` means the atlas is full.
    fn spot(&mut self, key: Mask, make: impl FnOnce() -> Option<Picture>) -> Option<Spot> {
        if let Some(s) = self.masks.get(&key) { return Some(*s) }
        let Some(Picture { mask: m, colored }) = make() else { let s = Spot { x: 0, y: 0, w: 0, h: 0, left: 0, top: 0, colored: false }; self.masks.insert(key, s); return Some(s) };
        if colored && self.colors.width() == 1 {
            self.colors = Self::texture(&self.device, (COLORS, COLORS), wgpu::TextureFormat::Rgba8Unorm);
            self.bind = Self::bind(&self.device, &self.pipeline, &self.screen, &self.atlas, &self.colors, &self.sampler);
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
        let s = Spot { x, y, w: m.w, h: m.h, left: m.left, top: m.top, colored };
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
        let bind = Self::bind(&self.device, &self.pipeline, &self.screen, &self.atlas, &texture, &self.sampler);
        self.pictures.insert(id, bind);
        Some(id)
    }

    /// Turns one element's items into device-pixel quads. False if the atlas ran out.
    fn encode(&mut self, c: &Cmd, scale: f32, out: &mut Vec<Quad>) -> bool {
        let snap = |v: f32| libm::roundf(v * scale);
        let clip = c.clip;
        let mut base = Quad {
            rect: [0.0; 4], uv: [0.0; 4], color: [0.0; 4],
            clip: [snap(clip.shape.x), snap(clip.shape.y), snap(clip.shape.right()) - snap(clip.shape.x), snap(clip.shape.bottom()) - snap(clip.shape.y)],
            shape: [0.0; 4],
            bounds: [snap(clip.rect.x), snap(clip.rect.y), snap(clip.rect.right()), snap(clip.rect.bottom())],
            extra: [clip.r * scale, 0.0, 0.0, 0.0],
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
                Item::Text { text, x, y, color, inks } => {
                    let (color, inks) = (paint(*color), inks.as_deref().unwrap_or_default());
                    // Only lines in sight: the rest of a long text costs nothing.
                    let top = c.clip.rect.y - c.y - y;
                    let mut fits = true;
                    text.glyphs_in(top..top + c.clip.rect.h, |g| {
                        let color = inks.partition_point(|i| i.0 <= g.at).checked_sub(1).map_or(color, |i| paint(inks[i].1));
                        if !fits { return }
                        let (gx, gy) = ((c.x + x + g.x) * scale, snap(c.y + y + g.y));
                        let quarter = libm::roundf(gx * 4.0) as i32;
                        let (px, sub) = (quarter.div_euclid(4), quarter.rem_euclid(4) as u8);
                        let size = g.px * scale;
                        let spot = self.spot(Mask::Glyph { font: g.font, weight: g.weight, id: g.id, size: size.to_bits(), sub }, || text::draw(&g, size, sub as f32 / 4.0));
                        let Some(s) = spot else { fits = false; return };
                        if s.w > 0 { out.push(s.quad((px + s.left) as f32, gy + s.top as f32, color, base)) }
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
                        Some(Picture { mask: if *stroke > 0.0 { p.stroke(stroke * k) } else { p.fill() }?, colored: false })
                    });
                    let Some(s) = spot else { return false };
                    if s.w > 0 { out.push(s.quad(snap(c.x + x) + s.left as f32, snap(c.y + y) + s.top as f32, paint(*color), base)) }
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[], texture_binding_view_dimension: None,
            }));
            self.queue.write_buffer(&self.screen, 0, bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]));
        }
        if !self.pictures.is_empty() { let held = image::held(); self.pictures.retain(|id, _| held.contains(id)) }
        let mut quads: Vec<Quad> = Vec::new();
        let mut regions: Vec<([u32; 4], Range<u32>)> = Vec::new();
        for retry in [false, true] {
            quads.clear();
            regions.clear();
            let fits = frame.damage.iter().all(|d| {
                let (x, y) = (libm::floorf(d.x * scale).max(0.0) as u32, libm::floorf(d.y * scale).max(0.0) as u32);
                let (r, b) = ((libm::ceilf(d.right() * scale) as u32).min(width), (libm::ceilf(d.bottom() * scale) as u32).min(height));
                if r <= x || b <= y { return true }
                let from = quads.len() as u32;
                let page = [x as f32, y as f32, (r - x) as f32, (b - y) as f32];
                quads.push(Quad { rect: page, uv: [0.0; 4], color: [1.0; 4], clip: page, shape: [0.0, 0.0, 0.0, 2.0], bounds: [0.0, 0.0, width as f32, height as f32], extra: [0.0; 4] });
                let near = d.grow(1.0);
                let ok = frame.frame.cmds.iter().filter(|c| c.bounds.intersect(near).area() > 0.0).all(|c| self.encode(c, scale, &mut quads));
                regions.push(([x, y, r - x, b - y], from..quads.len() as u32));
                ok
            });
            if fits || retry { break }
            // Start the atlas over with just what this frame needs.
            self.masks.clear();
            (self.shelf, self.color_shelf) = ((0, 0, 0), (0, 0, 0));
        }
        if self.quads.size() < (quads.len() * size_of::<Quad>()) as u64 { self.quads = Self::buffer(&self.device, quads.len().next_power_of_two()) }
        self.queue.write_buffer(&self.quads, 0, bytemuck::cast_slice(&quads));
        self.stats = (regions.len(), quads.len());

        let view = self.target.as_ref().unwrap().create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.quads.slice(..));
            for ([x, y, w, h], range) in regions {
                pass.set_scissor_rect(x, y, w, h);
                // One draw, unless there are pictures to change textures for.
                let mut from = range.start;
                for run in quads[range.start as usize..range.end as usize].chunk_by(|a, b| a.extra[2] == b.extra[2]) {
                    let bind = self.pictures.get(&(run[0].extra[2] as u32)).unwrap_or(&self.bind);
                    pass.set_bind_group(0, bind, &[]);
                    pass.draw(0..4, from..from + run.len() as u32);
                    from += run.len() as u32;
                }
            }
        }
        self.queue.submit([encoder.finish()]);
    }
}

