// Underline (straight or wavy). 64-byte instance = 4 uvec4 attributes.
#ifdef VERTEX_SHADER
layout(location = 0) in uvec4 i0;
layout(location = 1) in uvec4 i1;
layout(location = 2) in uvec4 i2;
layout(location = 3) in uvec4 i3;

flat out vec4 v_color;
out vec4 v_clip;
flat out vec4 v_bounds;
flat out float v_thickness;
flat out int v_wavy;

void main() {
    vec2 unit_vertex = vec2(float(gl_VertexID & 1), 0.5 * float(gl_VertexID & 2));
    Bounds bounds = Bounds(vec2(f(i0.z), f(i0.w)), vec2(f(i1.x), f(i1.y)));
    Bounds mask = Bounds(vec2(f(i1.z), f(i1.w)), vec2(f(i2.x), f(i2.y)));
    vec4 color = vec4(f(i2.z), f(i2.w), f(i3.x), f(i3.y));
    gl_Position = to_device_position(unit_vertex, bounds);
    v_color = hsla_to_rgba(color);
    v_clip = distance_from_clip_rect(unit_vertex, bounds, mask);
    v_bounds = vec4(bounds.origin, bounds.size);
    v_thickness = f(i3.z);
    v_wavy = int(i3.w);
}
#else
layout(origin_upper_left) in vec4 gl_FragCoord;
flat in vec4 v_color;
in vec4 v_clip;
flat in vec4 v_bounds;
flat in float v_thickness;
flat in int v_wavy;
out vec4 frag_color;

void main() {
    const float WAVE_FREQUENCY = 2.0;
    const float WAVE_HEIGHT_RATIO = 0.8;
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }

    if (v_wavy == 0) {
        frag_color = blend_color(v_color, v_color.a);
        return;
    }
    vec2 origin = v_bounds.xy;
    vec2 size = v_bounds.zw;
    float half_thickness = v_thickness * 0.5;

    vec2 st = (gl_FragCoord.xy - origin) / size.y - vec2(0.0, 0.5);
    float frequency = M_PI_F * WAVE_FREQUENCY * v_thickness / size.y;
    float amplitude = (v_thickness * WAVE_HEIGHT_RATIO) / size.y;

    float sine = sin(st.x * frequency) * amplitude;
    float dSine = cos(st.x * frequency) * amplitude * frequency;
    float distance = (st.y - sine) / sqrt(1.0 + dSine * dSine);
    float distance_in_pixels = distance * size.y;
    float distance_from_top_border = distance_in_pixels - half_thickness;
    float distance_from_bottom_border = distance_in_pixels + half_thickness;
    float alpha = clamp(0.5 - max(-distance_from_bottom_border, distance_from_top_border), 0.0, 1.0);
    frag_color = blend_color(v_color, alpha * v_color.a);
}
#endif
