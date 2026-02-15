mod app;
mod camera;
mod file_io;
mod grid_renderer;
mod history;
mod meshing;
mod raycast;
mod renderer;
mod tool;
mod voxel;

use app::VoxelEditorApp;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt::init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("Voxel Editor"),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Voxel Editor",
        native_options,
        Box::new(|cc| Ok(Box::new(VoxelEditorApp::new(cc)))),
    )
}
