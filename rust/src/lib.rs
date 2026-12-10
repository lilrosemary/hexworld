//! Hexworld: hexagon 3D grid for building levels in Godot.
//!
//! Classes registered in Godot:
//! - [`Hexworld`](hexworld::Hexworld) node holding the tiles, drawing them and
//!   indexing them by coordinate,
//! - [`HexworldTile`](tile::HexworldTile) single tile plus hex grid math,
//! - [`HexworldMaterial`](material::HexworldMaterial) set of tile textures,
//! - [`HexworldNode`](node::HexworldNode) base of nodes standing on a tile,
//! - editor tools: [`HexworldPlugin`](plugin::HexworldPlugin) and its bottom
//!   panel [`HexworldEditor`](editor_panel::HexworldEditor).

use godot::init::{ExtensionLibrary, InitStage, gdextension};

mod editor_panel;
mod hexworld;
mod material;
mod node;
mod plugin;
mod tile;

/// Public for a game's crate linking this one: its extension passes the
/// stages on to this one's `on_stage_init` / `on_stage_deinit`.
pub struct HexworldExtension;

#[gdextension]
unsafe impl ExtensionLibrary for HexworldExtension {
    fn on_stage_deinit(stage: InitStage) {
        // Godot objects cached in statics must be released while the engine
        // still runs
        if stage == InitStage::Scene {
            tile::clear_static_state();
            material::clear_static_state();
        }
    }
}
