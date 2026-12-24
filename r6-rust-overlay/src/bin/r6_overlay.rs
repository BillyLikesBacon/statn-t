use eframe::egui;
use r6_processor::overlay::settings::OverlaySettings;
use r6_processor::overlay::ui::DamageOverlayApp;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let settings_path = PathBuf::from("overlay_settings.json");
    let settings = OverlaySettings::load(&settings_path);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([settings.width, settings.height])
            .with_min_inner_size([500.0, 460.0])
            .with_position([settings.pos_x, settings.pos_y])
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "R6 Damage Overlay",
        options,
        Box::new(move |_cc| Ok(Box::new(DamageOverlayApp::new(settings_path)))),
    )
}
