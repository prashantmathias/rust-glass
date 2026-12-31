//! Paint callback payload and [`egui::Painter`] extensions for Liquid Glass.

use std::sync::Arc;

use rust_glass::{Corner, Glass, Material};

use crate::theme::{to_egui_rect, to_glass_rect};

/// Paint callback payload that carries a [`rust_glass::Glass`] element through
/// egui's tessellated shape list to [`crate::Renderer`].
#[derive(Clone, Debug)]
pub struct GlassPaint {
    /// The glass element to draw (in logical points).
    pub glass: Glass,
    /// Overall opacity multiplier from 0 to 1.
    pub opacity: f32,
    /// Optional backdrop measurement key for adaptive light/dark switching.
    pub stat_key: Option<u64>,
}

impl GlassPaint {
    /// Creates a new glass paint payload with full opacity.
    pub fn new(glass: Glass) -> Self {
        Self { glass, opacity: 1.0, stat_key: None }
    }

    /// Sets the overall opacity multiplier (clamped to `0.0..=1.0`).
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// Sets an adaptive backdrop measurement key.
    pub fn with_stat_key(mut self, stat_key: Option<u64>) -> Self {
        self.stat_key = stat_key;
        self
    }

    /// Turns this payload into an [`epaint::PaintCallback`] sized generously
    /// around the glass bounds so shadows and blur reach are not clipped by
    /// egui.
    pub fn into_callback(self) -> epaint::PaintCallback {
        let rect = to_egui_rect(self.glass.bounds().expand(64.0));
        epaint::PaintCallback { rect, callback: Arc::new(self) }
    }
}

/// Extension methods for painting Liquid Glass directly with [`egui::Painter`].
pub trait GlassPainterExt {
    /// Paints a [`Glass`] element at full opacity.
    fn glass(&self, glass: Glass);

    /// Paints a [`Glass`] element with the given opacity (0 to 1).
    fn glass_with_opacity(&self, glass: Glass, opacity: f32);

    /// Paints a [`Glass`] element with optional opacity and adaptive probe key.
    fn glass_probed(&self, glass: Glass, opacity: f32, stat_key: Option<u64>);

    /// Blurs whatever has been painted behind `rect` by `radius` points.
    fn blur(&self, rect: egui::Rect, corner: impl Into<Corner>, radius: f32);
}

impl GlassPainterExt for egui::Painter {
    fn glass(&self, glass: Glass) {
        self.glass_probed(glass, 1.0, None);
    }

    fn glass_with_opacity(&self, glass: Glass, opacity: f32) {
        self.glass_probed(glass, opacity, None);
    }

    fn glass_probed(&self, glass: Glass, opacity: f32, stat_key: Option<u64>) {
        if glass.presence <= 0.001 || glass.shapes.is_empty() || opacity <= 0.001 {
            return;
        }
        let cb = GlassPaint::new(glass).with_opacity(opacity).with_stat_key(stat_key).into_callback();
        self.add(epaint::Shape::Callback(cb));
    }

    fn blur(&self, rect: egui::Rect, corner: impl Into<Corner>, radius: f32) {
        if radius < 0.5 {
            return;
        }
        self.glass(Glass::new(to_glass_rect(rect), corner, Material::blur(radius)));
    }
}
