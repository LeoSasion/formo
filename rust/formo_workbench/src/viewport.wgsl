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
    workspace_wire: vec4<f32>,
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
    @location(6) @interpolate(flat) cell_origin: vec2<i32>,
};

fn selected(object_id: f32) -> bool {
    if object_id <= 0.0 { return false; }
    if camera.placement_count.y == 0u { return object_id == camera.selection.x; }
    // Closed groups have no loose face indices. Their placement flag
    // selects every visible child, even when the face ordinal is zero.
    return camera.placement_count.z != 0u && preview_record(u32(object_id)).z != 0u;
}

fn selected_part(object_id: f32, index: u32, edge: bool) -> bool {
    let split = camera.placement_count.y;
    if split == 0u || object_id <= 0.0 { return false; }
    let row = index / 128u;
    var range = vec2<u32>(0u, split);
    if camera.placement_count.z != 0u {
        let mask = preview_record(u32(object_id));
        if mask.z != 0u { return true; }
        range = mask.xy;
        if range.y == 0u { return false; }
    } else if object_id != camera.selection.x { return false; }
    if !edge && row >= range.y { return false; }
    let bits = preview_record(row + select(range.x, split, edge))[(index / 32u) % 4u];
    return (bits & (1u << (index % 32u))) != 0u;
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
    let face = (vertex.face_flags >> 2u) & 0x1ffffu;
    let wash = f32(vertex.face_flags >> 24u) / 255.0;
    if vertex.side > 4.5 {
        // A cap never uses surface lighting or a world-space texture. Send
        // its ground through the same interpolator after projection.
        let packed = u32(max(-vertex.color_and_shade.w - 1.0, 0.0));
        let ground = select(vec3<f32>(0.83,0.84,0.85), unpack4x8unorm(packed).rgb, vertex.color_and_shade.w < 0.0);
        // Double joints carry the two half widths through the unused
        // lighting and opacity slots of opaque caps.
        let gaps = vec2<f32>(f32(vertex.face_flags & 4095u),
            f32((vertex.face_flags >> 12u) & 4095u)) / 8190.0;
        let params = select(vec2<f32>(-1.0, 1.0), gaps, vertex.side > 17.5);
        let lattice = vec2<u32>(vertex.face_flags, u32(vertex.opacity) - 1u);
        let origin = (vec2<i32>(lattice << vec2<u32>(8u)) >> vec2<u32>(8u)) * 180;
        return Fragment(preview_clip(camera.transform, preview), vertex.color_and_shade.rgb,
            ground, vertex.side, vertex.uv, vec4<f32>(params,-wash,1.0),
            select(0.0,vertex.opacity,vertex.side == 51.0*32.0 || (u32(vertex.side) & 31u) >= 22u || (u32(vertex.side) >> 21u) != 0u), origin);
    }
    let highlight = selected(vertex.object_id) || (face != 0u && selected_part(vertex.object_id, face - 1u, false));
    let surface = vec4<f32>(vertex.color_and_shade.w, vertex.opacity,
                            select(-wash, 1.0, highlight), 1.0 + f32(vertex.face_flags & 1u));
    var uv = vertex.uv;
    if vertex.object_id > 0.0 && vertex.object_id == camera.texture_position.x
        && (camera.texture_position.z == 0.0 || face == u32(camera.texture_position.z))
        && (vertex.side == 3.0) == (camera.texture_position.y > 0.5) {
        let world = vec4<f32>(preview.world, 1.0);
        uv = vec2<f32>(dot(world, camera.texture_u), 1.0 - dot(world, camera.texture_v));
    }
    let priority = select(highlight, instance == 1u, camera.preview_state.w == 2u);
    let clip = face_clip(preview_clip(camera.transform, preview), (vertex.face_flags & 2u) != 0u, priority);
    // DEFAULT_FRONT occupies bit 19, above the face ordinal. The scale is
    // zero for captures, light workspaces and explicit front styles.
    let soften = (vertex.face_flags & 0x80000u) != 0u && camera.front.w > 0.0;
    let rgb = vertex.color_and_shade.rgb * select(1.0, camera.front.w, soften);
    return Fragment(clip, rgb,
                    preview.world, vertex.side, uv, surface, preview.shading, vec2<i32>(0));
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
    var rgb = select(vertex.color_and_shade.rgb, selection_ink(vec3<f32>(0.86, 0.24, 0.05)), selected(vertex.object_id));
    // Only ground_grid uses negative owner IDs. Leave world axes, dimensions
    // and layer-specific technical lines alone when changing themes.
    if vertex.object_id < 0.0 && camera.workspace_wire.w > 0.5 {
        let grid_value = select(0.139, 0.184, vertex.color_and_shade.r < 0.89);
        rgb = vec3<f32>(grid_value, grid_value + 0.011, grid_value + 0.025);
    }
    return Fragment(clip, rgb, preview.world, select(0.0, 1.0, vertex.object_id < 0.0),
                    vec2<f32>(0.0), vec4<f32>(0.0), 0.0, vec2<i32>(0));
}

@vertex fn vs_backdrop(@builtin(vertex_index) index: u32) -> Fragment {
    let triangle = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let point = triangle[index];
    return Fragment(vec4<f32>(point, 0.999999, 1.0), camera.background.rgb,
                    vec3<f32>(0.0), 0.0, point * 0.5 + 0.5, vec4<f32>(0.0, 0.0, 0.0, 4.0), 0.0, vec2<i32>(0));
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
                    vec4<f32>(0.0, 0.0, 0.0, 3.0), 0.0, vec2<i32>(0));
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

// Signed pixel distance to the nearest internal joint across an English
// wall. A stretcher occupies one width at an end. Headers fill the middle.
fn bond_depth(t: f32, first: f32, last: f32, n: f32, ratio: f32,
              half_gap: f32, interval: f32) -> vec2<f32> {
    let heads = (n - first - last) * 0.5;
    let depth = first + last + heads * ratio;
    let pixel = interval * depth;
    let lo = 1.0 - first;
    let hi = heads - 1.0 + last;
    if hi < lo { return vec2<f32>(10000.0, depth); }
    let seam = first + clamp(round((t * depth - first) / ratio),lo,hi) * ratio;
    return vec2<f32>((abs(t * depth - seam) - half_gap) / pixel, depth);
}

// 22/23 English face, 24/25 cross bond face, 26/27 plan, 28/29 upright.
// Input X is in stretcher repeats or fitted wall fractions. The independent
// header origin keeps non-modular bricks aligned between adjacent triangles.
fn english_joints(cell: vec2<f32>, interval: vec2<f32>, descriptor: u32,
                  ratio: f32, gaps: vec2<f32>) -> vec4<f32> {
    let code = descriptor & 31u;
    let n = f32((descriptor >> 5u) & 7u) + 1.0;
    let odd = n - 2.0 * floor(n * 0.5);
    let phase = f32(descriptor >> 8u) / 65536.0;
    let plan = code == 26u || code == 27u;
    let cross_bond = code == 24u || code == 25u;
    let rows = select(2.0,4.0,cross_bond);
    let y = cell.y * rows;
    let k = floor(y);
    let alternate = fract(k * 0.5) > 0.25;
    let first = select(odd,1.0 - odd,alternate);
    var pitch = interval * vec2<f32>(1.0,rows);
    var dy = (abs(y-round(y))-gaps.y)/pitch.y;
    if code >= 28u {
        let d = bond_depth(cell.x,first,select(0.0,1.0,alternate),n,ratio,gaps.x,interval.x);
        return vec4<f32>(d.x,dy,interval.x*d.y,pitch.y);
    }
    var stretcher = first > 0.5;
    if plan {
        let d = bond_depth(cell.y,odd,0.0,n,ratio,gaps.x,interval.y);
        dy = d.x;
        pitch.y = interval.y*d.y;
        stretcher = odd > 0.5 && cell.y*d.y < 1.0;
    }
    let shift = select(0.0,0.5,cross_bond && fract(k*0.25) >= 0.5);
    let x = select(cell.x*ratio + phase - 0.5,cell.x - shift,stretcher);
    pitch.x *= select(ratio,1.0,stretcher);
    let dx = (abs(x-round(x))-select(gaps.x,gaps.x/ratio,stretcher))/pitch.x;
    return vec4<f32>(dx,dy,pitch);
}

// All paper motifs are in whole repeats. Evaluate at most the adjacent
// stroke per family, independent of zoom, face size and the number of tiles.
fn paper_line(t: f32, w: f32) -> f32 {
    let d = abs(fract(t + 0.5) - 0.5) / w;
    return (1.0 - smoothstep(0.2, 1.2, d)) * (1.0 - smoothstep(0.25, 0.5, w));
}

fn paper_dash(t: f32, w: f32, size: f32) -> f32 {
    let d = abs(fract(t + 0.5 - size * 0.5) - 0.5) - size * 0.5;
    return 1.0 - smoothstep(-0.5 * w, 0.5 * w, d);
}

fn paper_ink(style: u32, cell: vec2<f32>, interval: vec2<f32>) -> f32 {
    let x = fract(cell.x);
    let y = fract(cell.y);
    let u = interval.x;
    let v = interval.y;
    let a = paper_line(y, v);
    let b = paper_line(x, u);
    switch style {
        case 1u: { // Steel
            return max(a, paper_line(y - 0.25, v));
        }
        case 2u: { // Aluminium
            return max(a, paper_line(y - 0.25, v) * paper_dash(x, u, 0.625));
        }
        case 3u: { // Bronze
            let dash = max(paper_dash(x, u, 2.0 / 3.0), paper_line(x - 2.5 / 3.0, u));
            return max(a, paper_line(y - 0.5, v) * dash);
        }
        case 4u: { // Lead
            return max(max(a, b), max(paper_line(y - 0.175, v), paper_line(x + 0.175, u)));
        }
        case 5u: { // Glass. The short strokes shift by 2 mm in each row.
            let row = y * 11.0 - 0.5 / 2.4;
            let t = x - floor(row + 0.5) * (2.0 / 5.5);
            return max(paper_line(y * 11.0, v * 11.0) * paper_dash(x, u, 4.0 / 5.5),
                       paper_line(row, v * 11.0) * paper_dash(t, u, 1.5 / 5.5));
        }
        case 6u: { // Plastic
            let dash = paper_line(y - 1.6 / 3.0, v) * paper_dash(x, u, 0.5);
            return max(max(a, paper_line(y - 0.5 / 3.0, v)), dash);
        }
        case 7u: { // Expanded metal
            return max(paper_line(x + y, u + v), paper_line(x - y, u + v));
        }
        case 8u: { // Fire brick
            return max(paper_line(2.0 * y, 2.0 * v), b * paper_dash(y, v, 0.5));
        }
        case 9u: { // Tile
            return max(max(a, b), max(paper_line(y - 1.0/12.0, v), paper_line(x + 1.0/12.0, u)));
        }
        case 10u: { // Rigid insulation
            return max(max(a,b), max(paper_line(x+y,u+v), paper_line(x-y,u+v)));
        }
        case 11u: { // Basket-weave parquet
            let border = max(paper_line(x*2.0,u*2.0), paper_line(y*2.0,v*2.0));
            let strips = select(paper_line(x*6.0,u*6.0), paper_line(y*6.0,v*6.0),
                                (x < 0.5) == (y < 0.5));
            return max(border, strips);
        }
        case 12u: { // Regular hexagons with horizontal sides
            let row = floor(2.0*y);
            let t = x - row * 0.5;
            let shift = fract(2.0*y) / 6.0;
            let slant = max(paper_line(t+shift,u+v/3.0),paper_line(t-1.0/3.0-shift,u+v/3.0));
            let edge = paper_dash(x - floor(2.0*y+0.5)*0.5, u, 1.0/3.0);
            return max(slant, paper_line(2.0*y,2.0*v)*edge);
        }
        case 13u: { // Crops
            return b * paper_dash(y, v, 0.8 / 2.2);
        }
        case 14u: { // Water
            let row = y*2.0;
            let short_row = row - 0.45/1.4;
            return max(paper_line(row,2.0*v)*paper_dash(x-floor(row+0.5)*0.5,u,2.0/3.6),
                       paper_line(short_row,2.0*v)*paper_dash(x-floor(short_row+0.5)*0.5-2.2/3.6,u,0.8/3.6));
        }
        case 15u: { // Earth
            let row = y*3.0;
            let t = x - floor(row-0.15+0.5)/3.0;
            let group = max(paper_line(row,3.0*v),max(paper_line(row-0.15,3.0*v),paper_line(row-0.3,3.0*v)));
            return group * paper_dash(t,u,2.0/3.0);
        }
        case 16u: { // Clay
            let row = y*2.0;
            return max(paper_line(row,v*2.0)*paper_dash(x-floor(row+0.5)*0.5,u,2.0/2.6),
                       paper_line(row-0.5,v*2.0)*paper_line(x-floor(row)*0.5-2.3/2.6,u));
        }
        case 17u: { // Waterproofing
            let row = y*23.0;
            let t = x - floor(row+0.5)*0.8/2.3;
            return paper_line(row,v*23.0)*max(paper_dash(t,u,1.5/2.3),paper_line(t-1.9/2.3,u));
        }
        case 18u: { // Plywood
            let row = y*35.0-0.25;
            return max(paper_line(y*70.0,v*70.0),
                       paper_line(row,v*35.0)*paper_dash(x-floor(row+0.5)*1.7/3.5,u,2.5/3.5));
        }
        default: { // Cross-laminated timber
            let row = y*11.0;
            let grain = paper_line(row-0.75,v*11.0)*paper_dash(x*3.0-floor(row-0.25)*0.8/2.2,u*3.0,1.6/2.2);
            let end = paper_line(x*11.0,u*11.0)*paper_dash(row,v*11.0,0.5);
            return max(paper_line(row*2.0,v*22.0),max(grain,end));
        }
    }
}

// Low word of (i * k) >> 13, including the bits above bit 31.
// The paper hatch uses signed lattice indices and full precision products.
fn pore_shift(i: u32, k: u32) -> u32 {
    return i * (k >> 13u) + bitcast<u32>(bitcast<i32>(i) >> 13u) * (k & 8191u)
        + (((i & 8191u) * (k & 8191u)) >> 13u);
}

fn pore_sample(ij: vec2<i32>, n: u32) -> f32 {
    let i = bitcast<u32>(ij.x);
    let j = bitcast<u32>(ij.y);
    let salt = n * 83492791u;
    let seed = (i * 73856093u) ^ (j * 19349663u) ^ salt;
    let high = pore_shift(i,73856093u) ^ pore_shift(j,19349663u) ^ pore_shift(n,83492791u);
    let h = (seed ^ high) * 1274126177u;
    return f32((h ^ (h >> 16u)) & 16777215u) / 16777216.0;
}

// Distance to a finite stroke in pixel units, for line and polygon motifs.
fn mark_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, fw: vec2<f32>) -> f32 {
    let ab = (b-a)/fw;
    let q = (p-a)/fw;
    return length(q - ab*clamp(dot(q,ab)/max(dot(ab,ab),1e-12),0.0,1.0));
}

fn mark_ring(q: vec2<f32>, r: f32, fw: vec2<f32>) -> f32 {
    let size = length(q);
    let width = dot(abs(q), fw) / max(size, 1e-7);
    return abs(size-r)/max(width,1e-7);
}

fn mark_direction(a: f32) -> vec2<f32> {
    return vec2<f32>(cos(a),sin(a));
}

fn mark_pair(ij: vec2<i32>, n: u32) -> vec2<f32> {
    return vec2<f32>(pore_sample(ij,n),pore_sample(ij,n+1u));
}

fn mark_stroke(distance: f32) -> f32 {
    return 1.0-smoothstep(0.2,1.2,distance);
}

// Adjacent blocks must compute the same jittered corners. Rock adds one
// diagonal per cell. No generated strokes acquire a selectable edge.
fn stone_ink(rock: bool, p: vec2<f32>, fw: vec2<f32>, origin: vec2<i32>) -> f32 {
    let start = vec2<i32>(floor(p-0.5));
    let salt = select(9u,13u,rock);
    let width = select(0.45,0.5,rock);
    var d = 1e6;
    for (var j=0; j<4; j++) {
        let base = start + vec2<i32>(j%2,j/2);
        let ij = base + origin;
        let q = p - vec2<f32>(base);
        let a = width*(mark_pair(ij,salt)-0.5);
        let b = vec2<f32>(1.0,0.0)+width*(mark_pair(ij+vec2<i32>(1,0),salt)-0.5);
        let c = vec2<f32>(1.0)+width*(mark_pair(ij+vec2<i32>(1),salt)-0.5);
        let e = vec2<f32>(0.0,1.0)+width*(mark_pair(ij+vec2<i32>(0,1),salt)-0.5);
        d = min(d,min(mark_segment(q,a,b,fw),mark_segment(q,b,c,fw)));
        d = min(d,min(mark_segment(q,e,c,fw),mark_segment(q,e,a,fw)));
        if rock {
            let flip = pore_sample(ij,15u) < 0.5;
            d = min(d,mark_segment(q,select(b,a,flip),select(e,c,flip),fw));
        }
    }
    return mark_stroke(d);
}

fn rubble_ink(cobble: bool, pos: vec2<f32>, fw: vec2<f32>, origin: vec2<i32>) -> f32 {
    // The rubble course is 0.62 cell high. Y is already in courses.
    let row = i32(floor(pos.y));
    let p = pos-vec2<f32>(select(f32(row & 1)*0.5,0.0,cobble),0.0);
    let ij = vec2<i32>(floor(p))+origin;
    let q = fract(p)-0.5;
    var center = vec2<f32>(0.0);
    var count = 6 + i32(2.0*pore_sample(ij,11u));
    var spin = 3.14159265*pore_sample(ij,12u);
    if cobble {
        center = 0.3*(mark_pair(ij,16u)-0.5);
        count = 8;
        spin = 0.0;
    }
    var d = 1e6;
    var previous = vec2<f32>(0.0);
    for (var k=0; k<=count; k++) {
        let j = u32(k%count);
        let dir = mark_direction(spin+6.2831853*f32(j)/f32(count));
        var r = vec2<f32>(0.42,0.40)*(0.78+0.22*vec2<f32>(pore_sample(ij,20u+j),pore_sample(ij,40u+j)));
        if cobble {
            r = 0.36*(0.85+0.15*vec2<f32>(pore_sample(ij,60u+j),pore_sample(ij,70u+j)));
        }
        let point = r * dir + center;
        if k>0 { d = min(d,mark_segment(q,previous,point,fw)); }
        previous = point;
    }
    return mark_stroke(d);
}

// A mark can extend into the adjacent cell. The farthest blade spans
// 0.45 cell. Inspect the nearest four cells, even at a triangle boundary.
fn aggregate_ink(kind: u32, p: vec2<f32>, fw: vec2<f32>, origin: vec2<i32>) -> f32 {
    let start = vec2<i32>(floor(p-0.5));
    var d = 1e6;
    for (var k=0; k<4; k++) {
        let base = start + vec2<i32>(k%2,k/2);
        let ij = base+origin;
        let q = p-vec2<f32>(base);
        let seed = pore_sample(ij,3u);
        let delta = q-mark_pair(ij,1u);
        let dot_distance = length(delta/fw);
        if kind <= 22u {
            d = min(d,min(dot_distance,length((q-mark_pair(ij,4u))/fw)));
            if pore_sample(ij,6u)<0.5 {
                let r = 0.22+0.14*pore_sample(ij,7u);
                let a = 6.2831853*pore_sample(ij,8u);
                let v = q-0.5;
                let v0 = r*mark_direction(a);
                let v1 = r*mark_direction(a+2.0944);
                let v2 = r*mark_direction(a+4.1888);
                d = min(d,mark_segment(v,v0,v1,fw));
                d = min(d,min(mark_segment(v,v1,v2,fw),mark_segment(v,v2,v0,fw)));
            }
        } else if kind <= 24u {
            d = min(d,dot_distance);
            if seed<0.5 { d = min(d,length((q-mark_pair(ij,4u))/fw)); }
        } else if kind == 25u {
            d = min(d,mark_ring(delta,0.16+0.14*seed,fw));
        } else if kind <= 27u {
            if seed<0.6 { d = min(d,dot_distance); }
        } else if kind == 28u {
            d = min(d,dot_distance);
            if seed<0.12 { d = min(d,mark_ring(delta,0.22,fw)); }
        } else if kind == 33u {
            for (var j=0u; j<2u; j++) {
                let v = 0.3*mark_direction(pore_sample(ij,10u+j)*3.14159265);
                let c = vec2<f32>(pore_sample(ij,20u+j),pore_sample(ij,30u+j));
                d = min(d,mark_segment(q-c,-v,v,fw));
            }
        } else if kind == 34u {
            if seed<0.8 {
                for (var j=0u; j<4u; j++) {
                    let v = 0.18*mark_direction(f32(j)*1.57079633+pore_sample(ij,40u+j));
                    d = min(d,mark_ring(delta-v,0.14+0.06*pore_sample(ij,50u+j),fw));
                }
            }
        } else if seed<0.7 {
            for (var j=-1; j<=1; j++) {
                let v = 0.45*mark_direction(f32(j)*0.45-1.57079633);
                d = min(d,mark_segment(delta,vec2<f32>(0.0),v,fw));
            }
        }
    }
    return 1.0-smoothstep(0.4,1.35,d);
}

// Grain rows are sampled near the current pixel. Neighbouring knots bend
// the lines with the same radii and falloff as the drawing library.
fn timber_ink(kind: u32, p: vec2<f32>, fw: vec2<f32>, origin: vec2<i32>) -> f32 {
    if kind==37u {
        let row = i32(floor(p.y));
        let x = p.x/5.0-0.5*f32(row&1);
        let i = i32(floor(x+0.5));
        let ij = vec2<i32>(i,row)+origin/vec2<i32>(5,1);
        let tick = vec2<f32>((x-f32(i))*5.0-pore_sample(ij,91u)+0.5,fract(p.y));
        return max(paper_line(p.y,fw.y),mark_stroke(mark_segment(tick,vec2<f32>(0.0,0.15),vec2<f32>(0.55,0.85),fw)));
    }
    let eyes = kind==40u;
    let splits = kind==39u;
    var d = 1e6;
    if splits {
        let j = i32(floor(p.y));
        for (var k=0; k<2; k++) {
            let i = i32(floor(p.x/12.0-0.5))+k;
            let ij = vec2<i32>(i,j)+origin/vec2<i32>(12,1);
            if pore_sample(ij,88u)<0.05 {
                let width = vec2<f32>(2.0+2.0*pore_sample(ij,90u),0.28);
                let delta = vec2<f32>(p.x-(f32(i)+pore_sample(ij,89u))*12.0,fract(p.y)-0.5);
                d = min(d,mark_ring(delta/width,1.0,fw/width));
            }
        }
    }
    var knots: array<vec3<f32>, 9>;
    var count = 0;
    if !splits {
        let tile = vec2<f32>(18.0,9.0);
        for (var i=0; i<9; i++) {
            let base = vec2<i32>(floor(p/tile))+vec2<i32>(i%3-1,i/3-1);
            let ij = base+origin/vec2<i32>(18,9);
            if pore_sample(ij,81u) >= select(0.35,0.3,eyes) { continue; }
            let q = p - (vec2<f32>(base)+mark_pair(ij,82u))*tile;
            let r = (0.9+0.7*pore_sample(ij,84u))*select(1.0,1.6,eyes);
            if abs(q.x)>6.0*r || abs(q.y)>6.0*r { continue; }
            knots[count] = vec3<f32>(q,r);
            count++;
            if eyes {
                for (var k=0; k<4; k++) {
                    let s = min(1.0,0.3+0.25*f32(k))*r;
                    let t = clamp(q.x/(2.0*s),-1.0,1.0);
                    let radii = vec2<f32>(2.0*s,0.6*s*(1.0-0.35*t*t));
                    d = min(d,mark_ring(q/radii,1.0,fw/radii));
                }
            } else {
                let radii = vec2<f32>(1.6,0.8)*r;
                d = min(d,min(mark_ring(q/radii,1.0,fw/radii),mark_ring(q/radii,0.55,fw/radii)));
            }
        }
    }
    let wave = select(select(1.0,2.5,eyes),2.2,splits);
    let period = select(select(9.0,6.0,eyes),14.0,splits);
    let reach = select(1,5,count>0);
    for (var j=-reach; j<=reach; j++) {
        let k = i32(floor(p.y+0.5))+j;
        let ij = vec2<i32>(k+origin.y,0);
        let y = f32(k)+0.3*(pore_sample(ij,85u)-0.5)-p.y;
        let a = (p.x+f32(origin.x))/period + pore_sample(ij,86u)*6.2831853;
        let amp = wave*(0.15+0.15*pore_sample(ij,87u));
        var height = y + amp*sin(a);
        var slope = amp*cos(a)/period;
        for (var i=0; i<count; i++) {
            let knot = knots[i];
            let q = knot.xy + vec2<f32>(0.0,y);
            if abs(q.y) >= knot.z*4.0 { continue; }
            let variance = 4.84*knot.z*knot.z;
            let push = select(-1.15,1.15,q.y>=0.0)*knot.z*exp(-dot(q,q)/variance);
            height += push;
            slope -= 2.0*q.x*push/variance;
        }
        d = min(d,abs(height)/(fw.y+abs(slope)*fw.x));
    }
    return mark_stroke(d);
}

// The unrotated herringbone staircase repeats over two board lengths.
fn herring_ink(p: vec2<f32>, fw: vec2<f32>, span: f32) -> f32 {
    let x = p.x-floor(p.y+0.5);
    let y = floor(p.x+0.5)-p.y;
    let horizontal = paper_dash((x+1.0)/span,fw.x/span,0.5+1.0/span);
    let vertical = paper_dash((y+1.0)/span-0.5,fw.y/span,0.5+1.0/span);
    return max(horizontal*paper_line(p.y,fw.y),vertical*paper_line(p.x,fw.x));
}

fn band_ink(kind: u32, p: vec2<f32>, fw: vec2<f32>, r: f32) -> f32 {
    if kind==53u {
        return mark_stroke(min(abs(p.x-p.y),abs(1.0-p.x-p.y))/(fw.x+fw.y));
    }
    let x = abs(fract(p.x+0.5)-0.5)*2.0;
    if kind==52u { return mark_stroke(abs(x-p.y)/(2.0*fw.x+fw.y)); }
    // The arcs touch opposite band edges. Their legs meet at the
    // centre of each cup, even when the spacing changes.
    let width = fw*vec2<f32>(2.0*r,1.0);
    if p.y<r { return mark_stroke(mark_ring(vec2<f32>(x*r,p.y-r),r,width)); }
    if p.y>1.0-r { return mark_stroke(mark_ring(vec2<f32>((1.0-x)*r,p.y-1.0+r),r,width)); }
    let span = 1.0-2.0*r;
    return mark_stroke(abs(1.0-r-x*span-p.y)/(2.0*span*fw.x+fw.y));
}

fn pattern_ink(kind: u32, p: vec2<f32>, fw: vec2<f32>, origin: vec2<i32>, ratio: f32) -> f32 {
    if kind<=19u { return paper_ink(kind,p,fw); }
    if kind>=51u { return band_ink(kind,p,fw,ratio-1.0); }
    if kind==49u || kind==50u {
        let span = select(4.0,10.0,kind==50u);
        return herring_ink(p*span,fw*span,span);
    }
    if kind==47u || kind==48u {
        let amp = select(0.35,0.35/1.7,kind==48u);
        let angle = p.x*6.2831853;
        let w = fw.y+abs(cos(angle))*6.2831853*amp*fw.x;
        return paper_line(p.y-0.5-amp*sin(angle),w);
    }
    if kind==46u {
        let row = floor(2.0*p.y);
        let x = fract(p.x-0.5*row)-0.5;
        let y = fract(p.y*2.0)*0.75;
        return mark_stroke(mark_ring(vec2<f32>(x,y),0.5,fw*vec2<f32>(1.0,1.5)));
    }
    if kind==45u {
        let cell = floor(2.0*p);
        let sign = select(-1.0,1.0,fract((cell.x+cell.y)*0.5)>0.0);
        let v = vec2<f32>(0.28,sign*0.28);
        return mark_stroke(mark_segment(fract(2.0*p)-0.5,-v,v,fw*2.0));
    }
    if kind>=41u {
        let row = floor(2.0*p.y+0.5);
        let delta = vec2<f32>(fract(p.x-0.5*row+0.5)-0.5,(2.0*p.y-row)*0.87);
        let width = fw*vec2<f32>(1.0,1.74);
        if kind==43u {
            return mark_stroke(min(mark_ring(delta,0.32,width),length(delta/width)));
        }
        if kind==44u {
            return mark_stroke(min(mark_ring(delta,0.12,width),min(mark_ring(delta,0.24,width),mark_ring(delta,0.36,width))));
        }
        return mark_stroke(mark_ring(delta,0.2,width));
    }
    let fade = 1.0-smoothstep(0.13,0.32,max(fw.x,fw.y));
    if fade==0.0 { return 0.0; }
    if kind>=37u { return fade*timber_ink(kind,p,fw,origin); }
    if kind==29u || kind==30u { return fade*stone_ink(kind==30u,p,fw,origin); }
    if kind==31u || kind==32u { return fade*rubble_ink(kind==32u,p,fw,origin); }
    var ink = fade*aggregate_ink(kind,p,fw,origin);
    // Secondary line families have their own pitch in paper millimetres.
    if kind==21u {
        let pitch = 2.0/2.4*0.70710678;
        let phase = (p.y-p.x+f32(origin.y-origin.x))*pitch;
        ink = max(ink,paper_line(phase,(fw.x+fw.y)*pitch));
    } else if kind==24u {
        let pitch = 1.3/2.0*0.70710678;
        let row = -(p.x+p.y+f32(origin.x+origin.y))*pitch;
        let t = (p.y-p.x+f32(origin.y-origin.x))*pitch-floor(row+0.5)*0.35;
        let w = (fw.x+fw.y)*pitch;
        ink = max(ink,paper_line(row,w)*paper_dash(t,w,0.5));
    } else if kind==26u {
        ink = max(ink,paper_line((p.y+f32(origin.y))*1.8/2.5,fw.y*1.8/2.5));
    } else if kind==36u {
        let row = (p.y+f32(origin.y))*3.2/1.4;
        let t = (p.x+f32(origin.x))*3.2/3.6-floor(row+0.5)*0.5;
        ink = max(ink,paper_line(row,fw.y*3.2/1.4)*paper_dash(t,fw.x*3.2/3.6,2.0/3.6));
    }
    return ink;
}

// Work along the course (up in an upright cut) and across the wall.
// Inspect the four nearest cells since a pore can just cross its lattice edge.
fn aerated_ink(p: vec2<f32>, unit: vec2<f32>, mm: vec2<f32>) -> f32 {
    let fade = 1.0 - smoothstep(2.5,5.0,max(mm.x,mm.y));
    if fade <= 0.0 { return 0.0; }
    let start = vec2<i32>(floor(p / 28.0 - 0.5));
    var distance = 10000.0;
    for (var k = 0; k < 4; k++) {
        let ij = start + vec2<i32>(k % 2,k / 2);
        let center = (vec2<f32>(ij) + 0.15 +
            0.7 * vec2<f32>(pore_sample(ij,7u),pore_sample(ij,11u))) * 28.0;
        let radius = 2.0 + 3.0 * pore_sample(ij,13u);
        let x = fract(center.x / unit.x) * unit.x;
        if min(min(x,unit.x-x),min(center.y,unit.y-center.y)) <= radius { continue; }
        let delta = abs(p-center);
        // Signed distance to the nearest side of a regular octagon.
        let normal = select(vec2<f32>(0.38268343,0.92387953),
            vec2<f32>(0.92387953,0.38268343),delta.x >= delta.y);
        distance = min(distance,abs(dot(normal,delta)-radius*0.92387953)/dot(normal,mm));
    }
    return (1.0-smoothstep(0.2,1.2,distance))*fade;
}

// The wall repeat has already accounted for staggering and fitted depth.
fn brick_cell_ink(pos: vec2<f32>, pitch: vec2<f32>, descriptor: u32,
                  joint: f32, gaps: vec2<f32>) -> f32 {
    let kind = descriptor >> 21u;
    let upright = (descriptor & 31u) >= 20u;
    let cols = f32((descriptor >> 11u) & 31u);
    let rows = f32((descriptor >> 16u) & 31u);
    let uv = fract(pos);
    let brick = 1.0-joint;
    var distance = 10000.0;
    var detail = pitch;
    if upright && kind != 3u {
        // The section crosses vertical webs, stopping at the bed joint.
        if uv.y > brick { return 0.0; }
        let x = uv.x*cols;
        detail.x *= cols;
        if kind == 4u {
            let web = clamp(round(x),1.0,cols-1.0);
            distance = abs(x-web)/detail.x;
        } else {
            distance = abs(fract(x)-0.5)/detail.x;
        }
    } else {
        var start = vec2<f32>(0.5*joint,0.0);
        var span = vec2<f32>(brick,1.0);
        var half_size = select(vec2<f32>(0.30,0.25),vec2<f32>(0.28),kind == 4u);
        if upright {
            start = vec2<f32>(0.0,gaps.y);
            span = vec2<f32>(1.0,brick-gaps.y);
            half_size = vec2<f32>(0.30);
        }
        if any(span <= vec2<f32>(0.0)) { return 0.0; }
        let local = (uv-start)/span;
        if any(local < vec2<f32>(0.0)) || any(local > vec2<f32>(1.0)) { return 0.0; }
        let grid = vec2<f32>(cols,rows);
        detail *= grid/span;
        let sides = (abs(fract(local*grid)-0.5)-half_size)/detail;
        distance = abs(max(sides.x,sides.y));
    }
    // Keep cells lighter than their surrounding joints at small scales.
    let footprint = max(detail.x,detail.y);
    let width = mix(1.2,0.78,smoothstep(0.05,0.16,footprint));
    return (1.0-smoothstep(0.12,width,distance)) *
        (1.0-smoothstep(0.16,0.32,footprint));
}

fn block_ink(cell: vec2<f32>, interval: vec2<f32>, descriptor: u32, pitch: f32) -> f32 {
    let depth = f32((descriptor >> 5u) & 65535u) / 40.0;
    let upright = (descriptor & 31u) >= 20u;
    let unit = vec2<f32>(pitch,depth);
    let uv = select(cell,cell.yx,upright);
    let pixel = select(interval,interval.yx,upright);
    let mm = pixel * unit;
    if (descriptor >> 21u) == 2u {
        return aerated_ink(uv*unit,unit,mm);
    }
    let shell = min(32.0,0.25*depth);
    let across = (shell - min(uv.y,1.0-uv.y)*depth) / mm.y;
    var distance = across;
    if !upright {
        let x = abs(fract(uv.x)-0.5)*pitch;
        if pitch <= 3.0*shell { return 0.0; }
        distance = max(across,max(0.5*shell-x,x+shell-0.5*pitch)/mm.x);
    }
    return (1.0-smoothstep(0.2,1.2,abs(distance))) *
        (1.0-smoothstep(0.1,0.25,max(pixel.x,pixel.y)));
}

// Detail 5/6/7: honeycomb face, plan and upright. Each repeat starts
// with an open half-module, followed by a full stretcher. Only bricks
// receive mortar. Cross the whole opening, including in a thin wall.
fn honeycomb_joints(cell: vec2<f32>, interval: vec2<f32>, detail: u32,
                    ratio: f32, gaps: vec2<f32>) -> vec4<f32> {
    let plan = detail == 6u;
    let upright = detail == 7u;
    let rows = select(2.0, 1.0, plan);
    let y = cell.y * rows;
    let shift = select(floor(y) * 0.5, 0.0, plan);
    // The upright cut probes the course at 0.6 of a header module.
    let x = fract(select(cell.x, 0.6 / (1.5 * ratio), upright) - shift);
    let pitch = interval * vec2<f32>(select(1.5, 1.0, upright), rows);
    let bed = abs(y - round(y));
    if x < 1.0 / 3.0 {
        let u = select(x * 3.0, cell.x, upright);
        let v = select(fract(y), y, plan);
        let span = vec2<f32>(select(3.0 * interval.x, interval.x, upright), pitch.y);
        let diagonal = min(abs(u - v), abs(1.0 - u - v)) / length(span);
        let edge = select(min(u, 1.0 - u) / span.x, 10000.0, upright);
        return vec4<f32>(min(edge, diagonal), select(bed / span.y, 10000.0, plan), span);
    }
    let dist = min(x - 1.0 / 3.0, 1.0 - x) * 1.5;
    let dx = select((dist - gaps.x / ratio) / pitch.x, 10000.0, upright);
    let dy = select((bed - gaps.y) / pitch.y, 10000.0, plan);
    return vec4<f32>(dx, dy, pitch);
}

// 30/31: Flemish and Dutch bonds alternate a stretcher pair and
// a full-depth header within a course. Dutch adds header-only courses.
// Detail 0/1 faces, 2 plan, 3/4 upright.
fn mixed_joints(cell: vec2<f32>, interval: vec2<f32>, descriptor: u32,
                ratio: f32, gaps: vec2<f32>) -> vec4<f32> {
    let detail = (descriptor >> 5u) & 7u;
    let dutch = detail == 1u || detail == 4u;
    let plan = detail == 2u;
    let period = 1.0 + ratio;
    let rows = select(2.0,4.0,dutch && !plan);
    let y = cell.y * rows;
    let k = floor(y);
    let headers = dutch && fract(k*0.5)>0.25;
    let shift = select(fract(k*0.5),fract(floor(k*0.5)*0.5),dutch);
    var pitch = interval * vec2<f32>(period,rows);
    var dy = (abs(y-round(y))-gaps.y)/pitch.y;
    if detail >= 3u {
        // Same 0.6-width probe as the sheet section. A header has no
        // internal vertical joint. Stretchers meet at the wall centre.
        let probe = fract(0.6/period - shift)*period;
        pitch.x = interval.x*2.0;
        let dx = select((abs(cell.x*2.0-1.0)-gaps.x)/pitch.x,10000.0,headers || probe >= ratio);
        return vec4<f32>(dx,dy,pitch);
    }
    let a = fract(cell.x - select(shift,0.0,plan))*period;
    var dist = min(min(a,period-a),abs(a-ratio));
    if plan {
        dy = select((abs(y-1.0)-gaps.x)/pitch.y,10000.0,a>=ratio);
    } else if headers {
        let header = cell.x*period + f32(descriptor >> 8u)/65536.0 - 0.5;
        dist = abs(header-round(header));
    }
    return vec4<f32>((dist-gaps.x)/pitch.x,dy,pitch);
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
        if fragment.grid < 4.5 && fragment.moved != 0.0 && len > 0.0 {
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
        // 0 = style back, negative = same with layer opacity, 1 = two-sided
        // paint, 2/3 = separate front/back draws.
        let side = fragment.grid;
        // Section caps have no model owner. A specified spacing uses the
        // original clipping plane's coordinates. Older files keep pixel hatches.
        if side > 4.5 {
            let p = fragment.position.xy;
            let a = fract((p.x + p.y) / 10.0) < 0.14;
            let b = fract((p.x - p.y) / 10.0) < 0.14;
            let bands = fract(p.y / 9.0) < 0.15;
            let ink = side < 5.5 || select(a || (side > 6.5 && b), bands, side > 7.5);
            var paper = fragment.world;
            var coverage = select(0.0, 1.0, ink);
            if side > 8.5 {
                let interval = max(fwidth(fragment.uv), vec2<f32>(0.000001));
                let distance = abs(fract(fragment.uv + 0.5) - 0.5) / interval;
                let stroke = (1.0 - smoothstep(vec2<f32>(0.2), vec2<f32>(1.2), distance))
                    * (1.0 - smoothstep(vec2<f32>(0.25), vec2<f32>(0.5), interval));
                coverage = select(stroke.x, max(stroke.x,stroke.y), side > 10.5 && side < 11.5);
                // Repeating layer motifs have a whole cell period on both axes.
                // UVs are rebased for each triangle to preserve distant detail.
                if side > 12.5 {
                    let cell = fragment.uv;
                    if (u32(side) & 31u) == 0u {
                        coverage = pattern_ink(u32(side) >> 5u, cell, interval, fragment.cell_origin, fragment.moved);
                    } else if side < 13.5 {
                        let offset = abs(fract(cell.x + 0.5 - 0.175) - 0.5) / interval.x;
                        coverage = max(coverage,(1.0-smoothstep(0.2,1.2,offset)) *
                            (1.0-smoothstep(0.25,0.5,interval.x)));
                    } else if side < 15.5 {
                        let row = floor(cell.y * 2.0 + 0.5);
                        let dx = fract(cell.x - row * 0.5 + 0.5) - 0.5;
                        let dy = (cell.y - row * 0.5) / interval.y;
                        if side < 14.5 {
                            coverage = (1.0-smoothstep(0.2,1.2,abs(dy))) *
                                (1.0-smoothstep(0.25,0.5,interval.y*2.0)) *
                                (1.0-smoothstep(0.333-interval.x*0.5,0.333+interval.x*0.5,abs(dx)));
                        } else {
                            coverage = (1.0-smoothstep(0.4,1.4,length(vec2<f32>(dx/interval.x,dy)))) *
                                (1.0-smoothstep(0.25,0.5,max(interval.x,interval.y*2.0)));
                        }
                    } else if side < 16.5 {
                        let arm = vec2<f32>(1.0)-smoothstep(vec2<f32>(0.22857)-interval*0.5,
                            vec2<f32>(0.22857)+interval*0.5,abs(fract(cell+0.5)-0.5));
                        coverage = max(stroke.x*arm.y,stroke.y*arm.x);
                    } else if side < 17.5 {
                        let course = cell.y * 2.0;
                        let joint = abs(fract(cell.x - floor(course)*0.5 + 0.5)-0.5)/interval.x;
                        let bed = abs(fract(course+0.5)-0.5)/(2.0*interval.y);
                        let visible = vec2<f32>(1.0)-smoothstep(vec2<f32>(0.25),vec2<f32>(0.5),interval*vec2<f32>(1.0,2.0));
                        coverage = max((1.0-smoothstep(0.2,1.2,joint))*visible.x,
                            (1.0-smoothstep(0.2,1.2,bed))*visible.y);
                    } else {
                        // 18/19 stagger the brick faces (or plan rows).
                        // 20/21 show aligned wythes in an upright cut.
                        let code = u32(side) & 31u;
                        let count = f32((u32(side) >> 5u) & 63u);
                        let kind = u32(side) >> 21u;
                        var d: vec2<f32>;
                        var pitch: vec2<f32>;
                        let detail = (u32(side) >> 5u) & 7u;
                        var marks = 0.0;
                        if code < 22u && (kind == 1u || kind == 2u) {
                            pitch = interval;
                            d = (abs(fract(cell+0.5)-0.5) - fragment.surface.xy) / pitch;
                            if code >= 20u { d.x = 10000.0; } else { d.y = 10000.0; }
                            marks = block_ink(cell,interval,u32(side),fragment.moved);
                        } else if code >= 30u && detail >= 5u {
                            let bond = honeycomb_joints(cell,interval,detail,fragment.moved,fragment.surface.xy);
                            d = bond.xy;
                            pitch = bond.zw;
                        } else if code >= 30u {
                            let bond = mixed_joints(cell,interval,u32(side),fragment.moved,fragment.surface.xy);
                            d = bond.xy;
                            pitch = bond.zw;
                        } else if code >= 22u {
                            let bond = english_joints(cell,interval,u32(side),fragment.moved,fragment.surface.xy);
                            d = bond.xy;
                            pitch = bond.zw;
                        } else {
                            let vertical = code >= 20u;
                            let rows = select(2.0, 1.0, vertical);
                            pitch = interval * vec2<f32>(1.0, rows);
                            let y = cell.y * rows;
                            let x = cell.x - select(floor(y)*0.5, 0.0, vertical);
                            let pos = vec2<f32>(x, y);
                            let seam = floor(pos + 0.5);
                            if kind >= 3u {
                                marks = brick_cell_ink(pos,pitch,u32(side),fragment.moved-1.0,fragment.surface.xy);
                            }
                            // Positive inside a brick. The two strokes meet at
                            // the corner instead of crossing through the mortar.
                            d = (abs(pos - seam) - fragment.surface.xy) / pitch;
                            if count > 0.0 {
                                if vertical && (seam.x <= 0.0 || seam.x >= count) { d.x = 10000.0; }
                                if !vertical && (seam.y <= 0.0 || seam.y >= count) { d.y = 10000.0; }
                            }
                        }
                        let visible = vec2<f32>(1.0) - smoothstep(vec2<f32>(0.25),vec2<f32>(0.5),pitch);
                        let inside = smoothstep(vec2<f32>(-0.55),vec2<f32>(0.55),d);
                        let stroke2 = (vec2<f32>(1.0)-smoothstep(vec2<f32>(0.2),vec2<f32>(1.2),abs(d))) * visible;
                        coverage = max(marks*inside.x*inside.y,max(stroke2.x*inside.y,stroke2.y*inside.x));
                        if (code & 1u) != 0u {
                            let mortar = (vec2<f32>(1.0)-inside) * visible;
                            paper = mix(paper, vec3<f32>(205.0/255.0), max(mortar.x,mortar.y));
                        }
                    }
                }
            }
            let fill = mix(paper,fragment.rgb,coverage);
            return vec4<f32>(mix(fill, vec3<f32>(235.0 / 255.0), max(-fragment.surface.z, 0.0)),1.0);
        }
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
        // A default back must not sample the front texture's alpha.
        let back_alpha = select(1.0, -side, side < 0.0);
        let face_alpha = select(fragment.surface.y * sampled.a, back_alpha, style_back);
        var alpha = select(1.0, face_alpha, camera.flags.w > 0.5);
        if camera.flags.y > 0.5 {
            alpha *= camera.flags.z;
        }
        if alpha < 0.004 {
            discard;
        }
        let lighting = select(mix(camera.light.y, 1.0, shadow_visibility(fragment.world)), 1.0, hidden_line);
        let illuminated = base * lighting;
        let fogged = mix(illuminated, camera.fog.rgb, fog_strength(fragment.world));
        // Negative values denote outside geometry, positive values selection.
        let washed = mix(fogged, vec3<f32>(235.0 / 255.0), max(-fragment.surface.z, 0.0));
        return vec4<f32>(mix(washed, tint, max(fragment.surface.z, 0.0) * 0.23), alpha);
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
