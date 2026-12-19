#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cuda;
mod monitor;
mod ui;
mod worker;

use safegpu_desk::{benchmark, history, simulation};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1060.0, 770.0])
            .with_min_inner_size([720.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SafeGPU Desk",
        options,
        Box::new(|cc| Ok(Box::new(ui::Desk::new(cc)))),
    )
}
