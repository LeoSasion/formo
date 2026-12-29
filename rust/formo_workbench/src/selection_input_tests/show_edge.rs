// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt #831 Make Visible is a targeted restore, not Unhide Last or Unhide All.
use super::*;

fn edge_menu(t: &mut InputTest, at: [f32; 3]) -> bool {
    let marker = egui::Id::new("qa-context-show-edge");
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

fn split_panel() -> serde_json::Value {
    json!({"op":"build_mesh","as":"sheet","mesh":{
        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
        "edges":[[1,4],[2,5]],"hidden":[0,1],
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]
    }})
}

#[test]
fn show_edge_cancel_keeps_the_pick_then_only_the_clicked_seam_returns() {
    let mut t = InputTest::drawing(json!([split_panel()]));
    t.app.chinese = false;
    show_trace_edges(&mut t);
    let before = t.saved_scene();
    assert_eq!(hidden_edge_count(&before), 2);
    let revision = t.app.modeling.revision().unwrap().to_owned();
    t.click(0., 0.5);
    let selection = |t: &InputTest| {
        let p = t.app.part_selection.as_ref().unwrap();
        assert_eq!(p.counts(), [0, 1, 0]);
        assert!(p.matches(&t.app.selected));
        (p.split_owners(), p.grip.anchor.position)
    };
    let prior = selection(&t);
    assert!(edge_menu(&mut t, [1., 0.5, 0.]));
    assert_eq!(selection(&t), prior);
    t.key(Key::Escape);
    t.step(vec![]);
    assert_eq!(selection(&t), prior);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));

    assert!(edge_menu(&mut t, [1., 0.5, 0.]));
    t.menu_item("Make Visible");
    let mut expected = before.clone();
    expected["protos"][0]["edges"][0]
        .as_object_mut()
        .unwrap()
        .remove("hidden");
    assert_eq!(hidden_edge_count(&expected), 1);
    check_layer_lineage(&mut expected, &t.saved_scene(), 1);
    assert_eq!(t.saved_scene(), expected);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
    t.app.run(&t.ctx, Action::Redo);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), expected);
    t.reopen();
    assert_eq!(t.saved_scene(), expected);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.click(1., 0.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
}

#[test]
fn show_edge_clears_soft_and_hidden_together_and_leaves_the_other_interval_unchanged() {
    let mut sheet = divided_soft_sheet();
    sheet["mesh"]["hidden"] = json!([0, 1]);
    let mut t = InputTest::drawing(json!([sheet]));
    t.app.chinese = true;
    show_trace_edges(&mut t);
    let before = t.saved_scene();
    assert_eq!(hidden_edge_count(&before), 2);
    assert_eq!(soft_count(&before), 3);
    let mut expected = before["protos"].clone();
    let seam = expected[0]["edges"][0].as_object_mut().unwrap();
    for flag in ["hidden", "soft"] {
        assert_eq!(seam.remove(flag), Some(json!(true)));
    }
    assert!(edge_menu(&mut t, [1., 0.5, 0.]));
    t.menu_item("显示边线");
    assert_eq!(t.saved_scene()["protos"], expected);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
}

fn no_edge_menu(t: &mut InputTest, at: [f32; 3]) {
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let before = t.saved_scene();
    assert!(!edge_menu(t, at), "{at:?}");
    t.key(Key::Escape);
    t.step(vec![]);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn show_edge_requires_hidden_geometry_and_an_unobstructed_target() {
    let mut t = InputTest::drawing(json!([
        split_panel(),
        {"op":"rectangle","size":[0.5,0.5],"origin":[0.75,0.5,0.25]}
    ]));
    t.app.run(&t.ctx, Action::Parallel);
    t.step(vec![]);
    no_edge_menu(&mut t, [1., 0.25, 0.]);
    show_trace_edges(&mut t);
    no_edge_menu(&mut t, [1., 0.75, 0.25]);
    no_edge_menu(&mut t, [0., 0.5, 0.]);
    assert!(edge_menu(&mut t, [1., 0.25, 0.]));
    t.key(Key::Escape);
}

#[test]
fn show_edge_does_not_use_a_hidden_edge_on_a_locked_layer() {
    let mut panel = split_panel();
    panel["attributes"] = json!({"edges":[{"edge":0,"layer":"Trim"}]});
    let mut t = InputTest::drawing(json!([
        {"op":"define_layer","name":"Trim"},
        panel,
        {"op":"set_layer_state","name":"Trim","locked":true}
    ]));
    show_trace_edges(&mut t);
    assert_eq!(t.saved_scene()["protos"][0]["edges"][0]["layer"], "Trim");
    no_edge_menu(&mut t, [1., 0.5, 0.]);
}

#[test]
fn show_edge_only_restores_a_soft_seam_inside_the_open_group() {
    let mut t = InputTest::drawing(json!([
        divided_soft_sheet(),
        {"op":"rectangle","size":[1,1],"origin":[3,0,0]}
    ]));
    t.app.chinese = false;
    show_trace_edges(&mut t);
    for _ in 0..3 {
        t.click(0.5, 0.5);
    }
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    no_edge_menu(&mut t, [1., 0.5, 0.]);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    assert_eq!(t.app.edit_path.len(), 1);
    let path = t.app.edit_path.clone();
    let before = t.saved_scene();
    assert_eq!(soft_count(&before), 3);
    assert!(edge_menu(&mut t, [1., 0.5, 0.]));
    t.menu_item("Make Visible");
    assert_eq!(t.app.edit_path, path);
    assert_eq!(soft_count(&t.saved_scene()), 2);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn show_edge_in_a_placed_component_keeps_the_other_hidden_rim_shared() {
    let mut t = InputTest::drawing(json!([
        split_panel(),
        {"op":"make_component","target":{"ref":"sheet"}},
        {"op":"instance","target":{"ref":"sheet"},"origin":[3,0,0]}
    ]));
    t.app.chinese = false;
    show_trace_edges(&mut t);
    no_edge_menu(&mut t, [4., 0.5, 0.]);
    t.time += 0.8;
    t.click(3.5, 0.5);
    t.click(3.5, 0.5);
    assert_eq!(t.app.edit_instances, Some(2));
    let before = t.saved_scene();
    let mut expected = before["protos"].clone();
    expected[0]["edges"][0]
        .as_object_mut()
        .unwrap()
        .remove("hidden");
    assert!(edge_menu(&mut t, [4., 0.5, 0.]));
    t.menu_item("Make Visible");
    assert_eq!(t.saved_scene()["protos"], expected);
    t.reopen();
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    t.click(1., 0.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
    assert_eq!(hidden_edge_count(&t.saved_scene()), 1);
}
