use glam::{IVec3, Vec3};

use crate::voxel::VoxelData;

/// Result of a ray-voxel intersection.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RayHit {
    /// The voxel position that was hit.
    pub voxel_pos: IVec3,
    /// The face normal of the hit.
    pub normal: IVec3,
    /// Distance along the ray.
    pub t: f32,
}

/// DDA raycast (Amanatides & Woo) through voxel grid.
pub fn raycast(
    origin: Vec3,
    direction: Vec3,
    voxel_data: &VoxelData,
    max_steps: u32,
) -> Option<RayHit> {
    if direction.length_squared() < 1e-10 {
        return None;
    }

    let dir = direction.normalize();

    // Current voxel position
    let mut voxel = IVec3::new(
        origin.x.floor() as i32,
        origin.y.floor() as i32,
        origin.z.floor() as i32,
    );

    // Step direction (+1 or -1)
    let step = IVec3::new(
        if dir.x >= 0.0 { 1 } else { -1 },
        if dir.y >= 0.0 { 1 } else { -1 },
        if dir.z >= 0.0 { 1 } else { -1 },
    );

    // tMax: distance to next voxel boundary along each axis
    let mut t_max = Vec3::new(
        if dir.x.abs() > 1e-10 {
            let boundary = if dir.x > 0.0 {
                (voxel.x as f32 + 1.0) - origin.x
            } else {
                origin.x - voxel.x as f32
            };
            boundary / dir.x.abs()
        } else {
            f32::MAX
        },
        if dir.y.abs() > 1e-10 {
            let boundary = if dir.y > 0.0 {
                (voxel.y as f32 + 1.0) - origin.y
            } else {
                origin.y - voxel.y as f32
            };
            boundary / dir.y.abs()
        } else {
            f32::MAX
        },
        if dir.z.abs() > 1e-10 {
            let boundary = if dir.z > 0.0 {
                (voxel.z as f32 + 1.0) - origin.z
            } else {
                origin.z - voxel.z as f32
            };
            boundary / dir.z.abs()
        } else {
            f32::MAX
        },
    );

    // tDelta: how far along ray to cross one full voxel
    let t_delta = Vec3::new(
        if dir.x.abs() > 1e-10 {
            1.0 / dir.x.abs()
        } else {
            f32::MAX
        },
        if dir.y.abs() > 1e-10 {
            1.0 / dir.y.abs()
        } else {
            f32::MAX
        },
        if dir.z.abs() > 1e-10 {
            1.0 / dir.z.abs()
        } else {
            f32::MAX
        },
    );

    // Track which axis was last stepped (for normal computation)
    let mut last_axis = 0;

    for _ in 0..max_steps {
        // Check current voxel
        if voxel_data.in_bounds(voxel.x, voxel.y, voxel.z)
            && voxel_data.get(voxel.x, voxel.y, voxel.z) != 0
        {
            let mut normal = IVec3::ZERO;
            match last_axis {
                0 => normal.x = -step.x,
                1 => normal.y = -step.y,
                _ => normal.z = -step.z,
            }
            let t = match last_axis {
                0 => t_max.x - t_delta.x,
                1 => t_max.y - t_delta.y,
                _ => t_max.z - t_delta.z,
            };
            return Some(RayHit {
                voxel_pos: voxel,
                normal,
                t: t.max(0.0),
            });
        }

        // Advance along the axis with smallest tMax
        if t_max.x < t_max.y {
            if t_max.x < t_max.z {
                voxel.x += step.x;
                t_max.x += t_delta.x;
                last_axis = 0;
            } else {
                voxel.z += step.z;
                t_max.z += t_delta.z;
                last_axis = 2;
            }
        } else if t_max.y < t_max.z {
            voxel.y += step.y;
            t_max.y += t_delta.y;
            last_axis = 1;
        } else {
            voxel.z += step.z;
            t_max.z += t_delta.z;
            last_axis = 2;
        }

        // Early exit if way outside grid
        if voxel.x < -1
            || voxel.y < -1
            || voxel.z < -1
            || voxel.x > voxel_data.size_x as i32
            || voxel.y > voxel_data.size_y as i32
            || voxel.z > voxel_data.size_z as i32
        {
            return None;
        }
    }

    None
}
