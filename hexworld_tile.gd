@tool
class_name HexworldTile
extends Resource

@warning_ignore("integer_division")
const TILE_RANGE: int = (1 << 32 - 1) / 2

const TILE_HEIGHT := 0.25
const TILE_RADIUS := 0.5
const TILE_INNER_RADIUS := TILE_RADIUS * sqrt(3) / 2


static func compute_key(pos: Vector3i) -> int:
	return (pos.z + TILE_RANGE) << 32 | (pos.x + TILE_RANGE)

############## static end

@export var position: Vector3i:
	set(val):
		position = val
		emit_changed()

@export var color: Color = Color.WHITE:
	set(val):
		color = val
		emit_changed()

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
	var odd := absi(position.z) % 2 == 1
	var offset := Vector3(TILE_INNER_RADIUS, 0, 0) if odd else Vector3.ZERO
	var real_pos := Vector3(position) * Vector3(2 * TILE_INNER_RADIUS, TILE_HEIGHT, 0.75 * 2 * TILE_RADIUS) + offset
	return Transform3D().translated(real_pos)


func get_coordinate_in_direction(cardinal_direction: int) -> Vector3i:
	var direction_map := [
		Vector3i(1, 0, 0),
		Vector3i(0, 0, 1),
		Vector3i(-1, 0, 1),
		Vector3i(-1, 0, 0),
		Vector3i(-1, 0, -1),
		Vector3i(0, 0, -1),
	] if position.z % 2 == 0 else [
		Vector3i(1, 0, 0),
		Vector3i(1, 0, 1),
		Vector3i(0, 0, 1),
		Vector3i(-1, 0, 0),
		Vector3i(0, 0, -1),
		Vector3i(1, 0, -1),
	]
	return position + direction_map[cardinal_direction]


func _to_string() -> String:
	return "(%s):<HexworldTile_%s_%s_%s#%s>" % [resource_path, position.x, position.y, position.z, get_instance_id()]
