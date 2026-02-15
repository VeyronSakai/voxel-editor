use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};

use crate::meshing;
use crate::voxel::{Color, Palette, VoxelData};

/// Load a MagicaVoxel .vox file.
pub fn load_vox(path: &Path) -> Result<(VoxelData, Palette)> {
    let data = std::fs::read(path).context("Failed to read .vox file")?;
    let vox = dot_vox::load_bytes(&data).map_err(|e| anyhow::anyhow!("{}", e))?;

    let model = vox.models.first().context("No models in .vox file")?;

    let size_x = model.size.x as usize;
    let size_y = model.size.z as usize; // .vox uses Z-up, we use Y-up
    let size_z = model.size.y as usize;

    let mut voxel_data = VoxelData::new(size_x, size_y, size_z);

    for v in &model.voxels {
        // .vox coordinate mapping: x->x, z->y (up), y->z
        let x = v.x as i32;
        let y = v.z as i32;
        let z = v.y as i32;
        let color_idx = v.i;
        if color_idx > 0 {
            voxel_data.set(x, y, z, color_idx);
        }
    }

    // Load palette
    let mut palette = Palette::default();
    for (i, color) in vox.palette.iter().enumerate() {
        if i < 256 {
            palette.colors[i] = Color::new(color.r, color.g, color.b, color.a);
        }
    }

    Ok((voxel_data, palette))
}

/// Save to MagicaVoxel .vox file.
pub fn save_vox(path: &Path, voxel_data: &VoxelData, palette: &Palette) -> Result<()> {
    let mut voxels = Vec::new();

    for z in 0..voxel_data.size_z as i32 {
        for y in 0..voxel_data.size_y as i32 {
            for x in 0..voxel_data.size_x as i32 {
                let v = voxel_data.get(x, y, z);
                if v != 0 {
                    voxels.push(dot_vox::Voxel {
                        x: x as u8,
                        y: z as u8, // our Z -> .vox Y
                        z: y as u8, // our Y -> .vox Z (up)
                        i: v,
                    });
                }
            }
        }
    }

    let model = dot_vox::Model {
        size: dot_vox::Size {
            x: voxel_data.size_x as u32,
            y: voxel_data.size_z as u32,
            z: voxel_data.size_y as u32,
        },
        voxels,
    };

    let vox_palette: Vec<dot_vox::Color> = palette
        .colors
        .iter()
        .map(|c| dot_vox::Color {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        })
        .collect();

    let vox_data = dot_vox::DotVoxData {
        version: 150,
        models: vec![model],
        palette: vox_palette,
        materials: Vec::new(),
        scenes: Vec::new(),
        layers: Vec::new(),
        index_map: Vec::new(),
    };

    let mut file = std::fs::File::create(path).context("Failed to create .vox file")?;
    vox_data
        .write_vox(&mut file)
        .context("Failed to write .vox data")?;
    Ok(())
}

/// Export as Wavefront OBJ + MTL.
pub fn export_obj(path: &Path, voxel_data: &VoxelData, palette: &Palette) -> Result<()> {
    let (vertices, indices) = meshing::build_mesh(voxel_data, palette);

    let mtl_name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mtl_path = path.with_extension("mtl");

    // Collect unique colors and assign material indices
    let mut color_materials: Vec<[f32; 3]> = Vec::new();
    let mut vert_material: Vec<usize> = Vec::new();

    for v in &vertices {
        let mat_idx = color_materials
            .iter()
            .position(|c| {
                (c[0] - v.color[0]).abs() < 0.001
                    && (c[1] - v.color[1]).abs() < 0.001
                    && (c[2] - v.color[2]).abs() < 0.001
            })
            .unwrap_or_else(|| {
                color_materials.push(v.color);
                color_materials.len() - 1
            });
        vert_material.push(mat_idx);
    }

    // Write MTL file
    {
        let mut mtl_file =
            std::fs::File::create(&mtl_path).context("Failed to create .mtl file")?;
        for (i, color) in color_materials.iter().enumerate() {
            writeln!(mtl_file, "newmtl mat_{i}")?;
            writeln!(mtl_file, "Kd {} {} {}", color[0], color[1], color[2])?;
            writeln!(mtl_file)?;
        }
    }

    // Write OBJ file
    {
        let mut obj_file = std::fs::File::create(path).context("Failed to create .obj file")?;
        writeln!(obj_file, "mtllib {}.mtl", mtl_name)?;
        writeln!(obj_file)?;

        // Vertices
        for v in &vertices {
            writeln!(
                obj_file,
                "v {} {} {}",
                v.position[0], v.position[1], v.position[2]
            )?;
        }
        writeln!(obj_file)?;

        // Normals
        for v in &vertices {
            writeln!(
                obj_file,
                "vn {} {} {}",
                v.normal[0], v.normal[1], v.normal[2]
            )?;
        }
        writeln!(obj_file)?;

        // Faces grouped by material
        for (mat_idx, _color) in color_materials.iter().enumerate() {
            writeln!(obj_file, "usemtl mat_{mat_idx}")?;
            // Each triangle
            for tri in indices.chunks(3) {
                if tri.len() == 3 {
                    let i0 = tri[0] as usize;
                    let i1 = tri[1] as usize;
                    let i2 = tri[2] as usize;
                    // Check if all vertices in this triangle use this material
                    if vert_material[i0] == mat_idx
                        && vert_material[i1] == mat_idx
                        && vert_material[i2] == mat_idx
                    {
                        // OBJ is 1-indexed
                        writeln!(
                            obj_file,
                            "f {}//{} {}//{} {}//{}",
                            i0 + 1,
                            i0 + 1,
                            i1 + 1,
                            i1 + 1,
                            i2 + 1,
                            i2 + 1
                        )?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Save project as binary format (.vxp).
pub fn save_project(path: &Path, voxel_data: &VoxelData, palette: &Palette) -> Result<()> {
    let project = ProjectData::from_state(voxel_data, palette);
    let bytes = bincode::serialize(&project).context("Failed to serialize project")?;
    std::fs::write(path, bytes).context("Failed to write project file")?;
    Ok(())
}

/// Load project from binary format (.vxp).
pub fn load_project(path: &Path) -> Result<(VoxelData, Palette)> {
    let bytes = std::fs::read(path).context("Failed to read project file")?;
    let project: ProjectData =
        bincode::deserialize(&bytes).context("Failed to deserialize project")?;
    Ok(project.to_state())
}

/// Serializable project data.
#[derive(serde::Serialize, serde::Deserialize)]
struct ProjectData {
    size_x: usize,
    size_y: usize,
    size_z: usize,
    voxels: Vec<u8>,
    palette: Vec<(u8, u8, u8, u8)>,
}

impl ProjectData {
    fn from_state(voxel_data: &VoxelData, palette: &Palette) -> Self {
        let mut voxels = Vec::new();
        for z in 0..voxel_data.size_z as i32 {
            for y in 0..voxel_data.size_y as i32 {
                for x in 0..voxel_data.size_x as i32 {
                    voxels.push(voxel_data.get(x, y, z));
                }
            }
        }
        let palette_data: Vec<(u8, u8, u8, u8)> = palette
            .colors
            .iter()
            .map(|c| (c.r, c.g, c.b, c.a))
            .collect();
        Self {
            size_x: voxel_data.size_x,
            size_y: voxel_data.size_y,
            size_z: voxel_data.size_z,
            voxels,
            palette: palette_data,
        }
    }

    fn to_state(&self) -> (VoxelData, Palette) {
        let mut voxel_data = VoxelData::new(self.size_x, self.size_y, self.size_z);
        let mut idx = 0;
        for z in 0..self.size_z as i32 {
            for y in 0..self.size_y as i32 {
                for x in 0..self.size_x as i32 {
                    if idx < self.voxels.len() {
                        voxel_data.set(x, y, z, self.voxels[idx]);
                    }
                    idx += 1;
                }
            }
        }
        let mut palette = Palette::default();
        for (i, &(r, g, b, a)) in self.palette.iter().enumerate() {
            if i < 256 {
                palette.colors[i] = Color::new(r, g, b, a);
            }
        }
        (voxel_data, palette)
    }
}
