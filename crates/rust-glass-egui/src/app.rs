//! Minimal `winit` + `egui-winit` + `wgpu` application host for running
//! `rust-glass-egui` apps in a desktop window.

use std::sync::Arc;
use std::time::Instant;

use rust_glass::Color;
use rust_glass::winit::application::ApplicationHandler;
use rust_glass::winit::dpi::LogicalSize;
use rust_glass::winit::event::WindowEvent;
use rust_glass::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use rust_glass::winit::window::{Window, WindowId};

use crate::renderer::{Renderer, ScreenDescriptor};
use crate::state;
use crate::theme::apply_theme;

/// Options for [`run`].
#[derive(Clone, Debug)]
pub struct RunOptions {
    /// Window title.
    pub title: String,
    /// Initial logical width in points.
    pub width: f32,
    /// Initial logical height in points.
    pub height: f32,
    /// Clear color drawn behind egui content.
    pub clear_color: Color,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            title: "rust-glass-egui".into(),
            width: 960.0,
            height: 640.0,
            clear_color: Color::rgb(0.08, 0.09, 0.12),
        }
    }
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    renderer: Renderer,
    start: Instant,
}

struct Host<F> {
    options: RunOptions,
    ui: F,
    state: Option<WindowState>,
    error: Option<String>,
}

impl<F: FnMut(&mut egui::Ui)> ApplicationHandler for Host<F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(self.options.width, self.options.height));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(format!("failed to create window: {e}"));
                event_loop.exit();
                return;
            }
        };

        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(desc.with_env());
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                self.error = Some(format!("failed to create surface: {e}"));
                event_loop.exit();
                return;
            }
        };
        let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        })) {
            Ok(a) => a,
            Err(e) => {
                self.error = Some(format!("no graphics adapter: {e}"));
                event_loop.exit();
                return;
            }
        };
        let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rust-glass-egui"),
            required_features: features,
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        })) {
            Ok(pair) => pair,
            Err(e) => {
                self.error = Some(format!("no graphics device: {e}"));
                event_loop.exit();
                return;
            }
        };

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let mut config = match surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)) {
            Some(c) => c,
            None => {
                self.error = Some("the surface is not supported by the adapter".into());
                event_loop.exit();
                return;
            }
        };
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&device, &config);

        let egui_ctx = egui::Context::default();
        apply_theme(&egui_ctx, &rust_glass::Theme::default());
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let renderer = Renderer::new(device.clone(), queue.clone(), format);

        self.state = Some(WindowState {
            window,
            surface,
            config,
            device,
            queue,
            egui_ctx,
            egui_state,
            renderer,
            start: Instant::now(),
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(ws) = &mut self.state else { return };
        let resp = ws.egui_state.on_window_event(&ws.window, &event);
        if resp.repaint {
            ws.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    ws.config.width = size.width;
                    ws.config.height = size.height;
                    ws.surface.configure(&ws.device, &ws.config);
                    ws.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let raw_input = ws.egui_state.take_egui_input(&ws.window);
                let mut full_output = ws.egui_ctx.run_ui(raw_input, &mut self.ui);
                ws.egui_state.handle_platform_output(&ws.window, full_output.platform_output);

                ws.renderer.update_textures(&full_output.textures_delta);
                let ppp = full_output.pixels_per_point;
                let paint_jobs = ws.egui_ctx.tessellate(full_output.shapes, ppp);

                let output = match ws.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(t)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                    wgpu::CurrentSurfaceTexture::Lost
                    | wgpu::CurrentSurfaceTexture::Outdated => {
                        ws.surface.configure(&ws.device, &ws.config);
                        ws.window.request_redraw();
                        ws.renderer.free_textures(&full_output.textures_delta);
                        full_output.textures_delta.clear();
                        return;
                    }
                    _ => {
                        ws.renderer.free_textures(&full_output.textures_delta);
                        full_output.textures_delta.clear();
                        return;
                    }
                };

                let view = output.texture.create_view(&wgpu::TextureViewDescriptor::default());
                let theme = state::theme(&ws.egui_ctx);
                let screen = ScreenDescriptor {
                    size_in_pixels: [ws.config.width, ws.config.height],
                    pixels_per_point: ppp,
                };
                ws.renderer.render(
                    &view,
                    &screen,
                    &paint_jobs,
                    self.options.clear_color,
                    &theme,
                    ws.start.elapsed().as_secs_f32(),
                );
                ws.window.pre_present_notify();
                ws.queue.present(output);
                ws.renderer.apply_stats(&ws.egui_ctx);
                ws.renderer.free_textures(&full_output.textures_delta);
                full_output.textures_delta.clear();

                if let Some(vp) = full_output.viewport_output.get(&egui::ViewportId::ROOT)
                    && !vp.repaint_delay.is_zero()
                {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(
                        Instant::now() + vp.repaint_delay.min(std::time::Duration::from_secs(60)),
                    ));
                } else {
                    ws.window.request_redraw();
                }
            }
            _ => {}
        }
        let _ = (&ws.device, &ws.queue);
    }
}

/// Runs an `egui` app rendered by `rust-glass-egui` in a native window.
pub fn run(options: RunOptions, ui: impl FnMut(&mut egui::Ui) + 'static) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("failed to create event loop: {e}"))?;
    let mut host = Host { options, ui, state: None, error: None };
    event_loop.run_app(&mut host).map_err(|e| format!("event loop error: {e}"))?;
    if let Some(err) = host.error { Err(err) } else { Ok(()) }
}
