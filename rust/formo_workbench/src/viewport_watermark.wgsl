struct Vertex {
    @location(0) clip: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) background_and_opacity: vec4<f32>,
    @location(3) mask: f32,
};

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) background_and_opacity: vec4<f32>,
    @location(2) mask: f32,
};

@group(0) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(0) var image_sampler: sampler;

@vertex fn vs_image(vertex: Vertex) -> Fragment {
    return Fragment(vec4<f32>(vertex.clip, 0.0, 1.0), vertex.uv,
                    vertex.background_and_opacity, vertex.mask);
}

fn sample_image(fragment: Fragment) -> vec4<f32> {
    var color = textureSample(image, image_sampler, fragment.uv);
    if fragment.mask > 0.5 {
        // Premultiplied RGB already contains the source alpha. Subtracting
        // its luminance from alpha preserves coverage across filtered edges.
        let luma = dot(color.rgb, vec3<f32>(54.0, 183.0, 19.0) / 256.0);
        let coverage = max(color.a - luma, 0.0);
        color = vec4<f32>(fragment.background_and_opacity.rgb * coverage, coverage);
    }
    return color * fragment.background_and_opacity.a;
}

@fragment fn fs_gamma(fragment: Fragment) -> @location(0) vec4<f32> {
    return sample_image(fragment);
}

@fragment fn fs_linear(fragment: Fragment) -> @location(0) vec4<f32> {
    let color = sample_image(fragment);
    let rgb = clamp(color.rgb / max(color.a, 0.000001), vec3<f32>(0.0), vec3<f32>(1.0));
    let linear = select(rgb / 12.92, pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)),
                        rgb > vec3<f32>(0.04045));
    return vec4<f32>(linear * color.a, color.a);
}
