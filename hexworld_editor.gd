## Bottom panel with hexworld editing tools and their options
@tool
extends Control

@export var hexworld: Hexworld

## Tool applied by left click in the 3D viewport
var current_tool := Tool.ADD:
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

@onready var _add_button := %AddTool as Button

@onready var _remove_button := %RemoveTool as Button

@onready var _set_height_button := %SetHeightTool as Button

@onready var _shift_height_button := %ShiftHeightTool as Button

@onready var _brush_size_input := %BrushSize as SpinBox

@onready var _height_row := %HeightRow as Control

@onready var _height_input := %Height as SpinBox

@onready var _delta_row := %DeltaRow as Control

@onready var _delta_input := %Delta as SpinBox


func _ready() -> void:
	_add_button.pressed.connect(func () -> void: current_tool = Tool.ADD)
	_remove_button.pressed.connect(func () -> void: current_tool = Tool.REMOVE)
	_set_height_button.pressed.connect(func () -> void: current_tool = Tool.SET_HEIGHT)
	_shift_height_button.pressed.connect(func () -> void: current_tool = Tool.SHIFT_HEIGHT)
	_brush_size_input.value_changed.connect(func (value: float) -> void: brush_size = int(value))
	_height_input.value_changed.connect(func (value: float) -> void: target_height = int(value))
	_delta_input.value_changed.connect(func (value: float) -> void: height_delta = int(value))
	_update_ui()


func _update_ui() -> void:
	if not is_node_ready():
		return
	_add_button.set_pressed_no_signal(current_tool == Tool.ADD)
	_remove_button.set_pressed_no_signal(current_tool == Tool.REMOVE)
	_set_height_button.set_pressed_no_signal(current_tool == Tool.SET_HEIGHT)
	_shift_height_button.set_pressed_no_signal(current_tool == Tool.SHIFT_HEIGHT)
	_brush_size_input.set_value_no_signal(brush_size)
	_height_input.set_value_no_signal(target_height)
	_height_row.visible = current_tool == Tool.SET_HEIGHT
	_delta_input.set_value_no_signal(height_delta)
	_delta_row.visible = current_tool == Tool.SHIFT_HEIGHT


enum Tool {
	## Add tiles to empty space next to existing tiles
	ADD,
	## Remove hovered tiles
	REMOVE,
	## Set y coordinate of hovered tiles to target_height
	SET_HEIGHT,
	## Add height_delta to y coordinate of hovered tiles
	SHIFT_HEIGHT,
}
