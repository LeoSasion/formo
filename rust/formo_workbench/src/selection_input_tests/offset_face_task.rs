// SPDX-License-Identifier: GPL-3.0-or-later
//! Cabinet panel and offset repetition through the workbench's normal event path.
use super::*;
use crate::viewport::CubeFace;

fn has_corner(t: &InputTest, at: [f32; 3]) -> bool {
    t.edges()
        .iter()
        .flatten()
        .any(|&p| glam::Vec3::from(p).distance(glam::Vec3::from(at)) < 0.00005)
}

#[test]
fn offset_face_task_side_frame_recess_and_brush_survive_history_and_reopen() {
    // Only the paint is supplied: R, P, F, P and B all target actual picks.
    let mut t = InputTest::drawing(json!([
        {"op":"define_material","name":"Clay","rgb":[160,80,40]}
    ]));
    t.key(Key::R);
    t.click(0., 0.);
    t.hover([0.8, 0.25, 0.]);
    t.enter("2m;250mm");
    t.view(CubeFace::Top);
    t.key(Key::P);
    t.point([1., 0.125, 0.]);
    t.enter("+2m");
    t.view(CubeFace::Front);
    let id = t.app.objects[0].id.clone();
    let slab = t.edges();
    assert_eq!(slab.len(), 12);

    t.key(Key::F);
    t.point([0.07, 0., 1.]);
    assert!(matches!(&t.app.gesture, Gesture::Offset { reference, .. }
        if reference.panel.is_some_and(|i| i != 0)));
    t.hover([0.15, 0., 1.]);
    check_status_value(&mut t, "0.15 m");
    assert_eq!(t.edges(), slab);
    t.enter("+150mm");
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    assert_eq!(t.edges().len(), 16);
    assert!(has_corner(&t, [0.15, 0., 0.15]));
    assert!(has_corner(&t, [1.85, 0., 1.85]));
    t.history(slab);

    let frame = t.edges();
    t.key(Key::P);
    t.point([1., 0., 1.]);
    t.enter("-50mm");
    assert!(has_corner(&t, [0.15, 0.05, 0.15]));
    assert!(has_corner(&t, [1.85, 0., 1.85]));
    t.history(frame);
    let unpainted = t.saved_scene();
    t.key(Key::B);
    t.app.paint_material = Some("Clay".into());
    t.point([1., 0.05, 1.]);
    let painted = t.saved_scene();
    let faces = painted["protos"][0]["faces"].as_array().unwrap();
    assert_eq!(faces.iter().filter(|f| f["mat"] == "Clay").count(), 1);
    assert!(faces.iter().all(|f| f["back"]["mat"] != "Clay"));
    t.app.run(&t.ctx, Action::Undo);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), unpainted);
    t.app.run(&t.ctx, Action::Redo);
    t.step(vec![]);
    t.reopen();
    assert_eq!(t.saved_scene(), painted);
    t.view(CubeFace::Front);
    t.key(Key::B);
    t.pointer([1., 0.05, 1.], Modifiers::ALT);
    assert_eq!(t.app.paint_material.as_deref(), Some("Clay"));
    t.pointer([0.075, 0., 1.], Modifiers::ALT);
    assert!(
        t.app.paint_material.is_none(),
        "frame must remain unpainted"
    );
}

#[test]
fn offset_face_task_double_click_uses_last_success_not_the_cursor_gap() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,3]}]));
    t.key(Key::F);
    t.click(0.05, 1.5);
    t.enter("+200mm");
    assert_eq!(t.app.last_offset, Some(0.2));
    let before = t.edges();
    t.time += 0.8;
    t.click(0.7, 1.2);
    t.hover([0.9, 1.2, 0.]);
    t.key(Key::Escape);
    assert_eq!(t.edges(), before);
    t.time += 0.8;
    t.click(0.7, 1.2);
    t.click(0.7, 1.2);
    t.step(vec![]);
    assert_eq!(t.edges().len(), 12);
    assert!(has_corner(&t, [0.4, 0.4, 0.]));
    assert!(!has_corner(&t, [0.7, 0.7, 0.]));
    t.history(before);
    t.reopen();
    assert!(t.app.last_offset.is_none());
}

fn box_front() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"base","size":[2,1]},
        {"op":"extrude","target":{"ref":"base"},"height":2}
    ]));
    t.view(CubeFace::Front);
    t.key(Key::F);
    t.point([0.05, 0., 1.]);
    t
}

#[test]
fn offset_face_task_click_and_changed_target_do_not_reuse_a_stale_pick() {
    for change in ["mouse", "clear", "revision", "behind", "outward"] {
        let mut t = box_front();
        assert!(matches!(t.app.gesture, Gesture::Offset { .. }));
        match change {
            "clear" => t.app.run(&t.ctx, Action::SelectNone),
            "revision" => {
                t.app.edit(
                    &t.ctx,
                    json!({"op":"layer_add","name":"Other","folder":null}),
                );
                t.step(vec![]);
            }
            "behind" => t.view(CubeFace::Back),
            _ => {}
        }
        let before = t.saved_scene();
        let base = t.app.modeling.revision().unwrap().to_owned();
        let x = if change == "outward" { -0.04 } else { 0.25 };
        t.process_input(t.pointer_events([x, 0., 1.], Modifiers::NONE));
        t.process_input(vec![]);
        if change == "mouse" {
            assert!(t.app.error.is_none(), "{:?}", t.app.error);
            assert!(has_corner(&t, [0.25, 0., 0.25]));
        } else {
            assert_eq!(t.saved_scene(), before, "{change}");
            assert_eq!(t.app.modeling.revision(), Some(base.as_str()), "{change}");
            assert!(t.app.last_offset.is_none());
        }
    }
}

#[test]
fn offset_face_task_hidden_edge_and_occluded_side_of_inset_are_not_bypassed() {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
        "edges":[[0,1]],"hidden":[0],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
    }}]));
    let before = t.saved_scene();
    t.key(Key::F);
    t.process_input(t.pointer_events([0.2, 0.5, 0.], Modifiers::NONE));
    assert!(matches!(t.app.gesture, Gesture::Idle));
    assert_eq!(t.saved_scene(), before);

    // A narrow sheet hides part of the upper stroke, not any of its corners.
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"base","size":[2,2]},
        {"op":"extrude","target":{"ref":"base"},"height":1},
        {"op":"rectangle","origin":[0.57,1.7,1.3],"size":[0.05,0.1]}
    ]));
    let before = t.saved_scene();
    t.key(Key::F);
    t.point([0.05, 1., 1.]);
    assert!(matches!(t.app.gesture, Gesture::Offset { .. }));
    t.process_input(t.pointer_events([0.25, 1., 1.], Modifiers::NONE));
    t.process_input(vec![]);
    assert!(t.app.error.is_some());
    assert_eq!(t.saved_scene(), before);
    assert!(t.app.last_offset.is_none());
}
