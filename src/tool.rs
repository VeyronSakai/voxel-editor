/// Available editing tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Place a voxel at the clicked face + normal.
    Place,
    /// Erase the clicked voxel.
    Erase,
    /// Paint the clicked voxel with the current color.
    Paint,
    /// Flood fill connected same-color voxels.
    Fill,
    /// Pick the color of the clicked voxel.
    Eyedrop,
    /// Rectangle selection for move/copy/delete.
    Select,
}

impl ToolKind {
    /// All tool variants in order.
    pub const ALL: &'static [ToolKind] = &[
        ToolKind::Place,
        ToolKind::Erase,
        ToolKind::Paint,
        ToolKind::Fill,
        ToolKind::Eyedrop,
        ToolKind::Select,
    ];

    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Place => "Place",
            ToolKind::Erase => "Erase",
            ToolKind::Paint => "Paint",
            ToolKind::Fill => "Fill",
            ToolKind::Eyedrop => "Eyedrop",
            ToolKind::Select => "Select",
        }
    }

    /// Keyboard shortcut hint.
    pub fn shortcut(self) -> &'static str {
        match self {
            ToolKind::Place => "V",
            ToolKind::Erase => "E",
            ToolKind::Paint => "P",
            ToolKind::Fill => "F",
            ToolKind::Eyedrop => "I",
            ToolKind::Select => "S",
        }
    }
}
