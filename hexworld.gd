@tool
class_name Hexworld
extends Node3D

## Number of levels the sides of tiles reach down at the edge of the world,
## where there is no neighbour.
const EDGE_SIDE_DROP := 1

## Level stored in the height map where there is no tile, see
## [method get_height_map].
const NO_TILE_LEVEL := -1000000.

## Project setting with the physics layers (bitmask) of tile colliders, which
## the editor plugin uses for picking tiles.
const SETTING_COLLISION_LAYER := "hexworld/editor/collision_layer"

## Physics layer 15.
const DEFAULT_COLLISION_LAYER := 1 << 14


## Physics layers (bitmask) of tile colliders, see
## [constant SETTING_COLLISION_LAYER].
static func get_collision_layer() -> int:
	return ProjectSettings.get_setting(SETTING_COLLISION_LAYER, DEFAULT_COLLISION_LAYER)


static func vec3_to_direction(vec3: Vector3) -> int:
	return vec2_to_direction(Vector2(vec3.x, vec3.z))


static func vec2_to_direction(vec2: Vector2) -> int:
	var v := floori(fmod(vec2.angle() / (PI / 3) + 0.5, 6))
	if v == -2:
		return 4
	elif v == -1:
		return 5
	else:
		return absi(v)


## Get tile whose collider was hit by a physics query (ray or shape
## intersection result), or null if no hexworld tile was hit.
static func find_collision_tile(result: Dictionary) -> HexworldTile:
	var hexworld := result.get("collider") as Hexworld
	if hexworld:
		return hexworld._body_tiles.get(result["rid"] as RID, null)
	return null


########## Static end

## Emitted once the tiles were rebuilt after a change, [member index] is up to
## date.
signal tiles_updated()

## All tiles of the world. Not stored directly, see [member tile_data].
var tiles: Array[HexworldTile]:
	set(v):
		tiles = v
		_reindex()
		force_update()

## Compact text serialization of [member tiles] used for saving the scene. One
## tile per line in format `x y z [material] [#color] [~]`, sorted by z and x
## so the scene file produces readable diffs. Material is omitted for tiles
## using [member default_material], color is a html hex string prefixed by `#`
## and is omitted when white, `~` marks [member HexworldTile.transition].
@export_storage var tile_data: String:
	get:
		return _serialize_tiles()
	set(v):
		tiles = _deserialize_tiles(v)

## Material of tiles which don't specify one, see [member HexworldTile.material].
@export var default_material: StringName = &"grass":
	set(v):
		default_material = v
		force_update()

@export_group("See-through")

## Radius of the circle in which tiles covering [member see_through_origin]
## fade out, in world units measured at the origin's depth. 0 disables it.
@export_range(0., 5., 0.05, "or_greater") var see_through_radius: float = 0.9:
	set(v):
		see_through_radius = v
		_update_see_through_params()

## Height of the circle's center above [member see_through_origin] in world
## units, e.g. the middle of the player's body.
@export_range(0., 2., 0.05, "or_greater") var see_through_center_height: float = 0.4:
	set(v):
		see_through_center_height = v
		_update_see_through_params()

## Minimal height of a tile's top above [member see_through_origin] in world
## units for the tile to fade out, so low steps stay solid. Default is two
## levels of the default tile height.
@export_range(0., 2., 0.05, "or_greater") var see_through_min_height: float = 0.5:
	set(v):
		see_through_min_height = v
		_update_see_through_params()

## Opacity of the covering tiles in the center of the see-through circle.
@export_range(0., 1., 0.01) var see_through_opacity: float = 0.2:
	set(v):
		see_through_opacity = v
		_update_see_through_params()

## Size of the see-through noise blobs in texture texels.
@export_range(0.5, 16., 0.5) var see_through_grain: float = 4.:
	set(v):
		see_through_grain = v
		_update_see_through_params()

@export_group("")

## Floor point (e.g. under the player) that tiles shouldn't hide. Tiles higher
## than it fade out within [member see_through_radius] around it on screen,
## where something else than the void inside tiles is behind them, see
## [member see_through_center_height]. Disabled until set.
var see_through_origin: Vector3:
	set(v):
		see_through_origin = v
		_see_through_active = true
		_update_see_through_params()

var _see_through_active: bool = false

## Stored refernce to the multimesh used by floor instance. Populated when node
## enters tree.
var _floor_multi: MultiMesh

## Material of the floor multimesh, its texture arrays contain materials of
## [member _material_layers].
var _floor_material: ShaderMaterial

## Texture array layer of each material loaded into [member _floor_material].
var _material_layers: Dictionary[StringName, int] = {}

## Flag set when any value inside any tile changes, in which case we rerender.
var _tile_changed: bool = true

var index: Dictionary[int, HexworldTile] = {}

## Physics bodies of tiles indexed by tile key. Created directly in the physics
## server, since thousands of nodes slow down whole tree operations (e.g.
## propagate_call).
var _tile_bodies: Dictionary[int, RID] = {}

## Tiles indexed by their physics body, see find_collision_tile
var _body_tiles: Dictionary[RID, HexworldTile] = {}

## Axial coordinate of the tile in texel (0, 0) of the height map, see
## [method get_height_map].
var height_map_offset: Vector2i

var _height_map: ImageTexture

## Height levels of tiles, used by [method find_ray_tiles]. May contain levels
## no tile has anymore until the next reindex.
var _heights: Dictionary[int, bool] = {}


## Texture of tile levels for shaders (FORMAT_RF), texel (x, z) holds level
## of tile at axial coordinate (x, z) + [member height_map_offset] or
## [constant NO_TILE_LEVEL]. See [code]hexworld_height_map.gdshaderinc[/code].
## Updated with tiles, see [signal tiles_updated].
func get_height_map() -> ImageTexture:
	return _height_map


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
		_heights[tile.height] = true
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


## All tiles whose top is crossed by the ray (in global space) from
## [param origin] in [param direction], including tiles hidden behind other
## tiles, sorted from the nearest to the origin. Doesn't use physics, so it
## can be used to pick tiles covered by walls.
func find_ray_tiles(origin: Vector3, direction: Vector3) -> Array[HexworldTile]:
	var to_local_transform := global_transform.affine_inverse() if is_inside_tree() else Transform3D()
	var local_origin := to_local_transform * origin
	var local_direction := to_local_transform.basis * direction
	var hits: Array[HexworldTile] = []
	var distances: Dictionary[HexworldTile, float] = {}
	if is_zero_approx(local_direction.y):
		return hits
	for level in _heights:
		var top := (level + 0.5) * HexworldTile.tile_height
		var distance := (top - local_origin.y) / local_direction.y
		if distance < 0:
			continue
		var point := local_origin + local_direction * distance
		var tile := find_tile(HexworldTile.world_to_offset(point))
		if tile and tile.height == level:
			hits.append(tile)
			distances[tile] = distance
	hits.sort_custom(func (a: HexworldTile, b: HexworldTile) -> bool: return distances[a] < distances[b])
	return hits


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


## Name of the material given tile is drawn with.
func get_tile_material(tile: HexworldTile) -> StringName:
	return tile.material if tile.material else default_material


## Value of [member HexworldTile.material] for a tile drawn with given
## material, so tiles with the default material keep following it.
func normalize_material(material_name: StringName) -> StringName:
	return &"" if material_name == default_material else material_name


## Layer of given material (empty = default) in floor texture arrays.
## Materials which are not loaded yet get the default material's layer until
## the next floor update.
func get_material_layer(material_name: StringName) -> int:
	var key := material_name if material_name else default_material
	return _material_layers.get(key, _material_layers.get(default_material, 0))


## Multimesh instance color of a tile with [member HexworldTile.transition],
## see [method HexworldTile.encode_transition]. [param neighbours] contains
## the neighbouring tile (or null) in each direction. Each top corner gets the
## share of materials of the tiles meeting there, see
## [method _get_corner_weights], and the tile is dithered between the two
## materials prevailing on its corners.
func get_transition_color(tile: HexworldTile, neighbours: Array[HexworldTile]) -> Color:
	var corner_weights: Array[Dictionary] = []
	var totals: Dictionary[int, float] = {}
	for corner in range(HexworldTile.DIRECTIONS.size()):
		var weights := _get_corner_weights([tile, neighbours[corner], neighbours[(corner + 1) % neighbours.size()]])
		corner_weights.append(weights)
		for layer in weights:
			totals[layer] = (totals.get(layer, 0.) as float) + weights[layer]
	var layers: Array[int]
	layers.assign(totals.keys())
	layers.sort_custom(func (a: int, b: int) -> bool:
		return totals[a] > totals[b] if not is_equal_approx(totals[a], totals[b]) else a < b
	)
	var layer_a := layers[0]
	var layer_b := layers[1] if layers.size() > 1 else layer_a
	var blends: Array[float] = []
	for weights: Dictionary in corner_weights:
		var weight_a: float = weights.get(layer_a, 0.)
		var weight_b: float = weights.get(layer_b, 0.)
		# corner of only other materials, keep it in the middle
		blends.append(weight_b / (weight_a + weight_b) if weight_a + weight_b > 0. else 0.5)
	return HexworldTile.encode_transition(layer_a, layer_b, blends)


## Shader material the tiles are drawn with. Can be used to draw tiles outside
## of the hexworld (e.g. previews) with the same textures.
func get_floor_material() -> ShaderMaterial:
	if not _floor_material:
		_floor_material = HexworldTile.TILE_MATERIAL.duplicate() as ShaderMaterial
	return _floor_material


## Rebuild floor texture arrays on next update. Call
## [method HexworldMaterial.clear_cache] first for changed textures to load.
func reload_materials() -> void:
	_material_layers.clear()
	force_update()


## Throw away generated meshes and colliders and create them again. Needs to
## be called after tile size changes.
func rebuild() -> void:
	_clear_colliders()
	if _floor_multi:
		_floor_multi.mesh = HexworldTile.tile_mesh
	_update_floor_instance_params()
	force_update()


func _validate_property(property: Dictionary) -> void:
	if property["name"] == "default_material":
		property["hint"] = PROPERTY_HINT_ENUM_SUGGESTION
		property["hint_string"] = ",".join(HexworldMaterial.list_available())


func _enter_tree() -> void:
	set_notify_transform(true)
	_create_floor()
	# colliders are freed when exiting tree, so they need to be recreated
	force_update()
	_update_floor()


func _exit_tree() -> void:
	_clear_colliders()


func _notification(what: int) -> void:
	if what == NOTIFICATION_TRANSFORM_CHANGED:
		_update_collider_transforms()
		_update_see_through_params()


func _clear_colliders() -> void:
	for key in _tile_bodies:
		PhysicsServer3D.free_rid(_tile_bodies[key])
	_tile_bodies.clear()
	_body_tiles.clear()


func _create_floor() -> void:
	if not has_node("MultiMeshInstance"):
		var floor_multi_instance := MultiMeshInstance3D.new()
		floor_multi_instance.name = &"MultiMeshInstance"
		add_child(floor_multi_instance)
		_floor_multi = MultiMesh.new()
		_floor_multi.mesh = HexworldTile.tile_mesh
		_floor_multi.transform_format = MultiMesh.TRANSFORM_3D
		_floor_multi.use_colors = true
		_floor_multi.use_custom_data = true
		floor_multi_instance.multimesh = _floor_multi
		floor_multi_instance.layers = 0b100
		floor_multi_instance.gi_mode = GeometryInstance3D.GI_MODE_STATIC
		floor_multi_instance.set_layer_mask_value(5, true)
	_update_floor_instance_params()


## Pass current tile size and material to the tile shader.
func _update_floor_instance_params() -> void:
	var floor_multi_instance := get_node_or_null("MultiMeshInstance") as MultiMeshInstance3D
	if floor_multi_instance:
		floor_multi_instance.material_override = get_floor_material()
		floor_multi_instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)
		floor_multi_instance.set_instance_shader_parameter(&"tile_height", HexworldTile.tile_height)
	_update_see_through_params()


func _update_see_through_params() -> void:
	var mat := get_floor_material()
	mat.set_shader_parameter(&"see_through_enabled", _see_through_active and see_through_radius > 0.)
	mat.set_shader_parameter(&"see_through_origin", see_through_origin)
	mat.set_shader_parameter(&"see_through_radius", see_through_radius)
	mat.set_shader_parameter(&"see_through_center_height", see_through_center_height)
	mat.set_shader_parameter(&"see_through_min_height", see_through_min_height)
	mat.set_shader_parameter(&"see_through_opacity", see_through_opacity)
	mat.set_shader_parameter(&"see_through_grain", see_through_grain)
	var world_to_local := global_transform.affine_inverse() if is_inside_tree() else Transform3D()
	mat.set_shader_parameter(&"world_to_hexworld", world_to_local)


func _update_floor() -> void:
	if not _tile_changed:
		return

	var valid_tiles: Array[HexworldTile]
	valid_tiles.assign(tiles.filter(func (tile: HexworldTile) -> bool: return tile != null) if Engine.is_editor_hint() else tiles)

	# index first so get_tile_in_direction works
	_reindex()
	_update_height_map()
	_update_materials(valid_tiles)

	_floor_multi.instance_count = valid_tiles.size()
	var mesh_bounds := HexworldTile.tile_mesh.get_aabb()
	var bounds := AABB()
	for idx in range(valid_tiles.size()):
		var tile := valid_tiles[idx] as HexworldTile
		# each side reaches down only to its neighbour, hidden sides collapse
		# in the shader
		var side_drops: Array[int] = []
		var neighbours: Array[HexworldTile] = []
		for direction in range(HexworldTile.DIRECTIONS.size()):
			var neighbour := get_tile_in_direction(tile, direction)
			neighbours.append(neighbour)
			side_drops.append(tile.coordinate.y - neighbour.coordinate.y if neighbour else EDGE_SIDE_DROP)
		# instance color isn't used as tint, it carries transition data
		_floor_multi.set_instance_color(idx, get_transition_color(tile, neighbours) if tile.transition else Color())
		_floor_multi.set_instance_custom_data(idx, HexworldTile.encode_custom_data(get_material_layer(tile.material), side_drops, tile.transition))
		var transf := tile.get_transform()
		_floor_multi.set_instance_transform(idx, transf)
		var deepest := clampi(side_drops.max() as int, 1, HexworldTile.MAX_SIDE_DROP)
		var tile_bounds := mesh_bounds.expand(mesh_bounds.position - Vector3(0, (deepest - 1) * HexworldTile.tile_height, 0))
		tile_bounds.position += transf.origin
		bounds = tile_bounds if idx == 0 else bounds.merge(tile_bounds)
	# sides are moved down in the shader, outside of the mesh's AABB
	_floor_multi.custom_aabb = bounds

	_update_colliders()
	_tile_changed = false
	tiles_updated.emit()


## Share of each material layer at a corner where given tiles (null when
## missing) meet. Only tiles without transition decide it, so a transition
## tile goes fully into its plain neighbours' materials at their corners.
## Corners touching only transition tiles use their materials, so wider
## transitions can be shaped by painting materials of the transition tiles.
func _get_corner_weights(corner_tiles: Array[HexworldTile]) -> Dictionary[int, float]:
	var existing := corner_tiles.filter(func (tile: HexworldTile) -> bool: return tile != null)
	var deciding := existing.filter(func (tile: HexworldTile) -> bool: return not tile.transition)
	if deciding.is_empty():
		deciding = existing
	var out: Dictionary[int, float] = {}
	for tile: HexworldTile in deciding:
		var layer := get_material_layer(tile.material)
		out[layer] = (out.get(layer, 0.) as float) + 1. / deciding.size()
	return out


## Rebuild floor texture arrays unless they already contain all materials
## used by the tiles. In editor all available materials are loaded, so
## painting with a new one doesn't need a rebuild and previews can use it.
func _update_materials(valid_tiles: Array[HexworldTile]) -> void:
	var used: Dictionary[StringName, bool] = {}
	if default_material:
		used[default_material] = true
	for tile in valid_tiles:
		used[get_tile_material(tile)] = true
	if Engine.is_editor_hint():
		for material_name in HexworldMaterial.list_available():
			used[material_name] = true
	if used.keys().all(func (material_name: StringName) -> bool: return _material_layers.has(material_name)):
		return

	var names: Array[StringName]
	names.assign(used.keys())
	names.sort_custom(func (a: StringName, b: StringName) -> bool: return a < b)
	var materials: Array[HexworldMaterial]
	_material_layers.clear()
	for material_name in names:
		var material := HexworldMaterial.find(material_name)
		_material_layers[material_name] = materials.size()
		materials.append(material if material else HexworldMaterial.get_placeholder())
	var shader_material := get_floor_material()
	var arrays := HexworldMaterial.create_texture_arrays(materials)
	for slot: HexworldMaterial.Slot in arrays:
		shader_material.set_shader_parameter(HexworldMaterial.SLOT_UNIFORMS[slot], arrays[slot])


## Create and free tile physics bodies so there is exactly one for each indexed
## tile and update their transforms.
func _update_colliders() -> void:
	if not is_inside_tree():
		return

	var keys_to_remove: Array[int] = []
	for key in _tile_bodies:
		if not index.has(key):
			keys_to_remove.append(key)
	for key in keys_to_remove:
		PhysicsServer3D.free_rid(_tile_bodies[key])
		_tile_bodies.erase(key)

	var layer := get_collision_layer()
	var space := get_world_3d().space
	var shape := HexworldTile.tile_shape.get_rid()
	_body_tiles.clear()
	for key in index:
		var body: RID = _tile_bodies.get(key, RID())
		if not body.is_valid():
			body = PhysicsServer3D.body_create()
			PhysicsServer3D.body_set_mode(body, PhysicsServer3D.BODY_MODE_STATIC)
			PhysicsServer3D.body_add_shape(body, shape)
			PhysicsServer3D.body_set_collision_layer(body, layer)
			PhysicsServer3D.body_set_collision_mask(body, 0)
			# so query results report this node as the collider
			PhysicsServer3D.body_attach_object_instance_id(body, get_instance_id())
			PhysicsServer3D.body_set_space(body, space)
			_tile_bodies[key] = body
		_body_tiles[body] = index[key]
	_update_collider_transforms()


func _update_collider_transforms() -> void:
	if not is_inside_tree():
		return
	for body in _body_tiles:
		PhysicsServer3D.body_set_state(body, PhysicsServer3D.BODY_STATE_TRANSFORM, global_transform * _body_tiles[body].get_transform())


## Rebuild the coordinate index from current tiles
func _update_height_map() -> void:
	var lowest := Vector2i.ZERO
	var highest := Vector2i.ZERO
	var first := true
	for tile: HexworldTile in index.values():
		var xz := Vector2i(tile.coordinate.x, tile.coordinate.z)
		lowest = xz if first else lowest.min(xz)
		highest = xz if first else highest.max(xz)
		first = false
	var size := highest - lowest + Vector2i.ONE
	var image := Image.create_empty(size.x, size.y, false, Image.FORMAT_RF)
	image.fill(Color(NO_TILE_LEVEL, 0., 0.))
	for tile: HexworldTile in index.values():
		image.set_pixel(tile.coordinate.x - lowest.x, tile.coordinate.z - lowest.y, Color(tile.coordinate.y, 0., 0.))
	if _height_map and Vector2i(_height_map.get_size()) == size:
		_height_map.update(image)
	else:
		_height_map = ImageTexture.create_from_image(image)
	height_map_offset = lowest
	var mat := get_floor_material()
	mat.set_shader_parameter(&"height_map", _height_map)
	mat.set_shader_parameter(&"height_map_offset", height_map_offset)


func _reindex() -> void:
	index.clear()
	_heights.clear()
	for tile in tiles:
		if tile:
			index[tile.key] = tile
			_heights[tile.height] = true


func _serialize_tiles() -> String:
	var sorted: Array[HexworldTile]
	sorted.assign(tiles.filter(func (tile: HexworldTile) -> bool: return tile != null))
	sorted.sort_custom(func (a: HexworldTile, b: HexworldTile) -> bool:
		return a.position.z < b.position.z or (a.position.z == b.position.z and a.position.x < b.position.x)
	)
	var lines := PackedStringArray()
	for tile in sorted:
		var line := "%d %d %d" % [tile.position.x, tile.position.y, tile.position.z]
		if tile.material and tile.material != default_material:
			line += " " + tile.material
		if tile.color != Color.WHITE:
			line += " #" + tile.color.to_html(tile.color.a < 1.)
		if tile.transition:
			line += " ~"
		lines.append(line)
	return "\n".join(lines)


func _deserialize_tiles(data: String) -> Array[HexworldTile]:
	var out: Array[HexworldTile]
	for line in data.split("\n", false):
		var parts := line.strip_edges().split(" ", false)
		if parts.is_empty():
			continue
		if parts.size() < 3 or parts.size() > 6:
			push_error("Hexworld: invalid tile line '%s'" % line)
			continue
		var tile := HexworldTile.new()
		tile.position = Vector3i(parts[0].to_int(), parts[1].to_int(), parts[2].to_int())
		for part in parts.slice(3):
			if part == "~":
				tile.transition = true
			elif part.begins_with("#"):
				tile.color = Color.html(part)
			else:
				tile.material = StringName(part)
		out.append(tile)
	return out
