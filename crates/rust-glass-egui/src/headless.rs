//! Offscreen headless host for rendering `egui` + `rust-glass` frames without a
//! window (useful for integration tests and snapshots).

use rust_glass::{Color, FrameStats};

use crate::renderer::{Renderer, ScreenDescriptor};
use crate::state;

/// Headless GPU host for `rust-glass-egui`.
pub struct Headless {
    ctx: egui::Context,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    target: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    ppp: f32,
    time: f64,
    clear_color: Color,
}

impl Headless {
    /// Creates an offscreen host of `width` by `height` physical pixels at
    /// `pixels_per_point`.
    pub fn new(width: u32, height: u32, pixels_per_point: f32) -> Result<Self, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(desc.with_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|e| format!("no graphics adapter: {e}"))?;
        let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rust-glass-egui-headless"),
            required_features: features,
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("no graphics device: {e}"))?;

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer::new(device.clone(), queue.clone(), format);
        renderer.set_quality(rust_glass::Quality::Full);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rust_glass_egui_headless_target"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            ctx: egui::Context::default(),
            device,
            queue,
            renderer,
            target,
            view,
            size: (width, height),
            ppp: pixels_per_point.max(0.01),
            time: 0.0,
            clear_color: Color::rgb(0.1, 0.1, 0.12),
        })
    }

    /// Sets the clear color used behind egui content.
    pub fn set_clear_color(&mut self, color: Color) {
        self.clear_color = color;
    }

    /// Returns the underlying [`egui::Context`].
    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    /// Returns frame statistics from the last rendered frame.
    pub fn frame_stats(&self) -> FrameStats {
        self.renderer.frame_stats()
    }

    /// Advances time by `dt` seconds, runs `ui`, renders the frame, and waits
    /// for GPU completion and adaptive backdrop readbacks.
    pub fn step(
        &mut self,
        dt: f64,
        mut raw_input: egui::RawInput,
        mut ui: impl FnMut(&mut egui::Ui),
    ) {
        self.time += dt;
        raw_input.time = Some(self.time);
        if raw_input.screen_rect.is_none() {
            raw_input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(self.size.0 as f32 / self.ppp, self.size.1 as f32 / self.ppp),
            ));
        }
        let mut full_output = self.ctx.run_ui(raw_input, &mut ui);
        self.renderer.update_textures(&full_output.textures_delta);
        let paint_jobs = self.ctx.tessellate(full_output.shapes, self.ppp);
        let theme = state::theme(&self.ctx);
        let screen = ScreenDescriptor {
            size_in_pixels: [self.size.0, self.size.1],
            pixels_per_point: self.ppp,
        };
        self.renderer.render(
            &self.view,
            &screen,
            &paint_jobs,
            self.clear_color,
            &theme,
            self.time as f32,
        );
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        self.renderer.apply_stats(&self.ctx);
        self.renderer.free_textures(&full_output.textures_delta);
        full_output.textures_delta.clear();
    }

    /// Reads back the last rendered frame as tightly packed RGBA8 pixels.
    pub fn pixels(&self) -> Vec<u8> {
        let (w, h) = self.size;
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rust_glass_egui_readback"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        if let Ok(view) = buf.slice(..).get_mapped_range() {
            for y in 0..h {
                let start = (y * row) as usize;
                out.extend_from_slice(&view[start..start + (w * 4) as usize]);
            }
        }
        out
    }
}
