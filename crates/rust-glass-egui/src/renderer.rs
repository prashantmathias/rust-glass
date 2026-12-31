//! Renderer that interleaves egui's tessellated output with `rust-glass`
//! multi-pass Liquid Glass rendering.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use bytemuck::{Pod, Zeroable};
use rust_glass::render::{FrameBuilder, GlassRenderer, SCENE_FORMAT, scene_texture_size};
use rust_glass::{Color, FrameStats, Quality, Theme};

use crate::paint::GlassPaint;
use crate::state;
use crate::theme::to_glass_rect;

/// Screen dimensions and scale factor for a frame.
#[derive(Clone, Copy, Debug)]
pub struct ScreenDescriptor {
    /// Physical pixel dimensions `[width, height]` of the render target.
    pub size_in_pixels: [u32; 2],
    /// High-DPI scale factor (physical pixels per logical point).
    pub pixels_per_point: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Locals {
    screen_size: [f32; 2],
    _pad: [f32; 2],
}

struct TextureEntry {
    texture: Option<wgpu::Texture>,
    bind_group: wgpu::BindGroup,
    options: Option<epaint::textures::TextureOptions>,
}

enum ExternalDraw {
    Mesh {
        texture_id: egui::TextureId,
        vertex_offset: u64,
        vertex_len: u64,
        index_offset: u64,
        index_len: u64,
        index_count: u32,
        scissor: [u32; 4],
    },
    Clear {
        scissor: [u32; 4],
    },
}

struct Growable {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl Growable {
    fn new(
        device: &wgpu::Device,
        label: &'static str,
        usage: wgpu::BufferUsages,
        size: u64,
    ) -> Self {
        let size = size.max(64).next_power_of_two();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { buffer, usage, label }
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let needed = bytes.len() as u64;
        if needed > self.buffer.size() {
            let cap = needed.next_power_of_two();
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: self.usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(&self.buffer, 0, bytes);
    }
}

/// Renders egui [`egui::ClippedPrimitive`]s and [`GlassPaint`] callbacks using
/// `rust-glass`'s multi-pass scene, blur, probe, and present pipeline.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    glass: GlassRenderer,
    frame: FrameBuilder,
    mesh_pipeline: wgpu::RenderPipeline,
    clear_pipeline: wgpu::RenderPipeline,
    locals_buffer: wgpu::Buffer,
    locals_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    textures: HashMap<egui::TextureId, TextureEntry>,
    samplers: HashMap<epaint::textures::TextureOptions, wgpu::Sampler>,
    next_user_texture_id: u64,
    vertex_buffer: Growable,
    index_buffer: Growable,
    vertex_scratch: Vec<u8>,
    index_scratch: Vec<u8>,
    draws: Vec<ExternalDraw>,
}

impl Renderer {
    /// Creates a new renderer presenting to textures of `output_format`.
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        output_format: wgpu::TextureFormat,
    ) -> Self {
        let glass = GlassRenderer::new(device.clone(), queue.clone(), output_format);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rust_glass_egui_mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("egui_mesh.wgsl").into()),
        });

        let locals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rust_glass_egui_locals_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rust_glass_egui_texture_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let locals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rust_glass_egui_locals"),
            size: std::mem::size_of::<Locals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let locals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rust_glass_egui_locals_bg"),
            layout: &locals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: locals_buffer.as_entire_binding(),
            }],
        });

        let mesh_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rust_glass_egui_mesh_pl"),
            bind_group_layouts: &[Some(&locals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let vertex_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: 16,
                shader_location: 2,
            },
        ];

        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rust_glass_egui_mesh_pipeline"),
            layout: Some(&mesh_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<epaint::Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vertex_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let clear_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rust_glass_egui_clear_pl"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });

        let clear_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rust_glass_egui_clear_pipeline"),
            layout: Some(&clear_pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_clear"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_clear"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let vertex_buffer = Growable::new(
            &device,
            "rust_glass_egui_vertices",
            wgpu::BufferUsages::VERTEX,
            64 * 1024,
        );
        let index_buffer = Growable::new(
            &device,
            "rust_glass_egui_indices",
            wgpu::BufferUsages::INDEX,
            32 * 1024,
        );

        Self {
            device,
            queue,
            glass,
            frame: FrameBuilder::new(),
            mesh_pipeline,
            clear_pipeline,
            locals_buffer,
            locals_bind_group,
            texture_layout,
            textures: HashMap::new(),
            samplers: HashMap::new(),
            next_user_texture_id: 0,
            vertex_buffer,
            index_buffer,
            vertex_scratch: Vec::new(),
            index_scratch: Vec::new(),
            draws: Vec::new(),
        }
    }

    /// Uploads or patches a single egui texture delta.
    pub fn update_texture(&mut self, id: egui::TextureId, delta: &epaint::ImageDelta) {
        let width = delta.image.width() as u32;
        let height = delta.image.height() as u32;
        if width == 0 || height == 0 {
            return;
        }
        let data_bytes: &[u8] = match &delta.image {
            epaint::ImageData::Color(image) => bytemuck::cast_slice(image.pixels()),
        };
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let label = format!("rust_glass_egui_tex_{id:?}");

        let (texture, origin, bind_group) = if let Some(pos) = delta.pos {
            let entry = self
                .textures
                .remove(&id)
                .expect("tried to patch an egui texture that has not been allocated");
            let texture = entry.texture.expect("tried to patch a native user texture");
            let origin = wgpu::Origin3d { x: pos[0] as u32, y: pos[1] as u32, z: 0 };
            let bg = if entry.options == Some(delta.options) {
                Some(entry.bind_group)
            } else {
                None
            };
            (texture, origin, bg)
        } else {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            (texture, wgpu::Origin3d::ZERO, None)
        };

        let bind_group = bind_group.unwrap_or_else(|| {
            let sampler = self
                .samplers
                .entry(delta.options)
                .or_insert_with(|| create_sampler(&self.device, delta.options));
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&label),
                layout: &self.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        });

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            },
            data_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            size,
        );

        self.textures.insert(
            id,
            TextureEntry {
                texture: Some(texture),
                bind_group,
                options: Some(delta.options),
            },
        );
        self.glass.invalidate_damage();
    }

    /// Applies all texture creations and updates from `delta.set`.
    pub fn update_textures(&mut self, delta: &epaint::textures::TexturesDelta) {
        for (id, image_deltas) in &delta.set {
            for image_delta in image_deltas {
                self.update_texture(*id, image_delta);
            }
        }
    }

    /// Frees a texture previously allocated by [`Self::update_texture`] or
    /// [`Self::register_native_texture`].
    pub fn free_texture(&mut self, id: &egui::TextureId) {
        if let Some(entry) = self.textures.remove(id) {
            if let Some(tex) = entry.texture {
                tex.destroy();
            }
            self.glass.invalidate_damage();
        }
    }

    /// Frees all textures listed in `delta.free`.
    pub fn free_textures(&mut self, delta: &epaint::textures::TexturesDelta) {
        for id in &delta.free {
            self.free_texture(id);
        }
    }

    /// Registers an externally owned [`wgpu::TextureView`] as an egui user
    /// texture.
    pub fn register_native_texture(
        &mut self,
        view: &wgpu::TextureView,
        filter: wgpu::FilterMode,
    ) -> egui::TextureId {
        let id = egui::TextureId::User(self.next_user_texture_id);
        self.next_user_texture_id += 1;
        self.update_egui_texture_from_wgpu_texture(view, filter, id);
        id
    }

    /// Replaces the view bound to `id` with an externally owned
    /// [`wgpu::TextureView`].
    pub fn update_egui_texture_from_wgpu_texture(
        &mut self,
        view: &wgpu::TextureView,
        filter: wgpu::FilterMode,
        id: egui::TextureId,
    ) {
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rust_glass_egui_user_sampler"),
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rust_glass_egui_user_bg"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        self.textures.insert(
            id,
            TextureEntry { texture: None, bind_group, options: None },
        );
        self.glass.invalidate_damage();
    }

    /// Renders a tessellated egui frame into `target`, splitting passes around
    /// any [`GlassPaint`] callbacks so glass refracts and blurs what is behind
    /// it.
    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        screen: &ScreenDescriptor,
        paint_jobs: &[egui::ClippedPrimitive],
        clear_color: Color,
        theme: &Theme,
        time: f32,
    ) {
        let [w, h] = screen.size_in_pixels;
        if w == 0 || h == 0 {
            return;
        }
        let ppp = screen.pixels_per_point.max(0.01);
        let tex_size = scene_texture_size(w, h);

        self.frame.begin(ppp, clear_color);
        self.frame.apply_theme(theme);
        self.frame.set_time(time);

        self.vertex_scratch.clear();
        self.index_scratch.clear();
        self.draws.clear();

        let clip_to_scissor = |clip: egui::Rect| -> Option<[u32; 4]> {
            let x0 = (clip.min.x * ppp).floor().max(0.0) as u32;
            let y0 = (clip.min.y * ppp).floor().max(0.0) as u32;
            let x1 = (clip.max.x * ppp).ceil().max(0.0) as u32;
            let y1 = (clip.max.y * ppp).ceil().max(0.0) as u32;
            let x0 = x0.min(w);
            let y0 = y0.min(h);
            let x1 = x1.min(w);
            let y1 = y1.min(h);
            (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
        };

        for job in paint_jobs {
            match &job.primitive {
                epaint::Primitive::Mesh(mesh) => {
                    if mesh.vertices.is_empty() || mesh.indices.is_empty() {
                        continue;
                    }
                    let Some(scissor) = clip_to_scissor(job.clip_rect) else { continue };
                    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
                    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
                    for v in &mesh.vertices {
                        min_x = min_x.min(v.pos.x);
                        min_y = min_y.min(v.pos.y);
                        max_x = max_x.max(v.pos.x);
                        max_y = max_y.max(v.pos.y);
                    }
                    let bx0 = (min_x * ppp).max(scissor[0] as f32);
                    let by0 = (min_y * ppp).max(scissor[1] as f32);
                    let bx1 = (max_x * ppp).min((scissor[0] + scissor[2]) as f32);
                    let by1 = (max_y * ppp).min((scissor[1] + scissor[3]) as f32);
                    if bx1 <= bx0 || by1 <= by0 {
                        continue;
                    }
                    let bounds_px = [bx0, by0, bx1, by1];

                    let v_bytes: &[u8] = bytemuck::cast_slice(&mesh.vertices);
                    let i_bytes: &[u8] = bytemuck::cast_slice(&mesh.indices);
                    let hash = hash_mesh(mesh.texture_id, scissor, v_bytes, i_bytes);

                    let vertex_offset = self.vertex_scratch.len() as u64;
                    let vertex_len = v_bytes.len() as u64;
                    self.vertex_scratch.extend_from_slice(v_bytes);

                    let index_offset = self.index_scratch.len() as u64;
                    let index_len = i_bytes.len() as u64;
                    self.index_scratch.extend_from_slice(i_bytes);

                    let draw_index = self.draws.len() as u32;
                    self.draws.push(ExternalDraw::Mesh {
                        texture_id: mesh.texture_id,
                        vertex_offset,
                        vertex_len,
                        index_offset,
                        index_len,
                        index_count: mesh.indices.len() as u32,
                        scissor,
                    });
                    self.frame.push_external(draw_index, bounds_px, hash);
                }
                epaint::Primitive::Callback(cb) => {
                    if let Some(gp) = cb.callback.downcast_ref::<GlassPaint>() {
                        self.frame.push_glass_with_probe(
                            &gp.glass,
                            to_glass_rect(job.clip_rect),
                            gp.opacity,
                            gp.stat_key,
                        );
                    }
                }
                epaint::Primitive::Clear(rect) => {
                    let inter = job.clip_rect.intersect(*rect);
                    let Some(scissor) = clip_to_scissor(inter) else { continue };
                    let bounds_px = [
                        scissor[0] as f32,
                        scissor[1] as f32,
                        (scissor[0] + scissor[2]) as f32,
                        (scissor[1] + scissor[3]) as f32,
                    ];
                    let hash = hash_clear(scissor);
                    let draw_index = self.draws.len() as u32;
                    self.draws.push(ExternalDraw::Clear { scissor });
                    self.frame.push_external(draw_index, bounds_px, hash);
                }
            }
        }

        let locals = Locals {
            screen_size: [tex_size[0] as f32 / ppp, tex_size[1] as f32 / ppp],
            _pad: [0.0; 2],
        };
        self.queue.write_buffer(&self.locals_buffer, 0, bytemuck::bytes_of(&locals));
        self.vertex_buffer.upload(&self.device, &self.queue, &self.vertex_scratch);
        self.index_buffer.upload(&self.device, &self.queue, &self.index_scratch);

        let draws = &self.draws;
        let textures = &self.textures;
        let mesh_pipeline = &self.mesh_pipeline;
        let clear_pipeline = &self.clear_pipeline;
        let locals_bg = &self.locals_bind_group;
        let vbuf = &self.vertex_buffer.buffer;
        let ibuf = &self.index_buffer.buffer;

        self.glass.render(&self.frame, target, w, h, |index, rp, damage| {
            let Some(draw) = draws.get(index as usize) else { return };
            match draw {
                ExternalDraw::Mesh {
                    texture_id,
                    vertex_offset,
                    vertex_len,
                    index_offset,
                    index_len,
                    index_count,
                    scissor,
                } => {
                    let Some([sx, sy, sw, sh]) = intersect_scissor(*scissor, damage, tex_size)
                    else {
                        return;
                    };
                    let Some(tex) = textures.get(texture_id) else {
                        log::warn!("rust-glass-egui: missing texture {texture_id:?}");
                        return;
                    };
                    rp.set_scissor_rect(sx, sy, sw, sh);
                    rp.set_pipeline(mesh_pipeline);
                    rp.set_bind_group(0, locals_bg, &[]);
                    rp.set_bind_group(1, &tex.bind_group, &[]);
                    rp.set_vertex_buffer(0, vbuf.slice(*vertex_offset..vertex_offset + vertex_len));
                    rp.set_index_buffer(
                        ibuf.slice(*index_offset..index_offset + index_len),
                        wgpu::IndexFormat::Uint32,
                    );
                    rp.draw_indexed(0..*index_count, 0, 0..1);
                }
                ExternalDraw::Clear { scissor } => {
                    let Some([sx, sy, sw, sh]) = intersect_scissor(*scissor, damage, tex_size)
                    else {
                        return;
                    };
                    rp.set_scissor_rect(sx, sy, sw, sh);
                    rp.set_pipeline(clear_pipeline);
                    rp.draw(0..3, 0..1);
                }
            }
        });
    }

    /// Collects completed GPU backdrop measurements `(key, mean, deviation)`.
    pub fn poll_stats(&mut self) -> &[(u64, f32, f32)] {
        self.glass.poll_stats()
    }

    /// Polls completed backdrop measurements and applies them to `ctx`.
    pub fn apply_stats(&mut self, ctx: &egui::Context) {
        let stats = self.glass.poll_stats();
        state::apply_backdrop_stats(ctx, stats);
    }

    /// Returns statistics from the last rendered frame.
    pub fn frame_stats(&self) -> FrameStats {
        self.glass.frame_stats()
    }

    /// Returns `true` if GPU backdrop measurements are still in flight.
    pub fn stats_pending(&self) -> bool {
        self.glass.stats_pending()
    }

    /// Draws every frame in full when `on` is `true`.
    pub fn set_full_redraw(&mut self, on: bool) {
        self.glass.set_full_redraw(on);
    }

    /// Draws the inside of large blurred glass at half resolution when `on` is
    /// `true`.
    pub fn set_half_resolution(&mut self, on: bool) {
        self.glass.set_half_resolution(on);
    }

    /// Sets how far glass may simplify to keep up with the display.
    pub fn set_quality(&mut self, quality: Quality) {
        self.glass.set_quality(quality);
    }
}

fn create_sampler(
    device: &wgpu::Device,
    options: epaint::textures::TextureOptions,
) -> wgpu::Sampler {
    let mag_filter = match options.magnification {
        epaint::textures::TextureFilter::Nearest => wgpu::FilterMode::Nearest,
        epaint::textures::TextureFilter::Linear => wgpu::FilterMode::Linear,
    };
    let min_filter = match options.minification {
        epaint::textures::TextureFilter::Nearest => wgpu::FilterMode::Nearest,
        epaint::textures::TextureFilter::Linear => wgpu::FilterMode::Linear,
    };
    let address_mode = match options.wrap_mode {
        epaint::textures::TextureWrapMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        epaint::textures::TextureWrapMode::Repeat => wgpu::AddressMode::Repeat,
        epaint::textures::TextureWrapMode::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("rust_glass_egui_sampler"),
        mag_filter,
        min_filter,
        address_mode_u: address_mode,
        address_mode_v: address_mode,
        ..Default::default()
    })
}

fn intersect_scissor(a: [u32; 4], b: [u32; 4], limit: [u32; 2]) -> Option<[u32; 4]> {
    let x0 = a[0].max(b[0]).min(limit[0]);
    let y0 = a[1].max(b[1]).min(limit[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]).min(limit[0]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]).min(limit[1]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

fn hash_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn hash_mesh(
    texture_id: egui::TextureId,
    scissor: [u32; 4],
    v_bytes: &[u8],
    i_bytes: &[u8],
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    texture_id.hash(&mut hasher);
    scissor.hash(&mut hasher);
    let h = hasher.finish();
    let h = hash_bytes(h, v_bytes);
    hash_bytes(h, i_bytes)
}

fn hash_clear(scissor: [u32; 4]) -> u64 {
    hash_bytes(0xcbf2_9ce4_8422_2325, bytemuck::cast_slice(&scissor))
}
