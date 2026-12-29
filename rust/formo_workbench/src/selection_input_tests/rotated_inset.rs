// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/rotated_rectangle.py::_commit rebuilt populated planes.
//! An interior panel must share its rim with the original face.
use super::*;
use glam::Vec3;

fn sheet() -> InputTest {
    InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]))
}

fn start(t: &mut InputTest, p: [f32; 3]) {
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.point(p);
    assert!(matches!(
        t.app.gesture,
        Gesture::Sketch { second: None, .. }
    ));
}

fn panel(t: &InputTest, id: &str, corners: [[f32; 3]; 4]) -> usize {
    let scene = t.saved_scene();
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    assert_eq!(scene["groups"][0]["uid"], id);
    let mesh = &scene["protos"][0];
    assert_eq!(mesh["edges"].as_array().unwrap().len(), 8);
    let faces = mesh["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2);
    let outer = faces.iter().position(|f| f["holes"].is_array()).unwrap();
    let inner = 1 - outer;
    let holes = faces[outer]["holes"].as_array().unwrap();
    assert_eq!(holes.len(), 1);
    let hole = holes[0].as_array().unwrap();
    let rim = faces[inner]["vertices"].as_array().unwrap();
    assert_eq!(hole.len(), 4);
    assert_eq!(rim.len(), 4);
    let first = hole.iter().position(|p| *p == rim[0]).unwrap();
    for i in 0..4 {
        assert_eq!(rim[i], hole[(first + 4 - i) % 4]);
    }
    let source = t.app.viewport.copy_source(id).unwrap();
    assert_eq!(
        source.internal_face_edges(&[outer, inner]).unwrap().len(),
        4
    );
    for corner in corners {
        assert!(
            source
                .face_corners(inner)
                .any(|p| { glam::DVec3::from(p).as_vec3().distance(Vec3::from(corner)) < 0.00005 }),
            "missing {corner:?} in {rim:?}"
        );
    }
    inner
}

#[test]
fn rotated_inset_oblique_mouse_path_in_both_directions_shares_the_rim() {
    for sign in [1., -1.] {
        let mut t = sheet();
        let before = t.saved_scene();
        let id = t.app.objects[0].id.clone();
        let camera = t.app.viewport.camera_pose();
        let a = [2., 2., 0.];
        let b = [4., 3., 0.];
        let c = [4. - 0.5 * sign, 3. + sign, 0.];
        let d = [2. - 0.5 * sign, 2. + sign, 0.];
        start(&mut t, a);
        t.point(b);
        t.hover(c);
        assert_eq!(t.saved_scene(), before);
        t.point(c);
        t.step(vec![]);
        panel(&t, &id, [a, b, c, d]);
        assert_eq!(t.app.viewport.camera_pose(), camera);
        let split = t.saved_scene();
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), split);
        t.reopen();
        assert_eq!(t.saved_scene(), split);
        panel(&t, &id, [a, b, c, d]);
    }
}

fn typed_base(t: &mut InputTest) {
    start(t, [1., 2., 0.]);
    t.hover([3., 2., 0.]);
    t.enter("2m;0");
    t.hover([3., 3., 0.]);
}

#[test]
fn rotated_inset_flat_and_half_turn_reopen_as_pullable_panels() {
    for (width, y) in [("1m;0", 3.), ("1m;180", 1.)] {
        let mut t = sheet();
        let id = t.app.objects[0].id.clone();
        typed_base(&mut t);
        t.enter(width);
        let corners = [[1., 2., 0.], [3., 2., 0.], [3., y, 0.], [1., y, 0.]];
        panel(&t, &id, corners);
        t.reopen();
        panel(&t, &id, corners);
        let flat = t.edges();
        t.view(crate::viewport::CubeFace::Top);
        t.key(Key::P);
        t.click(2., (y + 2.) / 2.);
        t.enter("+250mm");
        assert_eq!(t.app.objects.len(), 1);
        assert_eq!(t.app.objects[0].id, id);
        let pulled = t.edges();
        assert_eq!(pulled.len(), 16);
        for [x, y, _] in corners {
            assert!(pulled.iter().any(|edge| {
                [0., 0.25].into_iter().all(|z| {
                    edge.iter()
                        .any(|p| Vec3::from(*p).distance(Vec3::new(x, y, z)) < 0.00005)
                })
            }));
        }
        t.history(flat);
        t.reopen();
        assert_eq!(t.edges(), pulled);
    }
}

#[test]
fn rotated_inset_vertical_wall_keeps_front_and_back_on_both_faces() {
    let mut t = InputTest::drawing(json!([
        {"op":"define_material","name":"Clay","rgb":[190,95,57]},
        {"op":"define_material","name":"Sand","rgb":[200,200,100]},
        {"op":"build_mesh","as":"sheet","mesh":{"points":[[0,0,0],[6,0,0],[6,0,4],[0,0,4]],
            "faces":[[[0,1,2,3]]]}},
        {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"set_attributes",
            "attributes":{"faces":[{"face":0,"material":"Clay","back_material":"Sand"}]}}}
    ]));
    let id = t.app.objects[0].id.clone();
    t.view(crate::viewport::CubeFace::Front);
    let corners = [[1., 0., 2.5], [3., 0., 2.5], [3., 0., 1.], [1., 0., 1.]];
    start(&mut t, corners[0]);
    t.point(corners[1]);
    t.point(corners[2]);
    t.step(vec![]);
    let check = |t: &InputTest| {
        panel(t, &id, corners);
        let source = t.app.viewport.copy_source(&id).unwrap();
        for i in 0..2 {
            assert!(source.face_view(i).unwrap().1[1] < -0.99999);
            let face = source.face_attributes(i).unwrap();
            assert_eq!(face.material.as_deref(), Some("Clay"));
            assert_eq!(face.back_material.as_deref(), Some("Sand"));
        }
    };
    check(&t);
    t.reopen();
    check(&t);
}

#[test]
fn rotated_inset_upright_width_still_creates_an_independent_face() {
    let mut t = sheet();
    let sheet = t.saved_scene()["protos"][0].clone();
    typed_base(&mut t);
    t.enter("1m;90");
    assert_eq!(t.app.objects.len(), 2);
    assert_eq!(t.saved_scene()["protos"][0], sheet);
    let edges = t.edges();
    assert_eq!(edges.len(), 8);
    for x in [1., 3.] {
        assert!(
            edges
                .iter()
                .flatten()
                .any(|p| Vec3::from(*p).distance(Vec3::new(x, 2., 1.)) < 0.00005)
        );
    }
}

#[test]
fn rotated_inset_preselection_survives_preview_and_changed_rows_cannot_commit() {
    for change in ["escape", "clear", "same owner"] {
        let mut t = sheet();
        t.click(5., 5.);
        let selection = t.app.selected.clone();
        let local = t.app.part_selection.as_ref().unwrap().split_owners();
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        start(&mut t, [1., 1., 0.]);
        assert_eq!(t.app.selected, selection);
        assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), local);
        t.click(3., 1.);
        t.hover([3., 2., 0.]);
        assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), local);
        if change == "escape" {
            t.key(Key::Escape);
            assert!(matches!(t.app.gesture, Gesture::Idle));
        } else {
            if change == "clear" {
                t.app.run(&t.ctx, Action::SelectNone);
                assert!(t.app.selected.is_empty());
            } else {
                t.app.select(selection.clone(), Modifiers::NONE);
                assert_eq!(t.app.selected, selection);
            }
            assert!(t.app.part_selection.is_none());
            t.process_input(t.pointer_events([3., 2., 0.], Modifiers::NONE));
        }
        assert_eq!(
            t.app.modeling.revision(),
            Some(revision.as_str()),
            "{change}"
        );
        assert_eq!(t.saved_scene(), before, "{change}");
    }
}

#[test]
fn rotated_inset_revision_change_cancels_or_rejects_the_old_last_click() {
    let mut t = sheet();
    let base = t.app.modeling.revision().unwrap().to_owned();
    start(&mut t, [1., 1., 0.]);
    t.click(3., 1.);
    t.app.edit(
        &t.ctx,
        json!({"op":"layer_add","name":"Other","folder":null}),
    );
    t.step(vec![]);
    let revision = t.app.modeling.revision().unwrap().to_owned();
    assert_ne!(revision, base);
    let before = t.saved_scene();
    t.process_input(t.pointer_events([3., 2., 0.], Modifiers::NONE));
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn rotated_inset_exact_half_turns_in_different_units_share_the_same_rim() {
    for angle in ["200grad", "-200grad", "1980deg", "=100grad*2"] {
        let mut t = sheet();
        let id = t.app.objects[0].id.clone();
        typed_base(&mut t);
        t.enter(&format!("1m;{angle}"));
        panel(
            &t,
            &id,
            [[1., 2., 0.], [3., 2., 0.], [3., 1., 0.], [1., 1., 0.]],
        );
    }
}

#[test]
fn rotated_inset_lost_tilt_cannot_leave_a_duplicate_or_cut_a_flat_panel() {
    for width in ["1m;0.0001", "1m;199.99999999999997grad"] {
        let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[6,6],"origin":[0,0,64]}]));
        start(&mut t, [1., 2., 64.]);
        t.hover([3., 2., 64.]);
        t.enter("2m;0");
        t.hover([3., 3., 64.]);
        refuse_tool_value(&mut t, width);
        assert_eq!(t.app.value_text, width);
        assert!(t.app.value_invalid);
    }
}

#[test]
fn rotated_inset_rejected_width_can_be_corrected_against_the_same_base() {
    let mut t = sheet();
    let id = t.app.objects[0].id.clone();
    typed_base(&mut t);
    refuse_tool_value(&mut t, "6m;0");
    assert_eq!(t.app.value_text, "6m;0");
    assert!(t.app.value_invalid);
    t.step(vec![]);
    t.enter("1m;180");
    panel(
        &t,
        &id,
        [[1., 2., 0.], [3., 2., 0.], [3., 1., 0.], [1., 1., 0.]],
    );
}

#[test]
fn rotated_inset_no_detached_fallback_for_an_outside_corner_or_blocked_far_edge() {
    let mut t = sheet();
    typed_base(&mut t);
    refuse_tool_value(&mut t, "6m;0");

    // All four corners lie on the support. Only the middle of the side
    // opposite the base crosses a hole or passes behind another face.
    for steps in [
        json!([{"op":"polygon","vertices":[[0,0],[6,0],[6,6],[0,6]],
            "holes":[[[2,2.75],[2,3.25],[2.5,3.25],[2.5,2.75]]]}]),
        json!([{"op":"rectangle","size":[6,6]},
            {"op":"rectangle","origin":[2,2.75,1],"size":[0.5,0.5]}]),
    ] {
        let mut t = InputTest::drawing(steps);
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        start(&mut t, [1., 1., 0.]);
        t.click(5., 1.);
        t.process_input(t.pointer_events([5., 3., 0.], Modifiers::NONE));
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn rotated_inset_closed_group_and_shared_definition_remain_intact() {
    let mut group = sheet();
    for _ in 0..3 {
        group.click(2., 2.);
    }
    group.app.run(&group.ctx, Action::MakeGroup);
    group.step(vec![]);
    group.app.run(&group.ctx, Action::SelectNone);
    let shared = InputTest::drawing(json!([
        {"op":"rectangle","as":"sheet","size":[6,6]},
        {"op":"make_component","target":{"ref":"sheet"}},
        {"op":"instance","target":{"ref":"sheet"},"origin":[7,0,0]}
    ]));
    for mut t in [group, shared] {
        let before = t.saved_scene();
        let rows = before["groups"].as_array().unwrap();
        assert!(rows.len() == 2 || rows[0]["children"].is_array());
        t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
        for at in [[1., 1., 0.], [3., 1., 0.], [3., 2., 0.]] {
            t.process_input(t.pointer_events(at, Modifiers::NONE));
            if t.app.error.is_some() || matches!(t.app.gesture, Gesture::Idle) {
                break;
            }
        }
        // A detached new object is allowed, never a partition of a
        // closed container or a change applied to both instances.
        let after = t.saved_scene();
        assert!(after["groups"].as_array().unwrap().starts_with(rows));
        assert!(
            after["protos"]
                .as_array()
                .unwrap()
                .starts_with(before["protos"].as_array().unwrap())
        );
    }
}
