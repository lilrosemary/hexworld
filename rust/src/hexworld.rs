//! [`Hexworld`]: node holding the tiles of a level, drawing them in a single
//! multimesh and indexing them by coordinate.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;

use godot::classes::geometry_instance_3d::GiMode;
use godot::classes::image::Format;
use godot::classes::multi_mesh::TransformFormat;
use godot::classes::notify::Node3DNotification;
use godot::classes::physics_server_3d::{BodyMode, BodyState};
use godot::classes::{
    Curve, Engine, INode3D, Image, ImageTexture, MultiMesh, MultiMeshInstance3D, Node3D, PhysicsServer3D,
    ProjectSettings, ShaderMaterial,
};
use godot::prelude::*;
use godot::register::info::{PropertyHint, PropertyInfo};

use crate::material::{self, HexworldMaterial, SLOT_UNIFORMS};
use crate::tile::{self, DIRECTIONS, HexworldTile, TILE_MATERIAL_PATH};

/// Number of levels the sides of tiles reach down at the edge of the world,
/// where there is no neighbour.
const EDGE_SIDE_DROP: i64 = 1;

/// Level stored in the height map where there is no tile, see
/// [`Hexworld::get_height_map`].
const NO_TILE_LEVEL: f32 = -1000000.;

/// Project setting with the physics layers (bitmask) of tile colliders, which
/// the editor plugin uses for picking tiles.
pub const SETTING_COLLISION_LAYER: &str = "hexworld/editor/collision_layer";

/// Physics layer 15.
pub const DEFAULT_COLLISION_LAYER: i64 = 1 << 14;

/// Farthest from existing tiles (in steps) the editor adds a new tile, so a
/// click near the horizon doesn't put one kilometers away (the height map
/// covers the whole area between the tiles).
const MAX_EMPTY_DISTANCE: i64 = 64;

/// What drawing a tile needs to know about it and its neighbours, kept in
/// plain Rust: reading 10 000s of tiles' fields through `Gd`s is slow.
#[derive(Clone, Copy)]
struct Cell {
    position: Vector3i,
    transition: bool,
    /// Material layer in the floor's texture arrays.
    layer: i64,
}

/// Floats per multimesh instance: transform (3 x 4), color, custom data.
const INSTANCE_FLOATS: usize = 20;

/// Name of the child drawing the tiles.
const FLOOR_NODE: &str = "MultiMeshInstance";

/// Project setting: how transition tiles mix their materials, see
/// [`TransitionStyle`].
pub const SETTING_TRANSITION_STYLE: &str = "hexworld/transition/style";

/// Project setting: with [`TransitionStyle::Pixel`], the share of the noise
/// deciding each pixel that is that pixel's own (white noise), the rest
/// follows blobs.
pub const SETTING_TRANSITION_PIXEL_NOISE: &str = "hexworld/transition/pixel_noise";
pub const DEFAULT_TRANSITION_PIXEL_NOISE: f64 = 0.5;

/// Values of [`SETTING_TRANSITION_STYLE`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransitionStyle {
    /// Smooth blob noise (the default).
    Smooth = 0,
    /// Dithered on the grid of the top texture's pixels: each pixel shows one
    /// material, chosen by noise mixing blobs and per pixel noise.
    Pixel = 1,
}

/// Hint string of [`SETTING_TRANSITION_STYLE`].
pub const TRANSITION_STYLE_NAMES: &str = "Smooth,Pixel";

fn setting<T: FromGodot + ToGodot>(name: &str, default: T) -> T {
    ProjectSettings::singleton()
        .get_setting_ex(name)
        .default_value(&default.to_variant())
        .done()
        .try_to::<T>()
        .unwrap_or(default)
}

/// [`SETTING_TRANSITION_STYLE`].
pub fn transition_style() -> TransitionStyle {
    match setting(SETTING_TRANSITION_STYLE, 0_i64) {
        1 => TransitionStyle::Pixel,
        _ => TransitionStyle::Smooth,
    }
}

/// [`SETTING_TRANSITION_PIXEL_NOISE`].
pub fn transition_pixel_noise() -> f64 {
    setting(SETTING_TRANSITION_PIXEL_NOISE, DEFAULT_TRANSITION_PIXEL_NOISE).clamp(0., 1.)
}

/// Physics layers (bitmask) of tile colliders, see [`SETTING_COLLISION_LAYER`].
pub fn collision_layer() -> i64 {
    ProjectSettings::singleton()
        .get_setting_ex(SETTING_COLLISION_LAYER)
        .default_value(&DEFAULT_COLLISION_LAYER.to_variant())
        .done()
        .try_to::<i64>()
        .unwrap_or(DEFAULT_COLLISION_LAYER)
}

/// See [`Hexworld::vec2_to_direction`].
pub fn vec2_to_direction(vec2: Vector2) -> i64 {
    let v = ((vec2.angle() as f64 / (PI / 3.) + 0.5) % 6.).floor() as i64;
    match v {
        -2 => 4,
        -1 => 5,
        v => v.abs(),
    }
}

/// Hexagon 3D grid of tiles: draws them (one multimesh, textures of
/// [HexworldMaterial]s), indexes them by coordinate and creates physics
/// bodies the editor plugin picks tiles with. Coordinates are axial in x and
/// z, y is the height level, see [HexworldTile].
#[derive(GodotClass)]
#[class(init, tool, base=Node3D)]
pub struct Hexworld {
    /// All tiles of the world. Not stored directly, see [member tile_data].
    #[var(pub, set = set_tiles)]
    tiles: Array<Option<Gd<HexworldTile>>>,

    /// Compact text serialization of [member tiles] used for saving the
    /// scene. One tile per line in format `x y z [material] [#color] [~]`,
    /// sorted by z and x so the scene file produces readable diffs. Material
    /// is omitted for tiles using [member default_material], color is a html
    /// hex string prefixed by `#` and is omitted when white, `~` marks
    /// [member HexworldTile.transition].
    // usage_flags: an explicit #[var] drops the storage-only usage of
    // #[export(storage)], without it the inspector would show the property
    #[export(storage)]
    #[var(get = get_tile_data, set = set_tile_data, usage_flags = [STORAGE])]
    tile_data: PhantomVar<GString>,

    /// Material of tiles which don't specify one, see
    /// [member HexworldTile.material].
    #[export]
    #[var(pub, set = set_default_material)]
    #[init(val = StringName::from("grass"))]
    default_material: StringName,

    /// Texture repetitions per world unit on tile tops and sides, so texels
    /// per world unit = texture size x uv_scale (e.g. 2 for 32 px textures
    /// next to sprites of 64 pixels per unit). The see-through and
    /// transition grain are in texels, so they scale along.
    #[export(range = (0.05, 16., 0.05, or_greater))]
    #[var(set = set_uv_scale)]
    #[init(val = 1.)]
    uv_scale: f64,

    /// Brightness of the tiles' sides relative to their tops, multiplies
    /// the side textures. The default sets steps off from the ground; higher
    /// for e.g. white interior walls.
    #[export(range = (0., 1., 0.05))]
    #[var(set = set_side_brightness)]
    #[init(val = 0.6)]
    side_brightness: f64,

    /// Radius of the circle in which tiles covering [member see_through_origin]
    /// fade out, in world units measured at the origin's depth. 0 disables it.
    #[export_group(name = "See-through")]
    #[export(range = (0., 5., 0.05, or_greater))]
    #[var(set = set_see_through_radius)]
    #[init(val = 0.9)]
    see_through_radius: f64,

    /// Height of the circle's center above [member see_through_origin] in
    /// world units, e.g. the middle of the player's body.
    #[export(range = (0., 2., 0.05, or_greater))]
    #[var(set = set_see_through_center_height)]
    #[init(val = 0.4)]
    see_through_center_height: f64,

    /// Minimal height of a tile's top above [member see_through_origin] in
    /// world units for the tile to fade out, so low steps stay solid. Default
    /// is two levels of the default tile height. Lower tiles still fade where
    /// they hide the space above the origin from the camera (in front of the
    /// circle's center and covering what stands there, e.g. a step in front
    /// of the player seen from a low camera).
    #[export(range = (0., 2., 0.05, or_greater))]
    #[var(set = set_see_through_min_height)]
    #[init(val = 0.5)]
    see_through_min_height: f64,

    /// Opacity of the covering tiles in the center of the see-through circle.
    #[export(range = (0., 1., 0.01))]
    #[var(set = set_see_through_opacity)]
    #[init(val = 0.2)]
    see_through_opacity: f64,

    /// Outer part of [member see_through_radius] over which tiles fade from
    /// fully opaque to [member see_through_opacity] (dithered); inside it
    /// they are at that opacity.
    #[export(range = (0.01, 1., 0.01))]
    #[var(set = set_see_through_edge)]
    #[init(val = 0.35)]
    see_through_edge: f64,

    /// Opacity of covering tiles (y, 0 to 1) by their distance from the
    /// circle's center as a part of [member see_through_radius] (x, 0 to 1).
    /// Replaces [member see_through_opacity] and [member see_through_edge]
    /// when set. Edits apply at once.
    #[export]
    #[var(set = set_see_through_curve)]
    see_through_curve: Option<Gd<Curve>>,

    /// Size of the see-through noise blobs in texture texels.
    #[export(range = (0.5, 16., 0.5))]
    #[var(set = set_see_through_grain)]
    #[init(val = 4.)]
    see_through_grain: f64,

    /// Only tiles in front of the circle's center hide it: beyond the
    /// vertical plane through the center facing the camera, tiles fade in
    /// over this distance (world units, horizontal), so a wall behind the
    /// player or a room's back wall stays solid. Negative: tiles behind
    /// fade like those in front.
    #[export(range = (-1., 2., 0.05, or_greater))]
    #[var(set = set_see_through_behind)]
    #[init(val = 0.4)]
    see_through_behind: f64,

    /// Floor point (e.g. under the player) that tiles shouldn't hide. Tiles
    /// higher than it fade out within [member see_through_radius] around it on
    /// screen, where something else than the void inside tiles is behind
    /// them, see [member see_through_center_height]. Disabled until set.
    #[var(set = set_see_through_origin)]
    see_through_origin: Vector3,

    /// Axial coordinate of the tile in texel (0, 0) of the height map, see
    /// [method get_height_map].
    #[var]
    height_map_offset: Vector2i,

    see_through_active: bool,

    /// [member see_through_curve] baked for the shader.
    see_through_curve_texture: Option<Gd<ImageTexture>>,

    /// Multimesh used by the floor instance, created when entering the tree.
    floor_multi: Option<Gd<MultiMesh>>,

    /// Material of the floor multimesh, its texture arrays contain materials of
    /// `material_layers`.
    floor_material: Option<Gd<ShaderMaterial>>,

    /// Texture array layer of each material loaded into `floor_material`.
    material_layers: HashMap<StringName, i64>,

    /// Set by [`Hexworld::force_update`]: the next update rebuilds
    /// everything from `tiles`.
    #[init(val = true)]
    full_update: bool,

    /// Keys of the tiles added, removed or moved within `tiles` since the
    /// last update (by `add_tile`, `remove_tile`, `replace_tile`). Without
    /// `full_update` only they and their neighbours are updated, so a brush
    /// stroke doesn't cost as much as the whole world.
    changed_keys: HashSet<i64>,

    /// Changes with every change of the tiles, see [`Hexworld::revision`].
    revision: u64,

    /// Tiles by [`tile::compute_key`] of their coordinate.
    index: HashMap<i64, Gd<HexworldTile>>,

    /// `index`, `slots` and `heights` were built from `tiles` since the last
    /// `force_update` (by `set_tiles`), the next full update can use them.
    index_valid: bool,

    /// [`Cell`]s of the indexed tiles by key.
    cells: HashMap<i64, Cell>,

    /// Index in `tiles` of each indexed tile, which is also its multimesh
    /// instance.
    slots: HashMap<i64, usize>,

    /// `tiles` holds tiles on the same x, z coordinates (only the last one is
    /// indexed): their removal needs a full update.
    has_duplicates: bool,

    /// Bounds of the drawn tiles, the multimesh's custom AABB.
    floor_bounds: Option<Aabb>,

    /// Pixels of `height_map`, changed in place by small updates.
    height_image: Option<Gd<Image>>,

    /// Physics bodies of tiles and the coordinate they were moved to, by
    /// tile key. Created directly in the physics server, since thousands of
    /// nodes slow down whole tree operations (e.g. propagate_call).
    tile_bodies: HashMap<i64, (Rid, Vector3i)>,

    /// Tiles indexed by their physics body, see `find_collision_tile`.
    body_tiles: HashMap<Rid, Gd<HexworldTile>>,

    height_map: Option<Gd<ImageTexture>>,

    /// Height levels of tiles, used by `find_ray_tiles`. May contain levels no
    /// tile has anymore until the next reindex.
    heights: BTreeSet<i64>,

    base: Base<Node3D>,
}

#[godot_api]
impl Hexworld {
    /// Emitted once the tiles were rebuilt after a change, the index used by
    /// [method find_tile] is up to date.
    #[signal]
    fn tiles_updated();

    #[constant]
    const EDGE_SIDE_DROP: i64 = EDGE_SIDE_DROP;

    /// Physics layer 15, default of the `hexworld/editor/collision_layer`
    /// project setting.
    #[constant]
    const DEFAULT_COLLISION_LAYER: i64 = DEFAULT_COLLISION_LAYER;

    /// Physics layers (bitmask) of tile colliders, the
    /// `hexworld/editor/collision_layer` project setting.
    #[func]
    pub fn get_collision_layer() -> i64 {
        collision_layer()
    }

    /// Cardinal direction (0 - 5) nearest to given vector in the XZ plane.
    #[func]
    pub fn vec3_to_direction(vec3: Vector3) -> i64 {
        vec2_to_direction(Vector2::new(vec3.x, vec3.z))
    }

    /// Cardinal direction (0 - 5) nearest to given vector, x and y of which are
    /// world x and z.
    #[func]
    pub fn vec2_to_direction(vec2: Vector2) -> i64 {
        vec2_to_direction(vec2)
    }

    /// Get tile whose collider was hit by a physics query (ray or shape
    /// intersection result), or null if no hexworld tile was hit.
    #[func]
    pub fn find_collision_tile(result: VarDictionary) -> Option<Gd<HexworldTile>> {
        let hexworld = result.get("collider")?.try_to::<Gd<Hexworld>>().ok()?;
        let rid = result.get("rid")?.try_to::<Rid>().ok()?;
        hexworld.bind().body_tiles.get(&rid).cloned()
    }

    #[func]
    fn set_tiles(&mut self, tiles: Array<Option<Gd<HexworldTile>>>) {
        self.tiles = tiles;
        self.reindex();
        self.force_update();
        self.index_valid = true;
    }

    #[func]
    fn get_tile_data(&self) -> GString {
        GString::from(self.serialize_tiles().as_str())
    }

    #[func]
    fn set_tile_data(&mut self, data: GString) {
        let tiles = self.deserialize_tiles(&data.to_string());
        self.set_tiles(tiles);
    }

    #[func]
    fn set_default_material(&mut self, material_name: StringName) {
        self.default_material = material_name;
        self.force_update();
    }

    #[func]
    fn set_uv_scale(&mut self, value: f64) {
        self.uv_scale = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_side_brightness(&mut self, value: f64) {
        self.side_brightness = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_radius(&mut self, value: f64) {
        self.see_through_radius = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_center_height(&mut self, value: f64) {
        self.see_through_center_height = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_min_height(&mut self, value: f64) {
        self.see_through_min_height = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_opacity(&mut self, value: f64) {
        self.see_through_opacity = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_edge(&mut self, value: f64) {
        self.see_through_edge = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_curve(&mut self, curve: Option<Gd<Curve>>) {
        let callable = self.to_gd().callable("update_see_through_curve");
        if let Some(mut old) = self.see_through_curve.take()
            && old.is_connected("changed", &callable)
        {
            old.disconnect("changed", &callable);
        }
        if let Some(mut curve) = curve.clone() {
            curve.connect("changed", &callable);
        }
        self.see_through_curve = curve;
        self.update_see_through_curve();
    }

    /// Bake [member see_through_curve] again, called when it changes.
    #[func]
    fn update_see_through_curve(&mut self) {
        self.see_through_curve_texture = self.see_through_curve.as_ref().and_then(bake_see_through_curve);
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_grain(&mut self, value: f64) {
        self.see_through_grain = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_behind(&mut self, value: f64) {
        self.see_through_behind = value;
        self.update_see_through_params();
    }

    #[func]
    fn set_see_through_origin(&mut self, value: Vector3) {
        self.see_through_origin = value;
        self.see_through_active = true;
        self.update_see_through_params();
    }

    /// Texture of tile levels for shaders (FORMAT_RF), texel (x, z) holds level
    /// of tile at axial coordinate (x, z) + [member height_map_offset] or
    /// -1000000 where there is no tile. See
    /// [code]hexworld_height_map.gdshaderinc[/code]. Updated with tiles, see
    /// [signal tiles_updated].
    #[func]
    pub fn get_height_map(&self) -> Option<Gd<ImageTexture>> {
        self.height_map.clone()
    }

    /// Rebuild the floor (and index, height map, colliders) on the next frame.
    #[func]
    pub fn force_update(&mut self) {
        self.full_update = true;
        self.index_valid = false;
        self.revision += 1;
    }

    /// Remove tile from [member tiles]. The last tile takes its place in the
    /// array, so the order of tiles changes.
    #[func]
    pub fn remove_tile(&mut self, tile: Gd<HexworldTile>) {
        let key = tile.bind().get_key();
        let Some(slot) = self.find_slot(&tile, key) else {
            return;
        };
        let moved = self.tiles.pop().flatten();
        if slot < self.tiles.len() {
            self.tiles.set(slot, moved.as_ref());
            match &moved {
                Some(moved) if !self.has_duplicates => {
                    let moved_key = moved.bind().get_key();
                    self.slots.insert(moved_key, slot);
                    self.changed_keys.insert(moved_key);
                }
                // a slot not drawn by an indexed tile
                _ => self.force_update(),
            }
        }
        if self.index.get(&key) == Some(&tile) {
            self.index.remove(&key);
            self.slots.remove(&key);
        }
        if self.has_duplicates {
            self.force_update();
        }
        self.changed_keys.insert(key);
        self.revision += 1;
    }

    /// Add tile unless there already is one on its x, z coordinates.
    #[func]
    pub fn add_tile(&mut self, tile: Gd<HexworldTile>) {
        let (key, height) = {
            let t = tile.bind();
            (t.get_key(), t.get_height())
        };
        if !self.index.contains_key(&key) {
            self.tiles.push(Some(&tile));
            self.slots.insert(key, self.tiles.len() - 1);
            self.index.insert(key, tile);
            self.heights.insert(height);
            self.changed_keys.insert(key);
            self.revision += 1;
        }
    }

    /// Put [param new_tile] in place of [param tile] in [member tiles]: on the
    /// same index when both are on the same x, z coordinates, otherwise like
    /// [method remove_tile] and [method add_tile].
    #[func]
    pub fn replace_tile(&mut self, tile: Gd<HexworldTile>, new_tile: Gd<HexworldTile>) {
        let key = tile.bind().get_key();
        let (new_key, height) = {
            let t = new_tile.bind();
            (t.get_key(), t.get_height())
        };
        if key == new_key
            && self.index.get(&key) == Some(&tile)
            && let Some(slot) = self.find_slot(&tile, key)
        {
            self.tiles.set(slot, Some(&new_tile));
            self.index.insert(key, new_tile);
            self.heights.insert(height);
            self.changed_keys.insert(key);
            self.revision += 1;
            return;
        }
        self.remove_tile(tile);
        self.add_tile(new_tile);
    }

    /// Neighbour of given tile in given cardinal direction, null if there is
    /// none.
    #[func]
    pub fn get_tile_in_direction(&self, tile: Gd<HexworldTile>, direction: i64) -> Option<Gd<HexworldTile>> {
        let coord = tile.bind().get_coordinate_in_direction(direction, 1);
        self.find(coord)
    }

    /// Tile on given x, z coordinates (height is ignored), null if there is
    /// none.
    #[func]
    pub fn find_tile(&self, coord: Vector3i) -> Option<Gd<HexworldTile>> {
        self.find(coord)
    }

    /// Height level of the tile on given x, z coordinates, 1000 if there is
    /// none.
    #[func]
    pub fn find_height(&self, coord: Vector3i) -> i64 {
        self.find(coord).map_or(1000, |tile| tile.bind().get_height())
    }

    /// All tiles whose top is crossed by the ray (in global space) from
    /// [param origin] in [param direction], including tiles hidden behind
    /// other tiles, sorted from the nearest to the origin. Doesn't use physics,
    /// so it can be used to pick tiles covered by walls.
    #[func]
    pub fn find_ray_tiles(&self, origin: Vector3, direction: Vector3) -> Array<Gd<HexworldTile>> {
        let to_local = if self.base().is_inside_tree() {
            self.base().get_global_transform().affine_inverse()
        } else {
            Transform3D::IDENTITY
        };
        let local_origin = to_local * origin;
        let local_direction = to_local.basis * direction;
        let mut hits: Vec<(f64, Gd<HexworldTile>)> = Vec::new();
        if local_direction.y.abs() < 0.00001 {
            return Array::new();
        }
        let tile_height = tile::size().height;
        for &level in &self.heights {
            let top = (level as f64 + 0.5) * tile_height;
            let distance = (top - local_origin.y as f64) / local_direction.y as f64;
            if distance < 0. {
                continue;
            }
            let point = local_origin + local_direction * distance as f32;
            if let Some(tile) = self.find(tile::world_to_offset(point))
                && tile.bind().get_height() == level
            {
                hits.push((distance, tile));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits.into_iter().map(|(_, tile)| tile).collect()
    }

    /// Find all existing tiles within given distance from center. If
    /// require_all is true and any of the tiles doesn't exist, empty array is
    /// returned instead.
    #[func]
    pub fn find_area_tiles(
        &self,
        center: Vector3i,
        max_distance: i64,
        #[opt(default = false)] require_all: bool,
    ) -> Array<Gd<HexworldTile>> {
        let mut out = Array::new();
        for coord in HexworldTile::coordinates_in_range(center, max_distance, 0).iter_shared() {
            match self.find(coord) {
                Some(tile) => out.push(&tile),
                None if require_all => return Array::new(),
                None => {}
            }
        }
        out
    }

    /// Name of the material given tile is drawn with.
    #[func]
    pub fn get_tile_material(&self, tile: Gd<HexworldTile>) -> StringName {
        self.tile_material(&tile.bind().material)
    }

    /// Value of [member HexworldTile.material] for a tile drawn with given
    /// material, so tiles with the default material keep following it.
    #[func]
    pub fn normalize_material(&self, material_name: StringName) -> StringName {
        if material_name == self.default_material {
            StringName::default()
        } else {
            material_name
        }
    }

    /// Layer of given material (empty = default) in floor texture arrays.
    /// Materials which are not loaded yet get the default material's layer
    /// until the next floor update.
    #[func]
    pub fn get_material_layer(&self, material_name: StringName) -> i64 {
        self.material_layer(&material_name)
    }

    /// Multimesh instance color of a tile with [member HexworldTile.transition],
    /// see [method HexworldTile.encode_transition]. [param neighbours] contains
    /// the neighbouring tile (or null) in each direction. Each top corner gets
    /// the share of materials of the tiles meeting there (only tiles without
    /// transition decide it, unless there are none), and the tile is dithered
    /// between the two materials prevailing on its corners.
    #[func]
    pub fn get_transition_color(&self, tile: Gd<HexworldTile>, neighbours: Array<Option<Gd<HexworldTile>>>) -> Color {
        let neighbours: Vec<Option<Cell>> = neighbours
            .iter_shared()
            .map(|neighbour| neighbour.map(|n| self.cell_of(&n)))
            .collect();
        self.transition_color(&self.cell_of(&tile), &neighbours)
    }

    /// Shader material the tiles are drawn with. Can be used to draw tiles
    /// outside of the hexworld (e.g. previews) with the same textures.
    #[func]
    pub fn get_floor_material(&mut self) -> Gd<ShaderMaterial> {
        self.floor_material
            .get_or_insert_with(|| {
                try_load::<ShaderMaterial>(TILE_MATERIAL_PATH)
                    .ok()
                    .map(|material| material.duplicate_resource())
                    .unwrap_or_else(ShaderMaterial::new_gd)
            })
            .clone()
    }

    /// Rebuild floor texture arrays on next update. Call
    /// [method HexworldMaterial.clear_cache] first for changed textures to
    /// load.
    #[func]
    pub fn reload_materials(&mut self) {
        self.material_layers.clear();
        self.force_update();
    }

    /// Throw away generated meshes and colliders and create them again. Needs
    /// to be called after tile size changes.
    #[func]
    pub fn rebuild(&mut self) {
        self.clear_colliders();
        if let Some(multi) = &mut self.floor_multi {
            multi.set_mesh(&tile::tile_mesh());
        }
        self.update_floor_instance_params();
        self.force_update();
    }
}

#[godot_api]
impl INode3D for Hexworld {
    fn process(&mut self, _delta: f64) {
        self.update_floor();
    }

    fn enter_tree(&mut self) {
        self.base_mut().set_notify_transform(true);
        self.create_floor();
        // colliders are freed when exiting tree, so they need to be recreated
        self.force_update();
        self.update_floor();
    }

    fn exit_tree(&mut self) {
        self.clear_colliders();
    }

    fn on_notification(&mut self, what: Node3DNotification) {
        if what == Node3DNotification::TRANSFORM_CHANGED {
            self.update_collider_transforms();
            self.update_see_through_params();
        }
    }

    fn on_validate_property(&self, property: &mut PropertyInfo) {
        if property.property_name == "default_material" {
            let names: Vec<String> = material::list_available(false)
                .iter()
                .map(|name| name.to_string())
                .collect();
            property.hint_info.hint = PropertyHint::ENUM_SUGGESTION;
            property.hint_info.hint_string = GString::from(names.join(",").as_str());
        }
    }
}

impl Hexworld {
    fn find(&self, coord: Vector3i) -> Option<Gd<HexworldTile>> {
        self.index.get(&tile::compute_key(coord)).cloned()
    }

    fn cell_of(&self, tile: &Gd<HexworldTile>) -> Cell {
        let t = tile.bind();
        Cell {
            position: t.position,
            transition: t.transition,
            layer: self.material_layer(&t.material),
        }
    }

    /// Tiles with [member HexworldTile.transition] set.
    pub fn transition_tiles(&self) -> Vec<Gd<HexworldTile>> {
        self.index
            .iter()
            .filter(|(key, tile)| match self.cells.get(key) {
                Some(cell) if !self.full_update && !self.changed_keys.contains(key) => cell.transition,
                _ => tile.bind().transition,
            })
            .map(|(_, tile)| tile.clone())
            .collect()
    }

    /// Changes with every change of the tiles: data derived from them is
    /// stale when it differs.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Replace [member tiles] by a copy of the array and return the array,
    /// which then stays unchanged (e.g. kept by undo history). The index
    /// stays valid: the copy has the same order.
    pub fn detach_tiles(&mut self) -> Array<Option<Gd<HexworldTile>>> {
        let tiles = self.tiles.clone();
        self.tiles = tiles.duplicate_shallow();
        tiles
    }

    /// Index of tile in `tiles`. Looked up by key, found by a search when
    /// `tiles` was changed directly (then the next update is a full one).
    fn find_slot(&mut self, tile: &Gd<HexworldTile>, key: i64) -> Option<usize> {
        if let Some(&slot) = self.slots.get(&key)
            && self.tiles.get(slot).flatten().as_ref() == Some(tile)
        {
            return Some(slot);
        }
        let slot = self.tiles.find(Some(tile), None);
        if slot.is_some() {
            self.force_update();
        }
        slot
    }

    /// Empty coordinate the ray (in global space) points at, at the height of
    /// the tile closest to it: where the ray crosses the plane of that tile's
    /// top, so a tile added there has its top under the cursor. With `level`
    /// given only that height is considered.
    ///
    /// The plane depends on the closest tile and the other way around, so all
    /// levels are tried and those where the closest tile really has the level
    /// are preferred, then the ones nearest to a tile of that level.
    pub fn find_empty_coordinate(&self, origin: Vector3, direction: Vector3, level: Option<i64>) -> Option<Vector3i> {
        let to_local = self.base().get_global_transform().affine_inverse();
        let origin = to_local * origin;
        let direction = to_local.basis * direction;
        if direction.y.abs() < 0.00001 {
            return None;
        }
        let tiles: Vec<(i64, Vector3)> = self
            .index
            .values()
            .map(|tile| {
                let position = tile.bind().position;
                (position.y as i64, tile::offset_to_world(position))
            })
            .collect();
        let mut levels: BTreeSet<i64> = match level {
            Some(level) => BTreeSet::from([level]),
            None => tiles.iter().map(|(y, _)| *y).collect(),
        };
        if tiles.is_empty() {
            levels.insert(0);
        }

        let mut best: Option<((bool, f32), Vector3i)> = None;
        for level in levels {
            let top = ((level as f64 + 0.5) * tile::size().height) as f32;
            let ray_distance = (top - origin.y) / direction.y;
            if ray_distance < 0. {
                continue;
            }
            let mut point = origin + direction * ray_distance;
            point.y = 0.;
            let mut coordinate = tile::world_to_offset(point);
            coordinate.y = level as i32;
            if self.find(coordinate).is_some() {
                continue;
            }
            // squared distances to the closest tile and the closest of level
            let mut closest = f32::INFINITY;
            let mut closest_of_level = f32::INFINITY;
            for (tile_level, position) in &tiles {
                let distance = position.distance_squared_to(point);
                closest = closest.min(distance);
                if *tile_level == level {
                    closest_of_level = closest_of_level.min(distance);
                }
            }
            let step = tile::size().inner_radius as f32 * 2.;
            let reference = if tiles.is_empty() {
                point.length()
            } else {
                closest.sqrt()
            };
            if reference > MAX_EMPTY_DISTANCE as f32 * step {
                continue;
            }
            let rank = (closest_of_level > closest, closest_of_level);
            if best.is_none_or(|(best_rank, _)| rank < best_rank) {
                best = Some((rank, coordinate));
            }
        }
        best.map(|(_, coordinate)| coordinate)
    }

    /// Material name of a tile's material property (empty = default).
    fn tile_material(&self, material_name: &StringName) -> StringName {
        if material_name.is_empty() {
            self.default_material.clone()
        } else {
            material_name.clone()
        }
    }

    fn material_layer(&self, material_name: &StringName) -> i64 {
        let key = self.tile_material(material_name);
        self.material_layers
            .get(&key)
            .or_else(|| self.material_layers.get(&self.default_material))
            .copied()
            .unwrap_or(0)
    }

    fn transition_color(&self, cell: &Cell, neighbours: &[Option<Cell>]) -> Color {
        let count = DIRECTIONS.len();
        let mut corners: Vec<BTreeMap<i64, f64>> = Vec::with_capacity(count);
        let mut totals: BTreeMap<i64, f64> = BTreeMap::new();
        for corner in 0..count {
            let first = neighbours.get(corner).copied().flatten();
            let second = if neighbours.is_empty() {
                None
            } else {
                neighbours[(corner + 1) % neighbours.len()]
            };
            let weights = corner_weights(&[Some(*cell), first, second]);
            for (&layer, &weight) in &weights {
                *totals.entry(layer).or_insert(0.) += weight;
            }
            corners.push(weights);
        }
        let mut layers: Vec<i64> = totals.keys().copied().collect();
        layers.sort_by(|a, b| {
            let (ta, tb) = (totals[a], totals[b]);
            if is_equal_approx(ta, tb) {
                a.cmp(b)
            } else {
                tb.total_cmp(&ta)
            }
        });
        let layer_a = layers.first().copied().unwrap_or(0);
        let layer_b = layers.get(1).copied().unwrap_or(layer_a);
        let blends: [f64; 6] = std::array::from_fn(|corner| {
            let weights = &corners[corner];
            let weight_a = weights.get(&layer_a).copied().unwrap_or(0.);
            let weight_b = weights.get(&layer_b).copied().unwrap_or(0.);
            // corner of only other materials, keep it in the middle
            if weight_a + weight_b > 0. {
                weight_b / (weight_a + weight_b)
            } else {
                0.5
            }
        });
        tile::encode_transition(layer_a, layer_b, &blends)
    }

    fn create_floor(&mut self) {
        if !self.base().has_node(FLOOR_NODE) {
            let mut multi = MultiMesh::new_gd();
            multi.set_mesh(&tile::tile_mesh());
            multi.set_transform_format(TransformFormat::TRANSFORM_3D);
            multi.set_use_colors(true);
            multi.set_use_custom_data(true);
            let mut instance = MultiMeshInstance3D::new_alloc();
            instance.set_name(FLOOR_NODE);
            instance.set_multimesh(&multi);
            instance.set_layer_mask(0b100);
            instance.set_gi_mode(GiMode::STATIC);
            instance.set_layer_mask_value(5, true);
            self.base_mut().add_child(&instance);
            self.floor_multi = Some(multi);
        } else if self.floor_multi.is_none() {
            // e.g. a duplicated node, which copied the child
            self.floor_multi = self.floor_instance().and_then(|instance| instance.get_multimesh());
        }
        self.update_floor_instance_params();
    }

    fn floor_instance(&self) -> Option<Gd<MultiMeshInstance3D>> {
        self.base()
            .get_node_or_null(FLOOR_NODE)
            .and_then(|node| node.try_cast().ok())
    }

    /// Pass current tile size and material to the tile shader. Material
    /// parameters, not instance uniforms: the web export's shaders hold only
    /// 256 instance uniform values (16 instances in the whole scene), others
    /// read zeros.
    pub(crate) fn update_floor_instance_params(&mut self) {
        let mut material = self.get_floor_material();
        let size = tile::size();
        material.set_shader_parameter("tile_radius", &size.radius.to_variant());
        material.set_shader_parameter("tile_height", &size.height.to_variant());
        let pixel = transition_style() == TransitionStyle::Pixel;
        material.set_shader_parameter("transition_pixels", &pixel.to_variant());
        material.set_shader_parameter("transition_pixel_noise", &transition_pixel_noise().to_variant());
        if let Some(mut instance) = self.floor_instance() {
            instance.set_material_override(&material);
        }
        self.update_see_through_params();
    }

    /// Pass the see-through and texture mapping settings to the tile shader.
    fn update_see_through_params(&mut self) {
        let world_to_local = if self.base().is_inside_tree() {
            self.base().get_global_transform().affine_inverse()
        } else {
            Transform3D::IDENTITY
        };
        let enabled = self.see_through_active && self.see_through_radius > 0.;
        let params = [
            ("see_through_enabled", enabled.to_variant()),
            ("see_through_origin", self.see_through_origin.to_variant()),
            ("see_through_radius", self.see_through_radius.to_variant()),
            ("see_through_center_height", self.see_through_center_height.to_variant()),
            ("see_through_min_height", self.see_through_min_height.to_variant()),
            ("see_through_opacity", self.see_through_opacity.to_variant()),
            ("see_through_edge", self.see_through_edge.to_variant()),
            (
                "use_see_through_curve",
                self.see_through_curve_texture.is_some().to_variant(),
            ),
            ("see_through_curve", self.see_through_curve_texture.to_variant()),
            ("see_through_grain", self.see_through_grain.to_variant()),
            ("see_through_behind", self.see_through_behind.to_variant()),
            ("world_to_hexworld", world_to_local.to_variant()),
            ("uv_scale", self.uv_scale.to_variant()),
            ("side_brightness", self.side_brightness.to_variant()),
        ];
        let mut material = self.get_floor_material();
        for (name, value) in params {
            material.set_shader_parameter(name, &value);
        }
    }

    fn update_floor(&mut self) {
        if !self.full_update && self.changed_keys.is_empty() {
            return;
        }
        let Some(multi) = self.floor_multi.clone() else {
            return;
        };
        if self.full_update || !self.update_changed_tiles(multi.clone()) {
            self.update_all_tiles(multi);
        }
        self.full_update = false;
        self.index_valid = true;
        self.changed_keys.clear();
        // emitted through base_mut, so handlers may call back into this node
        self.base_mut().emit_signal("tiles_updated", &[]);
    }

    /// Rebuild index, height map, multimesh and colliders from `tiles`.
    fn update_all_tiles(&mut self, mut multi: Gd<MultiMesh>) {
        // index first so neighbours are found
        if !self.index_valid {
            self.reindex();
        }
        let mut materials = HashSet::new();
        for tile in self.index.values() {
            let t = tile.bind();
            if !materials.contains(&t.material) {
                materials.insert(t.material.clone());
            }
        }
        self.update_materials(materials);
        self.cells = self
            .index
            .values()
            .map(|tile| {
                let cell = self.cell_of(tile);
                (tile::compute_key(cell.position), cell)
            })
            .collect();
        self.update_height_map();

        // one instance per element of `tiles` (nulls are left empty), with
        // room for more, so added tiles don't need a full update
        let count = self.tiles.len();
        let mut capacity = multi.get_instance_count().max(0) as usize;
        if count > capacity || capacity > count * 2 + 1024 {
            capacity = count + count / 4 + 256;
        }
        let mut buffer = vec![0f32; capacity * INSTANCE_FLOATS];
        let mesh_bounds = tile::tile_mesh().get_aabb();
        let mut bounds: Option<Aabb> = None;
        for (key, &slot) in &self.slots {
            let Some(cell) = self.cells.get(key) else {
                continue;
            };
            let (transform, color, custom, tile_bounds) = self.instance_data(cell, mesh_bounds);
            write_instance(&mut buffer[slot * INSTANCE_FLOATS..], transform, color, custom);
            bounds = Some(bounds.map_or(tile_bounds, |b| b.merge(tile_bounds)));
        }
        if multi.get_instance_count() != capacity as i32 {
            multi.set_instance_count(capacity as i32);
        }
        multi.set_buffer(&PackedFloat32Array::from(buffer));
        multi.set_visible_instance_count(count as i32);
        // sides are moved down in the shader, outside of the mesh's AABB
        multi.set_custom_aabb(bounds.unwrap_or_default());
        self.floor_bounds = bounds;
        self.update_colliders();
    }

    /// Update the tiles in `changed_keys` and their neighbours. False when
    /// that isn't enough (new materials, the height map or the multimesh too
    /// small), nothing is changed then.
    fn update_changed_tiles(&mut self, mut multi: Gd<MultiMesh>) -> bool {
        let count = self.tiles.len();
        let (Some(mut image), Some(mut height_map)) = (self.height_image.clone(), self.height_map.clone()) else {
            return false;
        };
        if count > multi.get_instance_count().max(0) as usize {
            return false;
        }
        let image_size = image.get_size();
        let offset = self.height_map_offset;
        let mut pixels = Vec::with_capacity(self.changed_keys.len());
        // the changed tiles and their neighbours: side drops, transitions
        let mut redraw: HashSet<i64> = HashSet::new();
        for &key in &self.changed_keys {
            let coord = tile::key_coordinate(key);
            let pixel = Vector2i::new(coord.x - offset.x, coord.z - offset.y);
            let inside = pixel.x >= 0 && pixel.y >= 0 && pixel.x < image_size.x && pixel.y < image_size.y;
            let level = match self.index.get(&key) {
                Some(tile) => {
                    let t = tile.bind();
                    if !inside || !self.material_layers.contains_key(&self.tile_material(&t.material)) {
                        return false;
                    }
                    t.position.y as f32
                }
                None => NO_TILE_LEVEL,
            };
            if inside {
                pixels.push((pixel, level));
            }
            redraw.insert(key);
            redraw.extend(DIRECTIONS.iter().map(|offset| tile::compute_key(coord + *offset)));
        }

        for key in &self.changed_keys {
            match self.index.get(key).map(|tile| self.cell_of(tile)) {
                Some(cell) => self.cells.insert(*key, cell),
                None => self.cells.remove(key),
            };
        }
        for (pixel, level) in pixels {
            image.set_pixelv(pixel, Color::from_rgba(level, 0., 0., 1.));
        }
        height_map.update(&image);

        let mesh_bounds = tile::tile_mesh().get_aabb();
        let mut bounds = self.floor_bounds;
        for key in redraw {
            let (Some(cell), Some(&slot)) = (self.cells.get(&key), self.slots.get(&key)) else {
                continue;
            };
            let (transform, color, custom, tile_bounds) = self.instance_data(cell, mesh_bounds);
            let slot = slot as i32;
            multi.set_instance_transform(slot, transform);
            multi.set_instance_color(slot, color);
            multi.set_instance_custom_data(slot, custom);
            bounds = Some(bounds.map_or(tile_bounds, |b| b.merge(tile_bounds)));
        }
        multi.set_visible_instance_count(count as i32);
        if bounds != self.floor_bounds {
            multi.set_custom_aabb(bounds.unwrap_or_default());
            self.floor_bounds = bounds;
        }
        self.update_changed_colliders();
        true
    }

    /// Multimesh instance of a tile: transform, color, custom data and bounds
    /// (local to the hexworld).
    fn instance_data(&self, cell: &Cell, mesh_bounds: Aabb) -> (Transform3D, Color, Color, Aabb) {
        let position = cell.position;
        // each side reaches down only to its neighbour, hidden sides
        // collapse in the shader
        let mut side_drops = [0; 6];
        let mut neighbours: [Option<Cell>; 6] = Default::default();
        for (direction, offset) in DIRECTIONS.iter().enumerate() {
            let neighbour = self.cells.get(&tile::compute_key(position + *offset)).copied();
            side_drops[direction] = match &neighbour {
                Some(n) => (position.y - n.position.y) as i64,
                None => EDGE_SIDE_DROP,
            };
            neighbours[direction] = neighbour;
        }
        // instance color isn't used as tint, it carries transition data
        let color = if cell.transition {
            self.transition_color(cell, &neighbours)
        } else {
            Color::from_rgba(0., 0., 0., 1.)
        };
        let custom = tile::encode_custom_data(cell.layer, &side_drops, cell.transition);
        let transform = tile::coordinate_transform(position);
        let deepest = side_drops
            .iter()
            .copied()
            .max()
            .unwrap_or(1)
            .clamp(1, tile::MAX_SIDE_DROP);
        let drop = ((deepest - 1) as f64 * tile::size().height) as f32;
        let mut bounds = mesh_bounds.expand(mesh_bounds.position - Vector3::new(0., drop, 0.));
        bounds.position += transform.origin;
        (transform, color, custom, bounds)
    }

    /// Rebuild floor texture arrays unless they already contain all materials
    /// used by the tiles. In editor all available materials are loaded, so
    /// painting with a new one doesn't need a rebuild and previews can use it.
    fn update_materials(&mut self, tile_materials: HashSet<StringName>) {
        let mut used: BTreeSet<String> = BTreeSet::new();
        if !self.default_material.is_empty() {
            used.insert(self.default_material.to_string());
        }
        for material_name in tile_materials {
            used.insert(self.tile_material(&material_name).to_string());
        }
        if Engine::singleton().is_editor_hint() {
            for material_name in material::list_available(false) {
                used.insert(material_name.to_string());
            }
        }
        if used
            .iter()
            .all(|name| self.material_layers.contains_key(&StringName::from(name.as_str())))
        {
            return;
        }

        // BTreeSet iterates sorted
        let mut materials: Vec<Gd<HexworldMaterial>> = Vec::with_capacity(used.len());
        self.material_layers.clear();
        for name in &used {
            let name = StringName::from(name.as_str());
            let material = material::find(&name);
            self.material_layers.insert(name, materials.len() as i64);
            materials.push(material.unwrap_or_else(material::placeholder));
        }
        let mut shader_material = self.get_floor_material();
        for (slot, array) in material::create_texture_arrays(&materials) {
            shader_material.set_shader_parameter(SLOT_UNIFORMS[slot], &array.to_variant());
        }
    }

    /// Create and free tile physics bodies so there is exactly one for each
    /// indexed tile and update their transforms.
    fn update_colliders(&mut self) {
        if !self.base().is_inside_tree() {
            return;
        }
        let mut physics = PhysicsServer3D::singleton();
        let index = &self.index;
        let body_tiles = &mut self.body_tiles;
        self.tile_bodies.retain(|key, (body, _)| {
            let keep = index.contains_key(key);
            if !keep {
                physics.free_rid(*body);
                body_tiles.remove(body);
            }
            keep
        });

        let layer = collision_layer() as u32;
        let Some(space) = self.base().get_world_3d().map(|world| world.get_space()) else {
            return;
        };
        let shape = tile::tile_shape().get_rid();
        let instance_id = self.base().instance_id().to_i64() as u64;
        let global = self.base().get_global_transform();
        for (key, tile) in &self.index {
            let position = tile.bind().position;
            let mut created = false;
            let (body, body_position) = self.tile_bodies.entry(*key).or_insert_with(|| {
                created = true;
                (create_body(&mut physics, shape, layer, instance_id, space), position)
            });
            self.body_tiles.insert(*body, tile.clone());
            // only moved bodies, setting 10 000s of transforms is slow
            if created || *body_position != position {
                *body_position = position;
                let transform = global * tile::coordinate_transform(position);
                physics.body_set_state(*body, BodyState::TRANSFORM, &transform.to_variant());
            }
        }
    }

    /// Create, free and move the physics bodies of the tiles in
    /// `changed_keys`.
    fn update_changed_colliders(&mut self) {
        if !self.base().is_inside_tree() {
            return;
        }
        let Some(space) = self.base().get_world_3d().map(|world| world.get_space()) else {
            return;
        };
        let mut physics = PhysicsServer3D::singleton();
        let layer = collision_layer() as u32;
        let shape = tile::tile_shape().get_rid();
        let instance_id = self.base().instance_id().to_i64() as u64;
        let global = self.base().get_global_transform();
        for key in &self.changed_keys {
            match self.index.get(key) {
                Some(tile) => {
                    let position = tile.bind().position;
                    let (body, body_position) = self
                        .tile_bodies
                        .entry(*key)
                        .or_insert_with(|| (create_body(&mut physics, shape, layer, instance_id, space), position));
                    *body_position = position;
                    self.body_tiles.insert(*body, tile.clone());
                    let transform = global * tile::coordinate_transform(position);
                    physics.body_set_state(*body, BodyState::TRANSFORM, &transform.to_variant());
                }
                None => {
                    if let Some((body, _)) = self.tile_bodies.remove(key) {
                        self.body_tiles.remove(&body);
                        physics.free_rid(body);
                    }
                }
            }
        }
    }

    fn update_collider_transforms(&self) {
        if !self.base().is_inside_tree() {
            return;
        }
        let global = self.base().get_global_transform();
        let mut physics = PhysicsServer3D::singleton();
        for (body, position) in self.tile_bodies.values() {
            let transform = global * tile::coordinate_transform(*position);
            physics.body_set_state(*body, BodyState::TRANSFORM, &transform.to_variant());
        }
    }

    fn clear_colliders(&mut self) {
        let mut physics = PhysicsServer3D::singleton();
        for (body, _) in self.tile_bodies.values() {
            physics.free_rid(*body);
        }
        self.tile_bodies.clear();
        self.body_tiles.clear();
    }

    /// Texture of tile levels, see [`Hexworld::get_height_map`].
    fn update_height_map(&mut self) {
        let coords: Vec<Vector3i> = self.cells.values().map(|cell| cell.position).collect();
        let mut lowest = Vector2i::ZERO;
        let mut highest = Vector2i::ZERO;
        for (i, coord) in coords.iter().enumerate() {
            let xz = Vector2i::new(coord.x, coord.z);
            lowest = if i == 0 { xz } else { lowest.coord_min(xz) };
            highest = if i == 0 { xz } else { highest.coord_max(xz) };
        }
        let size = highest - lowest + Vector2i::ONE;
        let mut levels = vec![NO_TILE_LEVEL; (size.x * size.y) as usize];
        for coord in &coords {
            levels[((coord.z - lowest.y) * size.x + coord.x - lowest.x) as usize] = coord.y as f32;
        }
        let bytes: Vec<u8> = levels.iter().flat_map(|level| level.to_le_bytes()).collect();
        let Some(image) = Image::create_from_data(size.x, size.y, false, Format::RF, &PackedByteArray::from(bytes))
        else {
            godot_error!("Hexworld: failed to create height map of size {size}");
            return;
        };
        self.height_image = Some(image.clone());
        match &mut self.height_map {
            Some(height_map) if height_map.get_size() == Vector2::new(size.x as f32, size.y as f32) => {
                height_map.update(&image);
            }
            _ => self.height_map = ImageTexture::create_from_image(&image),
        }
        self.height_map_offset = lowest;
        let height_map = self.height_map.to_variant();
        let mut material = self.get_floor_material();
        material.set_shader_parameter("height_map", &height_map);
        material.set_shader_parameter("height_map_offset", &lowest.to_variant());
    }

    /// Rebuild the coordinate index from current tiles.
    fn reindex(&mut self) {
        self.index.clear();
        self.slots.clear();
        self.heights.clear();
        self.has_duplicates = false;
        for (slot, tile) in self.tiles.iter_shared().enumerate() {
            let Some(tile) = tile else {
                continue;
            };
            let (key, height) = {
                let t = tile.bind();
                (t.get_key(), t.get_height())
            };
            if self.index.insert(key, tile).is_some() {
                self.has_duplicates = true;
            }
            self.slots.insert(key, slot);
            self.heights.insert(height);
        }
    }

    fn serialize_tiles(&self) -> String {
        let mut sorted: Vec<(Vector3i, Color, StringName, bool)> = self
            .tiles
            .iter_shared()
            .flatten()
            .map(|tile| {
                let t = tile.bind();
                (t.position, t.color, t.material.clone(), t.transition)
            })
            .collect();
        sorted.sort_by_key(|(position, ..)| (position.z, position.x));
        let lines: Vec<String> = sorted
            .into_iter()
            .map(|(position, color, material_name, transition)| {
                let mut line = format!("{} {} {}", position.x, position.y, position.z);
                if !material_name.is_empty() && material_name != self.default_material {
                    line += &format!(" {material_name}");
                }
                if color != Color::WHITE {
                    let html = if color.a < 1. {
                        color.to_html()
                    } else {
                        color.to_html_without_alpha()
                    };
                    line += &format!(" #{html}");
                }
                if transition {
                    line += " ~";
                }
                line
            })
            .collect();
        lines.join("\n")
    }

    fn deserialize_tiles(&self, data: &str) -> Array<Option<Gd<HexworldTile>>> {
        let mut out = Array::new();
        for line in data.split('\n').filter(|line| !line.is_empty()) {
            let parts: Vec<&str> = line.trim().split(' ').filter(|part| !part.is_empty()).collect();
            if parts.is_empty() {
                continue;
            }
            if parts.len() < 3 || parts.len() > 6 {
                godot_error!("Hexworld: invalid tile line '{line}'");
                continue;
            }
            let int = |part: &str| part.parse::<i32>().unwrap_or(0);
            let position = Vector3i::new(int(parts[0]), int(parts[1]), int(parts[2]));
            let mut color = Color::WHITE;
            let mut material_name = StringName::default();
            let mut transition = false;
            for part in &parts[3..] {
                if *part == "~" {
                    transition = true;
                } else if part.starts_with('#') {
                    color = Color::from_html(*part).unwrap_or_else(|| {
                        godot_error!("Hexworld: invalid tile color '{part}'");
                        Color::from_rgba(0., 0., 0., 1.)
                    });
                } else {
                    material_name = StringName::from(*part);
                }
            }
            out.push(Some(&HexworldTile::create(position, color, material_name, transition)));
        }
        out
    }
}

/// Share of each material layer at a corner where given tiles (None when
/// missing) meet. Only tiles without transition decide it, so a transition
/// tile goes fully into its plain neighbours' materials at their corners.
/// Corners touching only transition tiles use their materials, so wider
/// transitions can be shaped by painting materials of the transition
/// tiles.
fn corner_weights(corner_tiles: &[Option<Cell>]) -> BTreeMap<i64, f64> {
    let existing: Vec<&Cell> = corner_tiles.iter().flatten().collect();
    let mut deciding: Vec<&Cell> = existing.iter().copied().filter(|cell| !cell.transition).collect();
    if deciding.is_empty() {
        deciding = existing;
    }
    let mut out = BTreeMap::new();
    for cell in &deciding {
        *out.entry(cell.layer).or_insert(0.) += 1. / deciding.len() as f64;
    }
    out
}

/// Static physics body with the tile shape, reported as `instance_id`'s.
fn create_body(physics: &mut Gd<PhysicsServer3D>, shape: Rid, layer: u32, instance_id: u64, space: Rid) -> Rid {
    let body = physics.body_create();
    physics.body_set_mode(body, BodyMode::STATIC);
    physics.body_add_shape(body, shape);
    physics.body_set_collision_layer(body, layer);
    physics.body_set_collision_mask(body, 0);
    // so query results report this node as the collider
    physics.body_attach_object_instance_id(body, instance_id);
    physics.body_set_space(body, space);
    body
}

/// Multimesh buffer data of an instance (`MultiMesh.buffer`): the basis rows
/// each followed by the origin's component, color, custom data.
fn write_instance(out: &mut [f32], transform: Transform3D, color: Color, custom: Color) {
    let rows = transform.basis.rows;
    let origin = transform.origin;
    out[..INSTANCE_FLOATS].copy_from_slice(&[
        rows[0].x, rows[0].y, rows[0].z, origin.x, //
        rows[1].x, rows[1].y, rows[1].z, origin.y, //
        rows[2].x, rows[2].y, rows[2].z, origin.z, //
        color.r, color.g, color.b, color.a, //
        custom.r, custom.g, custom.b, custom.a,
    ]);
}

/// Godot's `is_equal_approx` for floats.
fn is_equal_approx(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let tolerance = (a.abs() * 0.00001).max(0.00001);
    (a - b).abs() < tolerance
}

/// Width of the texture a see-through curve is baked into.
const SEE_THROUGH_CURVE_WIDTH: usize = 256;

/// `curve` sampled over 0..1 into a one row R8 texture (float textures
/// can't be filtered on WebGL 2).
fn bake_see_through_curve(curve: &Gd<Curve>) -> Option<Gd<ImageTexture>> {
    let data: Vec<u8> = (0..SEE_THROUGH_CURVE_WIDTH)
        .map(|i| {
            let x = i as f32 / (SEE_THROUGH_CURVE_WIDTH - 1) as f32;
            (curve.sample_baked(x).clamp(0., 1.) * 255.).round() as u8
        })
        .collect();
    let image = Image::create_from_data(
        SEE_THROUGH_CURVE_WIDTH as i32,
        1,
        false,
        Format::R8,
        &PackedByteArray::from(data.as_slice()),
    )?;
    ImageTexture::create_from_image(&image)
}
