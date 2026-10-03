## Main plugin script which takes care of enabling editor tools when hexworld asd asd
@tool
extends EditorPlugin

const HexworldEditor = preload("./hexworld_editor.gd")
const HexworldEditorScene = preload("./hexworld_editor.tscn")

const CAST_DISTANCE := 10000

## Color of the overlay marking tiles affected by remove/height changes
const HIGHLIGHT_COLOR := Color(1., 0.25, 0.2, 0.4)

## Scale of the highlight overlay relative to the tile, so it encloses it
const HIGHLIGHT_SCALE := Vector3(1.04, 1.2, 1.04)


static func _prepare_preview_instance() -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.mesh = HexworldTile.tile_mesh
	multi.transform_format = MultiMesh.TRANSFORM_3D
	var instance := MultiMeshInstance3D.new()
	instance.multimesh = multi
	instance.visible = false
	instance.name = "PreviewTile"
	instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)
	return instance


static func _prepare_highlight_instance() -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.mesh = HexworldTile.tile_mesh
	multi.transform_format = MultiMesh.TRANSFORM_3D
	var material := StandardMaterial3D.new()
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	material.albedo_color = HIGHLIGHT_COLOR
	var instance := MultiMeshInstance3D.new()
	instance.multimesh = multi
	instance.material_override = material
	instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	instance.visible = false
	instance.name = "HighlightTiles"
	return instance

########### Static end

var _hovered_tile: HexworldTile

## Tiles that would be added by left click with current brush
var _current_preview_tiles: Array[HexworldTile]

var _editor: HexworldEditor

var _preview_instance: MultiMeshInstance3D = _prepare_preview_instance()

## Overlay marking existing tiles within the brush around hovered tile
var _highlight_instance: MultiMeshInstance3D

## Radius of the area affected when adding/removing tiles, 1 = single tile.
## Kept here so it survives the editor panel being recreated.
var _brush_size := 1

var _edited_object: HexworldNode

var _right_click_consumed: bool

## Whether edit action are being recording into existing "batch"
var _action_started := false

## State of the hexworld.tiles when we started current batch of edit actions
var _action_start_tiles: Array[HexworldTile]

func _init() -> void:
	EditorInterface.get_selection().selection_changed.connect(func () -> void:
		var nodes := EditorInterface.get_selection().get_top_selected_nodes()
		if nodes.size() > 0:
			var obj := EditorInterface.get_selection().get_top_selected_nodes()[0]
			if obj and obj is HexworldNode:
				_edited_object = obj
			else:
				_edited_object = null
	)

func _enter_tree() -> void:
	_register_setting(HexworldTile.SETTING_RADIUS, HexworldTile.DEFAULT_RADIUS)
	_register_setting(HexworldTile.SETTING_HEIGHT, HexworldTile.DEFAULT_HEIGHT)
	ProjectSettings.settings_changed.connect(_on_project_settings_changed)
	add_custom_type("Hexworld", "Node3D", Hexworld, EditorInterface.get_editor_theme().get_icon("Editor", "GridMap"))
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in EditorInterface.get_edited_scene_root().find_children("", "Hexworld"):
			hexworld.force_update()


func _exit_tree() -> void:
	ProjectSettings.settings_changed.disconnect(_on_project_settings_changed)
	_edit(null)
	if is_instance_valid(_highlight_instance):
		_highlight_instance.queue_free()


func _handles(object: Object) -> bool:
	return object is Hexworld


func _edit(object: Object) -> void:
	var hexworld := object as Hexworld
	if is_instance_valid(_highlight_instance):
		_highlight_instance.visible = false
	if _editor:
		remove_control_from_bottom_panel(_editor)
		_editor.queue_free()
		_editor = null
	if hexworld:
		if not hexworld.has_node("PreviewTile"):
			if is_instance_valid(_preview_instance):
				_preview_instance.queue_free()
			_preview_instance = _prepare_preview_instance()
			hexworld.add_child(_preview_instance)
		if not is_instance_valid(_highlight_instance) or _highlight_instance.get_parent() != hexworld:
			if is_instance_valid(_highlight_instance):
				_highlight_instance.queue_free()
			_highlight_instance = _prepare_highlight_instance()
			hexworld.add_child(_highlight_instance)
		var editor := HexworldEditorScene.instantiate() as HexworldEditor
		editor.hexworld = hexworld
		editor.brush_size = _brush_size
		editor.brush_size_changed.connect(func (size: int) -> void: _brush_size = size)
		_editor = editor
		add_control_to_bottom_panel(editor, "Hexworld")


## Snap hexworld nodes to the hexword tiles
func _process(_delta: float) -> void:
	if _edited_object and _edited_object.is_inside_tree():
		var ray_params := PhysicsRayQueryParameters3D.create(_edited_object.global_position + Vector3.UP * 50., _edited_object.global_position + Vector3.DOWN * 50.)
		ray_params.collide_with_bodies = true
		ray_params.collision_mask = Utils.get_collision_layer("HexworldEditor")
		var ray_result := _edited_object.get_world_3d().direct_space_state.intersect_ray(ray_params)
		var tile := Hexworld.find_collision_tile(ray_result)
		if tile:
			_edited_object.coordinate = tile.coordinate
			_edited_object.global_position = tile.world_position + Vector3.UP * (HexworldTile.tile_height / 2. - 0.05)


func _get_plugin_icon() -> Texture2D:
	return EditorInterface.get_editor_theme().get_icon("Editor", "GridMap")


func _forward_3d_gui_input(camera: Camera3D, event: InputEvent) -> int:
	var hexworld: Hexworld
	if _editor:
		hexworld = _editor.hexworld
	else:
		return 0

	var mouse := event as InputEventMouse
	var after: AfterGUIInput = AfterGUIInput.AFTER_GUI_INPUT_PASS
	if mouse:
		_hovered_tile = _find_hovered_tile(camera, mouse.position, hexworld)
		if not _hovered_tile:
			_current_preview_tiles = _get_brush_new_tiles(hexworld, _find_empty_tile(camera, mouse.position, hexworld))
		else:
			_current_preview_tiles = []

		var button := mouse as InputEventMouseButton
		var right_pressed := mouse.button_mask & MouseButtonMask.MOUSE_BUTTON_MASK_RIGHT > 0
		var left_pressed := mouse.button_mask & MouseButtonMask.MOUSE_BUTTON_MASK_LEFT > 0

		if _hovered_tile:
			if right_pressed:
				for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
					_remove_tile(hexworld, tile)
				after = AfterGUIInput.AFTER_GUI_INPUT_STOP
				_right_click_consumed = true
			elif button and Input.is_key_label_pressed(KEY_SHIFT): # button.shift_pressed is always false on unpress event
				if button.button_index == MouseButton.MOUSE_BUTTON_WHEEL_UP and button.pressed:
					for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
						tile.position.y += 1
					hexworld.force_update()
				elif button.button_index == MouseButton.MOUSE_BUTTON_WHEEL_DOWN and button.pressed:
					for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
						tile.position.y -= 1
					hexworld.force_update()
				after = AfterGUIInput.AFTER_GUI_INPUT_STOP
		elif not _current_preview_tiles.is_empty():
			if left_pressed:
				for tile in _current_preview_tiles:
					_add_tile(hexworld, tile)
				after = AfterGUIInput.AFTER_GUI_INPUT_STOP
				_current_preview_tiles = []

		if right_pressed:
			# always stop event when right pressed to disable camera rotation
			after = AfterGUIInput.AFTER_GUI_INPUT_STOP

		if _right_click_consumed:
			var is_right_held := mouse.button_mask & MouseButtonMask.MOUSE_BUTTON_MASK_RIGHT > 0
			if is_right_held:
				after = AfterGUIInput.AFTER_GUI_INPUT_STOP
			else:
				_right_click_consumed = false

		if button and not button.pressed:
			_commit_action(hexworld)

		_preview_tiles(_current_preview_tiles)
		# computed after the edits so it reflects removed/moved tiles
		var highlighted: Array[HexworldTile]
		if _hovered_tile:
			highlighted = _get_brush_existing_tiles(hexworld, _hovered_tile)
		_highlight_tiles(highlighted)

	return after


func _preview_tiles(tiles: Array[HexworldTile]) -> void:
	var multi := _preview_instance.multimesh
	multi.instance_count = tiles.size()
	for idx in range(tiles.size()):
		multi.set_instance_transform(idx, tiles[idx].get_transform())
	_preview_instance.visible = not tiles.is_empty()


func _highlight_tiles(tiles: Array[HexworldTile]) -> void:
	var multi := _highlight_instance.multimesh
	multi.instance_count = tiles.size()
	for idx in range(tiles.size()):
		multi.set_instance_transform(idx, tiles[idx].get_transform().scaled_local(HIGHLIGHT_SCALE))
	_highlight_instance.visible = not tiles.is_empty()


## New tiles at the same height as center tile for every empty coordinate
## within the brush around it (center included if empty).
func _get_brush_new_tiles(hexworld: Hexworld, center: HexworldTile) -> Array[HexworldTile]:
	var out: Array[HexworldTile]
	if not center:
		return out
	for coord in HexworldTile.coordinates_in_range(center.coordinate, _brush_size - 1):
		if not hexworld.find_tile(coord):
			var tile := HexworldTile.new()
			tile.position = coord
			out.append(tile)
	return out


## Existing tiles within the brush around center tile (center included).
func _get_brush_existing_tiles(hexworld: Hexworld, center: HexworldTile) -> Array[HexworldTile]:
	return hexworld.find_area_tiles(center.coordinate, _brush_size - 1)


func _find_empty_tile(camera: Camera3D, mouse_pos: Vector2, _hexworld: Hexworld) -> HexworldTile:
	var camera_normal := camera.project_ray_normal(mouse_pos)
	var space := camera.get_world_3d().direct_space_state
	var origin := camera.project_ray_origin(mouse_pos)
	var shape := SphereShape3D.new()
	shape.radius = HexworldTile.tile_radius
	var shape_q := PhysicsShapeQueryParameters3D.new()
	shape_q.collide_with_bodies = true
	shape_q.shape = shape
	shape_q.motion = camera_normal * CAST_DISTANCE
	shape_q.collision_mask = Utils.get_collision_layer("HexworldEditor")
	shape_q.transform = Transform3D().translated(origin)
	var shape_result := space.cast_motion(shape_q)
	if shape_result[1] != 1.0:
		shape_q.transform = shape_q.transform.translated(camera_normal * CAST_DISTANCE * shape_result[1])
		var shape_intersection := space.intersect_shape(shape_q)
		if shape_intersection.size() > 0:
			var near_tile := Hexworld.find_collision_tile(shape_intersection[0])
			if near_tile:
				var near_pos := shape_q.transform.origin + camera_normal * shape.radius
				var direction := Hexworld.vec3_to_direction(near_pos - near_tile.world_position)
				var tile := HexworldTile.new()
				tile.position = near_tile.get_coordinate_in_direction(direction)
				return tile
	return null


func _find_hovered_tile(camera: Camera3D, mouse_pos: Vector2, hexworld: Hexworld) -> HexworldTile:
	var camera_normal := camera.project_ray_normal(mouse_pos)
	var space := hexworld.get_world_3d().direct_space_state
	var origin := camera.project_ray_origin(mouse_pos)
	var end := origin + camera_normal * CAST_DISTANCE
	var query := PhysicsRayQueryParameters3D.create(origin, end)
	query.collide_with_bodies = true
	query.collision_mask = Utils.get_collision_layer("HexworldEditor")
	return Hexworld.find_collision_tile(space.intersect_ray(query))


## Add project setting with given default unless it already exists
func _register_setting(setting_name: String, default: float) -> void:
	if not ProjectSettings.has_setting(setting_name):
		ProjectSettings.set_setting(setting_name, default)
	ProjectSettings.set_initial_value(setting_name, default)
	ProjectSettings.add_property_info({
		"name": setting_name,
		"type": TYPE_FLOAT,
		"hint": PROPERTY_HINT_RANGE,
		"hint_string": "0.01,10,0.001,or_greater",
	})


## Rebuild all hexworlds in edited scene when tile size changes
func _on_project_settings_changed() -> void:
	var radius := HexworldTile.tile_radius
	var height := HexworldTile.tile_height
	HexworldTile.reload_settings()
	if is_equal_approx(radius, HexworldTile.tile_radius) and is_equal_approx(height, HexworldTile.tile_height):
		return
	_preview_instance.multimesh.mesh = HexworldTile.tile_mesh
	if is_instance_valid(_highlight_instance):
		_highlight_instance.multimesh.mesh = HexworldTile.tile_mesh
	_preview_instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in root.find_children("", "Hexworld"):
			hexworld.rebuild()


## Remove tile as part of current batch of edits
func _remove_tile(hexworld: Hexworld, tile: HexworldTile) -> void:
	if not _action_started:
		_action_started = true
		_action_start_tiles = hexworld.tiles.duplicate()
	hexworld.remove_tile(tile)


## Add tile as part of current batch of edits
func _add_tile(hexworld: Hexworld, tile: HexworldTile) -> void:
	if not _action_started:
		_action_started = true
		_action_start_tiles = hexworld.tiles.duplicate()
	hexworld.add_tile(tile)


## Ends current batch of edit actions storing them in undo history as single
## step.
func _commit_action(hexworld: Hexworld) -> void:
	if _action_start_tiles == hexworld.tiles:
		return
	var history := get_undo_redo()
	history.create_action("Edit hexworld")
	history.add_do_property(hexworld, "tiles", hexworld.tiles)
	history.add_undo_property(hexworld, "tiles", _action_start_tiles)
	history.add_do_method(hexworld, "force_update")
	history.add_undo_method(hexworld, "force_update")
	history.commit_action()
	_action_start_tiles = []
	_action_started = false
