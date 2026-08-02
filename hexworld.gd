@tool
class_name Hexworld
extends Node3D


static func vec3_to_direction(vec3: Vector3) -> int:
	return vec2_to_direction(Utils.Vector.xz(vec3))


static func vec2_to_direction(vec2: Vector2) -> int:
	var v := floori(fmod(vec2.angle() / (PI / 3) + 0.5, 6))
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
var _tile_changed: bool = true

var index: Dictionary[int, HexworldTile] = {}

var _cached_colliders: Dictionary[int, HexBody3D] = {}


func force_update() -> void:
	_tile_changed = true
	_update_floor()


func remove_tile(tile: HexworldTile) -> void:
	var idx := tiles.find(tile)
	if idx >= 0:
		tiles.remove_at(idx)
	force_update()


func add_tile(tile: HexworldTile) -> void:
	if not index.has(tile.key):
		tiles.append(tile)
	force_update()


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


func _exit_tree() -> void:
	for key in _cached_colliders:
		var body := _cached_colliders[key] as HexBody3D
		if is_instance_valid(body):
			body.queue_free()
	_cached_colliders.clear()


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


func _update_floor() -> void:
	if not _tile_changed:
		return

	var valid_tiles: Array[HexworldTile]
	valid_tiles.assign(tiles.filter(func (tile: HexworldTile) -> bool: return tile != null) if Engine.is_editor_hint() else tiles)

	# index first so get_tile_in_direction works
	for tile in valid_tiles:
		index[tile.key] = tile

	_floor_multi.instance_count = valid_tiles.size()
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
			transf = transf.scaled_local(Vector3(1, scale_y, 1))
			transf = transf.translated(Vector3(0, maxf(0, height_mul - 1) * -HexworldTile.TILE_HEIGHT / 2., 0))
		_floor_multi.set_instance_transform(idx, transf)

	var shape := preload("./tile_meshes/floor_tile_shape.tres")

	var new_keys: Dictionary[int, bool] = {}
	for tile in valid_tiles:
		new_keys[tile.key] = true

	var keys_to_remove: Array[int] = []
	for key in _cached_colliders:
		if not new_keys.has(key):
			keys_to_remove.append(key)
	for key in keys_to_remove:
		var body := _cached_colliders[key] as HexBody3D
		if is_instance_valid(body):
			remove_child(body)
			body.queue_free()
		_cached_colliders.erase(key)

	for tile in valid_tiles:
		if not _cached_colliders.has(tile.key):
			var new_body := HexBody3D.new(tile)
			var collider := CollisionShape3D.new()
			collider.shape = shape
			new_body.add_child(collider)
			new_body.name = "Collider_" + str(tile.key)
			add_child(new_body)
			new_body.collision_layer = Utils.get_collision_layer("HexworldEditor")
			_cached_colliders[tile.key] = new_body

	for key in _cached_colliders:
		var body: HexBody3D = _cached_colliders[key]
		if is_instance_valid(body):
			body.tile = index[key]
			body.transform = index[key].get_transform()

	_tile_changed = false


func _flag_tile_changed() -> void:
	_tile_changed = true
