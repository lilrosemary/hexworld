//! [`AreaTiles`]: a set of tiles painted in the editor, and [`HexworldArea`]:
//! the plain node holding one.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt::Write;

use godot::classes::{Node, Node3D};
use godot::prelude::*;

use crate::hexworld::Hexworld;
use crate::tile;

/// Property by which the editor recognizes nodes with paintable tiles: any
/// node storing it (a string, see [`AreaTiles::parse`]) is edited like a
/// [`HexworldArea`].
pub const TILES_PROPERTY: &str = "area_tiles";

/// Set of tiles by their axial x, z (height is ignored, so it survives
/// changes of the terrain's height).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaTiles {
    /// (z, x), the order of the text
    tiles: BTreeSet<(i32, i32)>,
}

impl AreaTiles {
    /// Parse the text [`AreaTiles::to_text`] makes: a line per z, `z: x x..x`
    /// (single tiles and inclusive ranges). Anything else is ignored.
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines() {
            let Some((z, xs)) = line.split_once(':') else {
                continue;
            };
            let Ok(z) = z.trim().parse() else {
                continue;
            };
            for part in xs.split_whitespace() {
                let (first, last) = part.split_once("..").unwrap_or((part, part));
                if let (Ok(first), Ok(last)) = (first.parse(), last.parse()) {
                    out.tiles.extend((first..=last).map(|x: i32| (z, x)));
                }
            }
        }
        out
    }

    /// Compact text for saving, sorted, so scene files produce readable diffs.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut tiles = self.tiles.iter().copied().peekable();
        let mut line = None;
        while let Some((z, first)) = tiles.next() {
            let mut last = first;
            while tiles.next_if_eq(&(z, last.saturating_add(1))).is_some() {
                last += 1;
            }
            if line != Some(z) {
                let separator = if line.is_some() { "\n" } else { "" };
                let _ = write!(out, "{separator}{z}:");
                line = Some(z);
            }
            let _ = if first == last {
                write!(out, " {first}")
            } else {
                write!(out, " {first}..{last}")
            };
        }
        out
    }

    pub fn contains(&self, x: i32, z: i32) -> bool {
        self.tiles.contains(&(z, x))
    }

    /// Add or remove a tile, returns whether that changed anything.
    pub fn set(&mut self, x: i32, z: i32, inside: bool) -> bool {
        if inside {
            self.tiles.insert((z, x))
        } else {
            self.tiles.remove(&(z, x))
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// Axial (x, z) of the tiles.
    pub fn iter(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.tiles.iter().map(|&(z, x)| (x, z))
    }
}

/// A part of a [Hexworld]: tiles painted in the editor (bottom panel
/// "Hexworld area" while the node is selected). The hexworld is the nearest
/// one above the node in the tree, or next to one of its parents; the
/// node's own position doesn't matter. Tiles are columns: their height is
/// ignored.
///
/// Scripts extend it for areas that do something. A class that can't extend
/// it (e.g. a Rust class) is painted the same way if it stores a string
/// property [code]area_tiles[/code].
#[derive(GodotClass)]
#[class(init, tool, base=Node3D)]
pub struct HexworldArea {
    /// The tiles as text, a line per z: `z: x x..x`.
    #[export(storage)]
    #[var(get = get_area_tiles, set = set_area_tiles, usage_flags = [STORAGE])]
    area_tiles: PhantomVar<GString>,

    tiles: AreaTiles,

    /// Hexworld found by the last `contains_point`.
    hexworld: Cell<Option<InstanceId>>,

    base: Base<Node3D>,
}

#[godot_api]
impl HexworldArea {
    #[func]
    fn get_area_tiles(&self) -> GString {
        GString::from(self.tiles.to_text().as_str())
    }

    #[func]
    fn set_area_tiles(&mut self, text: GString) {
        self.tiles = AreaTiles::parse(&text.to_string());
    }

    /// Whether the area has the tile on given x, z coordinates (height is
    /// ignored).
    #[func]
    pub fn has_tile(&self, coordinate: Vector3i) -> bool {
        self.tiles.contains(coordinate.x, coordinate.z)
    }

    /// Coordinates of the area's tiles, y is 0.
    #[func]
    pub fn get_coordinates(&self) -> Array<Vector3i> {
        self.tiles.iter().map(|(x, z)| Vector3i::new(x, 0, z)).collect()
    }

    /// Whether the global [param position] is above or below one of the
    /// area's tiles.
    #[func]
    pub fn contains_point(&self, position: Vector3) -> bool {
        let Some(hexworld) = self.find_hexworld() else {
            return false;
        };
        let local = hexworld.get_global_transform().affine_inverse() * position;
        self.has_tile(tile::world_to_offset(local))
    }
}

impl HexworldArea {
    fn find_hexworld(&self) -> Option<Gd<Hexworld>> {
        if !self.base().is_inside_tree() {
            return None;
        }
        let known = self.hexworld.get().and_then(|id| Gd::try_from_instance_id(id).ok());
        let found = known
            .filter(|hexworld: &Gd<Hexworld>| hexworld.is_inside_tree())
            .or_else(|| hexworld_of(&self.base().clone().upcast()))?;
        self.hexworld.set(Some(found.instance_id()));
        Some(found)
    }
}

/// Hexworld an area node belongs to: the nearest of its parents, or their
/// siblings and its own.
pub fn hexworld_of(node: &Gd<Node>) -> Option<Gd<Hexworld>> {
    let mut parent = node.get_parent();
    while let Some(current) = parent {
        if let Ok(hexworld) = current.clone().try_cast::<Hexworld>() {
            return Some(hexworld);
        }
        let child = current
            .get_children()
            .iter_shared()
            .find_map(|child| child.try_cast::<Hexworld>().ok());
        if child.is_some() {
            return child;
        }
        parent = current.get_parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trip() {
        let mut tiles = AreaTiles::default();
        for x in [-3, -2, -1, 4, 6, 7] {
            tiles.set(x, -2, true);
        }
        tiles.set(0, 1, true);
        assert_eq!(tiles.to_text(), "-2: -3..-1 4 6..7\n1: 0");
        assert_eq!(AreaTiles::parse(&tiles.to_text()), tiles);
        assert!(tiles.contains(-2, -2) && !tiles.contains(5, -2));
        assert!(!tiles.set(0, 1, true) && tiles.set(0, 1, false));
        assert_eq!(tiles.to_text(), "-2: -3..-1 4 6..7");
        assert_eq!(AreaTiles::default().to_text(), "");
        assert!(AreaTiles::parse("nonsense\n1: a 2..b\n: 3").is_empty());
    }
}
