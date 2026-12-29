// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt #831: explicit edges plus edges entirely inside the selected faces.
use super::*;

fn select_pair(t: &mut InputTest, x: f32) {
    t.click(x + 0.5, 0.5);
    t.modified(x + 1.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 2]);
}

fn apply_style(t: &mut InputTest, action: Action) {
    assert!(t.app.enabled(action, &t.ctx));
    t.app.run(&t.ctx, action);
    t.step(vec![]);
}

#[test]
fn soften_faces_ctrl_pair_changes_only_the_seam_and_hardens_after_reopen() {
    let mut t = InputTest::new();
    let before = t.saved_scene();
    let mut expected = before["protos"].clone();
    // InputTest::new declares the shared edge first, then an unrelated loose edge.
    expected[0]["edges"][0]["soft"] = json!(true);
    select_pair(&mut t, 0.);
    assert!(!t.app.enabled(Action::HardenEdges, &t.ctx));
    apply_style(&mut t, Action::SoftenEdges);
    let softened = t.saved_scene();
    assert_eq!(softened["protos"], expected);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
    t.app.run(&t.ctx, Action::Redo);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), softened);
    t.reopen();
    assert_eq!(t.saved_scene(), softened);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    select_pair(&mut t, 0.);
    assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
    apply_style(&mut t, Action::HardenEdges);
    assert_eq!(t.saved_scene()["protos"], before["protos"]);
}

#[test]
fn soften_faces_menu_unions_explicit_edges_with_the_seam_once() {
    for include_seam in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = false;
        let before = t.saved_scene();
        select_pair(&mut t, 0.);
        t.modified(2.5, 0.5, Modifiers::CTRL);
        if include_seam {
            t.modified(1., 0.5, Modifiers::CTRL);
        }
        assert_eq!(
            t.app.part_selection.as_ref().unwrap().counts(),
            [0, 1 + usize::from(include_seam), 2]
        );
        t.context_item([0.5, 0.5, 0.], "Soften Edges");
        let mut expected = before["protos"].clone();
        for edge in [0, 1] {
            expected[0]["edges"][edge]["soft"] = json!(true);
        }
        assert_eq!(t.saved_scene()["protos"], expected);
        t.app.undo(&t.ctx);
        t.step(vec![]);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn soften_faces_double_click_explicitly_includes_outer_and_hole_rims() {
    let mut t = InputTest::drawing(json!([{
        "op":"polygon","vertices":[[0,0],[4,0],[4,4],[0,4]],
        "holes":[[[1,1],[1,3],[3,3],[3,1]]]
    }]));
    let before = t.saved_scene();
    t.click(0.5, 0.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
    t.click(0.5, 0.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 8, 1]);
    apply_style(&mut t, Action::SoftenEdges);
    let after = t.saved_scene();
    assert_eq!(soft_count(&after), 8);
    assert_eq!(after["protos"][0]["faces"], before["protos"][0]["faces"]);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn soften_faces_includes_a_right_angle_without_a_dihedral_cutoff() {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1,0,1],[2,0,0],[0,1,0],[1,1,1],[2,1,0]],
        "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
    }}]));
    let mut expected = t.saved_scene()["protos"].clone();
    expected[0]["edges"][0]["soft"] = json!(true);
    t.pointer([0.5, 0.5, 0.5], Modifiers::NONE);
    t.pointer([1.5, 0.5, 0.5], Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 2]);
    apply_style(&mut t, Action::SoftenEdges);
    assert_eq!(t.saved_scene()["protos"], expected);
}

#[test]
fn soften_faces_two_of_three_are_not_an_interior_even_with_a_hidden_neighbor() {
    for hidden in [false, true] {
        let mut mesh = json!({"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[1,0,-1],[1,1,-1]],
            "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]],[[1,4,7,6]]]
        }});
        if hidden {
            mesh["attributes"] = json!({"faces":[{"face":2,"hidden":true}]});
        }
        let mut t = InputTest::drawing(json!([mesh]));
        let before = t.saved_scene();
        assert_eq!(before["protos"][0]["faces"][2]["hidden"] == true, hidden);
        select_pair(&mut t, 0.);
        assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
        assert!(!t.app.enabled(Action::HardenEdges, &t.ctx));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn soften_faces_never_reveals_a_hidden_seam_with_an_explicit_wire() {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[2.5,0,0],[2.5,1,0]],
        "edges":[[1,4],[6,7]],"hidden":[0],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
    }}]));
    let mut expected = t.saved_scene()["protos"].clone();
    assert_eq!(expected[0]["edges"][0]["hidden"], true);
    select_pair(&mut t, 0.);
    assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
    assert!(!t.app.enabled(Action::HardenEdges, &t.ctx));
    t.modified(2.5, 0.5, Modifiers::CTRL);
    apply_style(&mut t, Action::SoftenEdges);
    expected[0]["edges"][1]["soft"] = json!(true);
    assert_eq!(t.saved_scene()["protos"], expected);
}

#[test]
fn soften_faces_in_a_group_preserves_the_other_member_and_both_finishes() {
    let mut t = open_painted_members();
    let path = t.app.edit_path.clone();
    let before = t.saved_scene();
    select_pair(&mut t, 0.);
    let index = member_proto_index(&before, &t.app.part_selection.as_ref().unwrap().id);
    let mut expected = before["protos"].clone();
    expected[index]["edges"][0]["soft"] = json!(true);
    apply_style(&mut t, Action::SoftenEdges);
    assert_eq!(t.app.edit_path, path);
    assert_eq!(t.saved_scene()["protos"], expected);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn soften_faces_in_a_placed_component_updates_the_same_definition() {
    let mut t = InputTest::drawing(json!([
        {"op":"build_mesh","as":"sheet","mesh":{
            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
            "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
        }},
        {"op":"make_component","target":{"ref":"sheet"}},
        {"op":"instance","target":{"ref":"sheet"},"origin":[3,0,0]}
    ]));
    let before = t.saved_scene();
    t.click(3.5, 0.5);
    assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
    t.click(3.5, 0.5);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    select_pair(&mut t, 3.);
    apply_style(&mut t, Action::SoftenEdges);
    let mut expected = before["protos"].clone();
    expected[0]["edges"][0]["soft"] = json!(true);
    assert_eq!(t.saved_scene()["protos"], expected);
    t.reopen();
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    select_pair(&mut t, 0.);
    apply_style(&mut t, Action::HardenEdges);
    assert_eq!(t.saved_scene()["protos"], before["protos"]);
}

#[test]
fn soften_faces_does_not_bypass_a_locked_edge_layer() {
    let mut t = InputTest::drawing(json!([
        {"op":"define_layer","name":"Seam"},
        {"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
            "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
        },"attributes":{"edges":[{"edge":0,"layer":"Seam"}]}},
        {"op":"set_layer_state","name":"Seam","locked":true}
    ]));
    let before = t.saved_scene();
    assert_eq!(before["protos"][0]["edges"][0]["layer"], "Seam");
    t.click(0.5, 0.5);
    t.modified(1.5, 0.5, Modifiers::CTRL);
    assert!(!t.app.enabled(Action::SoftenEdges, &t.ctx));
    assert!(!t.app.enabled(Action::HardenEdges, &t.ctx));
    assert_eq!(t.saved_scene(), before);
}
