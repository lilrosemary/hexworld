@tool
## Any node that stands on a hexworld and occupies specifci tile, such as a
## game character, a chest or a drop.
class_name HexworldNode
extends Node3D

@export var coordinate: Vector3i

var _editor_last_snap: Vector3 = Vector3.INF


func _process(_delta: float) -> void:
	if Engine.is_editor_hint() and is_inside_tree() and get_tree().edited_scene_root != self:
		if global_position != _editor_last_snap:
			_snap_position()
			_editor_last_snap = global_position


func _snap_position() -> void:
	var ray_params := PhysicsRayQueryParameters3D.create(global_position + Vector3.UP * 10., global_position + Vector3.DOWN * 10.)
	ray_params.collision_mask = Utils.get_collision_layer("HexworldEditor")
	var ray_result := get_world_3d().direct_space_state.intersect_ray(ray_params)
	if ray_result:
		var body := ray_result["collider"] as HexBody3D
		if body:
			coordinate = body.tile.coordinate
			global_position = body.tile.world_position
			return
	push_warning("Cannot snap %s" % self)
