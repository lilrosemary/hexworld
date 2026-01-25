## Main plugin script which takes care of enabling editor tools when hexworld asd asd
@tool
extends EditorPlugin

const HexworldEditor = preload("./hexworld_editor.gd")
const HexworldEditorScene = preload("./hexworld_editor.tscn")

const CAST_DISTANCE := 200

static func _prepare_preview_instance() -> MeshInstance3D:
	var mesh_instance := MeshInstance3D.new()
	mesh_instance.mesh = preload("./tile_meshes/floor_tile.tres")
	mesh_instance.visible = false
	mesh_instance.name = "PreviewTile"
	return mesh_instance

########### Static end

var _hovered_tile: HexworldTile

var _editor: HexworldEditor

var _preview_instance: MeshInstance3D = _prepare_preview_instance()


func _enter_tree() -> void:
	add_custom_type("Hexworld", "Node3D", Hexworld, EditorInterface.get_editor_theme().get_icon("Editor", "GridMap"))
	var root := EditorInterface.get_edited_scene_root()
	if root:
		for hexworld: Hexworld in EditorInterface.get_edited_scene_root().find_children("", "Hexworld"):
			hexworld.force_update()


func _exit_tree() -> void:
	_edit(null)


func _handles(object: Object) -> bool:
	return object is Hexworld


func _edit(object: Object) -> void:
	var hexworld := object as Hexworld
	if _editor:
		remove_control_from_bottom_panel(_editor)
		_editor.queue_free()
		_editor = null
	if hexworld:
		if not hexworld.has_node("PreviewTile"):
			hexworld.add_child(_preview_instance)
		var editor := HexworldEditorScene.instantiate() as HexworldEditor
		editor.hexworld = hexworld
		_editor = editor
		add_control_to_bottom_panel(editor, "Hexworld")


func _get_plugin_icon() -> Texture2D:
	return EditorInterface.get_editor_theme().get_icon("Editor", "GridMap")


func _forward_3d_gui_input(camera: Camera3D, event: InputEvent) -> int:
	var hexworld: Hexworld
	if _editor:
		hexworld = _editor.hexworld
	else:
		return 0

	var mouse_move := event as InputEventMouseMotion
	if mouse_move:
		_handle_mouse_move(camera, mouse_move.position, hexworld)

	var mouse_btn := event as InputEventMouseButton
	if mouse_btn and _hovered_tile:
		# wheel has both press and unpress, but zoom happens on both
		if not mouse_btn.pressed:
			if mouse_btn.button_index == MouseButton.MOUSE_BUTTON_WHEEL_DOWN:
				_hovered_tile.position.y -= 1
			elif mouse_btn.button_index == MouseButton.MOUSE_BUTTON_WHEEL_UP:
				_hovered_tile.position.y += 1
			elif mouse_btn.button_index == MouseButton.MOUSE_BUTTON_RIGHT:
				hexworld.remove_tile(_hovered_tile)
				_hovered_tile = null
		return AfterGUIInput.AFTER_GUI_INPUT_STOP

	return AfterGUIInput.AFTER_GUI_INPUT_PASS


func _handle_mouse_move(camera: Camera3D, mouse_pos: Vector2, hexworld: Hexworld) -> void:
	_hovered_tile = _find_hovered_tile(camera, mouse_pos, hexworld)
	if not _hovered_tile:
		var empty_tile := _find_empty_tile(camera, mouse_pos, hexworld)
		if empty_tile:
			_preview_instance.visible = true
			# _preview_instance.position = near_hexbody + angle3 * -HexworldTile.TILE_INNER_RADIUS
			_preview_instance.transform = empty_tile.get_transform()
			_preview_instance.transparency = 0.5
		else:
			# print("FALSE1")
			_preview_instance.visible = false
	else:
		# print("FALSE2")
		_preview_instance.visible = false


func _find_empty_tile(camera: Camera3D, mouse_pos: Vector2, hexworld: Hexworld) -> HexworldTile:
	var camera_normal := camera.project_ray_normal(mouse_pos)
	var space := hexworld.get_world_3d().direct_space_state
	var origin := camera.project_ray_origin(mouse_pos)
	var shape := SphereShape3D.new()
	shape.radius = 0.5
	var shape_q := PhysicsShapeQueryParameters3D.new()
	shape_q.collide_with_bodies = true
	shape_q.shape = shape
	shape_q.motion = camera_normal * CAST_DISTANCE
	shape_q.collision_mask = Utils.get_collision_layer("HexworldEditor")
	shape_q.transform = Transform3D().translated(origin)
	var shape_result := space.cast_motion(shape_q)
	if shape_result[1] != 1.0:
		shape_q.transform = shape_q.transform.translated(camera_normal * CAST_DISTANCE * shape_result[1] + camera_normal * 0.1)
		var shape_intersection := space.intersect_shape(shape_q)
		if shape_intersection.size() > 0:
			var near_hexbody := shape_intersection[0].collider as HexBody3D
			var near_pos := shape_q.transform.origin + camera_normal * shape.radius
			var sub := Utils.Vector.xz(near_hexbody.position) - Utils.Vector.xz(near_pos)
			var direction := floori(fmod((sub.angle() + PI) / (PI / 3) + 0.5, 6))
			# var direction := fmod((sub.angle() + PI / 12) / (PI * 2) + PI * 2, 1) * 6
			var angle := Vector2.from_angle(2 * PI / 6 * direction)
			var tile := HexworldTile.new()
			print(direction)
			# var angle3 := Vector3i(int(angle.x), 0, int(angle.y))
			# tile.position = near_hexbody.tile.position + angle3
			var x: int
			var z: int
			if direction == 0 or direction == 1 or direction == 5:
				x = 1
			if direction == 3:
				x = -1
			if direction > 0 and direction < 3:
				z = 1
			if direction > 3:
				z = -1
			tile.position = near_hexbody.tile.position + Vector3i(x, 0, z)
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
	var result := space.intersect_ray(query)
	var hexbody := result.collider as HexBody3D if result else null
	if hexbody:
		return hexbody.tile
	else:
		return null
