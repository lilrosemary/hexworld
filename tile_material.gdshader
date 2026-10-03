shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_toon, specular_toon;
stencil_mode write, compare_always, 1;

const float COS_30 = cos(radians(30.));

uniform vec4 albedo : source_color = vec4(1., 1., 1., 1.);
// Textures of all materials used by the hexworld, one layer per material, see
// HexworldMaterial.create_texture_arrays.
uniform sampler2DArray texture_albedo : source_color, filter_nearest_mipmap, repeat_enable;
uniform sampler2DArray texture_side_albedo : source_color, filter_nearest_mipmap, repeat_enable;
// Top edge of the side, drawn once (vertically) over the side albedo.
uniform sampler2DArray texture_top_albedo : source_color, filter_nearest_mipmap, repeat_enable;

uniform sampler2DArray texture_normal : hint_normal, filter_nearest_mipmap, repeat_enable;
uniform sampler2DArray texture_side_normal : hint_normal, filter_nearest_mipmap, repeat_enable;
uniform float normal_scale : hint_range(-16.0, 16.0);

varying vec3 world_uv;
varying vec3 v_normal;
varying float scale_y;
varying vec2 v_vertex;
varying float size_scale;
// Texture array layer of the tile's material, taken from INSTANCE_CUSTOM.r.
// The remaining custom channels are free (e.g. for neighbour materials).
varying flat int material_layer;

uniform vec3 uv1_scale;
uniform vec3 uv1_offset;

// Outer radius of the tile in world units, set by Hexworld. Textures are
// mapped in world units so they keep their look regardless of tile size, per
// tile shading is computed relative to the tile size of 0.5 and disabled for
// small tiles.
instance uniform float tile_radius = 0.5;

void vertex() {
	vec3 normal = MODEL_NORMAL_MATRIX * NORMAL;
	v_normal = NORMAL;

	scale_y = MODEL_MATRIX[1][1];

	TANGENT = vec3(0.0, 0.0, -1.0) * abs(normal.x);
	TANGENT += vec3(1.0, 0.0, 0.0) * abs(normal.y);
	TANGENT += vec3(1.0, 0.0, 0.0) * abs(normal.z);
	TANGENT = inverse(MODEL_NORMAL_MATRIX) * normalize(TANGENT);

	BINORMAL = vec3(0.0, 1.0, 0.0) * abs(normal.x);
	BINORMAL += vec3(0.0, 0.0, -1.0) * abs(normal.y);
	BINORMAL += vec3(0.0, 1.0, 0.0) * abs(normal.z);
	BINORMAL = inverse(MODEL_NORMAL_MATRIX) * normalize(BINORMAL);

	material_layer = int(round(INSTANCE_CUSTOM.r));
	size_scale = tile_radius / 0.5;
	world_uv = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz * uv1_scale + uv1_offset;
	v_vertex = VERTEX.xz / size_scale;
}

// Vibe-coded, ngl
float is_inside_hexagon(vec2 p, float r) {
	p = abs(p);
	float slantedCheck = dot(p, vec2(0.5, COS_30));
	float h = r * COS_30;
	return float(p.x <= h && slantedCheck <= h);
}

void fragment() {
	// UV.x goes once around the tile, so the side texture is scaled by the
	// tile perimeter to keep its density in world units
	vec2 side_uv = UV * vec2(size_scale, scale_y) * vec2(3.06, 0.55);
	vec2 top_uv = world_uv.xz;

	float layer = float(material_layer);
	vec4 albedo_tex = texture(texture_albedo, vec3(top_uv, layer));
	vec4 albedo_side_tex = texture(texture_side_albedo, vec3(side_uv, layer));
	vec4 albedo_top_edge_tex = texture(texture_top_albedo, vec3(side_uv, layer));
	vec3 top_normal = texture(texture_normal, vec3(top_uv, layer)).rgb;
	vec3 side_normal = texture(texture_side_normal, vec3(side_uv, layer)).rgb;

	// side_uv.y starts at 0 on the top edge, the texture repeats only around
	// the tile, so cut it off below its first vertical repetition
	float top_edge = albedo_top_edge_tex.a * step(side_uv.y, 1.);
	vec3 side_albedo = mix(albedo_side_tex.rgb, albedo_top_edge_tex.rgb, top_edge);

	NORMAL_MAP = mix(side_normal, top_normal, v_normal.y);
	NORMAL_MAP_DEPTH = normal_scale;
	ALBEDO = albedo.rgb * mix(side_albedo, albedo_tex.rgb, v_normal.y) * COLOR.rgb;

	const vec3 LIGHT_MUL = vec3(1, 1, 1);
	const vec3 BORDER_MUL = vec3(0.5, 0.5, 0.5);
	// const vec3 BORDER_MUL = vec3(0.45, 0.4, 0.4);
	const float LIGHT_RADIUS = 0.487;
	// per tile border and darkening of the top face would turn into noise on
	// small tiles, so it fades out between half and full default tile size
	float tile_shading = clamp(size_scale * 2. - 1., 0., 1.);
	float top_border = mix(1., is_inside_hexagon(v_vertex, LIGHT_RADIUS), tile_shading);
	ALBEDO = mix(ALBEDO * BORDER_MUL, ALBEDO * LIGHT_MUL, 1. * v_normal.y * top_border);
	// this is absolutely ridiculous
	ALBEDO = mix(ALBEDO, ALBEDO * vec3(0.7, 0.7, 0.7), tile_shading * pow(1. * v_normal.y * distance(vec2(0., 0.), v_vertex) / 0.42, 2.));
}
