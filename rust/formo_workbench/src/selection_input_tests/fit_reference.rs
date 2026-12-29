// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn shortcut(t: &mut InputTest) {
    let modifiers = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::ALT;
    let events = [true, false].map(|pressed| Input::Key {
        key: Key::Z,
        physical_key: Some(Key::Z),
        pressed,
        repeat: false,
        modifiers,
    });
    t.with_modifiers(events.into(), false, modifiers);
    t.step(vec![]);
}

fn apply(t: &mut InputTest, step: serde_json::Value) {
    let req = serde_json::from_value(json!({
        "version":1,"action":"apply","unit":"m","steps":[step]
    }))
    .unwrap();
    t.app.submit_native(
        &t.ctx,
        req,
        crate::api::Update::Edited {
            select_result: false,
            line: false,
        },
    );
    t.step(vec![]);
}

fn sloped() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"define_layer","name":"Scans"},
        {"op":"activate_layer","name":"Scans"}
    ]));
    apply(
        &mut t,
        json!({"op":"place_reference_image","name":"Survey","origin":[1,2,0],
            "u":[4,0,3],"v":[0,2.5,0],
            "image":{"pixels":[2,1],"metres":[5,2.5],"rgba":"/wAA/wAA//8="}}),
    );
    t.app.chinese = false;
    t.app.viewport.fit();
    t.step(vec![]);
    t.point([3., 3.25, 1.5]);
    assert!(t.app.current_reference().is_some());
    t
}

#[test]
fn fit_reference_sloped_shortcut_and_context_frame_the_world_corners() {
    let mut t = sloped();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let selected = t.app.reference_selection().to_vec();
    assert!(t.app.selected.is_empty());
    assert!(t.app.enabled(Action::FitSelection, &t.ctx));
    let center = [3., 3.25, 1.5];
    shortcut(&mut t);
    let camera = t.app.viewport.camera_pose();
    assert_eq!(camera.target, center);
    for corner in [[1., 2., 0.], [5., 2., 3.], [1., 4.5, 0.], [5., 4.5, 3.]] {
        assert!(t.app.viewport.replay_position(corner).is_some());
    }
    t.key(Key::F2);
    assert_ne!(t.app.viewport.camera_pose().target, center);
    t.context_item([3., 3.25, 1.5], "Zoom to Selection");
    assert_eq!(t.app.viewport.camera_pose(), camera);
    assert!(t.app.reference_selection() == selected);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn fit_reference_context_frames_only_the_selected_pair_in_reverse_order() {
    let mut t = reference_set_fixture();
    t.app.chinese = false;
    apply(
        &mut t,
        json!({"op":"place_reference_image","name":"Far","origin":[10,0,0],
            "u":[1,0,0],"v":[0,0.5,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}),
    );
    t.app.viewport.fit();
    t.step(vec![]);
    let before = t.saved_scene();
    t.click(1.75, 1.);
    t.modified(0.5, 1., Modifiers::CTRL);
    let selected = t.app.reference_selection().to_vec();
    assert_eq!(selected.len(), 2);
    t.context_item([1.75, 1., 0.], "Zoom to Selection");
    assert_eq!(t.app.viewport.camera_pose().target, [1.125, 1., 0.]);
    assert!(t.app.reference_selection() == selected);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn fit_reference_multi_zoom_skips_locked_panes_and_keeps_redo() {
    let mut t = reference_set_fixture();
    apply(&mut t, json!({"op":"define_layer","name":"Redo"}));
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert!(t.app.can_redo);
    t.click(0.5, 1.);
    t.modified(1.75, 1., Modifiers::CTRL);
    let selected = t.app.reference_selection().to_vec();
    assert_eq!(selected.len(), 2);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let panes = |t: &InputTest| t.app.capture_native_view().layout.unwrap()["panes"].clone();
    t.app.read_view_home(json!({"layout":"four"}));
    t.step(vec![]);
    let mut initial = panes(&t);
    initial[2]["locked"] = json!(true);
    t.app
        .read_view_home(json!({"layout":"four","panes":initial}));
    t.step(vec![]);
    let initial = panes(&t);
    shortcut(&mut t);
    let framed = panes(&t);
    for i in [0, 1, 3] {
        assert_eq!(framed[i]["camera"]["target"], json!([1.125, 1., 0.]));
        for key in ["yaw", "pitch", "perspective", "roll_deg"] {
            assert_eq!(framed[i]["camera"][key], initial[i]["camera"][key]);
        }
    }
    assert_eq!(framed[2], initial[2]);
    assert!(t.app.reference_selection() == selected);
    assert!(t.app.can_redo);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn fit_reference_locked_camera_and_invalidated_pictures_never_reframe() {
    let mut t = sloped();
    t.app.viewport.locked = true;
    let pose = t.app.viewport.camera_pose();
    assert!(!t.app.enabled(Action::FitSelection, &t.ctx));
    shortcut(&mut t);
    assert_eq!(t.app.viewport.camera_pose(), pose);
    for edit in [
        json!({"op":"set_reference_lock","material":"Survey","locked":true}),
        json!({"op":"set_layer_state","name":"Scans","visible":false}),
        json!({"op":"define_layer","name":"Revision"}),
    ] {
        let mut t = sloped();
        let stale = t.app.reference_selection().to_vec();
        apply(&mut t, edit);
        // An old menu binding cannot fall back to a partial or previous pick.
        t.app.reference_image.selected = stale;
        assert!(t.app.reference_selection().is_empty());
        let pose = t.app.viewport.camera_pose();
        assert!(!t.app.enabled(Action::FitSelection, &t.ctx));
        shortcut(&mut t);
        assert_eq!(t.app.viewport.camera_pose(), pose);
    }
}

#[test]
fn fit_reference_projection_switch_keeps_the_unselected_camera_pivot() {
    let mut t = sloped();
    let mut control = sloped();
    control.app.run(&control.ctx, Action::SelectNone);
    assert!(control.app.reference_selection().is_empty());
    for mode in [Action::Perspective, Action::TwoPoint, Action::Parallel] {
        t.app.run(&t.ctx, mode);
        control.app.run(&control.ctx, mode);
        assert_eq!(
            t.app.viewport.camera_pose(),
            control.app.viewport.camera_pose()
        );
        assert!(t.app.current_reference().is_some());
    }
}
