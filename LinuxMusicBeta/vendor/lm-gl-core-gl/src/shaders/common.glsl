// Shared GLSL 330 helpers. Ported line by line from gpui's shaders.wgsl; keep the
// formulas identical so that the picture does not change between renderers.
// The header (#version, stage define) is prepended by the Rust side.

uniform vec2 u_viewport;       // render target size in pixels
uniform int u_premultiplied;   // 1 when the window is composited with premultiplied alpha
uniform vec4 u_gamma_ratios;
uniform float u_contrast;
uniform vec2 u_atlas_size;     // size of the atlas texture bound for sprite batches

const float M_PI_F = 3.1415926;
const vec3 GRAYSCALE_FACTORS = vec3(0.2126, 0.7152, 0.0722);

struct Bounds { vec2 origin; vec2 size; };
struct Corners { float top_left; float top_right; float bottom_right; float bottom_left; };
struct Edges { float top; float right; float bottom; float left; };

float fmodf(float a, float b) { return a - b * trunc(a / b); }

float f(uint u) { return uintBitsToFloat(u); }

vec4 to_device_position_impl(vec2 position) {
    vec2 device_position = position / u_viewport * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
    return vec4(device_position, 0.0, 1.0);
}

vec4 to_device_position(vec2 unit_vertex, Bounds bounds) {
    vec2 position = unit_vertex * bounds.size + bounds.origin;
    return to_device_position_impl(position);
}

// Row-major 2x2 matrix [[a, b], [c, d]] plus translation, like gpui's TransformationMatrix.
vec2 apply_transform(vec2 p, vec4 rs, vec2 t) {
    return vec2(rs.x * p.x + rs.y * p.y, rs.z * p.x + rs.w * p.y) + t;
}

vec4 distance_from_clip_rect_impl(vec2 position, Bounds clip_bounds) {
    vec2 tl = position - clip_bounds.origin;
    vec2 br = clip_bounds.origin + clip_bounds.size - position;
    return vec4(tl.x, br.x, tl.y, br.y);
}

vec4 distance_from_clip_rect(vec2 unit_vertex, Bounds bounds, Bounds clip_bounds) {
    vec2 position = unit_vertex * bounds.size + bounds.origin;
    return distance_from_clip_rect_impl(position, clip_bounds);
}

vec3 srgb_to_linear(vec3 srgb) {
    bvec3 cutoff = lessThan(srgb, vec3(0.04045));
    vec3 higher = pow((srgb + vec3(0.055)) / vec3(1.055), vec3(2.4));
    vec3 lower = srgb / vec3(12.92);
    return mix(higher, lower, cutoff);
}

vec3 linear_to_srgb(vec3 linear) {
    bvec3 cutoff = lessThan(linear, vec3(0.0031308));
    vec3 higher = vec3(1.055) * pow(linear, vec3(1.0 / 2.4)) - vec3(0.055);
    vec3 lower = linear * vec3(12.92);
    return mix(higher, lower, cutoff);
}

vec4 linear_to_srgba(vec4 color) { return vec4(linear_to_srgb(color.rgb), color.a); }
vec4 srgba_to_linear(vec4 color) { return vec4(srgb_to_linear(color.rgb), color.a); }

// F3 copy: the core passes RGBA (converted on the CPU by the adapter), so this conversion is
// replaced by a pass-through below. The original body is kept, unused, to show what was skipped.
vec4 hsla_to_rgba_original(vec4 hsla) {
    float h = hsla.x * 6.0;
    float s = hsla.y;
    float l = hsla.z;
    float a = hsla.w;

    float c = (1.0 - abs(2.0 * l - 1.0)) * s;
    float x = c * (1.0 - abs(fmodf(h, 2.0) - 1.0));
    float m = l - c / 2.0;
    vec3 color = vec3(m);

    if (h >= 0.0 && h < 1.0) {
        color.r += c; color.g += x;
    } else if (h >= 1.0 && h < 2.0) {
        color.r += x; color.g += c;
    } else if (h >= 2.0 && h < 3.0) {
        color.g += c; color.b += x;
    } else if (h >= 3.0 && h < 4.0) {
        color.g += x; color.b += c;
    } else if (h >= 4.0 && h < 5.0) {
        color.r += x; color.b += c;
    } else {
        color.r += c; color.b += x;
    }
    return vec4(color, a);
}

vec4 hsla_to_rgba(vec4 color) { return color; }

vec4 linear_srgb_to_oklab(vec4 color) {
    float l = 0.4122214708 * color.r + 0.5363325363 * color.g + 0.0514459929 * color.b;
    float m = 0.2119034982 * color.r + 0.6806995451 * color.g + 0.1073969566 * color.b;
    float s = 0.0883024619 * color.r + 0.2817188376 * color.g + 0.6299787005 * color.b;
    float l_ = pow(l, 1.0 / 3.0);
    float m_ = pow(m, 1.0 / 3.0);
    float s_ = pow(s, 1.0 / 3.0);
    return vec4(
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
        color.a);
}

vec4 oklab_to_linear_srgb(vec4 color) {
    float l_ = color.r + 0.3963377774 * color.g + 0.2158037573 * color.b;
    float m_ = color.r - 0.1055613458 * color.g - 0.0638541728 * color.b;
    float s_ = color.r - 0.0894841775 * color.g - 1.2914855480 * color.b;
    float l = l_ * l_ * l_;
    float m = m_ * m_ * m_;
    float s = s_ * s_ * s_;
    return vec4(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        color.a);
}

vec4 over(vec4 below, vec4 above) {
    float alpha = above.a + below.a * (1.0 - above.a);
    vec3 color = (above.rgb * above.a + below.rgb * below.a * (1.0 - above.a)) / alpha;
    return vec4(color, alpha);
}

// Constants of a shadow instance, computed once per vertex: inv_two_sigma_sq = 1 / (2 sigma^2),
// inv_norm = 1 / (sqrt(2 pi) sigma), sqrt_half_over_sigma = sqrt(0.5) / sigma.
float gaussian(float x, float inv_two_sigma_sq, float inv_norm) {
    return exp(-(x * x) * inv_two_sigma_sq) * inv_norm;
}

vec2 erf2(vec2 v) {
    vec2 s = sign(v);
    vec2 a = abs(v);
    vec2 r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    vec2 r2 = r1 * r1;
    return s - s / (r2 * r2);
}

float blur_along_x(float x, float y, float sqrt_half_over_sigma, float corner, vec2 half_size) {
    float delta = min(half_size.y - corner - abs(y), 0.0);
    float curved = half_size.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    vec2 integral = 0.5 + 0.5 * erf2((x + vec2(-curved, curved)) * sqrt_half_over_sigma);
    return integral.y - integral.x;
}

float pick_corner_radius(vec2 center_to_point, Corners radii) {
    if (center_to_point.x < 0.0) {
        if (center_to_point.y < 0.0) return radii.top_left;
        else return radii.bottom_left;
    } else {
        if (center_to_point.y < 0.0) return radii.top_right;
        else return radii.bottom_right;
    }
}

float quad_sdf_impl(vec2 corner_center_to_point, float corner_radius) {
    if (corner_radius == 0.0) {
        return max(corner_center_to_point.x, corner_center_to_point.y);
    } else {
        float signed_distance_to_inset_quad =
            length(max(vec2(0.0), corner_center_to_point)) +
            min(0.0, max(corner_center_to_point.x, corner_center_to_point.y));
        return signed_distance_to_inset_quad - corner_radius;
    }
}

float quad_sdf(vec2 point, Bounds bounds, Corners corner_radii) {
    vec2 half_size = bounds.size / 2.0;
    vec2 center = bounds.origin + half_size;
    vec2 center_to_point = point - center;
    float corner_radius = pick_corner_radius(center_to_point, corner_radii);
    vec2 corner_to_point = abs(center_to_point) - half_size;
    vec2 corner_center_to_point = corner_to_point + corner_radius;
    return quad_sdf_impl(corner_center_to_point, corner_radius);
}

vec4 blend_color(vec4 color, float alpha_factor) {
    float alpha = color.a * alpha_factor;
    float multiplier = (u_premultiplied != 0) ? alpha : 1.0;
    return vec4(color.rgb * multiplier, alpha);
}

// ---- text contrast and gamma (from the Windows Terminal dwrite.hlsl port) ----
float color_brightness(vec3 color) { return dot(color, vec3(0.30, 0.59, 0.11)); }

float light_on_dark_contrast(float enhancedContrast, vec3 color) {
    float brightness = color_brightness(color);
    float multiplier = clamp(4.0 * (0.75 - brightness), 0.0, 1.0);
    return enhancedContrast * multiplier;
}

float enhance_contrast(float alpha, float k) { return alpha * (k + 1.0) / (alpha * k + 1.0); }

// Everything of the text correction that depends only on the instance colour is computed once per
// vertex: k = contrast multiplier, c1/c2 = the brightness-dependent terms of apply_alpha_correction.
vec3 text_correction_params(vec3 color, float enhanced_contrast_factor, vec4 g) {
    float brightness = color_brightness(color);
    float k = light_on_dark_contrast(enhanced_contrast_factor, color);
    return vec3(k, g.x * brightness + g.y, g.z * brightness + g.w);
}

// Same result as the former apply_alpha_correction(enhance_contrast(sample, k), brightness, gamma_ratios).
float apply_text_correction(float sample_, vec3 p) {
    float contrasted = enhance_contrast(sample_, p.x);
    return contrasted + contrasted * (1.0 - contrasted) * (p.y * contrasted + p.z);
}

// ---- backgrounds (solid / gradient / patterns) ----
struct Background {
    uint tag;          // 0 solid, 1 linear gradient, 2 pattern slash, 3 checkerboard
    uint color_space;  // 0 sRGB, 1 Oklab
    vec4 solid;        // hsla
    float angle_or_pattern_height;
    vec4 color0;       // hsla
    float pct0;
    vec4 color1;       // hsla
    float pct1;
};

struct GradientColor { vec4 solid; vec4 color0; vec4 color1; };

GradientColor prepare_gradient_color(Background bg) {
    GradientColor result;
    result.solid = vec4(0.0);
    result.color0 = vec4(0.0);
    result.color1 = vec4(0.0);
    if (bg.tag == 0u || bg.tag == 2u || bg.tag == 3u) {
        result.solid = hsla_to_rgba(bg.solid);
    } else if (bg.tag == 1u) {
        result.color0 = hsla_to_rgba(bg.color0);
        result.color1 = hsla_to_rgba(bg.color1);
        if (bg.color_space == 0u) {
            result.color0 = linear_to_srgba(result.color0);
            result.color1 = linear_to_srgba(result.color1);
        } else if (bg.color_space == 1u) {
            result.color0 = linear_srgb_to_oklab(result.color0);
            result.color1 = linear_srgb_to_oklab(result.color1);
        }
    }
    return result;
}

vec4 gradient_color(uint tag, uint color_space, float angle_or_pattern_height, float pct0, float pct1,
                    vec2 position, Bounds bounds, vec4 solid_color, vec4 color0, vec4 color1) {
    vec4 background_color = vec4(0.0);
    if (tag == 1u) {
        float angle = angle_or_pattern_height;
        float radians = (fmodf(angle, 360.0) - 90.0) * M_PI_F / 180.0;
        vec2 direction = vec2(cos(radians), sin(radians));

        if (bounds.size.x > bounds.size.y) {
            direction.y *= bounds.size.y / bounds.size.x;
        } else {
            direction.x *= bounds.size.x / bounds.size.y;
        }

        vec2 half_size = bounds.size / 2.0;
        vec2 center = bounds.origin + half_size;
        vec2 center_to_point = position - center;
        float t = dot(center_to_point, direction) / length(direction);
        if (abs(direction.x) > abs(direction.y)) {
            t = (t + half_size.x) / bounds.size.x;
        } else {
            t = (t + half_size.y) / bounds.size.y;
        }

        t = (t - pct0) / (pct1 - pct0);
        t = clamp(t, 0.0, 1.0);

        if (color_space == 1u) {
            vec4 oklab_color = mix(color0, color1, t);
            background_color = oklab_to_linear_srgb(oklab_color);
        } else {
            background_color = srgba_to_linear(mix(color0, color1, t));
        }
    } else if (tag == 2u) {
        float pattern_width = (angle_or_pattern_height / 65535.0) / 255.0;
        float pattern_interval = fmodf(angle_or_pattern_height, 65535.0) / 255.0;
        float pattern_height = pattern_width + pattern_interval;
        float stripe_angle = M_PI_F / 4.0;
        float pattern_period = pattern_height * sin(stripe_angle);
        // WGSL mat2x2(c, -s, s, c) is column-major: columns (c, -s) and (s, c).
        mat2 rotation = mat2(cos(stripe_angle), -sin(stripe_angle), sin(stripe_angle), cos(stripe_angle));
        vec2 relative_position = position - bounds.origin;
        vec2 rotated_point = rotation * relative_position;
        float pattern = fmodf(rotated_point.x, pattern_period);
        float distance = min(pattern, pattern_period - pattern) - pattern_period * (pattern_width / pattern_height) / 2.0;
        background_color = solid_color;
        background_color.a *= clamp(0.5 - distance, 0.0, 1.0);
    } else if (tag == 3u) {
        float size = angle_or_pattern_height;
        vec2 relative_position = position - bounds.origin;
        float x_index = floor(relative_position.x / size);
        float y_index = floor(relative_position.y / size);
        float should_be_colored = fmodf(x_index + y_index, 2.0);
        background_color = solid_color;
        background_color.a *= clamp(should_be_colored, 0.0, 1.0);
    } else {
        return solid_color;
    }
    return background_color;
}

// Decode a Background from five uvec4 words (the 18 Background words starting at word 0 of w0):
// w0 = tag,cs,solid.h,solid.s ; w1 = solid.l,solid.a,angle,c0.h ; w2 = c0.s,c0.l,c0.a,p0 ;
// w3 = c1.h,c1.s,c1.l,c1.a ; w4 = p1,pad,.,.
Background decode_background(uvec4 w0, uvec4 w1, uvec4 w2, uvec4 w3, uvec4 w4) {
    Background bg;
    bg.tag = w0.x;
    bg.color_space = w0.y;
    bg.solid = vec4(f(w0.z), f(w0.w), f(w1.x), f(w1.y));
    bg.angle_or_pattern_height = f(w1.z);
    bg.color0 = vec4(f(w1.w), f(w2.x), f(w2.y), f(w2.z));
    bg.pct0 = f(w2.w);
    bg.color1 = vec4(f(w3.x), f(w3.y), f(w3.z), f(w3.w));
    bg.pct1 = f(w4.x);
    return bg;
}
