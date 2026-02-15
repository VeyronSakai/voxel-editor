use bytemuck::{Pod, Zeroable};

use crate::voxel::{Palette, VoxelData};

/// Vertex data for a voxel face.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct VoxelVertex {
    /// Position.
    pub position: [f32; 3],
    /// Normal.
    pub normal: [f32; 3],
    /// Color (RGB).
    pub color: [f32; 3],
}

/// Face direction for greedy meshing.
#[derive(Debug, Clone, Copy)]
enum Face {
    /// +X face
    PosX,
    /// -X face
    NegX,
    /// +Y face
    PosY,
    /// -Y face
    NegY,
    /// +Z face
    PosZ,
    /// -Z face
    NegZ,
}

impl Face {
    fn normal(&self) -> [f32; 3] {
        match self {
            Face::PosX => [1.0, 0.0, 0.0],
            Face::NegX => [-1.0, 0.0, 0.0],
            Face::PosY => [0.0, 1.0, 0.0],
            Face::NegY => [0.0, -1.0, 0.0],
            Face::PosZ => [0.0, 0.0, 1.0],
            Face::NegZ => [0.0, 0.0, -1.0],
        }
    }

    fn neighbor_offset(&self) -> (i32, i32, i32) {
        match self {
            Face::PosX => (1, 0, 0),
            Face::NegX => (-1, 0, 0),
            Face::PosY => (0, 1, 0),
            Face::NegY => (0, -1, 0),
            Face::PosZ => (0, 0, 1),
            Face::NegZ => (0, 0, -1),
        }
    }
}

/// Generate mesh from voxel data using greedy meshing.
pub fn build_mesh(voxel_data: &VoxelData, palette: &Palette) -> (Vec<VoxelVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let faces = [
        Face::PosX,
        Face::NegX,
        Face::PosY,
        Face::NegY,
        Face::PosZ,
        Face::NegZ,
    ];

    for face in &faces {
        greedy_face(voxel_data, palette, *face, &mut vertices, &mut indices);
    }

    (vertices, indices)
}

/// Greedy meshing for one face direction.
fn greedy_face(
    voxel_data: &VoxelData,
    palette: &Palette,
    face: Face,
    vertices: &mut Vec<VoxelVertex>,
    indices: &mut Vec<u32>,
) {
    let (off_x, off_y, off_z) = face.neighbor_offset();
    let normal = face.normal();

    // Determine slice axis and the two axes spanning the face
    let (slice_count, u_count, v_count) = match face {
        Face::PosX | Face::NegX => (voxel_data.size_x, voxel_data.size_z, voxel_data.size_y),
        Face::PosY | Face::NegY => (voxel_data.size_y, voxel_data.size_x, voxel_data.size_z),
        Face::PosZ | Face::NegZ => (voxel_data.size_z, voxel_data.size_x, voxel_data.size_y),
    };

    let mut mask = vec![0u8; u_count * v_count];

    for slice in 0..slice_count {
        // Build mask for this slice
        for v in 0..v_count {
            for u in 0..u_count {
                let (x, y, z) = slice_to_world(face, slice, u, v);
                let voxel = voxel_data.get(x, y, z);
                if voxel == 0 {
                    mask[u + v * u_count] = 0;
                    continue;
                }
                // Check neighbor
                let nx = x + off_x;
                let ny = y + off_y;
                let nz = z + off_z;
                let neighbor = voxel_data.get(nx, ny, nz);
                if neighbor != 0 {
                    mask[u + v * u_count] = 0; // occluded
                } else {
                    mask[u + v * u_count] = voxel;
                }
            }
        }

        // Greedy merge: find maximal rectangles of same color
        let mut visited = vec![false; u_count * v_count];

        for v in 0..v_count {
            for u in 0..u_count {
                let idx = u + v * u_count;
                if visited[idx] || mask[idx] == 0 {
                    continue;
                }

                let color_idx = mask[idx];

                // Expand width
                let mut w = 1;
                while u + w < u_count {
                    let ni = (u + w) + v * u_count;
                    if mask[ni] != color_idx || visited[ni] {
                        break;
                    }
                    w += 1;
                }

                // Expand height
                let mut h = 1;
                'outer: while v + h < v_count {
                    for du in 0..w {
                        let ni = (u + du) + (v + h) * u_count;
                        if mask[ni] != color_idx || visited[ni] {
                            break 'outer;
                        }
                    }
                    h += 1;
                }

                // Mark visited
                for dv in 0..h {
                    for du in 0..w {
                        visited[(u + du) + (v + dv) * u_count] = true;
                    }
                }

                // Emit quad
                let c = palette.colors[color_idx as usize].to_f32_array();
                let color = [c[0], c[1], c[2]];

                emit_quad(face, slice, u, v, w, h, normal, color, vertices, indices);
            }
        }
    }
}

/// Convert slice-local (slice, u, v) to world (x, y, z).
fn slice_to_world(face: Face, slice: usize, u: usize, v: usize) -> (i32, i32, i32) {
    let (s, u, v) = (slice as i32, u as i32, v as i32);
    match face {
        Face::PosX | Face::NegX => (s, v, u),
        Face::PosY | Face::NegY => (u, s, v),
        Face::PosZ | Face::NegZ => (u, v, s),
    }
}

/// Emit a quad for a greedy-merged rectangle.
#[allow(clippy::too_many_arguments)]
fn emit_quad(
    face: Face,
    slice: usize,
    u: usize,
    v: usize,
    w: usize,
    h: usize,
    normal: [f32; 3],
    color: [f32; 3],
    vertices: &mut Vec<VoxelVertex>,
    indices: &mut Vec<u32>,
) {
    // Compute the 4 corners of the quad in world space
    let corners = quad_corners(face, slice, u, v, w, h);

    let base = vertices.len() as u32;
    for pos in &corners {
        vertices.push(VoxelVertex {
            position: *pos,
            normal,
            color,
        });
    }

    // Two triangles (CCW winding when viewed from outside)
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Compute 4 corner positions for a face quad.
fn quad_corners(face: Face, slice: usize, u: usize, v: usize, w: usize, h: usize) -> [[f32; 3]; 4] {
    let (s, u0, v0) = (slice as f32, u as f32, v as f32);
    let (u1, v1) = (u0 + w as f32, v0 + h as f32);

    match face {
        Face::PosX => {
            let x = s + 1.0;
            [[x, v0, u0], [x, v1, u0], [x, v1, u1], [x, v0, u1]]
        }
        Face::NegX => {
            let x = s;
            [[x, v0, u1], [x, v1, u1], [x, v1, u0], [x, v0, u0]]
        }
        Face::PosY => {
            let y = s + 1.0;
            [[u0, y, v0], [u0, y, v1], [u1, y, v1], [u1, y, v0]]
        }
        Face::NegY => {
            let y = s;
            [[u1, y, v0], [u1, y, v1], [u0, y, v1], [u0, y, v0]]
        }
        Face::PosZ => {
            let z = s + 1.0;
            [[u1, v0, z], [u1, v1, z], [u0, v1, z], [u0, v0, z]]
        }
        Face::NegZ => {
            let z = s;
            [[u0, v0, z], [u0, v1, z], [u1, v1, z], [u1, v0, z]]
        }
    }
}
