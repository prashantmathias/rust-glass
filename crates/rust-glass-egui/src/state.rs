//! Theme storage, spring animations, and adaptive backdrop state stored in
//! [`egui::Context`].

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use rust_glass::Theme;
use rust_glass::animation::{Spring, Tuning};

#[derive(Clone, Copy, Debug)]
struct SpringEntry {
    spring: Spring,
    last_time: f64,
}

#[derive(Clone, Copy, Debug)]
struct AdaptEntry {
    mean: f32,
    dev: f32,
    known: bool,
    is_dark: bool,
    dark: Spring,
    boost: Spring,
    last_time: f64,
}

impl Default for AdaptEntry {
    fn default() -> Self {
        Self {
            mean: 0.5,
            dev: 0.0,
            known: false,
            is_dark: false,
            dark: Spring::default(),
            boost: Spring::default(),
            last_time: 0.0,
        }
    }
}

#[derive(Default)]
struct GlassStateInner {
    theme: Theme,
    springs: HashMap<egui::Id, SpringEntry>,
    adapt: HashMap<u64, AdaptEntry>,
}

/// Shared per-context state for themes, springs, and adaptive backdrop stats.
#[derive(Clone, Default)]
struct GlassState(Arc<Mutex<GlassStateInner>>);

fn state(ctx: &egui::Context) -> GlassState {
    ctx.data_mut(|d| {
        let id = egui::Id::unique("rust_glass_egui_state");
        d.get_temp_mut_or_default::<GlassState>(id).clone()
    })
}

/// Returns a stable `u64` key derived from an [`egui::Id`].
pub fn id_key(id: egui::Id) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

/// Returns the current [`rust_glass::Theme`] associated with `ctx`.
pub fn theme(ctx: &egui::Context) -> Theme {
    let s = state(ctx);
    let inner = s.0.lock().unwrap();
    inner.theme.clone()
}

/// Stores `theme` in `ctx` without modifying egui's visuals. Prefer
/// [`crate::apply_theme`] to keep egui's visuals in sync.
pub fn set_theme(ctx: &egui::Context, theme: Theme) {
    let s = state(ctx);
    let mut inner = s.0.lock().unwrap();
    inner.theme = theme;
}

/// Advances a spring identified by `id` towards `target` using egui's frame
/// time and requests repaints while the spring is still moving.
///
/// Respects [`Theme::reduce_motion`].
pub fn animate_spring(ctx: &egui::Context, id: egui::Id, target: f32, tuning: Tuning) -> f32 {
    let now = ctx.input(|i| i.time);
    let s = state(ctx);
    let (value, moving) = {
        let mut inner = s.0.lock().unwrap();
        let effective_tuning =
            if inner.theme.reduce_motion { Tuning::new(0.14, 1.0) } else { tuning };
        let entry = inner.springs.entry(id).or_insert_with(|| SpringEntry {
            spring: Spring::new(target),
            last_time: now,
        });
        let dt = (now - entry.last_time).clamp(0.0, 0.1) as f32;
        entry.last_time = now;
        let moving = if dt > 0.0 {
            entry.spring.step(target, effective_tuning, dt)
        } else {
            (entry.spring.value - target).abs() > Spring::PRECISION
                || entry.spring.velocity.abs() > Spring::PRECISION
        };
        (entry.spring.value, moving)
    };
    if moving {
        ctx.request_repaint();
    }
    value
}

/// Resolved adaptive backdrop appearance for a glass element.
#[derive(Clone, Copy, Debug)]
pub struct BackdropInfo {
    /// Probe key to pass to [`crate::GlassPainterExt::glass_probed`], or
    /// `None` when adaptive probing is disabled.
    pub stat_key: Option<u64>,
    /// Smoothly animated darkness from `0.0` (light glass) to `1.0` (dark
    /// glass).
    pub darkness: f32,
    /// Extra shadow boost over high-contrast/busy backdrops (`0.0..=1.0`).
    pub shadow_boost: f32,
}

/// Queries and advances adaptive backdrop state for `id`.
///
/// When `adaptive` is `true` (or [`Theme::adaptive`] is enabled), returns a
/// `stat_key` for backdrop measurement and smoothly interpolates `darkness`
/// using hysteresis (`mean < 0.48` -> dark, `mean > 0.56` -> light).
pub fn backdrop(ctx: &egui::Context, id: egui::Id, adaptive: bool) -> BackdropInfo {
    let now = ctx.input(|i| i.time);
    let s = state(ctx);
    let key = id_key(id);
    let (info, moving) = {
        let mut inner = s.0.lock().unwrap();
        let theme_dark = inner.theme.dark;
        let use_adaptive = adaptive || inner.theme.adaptive;
        if !use_adaptive {
            return BackdropInfo {
                stat_key: None,
                darkness: if theme_dark { 1.0 } else { 0.0 },
                shadow_boost: 0.0,
            };
        }
        let reduce_motion = inner.theme.reduce_motion;
        let tuning = if reduce_motion { Tuning::new(0.14, 1.0) } else { Tuning::SNAP };
        let entry = inner.adapt.entry(key).or_insert_with(|| AdaptEntry {
            is_dark: theme_dark,
            dark: Spring::new(if theme_dark { 1.0 } else { 0.0 }),
            boost: Spring::new(0.0),
            last_time: now,
            ..Default::default()
        });
        let dt = (now - entry.last_time).clamp(0.0, 0.1) as f32;
        entry.last_time = now;
        let target_dark = if entry.known {
            if entry.is_dark { 1.0 } else { 0.0 }
        } else if theme_dark {
            1.0
        } else {
            0.0
        };
        let target_boost = if entry.known { (entry.dev * 2.5).clamp(0.0, 1.0) } else { 0.0 };
        let moving = if dt > 0.0 {
            let m1 = entry.dark.step(target_dark, tuning, dt);
            let m2 = entry.boost.step(target_boost, tuning, dt);
            m1 || m2
        } else {
            (entry.dark.value - target_dark).abs() > Spring::PRECISION
                || (entry.boost.value - target_boost).abs() > Spring::PRECISION
        };
        (
            BackdropInfo {
                stat_key: Some(key),
                darkness: entry.dark.value.clamp(0.0, 1.0),
                shadow_boost: entry.boost.value.clamp(0.0, 1.0),
            },
            moving,
        )
    };
    if moving {
        ctx.request_repaint();
    }
    info
}

/// Applies completed GPU backdrop statistics `(key, mean_luma, deviation)` to
/// `ctx`, updating adaptive light/dark hysteresis and requesting a repaint if
/// any element's appearance changed.
pub fn apply_backdrop_stats(ctx: &egui::Context, stats: &[(u64, f32, f32)]) {
    if stats.is_empty() {
        return;
    }
    let s = state(ctx);
    let mut changed = false;
    {
        let mut inner = s.0.lock().unwrap();
        for &(key, mean, dev) in stats {
            let entry = inner.adapt.entry(key).or_default();
            let prev_dark = entry.is_dark;
            let prev_known = entry.known;
            let prev_dev = entry.dev;
            entry.mean = mean;
            entry.dev = dev;
            entry.known = true;
            // Hysteresis prevents flickering near mid-gray backdrops.
            if !prev_known {
                entry.is_dark = mean < 0.52;
            } else if entry.is_dark && mean > 0.56 {
                entry.is_dark = false;
            } else if !entry.is_dark && mean < 0.48 {
                entry.is_dark = true;
            }
            if !prev_known || entry.is_dark != prev_dark || (dev - prev_dev).abs() > 0.04 {
                changed = true;
            }
        }
    }
    if changed {
        ctx.request_repaint();
    }
}

/// Returns whether a backdrop measurement has been recorded for `id` yet.
pub fn backdrop_known(ctx: &egui::Context, id: egui::Id) -> bool {
    let s = state(ctx);
    let key = id_key(id);
    let inner = s.0.lock().unwrap();
    inner.adapt.get(&key).is_some_and(|e| e.known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_over_time() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("test_spring");
        let mut val = 0.0;
        let mut t = 0.0;
        for step in 0..120 {
            let input = egui::RawInput { time: Some(t), ..Default::default() };
            let target = if step == 0 { 0.0 } else { 1.0 };
            let mut out = ctx.run_ui(input, |ui| {
                val = animate_spring(ui.ctx(), id, target, Tuning::SNAP);
            });
            out.textures_delta.clear();
            t += 1.0 / 60.0;
        }
        assert!((val - 1.0).abs() < 0.01, "expected spring to settle at 1.0, got {val}");
    }

    #[test]
    fn backdrop_hysteresis_switches_dark_and_light() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("adaptive_test");
        let input = egui::RawInput { time: Some(0.0), ..Default::default() };
        let mut key = None;
        let mut out = ctx.run_ui(input, |ui| {
            key = backdrop(ui.ctx(), id, true).stat_key;
        });
        out.textures_delta.clear();
        let key = key.expect("adaptive backdrop should emit a stat key");

        apply_backdrop_stats(&ctx, &[(key, 0.2, 0.1)]);
        let mut d = 0.0;
        for i in 1..=60 {
            let input = egui::RawInput { time: Some(i as f64 / 60.0), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                d = backdrop(ui.ctx(), id, true).darkness;
            });
            out.textures_delta.clear();
        }
        assert!(d > 0.9, "dark backdrop should drive darkness near 1.0, got {d}");

        // Mid-gray inside hysteresis band keeps dark mode.
        apply_backdrop_stats(&ctx, &[(key, 0.52, 0.1)]);
        let input = egui::RawInput { time: Some(1.1), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            d = backdrop(ui.ctx(), id, true).darkness;
        });
        out.textures_delta.clear();
        assert!(d > 0.9, "hysteresis should keep dark mode at 0.52, got {d}");

        // Bright backdrop switches to light glass.
        apply_backdrop_stats(&ctx, &[(key, 0.85, 0.05)]);
        for i in 67..=140 {
            let input = egui::RawInput { time: Some(i as f64 / 60.0), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                d = backdrop(ui.ctx(), id, true).darkness;
            });
            out.textures_delta.clear();
        }
        assert!(d < 0.1, "light backdrop should drive darkness near 0.0, got {d}");
    }
}
