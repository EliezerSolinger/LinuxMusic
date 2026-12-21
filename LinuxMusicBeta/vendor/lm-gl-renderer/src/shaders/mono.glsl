// Monochrome sprite (glyph / icon coverage mask tinted by a colour), with transformation.
// 112-byte instance = 7 uvec4 attributes.
#ifdef VERTEX_SHADER
layout(location = 0) in uvec4 i0;
layout(location = 1) in uvec4 i1;
layout(location = 2) in uvec4 i2;
layout(location = 3) in uvec4 i3;
layout(location = 4) in uvec4 i4;
layout(location = 5) in uvec4 i5;
layout(location = 6) in uvec4 i6;

out vec2 v_tile;
flat out vec4 v_color;
out vec4 v_clip;
flat out vec3 v_text;   // per-instance text correction (k, c1, c2), see common.glsl

void main() {
    vec2 unit_vertex = vec2(float(gl_VertexID & 1), 0.5 * float(gl_VertexID & 2));
    // tile.bounds are i32 in the instance data
    vec2 tile_origin = vec2(float(int(i1.z)), float(int(i1.w)));
    vec2 tile_size = vec2(float(int(i2.x)), float(int(i2.y)));
    Bounds bounds = Bounds(vec2(f(i2.z), f(i2.w)), vec2(f(i3.x), f(i3.y)));
    Bounds mask = Bounds(vec2(f(i3.z), f(i3.w)), vec2(f(i4.x), f(i4.y)));
    vec4 color = vec4(f(i4.z), f(i4.w), f(i5.x), f(i5.y));
    vec4 rs = vec4(f(i5.z), f(i5.w), f(i6.x), f(i6.y));   // [[a, b], [c, d]] row-major
    vec2 t = vec2(f(i6.z), f(i6.w));

    vec2 position = unit_vertex * bounds.size + bounds.origin;
    vec2 transformed = apply_transform(position, rs, t);
    gl_Position = to_device_position_impl(transformed);
    v_tile = (tile_origin + unit_vertex * tile_size) / u_atlas_size;
    v_color = hsla_to_rgba(color);
    v_text = text_correction_params(v_color.rgb, u_contrast, u_gamma_ratios);
    v_clip = distance_from_clip_rect_impl(transformed, mask);
}
#else
flat in vec4 v_color;
flat in vec3 v_text;
in vec2 v_tile;
in vec4 v_clip;
uniform sampler2D u_tex;
out vec4 frag_color;

void main() {
    float sample_ = texture(u_tex, v_tile).r;
    float alpha_corrected = apply_text_correction(sample_, v_text);
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }
    frag_color = blend_color(v_color, alpha_corrected);
}
#endif
