// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/rotated_rectangle.py::_commit rebuilt populated planes, including
//! a side coincident with an existing edge. Check the same seam as R.
use super::*;
use glam::Vec3;

fn sheet() -> InputTest {
    InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]))
}

fn start(t: &mut InputTest, y: f32) {
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.click(3., y);
    let Gesture::Sketch {
        start,
        second: None,
    } = &t.app.gesture
    else {
        panic!("missing first dial");
    };
    assert!(Vec3::from(start.position).distance(Vec3::new(3., y, 0.)) < 0.00005);
}

fn check_join(t: &InputTest, id: &str, y: f32) {
    let scene = t.saved_scene();
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    let mesh = &scene["protos"][0];
    assert_eq!(mesh["faces"].as_array().unwrap().len(), 2);
    assert_eq!(mesh["edges"].as_array().unwrap().len(), 9);
    let src = t.app.viewport.copy_source(id).unwrap();
    let seams = src.internal_face_edges(&[0, 1]).unwrap();
    assert_eq!(seams.len(), if y > 0. { 3 } else { 1 });
    let a = [3., 0., 0.];
    let b = [4.5, 0., 0.];
    let c = [4.5, y, 0.];
    let d = [3., y, 0.];
    let edges = t.edges();
    for [u, v] in [
        [a, b],
        [b, c],
        [c, d],
        [d, a],
        [[0.; 3], a],
        [b, [6., 0., 0.]],
    ] {
        let count = edges
            .iter()
            .filter(|edge| {
                [u, v].iter().all(|p| {
                    edge.iter()
                        .any(|e| Vec3::from(*p).distance(Vec3::from(*e)) < 0.00005)
                })
            })
            .count();
        assert_eq!(count, 1, "expected one {u:?} to {v:?} in {edges:?}");
    }
}

fn typed(width: &str, y: f32) {
    let mut t = sheet();
    let before = t.saved_scene();
    let id = t.app.objects[0].id.clone();
    start(&mut t, 0.);
    t.hover([4.5, 0., 0.]);
    t.enter("1.5m;0");
    t.hover([4.5, 1., 0.]);
    assert_eq!(t.saved_scene(), before);
    t.enter(width);
    check_join(&t, &id, y);
    let after = t.saved_scene();
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), after);
    t.reopen();
    assert_eq!(t.saved_scene(), after);
    check_join(&t, &id, y);
    t.view(crate::viewport::CubeFace::Top);
    t.key(Key::Space);
    t.click(3.75, y.max(0.));
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.id, id);
    assert_eq!(pick.counts(), [0, 1, 0]);
    assert!(!pick.whole);
}

#[test]
fn rotated_border_typed_inward_shares_three_sides() {
    typed("1m;0", 1.);
}

#[test]
fn rotated_border_typed_outward_shares_the_base() {
    typed("1m;180", -1.);
}

fn mouse(first: f32, last: f32) {
    let mut t = sheet();
    let id = t.app.objects[0].id.clone();
    let original = t.edges();
    start(&mut t, first);
    t.click(4.5, first);
    t.hover([4.5, last, 0.]);
    t.click(4.5, last);
    t.step(vec![]);
    check_join(&t, &id, 1.);
    t.history(original);
}

#[test]
fn rotated_border_mouse_starts_at_the_midpoint() {
    mouse(0., 1.);
}

#[test]
fn rotated_border_mouse_finishes_on_the_outer_edge() {
    mouse(1., 0.);
}

#[test]
fn rotated_border_excess_width_never_creates_a_detached_overlapping_face() {
    let mut t = sheet();
    start(&mut t, 0.);
    t.hover([4.5, 0., 0.]);
    t.enter("1.5m;0");
    t.hover([4.5, 1., 0.]);
    refuse_tool_value(&mut t, "7m;0");
}

#[test]
fn rotated_border_small_typed_turn_is_not_a_horizontal_boundary_join() {
    let mut t = sheet();
    start(&mut t, 0.);
    t.hover([4.5, 0., 0.]);
    t.enter("1.5m;0.00001");
    let Gesture::Sketch {
        second: Some(end), ..
    } = &t.app.gesture
    else {
        panic!("missing tilted base");
    };
    // The turn is smaller than file tolerance, but the base is not on
    // the existing border. An axis-aligned join would erase the angle.
    assert!(end[1] > 0. && end[1] < 0.00005);
    t.hover([4.5, 1., 0.]);
    refuse_tool_value(&mut t, "1m;0");
}

#[test]
fn rotated_border_crossing_a_seam_or_drawing_into_a_locked_face_is_atomic() {
    for (steps, x) in [
        (
            json!([{"op":"build_mesh","mesh":{
                "points":[[0,0,0],[4,0,0],[6,0,0],[6,6,0],[4,6,0],[0,6,0]],
                "faces":[[[0,1,4,5]],[[1,2,3,4]]]
            }}]),
            2.,
        ),
        (
            json!([
                {"op":"define_layer","name":"Survey"},
                {"op":"activate_layer","name":"Survey"},
                {"op":"rectangle","size":[6,6]},
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"set_layer_state","name":"Survey","locked":true}
            ]),
            3.,
        ),
    ] {
        let mut t = InputTest::drawing(steps);
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
        for at in [[x, 0., 0.], [5., 0., 0.], [5., 1., 0.]] {
            t.process_input(t.pointer_events(at, Modifiers::NONE));
            if t.app.error.is_some() {
                break;
            }
        }
        assert!(t.app.error.is_some());
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    }
}

fn raised_y_base(length_angle: &str) -> InputTest {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","origin":[0,64,0],"size":[6,6]}]));
    start(&mut t, 64.);
    t.hover([4.5, 64., 0.]);
    t.enter(length_angle);
    let Gesture::Sketch {
        second: Some(end), ..
    } = &t.app.gesture
    else {
        panic!("missing base on translated sheet");
    };
    // The ±0.00001° entries and zero have exactly the same displayed
    // endpoint. A horizontal preview alone cannot authorize a weld.
    assert_eq!(*end, [4.5, 64., 0.]);
    t.hover([4.5, 65., 0.]);
    t
}

#[test]
fn rotated_border_translated_inward_refuses_a_rounded_turn_of_either_sign() {
    for base in ["1.5m;0.00001", "1.5m;-0.00001"] {
        let mut t = raised_y_base(base);
        refuse_tool_value(&mut t, "1m;0");
    }
}

#[test]
fn rotated_border_translated_outward_refuses_a_rounded_turn_of_either_sign() {
    for base in ["1.5m;0.00001", "1.5m;-0.00001"] {
        let mut t = raised_y_base(base);
        refuse_tool_value(&mut t, "1m;180");
    }
}

#[test]
fn rotated_border_translated_outward_exact_zero_keeps_the_shared_edge() {
    let mut t = raised_y_base("1.5m;0");
    let id = t.app.objects[0].id.clone();
    let before = t.edges();
    t.enter("1m;180");
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    let src = t.app.viewport.copy_source(&id).unwrap();
    assert_eq!(src.internal_face_edges(&[0, 1]).unwrap().len(), 1);
    let joined = t.edges();
    assert_eq!(joined.len(), 9);
    for x in [3., 4.5] {
        assert!(
            joined
                .iter()
                .any(|edge| { edge.contains(&[x, 64., 0.]) && edge.contains(&[x, 63., 0.]) })
        );
    }
    t.history(before);
    t.reopen();
    assert_eq!(t.edges(), joined);
}

// Rotate the occurrence, not the vertex table or the drawing axes. The
// bearings in the first dial are world angles and the seam is local X.
fn placed_point(x: f64, y: f64) -> [f64; 3] {
    let (s, c) = 30_f64.to_radians().sin_cos();
    [x * c - y * s, x * s + y * c, 0.]
}

fn placed_panel(split: bool, x: f64, end: f64) {
    let sheet = if split {
        json!({"op":"build_mesh","as":"panel","mesh":{
            "points":[[0,0,0],[3,0,0],[6,0,0],[6,6,0],[0,6,0]],
            "edges":[[0,1],[1,2]],"faces":[[[0,1,2,3,4]]]
        }})
    } else {
        json!({"op":"rectangle","as":"panel","size":[6,6]})
    };
    let mut t = InputTest::drawing(json!([
        sheet, {"op":"rotate","target":{"ref":"panel"},"axis":"z","degrees":30,"pivot":[0,0,0]}
    ]));
    let id = t.app.objects[0].id.clone();
    let before = t.saved_scene();
    let original = t.edges();
    assert_eq!(original.len(), if split { 5 } else { 4 });
    let shown = |p: [f64; 3]| p.map(|n| n as f32);
    let near = |p: [f32; 3], q: [f32; 3]| Vec3::from(p).distance(Vec3::from(q)) < 0.00005;
    for u in [0., 6.] {
        for v in [0., 6.] {
            let corner = shown(placed_point(u, v));
            assert!(
                original.iter().flatten().any(|&p| near(p, corner)),
                "wrong fixture: {original:?}"
            );
        }
    }
    let corners = [
        placed_point(x, 0.),
        placed_point(end, 0.),
        placed_point(end, 1.),
        placed_point(x, 1.),
    ];
    let [a, b, c, d] = corners.map(shown);
    let (bearing, width) = if x < end {
        (30., "1m;0")
    } else {
        (210., "1m;180")
    };
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.point(a);
    let Gesture::Sketch {
        start,
        second: None,
    } = &t.app.gesture
    else {
        panic!("missing first dial at {a:?}");
    };
    assert!(near(start.position, a), "first pick: {start:?} vs {a:?}");
    assert!(t.app.plane.rotated_start.is_some(), "no support at {a:?}");
    t.hover(b);
    t.enter(&format!("{}m;{bearing}", (end - x).abs()));
    let Gesture::Sketch {
        second: Some(base), ..
    } = &t.app.gesture
    else {
        panic!("missing base at {b:?}");
    };
    assert!(near(*base, b), "base: {base:?} vs {b:?}");
    t.hover(c);
    assert_eq!(t.saved_scene(), before);
    let request = t.app.modeling.current_request();
    t.step(vec![Input::Text(width.into())]);
    t.process_input(
        [true, false]
            .map(|pressed| Input::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .into(),
    );
    if let Some(error) = &t.app.error {
        // On failure only, distinguish the exact fixture's contact and
        // visibility from a rejected rounded proposal or dispatched edit.
        let source = t.app.viewport.copy_source(&id).unwrap();
        let preview = corners.map(|p| shown(p).map(f64::from));
        let direction = placed_point((end - x).signum(), 0.);
        let rim = source.rotated_border(0, corners, preview, Some(direction));
        let visible = rim
            .as_ref()
            .ok()
            .and_then(|r| *r)
            .map(|r| t.app.viewport.visible_rotated_border(&id, 0, r, 0));
        let dispatched = t.app.modeling.current_request() != request;
        panic!(
            "width {width}: {error}, dispatched={dispatched}, exact rim={rim:?}, visible={visible:?}"
        );
    }
    let check = |t: &InputTest| {
        assert_eq!(t.app.objects.len(), 1);
        assert_eq!(t.app.objects[0].id, id);
        let mesh = &t.saved_scene()["protos"][0];
        assert_eq!(mesh["faces"].as_array().unwrap().len(), 2);
        let edges = t.edges();
        let crosses = split && x < 3. && end > 3.;
        assert_eq!(edges.len(), if crosses { 10 } else { 9 });
        let src = t.app.viewport.copy_source(&id).unwrap();
        let shared = src.internal_face_edges(&[0, 1]).unwrap();
        assert_eq!(shared.len(), 3);
        let contains = |edge: [[f32; 3]; 2], u, v| {
            edge.iter().any(|&p| near(p, u)) && edge.iter().any(|&p| near(p, v))
        };
        for [u, v] in [[b, c], [c, d], [d, a]] {
            assert!(
                shared
                    .iter()
                    .any(|&i| contains(src.edge(i).unwrap().map(shown), u, v)),
                "missing seam {u:?} to {v:?}"
            );
        }
        let base_edge = |u, v| edges.iter().filter(|&&edge| contains(edge, u, v)).count();
        if crosses {
            let middle = shown(placed_point(3., 0.));
            assert_eq!(base_edge(a, middle), 1);
            assert_eq!(base_edge(middle, b), 1);
            assert_eq!(base_edge(a, b), 0);
        } else {
            assert_eq!(base_edge(a, b), 1);
        }
    };
    check(&t);
    let after = t.saved_scene();
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), after);
    t.reopen();
    assert_eq!(t.saved_scene(), after);
    check(&t);
}

#[test]
fn rotated_placed_edge_midpoint_uses_world_bearing_and_local_join() {
    placed_panel(false, 3., 4.5);
}

#[test]
fn rotated_placed_reverse_base_and_half_turn_still_cut_inward() {
    placed_panel(false, 3., 1.5);
}

#[test]
fn rotated_placed_starts_at_the_original_collinear_vertex() {
    placed_panel(true, 3., 4.5);
}

#[test]
fn rotated_placed_crosses_and_keeps_the_original_collinear_vertex() {
    placed_panel(true, 1.5, 4.5);
}
