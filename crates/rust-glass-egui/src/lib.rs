//! Liquid Glass rendering and widgets for `egui`, powered by `rust-glass`.
//!
//! [`Renderer`] takes tessellated `egui` output and interleaves it with
//! [`GlassPaint`] callbacks inside `rust-glass`'s multi-pass scene, blur,
//! adaptive-probe, and present pipeline. Glass refracts and blurs any `egui`
//! content drawn behind it, and `egui` widgets draw cleanly over glass.

#[cfg(feature = "winit")]
pub mod app;
pub mod headless;
pub mod paint;
pub mod renderer;
pub mod state;
pub mod theme;
pub mod widgets;

#[cfg(feature = "winit")]
pub use app::{RunOptions, run};
pub use egui;
pub use headless::Headless;
pub use paint::{GlassPaint, GlassPainterExt};
pub use renderer::{Renderer, ScreenDescriptor};
pub use rust_glass;
pub use state::{BackdropInfo, animate_spring, apply_backdrop_stats, backdrop, set_theme, theme};
pub use theme::{
    apply_theme, from_egui_color, to_egui_color, to_egui_rect, to_egui_vec2, to_glass_rect,
    to_glass_vec2,
};
pub use widgets::{
    GlassButton, GlassButtonKind, GlassPanel, GlassSegmented, GlassSlider, GlassToggle, GlassUiExt,
};

/// Everything an app typically needs: `use rust_glass_egui::prelude::*;`
pub mod prelude {
    #[cfg(feature = "winit")]
    pub use crate::app::{RunOptions, run};
    pub use crate::paint::{GlassPaint, GlassPainterExt};
    pub use crate::renderer::{Renderer, ScreenDescriptor};
    pub use crate::state::{
        BackdropInfo, animate_spring, apply_backdrop_stats, backdrop, set_theme, theme,
    };
    pub use crate::theme::apply_theme;
    pub use crate::widgets::{
        GlassButton, GlassButtonKind, GlassPanel, GlassSegmented, GlassSlider, GlassToggle,
        GlassUiExt,
    };
    pub use egui;
    pub use rust_glass::{Color, Corner, Glass, Material, Quality, Theme};
}
