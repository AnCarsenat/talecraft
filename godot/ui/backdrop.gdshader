// Night sky or paper behind everything: a soft glow, and a few still stars.
shader_type canvas_item;

uniform vec4 ground : source_color;
uniform vec4 deep : source_color;
uniform vec4 glow : source_color;
uniform float stars = 1.0;
uniform vec2 area = vec2(1280.0, 720.0);

float dice(vec2 p) {
	return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

void fragment() {
	vec3 color = mix(deep.rgb, ground.rgb, smoothstep(0.0, 1.0, UV.y));
	float spread = length((UV - vec2(0.5, 1.1)) * vec2(0.9, 1.4));
	color = mix(color, glow.rgb, 0.16 * smoothstep(0.95, 0.0, spread));
	vec2 grid = UV * area / 34.0;
	vec2 cell = floor(grid);
	float lot = dice(cell);
	vec2 at = vec2(dice(cell + 3.1), dice(cell + 7.7)) * 0.8 + 0.1;
	float star = smoothstep(0.06, 0.0, length(fract(grid) - at)) * step(0.86, lot);
	color += stars * star * (0.25 + 0.6 * dice(cell + 1.7)) * (1.0 - UV.y);
	// Breaks up the bands a dark gradient shows on many screens.
	color += (dice(UV * area) - 0.5) / 255.0;
	COLOR = vec4(color, 1.0);
}
