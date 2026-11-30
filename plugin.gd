## Main plugin script which takes care of enabling editor tools when hexworld asd asd
@tool
extends EditorPlugin

const HexworldEditor = preload("./hexworld_editor.gd")
const HexworldEditorScene = preload("./hexworld_editor.tscn")

const CAST_DISTANCE := 10000

## Color of the overlay marking tiles affected by remove/height changes
const HIGHLIGHT_COLOR := Color(1., 0.25, 0.2, 0.4)

## Color of the overlay marking tiles with transition while the TRANSITION
## tool is selected
const TRANSITION_MARK_COLOR := Color(0.2, 0.5, 1., 0.35)

## Scale of the highlight overlay relative to the tile, so it encloses it
const HIGHLIGHT_SCALE := Vector3(1.04, 1.2, 1.04)

## Scale of the transition marks, slightly smaller than the highlight so both
## stay visible on the same tile
const TRANSITION_MARK_SCALE := Vector3(1.02, 1.1, 1.02)

## Distance of the hovered tile coordinate label from the viewport's bottom
## left corner, in pixels at editor scale 1
const COORDINATE_LABEL_MARGIN := Vector2(12., 12.)

## Padding of the hovered tile coordinate label background
const COORDINATE_LABEL_PADDING := Vector2(6., 3.)


static func _prepare_preview_instance() -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.mesh = HexworldTile.tile_mesh
	multi.transform_format = MultiMesh.TRANSFORM_3D
	multi.use_custom_data = true
	var instance := MultiMeshInstance3D.new()
	instance.multimesh = multi
	instance.visible = false
	instance.name = "PreviewTile"
	instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)
	return instance


## Overlay drawing given color over tiles set by [method _show_overlay].
static func _prepare_overlay_instance(overlay_name: StringName, color: Color) -> MultiMeshInstance3D:
	var multi := MultiMesh.new()
	multi.mesh = HexworldTile.tile_mesh
	multi.transform_format = MultiMesh.TRANSFORM_3D
	var material := StandardMaterial3D.new()
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	material.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	material.albedo_color = color
	var instance := MultiMeshInstance3D.new()
	instance.multimesh = multi
	instance.material_override = material
	instance.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	instance.visible = false
	instance.name = overlay_name
	return instance

########### Static end

var _hovered_tile: HexworldTile

## Tiles that would be added by left click with current brush
var _current_preview_tiles: Array[HexworldTile]

var _editor: HexworldEditor

var _preview_instance: MultiMeshInstance3D = _prepare_preview_instance()

## Overlay marking existing tiles within the brush around hovered tile
var _highlight_instance: MultiMeshInstance3D

## Overlay marking tiles with transition while the TRANSITION tool is selected
var _transition_mark_instance: MultiMeshInstance3D

## Editor panel settings kept here so they survive the panel being recreated
var _tool := HexworldEditor.Tool.NONE

var _brush_size := 1

var _target_height := 0

var _height_delta := 1

var _material: StringName

var _transition := true

## Materials available when last checked, to detect added/removed directories
var _known_materials: Array[StringName]

## Keys of tiles already moved by SHIFT_HEIGHT during current click/drag, so
## each one moves only once
var _stroke_shifted_keys: Dictionary[int, bool]

var _edited_object: HexworldNode

## Whether edit action are being recording into existing "batch"
var _action_started := false

## State of the hexworld.tiles when we started current batch of edit actions
var _action_start_tiles: Array[HexworldTile]

## Collision layer setting the colliders were built with, to rebuild them
## when it changes.
var _collision_layer: int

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
	_register_setting(HexworldMaterial.SETTING_DIRECTORY, HexworldMaterial.DEFAULT_DIRECTORY, PROPERTY_HINT_DIR, "")
	_register_setting(Hexworld.SETTING_COLLISION_LAYER, Hexworld.DEFAULT_COLLISION_LAYER, PROPERTY_HINT_LAYERS_3D_PHYSICS, "")
	_collision_layer = Hexworld.get_collision_layer()
	ProjectSettings.settings_changed.connect(_on_project_settings_changed)
	var filesystem := EditorInterface.get_resource_filesystem()
	filesystem.filesystem_changed.connect(_on_filesystem_changed)
	filesystem.resources_reimported.connect(_on_resources_reimported)
	_known_materials = HexworldMaterial.list_available()
	add_custom_type("Hexworld", "Node3D", Hexworld, EditorInterface.get_editor_theme().get_icon("Editor", "GridMap"))
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in EditorInterface.get_edited_scene_root().find_children("", "Hexworld"):
			hexworld.force_update()


func _exit_tree() -> void:
	ProjectSettings.settings_changed.disconnect(_on_project_settings_changed)
	var filesystem := EditorInterface.get_resource_filesystem()
	filesystem.filesystem_changed.disconnect(_on_filesystem_changed)
	filesystem.resources_reimported.disconnect(_on_resources_reimported)
	_edit(null)
	if is_instance_valid(_highlight_instance):
		_highlight_instance.queue_free()
	if is_instance_valid(_transition_mark_instance):
		_transition_mark_instance.queue_free()


func _handles(object: Object) -> bool:
	return object is Hexworld


func _edit(object: Object) -> void:
	var hexworld := object as Hexworld
	if is_instance_valid(_highlight_instance):
		_highlight_instance.visible = false
	if is_instance_valid(_transition_mark_instance):
		_transition_mark_instance.visible = false
	if _editor:
		_tool = _editor.current_tool
		_brush_size = _editor.brush_size
		_target_height = _editor.target_height
		_height_delta = _editor.height_delta
		_material = _editor.current_material
		_transition = _editor.transition
		remove_control_from_bottom_panel(_editor)
		_editor.queue_free()
		_editor = null
	_set_hovered_tile(null)
	if hexworld:
		if not hexworld.has_node("PreviewTile"):
			if is_instance_valid(_preview_instance):
				_preview_instance.queue_free()
			_preview_instance = _prepare_preview_instance()
			hexworld.add_child(_preview_instance)
		_preview_instance.material_override = hexworld.get_floor_material()
		if not is_instance_valid(_highlight_instance) or _highlight_instance.get_parent() != hexworld:
			if is_instance_valid(_highlight_instance):
				_highlight_instance.queue_free()
			_highlight_instance = _prepare_overlay_instance(&"HighlightTiles", HIGHLIGHT_COLOR)
			hexworld.add_child(_highlight_instance)
		if not is_instance_valid(_transition_mark_instance) or _transition_mark_instance.get_parent() != hexworld:
			if is_instance_valid(_transition_mark_instance):
				_transition_mark_instance.queue_free()
			_transition_mark_instance = _prepare_overlay_instance(&"TransitionMarks", TRANSITION_MARK_COLOR)
			hexworld.add_child(_transition_mark_instance)
		var editor := HexworldEditorScene.instantiate() as HexworldEditor
		editor.hexworld = hexworld
		editor.current_tool = _tool
		editor.brush_size = _brush_size
		editor.target_height = _target_height
		editor.height_delta = _height_delta
		editor.current_material = _material
		editor.transition = _transition
		editor.reload_materials_requested.connect(_reload_materials)
		_editor = editor
		add_control_to_bottom_panel(editor, "Hexworld")


## Snap hexworld nodes to the hexword tiles
func _process(_delta: float) -> void:
	if _edited_object and _edited_object.is_inside_tree():
		var ray_params := PhysicsRayQueryParameters3D.create(_edited_object.global_position + Vector3.UP * 50., _edited_object.global_position + Vector3.DOWN * 50.)
		ray_params.collide_with_bodies = true
		ray_params.collision_mask = Hexworld.get_collision_layer()
		var ray_result := _edited_object.get_world_3d().direct_space_state.intersect_ray(ray_params)
		var tile := Hexworld.find_collision_tile(ray_result)
		if tile:
			_edited_object.coordinate = tile.coordinate
			_edited_object.global_position = tile.world_position + Vector3.UP * (HexworldTile.tile_height / 2. - 0.05)


func _get_plugin_icon() -> Texture2D:
	return EditorInterface.get_editor_theme().get_icon("Editor", "GridMap")


func _forward_3d_gui_input(camera: Camera3D, event: InputEvent) -> int:
	if not _editor:
		return AfterGUIInput.AFTER_GUI_INPUT_PASS
	var mouse := event as InputEventMouse
	if not mouse:
		return AfterGUIInput.AFTER_GUI_INPUT_PASS

	var hexworld := _editor.hexworld
	var current_tool := _editor.current_tool
	_set_hovered_tile(_find_hovered_tile(camera, mouse.position, hexworld))
	if current_tool == HexworldEditor.Tool.NONE:
		_preview_tiles([])
		_highlight_tiles([])
		_mark_transition_tiles([])
		return AfterGUIInput.AFTER_GUI_INPUT_PASS
	var after := AfterGUIInput.AFTER_GUI_INPUT_PASS

	_current_preview_tiles = []
	if current_tool == HexworldEditor.Tool.ADD and not _hovered_tile:
		_current_preview_tiles = _get_brush_new_tiles(hexworld, _find_empty_tile(camera, mouse.position, hexworld))

	var button := mouse as InputEventMouseButton
	var left_pressed := mouse.button_mask & MouseButtonMask.MOUSE_BUTTON_MASK_LEFT > 0

	var is_left_button := button and button.button_index == MouseButton.MOUSE_BUTTON_LEFT
	if is_left_button and button.pressed:
		_stroke_shifted_keys.clear()
		_apply_tool(hexworld)
	elif left_pressed:
		_apply_tool(hexworld)

	# with a tool selected, left clicks and drags never reach the editor so the
	# hexworld doesn't get deselected (or box selection started)
	if is_left_button or left_pressed:
		after = AfterGUIInput.AFTER_GUI_INPUT_STOP

	if button and not button.pressed:
		_commit_action(hexworld)

	_preview_tiles(_current_preview_tiles)
	# computed after the edits so it reflects removed/moved tiles
	var highlighted: Array[HexworldTile]
	if _hovered_tile and current_tool != HexworldEditor.Tool.ADD:
		highlighted = _get_brush_existing_tiles(hexworld, _hovered_tile)
	_highlight_tiles(highlighted)
	var transition_tiles: Array[HexworldTile]
	if current_tool == HexworldEditor.Tool.TRANSITION:
		transition_tiles.assign(hexworld.tiles.filter(func (tile: HexworldTile) -> bool: return tile != null and tile.transition))
	_mark_transition_tiles(transition_tiles)

	return after


## Show coordinate of the hovered tile in the viewport's bottom left corner
func _forward_3d_draw_over_viewport(viewport_control: Control) -> void:
	if not _editor or not _hovered_tile:
		return
	var text := "%d, %d, %d" % [_hovered_tile.position.x, _hovered_tile.position.y, _hovered_tile.position.z]
	var theme := EditorInterface.get_editor_theme()
	var font := theme.get_font(&"main", &"EditorFonts")
	var font_size := theme.get_font_size(&"main_size", &"EditorFonts")
	var scale := EditorInterface.get_editor_scale()
	var padding := COORDINATE_LABEL_PADDING * scale
	var text_size := font.get_string_size(text, HORIZONTAL_ALIGNMENT_LEFT, -1, font_size)
	var box_size := text_size + padding * 2.
	var box_position := Vector2(COORDINATE_LABEL_MARGIN.x * scale, viewport_control.size.y - COORDINATE_LABEL_MARGIN.y * scale - box_size.y)
	viewport_control.draw_rect(Rect2(box_position, box_size), Color(0., 0., 0., 0.6))
	var baseline := box_position + Vector2(padding.x, padding.y + font.get_ascent(font_size))
	viewport_control.draw_string(font, baseline, text, HORIZONTAL_ALIGNMENT_LEFT, -1, font_size, Color.WHITE)


## Change hovered tile, redrawing the coordinate overlay when it moved
func _set_hovered_tile(tile: HexworldTile) -> void:
	var changed := (tile == null) != (_hovered_tile == null) or (tile and tile.position != _hovered_tile.position)
	_hovered_tile = tile
	if changed:
		update_overlays()


## Apply current tool at the cursor position
func _apply_tool(hexworld: Hexworld) -> void:
	match _editor.current_tool:
		HexworldEditor.Tool.ADD:
			for tile in _current_preview_tiles:
				_add_tile(hexworld, tile)
			_current_preview_tiles = []
		HexworldEditor.Tool.REMOVE:
			if _hovered_tile:
				for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
					_remove_tile(hexworld, tile)
		HexworldEditor.Tool.SET_HEIGHT:
			if _hovered_tile:
				if Input.is_key_label_pressed(KEY_CTRL):
					_editor.target_height = _hovered_tile.height
				else:
					for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
						_set_tile_height(hexworld, tile, _editor.target_height)
		HexworldEditor.Tool.SHIFT_HEIGHT:
			if _hovered_tile:
				for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
					if not _stroke_shifted_keys.has(tile.key):
						_stroke_shifted_keys[tile.key] = true
						_set_tile_height(hexworld, tile, tile.height + _editor.height_delta)
		HexworldEditor.Tool.PAINT:
			if _hovered_tile:
				if Input.is_key_label_pressed(KEY_CTRL):
					_editor.current_material = hexworld.get_tile_material(_hovered_tile)
				else:
					var material := hexworld.normalize_material(_editor.get_effective_material())
					for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
						_set_tile_material(hexworld, tile, material)
		HexworldEditor.Tool.TRANSITION:
			if _hovered_tile:
				if Input.is_key_label_pressed(KEY_CTRL):
					_editor.transition = _hovered_tile.transition
				else:
					for tile in _get_brush_existing_tiles(hexworld, _hovered_tile):
						_set_tile_transition(hexworld, tile, _editor.transition)


func _preview_tiles(tiles: Array[HexworldTile]) -> void:
	var multi := _preview_instance.multimesh
	multi.instance_count = tiles.size()
	var layer := _editor.hexworld.get_material_layer(_editor.get_effective_material())
	var custom_data := HexworldTile.encode_custom_data(layer, [1, 1, 1, 1, 1, 1])
	for idx in range(tiles.size()):
		multi.set_instance_transform(idx, tiles[idx].get_transform())
		multi.set_instance_custom_data(idx, custom_data)
	_preview_instance.visible = not tiles.is_empty()


func _highlight_tiles(tiles: Array[HexworldTile]) -> void:
	_show_overlay(_highlight_instance, tiles, HIGHLIGHT_SCALE)


func _mark_transition_tiles(tiles: Array[HexworldTile]) -> void:
	_show_overlay(_transition_mark_instance, tiles, TRANSITION_MARK_SCALE)


## Draw overlay instance created by [method _prepare_overlay_instance] over
## given tiles, hide it if there are none.
func _show_overlay(instance: MultiMeshInstance3D, tiles: Array[HexworldTile], scale: Vector3) -> void:
	var multi := instance.multimesh
	multi.instance_count = tiles.size()
	for idx in range(tiles.size()):
		multi.set_instance_transform(idx, tiles[idx].get_transform().scaled_local(scale))
	instance.visible = not tiles.is_empty()


## New tiles at the same height as center tile for every empty coordinate
## within the brush around it (center included if empty).
func _get_brush_new_tiles(hexworld: Hexworld, center: HexworldTile) -> Array[HexworldTile]:
	var out: Array[HexworldTile]
	if not center:
		return out
	var material := hexworld.normalize_material(_editor.get_effective_material())
	for coord in HexworldTile.coordinates_in_range(center.coordinate, _editor.brush_size - 1):
		if not hexworld.find_tile(coord):
			var tile := HexworldTile.new()
			tile.position = coord
			tile.material = material
			out.append(tile)
	return out


## Existing tiles within the brush around center tile (center included).
func _get_brush_existing_tiles(hexworld: Hexworld, center: HexworldTile) -> Array[HexworldTile]:
	return hexworld.find_area_tiles(center.coordinate, _editor.brush_size - 1)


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
	shape_q.collision_mask = Hexworld.get_collision_layer()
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
	query.collision_mask = Hexworld.get_collision_layer()
	return Hexworld.find_collision_tile(space.intersect_ray(query))


## Add project setting with given default unless it already exists
func _register_setting(setting_name: String, default: Variant, hint: PropertyHint = PROPERTY_HINT_RANGE, hint_string: String = "0.01,10,0.001,or_greater") -> void:
	if not ProjectSettings.has_setting(setting_name):
		ProjectSettings.set_setting(setting_name, default)
	ProjectSettings.set_initial_value(setting_name, default)
	ProjectSettings.add_property_info({
		"name": setting_name,
		"type": typeof(default),
		"hint": hint,
		"hint_string": hint_string,
	})


## Load material textures again in all hexworlds of edited scene and in the
## editor panel.
func _reload_materials() -> void:
	HexworldMaterial.clear_cache()
	_known_materials = HexworldMaterial.list_available()
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in root.find_children("", "Hexworld"):
			hexworld.reload_materials()
			hexworld.notify_property_list_changed()
	if _editor:
		_editor.refresh_materials()


## Reload materials when a material directory was added or removed
func _on_filesystem_changed() -> void:
	if HexworldMaterial.list_available(true) != _known_materials:
		_reload_materials()


## Reload materials when any of their textures was reimported
func _on_resources_reimported(resources: PackedStringArray) -> void:
	var dir := HexworldMaterial.get_directory()
	if Array(resources).any(func (path: String) -> bool: return path.begins_with(dir)):
		_reload_materials()


## Rebuild all hexworlds in edited scene when tile size changes
func _on_project_settings_changed() -> void:
	if HexworldMaterial.list_available(true) != _known_materials:
		_reload_materials()
	var collision_layer := Hexworld.get_collision_layer()
	if collision_layer != _collision_layer:
		_collision_layer = collision_layer
		_rebuild_hexworlds()
	var radius := HexworldTile.tile_radius
	var height := HexworldTile.tile_height
	HexworldTile.reload_settings()
	if is_equal_approx(radius, HexworldTile.tile_radius) and is_equal_approx(height, HexworldTile.tile_height):
		return
	_preview_instance.multimesh.mesh = HexworldTile.tile_mesh
	if is_instance_valid(_highlight_instance):
		_highlight_instance.multimesh.mesh = HexworldTile.tile_mesh
	if is_instance_valid(_transition_mark_instance):
		_transition_mark_instance.multimesh.mesh = HexworldTile.tile_mesh
	_preview_instance.set_instance_shader_parameter(&"tile_radius", HexworldTile.tile_radius)
	_rebuild_hexworlds()


## Rebuild meshes and colliders of all hexworlds in the edited scene.
func _rebuild_hexworlds() -> void:
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in root.find_children("", "Hexworld"):
			hexworld.rebuild()


## Remove tile as part of current batch of edits
func _remove_tile(hexworld: Hexworld, tile: HexworldTile) -> void:
	_begin_action(hexworld)
	hexworld.remove_tile(tile)


## Add tile as part of current batch of edits
func _add_tile(hexworld: Hexworld, tile: HexworldTile) -> void:
	_begin_action(hexworld)
	hexworld.add_tile(tile)


## Change tile's y coordinate as part of current batch of edits. The tile is
## replaced by a new one instead of modified, so the tiles stored in undo
## history stay unchanged.
func _set_tile_height(hexworld: Hexworld, tile: HexworldTile, y: int) -> void:
	if tile.height == y:
		return
	var new_tile := tile.copy()
	new_tile.position = Vector3i(tile.position.x, y, tile.position.z)
	_remove_tile(hexworld, tile)
	_add_tile(hexworld, new_tile)


## Change tile's material as part of current batch of edits. Replaces the
## tile like [method _set_tile_height].
func _set_tile_material(hexworld: Hexworld, tile: HexworldTile, material: StringName) -> void:
	if tile.material == material:
		return
	var new_tile := tile.copy()
	new_tile.material = material
	_remove_tile(hexworld, tile)
	_add_tile(hexworld, new_tile)


## Change tile's transition as part of current batch of edits. Replaces the
## tile like [method _set_tile_height].
func _set_tile_transition(hexworld: Hexworld, tile: HexworldTile, transition: bool) -> void:
	if tile.transition == transition:
		return
	var new_tile := tile.copy()
	new_tile.transition = transition
	_remove_tile(hexworld, tile)
	_add_tile(hexworld, new_tile)


## Start a batch of edit actions unless already started
func _begin_action(hexworld: Hexworld) -> void:
	if _action_started:
		return
	_action_started = true
	# the current array may be referenced by undo history, so keep it untouched
	# and edit a copy instead
	_action_start_tiles = hexworld.tiles
	hexworld.tiles = hexworld.tiles.duplicate()


## Ends current batch of edit actions storing them in undo history as single
## step.
func _commit_action(hexworld: Hexworld) -> void:
	if not _action_started:
		return
	var start_tiles := _action_start_tiles
	_action_start_tiles = []
	_action_started = false
	if start_tiles == hexworld.tiles:
		return
	var history := get_undo_redo()
	history.create_action("Edit hexworld")
	history.add_do_property(hexworld, "tiles", hexworld.tiles)
	history.add_undo_property(hexworld, "tiles", start_tiles)
	history.add_do_method(hexworld, "force_update")
	history.add_undo_method(hexworld, "force_update")
	history.commit_action()
