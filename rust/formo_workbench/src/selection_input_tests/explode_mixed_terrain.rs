// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn member_explode_mixed_terrain_requires_a_separate_pick() {
    let mut t = selected_terrain_hill();
    t.app.chinese = false;
    let hill = t.app.selected[0].clone();
    t.app.edit(
        &t.ctx,
        json!({"op":"rectangle","start":[4,0,0],"end":[5,1,0],"normal":[0,0,1]}),
    );
    t.step(vec![]);
    t.app.viewport.fit();
    t.step(vec![]);
    t.time += 0.8;
    t.click(0.25, 0.125);
    assert_eq!(t.app.selected, [hill.clone()]);
    assert!(t.app.terrain_group(&hill) && t.app.enabled(Action::Explode, &t.ctx));
    t.modified(4.5, 0.5, Modifiers::CTRL);
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.counts(), [0, 0, 1]);
    let rows = pick.split_owners();
    assert_eq!(rows.0, [hill.clone()]);
    assert_eq!(rows.1.len(), 1);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), rows);
    assert_eq!(t.saved_scene(), before);

    // A terrain with no linked profile still supports the original single
    // selection action. Undo must restore its contour settings as well.
    t.app.run(&t.ctx, Action::SelectNone);
    t.time += 0.8;
    t.click(0.25, 0.125);
    assert_eq!(t.app.selected, [hill.clone()]);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.context_item([0.25, 0.125, 0.], "Explode Group");
    assert!(!t.app.terrain_group(&hill));
    assert_ne!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert!(t.app.terrain_group(&hill));
    assert_eq!(t.app.selected, [hill]);
    assert_eq!(t.saved_scene(), before);
}
