/// RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red component.
    pub r: u8,
    /// Green component.
    pub g: u8,
    /// Blue component.
    pub b: u8,
    /// Alpha component.
    pub a: u8,
}

impl Color {
    /// Create a new color.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Convert to normalized f32 array.
    pub fn to_f32_array(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

/// 256-color palette.
pub struct Palette {
    /// Colors indexed 0..255. Index 0 is unused (air).
    pub colors: [Color; 256],
}

impl Default for Palette {
    fn default() -> Self {
        let mut colors = [Color::new(0, 0, 0, 255); 256];
        // Default palette with some basic colors
        let defaults: &[(u8, u8, u8)] = &[
            (0, 0, 0),       // 0: air (unused)
            (255, 255, 255), // 1: white
            (200, 200, 200), // 2: light gray
            (128, 128, 128), // 3: gray
            (64, 64, 64),    // 4: dark gray
            (255, 0, 0),     // 5: red
            (0, 255, 0),     // 6: green
            (0, 0, 255),     // 7: blue
            (255, 255, 0),   // 8: yellow
            (255, 0, 255),   // 9: magenta
            (0, 255, 255),   // 10: cyan
            (255, 128, 0),   // 11: orange
            (128, 0, 255),   // 12: purple
            (255, 128, 128), // 13: pink
            (128, 255, 128), // 14: light green
            (128, 128, 255), // 15: light blue
            (139, 90, 43),   // 16: brown
            (34, 139, 34),   // 17: forest green
            (70, 130, 180),  // 18: steel blue
            (178, 34, 34),   // 19: firebrick
            (218, 165, 32),  // 20: goldenrod
        ];
        for (i, &(r, g, b)) in defaults.iter().enumerate() {
            colors[i] = Color::new(r, g, b, 255);
        }
        Self { colors }
    }
}

/// Dense grid voxel data.
pub struct VoxelData {
    /// Grid dimensions (x, y, z).
    pub size_x: usize,
    /// Y dimension.
    pub size_y: usize,
    /// Z dimension.
    pub size_z: usize,
    /// Voxel data: 0 = air, 1-255 = palette index.
    data: Vec<u8>,
}

impl VoxelData {
    /// Create a new empty voxel grid.
    pub fn new(size_x: usize, size_y: usize, size_z: usize) -> Self {
        Self {
            size_x,
            size_y,
            size_z,
            data: vec![0; size_x * size_y * size_z],
        }
    }

    /// Check if coordinates are within bounds.
    pub fn in_bounds(&self, x: i32, y: i32, z: i32) -> bool {
        x >= 0
            && y >= 0
            && z >= 0
            && (x as usize) < self.size_x
            && (y as usize) < self.size_y
            && (z as usize) < self.size_z
    }

    /// Convert 3D coordinates to linear index.
    fn index(&self, x: usize, y: usize, z: usize) -> usize {
        x + y * self.size_x + z * self.size_x * self.size_y
    }

    /// Get voxel at position.
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if !self.in_bounds(x, y, z) {
            return 0;
        }
        self.data[self.index(x as usize, y as usize, z as usize)]
    }

    /// Set voxel at position.
    pub fn set(&mut self, x: i32, y: i32, z: i32, value: u8) {
        if self.in_bounds(x, y, z) {
            let idx = self.index(x as usize, y as usize, z as usize);
            self.data[idx] = value;
        }
    }

    /// Create test data: a simple platform with some blocks.
    pub fn create_test_scene(&mut self) {
        // Ground layer
        for x in 0..self.size_x as i32 {
            for z in 0..self.size_z as i32 {
                self.set(x, 0, z, 3); // gray
            }
        }
        // A few colored blocks
        self.set(4, 1, 4, 5); // red
        self.set(5, 1, 4, 6); // green
        self.set(6, 1, 4, 7); // blue
        self.set(5, 2, 4, 8); // yellow on top
        self.set(8, 1, 8, 11); // orange
        self.set(8, 2, 8, 11);
        self.set(8, 3, 8, 11);
    }
}
