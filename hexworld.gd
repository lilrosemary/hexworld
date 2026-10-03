@tool
class_name Hexworld
extends Node3D

## Y scale of the tile mesh for tiles whose sides are all hidden by
## neighbours. Not zero, so the transform stays invertible for the shader.
const FLAT_TILE_SCALE := 0.001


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

## All tiles of the world. Not stored directly, see [member tile_data].
var tiles: Array[HexworldTile]:
	set(v):
		tiles = v
		_reindex()
		force_update()

## Compact text serialization of [member tiles] used for saving the scene. One
## tile per line in format `x y z [color]`, sorted by z and x so the scene
## file produces readable diffs. Color is a html hex string and is omitted when
## white.
@export_storage var tile_data: String:
	get:
		return _serialize_tiles()
	set(v):
		tiles = _deserialize_tiles(v)

## Stored refernce to the multimesh used by floor instance. Populated when node
## enters tree.
var _floor_multi: MultiMesh

## Flag set when any value inside any tile changes, in which case we rerender.
var _tile_changed: bool = true

var index: Dictionary[int, HexworldTile] = {}

var _cached_colliders: Dictionary[int, HexBody3D] = {}


func _process(_delta: float) -> void:
	_update_floor()


func force_update() -> void:
	_tile_changed = true


func remove_tile(tile: HexworldTile) -> void:
	var idx := tiles.find(tile)
	if idx >= 0:
		tiles.remove_at(idx)
		if index.get(tile.key, null) == tile:
			index.erase(tile.key)
	force_update()


func add_tile(tile: HexworldTile) -> void:
	if not index.has(tile.key):
		tiles.append(tile)
		index[tile.key] = tile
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


## Find all existing tiles within given distance from center. If
## require_all is true and any of the tiles doesn't exist, empty array is
## returned instead.
func find_area_tiles(center: Vector3i, max_distance: int, require_all: bool = false) -> Array[HexworldTile]:
	var out: Array[HexworldTile]
	for coord in HexworldTile.coordinates_in_range(center, max_distance):
		var tile := find_tile(coord)
		if tile:
			out.append(tile)
		elif require_all:
			return []
	return out


## Throw away generated meshes and colliders and create them again. Needs to
## be called after tile size changes.
func rebuild() -> void:
	_clear_colliders()
	if _floor_multi:
		_floor_multi.mesh = HexworldTile.tile_mesh
	_update_floor_instance_params()
	force_update()


func _enter_tree() -> void:
	_create_floor()
	_update_floor()


func _exit_tree() -> void:
	_clear_colliders()


func _clear_colliders() -> void:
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
		_floor_multi.mesh = HexworldTile.tile_mesh
		_floor_multi.transform_format = MultiMesh.TRANSFORM_3D
		_floor_multi.use_colors = true
		floor_multi_instance.multimesh = _floor_multi
		floor_multi_instance.layers = 0b100
		floor_multi_instance.gi_mode = GeometryInstance3D.GI_MODE_STATIC
		floor_multi_instance.set_layer_mask_value(5, true)
	_update_floor_instance_params()


## Pass current tile size to the tile shader.
func _update_floor_instance_params() -> void:
	var floor_multi_instance := get_node_or_null("MultiMeshInstance") as MultiMeshInstance3D
	if floor_multi_instance:
		floor_multi_instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)


func _update_floor() -> void:
	if not _tile_changed:
		return

	var valid_tiles: Array[HexworldTile]
	valid_tiles.assign(tiles.filter(func (tile: HexworldTile) -> bool: return tile != null) if Engine.is_editor_hint() else tiles)

	# index first so get_tile_in_direction works
	_reindex()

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
		if heights.size() == HexworldTile.DIRECTIONS.size() and heights.min() >= tile.coordinate.y:
			# all sides are hidden by neighbours, flatten the tile into its top
			# cap so the sides don't get rendered
			transf = transf.scaled_local(Vector3(1, FLAT_TILE_SCALE, 1))
			transf = transf.translated(Vector3(0, (1. - FLAT_TILE_SCALE) * HexworldTile.tile_height / 2., 0))
		elif heights.size() > 0:
			var lowest_y := heights.min() as int
			var height_mul := tile.coordinate.y - lowest_y
			var scale_y := maxf(1, height_mul)
			transf = transf.scaled_local(Vector3(1, scale_y, 1))
			transf = transf.translated(Vector3(0, maxf(0, height_mul - 1) * -HexworldTile.tile_height / 2., 0))
		_floor_multi.set_instance_transform(idx, transf)

	var shape := HexworldTile.tile_shape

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


## Rebuild the coordinate index from current tiles
func _reindex() -> void:
	index.clear()
	for tile in tiles:
		if tile:
			index[tile.key] = tile


func _serialize_tiles() -> String:
	var sorted: Array[HexworldTile]
	sorted.assign(tiles.filter(func (tile: HexworldTile) -> bool: return tile != null))
	sorted.sort_custom(func (a: HexworldTile, b: HexworldTile) -> bool:
		return a.position.z < b.position.z or (a.position.z == b.position.z and a.position.x < b.position.x)
	)
	var lines := PackedStringArray()
	for tile in sorted:
		var line := "%d %d %d" % [tile.position.x, tile.position.y, tile.position.z]
		if tile.color != Color.WHITE:
			line += " " + tile.color.to_html(tile.color.a < 1.)
		lines.append(line)
	return "\n".join(lines)


func _deserialize_tiles(data: String) -> Array[HexworldTile]:
	var out: Array[HexworldTile]
	for line in data.split("\n", false):
		var parts := line.strip_edges().split(" ", false)
		if parts.is_empty():
			continue
		if parts.size() < 3 or parts.size() > 4:
			push_error("Hexworld: invalid tile line '%s'" % line)
			continue
		var tile := HexworldTile.new()
		tile.position = Vector3i(parts[0].to_int(), parts[1].to_int(), parts[2].to_int())
		if parts.size() == 4:
			tile.color = Color.html(parts[3])
		out.append(tile)
	return out
