/// Available editing tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Place a voxel at the clicked face + normal.
    Place,
    /// Erase the clicked voxel.
    Erase,
}

impl ToolKind {
    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Place => "Place",
            ToolKind::Erase => "Erase",
        }
    }

    /// Keyboard shortcut hint.
    pub fn shortcut(self) -> &'static str {
        match self {
            ToolKind::Place => "V",
            ToolKind::Erase => "E",
        }
    }
}
