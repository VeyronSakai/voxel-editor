use std::sync::Arc;

use crate::camera::OrbitCamera;
use crate::meshing;
use crate::raycast;
use crate::renderer::{SharedRenderData, VoxelRenderCallback, VoxelRenderResources};
use crate::tool::ToolKind;
use crate::voxel::{Palette, VoxelData};
use egui::mutex::Mutex;

/// Main application state.
pub struct VoxelEditorApp {
    /// Orbit camera.
    camera: OrbitCamera,
    /// Voxel grid data.
    voxel_data: VoxelData,
    /// Color palette.
    palette: Palette,
    /// Current editing tool.
    current_tool: ToolKind,
    /// Currently selected palette color index.
    current_color: u8,
    /// Mesh version counter (incremented on voxel changes).
    mesh_version: u64,
    /// Cached mesh vertices.
    cached_vertices: Arc<Mutex<Vec<crate::meshing::VoxelVertex>>>,
    /// Cached mesh indices.
    cached_indices: Arc<Mutex<Vec<u32>>>,
}

impl VoxelEditorApp {
    /// Create a new application instance.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Initialize wgpu renderer resources
        let wgpu_render_state = cc.wgpu_render_state.as_ref().expect("wgpu not enabled");

        let device = &wgpu_render_state.device;
        let target_format = wgpu_render_state.target_format;
        let resources = VoxelRenderResources::new(device, target_format);

        wgpu_render_state
            .renderer
            .write()
            .callback_resources
            .insert(resources);

        let mut voxel_data = VoxelData::new(16, 16, 16);
        voxel_data.create_test_scene();

        let palette = Palette::default();

        // Build initial mesh
        let (vertices, indices) = meshing::build_mesh(&voxel_data, &palette);

        Self {
            camera: OrbitCamera::default(),
            voxel_data,
            palette,
            current_tool: ToolKind::Place,
            current_color: 1,
            mesh_version: 1,
            cached_vertices: Arc::new(Mutex::new(vertices)),
            cached_indices: Arc::new(Mutex::new(indices)),
        }
    }

    /// Rebuild the mesh from current voxel data.
    fn rebuild_mesh(&mut self) {
        let (vertices, indices) = meshing::build_mesh(&self.voxel_data, &self.palette);
        *self.cached_vertices.lock() = vertices;
        *self.cached_indices.lock() = indices;
        self.mesh_version += 1;
    }

    /// Handle tool action at the given screen position.
    fn handle_tool_action(&mut self, ndc_x: f32, ndc_y: f32) {
        let (origin, dir) = self.camera.screen_ray(ndc_x, ndc_y);
        let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);

        if let Some(hit) = hit {
            match self.current_tool {
                ToolKind::Place => {
                    let pos = hit.voxel_pos + hit.normal;
                    if self.voxel_data.in_bounds(pos.x, pos.y, pos.z) {
                        self.voxel_data.set(pos.x, pos.y, pos.z, self.current_color);
                        self.rebuild_mesh();
                    }
                }
                ToolKind::Erase => {
                    self.voxel_data
                        .set(hit.voxel_pos.x, hit.voxel_pos.y, hit.voxel_pos.z, 0);
                    self.rebuild_mesh();
                }
            }
        } else if self.current_tool == ToolKind::Place {
            // If no hit, try placing on the ground plane (Y=0)
            if dir.y.abs() > 1e-6 {
                let t = -origin.y / dir.y;
                if t > 0.0 {
                    let hit_pos = origin + dir * t;
                    let vx = hit_pos.x.floor() as i32;
                    let vz = hit_pos.z.floor() as i32;
                    if self.voxel_data.in_bounds(vx, 0, vz) {
                        self.voxel_data.set(vx, 0, vz, self.current_color);
                        self.rebuild_mesh();
                    }
                }
            }
        }
    }

    /// Draw the tool sidebar panel.
    fn draw_tool_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("tool_panel")
            .default_width(140.0)
            .show(ctx, |ui| {
                ui.heading("Tools");
                ui.separator();

                for tool in &[ToolKind::Place, ToolKind::Erase] {
                    let selected = self.current_tool == *tool;
                    let label = format!("{} ({})", tool.name(), tool.shortcut());
                    if ui.selectable_label(selected, label).clicked() {
                        self.current_tool = *tool;
                    }
                }

                ui.separator();
                ui.heading("Color");
                ui.separator();

                // Color grid
                let colors_per_row = 5;
                let max_colors = 20;
                egui::Grid::new("color_grid")
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for i in 1..=max_colors {
                            let c = self.palette.colors[i];
                            let color32 = egui::Color32::from_rgb(c.r, c.g, c.b);
                            let selected = self.current_color == i as u8;

                            let size = if selected { 24.0 } else { 20.0 };
                            let (rect, response) = ui
                                .allocate_exact_size(egui::vec2(size, size), egui::Sense::click());

                            if response.clicked() {
                                self.current_color = i as u8;
                            }

                            let rounding = if selected { 4.0 } else { 2.0 };
                            ui.painter().rect_filled(rect, rounding, color32);

                            if selected {
                                ui.painter().rect_stroke(
                                    rect,
                                    rounding,
                                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                                    egui::StrokeKind::Outside,
                                );
                            }

                            if (i) % colors_per_row == 0 {
                                ui.end_row();
                            }
                        }
                    });

                ui.separator();

                // Show current color preview
                let c = self.palette.colors[self.current_color as usize];
                let preview_color = egui::Color32::from_rgb(c.r, c.g, c.b);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(60.0, 30.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, preview_color);
                ui.label(format!("Index: {}", self.current_color));

                ui.separator();
                ui.label(format!(
                    "Grid: {}x{}x{}",
                    self.voxel_data.size_x, self.voxel_data.size_y, self.voxel_data.size_z
                ));
            });
    }

    /// Draw the 3D viewport.
    fn draw_viewport(
        &mut self,
        ctx: &egui::Context,
        viewport_response: &egui::Response,
        viewport_rect: egui::Rect,
    ) {
        // Handle keyboard shortcuts
        if ctx.input(|i| i.key_pressed(egui::Key::V)) {
            self.current_tool = ToolKind::Place;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::E)) {
            self.current_tool = ToolKind::Erase;
        }

        // Handle camera controls on viewport
        if viewport_response.dragged_by(egui::PointerButton::Primary)
            && ctx.input(|i| i.modifiers.alt)
        {
            let delta = viewport_response.drag_delta();
            self.camera.rotate(delta.x, delta.y);
        } else if viewport_response.dragged_by(egui::PointerButton::Middle)
            || (viewport_response.dragged_by(egui::PointerButton::Primary)
                && ctx.input(|i| i.modifiers.shift))
        {
            let delta = viewport_response.drag_delta();
            self.camera.pan(delta.x, delta.y);
        } else if viewport_response.dragged_by(egui::PointerButton::Secondary) {
            let delta = viewport_response.drag_delta();
            self.camera.rotate(delta.x, delta.y);
        }

        // Scroll zoom
        if viewport_response.hovered() {
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                self.camera.zoom(scroll);
            }
        }

        // Tool click (left click without modifiers)
        if viewport_response.clicked_by(egui::PointerButton::Primary)
            && !ctx.input(|i| i.modifiers.alt || i.modifiers.shift)
        {
            if let Some(pos) = viewport_response.interact_pointer_pos() {
                let local = pos - viewport_rect.min;
                let ndc_x = local.x / viewport_rect.width();
                let ndc_y = local.y / viewport_rect.height();
                self.handle_tool_action(ndc_x, ndc_y);
            }
        }
    }
}

impl eframe::App for VoxelEditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Tool panel
        self.draw_tool_panel(ctx);

        // Central viewport
        egui::CentralPanel::default().show(ctx, |ui| {
            // Status bar at bottom
            let available = ui.available_rect_before_wrap();

            // Viewport area
            let viewport_rect = available;
            let (response, _painter) =
                ui.allocate_painter(viewport_rect.size(), egui::Sense::click_and_drag());

            let rect = response.rect;
            let ppp = ctx.pixels_per_point();
            let vp_width = (rect.width() * ppp) as u32;
            let vp_height = (rect.height() * ppp) as u32;

            // Update camera aspect ratio
            if vp_height > 0 {
                self.camera.aspect = vp_width as f32 / vp_height as f32;
            }

            // Handle input
            self.draw_viewport(ctx, &response, rect);

            // Build render data
            let view_proj = self.camera.projection_matrix() * self.camera.view_matrix();

            let render_data = Arc::new(SharedRenderData {
                view_proj,
                vertices: self.cached_vertices.lock().clone(),
                indices: self.cached_indices.lock().clone(),
                mesh_version: self.mesh_version,
                viewport_size: [vp_width, vp_height],
            });

            let callback = egui_wgpu::Callback::new_paint_callback(
                rect,
                VoxelRenderCallback { data: render_data },
            );

            ui.painter().add(callback);

            // Status bar overlay
            let status_rect = egui::Rect::from_min_size(
                egui::pos2(rect.min.x, rect.max.y - 24.0),
                egui::vec2(rect.width(), 24.0),
            );
            ui.painter()
                .rect_filled(status_rect, 0.0, egui::Color32::from_black_alpha(160));
            ui.painter().text(
                status_rect.left_center() + egui::vec2(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!(
                    "Tool: {} | Color: {} | RMB: Rotate | MMB: Pan | Scroll: Zoom",
                    self.current_tool.name(),
                    self.current_color,
                ),
                egui::FontId::proportional(12.0),
                egui::Color32::WHITE,
            );
        });

        // Request repaint for smooth interaction
        ctx.request_repaint();
    }
}
