use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::mutex::Mutex;
use glam::IVec3;

use crate::camera::OrbitCamera;
use crate::file_io;
use crate::history::History;
use crate::meshing;
use crate::raycast;
use crate::renderer::{SharedRenderData, VoxelRenderCallback, VoxelRenderResources};
use crate::tool::ToolKind;
use crate::voxel::{Color, Palette, VoxelData};

/// A plane locked during drag for placing/erasing blocks along a surface.
#[derive(Debug, Clone, Copy)]
struct DragPlane {
    /// Which axis is fixed (0=X, 1=Y, 2=Z).
    axis: usize,
    /// The fixed coordinate value on that axis.
    level: f32,
}

impl DragPlane {
    /// Intersect a ray with this plane, returning the voxel grid position.
    fn hit(&self, origin: glam::Vec3, dir: glam::Vec3) -> Option<IVec3> {
        let origin_arr = [origin.x, origin.y, origin.z];
        let dir_arr = [dir.x, dir.y, dir.z];
        if dir_arr[self.axis].abs() < 1e-6 {
            return None;
        }
        let t = (self.level - origin_arr[self.axis]) / dir_arr[self.axis];
        if t <= 0.0 {
            return None;
        }
        let hit_pos = origin + dir * t;
        // The fixed axis snaps to self.level, other axes floor normally
        let mut voxel = [
            hit_pos.x.floor() as i32,
            hit_pos.y.floor() as i32,
            hit_pos.z.floor() as i32,
        ];
        voxel[self.axis] = self.level.floor() as i32;
        Some(IVec3::new(voxel[0], voxel[1], voxel[2]))
    }
}

/// Selection state for the rectangle select tool.
#[derive(Debug, Clone)]
struct Selection {
    /// Minimum corner of the selection box (inclusive).
    min: IVec3,
    /// Maximum corner of the selection box (inclusive).
    max: IVec3,
}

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
    /// Undo/redo history.
    history: History,
    /// Current selection (for Select tool).
    selection: Option<Selection>,
    /// First corner of selection being dragged.
    selection_start: Option<IVec3>,
    /// HSV editor values for the color picker.
    hsv_edit: (f32, f32, f32),
    /// Current file path (for Save).
    current_file: Option<PathBuf>,
    /// Status message shown temporarily.
    status_message: Option<String>,
    /// Whether the ground grid is visible.
    show_grid: bool,
    /// Hovered voxel position (for cursor highlight).
    hover_pos: Option<IVec3>,
    /// Grid resize dialog state.
    grid_resize_open: bool,
    /// Grid resize dimensions.
    grid_resize_dims: [usize; 3],
    /// Working floor Y level for placing blocks in empty space.
    floor_y: i32,
    /// Last position where a tool action was applied during drag (to avoid duplicates).
    last_drag_pos: Option<IVec3>,
    /// Locked drag plane for continuous placement along a surface.
    drag_plane: Option<DragPlane>,
}

impl VoxelEditorApp {
    /// Create a new application instance.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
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
        let (vertices, indices) = meshing::build_mesh(&voxel_data, &palette);

        let hsv = palette.colors[1].to_hsv();

        Self {
            camera: OrbitCamera::default(),
            voxel_data,
            palette,
            current_tool: ToolKind::Place,
            current_color: 1,
            mesh_version: 1,
            cached_vertices: Arc::new(Mutex::new(vertices)),
            cached_indices: Arc::new(Mutex::new(indices)),
            history: History::new(100),
            selection: None,
            selection_start: None,
            hsv_edit: hsv,
            current_file: None,
            status_message: None,
            show_grid: true,
            hover_pos: None,
            grid_resize_open: false,
            grid_resize_dims: [16, 16, 16],
            floor_y: 0,
            last_drag_pos: None,
            drag_plane: None,
        }
    }

    /// Rebuild the mesh from current voxel data.
    fn rebuild_mesh(&mut self) {
        let (vertices, indices) = meshing::build_mesh(&self.voxel_data, &self.palette);
        *self.cached_vertices.lock() = vertices;
        *self.cached_indices.lock() = indices;
        self.mesh_version += 1;
    }

    /// Compute the target position on the working floor plane for a ray.
    fn floor_hit(&self, origin: glam::Vec3, dir: glam::Vec3) -> Option<IVec3> {
        if dir.y.abs() > 1e-6 {
            let plane_y = self.floor_y as f32;
            let t = (plane_y - origin.y) / dir.y;
            if t > 0.0 {
                let hit_pos = origin + dir * t;
                let vx = hit_pos.x.floor() as i32;
                let vz = hit_pos.z.floor() as i32;
                if self.voxel_data.in_bounds(vx, self.floor_y, vz) {
                    return Some(IVec3::new(vx, self.floor_y, vz));
                }
            }
        }
        None
    }

    /// Try to apply a single-voxel tool action at the target position.
    /// Returns true if the action was applied (to track drag dedup).
    fn apply_at(&mut self, pos: IVec3, value: u8) -> bool {
        if Some(pos) == self.last_drag_pos {
            return false;
        }
        self.last_drag_pos = Some(pos);
        self.history
            .record_single(&mut self.voxel_data, pos.x, pos.y, pos.z, value);
        self.rebuild_mesh();
        true
    }

    /// Compute the drag plane from a hit normal and a target voxel position.
    fn plane_from_hit(pos: IVec3, normal: IVec3) -> DragPlane {
        // The axis is whichever component of the normal is non-zero
        let axis = if normal.x != 0 {
            0
        } else if normal.y != 0 {
            1
        } else {
            2
        };
        let level = [pos.x as f32, pos.y as f32, pos.z as f32][axis];
        DragPlane { axis, level }
    }

    /// Handle tool action at the given screen position.
    fn handle_tool_action(&mut self, ndc_x: f32, ndc_y: f32) {
        let (origin, dir) = self.camera.screen_ray(ndc_x, ndc_y);

        match self.current_tool {
            ToolKind::Place => {
                // If we already have a drag plane, use it for continuous placement
                if let Some(plane) = self.drag_plane {
                    if let Some(pos) = plane.hit(origin, dir) {
                        if self.voxel_data.in_bounds(pos.x, pos.y, pos.z) {
                            self.apply_at(pos, self.current_color);
                        }
                    }
                    return;
                }
                // First click: raycast to find surface, then lock plane
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    let pos = hit.voxel_pos + hit.normal;
                    if self.voxel_data.in_bounds(pos.x, pos.y, pos.z) {
                        self.drag_plane = Some(Self::plane_from_hit(pos, hit.normal));
                        self.apply_at(pos, self.current_color);
                    }
                } else if let Some(pos) = self.floor_hit(origin, dir) {
                    // Floor placement: lock to Y plane at floor_y
                    self.drag_plane = Some(DragPlane {
                        axis: 1,
                        level: self.floor_y as f32,
                    });
                    self.apply_at(pos, self.current_color);
                }
            }
            ToolKind::Erase => {
                // If we already have a drag plane, use it for continuous erasing
                if let Some(plane) = self.drag_plane {
                    if let Some(pos) = plane.hit(origin, dir) {
                        if self.voxel_data.in_bounds(pos.x, pos.y, pos.z)
                            && self.voxel_data.get(pos.x, pos.y, pos.z) != 0
                        {
                            self.apply_at(pos, 0);
                        }
                    }
                    return;
                }
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    // Lock to the plane of the erased voxel surface
                    self.drag_plane = Some(Self::plane_from_hit(hit.voxel_pos, hit.normal));
                    self.apply_at(hit.voxel_pos, 0);
                }
            }
            ToolKind::Paint => {
                // If we already have a drag plane, use it for continuous painting
                if let Some(plane) = self.drag_plane {
                    if let Some(pos) = plane.hit(origin, dir) {
                        if self.voxel_data.in_bounds(pos.x, pos.y, pos.z)
                            && self.voxel_data.get(pos.x, pos.y, pos.z) != 0
                        {
                            self.apply_at(pos, self.current_color);
                        }
                    }
                    return;
                }
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    self.drag_plane = Some(Self::plane_from_hit(hit.voxel_pos, hit.normal));
                    self.apply_at(hit.voxel_pos, self.current_color);
                }
            }
            ToolKind::Fill => {
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    let p = hit.voxel_pos;
                    let old_color = self.voxel_data.get(p.x, p.y, p.z);
                    if old_color != 0 && old_color != self.current_color {
                        let changes = self.collect_flood_fill(p.x, p.y, p.z, self.current_color);
                        self.history.record_batch(&mut self.voxel_data, changes);
                        self.rebuild_mesh();
                    }
                }
            }
            ToolKind::Eyedrop => {
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    let color_idx =
                        self.voxel_data
                            .get(hit.voxel_pos.x, hit.voxel_pos.y, hit.voxel_pos.z);
                    if color_idx != 0 {
                        self.current_color = color_idx;
                        self.hsv_edit = self.palette.colors[color_idx as usize].to_hsv();
                    }
                }
            }
            ToolKind::Select => {
                let hit = raycast::raycast(origin, dir, &self.voxel_data, 256);
                if let Some(hit) = hit {
                    let p = hit.voxel_pos;
                    if let Some(start) = self.selection_start {
                        self.selection = Some(Selection {
                            min: IVec3::new(start.x.min(p.x), start.y.min(p.y), start.z.min(p.z)),
                            max: IVec3::new(start.x.max(p.x), start.y.max(p.y), start.z.max(p.z)),
                        });
                        self.selection_start = None;
                    } else {
                        self.selection_start = Some(p);
                        self.selection = None;
                    }
                }
            }
        }
    }

    /// Collect flood fill changes without applying them (for undo recording).
    fn collect_flood_fill(
        &self,
        x: i32,
        y: i32,
        z: i32,
        new_color: u8,
    ) -> Vec<(i32, i32, i32, u8, u8)> {
        let old_color = self.voxel_data.get(x, y, z);
        if old_color == 0 || old_color == new_color {
            return vec![];
        }

        let mut changes = Vec::new();
        let mut visited =
            vec![false; self.voxel_data.size_x * self.voxel_data.size_y * self.voxel_data.size_z];
        let mut stack = vec![(x, y, z)];

        while let Some((cx, cy, cz)) = stack.pop() {
            if !self.voxel_data.in_bounds(cx, cy, cz) {
                continue;
            }
            let idx = cx as usize
                + cy as usize * self.voxel_data.size_x
                + cz as usize * self.voxel_data.size_x * self.voxel_data.size_y;
            if visited[idx] {
                continue;
            }
            visited[idx] = true;

            if self.voxel_data.get(cx, cy, cz) != old_color {
                continue;
            }

            changes.push((cx, cy, cz, old_color, new_color));

            stack.push((cx + 1, cy, cz));
            stack.push((cx - 1, cy, cz));
            stack.push((cx, cy + 1, cz));
            stack.push((cx, cy - 1, cz));
            stack.push((cx, cy, cz + 1));
            stack.push((cx, cy, cz - 1));
        }

        changes
    }

    /// Delete selected voxels.
    fn delete_selection(&mut self) {
        if let Some(sel) = &self.selection.clone() {
            let mut changes = Vec::new();
            for z in sel.min.z..=sel.max.z {
                for y in sel.min.y..=sel.max.y {
                    for x in sel.min.x..=sel.max.x {
                        let old = self.voxel_data.get(x, y, z);
                        if old != 0 {
                            changes.push((x, y, z, old, 0u8));
                        }
                    }
                }
            }
            self.history.record_batch(&mut self.voxel_data, changes);
            self.selection = None;
            self.rebuild_mesh();
        }
    }

    /// Fill selection with current color.
    fn fill_selection(&mut self) {
        if let Some(sel) = &self.selection.clone() {
            let mut changes = Vec::new();
            for z in sel.min.z..=sel.max.z {
                for y in sel.min.y..=sel.max.y {
                    for x in sel.min.x..=sel.max.x {
                        let old = self.voxel_data.get(x, y, z);
                        if old != self.current_color {
                            changes.push((x, y, z, old, self.current_color));
                        }
                    }
                }
            }
            self.history.record_batch(&mut self.voxel_data, changes);
            self.rebuild_mesh();
        }
    }

    /// Create a new empty scene.
    fn new_scene(&mut self) {
        self.voxel_data = VoxelData::new(16, 16, 16);
        self.palette = Palette::default();
        self.history = History::new(100);
        self.current_file = None;
        self.selection = None;
        self.selection_start = None;
        self.rebuild_mesh();
        self.status_message = Some("New scene created".to_string());
    }

    /// Open a file (auto-detect format).
    fn open_file(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("All Supported", &["vox", "vxp"])
            .add_filter("MagicaVoxel", &["vox"])
            .add_filter("Project", &["vxp"])
            .pick_file();

        if let Some(path) = file {
            let result = match path.extension().and_then(|e| e.to_str()) {
                Some("vox") => file_io::load_vox(&path),
                Some("vxp") => file_io::load_project(&path),
                _ => Err(anyhow::anyhow!("Unsupported file format")),
            };
            match result {
                Ok((voxel_data, palette)) => {
                    self.voxel_data = voxel_data;
                    self.palette = palette;
                    self.history = History::new(100);
                    self.current_file = Some(path.clone());
                    self.selection = None;
                    self.selection_start = None;
                    self.hsv_edit = self.palette.colors[self.current_color as usize].to_hsv();
                    self.rebuild_mesh();
                    self.status_message = Some(format!("Opened: {}", path.display()));
                }
                Err(e) => {
                    self.status_message = Some(format!("Error: {e}"));
                }
            }
        }
    }

    /// Save to current file, or Save As if no file set.
    fn save_file(&mut self) {
        if let Some(path) = &self.current_file.clone() {
            self.save_to_path(path);
        } else {
            self.save_file_as();
        }
    }

    /// Save As dialog.
    fn save_file_as(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("MagicaVoxel", &["vox"])
            .add_filter("Project", &["vxp"])
            .save_file();

        if let Some(path) = file {
            self.current_file = Some(path.clone());
            self.save_to_path(&path);
        }
    }

    /// Save to a specific path.
    fn save_to_path(&mut self, path: &Path) {
        let result = match path.extension().and_then(|e| e.to_str()) {
            Some("vox") => file_io::save_vox(path, &self.voxel_data, &self.palette),
            Some("vxp") => file_io::save_project(path, &self.voxel_data, &self.palette),
            _ => file_io::save_vox(path, &self.voxel_data, &self.palette),
        };
        match result {
            Ok(()) => {
                self.status_message = Some(format!("Saved: {}", path.display()));
            }
            Err(e) => {
                self.status_message = Some(format!("Save error: {e}"));
            }
        }
    }

    /// Export as OBJ.
    fn export_obj(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Wavefront OBJ", &["obj"])
            .save_file();

        if let Some(path) = file {
            match file_io::export_obj(&path, &self.voxel_data, &self.palette) {
                Ok(()) => {
                    self.status_message = Some(format!("Exported: {}", path.display()));
                }
                Err(e) => {
                    self.status_message = Some(format!("Export error: {e}"));
                }
            }
        }
    }

    /// Draw the menu bar.
    fn draw_menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New (Ctrl+N)").clicked() {
                        self.new_scene();
                        ui.close_menu();
                    }
                    if ui.button("Open (Ctrl+O)").clicked() {
                        self.open_file();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Save (Ctrl+S)").clicked() {
                        self.save_file();
                        ui.close_menu();
                    }
                    if ui.button("Save As (Ctrl+Shift+S)").clicked() {
                        self.save_file_as();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export OBJ (Ctrl+E)").clicked() {
                        self.export_obj();
                        ui.close_menu();
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(self.history.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                        .clicked()
                    {
                        self.history.undo(&mut self.voxel_data);
                        self.rebuild_mesh();
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            self.history.can_redo(),
                            egui::Button::new("Redo (Ctrl+Shift+Z)"),
                        )
                        .clicked()
                    {
                        self.history.redo(&mut self.voxel_data);
                        self.rebuild_mesh();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Resize Grid...").clicked() {
                        self.grid_resize_dims = [
                            self.voxel_data.size_x,
                            self.voxel_data.size_y,
                            self.voxel_data.size_z,
                        ];
                        self.grid_resize_open = true;
                        ui.close_menu();
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui.checkbox(&mut self.show_grid, "Show Grid").clicked() {
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Reset Camera (Home)").clicked() {
                        self.camera = OrbitCamera::default();
                        ui.close_menu();
                    }
                    if ui.button("Front View (Num1)").clicked() {
                        self.camera.azimuth = 0.0;
                        self.camera.elevation = 0.0;
                        ui.close_menu();
                    }
                    if ui.button("Right View (Num3)").clicked() {
                        self.camera.azimuth = std::f32::consts::FRAC_PI_2;
                        self.camera.elevation = 0.0;
                        ui.close_menu();
                    }
                    if ui.button("Top View (Num7)").clicked() {
                        self.camera.azimuth = 0.0;
                        self.camera.elevation = std::f32::consts::FRAC_PI_2 - 0.01;
                        ui.close_menu();
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.label("Voxel Editor v0.1.0");
                    ui.separator();
                    ui.label("Controls:");
                    ui.label("  RMB drag: Rotate");
                    ui.label("  MMB drag: Pan");
                    ui.label("  Scroll: Zoom");
                    ui.label("  LMB: Use tool");
                    ui.separator();
                    ui.label("Shortcuts:");
                    ui.label("  V/E/P/F/I/S: Tools");
                    ui.label("  Ctrl+Z/Y: Undo/Redo");
                    ui.label("  Del: Delete selection");
                    ui.label("  Esc: Clear selection");
                });
            });
        });
    }

    /// Draw the tool sidebar panel.
    fn draw_tool_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("tool_panel")
            .default_width(160.0)
            .show(ctx, |ui| {
                ui.heading("Tools");
                ui.separator();

                for tool in ToolKind::ALL {
                    let selected = self.current_tool == *tool;
                    let label = format!("{} ({})", tool.name(), tool.shortcut());
                    if ui.selectable_label(selected, label).clicked() {
                        self.current_tool = *tool;
                        if *tool != ToolKind::Select {
                            self.selection_start = None;
                        }
                    }
                }

                // Working floor level
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Floor Y:");
                    ui.add(
                        egui::DragValue::new(&mut self.floor_y)
                            .range(0..=(self.voxel_data.size_y as i32 - 1)),
                    );
                });

                // Selection actions
                if self.selection.is_some() {
                    ui.separator();
                    ui.label("Selection");
                    if ui.button("Delete (Del)").clicked() {
                        self.delete_selection();
                    }
                    if ui.button("Fill with color").clicked() {
                        self.fill_selection();
                    }
                    if ui.button("Clear selection (Esc)").clicked() {
                        self.selection = None;
                        self.selection_start = None;
                    }
                }

                ui.separator();

                // Undo/Redo buttons
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.history.can_undo(), egui::Button::new("Undo"))
                        .clicked()
                    {
                        self.history.undo(&mut self.voxel_data);
                        self.rebuild_mesh();
                    }
                    if ui
                        .add_enabled(self.history.can_redo(), egui::Button::new("Redo"))
                        .clicked()
                    {
                        self.history.redo(&mut self.voxel_data);
                        self.rebuild_mesh();
                    }
                });

                ui.separator();
                ui.heading("Palette");
                ui.separator();

                // 256-color palette grid (16x16)
                let colors_per_row = 16;
                let cell_size = 8.0;
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        egui::Grid::new("palette_grid")
                            .spacing([1.0, 1.0])
                            .show(ui, |ui| {
                                for i in 1..=255u16 {
                                    let c = self.palette.colors[i as usize];
                                    let color32 = egui::Color32::from_rgb(c.r, c.g, c.b);
                                    let selected = self.current_color == i as u8;

                                    let size = cell_size;
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(size, size),
                                        egui::Sense::click(),
                                    );

                                    if response.clicked() {
                                        self.current_color = i as u8;
                                        self.hsv_edit = c.to_hsv();
                                    }

                                    ui.painter().rect_filled(rect, 0.0, color32);

                                    if selected {
                                        ui.painter().rect_stroke(
                                            rect,
                                            0.0,
                                            egui::Stroke::new(1.5, egui::Color32::WHITE),
                                            egui::StrokeKind::Outside,
                                        );
                                    }

                                    if (i) % colors_per_row == 0 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });

                ui.separator();

                // Current color preview
                let c = self.palette.colors[self.current_color as usize];
                let preview_color = egui::Color32::from_rgb(c.r, c.g, c.b);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(60.0, 24.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, preview_color);
                ui.label(format!("Index: {}", self.current_color));

                ui.separator();

                // HSV color picker
                ui.label("HSV Color Editor");
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("H:");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.hsv_edit.0)
                                .range(0.0..=360.0)
                                .speed(1.0),
                        )
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("S:");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.hsv_edit.1)
                                .range(0.0..=1.0)
                                .speed(0.01),
                        )
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("V:");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut self.hsv_edit.2)
                                .range(0.0..=1.0)
                                .speed(0.01),
                        )
                        .changed();
                });

                if changed {
                    let new_color =
                        Color::from_hsv(self.hsv_edit.0, self.hsv_edit.1, self.hsv_edit.2);
                    self.palette.colors[self.current_color as usize] = new_color;
                    self.rebuild_mesh();
                }

                // RGB direct edit
                let c = &mut self.palette.colors[self.current_color as usize];
                let mut rgb_changed = false;
                ui.horizontal(|ui| {
                    ui.label("R:");
                    rgb_changed |= ui
                        .add(egui::DragValue::new(&mut c.r).range(0..=255))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("G:");
                    rgb_changed |= ui
                        .add(egui::DragValue::new(&mut c.g).range(0..=255))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("B:");
                    rgb_changed |= ui
                        .add(egui::DragValue::new(&mut c.b).range(0..=255))
                        .changed();
                });
                if rgb_changed {
                    self.hsv_edit = self.palette.colors[self.current_color as usize].to_hsv();
                    self.rebuild_mesh();
                }

                ui.separator();
                ui.label(format!(
                    "Grid: {}x{}x{}",
                    self.voxel_data.size_x, self.voxel_data.size_y, self.voxel_data.size_z
                ));
            });
    }

    /// Draw the 3D viewport and handle input.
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
        if ctx.input(|i| i.key_pressed(egui::Key::P)) {
            self.current_tool = ToolKind::Paint;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F)) {
            self.current_tool = ToolKind::Fill;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::I)) {
            self.current_tool = ToolKind::Eyedrop;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::S) && !i.modifiers.command) {
            self.current_tool = ToolKind::Select;
        }

        // Undo/Redo shortcuts
        let undo =
            ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift);
        let redo = ctx.input(|i| {
            i.modifiers.command
                && ((i.key_pressed(egui::Key::Z) && i.modifiers.shift)
                    || i.key_pressed(egui::Key::Y))
        });
        if undo && self.history.undo(&mut self.voxel_data) {
            self.rebuild_mesh();
        }
        if redo && self.history.redo(&mut self.voxel_data) {
            self.rebuild_mesh();
        }

        // File shortcuts
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::N)) {
            self.new_scene();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O)) {
            self.open_file();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S) && !i.modifiers.shift) {
            self.save_file();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S) && i.modifiers.shift) {
            self.save_file_as();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::E)) {
            self.export_obj();
        }

        // Camera view shortcuts
        if ctx.input(|i| i.key_pressed(egui::Key::Home)) {
            self.camera = OrbitCamera::default();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Num1)) {
            self.camera.azimuth = 0.0;
            self.camera.elevation = 0.0;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Num3)) {
            self.camera.azimuth = std::f32::consts::FRAC_PI_2;
            self.camera.elevation = 0.0;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Num7)) {
            self.camera.azimuth = 0.0;
            self.camera.elevation = std::f32::consts::FRAC_PI_2 - 0.01;
        }

        // Delete key for selection
        if ctx.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            && self.selection.is_some()
        {
            self.delete_selection();
        }

        // Escape to clear selection
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selection = None;
            self.selection_start = None;
        }

        // Camera controls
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

        // Hover tracking for cursor highlight
        self.hover_pos = None;
        if viewport_response.hovered() {
            if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                let local = pos - viewport_rect.min;
                let ndc_x = local.x / viewport_rect.width();
                let ndc_y = local.y / viewport_rect.height();
                let (origin, dir) = self.camera.screen_ray(ndc_x, ndc_y);
                if let Some(hit) = raycast::raycast(origin, dir, &self.voxel_data, 256) {
                    match self.current_tool {
                        ToolKind::Place => {
                            self.hover_pos = Some(hit.voxel_pos + hit.normal);
                        }
                        ToolKind::Erase | ToolKind::Paint | ToolKind::Fill | ToolKind::Eyedrop => {
                            self.hover_pos = Some(hit.voxel_pos);
                        }
                        ToolKind::Select => {
                            self.hover_pos = Some(hit.voxel_pos);
                        }
                    }
                } else if self.current_tool == ToolKind::Place && dir.y.abs() > 1e-6 {
                    // Show hover on the working floor plane
                    let plane_y = self.floor_y as f32;
                    let t = (plane_y - origin.y) / dir.y;
                    if t > 0.0 {
                        let hit_pos = origin + dir * t;
                        let vx = hit_pos.x.floor() as i32;
                        let vz = hit_pos.z.floor() as i32;
                        if self.voxel_data.in_bounds(vx, self.floor_y, vz) {
                            self.hover_pos = Some(IVec3::new(vx, self.floor_y, vz));
                        }
                    }
                }
            }
        }

        // Tool action using raw pointer state (avoids egui drag threshold issues on trackpad)
        let no_mod = !ctx.input(|i| i.modifiers.alt || i.modifiers.shift);
        let is_drag_tool = matches!(
            self.current_tool,
            ToolKind::Place | ToolKind::Erase | ToolKind::Paint
        );
        let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
        let primary_down = ctx.input(|i| i.pointer.primary_down());

        if no_mod {
            // For drag tools: initiate on press (in viewport), continue while held
            if is_drag_tool {
                if primary_pressed && viewport_response.hovered() {
                    // Button just went down inside viewport: start drag
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        let local = pos - viewport_rect.min;
                        let ndc_x = local.x / viewport_rect.width();
                        let ndc_y = local.y / viewport_rect.height();
                        self.handle_tool_action(ndc_x, ndc_y);
                    }
                } else if primary_down && self.drag_plane.is_some() {
                    // Button held with active drag plane: continue placing
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        let local = pos - viewport_rect.min;
                        let ndc_x = local.x / viewport_rect.width();
                        let ndc_y = local.y / viewport_rect.height();
                        self.handle_tool_action(ndc_x, ndc_y);
                    }
                }
            } else {
                // Click-only tools (Fill, Eyedrop, Select): use egui click detection
                if viewport_response.clicked_by(egui::PointerButton::Primary) {
                    if let Some(pos) = viewport_response.interact_pointer_pos() {
                        let local = pos - viewport_rect.min;
                        let ndc_x = local.x / viewport_rect.width();
                        let ndc_y = local.y / viewport_rect.height();
                        self.handle_tool_action(ndc_x, ndc_y);
                    }
                }
            }
        }

        // Reset drag state when mouse released
        if !primary_down {
            self.last_drag_pos = None;
            self.drag_plane = None;
        }
    }
}

impl eframe::App for VoxelEditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw_menu_bar(ctx);
        self.draw_tool_panel(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            let available = ui.available_rect_before_wrap();
            let viewport_rect = available;
            let (response, _painter) =
                ui.allocate_painter(viewport_rect.size(), egui::Sense::click_and_drag());

            let rect = response.rect;
            let ppp = ctx.pixels_per_point();
            let vp_width = (rect.width() * ppp) as u32;
            let vp_height = (rect.height() * ppp) as u32;

            if vp_height > 0 {
                self.camera.aspect = vp_width as f32 / vp_height as f32;
            }

            self.draw_viewport(ctx, &response, rect);

            let view_proj = self.camera.projection_matrix() * self.camera.view_matrix();

            let render_data = Arc::new(SharedRenderData {
                view_proj,
                vertices: self.cached_vertices.lock().clone(),
                indices: self.cached_indices.lock().clone(),
                mesh_version: self.mesh_version,
                viewport_size: [vp_width, vp_height],
                show_grid: self.show_grid,
            });

            let callback = egui_wgpu::Callback::new_paint_callback(
                rect,
                VoxelRenderCallback { data: render_data },
            );

            ui.painter().add(callback);

            // Selection info overlay
            let sel_text = if let Some(sel) = &self.selection {
                format!(
                    "Selection: ({},{},{}) - ({},{},{})",
                    sel.min.x, sel.min.y, sel.min.z, sel.max.x, sel.max.y, sel.max.z
                )
            } else if self.selection_start.is_some() {
                "Click second corner...".to_string()
            } else {
                String::new()
            };

            // Status bar overlay
            let status_rect = egui::Rect::from_min_size(
                egui::pos2(rect.min.x, rect.max.y - 24.0),
                egui::vec2(rect.width(), 24.0),
            );
            ui.painter()
                .rect_filled(status_rect, 0.0, egui::Color32::from_black_alpha(160));

            let cursor_text = if let Some(pos) = &self.hover_pos {
                format!("Cursor: ({},{},{})", pos.x, pos.y, pos.z)
            } else {
                String::new()
            };

            let status_text = if let Some(msg) = &self.status_message {
                msg.clone()
            } else {
                let mut parts = vec![format!("Tool: {}", self.current_tool.name())];
                if !sel_text.is_empty() {
                    parts.push(sel_text);
                }
                if !cursor_text.is_empty() {
                    parts.push(cursor_text);
                }
                parts.push(format!("Color: {}", self.current_color));
                parts.push(format!(
                    "Grid: {}x{}x{}",
                    self.voxel_data.size_x, self.voxel_data.size_y, self.voxel_data.size_z
                ));
                parts.join(" | ")
            };

            ui.painter().text(
                status_rect.left_center() + egui::vec2(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                status_text,
                egui::FontId::proportional(12.0),
                egui::Color32::WHITE,
            );
        });

        // Grid resize dialog
        if self.grid_resize_open {
            let mut open = true;
            egui::Window::new("Resize Grid")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("X:");
                        ui.add(egui::DragValue::new(&mut self.grid_resize_dims[0]).range(1..=256));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Y:");
                        ui.add(egui::DragValue::new(&mut self.grid_resize_dims[1]).range(1..=256));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Z:");
                        ui.add(egui::DragValue::new(&mut self.grid_resize_dims[2]).range(1..=256));
                    });
                    ui.separator();
                    ui.label("Warning: This will clear the current scene!");
                    if ui.button("Apply").clicked() {
                        self.voxel_data = VoxelData::new(
                            self.grid_resize_dims[0],
                            self.grid_resize_dims[1],
                            self.grid_resize_dims[2],
                        );
                        self.history = History::new(100);
                        self.selection = None;
                        self.selection_start = None;
                        self.rebuild_mesh();
                        self.grid_resize_open = false;
                        self.status_message = Some(format!(
                            "Grid resized to {}x{}x{}",
                            self.grid_resize_dims[0],
                            self.grid_resize_dims[1],
                            self.grid_resize_dims[2]
                        ));
                    }
                });
            if !open {
                self.grid_resize_open = false;
            }
        }

        // Clear status message on any input
        if ctx.input(|i| i.pointer.any_click() || i.key_pressed(egui::Key::Escape)) {
            self.status_message = None;
        }

        ctx.request_repaint();
    }
}
