## Bottom panel with hexworld editing tools and their options
@tool
extends Control

## Emitted when user asks to load material textures again
signal reload_materials_requested

@export var hexworld: Hexworld

## Tool applied by left click in the 3D viewport. While any tool but NONE is
## selected, left clicks in the viewport never reach the editor selection.
var current_tool := Tool.NONE:
	set(v):
		current_tool = v
		_update_ui()

## Radius of the area affected by the tools, 1 = single tile
var brush_size := 1:
	set(v):
		brush_size = v
		_update_ui()

## Y coordinate tiles are set to by the SET_HEIGHT tool
var target_height := 0:
	set(v):
		target_height = v
		_update_ui()

## Change of y coordinate applied by the SHIFT_HEIGHT tool
var height_delta := 1:
	set(v):
		height_delta = v
		_update_ui()

## Name of the material new tiles get and the PAINT tool applies. Empty means
## the hexworld's default material.
var current_material: StringName:
	set(v):
		current_material = v
		_update_ui()

## Value of [member HexworldTile.transition] the TRANSITION tool applies
var transition := true:
	set(v):
		transition = v
		_update_ui()

@onready var _none_button := %NoneTool as Button

@onready var _add_button := %AddTool as Button

@onready var _remove_button := %RemoveTool as Button

@onready var _set_height_button := %SetHeightTool as Button

@onready var _shift_height_button := %ShiftHeightTool as Button

@onready var _paint_button := %PaintTool as Button

@onready var _transition_button := %TransitionTool as Button

@onready var _brush_size_input := %BrushSize as SpinBox

@onready var _height_row := %HeightRow as Control

@onready var _height_input := %Height as SpinBox

@onready var _delta_row := %DeltaRow as Control

@onready var _delta_input := %Delta as SpinBox

@onready var _transition_row := %TransitionRow as Control

@onready var _transition_input := %Transition as CheckBox

@onready var _material_row := %MaterialRow as Control

@onready var _materials_list := %Materials as ItemList

@onready var _reload_materials_button := %ReloadMaterials as Button


## Name of the material the tools use, resolving the default.
func get_effective_material() -> StringName:
	if current_material:
		return current_material
	return hexworld.default_material if hexworld else &""


## Fill the material palette with currently available materials.
func refresh_materials() -> void:
	if not is_node_ready():
		return
	_materials_list.clear()
	for material_name in HexworldMaterial.list_available():
		var hex_material := HexworldMaterial.find(material_name)
		var icon := hex_material.get_texture(HexworldMaterial.Slot.ALBEDO) if hex_material else null
		var idx := _materials_list.add_item(material_name, icon)
		_materials_list.set_item_metadata(idx, material_name)
		if not hex_material:
			_materials_list.set_item_tooltip(idx, "%s (failed to load, see output)" % material_name)
	_update_ui()


func _ready() -> void:
	_none_button.pressed.connect(func () -> void: current_tool = Tool.NONE)
	_add_button.pressed.connect(func () -> void: current_tool = Tool.ADD)
	_remove_button.pressed.connect(func () -> void: current_tool = Tool.REMOVE)
	_set_height_button.pressed.connect(func () -> void: current_tool = Tool.SET_HEIGHT)
	_shift_height_button.pressed.connect(func () -> void: current_tool = Tool.SHIFT_HEIGHT)
	_paint_button.pressed.connect(func () -> void: current_tool = Tool.PAINT)
	_transition_button.pressed.connect(func () -> void: current_tool = Tool.TRANSITION)
	_transition_input.toggled.connect(func (on: bool) -> void: transition = on)
	_materials_list.item_selected.connect(func (idx: int) -> void: current_material = _materials_list.get_item_metadata(idx))
	_reload_materials_button.pressed.connect(func () -> void: reload_materials_requested.emit())
	_brush_size_input.value_changed.connect(func (value: float) -> void: brush_size = int(value))
	_height_input.value_changed.connect(func (value: float) -> void: target_height = int(value))
	_delta_input.value_changed.connect(func (value: float) -> void: height_delta = int(value))
	refresh_materials()


func _update_ui() -> void:
	if not is_node_ready():
		return
	_none_button.set_pressed_no_signal(current_tool == Tool.NONE)
	_add_button.set_pressed_no_signal(current_tool == Tool.ADD)
	_remove_button.set_pressed_no_signal(current_tool == Tool.REMOVE)
	_set_height_button.set_pressed_no_signal(current_tool == Tool.SET_HEIGHT)
	_shift_height_button.set_pressed_no_signal(current_tool == Tool.SHIFT_HEIGHT)
	_paint_button.set_pressed_no_signal(current_tool == Tool.PAINT)
	_transition_button.set_pressed_no_signal(current_tool == Tool.TRANSITION)
	_transition_input.set_pressed_no_signal(transition)
	_transition_row.visible = current_tool == Tool.TRANSITION
	_brush_size_input.set_value_no_signal(brush_size)
	_height_input.set_value_no_signal(target_height)
	_height_row.visible = current_tool == Tool.SET_HEIGHT
	_delta_input.set_value_no_signal(height_delta)
	_delta_row.visible = current_tool == Tool.SHIFT_HEIGHT
	_material_row.visible = current_tool in [Tool.ADD, Tool.PAINT]
	var selected := get_effective_material()
	_materials_list.deselect_all()
	for idx in range(_materials_list.item_count):
		if _materials_list.get_item_metadata(idx) == selected:
			_materials_list.select(idx)


enum Tool {
	## No tool, viewport clicks work as usual (e.g. selecting nodes)
	NONE,
	## Add tiles to empty space next to existing tiles
	ADD,
	## Remove hovered tiles
	REMOVE,
	## Set y coordinate of hovered tiles to target_height
	SET_HEIGHT,
	## Add height_delta to y coordinate of hovered tiles
	SHIFT_HEIGHT,
	## Set material of hovered tiles to current_material
	PAINT,
	## Set HexworldTile.transition of hovered tiles to transition
	TRANSITION,
}
