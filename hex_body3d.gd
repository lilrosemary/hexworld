class_name HexBody3D
extends StaticBody3D

var tile: HexworldTile


func _init(i_tile: HexworldTile = null) -> void:
	tile = i_tile
