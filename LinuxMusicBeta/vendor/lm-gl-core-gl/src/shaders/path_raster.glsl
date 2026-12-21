// Path rasterization, drawn straight into the frame in scene order. Tessellated triangles with the
// Loop-Blinn curve test; the curve edges are antialiased per fragment with derivatives (same as
// gpui's WGSL fs_path_rasterized). Straight edges are not antialiased.
//
// Vertex = 20 bytes: a0 = xy, st (float); a1 = index of the path in the frame (int).
// Per-path data (clip bounds and the Background, 6 x uvec4 = 96 bytes) comes from the texture
// buffer u_path, uploaded once per batch; u_path_base is the frame index of the first path of
// the batch that is uploaded at texel 0.
#ifdef VERTEX_SHADER
layout(location = 0) in vec4 a0;
layout(location = 1) in int a1;

uniform usamplerBuffer u_path;
uniform int u_path_base;

out vec2 v_st;
out vec4 v_clip;
flat out vec4 v_bg_solid;
flat out vec4 v_bg_c0;
flat out vec4 v_bg_c1;
flat out vec4 v_bounds;
flat out uvec2 v_tag_cs;
flat out vec3 v_grad;

void main() {
    int base = (a1 - u_path_base) * 6;
    uvec4 r0 = texelFetch(u_path, base);
    Bounds bounds = Bounds(vec2(f(r0.x), f(r0.y)), vec2(f(r0.z), f(r0.w)));
    Background bg = decode_background(texelFetch(u_path, base + 1), texelFetch(u_path, base + 2),
                                      texelFetch(u_path, base + 3), texelFetch(u_path, base + 4),
                                      texelFetch(u_path, base + 5));
    gl_Position = to_device_position_impl(a0.xy);
    v_st = a0.zw;
    v_clip = distance_from_clip_rect_impl(a0.xy, bounds);
    GradientColor g = prepare_gradient_color(bg);
    v_bg_solid = g.solid;
    v_bg_c0 = g.color0;
    v_bg_c1 = g.color1;
    v_bounds = vec4(bounds.origin, bounds.size);
    v_tag_cs = uvec2(bg.tag, bg.color_space);
    v_grad = vec3(bg.angle_or_pattern_height, bg.pct0, bg.pct1);
}
#else
layout(origin_upper_left) in vec4 gl_FragCoord;
in vec2 v_st;
in vec4 v_clip;
flat in vec4 v_bg_solid;
flat in vec4 v_bg_c0;
flat in vec4 v_bg_c1;
flat in vec4 v_bounds;
flat in uvec2 v_tag_cs;
flat in vec3 v_grad;
out vec4 frag_color;

void main() {
    vec2 dx = dFdx(v_st);
    vec2 dy = dFdy(v_st);
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }

    float alpha;
    if (length(vec2(dx.x, dy.x)) < 0.001) {
        alpha = 1.0;
    } else {
        vec2 gradient = 2.0 * v_st.xx * vec2(dx.x, dy.x) - vec2(dx.y, dy.y);
        float fn_ = v_st.x * v_st.x - v_st.y;
        float distance = fn_ / length(gradient);
        alpha = clamp(0.5 - distance, 0.0, 1.0);
    }
    vec4 color = gradient_color(v_tag_cs.x, v_tag_cs.y, v_grad.x, v_grad.y, v_grad.z, gl_FragCoord.xy,
                                Bounds(v_bounds.xy, v_bounds.zw), v_bg_solid, v_bg_c0, v_bg_c1);
    frag_color = vec4(color.rgb * color.a * alpha, color.a * alpha);
}
#endif
