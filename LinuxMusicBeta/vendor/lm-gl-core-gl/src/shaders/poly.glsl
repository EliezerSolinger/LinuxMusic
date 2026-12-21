// Polychrome sprite (colour image), with transformation. 128-byte instance = 8 uvec4 attributes.
#ifdef VERTEX_SHADER
layout(location = 0) in uvec4 i0;
layout(location = 1) in uvec4 i1;
layout(location = 2) in uvec4 i2;
layout(location = 3) in uvec4 i3;
layout(location = 4) in uvec4 i4;
layout(location = 5) in uvec4 i5;
layout(location = 6) in uvec4 i6;
layout(location = 7) in uvec4 i7;

out vec2 v_tile;
out vec4 v_clip;
flat out vec4 v_bounds;
flat out vec4 v_radii;
flat out int v_grayscale;
flat out float v_opacity;
flat out int v_xform;

void main() {
    vec2 unit_vertex = vec2(float(gl_VertexID & 1), 0.5 * float(gl_VertexID & 2));
    vec2 tile_origin = vec2(float(int(i1.z)), float(int(i1.w)));
    vec2 tile_size = vec2(float(int(i2.x)), float(int(i2.y)));
    uint grayscale = i2.z;
    float opacity = f(i2.w);
    Bounds bounds = Bounds(vec2(f(i3.x), f(i3.y)), vec2(f(i3.z), f(i3.w)));
    Bounds mask = Bounds(vec2(f(i4.x), f(i4.y)), vec2(f(i4.z), f(i4.w)));
    vec4 rs = vec4(f(i6.x), f(i6.y), f(i6.z), f(i6.w));   // [[a, b], [c, d]] row-major
    vec2 t = vec2(f(i7.x), f(i7.y));
    vec2 position = unit_vertex * bounds.size + bounds.origin;
    vec2 transformed = apply_transform(position, rs, t);
    gl_Position = to_device_position_impl(transformed);
    v_xform = (rs != vec4(1.0, 0.0, 0.0, 1.0) || t != vec2(0.0)) ? 1 : 0;
    v_tile = (tile_origin + unit_vertex * tile_size) / u_atlas_size;
    v_clip = distance_from_clip_rect_impl(transformed, mask);
    v_bounds = vec4(bounds.origin, bounds.size);
    v_radii = vec4(f(i5.x), f(i5.y), f(i5.z), f(i5.w));
    v_grayscale = int(grayscale);
    v_opacity = opacity;
}
#else
layout(origin_upper_left) in vec4 gl_FragCoord;
in vec2 v_tile;
in vec4 v_clip;
flat in vec4 v_bounds;
flat in vec4 v_radii;
flat in int v_grayscale;
flat in float v_opacity;
flat in int v_xform;
uniform sampler2D u_tex;
out vec4 frag_color;

void main() {
    vec4 sample_ = texture(u_tex, v_tile);
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }

    // The rounded-corner mask lives in untransformed space: a transformed sprite skips it.
    float distance = -1.0;
    if (v_xform == 0) {
        distance = quad_sdf(gl_FragCoord.xy, Bounds(v_bounds.xy, v_bounds.zw),
                            Corners(v_radii.x, v_radii.y, v_radii.z, v_radii.w));
    }
    vec4 color = sample_;
    if (v_grayscale != 0) {
        float grayscale = dot(color.rgb, GRAYSCALE_FACTORS);
        color = vec4(vec3(grayscale), sample_.a);
    }
    frag_color = blend_color(color, v_opacity * clamp(0.5 - distance, 0.0, 1.0));
}
#endif
