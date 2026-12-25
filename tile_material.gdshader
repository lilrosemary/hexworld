shader_type spatial;
render_mode blend_mix, depth_draw_opaque, cull_back, diffuse_toon, specular_toon;
stencil_mode write, compare_always, 1;

#include "res://addons/hexworld/hexworld_height_map.gdshaderinc"

const float COS_30 = cos(radians(30.));
// Bit of INSTANCE_CUSTOM.r marking a tile with linear transition, see
// HexworldTile.TRANSITION_FLAG.
const int TRANSITION_FLAG = 1024;
// See HexworldTile.MAX_TRANSITION_LAYERS and MAX_TRANSITION_BLEND.
const int MAX_TRANSITION_LAYERS = 32;
const float MAX_TRANSITION_BLEND = 15.;
// Offset of the transition noise space, so it doesn't follow the see-through
// noise.
const vec2 TRANSITION_NOISE_OFFSET = vec2(-2000.);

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
varying vec2 v_vertex;
varying float size_scale;
// World height of the tile's top face.
varying flat float tile_top;
// Texture array layer of the tile's material, taken from INSTANCE_CUSTOM.r.
// INSTANCE_CUSTOM.gba contain side drops, see side_drop().
varying flat int material_layer;
// Layers the top of a transition tile is dithered between, both equal to
// material_layer for other tiles. Taken from instance COLOR, which carries
// transition data instead of a tint, see HexworldTile.encode_transition.
varying flat int transition_layer_a;
varying flat int transition_layer_b;
// Share of transition_layer_b on the top, interpolated from the corners.
varying float transition_blend;

// Texture repetitions per world unit, set by Hexworld (uv_scale).
uniform float uv_scale = 1.;
// Brightness of the tiles' sides, set by Hexworld.
uniform float side_brightness = 0.6;
uniform vec3 uv1_offset;

// Outer radius of the tile in world units, set by Hexworld. Textures are
// mapped in world units so they keep their look regardless of tile size, per
// tile shading is computed relative to the tile size of 0.5 and disabled for
// small tiles.
uniform float tile_radius = 0.5;
// Height of a single tile level in world units, set by Hexworld.
uniform float tile_height = 0.25;

// See-through circle, set by Hexworld. Fragments higher than
// see_through_origin (a floor point, e.g. under the player) and within
// see_through_radius on screen from the point see_through_center_height above
// it fade out, if their tile's top is at least see_through_min_height above
// the origin or they hide the space above the origin (their camera ray meets
// the vertical plane through the center facing the camera above the origin's
// floor: low steps in front of the player seen from a low camera). Only what is in front of the circle's center hides it: tiles
// beyond the vertical plane through the center facing the camera fade in
// over see_through_behind (horizontal world units, so walls passing beside
// the center fade gradually instead of jumping); negative: tiles behind fade
// too.
uniform bool see_through_enabled = false;
uniform vec3 see_through_origin;
// In world units measured at the origin's depth.
uniform float see_through_radius = 0.9;
uniform float see_through_center_height = 0.4;
uniform float see_through_min_height = 0.5;
// Opacity in the center of the circle.
uniform float see_through_opacity = 0.2;
// Outer part of the radius over which tiles fade in at the circle edge.
uniform float see_through_edge = 0.35;
// Opacity by distance from the center over the radius (0 to 1), baked from
// a Curve, replaces see_through_opacity and see_through_edge when used.
uniform sampler2D see_through_curve : filter_linear, repeat_disable;
uniform bool use_see_through_curve = false;
// Size of the see-through noise blobs in texture texels.
uniform float see_through_grain = 4.;
uniform float see_through_behind = 0.4;

// Size of the transition noise blobs in texture texels.
uniform float transition_grain : hint_range(0.5, 16., 0.5) = 2;
// Middle part of a transition where the materials mix, the rest shows only
// one of them. 1 mixes over the whole transition, 1/3 keeps the first third
// fully the first material and the last third the second one.
uniform float transition_width : hint_range(0.01, 1., 0.01) = 0.7;
// Transitions dithered on the grid of the top texture's pixels: each pixel
// shows one material (hexworld/transition/style = Pixel, set by Hexworld).
uniform bool transition_pixels = false;
// Share of a pixel's own noise in its threshold, the rest are the blobs of
// transition_grain: 0 = blobs drawn in whole pixels, 1 = per pixel noise.
uniform float transition_pixel_noise : hint_range(0., 1., 0.01) = 0.5;
// Fragments up to this height above the origin are its floor, not covering.
const float SEE_THROUGH_FLOOR_MARGIN = 0.01;
// Depth below the origin's floor, in tile levels, over which a tile lower
// than see_through_min_height fades in as its camera ray meets the center's
// plane higher, so the faded part of a low step has no sharp lower edge. Below
// the floor: whatever hides the space above it (the feet) fades fully.
const float SEE_THROUGH_LOW_FADE = 1.;
// Stretch of the summed blob noise, which otherwise clusters around 0.5.
const float BLOB_NOISE_CONTRAST = 2.2;
// Steps following the camera ray behind a see-through fragment, see
// reveals_surface(): at least the minimum, more when the ray needs them to
// descend to the origin's floor (tall walls, small tiles, shallow camera), at
// most the maximum.
const int SEE_THROUGH_MIN_STEPS = 48;
const int SEE_THROUGH_MAX_STEPS = 256;

// World space to the Hexworld's local space (the height map's), set by
// Hexworld.
uniform mat4 world_to_hexworld;

// Number of levels the side reaches down from the tile's top, 0 means hidden.
// Packed by HexworldTile.encode_custom_data, two sides per channel.
int side_drop(int side, vec4 custom) {
	float pair = side < 2 ? custom.g : (side < 4 ? custom.b : custom.a);
	return (int(round(pair)) >> ((side % 2) * 4)) & 15;
}

// Share of the second layer at given top corner of a transition tile, packed
// by HexworldTile.encode_transition, two corners per channel.
float transition_corner(int corner, vec4 color) {
	float pair = corner < 2 ? color.g : (corner < 4 ? color.b : color.a);
	return float((int(round(pair)) >> ((corner % 2) * 4)) & 15) / MAX_TRANSITION_BLEND;
}

void vertex() {
	// side vertices have side index in UV2.x and 1 in UV2.y on the bottom edge,
	// which is moved down to the neighbour's top, collapsing hidden sides into
	// degenerate triangles that don't get rasterized
	if (UV2.y > 0.5) {
		float drop = float(side_drop(int(round(UV2.x)), INSTANCE_CUSTOM));
		VERTEX.y = tile_height * (0.5 - drop);
		UV.y = drop * 0.5;
	}

	vec3 normal = MODEL_NORMAL_MATRIX * NORMAL;
	v_normal = NORMAL;

	TANGENT = vec3(0.0, 0.0, -1.0) * abs(normal.x);
	TANGENT += vec3(1.0, 0.0, 0.0) * abs(normal.y);
	TANGENT += vec3(1.0, 0.0, 0.0) * abs(normal.z);
	TANGENT = inverse(MODEL_NORMAL_MATRIX) * normalize(TANGENT);

	BINORMAL = vec3(0.0, 1.0, 0.0) * abs(normal.x);
	BINORMAL += vec3(0.0, 0.0, -1.0) * abs(normal.y);
	BINORMAL += vec3(0.0, 1.0, 0.0) * abs(normal.z);
	BINORMAL = inverse(MODEL_NORMAL_MATRIX) * normalize(BINORMAL);

	int layer_data = int(round(INSTANCE_CUSTOM.r));
	material_layer = layer_data & (TRANSITION_FLAG - 1);
	transition_layer_a = material_layer;
	transition_layer_b = material_layer;
	transition_blend = 0.;
	if ((layer_data & TRANSITION_FLAG) != 0) {
		int layers = int(round(COLOR.r));
		transition_layer_a = layers % MAX_TRANSITION_LAYERS;
		transition_layer_b = layers / MAX_TRANSITION_LAYERS;
		// top cap is made of the center and six corners, corner n at angle
		// 30° + n * 60°, the blend is interpolated linearly between them
		if (NORMAL.y > 0.5) {
			if (length(VERTEX.xz) < tile_radius * 0.5) {
				for (int corner = 0; corner < 6; corner++) {
					transition_blend += transition_corner(corner, COLOR) / 6.;
				}
			} else {
				int corner = int(round((atan(VERTEX.z, VERTEX.x) - PI / 6.) / (PI / 3.)));
				transition_blend = transition_corner((corner + 12) % 6, COLOR);
			}
		}
	}
	tile_top = (MODEL_MATRIX * vec4(0., tile_height / 2., 0., 1.)).y;
	size_scale = tile_radius / 0.5;
	world_uv = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz * uv_scale + uv1_offset;
	v_vertex = VERTEX.xz / size_scale;
}

// Hash without sine, stable for large inputs (Dave Hoskins).
float hash12(vec2 p) {
	vec3 p3 = fract(vec3(p.xyx) * 0.1031);
	p3 += dot(p3, p3.yzx + 33.33);
	return fract((p3.x + p3.y) * p3.z);
}

// Smoothly interpolated hash12 lattice, in 0..1.
float value_noise(vec2 p) {
	vec2 i = floor(p);
	vec2 f = fract(p);
	vec2 u = f * f * (3. - 2. * f);
	float a = hash12(i);
	float b = hash12(i + vec2(1., 0.));
	float c = hash12(i + vec2(0., 1.));
	float d = hash12(i + vec2(1., 1.));
	return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Two octaves of value noise stretched back to roughly 0..1, so thresholding
// it against a share (opacity, transition blend) covers about that share of
// the surface.
float blob_noise(vec2 p) {
	float n = value_noise(p) * 0.65 + value_noise(p * 2.13 + vec2(17.3, 5.1)) * 0.35;
	return clamp((n - 0.5) * BLOB_NOISE_CONTRAST + 0.5, 0., 1.);
}

// Vibe-coded, ngl
float is_inside_hexagon(vec2 p, float r) {
	p = abs(p);
	float slantedCheck = dot(p, vec2(0.5, COS_30));
	float h = r * COS_30;
	return float(p.x <= h && slantedCheck <= h);
}

// Opacity at `distance` from the see-through circle's center, 1 outside.
float see_through_opacity_at(float distance) {
	if (distance >= see_through_radius) {
		return 1.;
	}
	if (use_see_through_curve) {
		// texel centers, so 0 and 1 hit the curve's ends
		float x = distance / see_through_radius;
		float width = float(textureSize(see_through_curve, 0).x);
		return texture(see_through_curve, vec2((x * (width - 1.) + 0.5) / width, 0.5)).r;
	}
	float fade = 1. - smoothstep(see_through_radius * (1. - see_through_edge), see_through_radius, distance);
	return mix(1., see_through_opacity, fade);
}

// Opacity factor of a point by how far it is behind the circle's center
// (horizontal distance along the camera's horizontal direction `ahead`,
// normalized, zero when looking straight down): 0 = fades fully (in front),
// 1 = stays solid.
float see_through_behind_factor(vec2 point, vec2 center, vec2 ahead) {
	if (see_through_behind < 0.) {
		return 0.;
	}
	float behind = dot(point - center, ahead);
	return see_through_behind > 0. ? smoothstep(0., see_through_behind, behind) : step(0., behind);
}

// Whether the see-through may dither away a fragment at given height of the
// tile with given top, all in Hexworld's local space. Mirrors the
// conditions in fragment(), the circle is the same for all fragments of a
// pixel. Points fading in behind the center count as faded. `hides_origin`:
// the pixel's camera ray meets the center's plane above the origin's floor,
// so low tiles fade too (the same for every point of the ray).
bool is_see_through_tile(float top, vec3 point, vec3 origin, vec2 ahead, bool hides_origin) {
	bool high_enough = top - origin.y > see_through_min_height - SEE_THROUGH_FLOOR_MARGIN;
	return (high_enough || hides_origin) && point.y > origin.y + SEE_THROUGH_FLOOR_MARGIN
		&& see_through_behind_factor(point.xz, origin.xz, ahead) < 1.;
}

// The camera's horizontal direction, normalized (zero looking straight down).
vec2 horizontal(vec3 direction) {
	float length_xz = length(direction.xz);
	return length_xz > 1e-4 ? direction.xz / length_xz : vec2(0.);
}

// Height above `origin` at which the ray from `point` in `direction` meets
// the vertical plane through `origin` facing horizontally `ahead` (the
// camera's), very low when they don't meet (looking straight down).
float plane_hit_height(vec3 point, vec3 direction, vec3 origin, vec2 ahead) {
	float along = dot(direction.xz, ahead);
	if (along < 1e-4) {
		return -1e6;
	}
	float t = -dot(point.xz - origin.xz, ahead) / along;
	return point.y + direction.y * t - origin.y;
}


// Whether the camera ray continuing behind a fragment reaches a surface that
// stays drawn. Tiles are solid columns whose sides are drawn only where
// exposed (and back faces are culled), so a ray continuing inside them,
// through other see-through tiles, shows the void.
bool reveals_surface(vec3 world_pos, vec3 view_dir, bool hides_origin) {
	vec3 position = (world_to_hexworld * vec4(world_pos, 1.)).xyz;
	vec3 direction = normalize((world_to_hexworld * vec4(view_dir, 0.)).xyz);
	vec3 origin = (world_to_hexworld * vec4(see_through_origin, 1.)).xyz;
	vec2 ahead = horizontal(direction);
	float inner_radius = tile_radius * COS_30;
	// half of the inner radius horizontally per step
	float step_length = inner_radius * 0.5 / max(length(direction.xz), 0.1);
	// enough steps to get from the fragment down to the origin's floor, plus
	// one tile to find the surface there
	float drop = step_length * max(-direction.y, 0.001);
	float descent = max(position.y - origin.y, 0.);
	float needed = min(ceil(descent / drop) + 2., float(SEE_THROUGH_MAX_STEPS));
	int steps = max(SEE_THROUGH_MIN_STEPS, int(needed));
	// the ray starts in the fragment's own tile
	bool in_solid = true;
	for (int i = 1; i <= steps; i++) {
		vec3 point = position + direction * step_length * float(i);
		ivec2 axial = hex_point_to_axial(point.xz, inner_radius);
		float top = (hex_tile_level(axial) + 0.5) * tile_height;
		if (point.y >= top) {
			in_solid = false;
		} else if (is_see_through_tile(top, point, origin, ahead, hides_origin)) {
			// its surface is dithered away as well
			in_solid = true;
		} else {
			// a drawn surface is hit only from outside of the tiles
			return !in_solid;
		}
	}
	return false;
}


void fragment() {
	// UV.x goes once around the tile and UV.y grows by 0.5 per level, so the
	// side texture is scaled by the tile perimeter and level height to keep
	// its density in world units (about 1 repetition per unit, slightly more
	// vertically, times uv_scale)
	vec2 side_uv = UV * vec2(size_scale * 3.06, tile_height / 0.25 * 0.55) * uv_scale;
	vec2 top_uv = world_uv.xz;

	float layer = float(material_layer);
	// transition tiles pick the top layer by thresholding blob noise like the
	// see-through, in texels so it stays stuck to the world. Clamped so blends
	// of exactly 0 and 1 show only one layer.
	vec2 top_texels = top_uv * vec2(textureSize(texture_albedo, 0).xy);
	float tile_blend = transition_blend;
	float transition_noise;
	if (transition_pixels) {
		// the pixel's center decides for the whole pixel: noise and blend
		// there (the blend is linear over the top, follow its gradient)
		vec2 pixel = floor(top_texels);
		vec2 to_center = (pixel + 0.5 - top_texels) / vec2(textureSize(texture_albedo, 0).xy);
		mat2 uv_by_screen = mat2(dFdx(top_uv), dFdy(top_uv));
		float det = determinant(uv_by_screen);
		if (abs(det) > 1e-12) {
			vec2 blend_by_screen = vec2(dFdx(transition_blend), dFdy(transition_blend));
			vec2 blend_by_uv = inverse(transpose(uv_by_screen)) * blend_by_screen;
			tile_blend = clamp(transition_blend + dot(blend_by_uv, to_center), 0., 1.);
		}
		float blobs = blob_noise((pixel + 0.5) / transition_grain + TRANSITION_NOISE_OFFSET);
		// two hashes summed: the per pixel part spreads like the blobs
		// (a triangle around 0.5), not evenly
		float own = (hash12(pixel + vec2(3.7, 91.1)) + hash12(pixel * 1.31 + vec2(57.3, 12.9))) * 0.5;
		own = clamp((own - 0.5) * 1.6 + 0.5, 0., 1.);
		transition_noise = clamp(mix(blobs, own, transition_pixel_noise), 0.001, 0.999);
	} else {
		vec2 transition_pos = top_texels / transition_grain + TRANSITION_NOISE_OFFSET;
		transition_noise = clamp(blob_noise(transition_pos), 0.001, 0.999);
	}
	// smoothstep makes the mixing strongest in the middle, fading out to the
	// sides like a bell curve
	float blend = smoothstep(0.5 - transition_width / 2., 0.5 + transition_width / 2., tile_blend);
	float top_layer = float(transition_noise < blend ? transition_layer_b : transition_layer_a);
	vec4 albedo_tex = texture(texture_albedo, vec3(top_uv, top_layer));
	vec4 albedo_side_tex = texture(texture_side_albedo, vec3(side_uv, layer));
	vec4 albedo_top_edge_tex = texture(texture_top_albedo, vec3(side_uv, layer));
	vec3 top_normal = texture(texture_normal, vec3(top_uv, top_layer)).rgb;
	vec3 side_normal = texture(texture_side_normal, vec3(side_uv, layer)).rgb;

	// side_uv.y starts at 0 on the top edge, the texture repeats only around
	// the tile, so cut it off below its first vertical repetition
	float top_edge = albedo_top_edge_tex.a * step(side_uv.y, 1.);
	vec3 side_albedo = mix(albedo_side_tex.rgb, albedo_top_edge_tex.rgb, top_edge);

	NORMAL_MAP = mix(side_normal, top_normal, v_normal.y);
	NORMAL_MAP_DEPTH = normal_scale;
	ALBEDO = albedo.rgb * mix(side_albedo, albedo_tex.rgb, v_normal.y);

	const vec3 LIGHT_MUL = vec3(1, 1, 1);
	const vec3 BORDER_MUL = vec3(0.6, 0.6, 0.6);
	const float LIGHT_RADIUS = 0.489;
	// per tile border and darkening of the top face would turn into noise on
	// small tiles, so it fades out between half and full default tile size
	float tile_shading = clamp(size_scale * 2. - 1., 0., 1.);
	float top_border = mix(1., is_inside_hexagon(v_vertex, LIGHT_RADIUS), tile_shading);
	ALBEDO = mix(ALBEDO * mix(vec3(side_brightness), BORDER_MUL, v_normal.y), ALBEDO * LIGHT_MUL, 1. * v_normal.y * top_border);
	// this is absolutely ridiculous
	ALBEDO = mix(ALBEDO, ALBEDO * vec3(0.75, 0.75, 0.75), tile_shading * pow(1. * v_normal.y * distance(vec2(0., 0.), v_vertex) / 0.42, 2.));

	// dither away tiles covering the see-through origin, not in shadow pass
	// so the shadows stay whole.
	if (see_through_enabled && !IN_SHADOW_PASS) {
		vec3 world_pos = (INV_VIEW_MATRIX * vec4(VERTEX, 1.)).xyz;
		bool high_enough = tile_top - see_through_origin.y > see_through_min_height - SEE_THROUGH_FLOOR_MARGIN;
		// orthogonal projection has the same direction for all pixels
		vec3 view_dir = PROJECTION_MATRIX[3][3] == 1. ? -INV_VIEW_MATRIX[2].xyz : normalize(world_pos - INV_VIEW_MATRIX[3].xyz);
		vec3 center = see_through_origin + vec3(0., see_through_center_height, 0.);
		// the plane faces the camera through the center
		vec3 center_dir = PROJECTION_MATRIX[3][3] == 1. ? view_dir : center - INV_VIEW_MATRIX[3].xyz;
		vec2 ahead = horizontal(center_dir);
		// lower tiles only where they hide the space above the origin: from
		// a low camera a step in front of the player covers its legs
		float hit_height = plane_hit_height(world_pos, view_dir, see_through_origin, ahead);
		float low_factor = high_enough ? 1. : smoothstep(-SEE_THROUGH_LOW_FADE * tile_height, 0., hit_height);
		if (low_factor > 0. && world_pos.y > see_through_origin.y + SEE_THROUGH_FLOOR_MARGIN) {
			vec4 frag_clip = PROJECTION_MATRIX * vec4(VERTEX, 1.);
			vec4 center_clip = PROJECTION_MATRIX * VIEW_MATRIX * vec4(center, 1.);
			// screen offset converted to world units at the center's depth,
			// works for both orthogonal and perspective projection
			vec2 ndc_offset = frag_clip.xy / frag_clip.w - center_clip.xy / center_clip.w;
			vec2 offset = ndc_offset * center_clip.w / vec2(PROJECTION_MATRIX[0][0], PROJECTION_MATRIX[1][1]);
			float opacity = mix(1., see_through_opacity_at(length(offset)), low_factor);
			opacity = mix(opacity, 1., see_through_behind_factor(world_pos.xz, see_through_origin.xz, ahead));
			// noise in texture texels so it stays stuck to the tile, sides get
			// a different noise space than top
			bool top = v_normal.y > 0.5;
			vec2 texels = vec2(top ? textureSize(texture_albedo, 0).xy : textureSize(texture_side_albedo, 0).xy);
			vec2 grain_pos = (top ? top_uv : side_uv) * texels / see_through_grain;
			if (opacity < 1. && blob_noise(grain_pos + (top ? vec2(0.) : vec2(1000.))) >= opacity) {
				if (reveals_surface(world_pos, view_dir, hit_height > -SEE_THROUGH_LOW_FADE * tile_height)) {
					discard;
				}
			}
		}
	}
}
