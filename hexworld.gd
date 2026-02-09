@tool
class_name Hexworld
extends Node3D


static func vec3_to_direction(vec3: Vector3) -> int:
	return vec2_to_direction(Utils.Vector.xz(vec3))


static func vec2_to_direction(vec2: Vector2) -> int:
	var v := floori(fmod(vec2.angle() / (PI / 3) + 0.5, 6))
	# todo: incorporate the condition into the formula so it's not <-3, 3> but 0-5: solution mod(6 + v)
	if v == -2:
		return 4
	elif v == -1:
		return 5
	else:
		return absi(v)


########## Static end

@export var tiles: Array[HexworldTile]

## Stored refernce to the multimesh used by floor instance. Populated when node
## enters tree.
var _floor_multi: MultiMesh

## Flag set when any value inside any tile changes, in which case we rerender.
var _tile_changed: bool = false

var index: Dictionary[int, HexworldTile] = {}


func force_update() -> void:
	_tile_changed = true
	_update_floor()


func remove_tile(tile: HexworldTile) -> void:
	var idx := tiles.find(tile)
	if idx >= 0:
		tiles.remove_at(idx)


func add_tile(tile: HexworldTile) -> void:
	if not index.has(tile.key):
		tiles.append(tile)


func get_tile_in_direction(tile: HexworldTile, direction: int) -> HexworldTile:
	var coord := tile.get_coordinate_in_direction(direction)
	var key := HexworldTile.compute_key(coord)
	return index.get(key, null)


func find_tile(coord: Vector3i) -> HexworldTile:
	return index.get(HexworldTile.compute_key(coord), null)


## Get max y coordinate on given tile's x,z coords
func find_height(coord: Vector3i) -> int:
	var hextile := find_tile(coord)
	if hextile:
		return hextile.height
	else:
		return 1000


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
		floor_multi_instance.layers = 0b100
		floor_multi_instance.gi_mode = GeometryInstance3D.GI_MODE_STATIC
		floor_multi_instance.set_layer_mask_value(5, true)


func _process(_delta: float) -> void:
	_update_floor()


func _update_floor() -> void:
	var valid_tiles := tiles.filter(func (tile: HexworldTile) -> bool: return tile != null) if Engine.is_editor_hint() else tiles

	# Would be nice to find better way to find out array was changed.
	if _floor_multi.instance_count == valid_tiles.size() and not _tile_changed:
		return

	index = {}

	# Decide how to provide shapes, but for that I need to decide whether this
	# addon is only for floor...
	_floor_multi.instance_count = tiles.size()
	for idx in range(valid_tiles.size()):
		var tile := valid_tiles[idx] as HexworldTile
		_floor_multi.set_instance_color(idx, tile.color)
		var heights := [
			get_tile_in_direction(tile, 0),
			get_tile_in_direction(tile, 1),
			get_tile_in_direction(tile, 2),
			get_tile_in_direction(tile, 3),
			get_tile_in_direction(tile, 4),
			get_tile_in_direction(tile, 5),
		].filter(func (v: HexworldTile) -> bool: return v != null).map(func (v: HexworldTile) -> int: return v.coordinate.y)
		var transf := tile.get_transform()
		if heights.size() > 0:
			var lowest_y := heights.min() as int
			var height_mul := tile.coordinate.y - lowest_y
			var scale_y := maxf(1, height_mul)
			# todo: go over again whether it makes sense
			transf = transf.scaled_local(Vector3(1, scale_y, 1))
			transf = transf.translated(Vector3(0, maxf(0, height_mul - 1) * -HexworldTile.TILE_HEIGHT / 2., 0))
		_floor_multi.set_instance_transform(idx, transf)
		if not tile.changed.is_connected(_flag_tile_changed):
			tile.changed.connect(_flag_tile_changed)
		index[tile.key] = tile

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
