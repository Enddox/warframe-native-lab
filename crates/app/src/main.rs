#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use mimalloc::MiMalloc;

/// High-throughput allocator: the exact engine allocates heavily while evaluating thousands of
/// exhaustive combinations in parallel; mimalloc removes the heap contention of the system
/// allocator on Windows (exhaustive scan ~3.5x faster with 12 threads, ~8.9x in total).
#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Warframe Native Lab")
            .with_app_id("warframe_native")
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([980.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "warframe_native",
        options,
        Box::new(|cc| Ok(Box::new(warframe_native::app::WarframeApp::new(cc)))),
    )
}
