//! Low-level rendering hooks for embedding `rust-glass` glass inside an
//! external `wgpu` renderer (such as `rust-glass-egui`).
//!
//! External draw calls are interleaved with [`Glass`] elements via
//! [`FrameBuilder::push_external`] and [`FrameBuilder::push_glass`]. During
//! [`GlassRenderer::render`], the pass planner splits the frame around glass
//! elements, copies and blurs the backdrop behind each pass, measures adaptive
//! backdrop statistics, and invokes your draw callback for each external item
//! in order.

use crate::color::Color;
use crate::geometry::{Rect, Vec2};
use crate::gpu::{FrameStats, PAD, Quality, Renderer};
use crate::material::Glass;
use crate::paint::{Cmd, Paint};
use crate::theme::Theme;

/// Texture format of the offscreen scene buffer that external draw callbacks
/// render into.
///
/// Blending is performed in gamma-encoded sRGB space with premultiplied alpha.
pub const SCENE_FORMAT: wgpu::TextureFormat = crate::gpu::SCENE_FORMAT;

/// Returns the padded pixel dimensions of the internal scene texture for a
/// target of `width` by `height` physical pixels.
///
/// External vertex shaders that map positions directly to clip space should
/// divide by this padded size (in points) so coordinates align pixel-for-pixel
/// with `rust-glass` shapes and glass.
pub fn scene_texture_size(width: u32, height: u32) -> [u32; 2] {
    [width.max(1).next_multiple_of(PAD), height.max(1).next_multiple_of(PAD)]
}

/// Builds a frame mixing external draw calls with [`Glass`] elements.
pub struct FrameBuilder {
    paint: Paint,
}

impl Default for FrameBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameBuilder {
    /// Creates an empty frame builder.
    pub fn new() -> Self {
        let mut paint = Paint::default();
        paint.data.light = [-0.5, -0.866_025_4];
        Self { paint }
    }

    /// Starts a new frame at `pixels_per_point` with `clear` as the background
    /// color.
    pub fn begin(&mut self, pixels_per_point: f32, clear: Color) {
        self.paint.begin(pixels_per_point.max(0.01));
        self.paint.data.ppp = pixels_per_point.max(0.01);
        self.paint.data.clear = clear.to_array();
    }

    /// Copies the material and appearance settings of `theme` into this frame.
    pub fn apply_theme(&mut self, theme: &Theme) {
        self.paint.dark = theme.dark;
        self.paint.glass_tint = theme.glass_tint;
        self.paint.reduce_transparency = theme.reduce_transparency;
        self.paint.increase_contrast = theme.increase_contrast;
    }

    /// Sets the direction towards the light source (normalized automatically).
    pub fn set_light(&mut self, light: Vec2) {
        let len = light.length();
        if len > 1e-5 {
            let n = light / len;
            self.paint.data.light = [n.x, n.y];
        }
    }

    /// Sets the frame time in seconds.
    pub fn set_time(&mut self, time: f32) {
        self.paint.data.time = time;
    }

    /// Sets the rendering [`Quality`] mode for this frame.
    pub fn set_quality(&mut self, quality: Quality) {
        self.paint.data.quality = quality;
    }

    /// Adds an external draw command identified by `index`.
    ///
    /// `bounds_px` is `[x0, y0, x1, y1]` in physical pixels. `hash` summarizes
    /// the command's contents for damage tracking; changing it invalidates any
    /// glass that overlaps `bounds_px`.
    pub fn push_external(&mut self, index: u32, bounds_px: [f32; 4], hash: u64) {
        self.paint.data.cmds.push(Cmd::External { index, bounds: bounds_px, hash });
    }

    /// Adds a [`Glass`] element clipped to `clip_pt` (in logical points) with
    /// overall `opacity` (0 to 1).
    pub fn push_glass(&mut self, glass: &Glass, clip_pt: Rect, opacity: f32) {
        self.paint.push_glass_direct(glass, clip_pt, opacity, None);
    }

    /// Adds a [`Glass`] element clipped to `clip_pt` (in logical points) with
    /// overall `opacity` (0 to 1) and an optional adaptive backdrop probe key.
    ///
    /// When `stat_key` is `Some(k)`, the renderer measures the brightness and
    /// variation of the backdrop behind the glass and reports `(k, mean, dev)`
    /// from [`GlassRenderer::poll_stats`].
    pub fn push_glass_with_probe(
        &mut self,
        glass: &Glass,
        clip_pt: Rect,
        opacity: f32,
        stat_key: Option<u64>,
    ) {
        self.paint.push_glass_direct(glass, clip_pt, opacity, stat_key);
    }
}

/// Multi-pass glass renderer backed by an existing `wgpu::Device` and
/// `wgpu::Queue`.
pub struct GlassRenderer(Renderer);

impl GlassRenderer {
    /// Creates a renderer that presents into textures of `output_format`.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, output_format: wgpu::TextureFormat) -> Self {
        Self(Renderer::new_with_device(device, queue, output_format))
    }

    /// Renders `frame` into `target` of size `width` by `height` physical
    /// pixels.
    ///
    /// `draw_external` is called inside the scene render pass for each command
    /// added via [`FrameBuilder::push_external`], with its `index`, the active
    /// `wgpu::RenderPass`, and the current damage scissor rect
    /// `[x, y, width, height]` in physical pixels.
    pub fn render(
        &mut self,
        frame: &FrameBuilder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        draw_external: impl FnMut(u32, &mut wgpu::RenderPass<'_>, [u32; 4]),
    ) {
        self.0.render_with(&frame.paint.data, target, width, height, draw_external);
    }

    /// Collects completed adaptive backdrop measurements as
    /// `(key, mean_luma, deviation)`.
    pub fn poll_stats(&mut self) -> &[(u64, f32, f32)] {
        self.0.poll_stats()
    }

    /// Returns `true` if backdrop measurement readbacks are still in flight.
    pub fn stats_pending(&self) -> bool {
        self.0.stats_pending()
    }

    /// Returns statistics from the most recently rendered frame.
    pub fn frame_stats(&self) -> FrameStats {
        self.0.frame_stats
    }

    /// Marks the cached scene texture invalid so the next frame redraws in full.
    pub fn invalidate_damage(&mut self) {
        self.0.invalidate_damage();
    }

    /// Draws every frame in full when `on` is `true`, disabling damage tracking.
    pub fn set_full_redraw(&mut self, on: bool) {
        self.0.set_full_redraw(on);
    }

    /// Draws the inside of large blurred glass at half resolution when `on` is
    /// `true`.
    pub fn set_half_resolution(&mut self, on: bool) {
        self.0.set_half_resolution(on);
    }

    /// Sets how far glass may simplify to keep up with the display.
    pub fn set_quality(&mut self, quality: Quality) {
        self.0.set_quality(quality);
    }
}
