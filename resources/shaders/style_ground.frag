#version 330 core
// SPDX-License-Identifier: GPL-3.0-or-later
// An infinite display plane: no model entity, section cut or lighting.
in vec2 v_ndc;
uniform mat4 u_inverse_mvp;
uniform mat4 u_mvp;
uniform vec4 u_color;
uniform float u_grid;
out vec4 fragColor;
void main() {
    vec4 near_point = u_inverse_mvp * vec4(v_ndc, -1.0, 1.0);
    vec4 far_point = u_inverse_mvp * vec4(v_ndc, 1.0, 1.0);
    // Intersect the projective ray with Z = 0 before dividing by W.
    vec4 hit = near_point * far_point.z - far_point * near_point.z;
    if (abs(hit.w) < 1e-8) discard;
    hit /= hit.w;
    hit.z = 0.0;
    vec4 clip = u_mvp * hit;
    if (clip.w <= 0.0) discard;
    float depth = clip.z / clip.w * 0.5 + 0.5;
    if (depth < 0.0 || depth > 1.0) discard;
    // Coplanar model faces and their edges take priority over the backdrop.
    gl_FragDepth = min(1.0, depth + 0.000002);
    fragColor = u_color;
    if (u_grid > 0.5) {
        // World coordinates are metres. Fade subpixel cells near the horizon.
        vec2 cell = hit.xy * 0.5;
        vec2 footprint = max(fwidth(cell), vec2(0.00001));
        vec2 distance_px = abs(fract(cell + 0.5) - 0.5) / footprint;
        float coverage = 1.0 - smoothstep(0.0, 1.0, min(distance_px.x, distance_px.y));
        float alpha = 0.085 * coverage * (1.0 - smoothstep(0.016, 0.09, max(footprint.x, footprint.y)));
        float ink = dot(u_color.rgb, vec3(0.2126, 0.7152, 0.0722)) > 0.5 ? 0.22 : 0.78;
        float combined = alpha + (1.0 - alpha) * u_color.a;
        fragColor = vec4(mix(u_color.rgb, vec3(ink), alpha / max(combined, 0.00001)), combined);
    }
}
