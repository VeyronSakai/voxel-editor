use bytemuck::{Pod, Zeroable};

/// Vertex for grid lines.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GridVertex {
    /// Position.
    pub position: [f32; 3],
    /// Color (RGBA).
    pub color: [f32; 4],
}

/// Generate grid line vertices at Y=0 plane.
pub fn build_grid_mesh(grid_size: usize) -> (Vec<GridVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let n = grid_size as f32;
    let color = [0.5, 0.5, 0.5, 0.6];
    let axis_color_x = [0.8, 0.2, 0.2, 0.8];
    let axis_color_z = [0.2, 0.2, 0.8, 0.8];

    let y = 0.001; // Slightly above zero to avoid z-fighting

    // Grid lines along X axis
    for i in 0..=grid_size {
        let z = i as f32;
        let c = if i == 0 { axis_color_x } else { color };
        let base = vertices.len() as u32;
        vertices.push(GridVertex {
            position: [0.0, y, z],
            color: c,
        });
        vertices.push(GridVertex {
            position: [n, y, z],
            color: c,
        });
        indices.push(base);
        indices.push(base + 1);
    }

    // Grid lines along Z axis
    for i in 0..=grid_size {
        let x = i as f32;
        let c = if i == 0 { axis_color_z } else { color };
        let base = vertices.len() as u32;
        vertices.push(GridVertex {
            position: [x, y, 0.0],
            color: c,
        });
        vertices.push(GridVertex {
            position: [x, y, n],
            color: c,
        });
        indices.push(base);
        indices.push(base + 1);
    }

    (vertices, indices)
}
