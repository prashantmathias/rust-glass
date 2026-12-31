use rust_glass_egui::prelude::*;
use rust_glass_egui::Headless;

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn diff(a: [u8; 4], b: [u8; 4]) -> u32 {
    a[0].abs_diff(b[0]) as u32 + a[1].abs_diff(b[1]) as u32 + a[2].abs_diff(b[2]) as u32
}

#[test]
fn glass_refracts_and_blurs_egui_background() {
    let Ok(mut host) = Headless::new(400, 300, 1.0) else {
        eprintln!("skipping GPU test: no adapter available");
        return;
    };

    let draw_bg = |ui: &mut egui::Ui| {
        let p = ui.painter();
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(200.0, 300.0)), 0.0, egui::Color32::from_rgb(230, 40, 40));
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(200.0, 0.0), egui::pos2(400.0, 300.0)), 0.0, egui::Color32::from_rgb(30, 90, 240));
    };

    // Baseline without glass.
    host.step(1.0 / 60.0, egui::RawInput::default(), draw_bg);
    let base = host.pixels();

    // Now render glass panel over the red/blue seam.
    host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
        draw_bg(ui);
        let rect = egui::Rect::from_center_size(egui::pos2(200.0, 150.0), egui::vec2(160.0, 120.0));
        ui.painter().glass(Glass::new(
            rust_glass_egui::to_glass_rect(rect),
            Corner::Radius(20.0),
            Material::REGULAR,
        ));
    });
    let with_glass = host.pixels();

    // Corner outside the glass should remain essentially unchanged.
    assert!(
        diff(pixel(&base, 400, 10, 10), pixel(&with_glass, 400, 10, 10)) <= 4,
        "background outside glass changed unexpectedly"
    );

    // Pixels on both sides of the seam inside the glass should be noticeably altered.
    let seam_left_diff = diff(pixel(&base, 400, 196, 150), pixel(&with_glass, 400, 196, 150));
    let seam_right_diff = diff(pixel(&base, 400, 204, 150), pixel(&with_glass, 400, 204, 150));
    assert!(
        seam_left_diff > 25 && seam_right_diff > 25,
        "glass did not visibly refract/blur the egui background (diffs: {seam_left_diff}, {seam_right_diff})"
    );
    assert!(host.frame_stats().passes >= 2);
}

#[test]
fn egui_content_renders_over_glass() {
    let Ok(mut host) = Headless::new(320, 160, 1.0) else {
        eprintln!("skipping GPU test: no adapter available");
        return;
    };

    host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
        let screen = ui.ctx().content_rect();
        ui.painter().rect_filled(screen, 0.0, egui::Color32::from_rgb(20, 140, 220));
        egui::Area::new(egui::Id::unique("btn_area"))
            .fixed_pos(egui::pos2(80.0, 60.0))
            .show(ui.ctx(), |ui| {
                ui.add(GlassButton::new("Press Me").prominent());
            });
    });
    let with_btn = host.pixels();

    host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
        let screen = ui.ctx().content_rect();
        ui.painter().rect_filled(screen, 0.0, egui::Color32::from_rgb(20, 140, 220));
    });
    let bg_only = host.pixels();

    let mut changed = 0u32;
    for y in 50..120 {
        for x in 70..220 {
            if diff(pixel(&bg_only, 320, x, y), pixel(&with_btn, 320, x, y)) > 20 {
                changed += 1;
            }
        }
    }
    assert!(changed > 500, "expected button glass + label pixels to differ, got {changed}");
}

#[test]
fn stacked_glass_uses_multiple_passes() {
    let Ok(mut host) = Headless::new(320, 240, 1.0) else {
        eprintln!("skipping GPU test: no adapter available");
        return;
    };

    host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
        let r1 = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(160.0, 120.0));
        let r2 = egui::Rect::from_min_size(egui::pos2(100.0, 80.0), egui::vec2(160.0, 120.0));
        ui.painter().glass(Glass::new(
            rust_glass_egui::to_glass_rect(r1),
            Corner::Radius(16.0),
            Material::REGULAR,
        ));
        ui.painter().glass(Glass::new(
            rust_glass_egui::to_glass_rect(r2),
            Corner::Radius(16.0),
            Material::REGULAR,
        ));
    });
    assert!(
        host.frame_stats().passes >= 3,
        "expected >= 3 passes for overlapping glass, got {}",
        host.frame_stats().passes
    );
}

#[test]
fn widgets_render_and_animate_cleanly() {
    let Ok(mut host) = Headless::new(512, 384, 1.0) else {
        eprintln!("skipping GPU test: no adapter available");
        return;
    };

    let mut on = false;
    let mut val = 0.25f32;
    let mut tab = 0usize;
    let mut text = String::from("test");

    for i in 0..8 {
        if i == 3 {
            on = true;
            val = 0.8;
            tab = 1;
        }
        host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
            let screen = ui.ctx().content_rect();
            ui.painter().rect_filled(screen, 0.0, egui::Color32::from_rgb(60, 80, 170));
            GlassPanel::new("panel").show(ui, |ui| {
                ui.add(GlassSegmented::new("seg", &mut tab, &["One", "Two"]));
                ui.add(GlassToggle::new(&mut on, "Toggle"));
                ui.add(GlassSlider::new(&mut val, 0.0..=1.0));
                ui.add(GlassButton::new("Regular"));
                ui.add(GlassButton::new("Prominent").prominent());
                ui.add(GlassButton::new("Clear").clear());
                ui.text_edit_singleline(&mut text);
            });
        });
    }
    let stats = host.frame_stats();
    assert!(stats.glasses >= 4, "expected glass widgets rendered, got {}", stats.glasses);
}

#[test]
fn adaptive_backdrop_measures_dark_and_light() {
    let Ok(mut host) = Headless::new(320, 240, 1.0) else {
        eprintln!("skipping GPU test: no adapter available");
        return;
    };

    let dark_id = egui::Id::unique("dark_panel");
    let light_id = egui::Id::unique("light_panel");

    let mut dark_val = 0.0f32;
    let mut light_val = 1.0f32;

    for _ in 0..20 {
        host.step(1.0 / 60.0, egui::RawInput::default(), |ui| {
            let p = ui.painter();
            let left = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(160.0, 240.0));
            let right = egui::Rect::from_min_max(egui::pos2(160.0, 0.0), egui::pos2(320.0, 240.0));
            p.rect_filled(left, 0.0, egui::Color32::from_rgb(10, 10, 14));
            p.rect_filled(right, 0.0, egui::Color32::from_rgb(245, 245, 248));

            let b_dark = backdrop(ui.ctx(), dark_id, true);
            dark_val = b_dark.darkness;
            let g_dark = Glass::new(
                rust_glass_egui::to_glass_rect(egui::Rect::from_center_size(egui::pos2(80.0, 120.0), egui::vec2(80.0, 60.0))),
                Corner::Radius(12.0),
                Material::REGULAR,
            )
            .darkness(b_dark.darkness);
            p.glass_probed(g_dark, 1.0, b_dark.stat_key);

            let b_light = backdrop(ui.ctx(), light_id, true);
            light_val = b_light.darkness;
            let g_light = Glass::new(
                rust_glass_egui::to_glass_rect(egui::Rect::from_center_size(egui::pos2(240.0, 120.0), egui::vec2(80.0, 60.0))),
                Corner::Radius(12.0),
                Material::REGULAR,
            )
            .darkness(b_light.darkness);
            p.glass_probed(g_light, 1.0, b_light.stat_key);
        });
    }

    assert!(dark_val > 0.7, "dark side should adapt to dark glass, got {dark_val}");
    assert!(light_val < 0.3, "light side should adapt to light glass, got {light_val}");
}
