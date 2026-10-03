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
	var mesh := (load("res://addons/hexworld/tile_meshes/floor_tile.tres") as CylinderMesh).duplicate() as CylinderMesh
	mesh.top_radius = tile_radius
	mesh.bottom_radius = tile_radius
	mesh.height = tile_height
	tile_mesh = mesh
	var shape := ConvexPolygonShape3D.new()
	var points: PackedVector3Array
	for corner in range(6):
		var xz := Vector2.from_angle(PI / 6. + corner * PI / 3.) * tile_radius
		points.append(Vector3(xz.x, tile_height / 2., xz.y))
		points.append(Vector3(xz.x, -tile_height / 2., xz.y))
	shape.points = points
	tile_shape = shape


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


## Angle of given axial offset expressed in fractional cardinal directions
## (0 - 6, e.g. 0.5 is exactly between direction 0 and 1).
static func offset_to_direction_angle(offset: Vector3i) -> float:
	var world := offset_to_world(offset)
	return fposmod(Vector2(world.x, world.z).angle() / (PI / 3.), 6.)


############## static end

var position: Vector3i

var color: Color = Color.WHITE

## Name of the [HexworldMaterial] the tile is drawn with. Empty means the
## hexworld's [member Hexworld.default_material].
var material: StringName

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


func get_transform() -> Transform3D:
	return Transform3D().translated(offset_to_world(coordinate) + Vector3(0, coordinate.y * tile_height, 0))


func get_coordinate_in_direction(cardinal_direction: int, tile_distance: int = 1) -> Vector3i:
	return position + DIRECTIONS[cardinal_direction] * tile_distance


func distance_to(target_coord: Vector3i) -> int:
	return distance(coordinate, target_coord)


func _to_string() -> String:
	return "<HexworldTile_%s_%s_%s#%s>" % [position.x, position.y, position.z, get_instance_id()]
