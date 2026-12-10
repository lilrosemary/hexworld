//! Hexworld: hexagon 3D grid for building levels in Godot.
//!
//! Classes registered in Godot:
//! - [`Hexworld`](hexworld::Hexworld) node holding the tiles, drawing them and
//!   indexing them by coordinate,
//! - [`HexworldTile`](tile::HexworldTile) single tile plus hex grid math,
//! - [`HexworldMaterial`](material::HexworldMaterial) set of tile textures,
//! - [`HexworldNode`](node::HexworldNode) base of nodes standing on a tile,
//! - [`HexworldArea`](area::HexworldArea) tiles painted in the editor,
//! - editor tools: [`HexworldPlugin`](plugin::HexworldPlugin) and its bottom
//!   panel [`HexworldEditor`](editor_panel::HexworldEditor),
//!   [`HexworldAreaPlugin`](area_plugin::HexworldAreaPlugin) and its
//!   [`HexworldAreaEditor`](area_panel::HexworldAreaEditor).

use godot::init::{ExtensionLibrary, InitStage, gdextension};

mod area;
mod area_panel;
mod area_plugin;
mod editor_panel;
mod hexworld;
mod material;
mod node;
mod plugin;
mod slope;
mod tile;

/// For games linking this crate: their Rust classes can't extend
/// [`HexworldArea`](area::HexworldArea), they store these instead (in a
/// property named `area_tiles`, so the editor paints them).
pub use area::AreaTiles;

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
