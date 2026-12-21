struct Camera {
    transform: mat4x4<f32>,
    selection: vec4<f32>,
    grid_fade: vec4<f32>,
    eye_and_fog_start: vec4<f32>,
    forward_and_fog_end: vec4<f32>,
    fog: vec4<f32>,
    background: vec4<f32>,
    sky: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    front: vec4<f32>,
    back: vec4<f32>,
    edge: vec4<f32>,
    flags: vec4<f32>,
    light_transform: mat4x4<f32>,
    light: vec4<f32>,
    edge_view: vec4<f32>,
    edge_style: vec4<f32>,
    edge_depth: vec4<f32>,
    edge_marker: vec4<f32>,
    plane_to_clip: mat4x4<f32>,
    preview_transform: mat4x4<f32>,
    preview_normal: mat4x4<f32>,
    preview_state: vec4<u32>,
    placement_count: vec4<u32>,
    shadow_ground: vec4<f32>,
    texture_u: vec4<f32>,
    texture_v: vec4<f32>,
    texture_position: vec4<f32>,
    model_selection: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var surface_texture: texture_2d<f32>;
@group(1) @binding(1) var surface_sampler: sampler;
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;

struct Vertex {
    @location(0) point: vec3<f32>,
    @location(1) color_and_shade: vec4<f32>,
    @location(2) object_id: f32,
    @location(3) uv: vec2<f32>,
    @location(4) opacity: f32,
    @location(5) face_flags: u32,
    @location(6) side: f32,
};

struct Fragment {
    @builtin(position) position: vec4<f32>,
    @location(0) rgb: vec3<f32>,
    @location(1) world: vec3<f32>,
    // Line-grid flags and face sides are discrete per primitive. Perspective
    // interpolation can turn 3.0 into 2.9999998 and let the back draw win.
    @location(2) @interpolate(flat) grid: f32,
    @location(3) uv: vec2<f32>,
    @location(4) surface: vec4<f32>,
    @location(5) moved: f32,
};

fn selected(object_id: f32) -> bool {
    return object_id > 0.0 && object_id == camera.selection.x;
}

fn selection_ink(fallback: vec3<f32>) -> vec3<f32> {
    return select(fallback, camera.model_selection.rgb, camera.model_selection.w > 0.5);
}

struct PlacedObject {
    id: vec4<u32>,
    matrix: mat4x4<f32>,
    normal: mat4x4<f32>,
};

fn placement_slot(id: f32) -> u32 {
    var low = 0u;
    var high = camera.placement_count.x;
    if id > 0.0 {
        while low < high {
            let mid = low + (high - low) / 2u;
            let probe = placement_id(mid);
            if probe == u32(id) { return mid; }
            if probe < u32(id) { low = mid + 1u; } else { high = mid; }
        }
    }
    return camera.placement_count.x;
}

fn point_less(a: vec3<u32>, b: vec3<u32>) -> bool {
    return a.x < b.x || (a.x == b.x && (a.y < b.y || (a.y == b.y && a.z < b.z)));
}

fn preview_owner(id: f32) -> u32 {
    if id <= 0.0 || camera.preview_state.w == 0u {
        return 2u;
    }
    let single = camera.preview_state.x;
    if single != 0u {
        let selected_kind = 1u + 2u * (single >> 31u);
        return select(2u, selected_kind, u32(id) == (single & 0x7fffffffu));
    }
    return preview_record(u32(id)).x;
}

fn preview_moves(owner: u32, p: vec3<f32>) -> bool {
    if owner != 0u || camera.preview_state.z == 0u { return (owner & 1u) == 1u; }
    let key = bitcast<vec3<u32>>(select(p, vec3<f32>(0.0), p == vec3<f32>(0.0)));
    var low = camera.preview_state.y;
    var high = low + camera.preview_state.z;
    while low < high {
        let middle = low + (high - low) / 2u;
        let probe = preview_record(middle).xyz;
        if all(probe == key) { return true; }
        if point_less(probe, key) { low = middle + 1u; }
        else { high = middle; }
    }
    return false;
}
fn preview_point(point: vec3<f32>, affected: bool) -> vec3<f32> {
    if affected { return (camera.preview_transform * vec4<f32>(point, 1.0)).xyz; }
    return point;
}

struct PreviewVertex {
    world: vec3<f32>,
    hidden: bool,
    shading: f32,
};

fn preview_vertex(vertex: Vertex, instance: u32) -> PreviewVertex {
    let owner = preview_owner(vertex.object_id);
    let copy = camera.preview_state.w == 2u;
    var point = vertex.point;
    let slot = placement_slot(vertex.object_id);
    let placed = slot < camera.placement_count.x;
    var winding = 1.0;
    if placed {
        let pose = placement(slot);
        point = (pose.matrix * vec4<f32>(point, 1.0)).xyz;
        winding = pose.normal[3][3];
    }
    let moving = (!copy || instance == 1u) && preview_moves(owner, point);
    let hidden = copy && instance == 1u && (owner & 1u) == 0u;
    let mirrored_instance = owner == 3u && camera.preview_normal[3][3] < 0.0;
    let shading = select(0.0, winding * select(1.0, -1.0, mirrored_instance && moving), placed || moving);
    return PreviewVertex(preview_point(point, moving), hidden, shading);
}

fn preview_clip(matrix: mat4x4<f32>, vertex: PreviewVertex) -> vec4<f32> {
    return select(matrix * vec4<f32>(vertex.world, 1.0), vec4<f32>(2.0, 2.0, 2.0, 1.0), vertex.hidden);
}

// Resolve coincident opaque surfaces before tinting. An editable plane wins
// against its host, then the active face or preview copy wins a tie.
// Four depth24 steps per layer stay below the separate edge bias.
fn face_clip(clip: vec4<f32>, editable: bool, priority: bool) -> vec4<f32> {
    let layer = select(select(0.0, 1.0, editable), 2.0, priority);
    let bias = layer * (4.0 / 16777216.0);
    return vec4<f32>(clip.xy, clip.z - min(max(clip.z, 0.0), max(clip.w, 0.0) * bias), clip.w);
}

fn face_vertex(vertex: Vertex, instance: u32) -> Fragment {
    let preview = preview_vertex(vertex, instance);
    let highlight = selected(vertex.object_id);
    let surface = vec4<f32>(vertex.color_and_shade.w, vertex.opacity,
                            select(0.0, 1.0, highlight), 1.0 + f32(vertex.face_flags & 1u));
    var uv = vertex.uv;
    if vertex.object_id > 0.0 && vertex.object_id == camera.texture_position.x
        && (vertex.side == 3.0) == (camera.texture_position.y > 0.5) {
        let world = vec4<f32>(preview.world, 1.0);
        uv = vec2<f32>(dot(world, camera.texture_u), 1.0 - dot(world, camera.texture_v));
    }
    let priority = select(highlight, instance == 1u, camera.preview_state.w == 2u);
    let clip = face_clip(preview_clip(camera.transform, preview), (vertex.face_flags & 2u) != 0u, priority);
    return Fragment(clip, vertex.color_and_shade.rgb,
                    preview.world, vertex.side, uv, surface, preview.shading);
}

@vertex fn vs_face(vertex: Vertex, @builtin(instance_index) instance: u32) -> Fragment {
    return face_vertex(vertex, instance);
}

struct FaceInstance {
    @location(7) translation: vec3<f32>,
    @location(8) object_id: f32,
    @location(9) copy_step: u32,
    @location(10) matte: f32,
};

@vertex fn vs_face_shared(vertex: Vertex, instance: FaceInstance) -> Fragment {
    var owned = vertex;
    owned.point = select(owned.point, owned.point + instance.translation,
                         instance.translation != vec3<f32>(0.0));
    owned.object_id = instance.object_id;
    owned.color_and_shade.w = select(owned.color_and_shade.w, instance.matte, instance.matte != 0.0);
    return face_vertex(owned, instance.copy_step);
}

@vertex fn vs_line(vertex: Vertex, @builtin(instance_index) instance: u32) -> Fragment {
    let preview = preview_vertex(vertex, instance);
    var clip = preview_clip(camera.transform, preview);
    // The line belongs to the face it outlines. Nudge its depth by a few
    // depth-buffer values so it survives the different rasterisation rules.
    clip.z -= clip.w * 0.000003;
    let rgb = select(vertex.color_and_shade.rgb, selection_ink(vec3<f32>(0.86, 0.24, 0.05)), selected(vertex.object_id));
    return Fragment(clip, rgb, preview.world, select(0.0, 1.0, vertex.object_id < 0.0),
                    vec2<f32>(0.0), vec4<f32>(0.0), 0.0);
}

@vertex fn vs_backdrop(@builtin(vertex_index) index: u32) -> Fragment {
    let triangle = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let point = triangle[index];
    return Fragment(vec4<f32>(point, 0.999999, 1.0), camera.background.rgb,
                    vec3<f32>(0.0), 0.0, point * 0.5 + 0.5, vec4<f32>(0.0, 0.0, 0.0, 4.0), 0.0);
}

@vertex fn vs_shadow_caster(vertex: Vertex, @builtin(instance_index) instance: u32) -> @builtin(position) vec4<f32> {
    return preview_clip(camera.light_transform, preview_vertex(vertex, instance));
}

@vertex fn vs_shadow_ground(@builtin(vertex_index) i: u32) -> Fragment {
    let uv = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
                                 vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let point = vec3<f32>(mix(camera.shadow_ground.xy, camera.shadow_ground.zw, uv[i]), 0.0);
    return Fragment(camera.transform * vec4<f32>(point, 1.0),
                    vec3<f32>(0.0), point, 0.0, vec2<f32>(0.0),
                    vec4<f32>(0.0, 0.0, 0.0, 3.0), 0.0);
}

fn shadow_visibility(point: vec3<f32>) -> f32 {
    if camera.light.x < 0.5 {
        return 1.0;
    }
    let clip = camera.light_transform * vec4<f32>(point, 1.0);
    let uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || clip.z <= 0.0 || clip.z >= 1.0 {
        return 1.0;
    }
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, clip.z - 0.001);
}

fn fog_strength(point: vec3<f32>) -> f32 {
    let depth = dot(point - camera.eye_and_fog_start.xyz, camera.forward_and_fog_end.xyz);
    let start = camera.eye_and_fog_start.w;
    let end = max(start + 0.001, camera.forward_and_fog_end.w);
    return smoothstep(start, end, depth) * camera.fog.w;
}

fn backdrop(y: f32) -> vec3<f32> {
    if camera.sky.w < 0.5 && camera.ground.w < 0.5 {
        return camera.background.rgb;
    }
    let horizon = clamp(0.5 - camera.forward_and_fog_end.z * 0.60, 0.10, 0.98);
    if y >= horizon {
        return select(camera.background.rgb,
            mix(camera.horizon.rgb, camera.sky.rgb, smoothstep(horizon, 1.0, y)),
            camera.sky.w > 0.5);
    }
    return select(camera.background.rgb,
        mix(camera.ground.rgb, camera.horizon.rgb, smoothstep(0.0, horizon, y)),
        camera.ground.w > 0.5);
}

fn display_color(fragment: Fragment, facing: bool) -> vec4<f32> {
    let front_facing = facing != (fragment.moved < 0.0);
    let sampled = textureSample(surface_texture, surface_sampler, fragment.uv);
    let unlit_source = fragment.surface.x < 0.0;
    var shade = abs(fragment.surface.x);
    var rgb = fragment.rgb;
    if camera.preview_state.w != 0u || camera.placement_count.x != 0u {
        let normal = cross(dpdx(fragment.world), dpdy(fragment.world));
        let len = length(normal);
        if fragment.moved != 0.0 && len > 0.0 {
            let light = normalize(vec3<f32>(0.35, 0.25, 1.0));
            shade = 0.62 + 0.38 * abs(dot(normal / len, light));
            if !unlit_source {
                let old_shade = max(1.0, round(fragment.surface.x * 32.0));
                rgb = round(fragment.rgb * (round(shade * 32.0) / old_shade) * 64.0) / 64.0;
            }
        }
    }
    if unlit_source {
        let lit = min(rgb * (round(shade * 32.0) / 32.0), vec3<f32>(1.0));
        rgb = round(lit * 64.0) / 64.0;
    }
    if fragment.surface.w > 3.5 {
        return vec4<f32>(backdrop(fragment.uv.y), 1.0);
    }
    if fragment.surface.w > 2.5 {
        let shade = 1.0 - shadow_visibility(fragment.world);
        let amount = shade * (1.0 - camera.light.y) * (1.0 - fog_strength(fragment.world));
        if amount < 0.004 {
            discard;
        }
        return vec4<f32>(vec3<f32>(0.0), amount);
    }
    if fragment.surface.w > 0.5 {
        let monochrome = camera.selection.y > 0.5 || camera.flags.x > 2.5;
        let hidden_line = camera.flags.x > 1.5 && camera.flags.x < 2.5;
        let tint = selection_ink(vec3<f32>(0.97, 0.64, 0.33));
        // Face vertices use the line-grid varying for their constant side policy:
        // 0 = style back, 1 = two-sided paint, 2/3 = separate front/back draws.
        let side = fragment.grid;
        // A reference photo is independent of face style, lighting and tint.
        if side > 3.5 {
            return vec4<f32>(sampled.rgb, sampled.a * fragment.surface.y);
        }
        if (side == 2.0 && !front_facing) || (side == 3.0 && front_facing) {
            discard;
        }
        let style_back = !front_facing && side < 0.5;
        let neutral = select(camera.back.rgb, camera.front.rgb, front_facing);
        let textured = sampled.rgb * (round(shade * 32.0) / 32.0);
        let shaded = select(rgb, textured, fragment.surface.w > 1.5 && camera.flags.x < 0.5);
        let material = select(shaded, camera.back.rgb * shade, style_back);
        let base = select(select(material, neutral, monochrome), camera.front.rgb, hidden_line);
        var alpha = select(1.0, fragment.surface.y * sampled.a, camera.flags.w > 0.5 && !style_back);
        if camera.flags.y > 0.5 {
            alpha *= camera.flags.z;
        }
        if alpha < 0.004 {
            discard;
        }
        let lighting = select(mix(camera.light.y, 1.0, shadow_visibility(fragment.world)), 1.0, hidden_line);
        let illuminated = base * lighting;
        let fogged = mix(illuminated, camera.fog.rgb, fog_strength(fragment.world));
        return vec4<f32>(mix(fogged, tint, fragment.surface.z * 0.23), alpha);
    }
    if fragment.grid > 0.5 {
        let distance_to_eye = distance(fragment.world.xy, camera.grid_fade.xy);
        let fade = smoothstep(camera.grid_fade.z, camera.grid_fade.w, distance_to_eye);
        return vec4<f32>(fragment.rgb, (1.0 - fade) * (1.0 - fog_strength(fragment.world)));
    }
    return vec4<f32>(mix(fragment.rgb, camera.fog.rgb, fog_strength(fragment.world)), 1.0);
}

@fragment fn fs_gamma(fragment: Fragment, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    return display_color(fragment, front_facing);
}

fn linear_color(color: vec4<f32>) -> vec4<f32> {
    let rgb = color.rgb;
    let color_linear = select(rgb / 12.92, pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)), rgb > vec3<f32>(0.04045));
    return vec4<f32>(color_linear, color.a);
}

@fragment fn fs_linear(fragment: Fragment, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    return linear_color(display_color(fragment, front_facing));
}

@vertex fn vs_backdrop_solid(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let triangle = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    return vec4<f32>(triangle[index], 0.999999, 1.0);
}

@fragment fn fs_backdrop_solid_gamma() -> @location(0) vec4<f32> {
    return vec4<f32>(camera.background.rgb, 1.0);
}

@fragment fn fs_backdrop_solid_linear() -> @location(0) vec4<f32> {
    return linear_color(vec4<f32>(camera.background.rgb, 1.0));
}
