// Shadow: blurred rounded rectangle, drop or inset. 112-byte instance = 7 uvec4 attributes.
#ifdef VERTEX_SHADER
layout(location = 0) in uvec4 i0;
layout(location = 1) in uvec4 i1;
layout(location = 2) in uvec4 i2;
layout(location = 3) in uvec4 i3;
layout(location = 4) in uvec4 i4;
layout(location = 5) in uvec4 i5;
layout(location = 6) in uvec4 i6;

flat out vec4 v_color;
out vec4 v_clip;
flat out float v_blur;
flat out vec4 v_bounds;
flat out vec4 v_radii;
flat out vec4 v_ebounds;
flat out vec4 v_eradii;
flat out int v_inset;
flat out vec4 v_center_half;   // center.xy, half_size.xy (per instance)
flat out vec4 v_sigma;         // 1/(2 sigma^2), 1/(sqrt(2 pi) sigma), sqrt(0.5)/sigma, sigma

void main() {
    vec2 unit_vertex = vec2(float(gl_VertexID & 1), 0.5 * float(gl_VertexID & 2));
    float blur = f(i0.y);
    Bounds bounds = Bounds(vec2(f(i0.z), f(i0.w)), vec2(f(i1.x), f(i1.y)));
    vec4 radii = vec4(f(i1.z), f(i1.w), f(i2.x), f(i2.y));
    Bounds mask = Bounds(vec2(f(i2.z), f(i2.w)), vec2(f(i3.x), f(i3.y)));
    vec4 color = vec4(f(i3.z), f(i3.w), f(i4.x), f(i4.y));
    Bounds ebounds = Bounds(vec2(f(i4.z), f(i4.w)), vec2(f(i5.x), f(i5.y)));
    vec4 eradii = vec4(f(i5.z), f(i5.w), f(i6.x), f(i6.y));
    uint inset = i6.z;

    Bounds geometry;
    if (inset != 0u) {
        geometry = ebounds;
    } else {
        float margin = 3.0 * blur;
        geometry = bounds;
        geometry.origin -= vec2(margin);
        geometry.size += 2.0 * vec2(margin);
    }
    gl_Position = to_device_position(unit_vertex, geometry);
    v_color = hsla_to_rgba(color);
    v_clip = distance_from_clip_rect(unit_vertex, geometry, mask);
    v_blur = blur;
    v_bounds = vec4(bounds.origin, bounds.size);
    v_radii = radii;
    v_ebounds = vec4(ebounds.origin, ebounds.size);
    v_eradii = eradii;
    v_inset = int(inset);
    vec2 half_size = bounds.size / 2.0;
    v_center_half = vec4(bounds.origin + half_size, half_size);
    if (blur > 0.0) {
        v_sigma = vec4(0.5 / (blur * blur), 1.0 / (sqrt(2.0 * M_PI_F) * blur), sqrt(0.5) / blur, blur);
    } else {
        v_sigma = vec4(0.0);
    }
}
#else
layout(origin_upper_left) in vec4 gl_FragCoord;
flat in vec4 v_color;
in vec4 v_clip;
flat in float v_blur;
flat in vec4 v_bounds;
flat in vec4 v_radii;
flat in vec4 v_ebounds;
flat in vec4 v_eradii;
flat in int v_inset;
flat in vec4 v_center_half;
flat in vec4 v_sigma;
out vec4 frag_color;

void main() {
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }

    Bounds bounds = Bounds(v_bounds.xy, v_bounds.zw);
    Corners radii = Corners(v_radii.x, v_radii.y, v_radii.z, v_radii.w);
    vec2 half_size = v_center_half.zw;
    vec2 center = v_center_half.xy;
    vec2 center_to_point = gl_FragCoord.xy - center;
    float corner_radius = pick_corner_radius(center_to_point, radii);

    float alpha;
    if (v_blur == 0.0) {
        float distance = quad_sdf(gl_FragCoord.xy, bounds, radii);
        alpha = clamp(0.5 - distance, 0.0, 1.0);
    } else {
        float low = center_to_point.y - half_size.y;
        float high = center_to_point.y + half_size.y;
        float start = clamp(-3.0 * v_blur, low, high);
        float end_ = clamp(3.0 * v_blur, low, high);

        float step_ = (end_ - start) / 4.0;
        float y = start + step_ * 0.5;
        alpha = 0.0;
        for (int i = 0; i < 4; i += 1) {
            float blur = blur_along_x(center_to_point.x, center_to_point.y - y, v_sigma.z, corner_radius, half_size);
            alpha += blur * gaussian(y, v_sigma.x, v_sigma.y) * step_;
            y += step_;
        }
    }

    if (v_inset != 0) {
        alpha = 1.0 - alpha;
        float element_distance = quad_sdf(gl_FragCoord.xy, Bounds(v_ebounds.xy, v_ebounds.zw),
                                          Corners(v_eradii.x, v_eradii.y, v_eradii.z, v_eradii.w));
        alpha *= clamp(0.5 - element_distance, 0.0, 1.0);
    }

    frag_color = blend_color(v_color, alpha);
}
#endif
