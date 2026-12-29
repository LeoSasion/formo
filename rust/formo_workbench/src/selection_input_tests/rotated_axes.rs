// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/rotated_rectangle.py::_dir_at uses core/axes.py::plane_axes.
//! In a turned group the first dial starts on the projected drawing red.
use super::*;
use glam::Vec3;

fn open_turned_group() -> InputTest {
    // Same drawing axes and free space as the ordinary rectangle test.
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[2,1]},
        {"op":"rectangle","origin":[5,0,0],"size":[1,1]}
    ]));
    for _ in 0..3 {
        t.click(0.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    let original = t.edges();
    let axes = Action::Tool(Tool::ChangeAxes);
    assert!(t.app.enabled(axes, &t.ctx));
    t.app.run(&t.ctx, axes);
    t.step(vec![]);
    t.click(2., 0.);
    t.click(2., 1.);
    t.click(0., 0.);
    assert_eq!(t.app.tool, Tool::Select);
    assert_eq!(t.edges(), original);
    let saved = t.saved_scene();
    t.reopen();
    t.view(crate::viewport::CubeFace::Top);
    assert_eq!(t.saved_scene(), saved);
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    assert_eq!(t.app.edit_path.len(), 1);
    assert!(t.app.edit_instances.is_none());
    t
}

fn draw(t: &mut InputTest, origin: Vec3, length_angle: &str) {
    let before = t.saved_scene();
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.point(origin.to_array());
    t.hover([4.5, 0.5, 0.]);
    t.enter(length_angle);
    t.hover([3.5, 0.5, 0.]);
    assert_eq!(t.saved_scene(), before);
    t.enter("500mm;0");
}

fn check_edges(t: &InputTest, a: Vec3, along: Vec3, across: Vec3) {
    let edges = t.edges();
    let path = [a, a + along, a + along + across, a + across, a];
    for side in path.windows(2) {
        assert!(
            edges.iter().any(|edge| side
                .iter()
                .all(|p| { edge.iter().any(|&q| p.distance(Vec3::from(q)) < 0.00005) })),
            "missing {side:?} in {edges:?}"
        );
    }
}

#[test]
fn rotated_axes_reopened_group_zero_follows_red_without_moving_the_neighbor() {
    let mut t = open_turned_group();
    let path = t.app.edit_path.clone();
    let before = t.saved_scene();
    let original = t.edges();
    let a = Vec3::new(4., 0., 0.);
    draw(&mut t, a, "750mm;0");
    let check = |t: &InputTest| check_edges(t, a, Vec3::Y * 0.75, Vec3::NEG_X * 0.5);
    check(&t);
    assert_eq!(t.edges().len(), original.len() + 4);
    let after = t.saved_scene();
    assert_eq!(after["groups"].as_array().unwrap().len(), 2);
    let group = &after["groups"][0];
    assert_eq!(group["uid"], before["groups"][0]["uid"]);
    assert_eq!(group["axes"], before["groups"][0]["axes"]);
    assert_eq!(group["children"].as_array().unwrap().len(), 2);
    assert_eq!(group["children"][0], before["groups"][0]["children"][0]);
    // Adding a child can shift the neighbor's file-local prototype index.
    let neighbor = |scene: &serde_json::Value| {
        let mut row = scene["groups"][1].clone();
        let proto = row["proto"].as_u64().unwrap() as usize;
        row["proto"] = scene["protos"][proto].clone();
        row
    };
    assert_eq!(neighbor(&after), neighbor(&before));
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.edit_path, path);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), after);
    assert_eq!(t.app.edit_path, path);
    t.key(Key::Space);
    t.key(Key::Escape);
    assert!(t.app.edit_path.is_empty());
    t.reopen();
    assert_eq!(t.saved_scene(), after);
    check(&t);
}

#[test]
fn rotated_axes_group_quarter_turn_follows_green_then_negative_red() {
    let mut t = open_turned_group();
    let a = Vec3::new(4., 1., 0.);
    draw(&mut t, a, "750mm;90");
    check_edges(&t, a, Vec3::NEG_X * 0.75, Vec3::NEG_Y * 0.5);
}

#[test]
fn rotated_axes_group_oblique_bearing_is_relative_to_red() {
    let mut t = open_turned_group();
    let a = Vec3::new(4., 0.5, 0.);
    draw(&mut t, a, "750mm;30");
    let direction = Vec3::new(-0.5, 0.8660254, 0.);
    check_edges(&t, a, direction * 0.75, Vec3::Z.cross(direction) * 0.5);
}

#[test]
fn rotated_axes_cancel_and_exit_release_the_groups_zero_direction() {
    let mut t = open_turned_group();
    let before = t.saved_scene();
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.click(4., 0.);
    t.hover([4., 0.75, 0.]);
    t.enter("750mm;0");
    t.key(Key::Escape);
    t.key(Key::Space);
    t.key(Key::Escape);
    assert!(t.app.edit_path.is_empty());
    assert_eq!(t.saved_scene(), before);
    let a = Vec3::new(4., 0., 0.);
    draw(&mut t, a, "750mm;0");
    check_edges(&t, a, Vec3::X * 0.75, Vec3::Y * 0.5);
    assert_eq!(t.saved_scene()["groups"][0], before["groups"][0]);
}
