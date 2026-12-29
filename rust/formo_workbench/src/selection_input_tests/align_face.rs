// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ tests/test_context_menu_reverse.py:97–169 uses the
//! oriented face, not the camera-facing triangle or the cursor hit.
use super::*;

fn face_menu(t: &mut InputTest, at: [f32; 3]) -> bool {
    let marker = egui::Id::new("qa-context-align-face");
    t.ctx.data_mut(|d| d.remove::<egui::Pos2>(marker));
    let pos = t.app.viewport.replay_position(at).unwrap();
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(
        [true, false]
            .map(|pressed| Input::PointerButton {
                pos,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            })
            .to_vec(),
    );
    t.step(vec![]);
    t.step(vec![]);
    assert!(egui::Popup::is_any_open(&t.ctx));
    t.ctx.data(|d| d.get_temp::<egui::Pos2>(marker).is_some())
}

fn align(t: &mut InputTest, at: [f32; 3], center: [f32; 3], normal: [f32; 3]) {
    use glam::Vec3;
    let original = t.app.viewport.camera_pose();
    let path = t.app.python_console.edit_ids.clone();
    let scene = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let history = (t.app.can_undo, t.app.can_redo);
    let selection = |t: &InputTest| {
        let pick = t.app.part_selection.as_ref().unwrap();
        assert!(pick.matches(&t.app.selected));
        assert_eq!(pick.counts()[2], 1);
        (pick.split_owners(), pick.grip.anchor.position)
    };
    let prior = t.app.part_selection.as_ref().map(|_| selection(t));
    assert!(face_menu(t, at), "missing Align View at {at:?}");
    let picked = selection(t);
    if let Some(prior) = prior {
        assert_eq!(picked, prior);
    }
    t.menu_item(if t.app.chinese {
        "对齐视图"
    } else {
        "Align View"
    });
    let pose = t.app.viewport.camera_pose();
    assert!(
        Vec3::from(pose.target).distance(Vec3::from(center)) < 1e-5,
        "{pose:?}"
    );
    let forward = (Vec3::from(pose.target) - Vec3::from(pose.eye())).normalize();
    assert!(
        forward.dot(Vec3::from(normal).normalize()) < -0.99999,
        "{pose:?}"
    );
    assert!((pose.distance - original.distance).abs() < 1e-5);
    assert!((pose.fov_deg - original.fov_deg).abs() < 1e-4);
    assert_eq!(pose.perspective, original.perspective);
    assert!(!pose.lens.two_point);
    assert_eq!(selection(t), picked);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!((t.app.can_undo, t.app.can_redo), history);
    assert_eq!(t.saved_scene(), scene);
}

#[test]
fn align_face_sloped_plane_keeps_distance_and_converts_only_two_point() {
    for projection in [Action::Parallel, Action::Perspective, Action::TwoPoint] {
        let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[6,0,0],[4,4,4],[0,4,4]],"faces":[[[0,1,2,3]]]
        }}]));
        t.app.chinese = false;
        t.app.run(&t.ctx, projection);
        t.step(vec![]);
        assert_eq!(t.app.viewport.two_point(), projection == Action::TwoPoint);
        assert_eq!(t.app.viewport.perspective(), projection != Action::Parallel);
        // The face's vertex mean differs from its bounding-box center.
        align(&mut t, [3., 1.5, 1.5], [2.5, 2., 2.], [0., -1., 1.]);
    }
}

#[test]
fn align_face_back_side_double_click_keeps_both_rings_but_aims_at_outer_mean() {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[6,0,0],[6,4,0],[0,4,0],
                  [1,1,0],[1,2,0],[2,2,0],[2,1,0]],
        "faces":[[[0,3,2,1],[4,7,6,5]]]
    }}]));
    t.app.chinese = true;
    t.click(4., 2.);
    t.click(4., 2.);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 8, 1]);
    align(&mut t, [4., 2., 0.], [3., 2., 0.], [0., 0., -1.]);
}

#[test]
fn align_face_component_in_rotated_parent_uses_the_occurrence_world_plane() {
    let mut t = InputTest::drawing(json!([
        {"op":"build_mesh","as":"panel","mesh":{
            "points":[[0,0,0],[2,0,0],[2,2,2],[0,2,2]],"faces":[[[0,1,2,3]]]
        }},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"place_assembly","as":"room","name":"Room","origin":[5,0,0],"children":[
            {"op":"instance","target":{"ref":"panel"},"origin":[0,0,0]}
        ]},
        {"op":"rotate","target":{"ref":"room"},"axis":"z","pivot":[5,0,0],"degrees":90}
    ]));
    t.app.chinese = false;
    for depth in 1..=2 {
        t.time += 0.8;
        t.point([4., 1., 1.]);
        t.point([4., 1., 1.]);
        assert_eq!(t.app.python_console.edit_ids.len(), depth);
    }
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    t.point([4., 1., 1.]);
    align(&mut t, [4., 1., 1.], [4., 1., 1.], [1., 0., 1.]);
}

#[test]
fn align_face_preserves_the_other_pane_and_obeys_view_lock() {
    let mut t = InputTest::new();
    t.app.chinese = false;
    t.app.read_view_home(json!({"layout":"two"}));
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    let active = t.app.viewport.slot();
    let other = if active == 0 { 1 } else { 0 };
    let untouched = t.app.lookup_pane(other).unwrap().camera_pose();
    t.click(0.5, 0.5);
    t.app.run(&t.ctx, Action::LockView);
    t.step(vec![]);
    assert!(t.app.viewport.locked);
    let locked = t.app.viewport.camera_pose();
    assert!(!face_menu(&mut t, [0.5, 0.5, 0.]));
    t.key(Key::Escape);
    t.step(vec![]);
    assert_eq!(t.app.viewport.camera_pose(), locked);
    t.app.run(&t.ctx, Action::LockView);
    t.step(vec![]);
    align(&mut t, [0.5, 0.5, 0.], [0.5, 0.5, 0.], [0., 0., 1.]);
    assert_eq!(t.app.viewport.slot(), active);
    assert_eq!(t.app.lookup_pane(other).unwrap().camera_pose(), untouched);
}

#[test]
fn align_face_texture_submenu_opens_the_original_face_on_a_short_viewport() {
    let mut t = InputTest::new();
    t.click(0.5, 0.5);
    t.app.test_material_image(&t.ctx, "Stripe", [0.4, 0.4]);
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    let revision = t.app.modeling.revision().unwrap().to_owned();
    assert!(face_menu(&mut t, [0.55, 0.55, 0.]));
    for name in ["qa-uv-submenu", "qa-uv-open"] {
        for phase in 0..3 {
            let pos = t.ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(name)))
                .unwrap_or_else(|| panic!("missing visible target {name} at {phase}"));
            let mut events = vec![Input::PointerMoved(pos)];
            if phase != 0 {
                events.push(pin_button(pos, phase == 1, Modifiers::NONE));
            }
            t.step(events);
        }
        t.step(vec![]);
        t.step(vec![]);
    }
    let pins = t.app.texture_position.preview().expect("texture preview");
    assert_eq!(pins.face, Some(0));
    assert!(!pins.back);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
}

#[test]
fn align_face_is_absent_for_an_edge_or_two_faces() {
    for edge in [true, false] {
        let mut t = InputTest::new();
        let x = if edge { 1. } else { 0.5 };
        t.click(x, 0.5);
        if !edge {
            t.modified(1.5, 0.5, Modifiers::CTRL);
        }
        let before = t.app.viewport.camera_pose();
        let rows = t.app.part_selection.as_ref().unwrap().split_owners();
        assert!(!face_menu(&mut t, [x, 0.5, 0.]));
        t.key(Key::Escape);
        t.step(vec![]);
        assert_eq!(t.app.viewport.camera_pose(), before);
        assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), rows);
    }
}
