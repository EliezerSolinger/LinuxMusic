// Quad: rounded rectangle with border and background. 160-byte instance = 10 uvec4 attributes.
#ifdef VERTEX_SHADER
layout(location = 0) in uvec4 i0;
layout(location = 1) in uvec4 i1;
layout(location = 2) in uvec4 i2;
layout(location = 3) in uvec4 i3;
layout(location = 4) in uvec4 i4;
layout(location = 5) in uvec4 i5;
layout(location = 6) in uvec4 i6;
layout(location = 7) in uvec4 i7;
layout(location = 8) in uvec4 i8;
layout(location = 9) in uvec4 i9;

flat out vec4 v_border_color;
out vec4 v_clip;
flat out vec4 v_bg_solid;
flat out vec4 v_bg_c0;
flat out vec4 v_bg_c1;
flat out vec4 v_bounds;
flat out vec4 v_radii;
flat out vec4 v_widths;
flat out int v_border_style;
flat out uvec2 v_tag_cs;
flat out vec3 v_grad;   // angle_or_pattern_height, pct0, pct1

void main() {
    vec2 unit_vertex = vec2(float(gl_VertexID & 1), 0.5 * float(gl_VertexID & 2));
    Bounds bounds = Bounds(vec2(f(i0.z), f(i0.w)), vec2(f(i1.x), f(i1.y)));
    Bounds mask = Bounds(vec2(f(i1.z), f(i1.w)), vec2(f(i2.x), f(i2.y)));
    Background bg;
    // WGSL layout: texel2.zw = tag, color_space ; texel3 = solid ; values4.x = angle ; values4.yzw+5.x = c0 ;
    // values5.y = pct0 ; values5.zw + values6.xy = c1 ; values6.z = pct1.
    bg.tag = i2.z;
    bg.color_space = i2.w;
    bg.solid = vec4(f(i3.x), f(i3.y), f(i3.z), f(i3.w));
    bg.angle_or_pattern_height = f(i4.x);
    bg.color0 = vec4(f(i4.y), f(i4.z), f(i4.w), f(i5.x));
    bg.pct0 = f(i5.y);
    bg.color1 = vec4(f(i5.z), f(i5.w), f(i6.x), f(i6.y));
    bg.pct1 = f(i6.z);

    gl_Position = to_device_position(unit_vertex, bounds);
    GradientColor g = prepare_gradient_color(bg);
    v_bg_solid = g.solid;
    v_bg_c0 = g.color0;
    v_bg_c1 = g.color1;
    v_border_color = hsla_to_rgba(vec4(f(i7.x), f(i7.y), f(i7.z), f(i7.w)));
    v_clip = distance_from_clip_rect(unit_vertex, bounds, mask);
    v_bounds = vec4(bounds.origin, bounds.size);
    v_radii = vec4(f(i8.x), f(i8.y), f(i8.z), f(i8.w));
    v_widths = vec4(f(i9.x), f(i9.y), f(i9.z), f(i9.w));
    v_border_style = int(i0.y);
    v_tag_cs = uvec2(bg.tag, bg.color_space);
    v_grad = vec3(bg.angle_or_pattern_height, bg.pct0, bg.pct1);
}
#else
layout(origin_upper_left) in vec4 gl_FragCoord;
flat in vec4 v_border_color;
in vec4 v_clip;
flat in vec4 v_bg_solid;
flat in vec4 v_bg_c0;
flat in vec4 v_bg_c1;
flat in vec4 v_bounds;
flat in vec4 v_radii;
flat in vec4 v_widths;
flat in int v_border_style;
flat in uvec2 v_tag_cs;
flat in vec3 v_grad;
out vec4 frag_color;

float corner_dash_velocity(float dv1, float dv2) {
    if (dv1 == 0.0) return dv2;
    else if (dv2 == 0.0) return dv1;
    else return min(dv1, dv2);
}

float dash_alpha(float t, float period, float length_, float dash_velocity, float antialias_threshold) {
    float half_period = period / 2.0;
    float half_length = length_ / 2.0;
    float centered = fmodf(t + half_period - half_length, period) - half_period;
    float signed_distance = abs(centered) - half_length;
    return clamp(antialias_threshold - signed_distance / dash_velocity, 0.0, 1.0);
}

float quarter_ellipse_sdf(vec2 point, vec2 radii) {
    vec2 circle_vec = point / radii;
    float unit_circle_sdf = length(circle_vec) - 1.0;
    return unit_circle_sdf * (radii.x + radii.y) * -0.5;
}

void main() {
    if (any(lessThan(v_clip, vec4(0.0)))) { discard; }

    Bounds bounds = Bounds(v_bounds.xy, v_bounds.zw);
    Corners corner_radii = Corners(v_radii.x, v_radii.y, v_radii.z, v_radii.w);
    Edges border_widths = Edges(v_widths.x, v_widths.y, v_widths.z, v_widths.w);
    vec2 frag = gl_FragCoord.xy;

    vec4 background_color = gradient_color(v_tag_cs.x, v_tag_cs.y, v_grad.x, v_grad.y, v_grad.z,
                                           frag, bounds, v_bg_solid, v_bg_c0, v_bg_c1);

    bool unrounded = corner_radii.top_left == 0.0 && corner_radii.bottom_left == 0.0 &&
                     corner_radii.top_right == 0.0 && corner_radii.bottom_right == 0.0;

    if (border_widths.top == 0.0 && border_widths.left == 0.0 && border_widths.right == 0.0 &&
        border_widths.bottom == 0.0 && unrounded) {
        frag_color = blend_color(background_color, 1.0);
        return;
    }

    vec2 size = bounds.size;
    vec2 half_size = size / 2.0;
    vec2 point = frag - bounds.origin;
    vec2 center_to_point = point - half_size;

    float antialias_threshold = 0.5;
    float corner_radius = pick_corner_radius(center_to_point, corner_radii);

    vec2 border = vec2(
        (center_to_point.x < 0.0) ? border_widths.left : border_widths.right,
        (center_to_point.y < 0.0) ? border_widths.top : border_widths.bottom);

    vec2 reduced_border = vec2(
        (border.x == 0.0) ? -antialias_threshold : border.x,
        (border.y == 0.0) ? -antialias_threshold : border.y);

    vec2 corner_to_point = abs(center_to_point) - half_size;
    vec2 corner_center_to_point = corner_to_point + corner_radius;

    bool is_near_rounded_corner = corner_center_to_point.x >= 0.0 && corner_center_to_point.y >= 0.0;

    vec2 straight_border_inner_corner_to_point = corner_to_point + reduced_border;

    bool is_beyond_inner_straight_border =
        straight_border_inner_corner_to_point.x > 0.0 || straight_border_inner_corner_to_point.y > 0.0;

    bool is_within_inner_straight_border =
        straight_border_inner_corner_to_point.x < -antialias_threshold &&
        straight_border_inner_corner_to_point.y < -antialias_threshold;

    if (is_within_inner_straight_border && !is_near_rounded_corner) {
        frag_color = blend_color(background_color, 1.0);
        return;
    }

    float outer_sdf = quad_sdf_impl(corner_center_to_point, corner_radius);

    float inner_sdf = 0.0;
    if (corner_center_to_point.x <= 0.0 || corner_center_to_point.y <= 0.0) {
        inner_sdf = -max(straight_border_inner_corner_to_point.x, straight_border_inner_corner_to_point.y);
    } else if (is_beyond_inner_straight_border) {
        inner_sdf = -1.0;
    } else if (reduced_border.x == reduced_border.y) {
        inner_sdf = -(outer_sdf + reduced_border.x);
    } else {
        vec2 ellipse_radii = max(vec2(0.0), corner_radius - reduced_border);
        inner_sdf = quarter_ellipse_sdf(corner_center_to_point, ellipse_radii);
    }

    float border_sdf = max(inner_sdf, outer_sdf);

    vec4 color = background_color;
    if (border_sdf < antialias_threshold) {
        vec4 border_color = v_border_color;

        if (v_border_style == 1) {
            float t = 0.0;
            float max_t = 0.0;

            float dash_length_per_width = 2.0;
            float dash_gap_per_width = 1.0;
            float dash_period_per_width = dash_length_per_width + dash_gap_per_width;

            float dash_velocity = 0.0;
            float dv_numerator = 1.0 / dash_period_per_width;

            if (unrounded) {
                bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;
                vec2 dashed_border = vec2(
                    max(border_widths.bottom, border_widths.top),
                    max(border_widths.right, border_widths.left));
                float border_width = is_horizontal ? dashed_border.x : dashed_border.y;
                dash_velocity = dv_numerator / border_width;
                t = (is_horizontal ? point.x : point.y) * dash_velocity;
                max_t = (is_horizontal ? size.x : size.y) * dash_velocity;
            } else {
                float r_tr = corner_radii.top_right;
                float r_br = corner_radii.bottom_right;
                float r_bl = corner_radii.bottom_left;
                float r_tl = corner_radii.top_left;

                float w_t = border_widths.top;
                float w_r = border_widths.right;
                float w_b = border_widths.bottom;
                float w_l = border_widths.left;

                float dv_t = (w_t <= 0.0) ? 0.0 : dv_numerator / w_t;
                float dv_r = (w_r <= 0.0) ? 0.0 : dv_numerator / w_r;
                float dv_b = (w_b <= 0.0) ? 0.0 : dv_numerator / w_b;
                float dv_l = (w_l <= 0.0) ? 0.0 : dv_numerator / w_l;

                float s_t = (size.x - r_tl - r_tr) * dv_t;
                float s_r = (size.y - r_tr - r_br) * dv_r;
                float s_b = (size.x - r_br - r_bl) * dv_b;
                float s_l = (size.y - r_bl - r_tl) * dv_l;

                float cdv_tr = corner_dash_velocity(dv_t, dv_r);
                float cdv_br = corner_dash_velocity(dv_b, dv_r);
                float cdv_bl = corner_dash_velocity(dv_b, dv_l);
                float cdv_tl = corner_dash_velocity(dv_t, dv_l);

                float c_tr = r_tr * (M_PI_F / 2.0) * cdv_tr;
                float c_br = r_br * (M_PI_F / 2.0) * cdv_br;
                float c_bl = r_bl * (M_PI_F / 2.0) * cdv_bl;
                float c_tl = r_tl * (M_PI_F / 2.0) * cdv_tl;

                float upto_tr = s_t;
                float upto_r = upto_tr + c_tr;
                float upto_br = upto_r + s_r;
                float upto_b = upto_br + c_br;
                float upto_bl = upto_b + s_b;
                float upto_l = upto_bl + c_bl;
                float upto_tl = upto_l + s_l;
                max_t = upto_tl + c_tl;

                if (is_near_rounded_corner) {
                    float radians = atan(corner_center_to_point.y, corner_center_to_point.x);
                    float corner_t = radians * corner_radius;

                    if (center_to_point.x >= 0.0) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = cdv_tr;
                            t = upto_r - corner_t * dash_velocity;
                        } else {
                            dash_velocity = cdv_br;
                            t = upto_br + corner_t * dash_velocity;
                        }
                    } else {
                        if (center_to_point.y >= 0.0) {
                            dash_velocity = cdv_bl;
                            t = upto_l - corner_t * dash_velocity;
                        } else {
                            dash_velocity = cdv_tl;
                            t = upto_tl + corner_t * dash_velocity;
                        }
                    }
                } else {
                    bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;
                    if (is_horizontal) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = dv_t;
                            t = (point.x - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_b;
                            t = upto_bl - (point.x - r_bl) * dash_velocity;
                        }
                    } else {
                        if (center_to_point.x < 0.0) {
                            dash_velocity = dv_l;
                            t = upto_tl - (point.y - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_r;
                            t = upto_r + (point.y - r_tr) * dash_velocity;
                        }
                    }
                }
            }

            float dash_length = dash_length_per_width / dash_period_per_width;

            max_t -= unrounded ? dash_length : 0.0;
            if (max_t >= 1.0) {
                float dash_count = floor(max_t);
                float dash_period = max_t / dash_count;
                border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity, antialias_threshold);
            } else if (unrounded) {
                float dash_gap = max_t - dash_length;
                if (dash_gap > 0.0) {
                    float dash_period = dash_length + dash_gap;
                    border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity, antialias_threshold);
                }
            }
        }

        vec4 blended_border = over(background_color, border_color);
        color = mix(background_color, blended_border, clamp(antialias_threshold - inner_sdf, 0.0, 1.0));
    }

    frag_color = blend_color(color, clamp(antialias_threshold - outer_sdf, 0.0, 1.0));
}
#endif
