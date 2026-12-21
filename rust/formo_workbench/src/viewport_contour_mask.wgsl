// Rasterize the nearest group owner at each pixel. Owners not selected write
// zero while still occluding groups behind them.
@group(3) @binding(0) var contour_selection: texture_2d<u32>;

struct ContourOwner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) surface: vec2<f32>,
    @location(2) @interpolate(flat) owner: u32,
    @location(3) @interpolate(flat) side: f32,
};

fn contour_owner(vertex: Vertex, instance: u32) -> ContourOwner {
    let p = preview_vertex(vertex, instance);
    let id = u32(max(0.0, vertex.object_id));
    let byte = id >> 3u;
    let size = textureDimensions(contour_selection);
    var owner = 0u;
    if id > 0u && byte / size.x < size.y {
        let pixel = vec2<i32>(i32(byte % size.x), i32(byte / size.x));
        if (textureLoad(contour_selection, pixel, 0).r & (1u << (id & 7u))) != 0u {
            owner = id;
        }
    }
    let clip = face_clip(preview_clip(camera.transform, p), (vertex.face_flags & 2u) != 0u, owner != 0u);
    return ContourOwner(clip, vertex.uv,
        vec2<f32>(vertex.opacity, p.shading), owner, vertex.side);
}

@vertex fn vs_contour_owner(vertex: Vertex, @builtin(instance_index) instance: u32) -> ContourOwner {
    return contour_owner(vertex, instance);
}

@vertex fn vs_contour_owner_shared(vertex: Vertex, instance: FaceInstance) -> ContourOwner {
    var owned = vertex;
    owned.point = select(owned.point, owned.point + instance.translation,
                         instance.translation != vec3<f32>(0.0));
    owned.object_id = instance.object_id;
    return contour_owner(owned, instance.copy_step);
}

@vertex fn vs_contour_wire(vertex: Vertex, @builtin(instance_index) instance: u32) -> ContourOwner {
    var result = contour_owner(vertex, instance);
    result.position.z -= result.position.w * 0.000003;
    return result;
}

fn owner_color(owner: u32) -> vec4<f32> {
    let bytes = vec3<u32>(owner, owner >> 8u, owner >> 16u) & vec3<u32>(255u);
    return vec4<f32>(vec3<f32>(bytes) / 255.0, 1.0);
}

@fragment fn fs_contour_owner(fragment: ContourOwner,
                              @builtin(front_facing) facing: bool) -> @location(0) vec4<f32> {
    let front = facing != (fragment.surface.y < 0.0);
    let side = fragment.side;
    let material_alpha = fragment.surface.x * textureSample(surface_texture, surface_sampler, fragment.uv).a;
    if (side == 2.0 && !front) || (side == 3.0 && front) ||
       (camera.flags.w > 0.5 && (front || side >= 0.5) && material_alpha < 0.004) {
        discard;
    }
    return owner_color(fragment.owner);
}

@fragment fn fs_contour_wire(fragment: ContourOwner) -> @location(0) vec4<f32> {
    return owner_color(fragment.owner);
}
