@tool
class_name Hexworld
extends Node3D

@warning_ignore("integer_division")
const TILE_RANGE: int = (1 << 32 - 1) / 2


static func get_tile_key(pos: Vector3i) -> int:
	return (pos.z + TILE_RANGE) << 32 | (pos.x + TILE_RANGE)

############## static end

@export var tiles: Array[HexworldTile]

## Stored refernce to the multimesh used by floor instance. Populated when node
## enters tree.
var _floor_multi: MultiMesh

## Flag set when any value inside any tile changes, in which case we rerender.
var _tile_changed: bool = false


func force_update() -> void:
	_tile_changed = true
	_update_floor()


func remove_tile(tile: HexworldTile) -> void:
	var idx := tiles.find(tile)
	if idx >= 0:
		tiles.remove_at(idx)


func _enter_tree() -> void:
	_create_floor()
	_update_floor()


func _create_floor() -> void:
	if not has_node("MultiMeshInstance"):
		var floor_multi_instance := MultiMeshInstance3D.new()
		floor_multi_instance.name = &"MultiMeshInstance"
		add_child(floor_multi_instance)
		_floor_multi = MultiMesh.new()
		_floor_multi.mesh = preload("./tile_meshes/floor_tile.tres")
		_floor_multi.transform_format = MultiMesh.TRANSFORM_3D
		_floor_multi.use_colors = true
		floor_multi_instance.multimesh = _floor_multi


func _process(_delta: float) -> void:
	_update_floor()


func _update_floor() -> void:
	var valid_tiles := tiles.filter(func (tile: HexworldTile) -> bool: return tile != null) if Engine.is_editor_hint() else tiles

	# Would be nice to find better way to find out array was changed.
	if _floor_multi.instance_count == valid_tiles.size() and not _tile_changed:
		return

	# Decide how to provide shapes, but for that I need to decide whether this
	# addon is only for floor...
	_floor_multi.instance_count = tiles.size()
	for idx in range(valid_tiles.size()):
		var tile := valid_tiles[idx] as HexworldTile
		_floor_multi.set_instance_color(idx, tile.color)
		_floor_multi.set_instance_transform(idx, tile.get_transform())
		if not tile.changed.is_connected(_flag_tile_changed):
			tile.changed.connect(_flag_tile_changed)

	if Engine.is_editor_hint():
		var shape := preload("./tile_meshes/floor_tile_shape.tres")
		for node in find_children("Collider*", "", false, false):
			remove_child(node)
			node.queue_free()
		for idx in range(valid_tiles.size()):
			var tile := valid_tiles[idx] as HexworldTile
			var body := HexBody3D.new(tile)
			var collider := CollisionShape3D.new()
			collider.shape = shape
			body.add_child(collider)
			body.name = "Collider%s" % idx
			add_child(body)
			body.collision_layer = Utils.get_collision_layer("HexworldEditor")
			body.transform = tile.get_transform()

	_tile_changed = false


func _flag_tile_changed() -> void:
	_tile_changed = true
