//! Idiomatic `egui` widgets rendered with Liquid Glass materials and spring
//! physics.

use std::ops::RangeInclusive;

use rust_glass::animation::Tuning;
use rust_glass::{Color, Corner, Glass, Material};

use crate::paint::{GlassPaint, GlassPainterExt};
use crate::state;
use crate::theme::{to_egui_color, to_glass_rect, to_glass_vec2};

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn fg_for_darkness(darkness: f32) -> egui::Color32 {
    if darkness > 0.52 {
        egui::Color32::from_rgba_unmultiplied(248, 250, 255, 242)
    } else {
        egui::Color32::from_rgba_unmultiplied(18, 20, 26, 238)
    }
}

/// A floating Liquid Glass container that sizes itself to its children and
/// paints its glass surface behind them.
pub struct GlassPanel {
    id: egui::Id,
    material: Material,
    corner: Corner,
    inner_margin: egui::Margin,
    adaptive: bool,
    darkness: Option<f32>,
}

impl GlassPanel {
    /// Creates a panel with [`Material::THICK`] and rounded corners.
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: egui::Id::unique(id),
            material: Material::THICK,
            corner: Corner::Radius(20.0),
            inner_margin: egui::Margin::same(16),
            adaptive: false,
            darkness: None,
        }
    }

    /// Overrides the glass [`Material`].
    pub fn material(mut self, material: Material) -> Self {
        self.material = material;
        self
    }

    /// Sets the corner shape.
    pub fn corner(mut self, corner: impl Into<Corner>) -> Self {
        self.corner = corner.into();
        self
    }

    /// Sets uniform inner padding in points.
    pub fn inner_margin(mut self, margin: f32) -> Self {
        self.inner_margin = egui::Margin::same(margin.round().clamp(0.0, i8::MAX as f32) as i8);
        self
    }

    /// Enables adaptive light/dark sampling of the backdrop behind the panel.
    pub fn adaptive(mut self, adaptive: bool) -> Self {
        self.adaptive = adaptive;
        self
    }

    /// Forces light (`0.0`) or dark (`1.0`) glass appearance.
    pub fn darkness(mut self, darkness: f32) -> Self {
        self.darkness = Some(darkness.clamp(0.0, 1.0));
        self
    }

    /// Shows the panel contents inside `ui`, drawing the glass behind them.
    pub fn show<R>(
        self,
        ui: &mut egui::Ui,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let slot = ui.painter().add(epaint::Shape::Noop);
        let frame = egui::Frame::NONE.inner_margin(self.inner_margin);
        let inner = frame.show(ui, add_contents);
        let info = state::backdrop(ui.ctx(), self.id, self.adaptive);
        let mut glass = Glass::new(to_glass_rect(inner.response.rect), self.corner, self.material);
        glass.shadow_boost = info.shadow_boost;
        if let Some(d) = self.darkness {
            glass = glass.darkness(d);
        } else if info.stat_key.is_some() {
            glass = glass.darkness(info.darkness);
        }
        let cb = GlassPaint::new(glass).with_stat_key(info.stat_key).into_callback();
        ui.painter().set(slot, epaint::Shape::Callback(cb));
        inner
    }
}

/// Visual style of a [`GlassButton`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlassButtonKind {
    /// Regular translucent glass.
    Regular,
    /// Accent-tinted glass for the primary action.
    Prominent,
    /// Clear glass for controls over photos or vivid gradients.
    Clear,
    /// Glass tinted with a custom color.
    Tinted(Color),
}

/// A Liquid Glass push button with spring press swell and pointer glow.
pub struct GlassButton<'a> {
    label: &'a str,
    kind: GlassButtonKind,
    corner: Corner,
    min_size: egui::Vec2,
    selected: bool,
    adaptive: bool,
}

impl<'a> GlassButton<'a> {
    /// Creates a regular glass button with `label`.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            kind: GlassButtonKind::Regular,
            corner: Corner::Capsule,
            min_size: egui::vec2(64.0, 34.0),
            selected: false,
            adaptive: false,
        }
    }

    /// Uses the theme's accent color.
    pub fn prominent(mut self) -> Self {
        self.kind = GlassButtonKind::Prominent;
        self
    }

    /// Uses clear glass.
    pub fn clear(mut self) -> Self {
        self.kind = GlassButtonKind::Clear;
        self
    }

    /// Tints the glass with `color`.
    pub fn tinted(mut self, color: Color) -> Self {
        self.kind = GlassButtonKind::Tinted(color);
        self
    }

    /// Sets the corner shape (default: [`Corner::Capsule`]).
    pub fn corner(mut self, corner: impl Into<Corner>) -> Self {
        self.corner = corner.into();
        self
    }

    /// Sets the minimum button size in logical points.
    pub fn min_size(mut self, min_size: egui::Vec2) -> Self {
        self.min_size = min_size;
        self
    }

    /// Highlights the button as selected.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Enables adaptive light/dark sampling of the backdrop.
    pub fn adaptive(mut self, adaptive: bool) -> Self {
        self.adaptive = adaptive;
        self
    }
}

impl egui::Widget for GlassButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let theme = state::theme(ui.ctx());
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let galley =
            ui.painter().layout_no_wrap(self.label.to_owned(), font_id, egui::Color32::WHITE);
        let pad_x = 16.0;
        let pad_y = 7.0;
        let desired = egui::vec2(
            (galley.size().x + pad_x * 2.0).max(self.min_size.x),
            (galley.size().y + pad_y * 2.0).max(self.min_size.y).max(theme.control_height * 0.9),
        );
        let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let ctx = ui.ctx();
        let hover =
            state::animate_spring(ctx, response.id.with("hover"), response.hovered() as u8 as f32, Tuning::SNAP);
        let press =
            state::animate_spring(ctx, response.id.with("press"), response.is_pointer_button_down_on() as u8 as f32, Tuning::PRESS);
        let info = state::backdrop(ctx, response.id, self.adaptive);

        let scale = 1.0 + press * 0.06 + hover * 0.015;
        let draw_rect = egui::Rect::from_center_size(rect.center(), rect.size() * scale);

        let (material, label_color) = match self.kind {
            GlassButtonKind::Regular => {
                let m = if self.selected {
                    theme.regular.tinted(theme.accent.alpha(0.32))
                } else {
                    theme.regular
                };
                (m, fg_for_darkness(info.darkness))
            }
            GlassButtonKind::Prominent => {
                (theme.regular.tinted(theme.accent.alpha(0.88)), egui::Color32::WHITE)
            }
            GlassButtonKind::Clear => (theme.clear, fg_for_darkness(info.darkness)),
            GlassButtonKind::Tinted(color) => (theme.regular.tinted(color), egui::Color32::WHITE),
        };

        let mut glass = Glass::new(to_glass_rect(draw_rect), self.corner, material);
        glass.brightness = hover * 0.08 + press * 0.14;
        glass.shadow_boost = info.shadow_boost;
        if info.stat_key.is_some() {
            glass = glass.darkness(info.darkness);
        }
        if press > 0.01
            && let Some(pos) = response.interact_pointer_pos()
        {
            glass = glass.glow(to_glass_vec2(pos.to_vec2()), press);
        }

        ui.painter().glass_probed(glass, 1.0, info.stat_key);

        let text_pos = draw_rect.center() - galley.size() * 0.5;
        ui.painter().galley(text_pos, galley, label_color);

        response
    }
}

/// A Liquid Glass on/off toggle switch with a spring-animated lens thumb.
pub struct GlassToggle<'a> {
    value: &'a mut bool,
    label: &'a str,
    adaptive: bool,
}

impl<'a> GlassToggle<'a> {
    /// Creates a toggle bound to `value` with an optional text `label`.
    pub fn new(value: &'a mut bool, label: &'a str) -> Self {
        Self { value, label, adaptive: false }
    }

    /// Enables adaptive light/dark sampling for the thumb glass.
    pub fn adaptive(mut self, adaptive: bool) -> Self {
        self.adaptive = adaptive;
        self
    }
}

impl egui::Widget for GlassToggle<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let theme = state::theme(ui.ctx());
        let track_w: f32 = 50.0;
        let track_h: f32 = 28.0;
        let gap = if self.label.is_empty() { 0.0 } else { 10.0 };
        let font_id = egui::TextStyle::Body.resolve(ui.style());
        let label_color = ui.visuals().text_color();
        let galley = (!self.label.is_empty())
            .then(|| ui.painter().layout_no_wrap(self.label.to_owned(), font_id, label_color));
        let label_w = galley.as_ref().map_or(0.0, |g| g.size().x);
        let desired = egui::vec2(track_w + gap + label_w, track_h.max(28.0));

        let (rect, mut response) = ui.allocate_exact_size(desired, egui::Sense::click());
        if response.clicked() {
            *self.value = !*self.value;
            response.mark_changed();
        }
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let ctx = ui.ctx();
        let pos = state::animate_spring(
            ctx,
            response.id.with("pos"),
            if *self.value { 1.0 } else { 0.0 },
            Tuning::BOUNCY,
        );
        let press = state::animate_spring(
            ctx,
            response.id.with("press"),
            response.is_pointer_button_down_on() as u8 as f32,
            Tuning::PRESS,
        );
        let info = state::backdrop(ctx, response.id, self.adaptive);

        let track_rect = egui::Rect::from_min_size(
            egui::pos2(rect.min.x, rect.center().y - track_h * 0.5),
            egui::vec2(track_w, track_h),
        );
        let off_fill = if theme.dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 52)
        } else {
            egui::Color32::from_rgba_unmultiplied(120, 120, 128, 64)
        };
        let on_fill = to_egui_color(Color::GREEN);
        let track_color = lerp_color(off_fill, on_fill, pos.clamp(0.0, 1.0));
        ui.painter().rect_filled(track_rect, egui::CornerRadius::same(14), track_color);

        let thumb_w = lerp(24.0, 32.0, press);
        let thumb_h = lerp(24.0, 28.0, press);
        let margin = 2.0;
        let travel = track_w - thumb_w - margin * 2.0;
        let thumb_cx = track_rect.min.x + margin + thumb_w * 0.5 + travel * pos.clamp(-0.08, 1.08);
        let thumb_rect = egui::Rect::from_center_size(
            egui::pos2(thumb_cx, track_rect.center().y),
            egui::vec2(thumb_w, thumb_h),
        );

        let material = if press > 0.05 {
            theme.regular.lerp(&theme.lens, press)
        } else {
            theme.regular
        };
        let mut glass = Glass::new(to_glass_rect(thumb_rect), Corner::Capsule, material);
        if info.stat_key.is_some() {
            glass = glass.darkness(info.darkness);
        }
        ui.painter().glass_probed(glass, 1.0, info.stat_key);

        if let Some(galley) = galley {
            let text_pos = egui::pos2(track_rect.max.x + gap, rect.center().y - galley.size().y * 0.5);
            ui.painter().galley(text_pos, galley, label_color);
        }

        response
    }
}

/// A Liquid Glass slider whose thumb swells into a refractive lens while
/// dragged.
pub struct GlassSlider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    width: f32,
    adaptive: bool,
}

impl<'a> GlassSlider<'a> {
    /// Creates a slider bound to `value` over `range`.
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self { value, range, width: 200.0, adaptive: false }
    }

    /// Sets the track width in logical points.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(60.0);
        self
    }

    /// Enables adaptive light/dark sampling for the thumb glass.
    pub fn adaptive(mut self, adaptive: bool) -> Self {
        self.adaptive = adaptive;
        self
    }
}

impl egui::Widget for GlassSlider<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let theme = state::theme(ui.ctx());
        let h = 28.0;
        let thumb_w_rest = 28.0;
        let desired = egui::vec2(self.width, h);
        let (rect, mut response) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());

        let min = *self.range.start();
        let max = *self.range.end();
        let span = (max - min).max(f32::EPSILON);
        let pad = thumb_w_rest * 0.5;
        let track_left = rect.min.x + pad;
        let track_right = rect.max.x - pad;
        let track_span = (track_right - track_left).max(1.0);

        if (response.dragged() || response.clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let t = ((pointer.x - track_left) / track_span).clamp(0.0, 1.0);
            let next = min + t * span;
            if (next - *self.value).abs() > f32::EPSILON {
                *self.value = next;
                response.mark_changed();
            }
        }

        if !ui.is_rect_visible(rect) {
            return response;
        }

        let ctx = ui.ctx();
        let t = ((*self.value - min) / span).clamp(0.0, 1.0);
        let active = response.dragged() || response.is_pointer_button_down_on();
        let lift = state::animate_spring(
            ctx,
            response.id.with("lift"),
            active as u8 as f32,
            Tuning::PRESS,
        );
        let info = state::backdrop(ctx, response.id, self.adaptive);

        let track_h = 6.0;
        let track_rect = egui::Rect::from_min_max(
            egui::pos2(track_left, rect.center().y - track_h * 0.5),
            egui::pos2(track_right, rect.center().y + track_h * 0.5),
        );
        let bg_track = if theme.dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 52)
        } else {
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 38)
        };
        ui.painter().rect_filled(track_rect, egui::CornerRadius::same(3), bg_track);

        let thumb_cx = track_left + track_span * t;
        let fill_rect = egui::Rect::from_min_max(
            track_rect.min,
            egui::pos2(thumb_cx, track_rect.max.y),
        );
        ui.painter().rect_filled(
            fill_rect,
            egui::CornerRadius::same(3),
            to_egui_color(theme.accent),
        );

        let thumb_w = lerp(thumb_w_rest, 38.0, lift);
        let thumb_h = lerp(20.0, 28.0, lift);
        let thumb_rect = egui::Rect::from_center_size(
            egui::pos2(thumb_cx, rect.center().y),
            egui::vec2(thumb_w, thumb_h),
        );
        let material = if lift > 0.05 {
            theme.regular.lerp(&theme.lens, lift)
        } else {
            theme.regular
        };
        let mut glass = Glass::new(to_glass_rect(thumb_rect), Corner::Capsule, material);
        if info.stat_key.is_some() {
            glass = glass.darkness(info.darkness);
        }
        ui.painter().glass_probed(glass, 1.0, info.stat_key);

        response
    }
}

/// A Liquid Glass segmented control with a spring-sliding selection pill.
pub struct GlassSegmented<'a> {
    id: egui::Id,
    selected: &'a mut usize,
    options: &'a [&'a str],
}

impl<'a> GlassSegmented<'a> {
    /// Creates a segmented control over `options` bound to `selected`.
    pub fn new(
        id: impl std::hash::Hash + std::fmt::Debug,
        selected: &'a mut usize,
        options: &'a [&'a str],
    ) -> Self {
        Self { id: egui::Id::unique(id), selected, options }
    }
}

impl egui::Widget for GlassSegmented<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let count = self.options.len();
        let h = 34.0;
        if count == 0 {
            return ui.allocate_exact_size(egui::vec2(0.0, h), egui::Sense::hover()).1;
        }

        let theme = state::theme(ui.ctx());
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let galleys: Vec<_> = self
            .options
            .iter()
            .map(|label| {
                ui.painter().layout_no_wrap((*label).to_owned(), font_id.clone(), egui::Color32::WHITE)
            })
            .collect();
        let max_label_w = galleys.iter().map(|g| g.size().x).fold(0.0f32, f32::max);
        let seg_w = (max_label_w + 26.0).max(56.0);
        let pad = 3.0;
        let total_w = seg_w * count as f32 + pad * 2.0;
        let (rect, mut response) = ui.allocate_exact_size(egui::vec2(total_w, h), egui::Sense::click());

        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let idx = ((pos.x - rect.min.x - pad) / seg_w).floor().clamp(0.0, (count - 1) as f32) as usize;
            if idx != *self.selected {
                *self.selected = idx;
                response.mark_changed();
            }
        }
        *self.selected = (*self.selected).min(count - 1);

        if !ui.is_rect_visible(rect) {
            return response;
        }

        let track_bg = if theme.dark {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24)
        } else {
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 18)
        };
        ui.painter().rect_filled(rect, egui::CornerRadius::same(17), track_bg);

        let anim_idx = state::animate_spring(
            ui.ctx(),
            self.id.with("sel"),
            *self.selected as f32,
            Tuning::SMOOTH,
        );
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(rect.min.x + pad + anim_idx * seg_w, rect.min.y + pad),
            egui::vec2(seg_w, h - pad * 2.0),
        );
        ui.painter().glass(Glass::new(to_glass_rect(pill_rect), Corner::Capsule, theme.regular));

        let fg = fg_for_darkness(if theme.dark { 1.0 } else { 0.0 });
        for (i, galley) in galleys.into_iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                egui::pos2(rect.min.x + pad + i as f32 * seg_w, rect.min.y),
                egui::vec2(seg_w, h),
            );
            let color = if i == *self.selected {
                fg
            } else {
                egui::Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 165)
            };
            let pos = cell.center() - galley.size() * 0.5;
            ui.painter().galley(pos, galley, color);
        }

        response
    }
}

/// Convenience methods on [`egui::Ui`] for adding Liquid Glass widgets.
pub trait GlassUiExt {
    /// Adds a regular [`GlassButton`].
    fn glass_button(&mut self, label: &str) -> egui::Response;
    /// Adds a prominent (accent-tinted) [`GlassButton`].
    fn glass_prominent_button(&mut self, label: &str) -> egui::Response;
    /// Adds a [`GlassToggle`].
    fn glass_toggle(&mut self, value: &mut bool, label: &str) -> egui::Response;
    /// Adds a [`GlassSlider`].
    fn glass_slider(&mut self, value: &mut f32, range: RangeInclusive<f32>) -> egui::Response;
    /// Shows a [`GlassPanel`] wrapping `add_contents`.
    fn glass_panel<R>(
        &mut self,
        id: impl std::hash::Hash + std::fmt::Debug,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R>;
}

impl GlassUiExt for egui::Ui {
    fn glass_button(&mut self, label: &str) -> egui::Response {
        self.add(GlassButton::new(label))
    }

    fn glass_prominent_button(&mut self, label: &str) -> egui::Response {
        self.add(GlassButton::new(label).prominent())
    }

    fn glass_toggle(&mut self, value: &mut bool, label: &str) -> egui::Response {
        self.add(GlassToggle::new(value, label))
    }

    fn glass_slider(&mut self, value: &mut f32, range: RangeInclusive<f32>) -> egui::Response {
        self.add(GlassSlider::new(value, range))
    }

    fn glass_panel<R>(
        &mut self,
        id: impl std::hash::Hash + std::fmt::Debug,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        GlassPanel::new(id).show(self, add_contents)
    }
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let ch = |x: u8, y: u8| lerp(x as f32, y as f32, t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}
