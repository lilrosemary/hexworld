shader_type spatial;
render_mode unshaded,shadows_disabled,cull_disabled,fog_disabled,depth_draw_never,world_vertex_coords;

uniform sampler2D screen_texture : source_color, hint_screen_texture;
uniform sampler2D depth_texture : source_color, hint_depth_texture;

varying vec3 v_vertex;

float sample_min(sampler2D image, vec2 uv, vec2 resolution, vec2 direction) {
	float color = texture(image, uv).r;
	vec2 off1 = vec2(1.411764705882353) * direction;
	vec2 off2 = vec2(3.2941176470588234) * vec2(-1., 0.) * direction;
	vec2 off3 = vec2(5.176470588235294) * vec2(0., -1.) * direction;
	color = max(color, texture(image, uv + (off1 * vec2(1.0, 1.0) / resolution)).r);
	color = max(color, texture(image, uv - (off1 * vec2(-1.0, 1.0) / resolution)).r);
	color = max(color, texture(image, uv + (off2 * vec2(1.0, -1.0) / resolution)).r);
	color = max(color, texture(image, uv - (off2 * vec2(-1.0, -1.0) / resolution)).r);
	color = max(color, texture(image, uv + (off3 * vec2(-1.0, 1.0) / resolution)).r);
	color = max(color, texture(image, uv - (off3 * vec2(1.0, -1.0) / resolution)).r);
	return color;
}
void vertex() {
	VERTEX.y += 0.001;
	v_vertex = VERTEX;
	// Called for every vertex the material is visible on.
}

void fragment() {
	vec4 color = texture(screen_texture, SCREEN_UV);
	float currentv = texture(depth_texture, SCREEN_UV).r;
	vec4 upos = INV_PROJECTION_MATRIX * vec4(SCREEN_UV * 2.0 - 1.0, currentv, 1.0);
	vec3 pixel_position = upos.xyz / upos.w;
	float belowv1 = texture(depth_texture, SCREEN_UV + vec2(0., 2.) / VIEWPORT_SIZE).r;
	float belowv2 = texture(depth_texture, SCREEN_UV + vec2(-2., 2.) / VIEWPORT_SIZE).r;
	float belowv3 = texture(depth_texture, SCREEN_UV + vec2(2., 2.) / VIEWPORT_SIZE).r;
	float belowv = max(max(belowv1, belowv2), belowv3);
	vec4 upos2 = INV_PROJECTION_MATRIX * vec4(SCREEN_UV * 2.0 - 1.0, belowv, 1.0);
	vec3 pixel_position2 = upos2.xyz / upos2.w;
	ALBEDO = color.xyz;
	if (distance(pixel_position, pixel_position2) > 0.1) {
		ALBEDO *= 0.6;
	}
	// vec3 vvvertex = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	ALBEDO = mix(ALBEDO, vec3(0., 0., 0.), abs(v_vertex.y));
}

//void light() {
//	// Called for every pixel for every light affecting the material.
//	// Uncomment to replace the default light processing function with this one.
//}
