// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/rotated_rectangle.py::_capture_plane and _commit bind drawing
//! to the picked plane. A group must also retain its own editable mesh.
use super::*;
use glam::DVec3;

const TOOL: Action = Action::Tool(Tool::RotatedRectangle);

fn enter(t: &mut InputTest, x: f32) {
    t.time += 0.8;
    t.click(x, 2.);
    t.click(x, 2.);
    assert_eq!(t.app.edit_path.len(), 1);
}

fn panel(t: &InputTest, id: &str, origin: DVec3, width: DVec3) {
    let src = t.app.viewport.copy_source(id).unwrap();
    assert_eq!(src.internal_face_edges(&[0, 1]).unwrap().len(), 4);
    let corners = [
        origin,
        origin + DVec3::X,
        origin + DVec3::X + width,
        origin + width,
    ];
    assert!((0..2).any(|face| corners.iter().all(|&corner| {
        src.face_corners(face)
            .any(|p| DVec3::from(p).distance(corner) < 0.00005)
    })));
}

#[test]
fn rotated_scope_double_click_group_splits_only_the_original_child() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[6,6]},
        {"op":"rectangle","origin":[7,0,0],"size":[1,1]}
    ]));
    for _ in 0..3 {
        t.click(2., 2.);
    }
    regroup_shortcut(&mut t, Key::G, false);
    enter(&mut t, 2.);
    assert!(t.app.edit_instances.is_none());
    assert!(t.app.enabled(TOOL, &t.ctx));
    let path = t.app.edit_path.clone();
    let id = t.app.objects[0].id.clone();
    let before = t.saved_scene();
    let flat = t.edges();
    t.app.run(&t.ctx, TOOL);
    t.click(1., 2.);
    t.hover([2., 2., 0.]);
    t.enter("1m;0");
    t.hover([2., 3., 0.]);
    t.enter("1m;180");
    let split = t.saved_scene();
    // The edited child gains the split lineage, but it must keep its
    // original occurrence and leave the independent neighbour untouched.
    let mut expected = before["groups"].clone();
    let ext = &split["groups"][0]["children"][0]["ext"];
    assert_eq!(ext["formo.topology.v1"][0]["output"], json!([8, 8, 2]));
    expected[0]["children"][0]["ext"] = ext.clone();
    assert_eq!(split["groups"], expected);
    let peer = before["groups"][1]["proto"].as_u64().unwrap() as usize;
    assert_eq!(split["protos"][peer], before["protos"][peer]);
    assert_eq!(t.app.edit_path, path);
    assert_eq!(t.app.objects.len(), 1);
    let check = |t: &InputTest| panel(t, &id, DVec3::new(1., 2., 0.), DVec3::NEG_Y);
    check(&t);
    t.history(flat);
    assert_eq!(t.app.edit_path, path);
    assert_eq!(t.saved_scene(), split);
    t.key(Key::Space);
    t.key(Key::Escape);
    assert!(t.app.edit_path.is_empty());
    t.reopen();
    assert_eq!(t.saved_scene(), split);
    t.view(crate::viewport::CubeFace::Top);
    enter(&mut t, 4.);
    check(&t);
}

#[test]
fn rotated_scope_shared_definition_rejects_tool_at_both_occurrences() {
    for x in [2., 9.] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","as":"sheet","size":[6,6]},
            {"op":"make_component","target":{"ref":"sheet"}},
            {"op":"instance","target":{"ref":"sheet"},"origin":[7,0,0]}
        ]));
        let before = t.saved_scene();
        let rev = t.app.modeling.revision().unwrap().to_owned();
        enter(&mut t, x);
        assert_eq!(t.app.edit_instances, Some(2));
        assert!(!t.app.enabled(TOOL, &t.ctx));
        t.app.run(&t.ctx, TOOL);
        assert_eq!(t.app.tool, Tool::Select);
        assert_eq!(t.app.modeling.revision(), Some(rev.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn rotated_scope_locked_plane_cannot_lay_a_second_sheet_on_the_support() {
    for lock_first in [false, true] {
        let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]));
        let before = t.saved_scene();
        t.app.run(&t.ctx, TOOL);
        if lock_first {
            t.key(Key::ArrowLeft);
        }
        t.click(1., 2.);
        if !lock_first {
            t.key(Key::ArrowLeft);
        }
        t.enter("1m;0");
        let Gesture::Sketch {
            start,
            second: Some(end),
        } = &t.app.gesture
        else {
            panic!("missing locked base");
        };
        let base = glam::Vec3::from(*end) - glam::Vec3::from(start.position);
        assert!(base.distance(glam::Vec3::X) < 0.00005);
        assert_eq!(start.normal, [0., 1., 0.]);
        // On XZ, width zero is -Z. A quarter turn around +X returns to +Y.
        let dir = t.app.viewport.rotated_rectangle_direction(*start, Some(*end), 90.).unwrap();
        assert!(dir.distance(DVec3::Y) < 1e-10);
        refuse_tool_value(&mut t, "1m;90");
        assert!(t.app.value_invalid);
        assert_eq!(t.app.value_text, "1m;90");
        t.step(vec![]);
        t.enter("1m;45");
        assert_eq!(t.app.objects.len(), 2);
        assert_eq!(t.saved_scene()["protos"][0], before["protos"][0]);
        let offset = std::f32::consts::FRAC_1_SQRT_2;
        let edges = t.edges();
        assert_eq!(edges.len(), 8);
        for x in [1., 2.] {
            let far = glam::Vec3::new(x, 2. + offset, -offset);
            assert!(
                edges
                    .iter()
                    .flatten()
                    .any(|p| glam::Vec3::from(*p).distance(far) < 0.00005)
            );
        }
    }
}

fn locked_border_start(t: &mut InputTest) {
    t.app.run(&t.ctx, TOOL);
    t.key(Key::ArrowLeft);
    // Snap to the midpoint from just inside the sheet so the original
    // support is known even when the ray on the exact rim would miss it.
    t.click(3., 0.01);
    let Gesture::Sketch {
        start,
        second: None,
    } = &t.app.gesture
    else {
        panic!("missing locked border corner");
    };
    assert_eq!(start.position, [3., 0., 0.]);
    assert_eq!(start.normal, [0., 1., 0.]);
    assert!(t.app.plane.locked());
}

#[test]
fn rotated_scope_border_unlock_restores_the_original_sheet_and_one_split() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]));
    let id = t.app.objects[0].id.clone();
    let before = t.saved_scene();
    locked_border_start(&mut t);
    t.key(Key::ArrowLeft);
    assert!(!t.app.plane.locked());
    t.enter("1.5m;0");
    assert_eq!(t.saved_scene(), before);
    t.enter("1m;0");
    let split = t.saved_scene();
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    let source = t.app.viewport.copy_source(&id).unwrap();
    assert_eq!(source.internal_face_edges(&[0, 1]).unwrap().len(), 3);
    assert_eq!(t.edges().len(), 9);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), split);
}

#[test]
fn rotated_scope_border_lock_rejects_a_width_folded_back_onto_the_sheet() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]));
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    locked_border_start(&mut t);
    t.enter("1.5m;0");
    // On locked XZ a quarter turn puts the width along +Y, on the sheet.
    refuse_tool_value(&mut t, "1m;90");
    assert!(t.app.value_invalid);
    assert_eq!(t.app.value_text, "1m;90");
    assert!(matches!(
        t.app.gesture,
        Gesture::Sketch {
            second: Some(_),
            ..
        }
    ));
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
}

fn slope(center: bool) -> InputTest {
    let t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[6,0,0],[6,4.8,3.6],[0,4.8,3.6]],"faces":[[[0,1,2,3]]]
    }}]));
    t.ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("drawing-inference-options"),
            crate::sketch::InferenceOptions {
                face_center: center,
                ..Default::default()
            },
        )
    });
    t
}

#[test]
fn rotated_scope_inclined_face_center_snap_recovers_the_original_support() {
    let midpoint = DVec3::new(3., 2.4, 1.8);
    for center in [false, true] {
        let mut t = slope(center);
        let id = t.app.objects[0].id.clone();
        t.app.run(&t.ctx, TOOL);
        // Close enough to snap, far enough to distinguish the free hit.
        let cursor = [3.02, 2.4, 1.8];
        t.hover(cursor);
        let hit = DVec3::from(t.app.value_point.unwrap().position);
        assert_eq!(hit.distance(midpoint) < 0.00005, center, "{hit:?}");
        let source = t.app.viewport.copy_source(&id).unwrap();
        let [origin, normal] = source.plane(0).unwrap();
        let height = (hit - DVec3::from(origin)).dot(DVec3::from(normal));
        assert!(height.abs() < 1e-10, "{hit:?} offset {height}");
        t.point(cursor);
        let Gesture::Sketch { start, .. } = &t.app.gesture else {
            panic!("missing first corner");
        };
        assert_eq!(start.position, hit.as_vec3().to_array());
        t.enter("1m;0");
        t.enter("1m;0");
        let width = DVec3::new(0., 0.8, 0.6);
        panel(&t, &id, hit, width);
        let after = t.saved_scene();
        t.reopen();
        assert_eq!(t.saved_scene(), after);
        panel(&t, &id, hit, width);
    }
}

#[test]
fn rotated_scope_releasing_a_plane_lock_restores_the_inclined_support() {
    for lock_first in [false, true] {
        let mut t = slope(false);
        let id = t.app.objects[0].id.clone();
        t.app.run(&t.ctx, TOOL);
        if lock_first {
            t.key(Key::ArrowUp);
        }
        t.point([2., 1.6, 1.2]);
        if !lock_first {
            t.key(Key::ArrowUp);
        }
        assert!(t.app.plane.locked());
        t.key(Key::ArrowUp);
        assert!(!t.app.plane.locked());
        t.enter("1m;0");
        t.enter("1m;0");
        assert_eq!(t.app.objects.len(), 1);
        panel(&t, &id, DVec3::new(2., 1.6, 1.2), DVec3::new(0., 0.8, 0.6));
    }
}
