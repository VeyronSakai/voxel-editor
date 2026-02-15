use crate::voxel::VoxelData;

/// A single voxel change record.
#[derive(Debug, Clone)]
struct VoxelChange {
    x: i32,
    y: i32,
    z: i32,
    old_value: u8,
    new_value: u8,
}

/// A command representing one undoable operation.
#[derive(Debug, Clone)]
pub struct Command {
    changes: Vec<VoxelChange>,
}

impl Command {
    /// Apply this command to the voxel data (redo).
    pub fn apply(&self, voxel_data: &mut VoxelData) {
        for c in &self.changes {
            voxel_data.set(c.x, c.y, c.z, c.new_value);
        }
    }

    /// Undo this command.
    pub fn undo(&self, voxel_data: &mut VoxelData) {
        for c in self.changes.iter().rev() {
            voxel_data.set(c.x, c.y, c.z, c.old_value);
        }
    }
}

/// Undo/redo history manager.
pub struct History {
    /// Past commands (most recent last).
    undo_stack: Vec<Command>,
    /// Future commands for redo.
    redo_stack: Vec<Command>,
    /// Maximum number of undo entries.
    max_history: usize,
}

impl History {
    /// Create a new history with the given max entries.
    pub fn new(max_history: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_history,
        }
    }

    /// Record a single voxel change.
    pub fn record_single(
        &mut self,
        voxel_data: &mut VoxelData,
        x: i32,
        y: i32,
        z: i32,
        new_value: u8,
    ) {
        let old_value = voxel_data.get(x, y, z);
        if old_value == new_value {
            return;
        }
        let cmd = Command {
            changes: vec![VoxelChange {
                x,
                y,
                z,
                old_value,
                new_value,
            }],
        };
        voxel_data.set(x, y, z, new_value);
        self.push(cmd);
    }

    /// Record a batch of voxel changes (e.g., flood fill).
    /// The changes should already include old values. The new values are applied.
    pub fn record_batch(
        &mut self,
        voxel_data: &mut VoxelData,
        changes: Vec<(i32, i32, i32, u8, u8)>,
    ) {
        if changes.is_empty() {
            return;
        }
        let cmd = Command {
            changes: changes
                .iter()
                .map(|&(x, y, z, old_value, new_value)| VoxelChange {
                    x,
                    y,
                    z,
                    old_value,
                    new_value,
                })
                .collect(),
        };
        // Apply changes
        for &(x, y, z, _, new_value) in &changes {
            voxel_data.set(x, y, z, new_value);
        }
        self.push(cmd);
    }

    /// Push a command onto the undo stack.
    fn push(&mut self, cmd: Command) {
        self.undo_stack.push(cmd);
        self.redo_stack.clear();
        if self.undo_stack.len() > self.max_history {
            self.undo_stack.remove(0);
        }
    }

    /// Undo the last command. Returns true if something was undone.
    pub fn undo(&mut self, voxel_data: &mut VoxelData) -> bool {
        if let Some(cmd) = self.undo_stack.pop() {
            cmd.undo(voxel_data);
            self.redo_stack.push(cmd);
            true
        } else {
            false
        }
    }

    /// Redo the last undone command. Returns true if something was redone.
    pub fn redo(&mut self, voxel_data: &mut VoxelData) -> bool {
        if let Some(cmd) = self.redo_stack.pop() {
            cmd.apply(voxel_data);
            self.undo_stack.push(cmd);
            true
        } else {
            false
        }
    }

    /// Check if undo is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Check if redo is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}
