// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise C and P through the real workbench event dispatch, including
//! the difference between an independent blank disk and an inset on a plate.
use super::*;
use crate::viewport::CubeFace;

fn rings(t: &InputTest, faces: usize, edges: usize) -> std::collections::BTreeMap<u64, usize> {
    let scene = t.saved_scene();
    assert_eq!(scene["protos"].as_array().unwrap().len(), 1);
    let mesh = &scene["protos"][0];
    assert_eq!(mesh["faces"].as_array().unwrap().len(), faces);
    let lines = mesh["edges"].as_array().unwrap();
    assert_eq!(lines.len(), edges);
    let mut curves = std::collections::BTreeMap::new();
    for edge in lines {
        if let Some(curve) = edge["curve"].as_u64() {
            *curves.entry(curve).or_default() += 1;
        }
    }
    curves
}

fn through_plate(t: &mut InputTest, center: [f32; 3], sides: usize) {
    let rings_before = rings(t, 7, 12 + sides);
    assert_eq!(rings_before.len(), 1);
    let (&original, &count) = rings_before.first_key_value().unwrap();
    assert_eq!(count, sides);

    let before = t.edges();
    t.key(Key::P);
    t.point(center);
    assert!(
        matches!(&t.app.gesture, Gesture::Extrude { stop: Some(s), .. }
        if s.through_only && (s.depth_m - 0.2).abs() < 0.00005)
    );
    t.enter("-200mm");
    let after = rings(t, 6 + sides, 12 + 3 * sides);
    assert_eq!(after.len(), 2);
    assert_eq!(after.get(&original), Some(&sides));
    assert!(after.values().all(|&n| n == sides));
    let through = t.saved_scene();
    t.history(before);
    assert_eq!(t.saved_scene(), through);
    t.reopen();
    assert_eq!(t.saved_scene(), through);
}

#[test]
fn plate_task_top_r_p_c_p_preserves_both_curve_identities() {
    let mut t = InputTest::drawing(json!([]));
    t.key(Key::R);
    t.click(0., 0.);
    t.hover([0.8, 0.5, 0.]);
    t.enter("2m;2m");
    t.view(CubeFace::Top);
    t.key(Key::P);
    t.point([1., 1., 0.]);
    t.enter("+200mm");
    t.view(CubeFace::Top);
    let center = [1., 1., 0.2];
    let before = t.edges();
    assert_eq!(before.len(), 12);
    let id = t.app.objects[0].id.clone();
    t.key(Key::C);
    t.enter("24s");
    t.point(center);
    assert!(matches!(t.app.gesture, Gesture::Drawing(_, Some(_))));
    t.hover([1.4, 1., 0.2]);
    assert_eq!(before, t.edges());
    t.enter("250mm");
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, id);
    assert!(
        t.edges()
            .iter()
            .flatten()
            .any(|&p| glam::Vec3::from(p).distance(glam::Vec3::new(1.25, 1., 0.2)) < 0.00005)
    );
    t.history(before);
    through_plate(&mut t, center, 24);
}

#[test]
fn plate_task_front_mouse_rim_and_reopen_before_push() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"base","size":[2,0.2]},
        {"op":"extrude","target":{"ref":"base"},"height":2}
    ]));
    t.view(CubeFace::Front);
    t.key(Key::C);
    t.enter("16s");
    let center = [1., 0., 1.];
    t.point(center);
    assert!(matches!(&t.app.gesture, Gesture::Drawing(anchor, Some(_))
        if anchor.normal[1].abs() > 0.999));
    t.point([1.35, 0., 1.]);
    let split = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), split);
    t.view(CubeFace::Front);
    through_plate(&mut t, center, 16);
}

#[test]
fn plate_task_stale_cancel_or_hidden_arc_never_adds_a_free_disk() {
    for case in ["cancel", "revision", "back", "outside", "occlusion"] {
        let mut steps = json!([
            {"op":"rectangle","as":"base","size":[2,2]},
            {"op":"extrude","target":{"ref":"base"},"height":0.2}
        ]);
        if case == "occlusion" {
            // A small cover midway between two vertices of a 24-sided circle.
            // Neither the center nor the radius endpoint is underneath.
            steps.as_array_mut().unwrap().push(json!({
                "op":"rectangle","origin":[0.925,1.48,0.35],"size":[0.02,0.025]
            }));
        }
        let mut t = InputTest::drawing(steps);
        t.view(CubeFace::Top);
        t.key(Key::C);
        t.enter("24s");
        t.point([1., 1., 0.2]);
        assert!(matches!(t.app.gesture, Gesture::Drawing(_, Some(_))));
        let slab = t.saved_scene();
        if case == "cancel" {
            t.key(Key::Escape);
            assert_eq!(t.saved_scene(), slab);
            continue;
        }
        if case == "revision" {
            t.app.edit(
                &t.ctx,
                json!({"op":"layer_add","name":"Other","folder":null}),
            );
            t.step(vec![]);
        } else if case == "back" {
            t.view(CubeFace::Bottom);
        }
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        if case == "outside" {
            t.step(vec![Input::Text("1100mm".into())]);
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
        } else {
            t.process_input(t.pointer_events([1.5, 1., 0.2], Modifiers::NONE));
        }
        t.process_input(vec![]);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()), "{case}");
        assert_eq!(t.saved_scene(), before, "{case}");
        if matches!(case, "outside" | "occlusion") {
            assert!(t.app.error.is_some() || t.app.value_invalid, "{case}");
        }
    }
}

#[test]
fn plate_task_circle_repair_segment_count_keeps_the_picked_center() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"base","size":[2,2]},
        {"op":"extrude","target":{"ref":"base"},"height":0.2}
    ]));
    t.view(CubeFace::Top);
    t.key(Key::C);
    // A seven-sided free circle is valid. Reuse that setting on a plate.
    t.enter("7s");
    assert_eq!(t.app.radial_sides(), 7);
    let before = t.saved_scene();
    t.point([0.7, 1., 0.2]);
    let Gesture::Drawing(center, Some(_)) = &t.app.gesture else {
        panic!("expected surface circle")
    };
    let start = center.position;
    for chinese in [true, false] {
        t.app.chinese = chinese;
        let hint = t.app.tool_hint(&t.ctx, chinese);
        assert!(
            hint.contains("7")
                && hint.contains("12")
                && hint.contains("256")
                && hint.contains("24s"),
            "{hint}"
        );
    }
    t.hover([1., 1., 0.2]);
    for (text, expected) in [
        ("11s", None),
        ("12s", Some(12)),
        ("257s", None),
        ("256s", Some(256)),
        ("24s", Some(24)),
    ] {
        let old = t.app.radial_sides();
        t.process_input(vec![Input::Text(text.into())]);
        assert_eq!(t.app.value_text, text);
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
        t.process_input(vec![]);
        assert_eq!(t.app.radial_sides(), expected.unwrap_or(old), "{text}");
        assert_eq!(t.app.value_invalid, expected.is_none(), "{text}");
        if expected.is_none() {
            let error = t.app.error.as_deref().unwrap();
            assert!(error.contains("12") && error.contains("256"), "{error}");
        }
        assert!(matches!(&t.app.gesture, Gesture::Drawing(p, Some(_)) if p.position == start));
        assert_eq!(t.saved_scene(), before);
    }
    assert!(!t.app.tool_hint(&t.ctx, false).contains("24s"));
    t.enter("250mm");
    assert_eq!(rings(&t, 7, 36).values().copied().collect::<Vec<_>>(), [24]);
    assert!(
        t.edges()
            .iter()
            .flatten()
            .any(|&p| glam::Vec3::from(p).distance(glam::Vec3::new(0.95, 1., 0.2)) < 0.00005)
    );
}
