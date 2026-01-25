@tool
class_name HexworldTile
extends Resource

const TILE_HEIGHT := 0.25
const TILE_RADIUS := 1
const TILE_INNER_RADIUS := TILE_RADIUS * sqrt(3) / 2

@export var position: Vector3i:
	set(val):
		position = val
		emit_changed()

@export var color: Color:
	set(val):
		color = val
		emit_changed()


func get_transform() -> Transform3D:
	var odd := position.z % 2 == 1
	var offset := Vector3(0.5 * TILE_INNER_RADIUS, 0, 0) if odd else Vector3.ZERO
	var real_pos := Vector3(position) * Vector3(TILE_INNER_RADIUS, TILE_HEIGHT, 0.75 * TILE_RADIUS) + offset
	return Transform3D().translated(real_pos)
