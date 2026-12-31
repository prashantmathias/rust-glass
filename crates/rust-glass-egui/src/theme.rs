//! Theme synchronization and geometry/color conversions between `rust-glass`
//! and `egui`.

use rust_glass::{Color, Rect, Theme, Vec2};

use crate::state;

/// Converts a [`rust_glass::Color`] (non-premultiplied sRGB) to an
/// [`egui::Color32`].
pub fn to_egui_color(c: Color) -> egui::Color32 {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgba_unmultiplied(ch(c.r), ch(c.g), ch(c.b), ch(c.a))
}

/// Converts an [`egui::Color32`] to a [`rust_glass::Color`] (non-premultiplied
/// sRGB).
pub fn from_egui_color(c: egui::Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

/// Converts an [`egui::Rect`] to a [`rust_glass::Rect`].
pub fn to_glass_rect(r: egui::Rect) -> Rect {
    Rect {
        min: rust_glass::vec2(r.min.x, r.min.y),
        max: rust_glass::vec2(r.max.x, r.max.y),
    }
}

/// Converts a [`rust_glass::Rect`] to an [`egui::Rect`].
pub fn to_egui_rect(r: Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.max.y))
}

/// Converts an [`egui::Vec2`] to a [`rust_glass::Vec2`].
pub fn to_glass_vec2(v: egui::Vec2) -> Vec2 {
    rust_glass::vec2(v.x, v.y)
}

/// Converts a [`rust_glass::Vec2`] to an [`egui::Vec2`].
pub fn to_egui_vec2(v: Vec2) -> egui::Vec2 {
    egui::vec2(v.x, v.y)
}

/// Applies `theme` to `ctx`, storing it for glass widgets and configuring
/// egui's visuals, corner radii, text colors, and spacing to match.
pub fn apply_theme(ctx: &egui::Context, theme: &Theme) {
    state::set_theme(ctx, theme.clone());

    let mut visuals = if theme.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let accent = to_egui_color(theme.accent);
    let corner = egui::CornerRadius::same(10);

    visuals.selection.bg_fill = accent;
    visuals.selection.stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
    visuals.hyperlink_color = accent;
    visuals.window_corner_radius = egui::CornerRadius::same(16);
    visuals.menu_corner_radius = egui::CornerRadius::same(12);
    visuals.widgets.noninteractive.corner_radius = corner;
    visuals.widgets.inactive.corner_radius = corner;
    visuals.widgets.hovered.corner_radius = corner;
    visuals.widgets.active.corner_radius = corner;
    visuals.widgets.open.corner_radius = corner;

    if theme.dark {
        let fg = egui::Color32::from_rgba_unmultiplied(245, 247, 250, 240);
        visuals.override_text_color = Some(fg);
        visuals.panel_fill = egui::Color32::from_rgba_unmultiplied(28, 30, 36, 220);
        visuals.window_fill = egui::Color32::from_rgba_unmultiplied(32, 34, 42, 230);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 26);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 42);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 58);
    } else {
        let fg = egui::Color32::from_rgba_unmultiplied(20, 22, 28, 235);
        visuals.override_text_color = Some(fg);
        visuals.panel_fill = egui::Color32::from_rgba_unmultiplied(245, 247, 250, 220);
        visuals.window_fill = egui::Color32::from_rgba_unmultiplied(250, 251, 253, 235);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgba_unmultiplied(0, 0, 0, 16);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgba_unmultiplied(0, 0, 0, 28);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgba_unmultiplied(0, 0, 0, 42);
    }

    if theme.increase_contrast {
        let stroke_color = if theme.dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 160)
        } else {
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 140)
        };
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, stroke_color);
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.5, stroke_color);
    }

    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(theme.spacing, theme.spacing * 0.8);
        style.spacing.interact_size.y = theme.control_height * 0.72;
        if theme.reduce_motion {
            style.animation_time = 0.0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_round_trip() {
        let c = Color::rgba(0.2, 0.4, 0.8, 0.6);
        let eg = to_egui_color(c);
        let back = from_egui_color(eg);
        assert!((c.r - back.r).abs() < 0.01);
        assert!((c.g - back.g).abs() < 0.01);
        assert!((c.b - back.b).abs() < 0.01);
        assert!((c.a - back.a).abs() < 0.01);
    }

    #[test]
    fn rect_and_vec_round_trip() {
        let r = egui::Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(110.0, 70.0));
        assert_eq!(to_egui_rect(to_glass_rect(r)), r);
        let v = egui::vec2(3.5, -7.25);
        assert_eq!(to_egui_vec2(to_glass_vec2(v)), v);
    }

    #[test]
    fn apply_theme_updates_visuals_and_state() {
        let ctx = egui::Context::default();
        let t = Theme { dark: true, accent: Color::ORANGE, ..Default::default() };
        apply_theme(&ctx, &t);
        assert!(ctx.global_style().visuals.dark_mode);
        assert_eq!(ctx.global_style().visuals.selection.bg_fill, to_egui_color(Color::ORANGE));
        assert!(state::theme(&ctx).dark);
    }
}
