## Bottom panel with hexworld editing options
@tool
extends Control

## Emitted when user changes the brush size in the panel
signal brush_size_changed(size: int)

@export var hexworld: Hexworld

## Radius of the area affected when adding/removing tiles, 1 = single tile
var brush_size := 1:
	set(v):
		brush_size = v
		if _brush_size_input:
			_brush_size_input.set_value_no_signal(v)

@onready var _brush_size_input := %BrushSize as SpinBox


func _ready() -> void:
	_brush_size_input.set_value_no_signal(brush_size)
	_brush_size_input.value_changed.connect(_on_brush_size_value_changed)


func _on_brush_size_value_changed(value: float) -> void:
	brush_size = int(value)
	brush_size_changed.emit(brush_size)
