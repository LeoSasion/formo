// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn open_jamb_for_move() -> InputTest {
    // Same through cut as mixed_guide_opening_tracks_both_skins_and_uses_the_world_axis.
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"block","size":[4,0.2]},
        {"op":"extrude","target":{"ref":"block"},"height":3},
        {"op":"edit_topology","target":{"ref":"block"},"edit":{"kind":"inset_rectangle","face":2,
            "corners":[[1.4,0,0.9],[2.6,0,2.4]]}},
        {"op":"edit_topology","target":{"ref":"block"},"edit":{"kind":"pull_face","face":6,"distance":-0.2}}
    ]));
    t.view(crate::viewport::CubeFace::Front);
    assert!(t.app.selected.is_empty());
    t
}

#[test]
fn context_opening_copy_toggle_preserves_the_precise_inferred_base() {
    let mut t = open_jamb_for_move();
    t.key(Key::M);
    close_endpoint_context(&mut t, [2.6, 0., 1.65]);
    t.point([0., 0., 1.5]);
    let Gesture::MoveBoundary { grip, .. } = &mut t.app.gesture else {
        panic!("expected the opening grip");
    };
    // A resolved intersection need not have an exact f32 representation.
    let point = crate::viewport::PlaneAnchor {
        position: [0.123_456_789, 0., 1.5],
        normal: [0., -1., 0.],
        x_hint: Some([1., 0., 0.]),
    };
    grip.rebase(point);
    let before = t.saved_scene();
    for _ in 0..2 {
        crate::CONTROL_PRESS.set(true);
        t.step(vec![]);
        let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
            panic!("expected a linked copy");
        };
        assert_eq!(grip.anchor.position, point.position);
        assert_eq!(grip.anchor.normal, point.normal);
        assert_eq!(grip.anchor.x_hint, point.x_hint);
        crate::CONTROL_PRESS.set(true);
        t.step(vec![]);
        assert!(matches!(t.app.gesture, Gesture::MoveBoundary { .. }));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn context_opening_m_keeps_the_picked_jamb_and_a_different_base_across_ctrl() {
    let mut t = open_jamb_for_move();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let mut expected = t.edges();
    t.key(Key::M);
    close_endpoint_context(&mut t, [2.6, 0., 1.65]);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    let selected = t.app.part_selection.clone().unwrap();
    assert_eq!(selected.counts(), [0, 1, 0]);
    let jamb = selected.edges[0];

    // The midpoint of the outside wall edge is a grip, not a new selection.
    let base = [0., 0., 1.5];
    t.point(base);
    let check = |t: &InputTest| {
        let Gesture::MoveBoundary { grip, .. } = &t.app.gesture else {
            panic!("expected a constrained opening move");
        };
        assert!(!grip.divider());
        assert_eq!(grip.edge, jamb);
        assert!(grip.distance(glam::Vec3::from_array(base)).abs() < 1e-6);
        assert_eq!(
            t.app.part_selection.as_ref().unwrap().split_owners(),
            selected.split_owners()
        );
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
        assert!(!t.app.alternate_mode);
    };
    check(&t);
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    assert!(t.app.alternate_mode);
    let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
        panic!("expected the original edge in copy mode");
    };
    assert_eq!(grip.index, jamb);
    assert_eq!(grip.kind, "edge");
    assert!(
        (glam::DVec3::from(grip.anchor.position) - glam::Vec3::from_array(base).as_dvec3())
            .length()
            < 1e-6
    );
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    check(&t);

    // Move only the two ends of the jamb on each skin, including its reveals.
    for y in [0., 0.2] {
        for z in [0.9, 2.4] {
            assert!(expected.iter().flatten().any(|p| *p == [2.6, y, z]));
        }
    }
    for p in expected.iter_mut().flatten() {
        if p[0] == 2.6 {
            p[0] += 0.125;
        }
    }
    t.enter("+125mm");
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), moved);
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}
