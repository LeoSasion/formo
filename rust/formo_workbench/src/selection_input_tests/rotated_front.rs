// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/base.py::face_the_plane and tests/test_shapes_face_their_plane.py
//! keep the first corner fixed when reversing a loop that faces away.
use super::*;
use glam::Vec3;

fn started(view: crate::viewport::CubeFace) -> InputTest {
    let mut t = InputTest::drawing(json!([]));
    t.view(view);
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.point([0.; 3]);
    t
}

fn check_front(t: &InputTest, along: Vec3, across: Vec3, normal: Vec3) {
    assert_eq!(t.app.objects.len(), 1);
    let source = t.app.viewport.copy_source(&t.app.objects[0].id).unwrap();
    assert_eq!(
        t.saved_scene()["protos"][0]["faces"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // The actual definition's front in world coordinates, independent of
    // the viewing direction and the side from which a triangle is picked.
    let (center, front) = source.face_view(0).unwrap();
    let front = glam::DVec3::from(front).as_vec3();
    assert!(front.dot(normal) > 0.99999, "{front:?} vs {normal:?}");
    let middle = glam::DVec3::from(center).as_vec3();
    assert!(middle.distance((along + across) * 0.5) < 0.00005);
    let ring: Vec<_> = source
        .face_corners(0)
        .map(|p| glam::DVec3::from(p).as_vec3())
        .collect();
    assert_eq!(ring.len(), 4);
    let mut expected = [Vec3::ZERO, along, along + across, across];
    if along.cross(across).dot(normal) < 0. {
        expected.swap(1, 3);
    }
    for (a, b) in ring.iter().zip(expected) {
        assert!(a.distance(b) < 0.00005, "{ring:?} vs {expected:?}");
    }
}

#[test]
fn rotated_front_pointer_on_either_side_of_the_base_faces_up() {
    for width in [-0.75, 0.75] {
        let mut t = started(crate::viewport::CubeFace::Top);
        let camera = t.app.viewport.camera_pose();
        t.click(1.5, 0.);
        t.click(1.5, width);
        t.step(vec![]);
        check_front(&t, Vec3::X * 1.5, Vec3::Y * width, Vec3::Z);
        assert_eq!(t.app.viewport.camera_pose(), camera);
    }
}

#[test]
fn rotated_front_scalar_width_and_half_turn_keep_identical_corners() {
    for (length, cursor_y, width) in [
        ("1500mm", -1., "500mm"),
        ("1500mm", 1., "-500mm"),
        ("1500mm;0", 1., "500mm;180"),
    ] {
        let mut t = started(crate::viewport::CubeFace::Top);
        t.hover([1., 0., 0.]);
        t.enter(length);
        t.hover([1., cursor_y, 0.]);
        t.enter(width);
        check_front(&t, Vec3::X * 1.5, Vec3::NEG_Y * 0.5, Vec3::Z);
    }
}

#[test]
fn rotated_front_half_turn_on_a_vertical_plane_uses_its_own_normal() {
    let mut t = started(crate::viewport::CubeFace::Front);
    let Gesture::Sketch { start, .. } = &t.app.gesture else {
        panic!("missing work plane");
    };
    let normal = Vec3::from(start.normal);
    assert!(normal.y.abs() > 0.99999);
    t.hover([1., 0., 0.]);
    t.enter("1250mm;0");
    t.hover([0., 0., 1.]);
    t.enter("375mm;180°");
    check_front(&t, Vec3::X * 1.25, Vec3::X.cross(normal) * 0.375, normal);
}

#[test]
fn rotated_front_obtuse_tilt_reverses_the_loop_without_flattening_it() {
    let mut t = started(crate::viewport::CubeFace::Top);
    t.hover([1., 0., 0.]);
    t.enter("1500mm;0");
    t.hover([0., 1., 0.]);
    t.enter("500mm;120");
    check_front(
        &t,
        Vec3::X * 1.5,
        Vec3::new(0., -0.25, 0.4330127),
        Vec3::new(0., 0.8660254, 0.5),
    );
}

#[test]
fn rotated_front_upright_faces_keep_the_original_turn_in_both_directions() {
    for (width, sign) in [("500mm;90", 1.), ("500mm;-90", -1.)] {
        let mut t = started(crate::viewport::CubeFace::Top);
        t.hover([1., 0., 0.]);
        t.enter("1500mm;30");
        t.hover([0., 1., 0.]);
        t.enter(width);
        check_front(
            &t,
            Vec3::new(1.2990381, 0.75, 0.),
            Vec3::Z * (sign * 0.5),
            Vec3::new(0.5, -0.8660254, 0.) * sign,
        );
    }
}

#[test]
fn rotated_front_reverse_side_reopens_and_pulls_up_from_the_same_footprint() {
    let mut t = started(crate::viewport::CubeFace::Top);
    let along = Vec3::X * 1.5;
    let across = Vec3::NEG_Y * 0.5;
    t.hover([1., 0., 0.]);
    t.enter("1500mm;0");
    t.hover([0., 1., 0.]);
    t.enter("500mm;180");
    check_front(&t, along, across, Vec3::Z);
    let drawn = t.saved_scene();
    t.history(vec![]);
    assert_eq!(t.saved_scene(), drawn);
    t.reopen();
    assert_eq!(t.saved_scene(), drawn);
    check_front(&t, along, across, Vec3::Z);
    let flat = t.edges();
    t.view(crate::viewport::CubeFace::Top);
    t.key(Key::P);
    t.point(((along + across) * 0.5).to_array());
    t.enter("+200mm");
    let pulled = t.edges();
    assert_eq!(pulled.len(), 12);
    for p in [Vec3::ZERO, along, along + across, across] {
        for z in [0., 0.2] {
            let corner = p + Vec3::Z * z;
            assert!(
                pulled
                    .iter()
                    .flatten()
                    .any(|v| Vec3::from(*v).distance(corner) < 0.00005),
                "missing {corner:?} after pull"
            );
        }
    }
    t.history(flat);
    t.reopen();
    assert_eq!(t.edges(), pulled);
}
