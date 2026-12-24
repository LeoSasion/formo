@group(0) @binding(1) var<storage, read> preview_members: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> placements: array<PlacedObject>;

@group(0) @binding(3) var<storage, read> line_intervals: array<vec4<f32>>;

fn line_record(index: u32) -> vec4<f32> {
    return line_intervals[index];
}

fn preview_record(index: u32) -> vec4<u32> {
    return preview_members[index];
}

fn placement_id(index: u32) -> u32 {
    return placements[index].id.x;
}

fn placement(index: u32) -> PlacedObject {
    return placements[index];
}

fn stroke_pixel_at_vertex(pixel: vec2<f32>, clip_w: f32) -> vec2<f32> {
    return pixel;
}

fn stroke_pixel_at_fragment(pixel: vec2<f32>, inverse_w: f32) -> vec2<f32> {
    return pixel;
}
