//! The wgpu renderer: one pipeline, one instanced draw per damaged region, into a texture that keeps
//! the last frame. Everything else only sees `Backend`, so another rasterizer can take its place.
use crate::{Str, paint::{Cmd, Item}, stage::Drawn, theme::Color};
use alloc::{collections::BTreeMap, vec::Vec};
use core::ops::Range;
use parley::PositionedLayoutItem;
use skrifa::{FontRef, GlyphId, MetadataProvider, instance::Size, outline::{DrawSettings, OutlinePen}, raw::types::F2Dot14};
use zeno::{Command, PathBuilder};

pub trait Backend {
    /// Draws one frame. Only `damage` may differ from the last one.
    fn draw(&mut self, frame: &Drawn);
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad { rect: [f32; 4], uv: [f32; 4], color: [f32; 4], clip: [f32; 4], shape: [f32; 4], bounds: [f32; 4], extra: [f32; 4] }

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
enum Mask {
    /// Font, glyph, size and quarter-pixel offset.
    Glyph { font: u64, index: u32, glyph: u32, size: u32, coords: Vec<i16>, sub: u8 },
    Icon { path: Str, size: u32, stroke: u32 },
}
#[derive(Clone, Copy)]
struct Spot { x: u32, y: u32, w: u32, h: u32, left: i32, top: i32 }

const ATLAS: u32 = 2048;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    screen: wgpu::Buffer,
    atlas: wgpu::Texture,
    quads: wgpu::Buffer,
    format: wgpu::TextureFormat,
    pub target: Option<wgpu::Texture>,
    masks: BTreeMap<Mask, Spot>,
    shelf: (u32, u32, u32),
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
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width: ATLAS, height: ATLAS, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[], texture_binding_view_dimension: None,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: screen.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())) },
            ],
        });
        let quads = Self::buffer(&device, 256);
        Gpu { device, queue, pipeline, bind, screen, atlas, quads, format, target: None, masks: BTreeMap::new(), shelf: (0, 0, 0), stats: (0, 0) }
    }
    pub fn device(&self) -> &wgpu::Device { &self.device }
    pub fn queue(&self) -> &wgpu::Queue { &self.queue }

    fn buffer(device: &wgpu::Device, quads: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (quads * size_of::<Quad>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    /// Finds a mask in the atlas, drawing it there first if needed. `None` means the atlas is full.
    fn spot(&mut self, key: Mask, make: impl FnOnce() -> Option<(Vec<u8>, zeno::Placement)>) -> Option<Spot> {
        if let Some(s) = self.masks.get(&key) { return Some(*s) }
        let Some((data, p)) = make() else { let s = Spot { x: 0, y: 0, w: 0, h: 0, left: 0, top: 0 }; self.masks.insert(key, s); return Some(s) };
        let (mut x, mut y, mut tall) = self.shelf;
        if x + p.width + 1 > ATLAS { (x, y, tall) = (0, y + tall + 1, 0) }
        if y + p.height + 1 > ATLAS { return None }
        self.shelf = (x + p.width + 1, y, tall.max(p.height));
        if p.width > 0 && p.height > 0 {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.atlas, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                &data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(p.width), rows_per_image: None },
                wgpu::Extent3d { width: p.width, height: p.height, depth_or_array_layers: 1 },
            );
        }
        let s = Spot { x, y, w: p.width, h: p.height, left: p.left, top: p.top };
        self.masks.insert(key, s);
        Some(s)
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
                Item::Text { text, x, y, color } => {
                    let color = paint(*color);
                    for line in text.layout.lines() {
                        for run in line.items() {
                            let PositionedLayoutItem::GlyphRun(run) = run else { continue };
                            let (font, size) = (run.run().font().clone(), run.run().font_size() * scale);
                            let coords: Vec<i16> = run.run().normalized_coords().iter().map(|c| c.to_bits()).collect();
                            for g in run.positioned_glyphs() {
                                let (gx, gy) = ((c.x + x + g.x) * scale, snap(c.y + y + g.y));
                                let quarter = libm::roundf(gx * 4.0) as i32;
                                let (px, sub) = (quarter.div_euclid(4), quarter.rem_euclid(4) as u8);
                                let key = Mask::Glyph { font: font.data.id(), index: font.index, glyph: g.id, size: size.to_bits(), coords: coords.clone(), sub };
                                let spot = self.spot(key, || {
                                    let f = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
                                    let mut pen = Pen(Vec::new());
                                    let coords: Vec<F2Dot14> = coords.iter().map(|c| F2Dot14::from_bits(*c)).collect();
                                    f.outline_glyphs().get(GlyphId::new(g.id))?.draw(DrawSettings::unhinted(Size::new(size), &coords[..]), &mut pen).ok()?;
                                    let mut mask = zeno::Mask::new(&pen.0[..]);
                                    let shift = (sub as f32 / 4.0, 0.0);
                                    Some(mask.offset(shift).render_offset(shift).render())
                                });
                                let Some(s) = spot else { return false };
                                if s.w > 0 { out.push(Quad { rect: [(px + s.left) as f32, gy + s.top as f32, s.w as f32, s.h as f32], uv: [s.x as f32, s.y as f32, s.w as f32, s.h as f32], color, ..base }) }
                            }
                        }
                    }
                }
                Item::Icon { path, x, y, size, stroke, color } => {
                    let px = size * scale;
                    let spot = self.spot(Mask::Icon { path: path.clone(), size: px.to_bits(), stroke: stroke.to_bits() }, || {
                        // Icon paths are drawn in the usual 24-unit box.
                        let mut m = zeno::Mask::new(&**path);
                        m.transform(Some(zeno::Transform::scale(px / 24.0, px / 24.0)));
                        if *stroke > 0.0 { m.style(zeno::Style::Stroke(zeno::Stroke { width: *stroke, start_cap: zeno::Cap::Round, end_cap: zeno::Cap::Round, join: zeno::Join::Round, ..Default::default() })); }
                        Some(m.render())
                    });
                    let Some(s) = spot else { return false };
                    if s.w > 0 { out.push(Quad { rect: [snap(c.x + x) + s.left as f32, snap(c.y + y) + s.top as f32, s.w as f32, s.h as f32], uv: [s.x as f32, s.y as f32, s.w as f32, s.h as f32], color: paint(*color), ..base }) }
                }
            }
        }
        true
    }
}

/// Glyph outlines, on their way to the rasteriser. Fonts count up from the baseline, masks count down.
struct Pen(Vec<Command>);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) { self.0.move_to((x, -y)); }
    fn line_to(&mut self, x: f32, y: f32) { self.0.line_to((x, -y)); }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) { self.0.quad_to((cx, -cy), (x, -y)); }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) { self.0.curve_to((ax, -ay), (bx, -by), (x, -y)); }
    fn close(&mut self) { self.0.close(); }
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
        let mut quads = Vec::new();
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
            self.shelf = (0, 0, 0);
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
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.quads.slice(..));
            for ([x, y, w, h], range) in regions { pass.set_scissor_rect(x, y, w, h); pass.draw(0..4, range) }
        }
        self.queue.submit([encoder.finish()]);
    }
}

