@group(0) @binding(1) var preview_members: texture_2d<u32>;
@group(0) @binding(2) var placements: texture_2d<u32>;

fn record_pixel(index: u32, width: u32) -> vec2<i32> {
    return vec2<i32>(i32(index % width), i32(index / width));
}

@group(0) @binding(3) var line_intervals: texture_2d<u32>;

fn line_record(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(textureLoad(line_intervals,
        record_pixel(index, textureDimensions(line_intervals).x), 0));
}

fn preview_record(index: u32) -> vec4<u32> {
    return textureLoad(preview_members, record_pixel(index, textureDimensions(preview_members).x), 0);
}

// Each pose has one RGBA32UI texel for the ID and four per matrix.
fn placement_id(index: u32) -> u32 {
    return textureLoad(placements, record_pixel(index * 9u, textureDimensions(placements).x), 0).x;
}

fn placement_column(offset: u32, width: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(textureLoad(placements, record_pixel(offset, width), 0));
}

fn placement(index: u32) -> PlacedObject {
    let start = index * 9u;
    let width = textureDimensions(placements).x;
    let matrix = mat4x4<f32>(placement_column(start + 1u, width), placement_column(start + 2u, width),
                             placement_column(start + 3u, width), placement_column(start + 4u, width));
    let normal = mat4x4<f32>(placement_column(start + 5u, width), placement_column(start + 6u, width),
                             placement_column(start + 7u, width), placement_column(start + 8u, width));
    return PlacedObject(vec4<u32>(0u), matrix, normal);
}

// Cancel perspective interpolation to keep strokes in screen pixels on GLSL ES.
fn stroke_pixel_at_vertex(pixel: vec2<f32>, clip_w: f32) -> vec2<f32> {
    return pixel * clip_w;
}

fn stroke_pixel_at_fragment(pixel: vec2<f32>, inverse_w: f32) -> vec2<f32> {
    return pixel * inverse_w;
}
