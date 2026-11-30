//! [`HexworldNode`]: base of nodes standing on a hexworld tile.

use godot::classes::Node3D;
use godot::prelude::*;

/// Any node that stands on a hexworld and occupies specific tile, such as a
/// game character, a chest or a drop.
#[derive(GodotClass)]
#[class(init, tool, base=Node3D)]
pub struct HexworldNode {
    /// Axial coordinate of the tile the node stands on.
    #[export]
    pub coordinate: Vector3i,

    base: Base<Node3D>,
}
