//! [`HexworldTile`]: single tile of a hexworld, tile size settings and hex grid
//! math shared by everything standing on the grid.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;

use godot::classes::mesh::PrimitiveType;
use godot::classes::{
    ArrayMesh, ConvexPolygonShape3D, IRefCounted, Mesh, ProjectSettings, RefCounted, ShaderMaterial, Shape3D,
    SurfaceTool,
};
use godot::prelude::*;

/// Project setting with the tile's outer radius (center to corner) in world
/// units.
pub const SETTING_RADIUS: &str = "hexworld/tile/radius";

/// Project setting with the height of a single tile level in world units.
pub const SETTING_HEIGHT: &str = "hexworld/tile/height";

pub const DEFAULT_RADIUS: f64 = 0.5;

pub const DEFAULT_HEIGHT: f64 = 0.25;

/// Material the tile mesh is drawn with.
pub const TILE_MATERIAL_PATH: &str = "res://addons/hexworld/tile_material.tres";

/// Axial offsets of the six cardinal directions. Direction index `n` points at
/// world angle `n * 60°` in the XZ plane.
pub const DIRECTIONS: [Vector3i; 6] = [
    Vector3i::new(1, 0, 0),
    Vector3i::new(0, 0, 1),
    Vector3i::new(-1, 0, 1),
    Vector3i::new(-1, 0, 0),
    Vector3i::new(0, 0, -1),
    Vector3i::new(1, 0, -1),
];

const TILE_RANGE: i64 = 1 << 30;

pub const MAX_SIDE_DROP: i64 = 15;

const TRANSITION_FLAG: i64 = 1024;

const MAX_TRANSITION_LAYERS: i64 = 32;

const MAX_TRANSITION_BLEND: i64 = 15;

/// Tile dimensions read from the project settings.
#[derive(Clone, Copy, Debug)]
pub struct TileSize {
    /// Outer radius (center to corner) in world units.
    pub radius: f64,
    /// Inner radius (center to edge) in world units.
    pub inner_radius: f64,
    /// Height of a single tile level in world units.
    pub height: f64,
    /// Ratio of the radius to the default one.
    pub size_scale: f64,
}

/// Generated mesh and collision shape of a single tile.
struct TileGeometry {
    mesh: Gd<ArrayMesh>,
    shape: Gd<ConvexPolygonShape3D>,
}

thread_local! {
    static SIZE: Cell<Option<TileSize>> = const { Cell::new(None) };
    static GEOMETRY: RefCell<Option<TileGeometry>> = const { RefCell::new(None) };
}

/// Current tile size, read from the project settings on first use and by
/// [`HexworldTile::reload_settings`].
pub fn size() -> TileSize {
    SIZE.with(|cell| match cell.get() {
        Some(size) => size,
        None => {
            let size = read_size();
            cell.set(Some(size));
            size
        }
    })
}

/// Mesh of a single tile generated according to the current tile size.
pub fn tile_mesh() -> Gd<ArrayMesh> {
    with_geometry(|geometry| geometry.mesh.clone())
}

/// Collision shape of a single tile generated according to the current tile
/// size.
pub fn tile_shape() -> Gd<ConvexPolygonShape3D> {
    with_geometry(|geometry| geometry.shape.clone())
}

/// Release Godot objects kept in statics.
pub fn clear_static_state() {
    GEOMETRY.with(|cell| cell.borrow_mut().take());
}

/// Key of the tile at given coordinate in hexworld indexes. Height is ignored.
pub fn compute_key(pos: Vector3i) -> i64 {
    ((pos.z as i64 + TILE_RANGE) << 32) | (pos.x as i64 + TILE_RANGE)
}

/// Coordinate (height 0) of a key made by [`compute_key`].
pub fn key_coordinate(key: i64) -> Vector3i {
    Vector3i::new(
        ((key & 0xffff_ffff) - TILE_RANGE) as i32,
        0,
        ((key >> 32) - TILE_RANGE) as i32,
    )
}

/// Number of steps between two coordinates. Height is ignored.
pub fn distance(a: Vector3i, b: Vector3i) -> i64 {
    let (ax, az, bx, bz) = (a.x as i64, a.z as i64, b.x as i64, b.z as i64);
    ((ax - bx).abs() + (ax + az - bx - bz).abs() + (az - bz).abs()) / 2
}

/// Axial offset of given direction, directions outside of 0 - 5 wrap around.
pub fn direction_offset(direction: i64) -> Vector3i {
    DIRECTIONS[direction.rem_euclid(DIRECTIONS.len() as i64) as usize]
}

/// Convert axial coordinate offset into world space XZ offset (ignoring
/// height).
pub fn offset_to_world(offset: Vector3i) -> Vector3 {
    let inner = size().inner_radius;
    let along_x = Vector2::new((inner * 2.) as f32, 0.) * offset.x as f32;
    let along_z = Vector2::from_angle((PI / 3.) as f32) * offset.z as f32 * inner as f32 * 2.;
    let xz = along_x + along_z;
    Vector3::new(xz.x, 0., xz.y)
}

/// Inverse of [`offset_to_world`].
pub fn world_to_offset(world: Vector3) -> Vector3i {
    let inner = size().inner_radius;
    let z = world.z as f64 / (inner * 3f64.sqrt());
    let x = (world.x as f64 - z * inner) / (inner * 2.);
    let y = -x - z;
    let mut rx = x.round();
    let mut rz = z.round();
    let ry = y.round();
    // fix the coordinate with the largest rounding error so they sum up to 0
    let dx = (rx - x).abs();
    let dz = (rz - z).abs();
    if dx > dz && dx > (ry - y).abs() {
        rx = -ry - rz;
    } else if dz > (ry - y).abs() {
        rz = -rx - ry;
    }
    Vector3i::new(rx as i32, 0, rz as i32)
}

/// Transform of a tile standing at given coordinate.
pub fn coordinate_transform(coordinate: Vector3i) -> Transform3D {
    let height = (coordinate.y as f64 * size().height) as f32;
    Transform3D::new(
        Basis::IDENTITY,
        offset_to_world(coordinate) + Vector3::new(0., height, 0.),
    )
}

/// See [`HexworldTile::encode_custom_data`].
pub fn encode_custom_data(material_layer: i64, side_drops: &[i64; 6], transition_state: bool) -> Color {
    debug_assert!(material_layer < TRANSITION_FLAG);
    let mut packed = [0.; 3];
    for (pair, value) in packed.iter_mut().enumerate() {
        let first = side_drops[pair * 2].clamp(0, MAX_SIDE_DROP);
        let second = side_drops[pair * 2 + 1].clamp(0, MAX_SIDE_DROP);
        *value = (first | second << 4) as f32;
    }
    let flag = if transition_state { TRANSITION_FLAG } else { 0 };
    Color::from_rgba((material_layer | flag) as f32, packed[0], packed[1], packed[2])
}

/// See [`HexworldTile::encode_transition`].
pub fn encode_transition(mut layer_a: i64, mut layer_b: i64, corner_blends: &[f64; 6]) -> Color {
    if layer_a >= MAX_TRANSITION_LAYERS || layer_b >= MAX_TRANSITION_LAYERS {
        godot_warn!("Hexworld: only first {MAX_TRANSITION_LAYERS} materials can be used in transitions");
        layer_a = layer_a.min(MAX_TRANSITION_LAYERS - 1);
        layer_b = layer_b.min(MAX_TRANSITION_LAYERS - 1);
    }
    let mut packed = [0.; 3];
    for (pair, value) in packed.iter_mut().enumerate() {
        let first = quantize_blend(corner_blends[pair * 2]);
        let second = quantize_blend(corner_blends[pair * 2 + 1]);
        *value = (first | second << 4) as f32;
    }
    Color::from_rgba(
        (layer_a + layer_b * MAX_TRANSITION_LAYERS) as f32,
        packed[0],
        packed[1],
        packed[2],
    )
}

fn quantize_blend(blend: f64) -> i64 {
    (blend.clamp(0., 1.) * MAX_TRANSITION_BLEND as f64).round() as i64
}

fn with_geometry<R>(f: impl FnOnce(&TileGeometry) -> R) -> R {
    GEOMETRY.with(|cell| {
        let mut geometry = cell.borrow_mut();
        f(geometry.get_or_insert_with(generate_geometry))
    })
}

fn read_size() -> TileSize {
    let radius = float_setting(SETTING_RADIUS, DEFAULT_RADIUS);
    let height = float_setting(SETTING_HEIGHT, DEFAULT_HEIGHT);
    TileSize {
        radius,
        inner_radius: radius * 3f64.sqrt() / 2.,
        height,
        size_scale: radius / DEFAULT_RADIUS,
    }
}

/// Number project setting, default if missing or not a number.
pub fn float_setting(name: &str, default: f64) -> f64 {
    let value = ProjectSettings::singleton()
        .get_setting_ex(name)
        .default_value(&default.to_variant())
        .done();
    value
        .try_to::<f64>()
        .or_else(|_| value.try_to::<i64>().map(|v| v as f64))
        .unwrap_or(default)
}

/// Corners of the tile top (corner n between directions n and n + 1) at given
/// height.
fn corners(radius: f64, y: f32) -> [Vector3; 6] {
    std::array::from_fn(|corner| {
        let xz = Vector2::from_angle((PI / 6. + corner as f64 * PI / 3.) as f32) * radius as f32;
        Vector3::new(xz.x, y, xz.y)
    })
}

fn generate_geometry() -> TileGeometry {
    let size = size();
    let mut shape = ConvexPolygonShape3D::new_gd();
    let half = (size.height / 2.) as f32;
    let mut points = PackedVector3Array::new();
    for (top, bottom) in corners(size.radius, half).into_iter().zip(corners(size.radius, -half)) {
        points.push(top);
        points.push(bottom);
    }
    shape.set_points(&points);
    TileGeometry {
        mesh: generate_mesh(size),
        shape,
    }
}

/// Hexagonal prism one level high with the top cap and a separate quad for
/// each side, so the shader can move bottom edges of sides independently.
/// Side vertices store side index and 1 on bottom edge (0 on top) in UV2.
fn generate_mesh(size: TileSize) -> Gd<ArrayMesh> {
    let top = (size.height / 2.) as f32;
    let corners = corners(size.radius, top);
    let down = Vector3::new(0., size.height as f32, 0.);

    let mut st = SurfaceTool::new_gd();
    st.begin(PrimitiveType::TRIANGLES);
    st.set_normal(Vector3::UP);
    st.set_uv2(Vector2::ZERO);
    for corner in 0..6 {
        for vertex in [Vector3::new(0., top, 0.), corners[corner], corners[(corner + 1) % 6]] {
            st.set_uv(Vector2::new(vertex.x, vertex.z));
            st.add_vertex(vertex);
        }
    }

    // side n lies between corners n - 1 and n, seen from outside corner n is on
    // the left. UVs match the former CylinderMesh: u goes once around against
    // the direction order, v goes 0 to 0.5 per level.
    for side in 0..6 {
        let left = corners[side];
        let right = corners[(side + 5) % 6];
        let u_left = (1 - side as i64).rem_euclid(6) as f32 / 6.;
        let u_right = u_left + 1. / 6.;
        st.set_normal(direction_to_world(side as i64));
        let quad = [
            (left, Vector2::new(u_left, 0.), 0.),
            (right, Vector2::new(u_right, 0.), 0.),
            (right - down, Vector2::new(u_right, 0.5), 1.),
            (left, Vector2::new(u_left, 0.), 0.),
            (right - down, Vector2::new(u_right, 0.5), 1.),
            (left - down, Vector2::new(u_left, 0.5), 1.),
        ];
        for (vertex, uv, bottom) in quad {
            st.set_uv(uv);
            st.set_uv2(Vector2::new(side as f32, bottom));
            st.add_vertex(vertex);
        }
    }

    if let Ok(material) = try_load::<ShaderMaterial>(TILE_MATERIAL_PATH) {
        st.set_material(&material);
    }
    st.generate_tangents();
    st.commit().expect("tile mesh can be generated")
}

/// Unit vector in world space pointing in given cardinal direction.
pub fn direction_to_world(direction: i64) -> Vector3 {
    let xz = Vector2::from_angle((direction as f64 * PI / 3.) as f32);
    Vector3::new(xz.x, 0., xz.y)
}

/// Single tile of a [Hexworld]. Tiles are stored in the scene by
/// [member Hexworld.tile_data], not as resources. Static methods hold the
/// hex grid math: axial coordinates in x and z, y is the height level.
#[derive(GodotClass)]
#[class(init, tool, base=RefCounted)]
pub struct HexworldTile {
    /// Axial coordinate, y is the height level.
    #[var]
    pub position: Vector3i,

    /// Tile color, not drawn (the instance color carries transition data),
    /// only black matters: see [member navigable].
    #[var]
    #[init(val = Color::WHITE)]
    pub color: Color,

    /// Name of the [HexworldMaterial] the tile is drawn with. Empty means the
    /// hexworld's [member Hexworld.default_material].
    #[var]
    pub material: StringName,

    /// Whether the tile's top is dithered between materials of its neighbours
    /// instead of showing a hard step, see [method Hexworld.get_transition_color].
    #[var]
    pub transition: bool,

    /// Key of the tile in hexworld indexes, see [method compute_key].
    #[var(get = get_key, no_set)]
    key: PhantomVar<i64>,

    /// Whether actors may stand on the tile (todo: only not black [member color]).
    #[var(get = is_navigable, no_set)]
    navigable: PhantomVar<bool>,

    /// Height level, y of [member position].
    #[var(get = get_height, no_set)]
    height: PhantomVar<i64>,

    /// Center of the tile's top level in the hexworld's space.
    #[var(get = get_world_position, no_set)]
    world_position: PhantomVar<Vector3>,

    /// Same as [member position].
    #[var(get = get_coordinate, set = set_coordinate)]
    coordinate: PhantomVar<Vector3i>,

    base: Base<RefCounted>,
}

impl HexworldTile {
    /// New tile with given properties.
    pub fn create(position: Vector3i, color: Color, material: StringName, transition: bool) -> Gd<Self> {
        Gd::from_init_fn(|base| Self {
            position,
            color,
            material,
            transition,
            key: PhantomVar::default(),
            navigable: PhantomVar::default(),
            height: PhantomVar::default(),
            world_position: PhantomVar::default(),
            coordinate: PhantomVar::default(),
            base,
        })
    }

    /// Whether actors may stand on the tile.
    pub fn navigable(&self) -> bool {
        self.color != Color::BLACK
    }
}

#[godot_api]
impl HexworldTile {
    #[constant]
    const TILE_RANGE: i64 = TILE_RANGE;

    /// Largest number of levels a single tile side can reach down, see
    /// [method encode_custom_data].
    #[constant]
    const MAX_SIDE_DROP: i64 = MAX_SIDE_DROP;

    /// Bit of the material layer channel of custom data marking a tile with
    /// linear transition, see [method encode_custom_data].
    #[constant]
    const TRANSITION_FLAG: i64 = TRANSITION_FLAG;

    /// Number of material layers that can take part in a transition, see
    /// [method encode_transition].
    #[constant]
    const MAX_TRANSITION_LAYERS: i64 = MAX_TRANSITION_LAYERS;

    /// Number of steps the blend of a transition corner is quantized to, see
    /// [method encode_transition].
    #[constant]
    const MAX_TRANSITION_BLEND: i64 = MAX_TRANSITION_BLEND;

    /// Number of cardinal directions, see [method get_direction].
    #[constant]
    const DIRECTION_COUNT: i64 = DIRECTIONS.len() as i64;

    /// Read tile size from project settings and regenerate tile mesh and
    /// shape. Existing Hexworld nodes need to be rebuilt afterwards.
    #[func]
    pub fn reload_settings() {
        SIZE.with(|cell| cell.set(Some(read_size())));
        GEOMETRY.with(|cell| cell.borrow_mut().take());
    }

    /// Outer radius (center to corner) of a tile in world units.
    #[func]
    pub fn get_tile_radius() -> f64 {
        size().radius
    }

    /// Inner radius (center to edge) of a tile in world units.
    #[func]
    pub fn get_tile_inner_radius() -> f64 {
        size().inner_radius
    }

    /// Height of a single tile level in world units.
    #[func]
    pub fn get_tile_height() -> f64 {
        size().height
    }

    /// Ratio of current tile radius to the default one. Useful for scaling
    /// visuals that were authored for the default tile size.
    #[func]
    pub fn get_size_scale() -> f64 {
        size().size_scale
    }

    /// Mesh of a single tile generated according to current tile size.
    #[func]
    pub fn get_tile_mesh() -> Gd<Mesh> {
        tile_mesh().upcast()
    }

    /// Collision shape of a single tile generated according to current tile
    /// size.
    #[func]
    pub fn get_tile_shape() -> Gd<Shape3D> {
        tile_shape().upcast()
    }

    /// Axial offset of given cardinal direction (0 - 5, see
    /// [constant DIRECTION_COUNT]). Direction `n` points at world angle
    /// `n * 60°` in the XZ plane.
    #[func]
    pub fn get_direction(direction: i64) -> Vector3i {
        direction_offset(direction)
    }

    /// Axial offsets of all cardinal directions, see [method get_direction].
    #[func]
    pub fn get_directions() -> Array<Vector3i> {
        DIRECTIONS.iter().copied().collect()
    }

    /// Multimesh custom data of a tile drawn by the tile shader.
    /// [param side_drops] contains for each direction (see
    /// [method get_direction]) the number of levels its side reaches down (0
    /// hides it). Two sides are packed into each of the g, b, a channels, so
    /// the values stay exact even in half floats. [param transition_state]
    /// marks a tile whose top is drawn using the instance color encoded by
    /// [method encode_transition].
    #[func]
    pub fn encode_custom_data(
        material_layer: i64,
        side_drops: Array<i64>,
        #[opt(default = false)] transition_state: bool,
    ) -> Color {
        if side_drops.len() != DIRECTIONS.len() {
            godot_error!(
                "HexworldTile.encode_custom_data: side_drops must have {} values",
                DIRECTIONS.len()
            );
            return Color::from_rgba(0., 0., 0., 0.);
        }
        let drops = std::array::from_fn(|i| side_drops.at(i));
        encode_custom_data(material_layer, &drops, transition_state)
    }

    /// Multimesh instance color of a tile with linear transition. Its top is
    /// dithered between material layers [param layer_a] and [param layer_b],
    /// [param corner_blends] contains for each top corner (corner n lies
    /// between directions n and n + 1) the share of [param layer_b] (0 - 1),
    /// which is interpolated across the top, center getting their average. The
    /// layers are packed in the r channel, corners quantized to 4 bits two per
    /// each of the g, b, a channels, so the values stay exact even in half
    /// floats.
    #[func]
    pub fn encode_transition(layer_a: i64, layer_b: i64, corner_blends: Array<f64>) -> Color {
        if corner_blends.len() != DIRECTIONS.len() {
            godot_error!(
                "HexworldTile.encode_transition: corner_blends must have {} values",
                DIRECTIONS.len()
            );
            return Color::from_rgba(0., 0., 0., 0.);
        }
        let blends = std::array::from_fn(|i| corner_blends.at(i));
        encode_transition(layer_a, layer_b, &blends)
    }

    /// Key of the tile at given coordinate in hexworld indexes. Height is
    /// ignored.
    #[func]
    pub fn compute_key(pos: Vector3i) -> i64 {
        compute_key(pos)
    }

    /// Number of steps between two coordinates. Height is ignored.
    #[func]
    pub fn distance(a: Vector3i, b: Vector3i) -> i64 {
        distance(a, b)
    }

    /// All coordinates whose distance from center is between min_distance and
    /// max_distance (inclusive). Y of the returned coordinates is copied from
    /// the center, so they usually need to be normalized using actual tiles.
    #[func]
    pub fn coordinates_in_range(
        center: Vector3i,
        max_distance: i64,
        #[opt(default = 0)] min_distance: i64,
    ) -> Array<Vector3i> {
        let mut out = Array::new();
        for x in -max_distance..=max_distance {
            for z in (-max_distance).max(-x - max_distance)..=max_distance.min(-x + max_distance) {
                let offset = Vector3i::new(x as i32, 0, z as i32);
                if distance(Vector3i::ZERO, offset) >= min_distance {
                    out.push(center + offset);
                }
            }
        }
        out
    }

    /// Coordinates exactly ring_distance tiles away from center, ordered
    /// counter-clockwise starting at direction 0 corner.
    #[func]
    pub fn coordinates_in_ring(center: Vector3i, ring_distance: i64) -> Array<Vector3i> {
        let mut out = Array::new();
        if ring_distance <= 0 {
            out.push(center);
            return out;
        }
        let mut coord = center + DIRECTIONS[0] * ring_distance as i32;
        for side in 0..6 {
            for _ in 0..ring_distance {
                out.push(coord);
                coord += DIRECTIONS[(side + 2) % 6];
            }
        }
        out
    }

    /// Unit vector in world space pointing in given cardinal direction.
    #[func]
    pub fn direction_to_world(direction: i64) -> Vector3 {
        direction_to_world(direction)
    }

    /// Convert axial coordinate offset into world space XZ offset (ignoring
    /// height).
    #[func]
    pub fn offset_to_world(offset: Vector3i) -> Vector3 {
        offset_to_world(offset)
    }

    /// Inverse of [method offset_to_world]: axial offset of the tile whose
    /// hexagon contains given world space XZ offset (height is ignored, y of
    /// the result is 0).
    #[func]
    pub fn world_to_offset(world: Vector3) -> Vector3i {
        world_to_offset(world)
    }

    /// Angle of given axial offset expressed in fractional cardinal directions
    /// (0 - 6, e.g. 0.5 is exactly between direction 0 and 1).
    #[func]
    pub fn offset_to_direction_angle(offset: Vector3i) -> f64 {
        let world = offset_to_world(offset);
        let angle = Vector2::new(world.x, world.z).angle() as f64 / (PI / 3.);
        fposmod(angle, 6.)
    }

    /// New tile with the same properties.
    #[func]
    pub fn copy(&self) -> Gd<HexworldTile> {
        Self::create(self.position, self.color, self.material.clone(), self.transition)
    }

    #[func]
    pub fn get_transform(&self) -> Transform3D {
        coordinate_transform(self.position)
    }

    /// Coordinate [param tile_distance] steps away in given cardinal direction.
    #[func]
    pub fn get_coordinate_in_direction(
        &self,
        cardinal_direction: i64,
        #[opt(default = 1)] tile_distance: i64,
    ) -> Vector3i {
        self.position + direction_offset(cardinal_direction) * tile_distance as i32
    }

    /// Number of steps to given coordinate, see [method distance].
    #[func]
    pub fn distance_to(&self, target_coord: Vector3i) -> i64 {
        distance(self.position, target_coord)
    }

    #[func]
    pub fn get_key(&self) -> i64 {
        compute_key(self.position)
    }

    #[func]
    pub fn is_navigable(&self) -> bool {
        self.navigable()
    }

    #[func]
    pub fn get_height(&self) -> i64 {
        self.position.y as i64
    }

    #[func]
    pub fn get_world_position(&self) -> Vector3 {
        coordinate_transform(self.position).origin
    }

    #[func]
    pub fn get_coordinate(&self) -> Vector3i {
        self.position
    }

    #[func]
    pub fn set_coordinate(&mut self, coordinate: Vector3i) {
        self.position = coordinate;
    }
}

#[godot_api]
impl IRefCounted for HexworldTile {
    fn to_string(&self) -> GString {
        let p = self.position;
        GString::from(format!("<HexworldTile_{}_{}_{}#{}>", p.x, p.y, p.z, self.base().instance_id()).as_str())
    }
}

/// Godot's `fposmod`: floating modulo with the sign of the divisor.
pub fn fposmod(x: f64, y: f64) -> f64 {
    let mut value = x % y;
    if (value < 0. && y > 0.) || (value > 0. && y < 0.) {
        value += y;
    }
    value + 0.
}
