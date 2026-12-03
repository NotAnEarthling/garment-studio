//! Garment Studio: Schnittteile zeichnen, vernähen, auf der GPU drapieren und als GLB exportieren.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod avatar_panel;
mod export_panel;
mod finishing_panel;
mod grading_panel;
mod pattern_panel;
mod pattern_view;
mod sim;
mod view3d;

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Garment Studio")
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Garment Studio",
        options,
        Box::new(|cc| Ok(Box::new(app::GarmentApp::new(cc)?))),
    )
}
