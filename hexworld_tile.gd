@tool
## Single tile of a [Hexworld]. Tiles are stored in the scene by
## [member Hexworld.tile_data], not as resources.
class_name HexworldTile
extends RefCounted

@warning_ignore("integer_division")
const TILE_RANGE: int = (1 << 32 - 1) / 2

## Project setting with the tile's outer radius (center to corner) in world
## units.
const SETTING_RADIUS := "hexworld/tile/radius"

## Project setting with the height of a single tile level in world units.
const SETTING_HEIGHT := "hexworld/tile/height"

const DEFAULT_RADIUS := 0.5

const DEFAULT_HEIGHT := 0.25

## Largest number of levels a single tile side can reach down, see
## [method encode_custom_data].
const MAX_SIDE_DROP := 15

## Bit of the material layer channel of custom data marking a tile with linear
## transition, see [method encode_custom_data].
const TRANSITION_FLAG := 1024

## Number of material layers that can take part in a transition, see
## [method encode_transition].
const MAX_TRANSITION_LAYERS := 32

## Number of steps the blend of a transition corner is quantized to, see
## [method encode_transition].
const MAX_TRANSITION_BLEND := 15

## Material the tile mesh is drawn with.
const TILE_MATERIAL := preload("res://addons/hexworld/tile_material.tres")

## Axial offsets of the six cardinal directions. Direction index `n` points at
## world angle `n * 60°` in the XZ plane.
const DIRECTIONS: Array[Vector3i] = [
	Vector3i(1, 0, 0),
	Vector3i(0, 0, 1),
	Vector3i(-1, 0, 1),
	Vector3i(-1, 0, 0),
	Vector3i(0, 0, -1),
	Vector3i(1, 0, -1),
]

## Outer radius (center to corner) of a tile in world units.
static var tile_radius: float

## Inner radius (center to edge) of a tile in world units.
static var tile_inner_radius: float

## Height of a single tile level in world units.
static var tile_height: float

## Ratio of current tile radius to the default one. Useful for scaling visuals
## that were authored for the default tile size.
static var size_scale: float

## Mesh of a single tile generated according to current tile size.
static var tile_mesh: Mesh

## Collision shape of a single tile generated according to current tile size.
static var tile_shape: Shape3D


static func _static_init() -> void:
	reload_settings()


## Read tile size from project settings and regenerate tile mesh and shape.
## Existing Hexworld nodes need to be rebuilt afterwards.
static func reload_settings() -> void:
	tile_radius = ProjectSettings.get_setting(SETTING_RADIUS, DEFAULT_RADIUS)
	tile_height = ProjectSettings.get_setting(SETTING_HEIGHT, DEFAULT_HEIGHT)
	tile_inner_radius = tile_radius * sqrt(3) / 2
	size_scale = tile_radius / DEFAULT_RADIUS
	tile_mesh = _generate_mesh()
	var shape := ConvexPolygonShape3D.new()
	var points: PackedVector3Array
	for corner in range(6):
		var xz := Vector2.from_angle(PI / 6. + corner * PI / 3.) * tile_radius
		points.append(Vector3(xz.x, tile_height / 2., xz.y))
		points.append(Vector3(xz.x, -tile_height / 2., xz.y))
	shape.points = points
	tile_shape = shape


## Multimesh custom data of a tile drawn by the tile shader. [param side_drops]
## contains for each direction (see [constant DIRECTIONS]) the number of
## levels its side reaches down (0 hides it). Two sides are packed into each
## of the g, b, a channels, so the values stay exact even in half floats.
## [param transition] marks a tile whose top is drawn using the instance color
## encoded by [method encode_transition].
static func encode_custom_data(material_layer: int, side_drops: Array[int], transition_state: bool = false) -> Color:
	assert(side_drops.size() == DIRECTIONS.size())
	assert(material_layer < TRANSITION_FLAG)
	var packed: Array[int] = []
	for pair in range(3):
		var first := clampi(side_drops[pair * 2], 0, MAX_SIDE_DROP)
		var second := clampi(side_drops[pair * 2 + 1], 0, MAX_SIDE_DROP)
		packed.append(first | second << 4)
	return Color(material_layer | (TRANSITION_FLAG if transition_state else 0), packed[0], packed[1], packed[2])


## Multimesh instance color of a tile with linear transition. Its top is
## dithered between material layers [param layer_a] and [param layer_b],
## [param corner_blends] contains for each top corner (corner n lies between
## directions n and n + 1) the share of [param layer_b] (0 - 1), which is
## interpolated across the top, center getting their average. The layers are
## packed in the r channel, corners quantized to 4 bits two per each of the
## g, b, a channels, so the values stay exact even in half floats.
static func encode_transition(layer_a: int, layer_b: int, corner_blends: Array[float]) -> Color:
	assert(corner_blends.size() == DIRECTIONS.size())
	if layer_a >= MAX_TRANSITION_LAYERS or layer_b >= MAX_TRANSITION_LAYERS:
		push_warning("Hexworld: only first %d materials can be used in transitions" % MAX_TRANSITION_LAYERS)
		layer_a = mini(layer_a, MAX_TRANSITION_LAYERS - 1)
		layer_b = mini(layer_b, MAX_TRANSITION_LAYERS - 1)
	var packed: Array[int] = []
	for pair in range(3):
		var first := roundi(clampf(corner_blends[pair * 2], 0., 1.) * MAX_TRANSITION_BLEND)
		var second := roundi(clampf(corner_blends[pair * 2 + 1], 0., 1.) * MAX_TRANSITION_BLEND)
		packed.append(first | second << 4)
	return Color(layer_a + layer_b * MAX_TRANSITION_LAYERS, packed[0], packed[1], packed[2])


static func compute_key(pos: Vector3i) -> int:
	return (pos.z + TILE_RANGE) << 32 | (pos.x + TILE_RANGE)


static func distance(a: Vector3i, b: Vector3i) -> int:
	@warning_ignore("INTEGER_DIVISION")
	return (absi(a.x - b.x) + absi(a.x + a.z - b.x - b.z) + absi(a.z - b.z)) / 2


## All coordinates whose distance from center is between min_distance and
## max_distance (inclusive). Y of the returned coordinates is copied from the
## center, so they usually need to be normalized using actual tiles.
static func coordinates_in_range(center: Vector3i, max_distance: int, min_distance: int = 0) -> Array[Vector3i]:
	var out: Array[Vector3i]
	for x in range(-max_distance, max_distance + 1):
		for z in range(maxi(-max_distance, -x - max_distance), mini(max_distance, -x + max_distance) + 1):
			var offset := Vector3i(x, 0, z)
			if distance(Vector3i.ZERO, offset) >= min_distance:
				out.append(center + offset)
	return out


## Coordinates exactly ring_distance tiles away from center, ordered
## counter-clockwise starting at direction 0 corner.
static func coordinates_in_ring(center: Vector3i, ring_distance: int) -> Array[Vector3i]:
	if ring_distance <= 0:
		return [center]
	var out: Array[Vector3i]
	var coord := center + DIRECTIONS[0] * ring_distance
	for side in range(6):
		for _i in range(ring_distance):
			out.append(coord)
			coord += DIRECTIONS[(side + 2) % 6]
	return out


## Unit vector in world space pointing in given cardinal direction.
static func direction_to_world(direction: int) -> Vector3:
	var xz := Vector2.from_angle(direction * PI / 3.)
	return Vector3(xz.x, 0, xz.y)


## Convert axial coordinate offset into world space XZ offset (ignoring
## height).
static func offset_to_world(offset: Vector3i) -> Vector3:
	var xz := offset.x * Vector2(tile_inner_radius * 2, 0) + offset.z * Vector2.from_angle(PI / 3.) * tile_inner_radius * 2
	return Vector3(xz.x, 0, xz.y)


## Inverse of [method offset_to_world]: axial offset of the tile whose
## hexagon contains given world space XZ offset (height is ignored, y of the
## result is 0).
static func world_to_offset(world: Vector3) -> Vector3i:
	var z := world.z / (tile_inner_radius * sqrt(3))
	var x := (world.x - z * tile_inner_radius) / (tile_inner_radius * 2)
	var y := -x - z
	var rx := roundf(x)
	var rz := roundf(z)
	var ry := roundf(y)
	# fix the coordinate with the largest rounding error so they sum up to 0
	var dx := absf(rx - x)
	var dz := absf(rz - z)
	if dx > dz and dx > absf(ry - y):
		rx = -ry - rz
	elif dz > absf(ry - y):
		rz = -rx - ry
	return Vector3i(int(rx), 0, int(rz))


## Angle of given axial offset expressed in fractional cardinal directions
## (0 - 6, e.g. 0.5 is exactly between direction 0 and 1).
static func offset_to_direction_angle(offset: Vector3i) -> float:
	var world := offset_to_world(offset)
	return fposmod(Vector2(world.x, world.z).angle() / (PI / 3.), 6.)


## Hexagonal prism one level high with the top cap and a separate quad for
## each side, so the shader can move bottom edges of sides independently.
## Side vertices store side index and 1 on bottom edge (0 on top) in UV2.
static func _generate_mesh() -> Mesh:
	var top := tile_height / 2.
	var corners: Array[Vector3] = []
	for corner in range(6):
		var xz := Vector2.from_angle(PI / 6. + corner * PI / 3.) * tile_radius
		corners.append(Vector3(xz.x, top, xz.y))
	var down := Vector3(0, tile_height, 0)

	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	st.set_normal(Vector3.UP)
	st.set_uv2(Vector2.ZERO)
	for corner in range(6):
		for vertex: Vector3 in [Vector3(0, top, 0), corners[corner], corners[(corner + 1) % 6]]:
			st.set_uv(Vector2(vertex.x, vertex.z))
			st.add_vertex(vertex)

	# side n lies between corners n - 1 and n, seen from outside corner n is on
	# the left. UVs match the former CylinderMesh: u goes once around against
	# the direction order, v goes 0 to 0.5 per level.
	for side in range(6):
		var left := corners[side]
		var right := corners[(side + 5) % 6]
		var u_left := posmod(1 - side, 6) / 6.
		var u_right := u_left + 1. / 6.
		st.set_normal(direction_to_world(side))
		var quad: Array[Array] = [
			[left, Vector2(u_left, 0), 0.], [right, Vector2(u_right, 0), 0.], [right - down, Vector2(u_right, 0.5), 1.],
			[left, Vector2(u_left, 0), 0.], [right - down, Vector2(u_right, 0.5), 1.], [left - down, Vector2(u_left, 0.5), 1.],
		]
		for vertex in quad:
			st.set_uv(vertex[1] as Vector2)
			st.set_uv2(Vector2(side, vertex[2] as float))
			st.add_vertex(vertex[0] as Vector3)

	st.set_material(TILE_MATERIAL)
	st.generate_tangents()
	return st.commit()


############## static end

var position: Vector3i

var color: Color = Color.WHITE

## Name of the [HexworldMaterial] the tile is drawn with. Empty means the
## hexworld's [member Hexworld.default_material].
var material: StringName

## Whether the tile's top is dithered between materials of its neighbours
## instead of showing a hard step, see [method Hexworld.get_transition_color].
var transition: bool = false

var key: int:
	get:
		return compute_key(self.position)

# todo
var navigable: bool:
	get:
		return color != Color.BLACK

var height: int:
	get:
		return position.y

var world_position: Vector3:
	get:
		return get_transform().origin

var coordinate: Vector3i:
	get():
		return position
	set(v):
		position = v


## New tile with the same properties.
func copy() -> HexworldTile:
	var out := HexworldTile.new()
	out.position = position
	out.color = color
	out.material = material
	out.transition = transition
	return out


func get_transform() -> Transform3D:
	return Transform3D().translated(offset_to_world(coordinate) + Vector3(0, coordinate.y * tile_height, 0))


func get_coordinate_in_direction(cardinal_direction: int, tile_distance: int = 1) -> Vector3i:
	return position + DIRECTIONS[cardinal_direction] * tile_distance


func distance_to(target_coord: Vector3i) -> int:
	return distance(coordinate, target_coord)


func _to_string() -> String:
	return "<HexworldTile_%s_%s_%s#%s>" % [position.x, position.y, position.z, get_instance_id()]
