#![cfg_attr(windows, windows_subsystem = "windows")]
use dcs_display_mapper::{app, platform};
use eframe::egui;

fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/app_icon.png")).unwrap_or_default()
}

fn main() -> eframe::Result<()> {
    platform::init();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DCS Display Mapper")
            .with_inner_size([1560.0, 940.0])
            .with_min_inner_size([1280.0, 760.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native("DCS Display Mapper", opts, Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx, Box::new(app::NativeDialogs))))))
}
