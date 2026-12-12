@group(0) @binding(0) var owners: texture_2d<f32>;
@group(0) @binding(1) var<uniform> selection_ink: vec4<f32>;

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex fn vs_contours(@builtin(vertex_index) index: u32) -> Fragment {
    let triangle = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let point = triangle[index];
    let uv = point * vec2<f32>(0.5, -0.5) + 0.5;
    return Fragment(vec4<f32>(point, 0.0, 1.0), uv);
}

fn owner_at(point: vec2<i32>, last: vec2<i32>) -> vec3<f32> {
    return textureLoad(owners, clamp(point, vec2<i32>(0), last), 0).rgb;
}

fn contour(fragment: Fragment) {
    let size = textureDimensions(owners);
    let last = vec2<i32>(size - 1u);
    let p = vec2<i32>(fragment.uv * vec2<f32>(size));
    let current = owner_at(p, last);
    if all(current == vec3<f32>(0.0)) {
        discard;
    }
    // Paint the inside of silhouettes and both sides of selected group
    // junctions. Internal face and material changes have the same owner.
    if all(current == owner_at(p + vec2<i32>(1, 0), last)) &&
       all(current == owner_at(p + vec2<i32>(-1, 0), last)) &&
       all(current == owner_at(p + vec2<i32>(0, 1), last)) &&
       all(current == owner_at(p + vec2<i32>(0, -1), last)) {
        discard;
    }
}

@fragment fn fs_contours_gamma(fragment: Fragment) -> @location(0) vec4<f32> {
    contour(fragment);
    return vec4<f32>(select(vec3<f32>(0.718, 0.180, 0.027), selection_ink.rgb, selection_ink.w > 0.5), 0.92);
}

@fragment fn fs_contours_linear(fragment: Fragment) -> @location(0) vec4<f32> {
    contour(fragment);
    let ink = selection_ink.rgb;
    let linear = select(ink / 12.92, pow((ink + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)),
        ink > vec3<f32>(0.04045));
    return vec4<f32>(select(vec3<f32>(0.475, 0.027, 0.0021), linear, selection_ink.w > 0.5), 0.92);
}
