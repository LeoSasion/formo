// Model edges are screen-aligned strips. Linear interpolation keeps coverage
// in framebuffer pixels when the two endpoints have different clip W values.
const BOUNDARY: u32 = 1u;
const SOFT: u32 = 2u;
const OUTSIDE: u32 = 4u;
const START: u32 = 8u;
const END: u32 = 16u;
const PAINT: u32 = 32u;
const LOOSE: u32 = 64u;

struct ModelEdge {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) normal0: vec3<f32>,
    @location(3) normal1: vec3<f32>,
    @location(4) object_id: f32,
    @location(5) flags: u32,
    @location(6) dash: vec2<u32>,
};

struct StrokeFragment {
    @builtin(position) position: vec4<f32>,
    @location(0) /* stroke screen interpolation */ pixel: vec2<f32>,
    @location(1) @interpolate(flat) widths_length_cap: vec4<f32>,
    @location(2) @interpolate(flat) limits_caps: vec4<f32>,
    @location(3) @interpolate(flat) slopes: vec4<f32>,
    @location(4) @interpolate(flat) pen: vec4<f32>,
    @location(5) world: vec3<f32>,
    @location(6) @interpolate(flat) dash: vec2<u32>,
    @location(7) @interpolate(flat) phase: vec3<f32>,
};

fn flag_set(flags: u32, bit: u32) -> bool {
    return (flags & bit) != 0u;
}

fn edge_ink(object_id: f32, flags: u32, picked: bool) -> vec4<f32> {
    let style = select(vec3<f32>(0.39, 0.37, 0.34), camera.edge.rgb, camera.edge.w > 0.5);
    let wire = camera.workspace_wire.w > 0.5 && (flag_set(flags, LOOSE) || camera.flags.x > 3.5);
    let pen = select(style, camera.workspace_wire.rgb, wire);
    let model = select(pen, unpack4x8unorm(flags).yzw, flag_set(flags, PAINT));
    let fade = select(0.0, f32((flags >> 8u) & 255u) / 255.0, flag_set(flags, OUTSIDE) && !flag_set(flags, PAINT));
    let outside = select(vec3<f32>(0.87, 0.86, 0.85), camera.background.rgb, wire);
    let ink = mix(model, outside, fade);
    let accent = picked || selected(object_id);
    let rgb = select(ink, selection_ink(vec3<f32>(0.86, 0.24, 0.05)), accent);
    let contrast = camera.workspace_wire.w > 0.5 && (accent || (wire && !flag_set(flags, PAINT)));
    return vec4<f32>(rgb, select(0.0, 1.0, contrast));
}

// A loose stroke can also pass in front of a pale wall. Composite a dark
// backing inside its existing antialiasing fringe. This leaves the line on
// empty background unchanged and uses the same depth, dash and cap tests.
fn stroke_ink(pen: vec4<f32>, world: vec3<f32>, coverage: f32, distance: f32) -> vec4<f32> {
    let rgb = mix(pen.rgb, camera.fog.rgb, fog_strength(world));
    if pen.w == 0.0 {
        return vec4<f32>(rgb, coverage);
    }
    let alpha = coverage + (1.0 - coverage) * 0.82 * smoothstep(-1.0, -0.25, distance);
    return vec4<f32>(mix(camera.background.rgb, rgb, coverage / alpha), alpha);
}

fn projected_plane_slope(normal: vec3<f32>, point: vec3<f32>) -> vec2<f32> {
    let plane = camera.plane_to_clip * vec4<f32>(normal, -dot(normal, point));
    if abs(plane.z) > 1e-8 {
        return -plane.xy / plane.z * (2.0 / camera.edge_view.xy);
    }
    return vec2<f32>(0.0);
}

fn invisible_stroke() -> StrokeFragment {
    return StrokeFragment(vec4<f32>(2.0, 2.0, 2.0, 1.0), vec2<f32>(0.0),
        vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec3<f32>(0.0),
        vec2<u32>(0u), vec3<f32>(0.0));
}

// Two strips are joined by degenerate triangles when copying a selection.
fn strip_vertex(index: u32) -> u32 {
    return select(min(index, 3u), max(index, 6u) - 6u, index >= 5u);
}

fn line_period(row: vec2<u32>) -> f32 {
    if (row.y & 0x80000000u) != 0u { return bitcast<f32>(row.x); }
    return f32(row.y >> 16u);
}

fn project_stroke(input_edge: ModelEdge, i: u32, stroke: u32) -> StrokeFragment {
    let index = strip_vertex(i);
    var edge = input_edge;
    let slot = placement_slot(edge.object_id);
    if slot < camera.placement_count.x {
        let pose = placement(slot);
        edge.a = (pose.matrix * vec4<f32>(edge.a, 1.0)).xyz;
        edge.b = (pose.matrix * vec4<f32>(edge.b, 1.0)).xyz;
        edge.normal0 = (pose.normal * vec4<f32>(edge.normal0, 0.0)).xyz;
        edge.normal1 = (pose.normal * vec4<f32>(edge.normal1, 0.0)).xyz;
    }
    let owner = preview_owner(edge.object_id);
    let moving_a = preview_moves(owner, edge.a);
    let moving_b = preview_moves(owner, edge.b);
    let duplicate = i >= 5u;
    if duplicate {
        var copied = (owner & 1u) != 0u;
        if camera.preview_state.z != 0u {
            let start = camera.preview_state.y + camera.preview_state.z;
            let bits = preview_record(start + stroke / 128u)[(stroke / 32u) % 4u];
            copied = (bits & (1u << (stroke % 32u))) != 0u;
        }
        if !copied { return invisible_stroke(); }
    }
    if camera.preview_state.w != 2u || duplicate {
        edge.a = preview_point(edge.a, duplicate || moving_a);
        edge.b = preview_point(edge.b, duplicate || moving_b);
        if duplicate || (moving_a && moving_b) {
            edge.normal0 = (camera.preview_normal * vec4<f32>(edge.normal0, 0.0)).xyz;
            edge.normal1 = (camera.preview_normal * vec4<f32>(edge.normal1, 0.0)).xyz;
        }
    }
    let eye = camera.eye_and_fog_start.xyz;
    let forward = camera.forward_and_fog_end.xyz;
    let toward = select(-forward, eye - (edge.a + edge.b) * 0.5, camera.edge_view.w > 0.5);
    let profile = camera.edge_style.x > 0.0 && (flag_set(edge.flags, BOUNDARY)
        || dot(edge.normal0, toward) * dot(edge.normal1, toward) < 0.0);
    if !profile && (flag_set(edge.flags, SOFT) || camera.edge_depth.z < 0.5) {
        return invisible_stroke();
    }
    var wa = edge.a;
    var wb = edge.b;
    var a = camera.transform * vec4<f32>(wa, 1.0);
    var b = camera.transform * vec4<f32>(wb, 1.0);
    var start = flag_set(edge.flags, START);
    var end = flag_set(edge.flags, END);
    if a.z < 0.0 && b.z < 0.0 {
        return invisible_stroke();
    }
    if a.z < 0.0 {
        let t = a.z / (a.z - b.z);
        a = mix(a, b, t);
        wa = mix(wa, wb, t);
        start = false;
    } else if b.z < 0.0 {
        let t = b.z / (b.z - a.z);
        b = mix(b, a, t);
        wb = mix(wb, wa, t);
        end = false;
    }
    if a.w < 1e-7 || b.w < 1e-7 {
        return invisible_stroke();
    }
    let delta = (b.xy / b.w - a.xy / a.w) * camera.edge_view.xy * 0.5;
    let len = length(delta);
    if len < 1e-4 {
        return invisible_stroke();
    }
    let tangent = delta / len;
    let sideways = vec2<f32>(-tangent.y, tangent.x);
    let scale = camera.edge_view.z;
    let depth = vec2<f32>(dot(wa - eye, forward), dot(wb - eye, forward));
    let proximity = clamp(vec2<f32>(1.0) - (depth - camera.edge_depth.x) / camera.edge_depth.y,
        vec2<f32>(0.0), vec2<f32>(1.0));
    let picked = selected_part(edge.object_id, stroke, true);
    let profile_width = max(select(1.0, camera.edge_style.x, profile), select(1.0, 3.0, picked));
    let widths = max(vec2<f32>(profile_width), vec2<f32>(1.0) + proximity * (camera.edge_style.y - 1.0)) * scale;
    let cap = select(0.0, camera.edge_depth.w, profile);
    let extension = camera.edge_style.z * scale;
    var before = select(0.0, extension, start);
    var after = select(0.0, extension, end);
    if len + before + after <= 1e-4 {
        return invisible_stroke();
    }
    if cap >= 2.0 {
        let inset = select(0.0, 2.0 * scale, cap == 2.0);
        before += select(0.0, max(0.0, widths.x * 0.5 - inset), start);
        after += select(0.0, max(0.0, widths.y * 0.5 - inset), end);
    }
    let limits = vec2<f32>(-before, len + after);
    let end_boost = select(0.0, scale, camera.edge_style.w > 0.0);
    let radius = max(widths.x, widths.y) * 0.5 + end_boost + 1.0;
    let at_end = index >= 2u;
    let along = select(limits.x - 1.0, limits.y + 1.0, at_end);
    let side = select(-radius, radius, (index & 1u) != 0u);
    let shift = (tangent * (along - select(0.0, len, at_end)) + sideways * side) * (2.0 / camera.edge_view.xy);
    var clip = select(a, b, at_end);
    clip.x += shift.x * clip.w;
    clip.y += shift.y * clip.w;
    // Extrapolate the real center-line depth through the extensions.
    clip.z = mix(a.z / a.w, b.z / b.w, along / len) * clip.w;
    let slope0 = projected_plane_slope(edge.normal0, edge.a);
    let slope1 = projected_plane_slope(edge.normal1, edge.a);
    let slopes = vec4<f32>(dot(slope0, sideways), dot(slope1, sideways),
        dot(slope0, tangent), dot(slope1, tangent));
    // 1:50 in model metres, with four units per paper millimetre.
    // Preserve the selection highlight and Qt's 400-repeat limit.
    var dash = edge.dash;
    var phase = vec3<f32>(0.0);
    if dash.y != 0u {
        let period = line_period(dash);
        if picked || flag_set(edge.flags, SOFT) || length(edge.b - edge.a) * 80.0 > period * 400.0 {
            dash = vec2<u32>(0u);
        } else {
            phase = vec3<f32>(length(wa - edge.a) * 80.0, length(wb - wa) * 80.0, a.w / b.w);
        }
    }
    return StrokeFragment(clip, stroke_pixel_at_vertex(vec2<f32>(along, side), clip.w), vec4<f32>(widths, len, cap),
        vec4<f32>(limits, select(0.0, 1.0, start), select(0.0, 1.0, end)),
        slopes, edge_ink(edge.object_id, edge.flags, picked),
        select(wa, wb, at_end), dash, phase);
}

@vertex fn vs_stroke(input_edge: ModelEdge, @builtin(vertex_index) i: u32,
                     @builtin(instance_index) stroke: u32) -> StrokeFragment {
    return project_stroke(input_edge, i, stroke);
}

struct EqualStroke {
    @builtin(position) position: vec4<f32>,
    @location(0) /* stroke screen interpolation */ pixel: vec2<f32>,
    @location(1) @interpolate(flat) length: f32,
    @location(2) @interpolate(flat) slopes: vec4<f32>,
    @location(3) @interpolate(flat) pen: vec4<f32>,
    @location(4) world: vec3<f32>,
    @location(6) @interpolate(flat) dash: vec2<u32>,
    @location(7) @interpolate(flat) phase: vec3<f32>,
};

@vertex fn vs_stroke_equal(input_edge: ModelEdge, @builtin(vertex_index) i: u32,
                           @builtin(instance_index) stroke: u32) -> EqualStroke {
    let s = project_stroke(input_edge, i, stroke);
    return EqualStroke(s.position, s.pixel, s.widths_length_cap.z, s.slopes, s.pen, s.world, s.dash, s.phase);
}

struct EdgeColor {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// Convert the screen fraction back to a position along the 3D edge.
fn in_line_gap(row: vec2<u32>, phase: vec3<f32>, fraction: f32) -> bool {
    if row.y == 0u || fraction < 0.0 || fraction > 1.0 { return false; }
    let t = fraction * phase.z / mix(1.0, phase.z, fraction);
    let period = line_period(row);
    let x = (phase.x + phase.y * t) % period;
    if (row.y & 0x80000000u) != 0u {
        let base = (row.y & 0x7fffffffu) * 8u;
        for (var i = 0u; i < 8u; i++) {
            let ends = line_record(base + i);
            if x < ends.x { return false; }
            if x < ends.y { return true; }
            if x < ends.z { return false; }
            if x < ends.w { return true; }
        }
        return false;
    }
    let first = x < f32(row.x & 255u);
    let second = x >= f32((row.x >> 8u) & 255u) && x < f32((row.x >> 16u) & 255u);
    let third = x >= f32(row.x >> 24u) && x < f32(row.y & 255u);
    return !(first || second || third);
}

fn stroke_color(fragment: StrokeFragment) -> EdgeColor {
    let pixel = stroke_pixel_at_fragment(fragment.pixel, fragment.position.w);
    let along = pixel.x;
    let side = pixel.y;
    let len = fragment.widths_length_cap.z;
    if in_line_gap(fragment.dash, fragment.phase, along / len) { discard; }
    let cap = fragment.widths_length_cap.w;
    let limits = fragment.limits_caps.xy;
    let start = fragment.limits_caps.z > 0.5;
    let end = fragment.limits_caps.w > 0.5;
    let scale = camera.edge_view.z;
    let endpoint = camera.edge_style.w * scale;
    let bold = endpoint > 0.0 && ((start && along >= 0.0 && along < endpoint)
        || (end && along <= len && along > len - endpoint));
    let radius = mix(fragment.widths_length_cap.x, fragment.widths_length_cap.y,
        clamp(along / len, 0.0, 1.0)) * 0.5 + select(0.0, scale, bold);
    var distance = min(radius - abs(side), min(along - limits.x, limits.y - along));
    if cap == 1.0 || cap == 3.0 {
        let rx = min(radius, (limits.y - limits.x) * 0.5);
        let center = clamp(along, limits.x + rx, limits.y - rx);
        let at_cut = (!start && along < limits.x + rx) || (!end && along > limits.y - rx);
        if !at_cut {
            distance = (1.0 - length(vec2<f32>((along - center) / max(rx, 1e-4), side / radius))) * min(rx, radius);
        }
    }
    // A one-pixel tent smooths subpixel motion. Subtract the opposite tail
    // so a narrow stroke retains its integrated weight as it crosses a pixel.
    let near_tail = max(0.0, 1.0 - abs(distance));
    let far_tail = max(0.0, 1.0 - radius - abs(side));
    let near_area = 0.5 * near_tail * near_tail;
    let coverage = select(near_area, 1.0 - near_area, distance >= 0.0) - 0.5 * far_tail * far_tail;
    if coverage <= 0.0 {
        discard;
    }
    // Follow the planes that meet at the edge so each half of a wide stroke
    // passes its own face's depth test while remaining behind unrelated faces.
    let adjacent = fragment.slopes.xy * side;
    let margin = 0.75 * (max(abs(fragment.slopes.x), abs(fragment.slopes.y))
        + max(abs(fragment.slopes.z), abs(fragment.slopes.w)));
    let bias = min(max(0.0, -min(adjacent.x, adjacent.y)) + margin, 0.005) + 0.000003;
    return EdgeColor(stroke_ink(fragment.pen, fragment.world, coverage, distance), max(0.0, fragment.position.z - bias));
}

fn equal_stroke_color(fragment: EqualStroke) -> EdgeColor {
    let pixel = stroke_pixel_at_fragment(fragment.pixel, fragment.position.w);
    let along = pixel.x;
    let side = pixel.y;
    let len = fragment.length;
    if in_line_gap(fragment.dash, fragment.phase, along / len) { discard; }
    let scale = camera.edge_view.z;
    // Preserve the original floating-point blend at fractional pixels-per-point.
    let radius = mix(scale, scale, clamp(along / len, 0.0, 1.0)) * 0.5;
    let distance = min(radius - abs(side), min(along + 0.0, len - along));
    let near_tail = max(0.0, 1.0 - abs(distance));
    let far_tail = max(0.0, 1.0 - radius - abs(side));
    let near_area = 0.5 * near_tail * near_tail;
    let coverage = select(near_area, 1.0 - near_area, distance >= 0.0) - 0.5 * far_tail * far_tail;
    if coverage <= 0.0 {
        discard;
    }
    let adjacent = fragment.slopes.xy * side;
    let margin = 0.75 * (max(abs(fragment.slopes.x), abs(fragment.slopes.y))
        + max(abs(fragment.slopes.z), abs(fragment.slopes.w)));
    let bias = min(max(0.0, -min(adjacent.x, adjacent.y)) + margin, 0.005) + 0.000003;
    return EdgeColor(stroke_ink(fragment.pen, fragment.world, coverage, distance), max(0.0, fragment.position.z - bias));
}

@fragment fn fs_stroke_equal_gamma(fragment: EqualStroke) -> EdgeColor {
    return equal_stroke_color(fragment);
}

@fragment fn fs_stroke_equal_linear(fragment: EqualStroke) -> EdgeColor {
    var result = equal_stroke_color(fragment);
    result.color = linear_color(result.color);
    return result;
}

@fragment fn fs_stroke_gamma(fragment: StrokeFragment) -> EdgeColor {
    return stroke_color(fragment);
}

@fragment fn fs_stroke_linear(fragment: StrokeFragment) -> EdgeColor {
    var result = stroke_color(fragment);
    result.color = linear_color(result.color);
    return result;
}

struct EndpointMarker {
    @location(0) point: vec3<f32>,
    @location(1) slope: vec2<f32>,
    @location(2) object_id: f32,
    @location(3) flags: u32,
};

struct MarkerFragment {
    @builtin(position) position: vec4<f32>,
    @location(0) /* stroke screen interpolation */ pixel: vec2<f32>,
    @location(1) @interpolate(flat) slope: vec2<f32>,
    @location(2) @interpolate(flat) rgb: vec3<f32>,
};

@vertex fn vs_marker(marker: EndpointMarker, @builtin(vertex_index) i: u32) -> MarkerFragment {
    let index = strip_vertex(i);
    let moved = preview_moves(preview_owner(marker.object_id), marker.point);
    let world = preview_point(marker.point, moved && (camera.preview_state.w != 2u || i >= 5u));
    let radius = camera.edge_marker.x * camera.edge_view.z * 0.5 + 0.5;
    let pixel = vec2<f32>(select(-radius, radius, index >= 2u),
        select(-radius, radius, (index & 1u) != 0u));
    var clip = camera.transform * vec4<f32>(world, 1.0);
    if i >= 5u && !moved { clip = vec4<f32>(2.0, 2.0, 2.0, 1.0); }
    clip.x += pixel.x * 2.0 / camera.edge_view.x * clip.w;
    clip.y += pixel.y * 2.0 / camera.edge_view.y * clip.w;
    let rgb = mix(edge_ink(marker.object_id, marker.flags, false).rgb, camera.fog.rgb, fog_strength(world));
    return MarkerFragment(clip, stroke_pixel_at_vertex(pixel, clip.w), marker.slope * (2.0 / camera.edge_view.xy), rgb);
}

fn marker_color(fragment: MarkerFragment) -> EdgeColor {
    let p = stroke_pixel_at_fragment(fragment.pixel, fragment.position.w);
    let radius = camera.edge_marker.x * camera.edge_view.z * 0.5;
    let shape = camera.edge_marker.y;
    var distance = radius - length(p);
    if shape == 2.0 {
        distance = radius - max(abs(p.x), abs(p.y));
    } else if shape == 3.0 {
        distance = min(radius + p.y, (radius - p.y - 2.0 * abs(p.x)) / sqrt(5.0));
    }
    let coverage = clamp(distance + 0.5, 0.0, 1.0);
    if coverage <= 0.0 {
        discard;
    }
    let bias = min(dot(fragment.slope, abs(p) + 0.75), 0.005) + 0.000003;
    return EdgeColor(vec4<f32>(fragment.rgb, coverage), max(0.0, fragment.position.z - bias));
}

@fragment fn fs_marker_gamma(fragment: MarkerFragment) -> EdgeColor {
    return marker_color(fragment);
}

@fragment fn fs_marker_linear(fragment: MarkerFragment) -> EdgeColor {
    var result = marker_color(fragment);
    result.color = linear_color(result.color);
    return result;
}
