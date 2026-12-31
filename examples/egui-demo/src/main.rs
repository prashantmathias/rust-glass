use rust_glass_egui::prelude::*;

struct Demo {
    volume: f32,
    wifi: bool,
    tab: usize,
    text: String,
    checked: bool,
    dark: bool,
    glass_tint: f32,
    adaptive: bool,
    applied: bool,
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            volume: 0.45,
            wifi: true,
            tab: 0,
            text: "Hello Liquid Glass".into(),
            checked: true,
            dark: false,
            glass_tint: Theme::DEFAULT_GLASS_TINT,
            adaptive: false,
            applied: false,
        }
    }
}

fn paint_backdrop(painter: &egui::Painter, rect: egui::Rect) {
    let mut mesh = egui::Mesh::default();
    let tl = egui::Color32::from_rgb(76, 86, 224);
    let tr = egui::Color32::from_rgb(244, 114, 182);
    let br = egui::Color32::from_rgb(251, 146, 60);
    let bl = egui::Color32::from_rgb(20, 184, 166);
    mesh.colored_vertex(rect.left_top(), tl);
    mesh.colored_vertex(rect.right_top(), tr);
    mesh.colored_vertex(rect.right_bottom(), br);
    mesh.colored_vertex(rect.left_bottom(), bl);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);

    // Crisp geometric circles behind the glass panel so refraction is visible.
    let c = rect.center();
    painter.circle_filled(
        c + egui::vec2(-180.0, -90.0),
        110.0,
        egui::Color32::from_rgba_unmultiplied(255, 230, 100, 210),
    );
    painter.circle_filled(
        c + egui::vec2(170.0, 80.0),
        130.0,
        egui::Color32::from_rgba_unmultiplied(56, 189, 248, 200),
    );
    painter.rect_filled(
        egui::Rect::from_center_size(c + egui::vec2(0.0, -140.0), egui::vec2(380.0, 26.0)),
        egui::CornerRadius::same(13),
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 190),
    );
}

impl Demo {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.applied {
            let t = Theme {
                dark: self.dark,
                glass_tint: self.glass_tint,
                adaptive: self.adaptive,
                ..Default::default()
            };
            apply_theme(&ctx, &t);
            self.applied = true;
        }

        let screen = ctx.content_rect();
        paint_backdrop(ui.painter(), screen);

        let mut theme_changed = false;
        egui::Area::new(egui::Id::unique("glass_demo_panel"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(&ctx, |ui| {
                GlassPanel::new("main_panel")
                    .inner_margin(24.0)
                    .adaptive(self.adaptive)
                    .show(ui, |ui| {
                        ui.set_min_width(360.0);
                        ui.heading("rust-glass + egui");
                        ui.label("Liquid Glass widgets interleaved with standard egui controls.");
                        ui.add_space(10.0);

                        ui.add(GlassSegmented::new("tabs", &mut self.tab, &["Controls", "Theme"]));
                        ui.add_space(12.0);

                        if self.tab == 0 {
                            ui.add(GlassToggle::new(&mut self.wifi, "Wi-Fi"));
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label("Volume");
                                ui.add(GlassSlider::new(&mut self.volume, 0.0..=1.0).width(220.0));
                                ui.label(format!("{:.0}%", self.volume * 100.0));
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add(GlassButton::new("Cancel"));
                                ui.add(GlassButton::new("Clear").clear());
                                ui.add(GlassButton::new("Tinted").tinted(Color::PINK));
                                if ui.add(GlassButton::new("Reset").prominent()).clicked() {
                                    self.volume = 0.5;
                                    self.wifi = true;
                                }
                            });
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.label("Standard egui widgets on glass:");
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut self.checked, "Enabled");
                                ui.text_edit_singleline(&mut self.text);
                            });
                        } else {
                            theme_changed |= ui.add(GlassToggle::new(&mut self.dark, "Dark appearance")).changed();
                            ui.add_space(6.0);
                            theme_changed |= ui.add(GlassToggle::new(&mut self.adaptive, "Adaptive glass")).changed();
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label("Glass tint");
                                theme_changed |=
                                    ui.add(GlassSlider::new(&mut self.glass_tint, 0.0..=1.0).width(220.0)).changed();
                            });
                        }
                    });
            });

        if theme_changed {
            let t = Theme {
                dark: self.dark,
                glass_tint: self.glass_tint,
                adaptive: self.adaptive,
                ..Default::default()
            };
            apply_theme(&ctx, &t);
        }
    }
}

fn main() -> Result<(), String> {
    let mut demo = Demo::default();
    run(
        RunOptions {
            title: "rust-glass + egui Demo".into(),
            width: 960.0,
            height: 640.0,
            clear_color: Color::rgb(0.1, 0.1, 0.14),
        },
        move |ui| demo.ui(ui),
    )
}
