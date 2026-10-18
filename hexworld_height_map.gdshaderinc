// Levels of a Hexworld's tiles, see Hexworld.get_height_map. Coordinates are
// in the Hexworld's local space.

// Level (tile coordinate y) of tile at texel coordinate - height_map_offset,
// Hexworld.NO_TILE_LEVEL where there is no tile.
uniform sampler2D height_map : filter_nearest;
uniform ivec2 height_map_offset;


// Axial coordinate of the tile containing given point (local XZ plane), see
// HexworldTile.world_to_offset.
ivec2 hex_point_to_axial(vec2 point, float inner_radius) {
	float z = point.y / (inner_radius * sqrt(3.));
	float x = (point.x - z * inner_radius) / (inner_radius * 2.);
	float y = -x - z;
	float rx = round(x);
	float rz = round(z);
	float ry = round(y);
	float dx = abs(rx - x);
	float dz = abs(rz - z);
	float dy = abs(ry - y);
	if (dx > dz && dx > dy) {
		rx = -ry - rz;
	} else if (dz > dy) {
		rz = -rx - ry;
	}
	return ivec2(int(rx), int(rz));
}


// Center of the tile at given axial coordinate (local XZ plane), see
// HexworldTile.offset_to_world.
vec2 hex_axial_to_point(ivec2 axial, float inner_radius) {
	return vec2(float(axial.x) * 2. + float(axial.y), float(axial.y) * sqrt(3.)) * inner_radius;
}


// Level of the tile at given axial coordinate, way below everything where
// there is no tile.
float hex_tile_level(ivec2 axial) {
	ivec2 texel = axial - height_map_offset;
	ivec2 size = textureSize(height_map, 0);
	if (texel.x < 0 || texel.y < 0 || texel.x >= size.x || texel.y >= size.y) {
		return -1000000.;
	}
	return texelFetch(height_map, texel, 0).r;
}
