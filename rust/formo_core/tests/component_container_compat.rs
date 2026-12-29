// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::Reply;
use formo_core::model::{display::DrawingLimits, Document};
use serde_json::{json, Value};

const PANEL: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PEER: &str = "cccccccccccccccccccccccccccccccc";
const SHELVES: [&str; 2] = ["dddddddddddddddd", "eeeeeeeeeeeeeeee"];
const CLIPS: [&str; 2] = ["1111111111111111", "2222222222222222"];

// Qt formats/igz.py::_entry interns each placement's own mesh, then walks
// children. Equal mesh contents in distinct slots are still distinct definitions.
fn legacy(share_parent: bool, share_child: bool) -> Value {
    let mut file: Value = serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap();
    assert_eq!(file["igz_format"], 1);
    let scene = &mut file["scene"];
    let mesh = scene["protos"][0].clone();
    let mut protos = vec![mesh.clone(), mesh.clone(), mesh.clone()];
    let mut groups = Vec::new();
    // Put an ordinary shared leaf pair first so a mixed request can stage
    // a valid detach before encountering the unsupported container.
    for (i, id) in CLIPS.iter().enumerate() {
        let mut clip = scene["groups"][i].clone();
        clip["name"] = json!("Clip");
        clip["uid"] = json!(id);
        clip["xform"][13] = json!(6.);
        groups.push(clip);
    }
    scene["materials"] = json!([{"name":"Oak","color":[0.25,0.5,0.75]}]);
    for (i, id) in SHELVES.iter().enumerate() {
        let mut parent = scene["groups"][i].clone();
        let mut child = scene["groups"][0].clone();
        let mut slot = |original: usize, shared: bool| {
            if i == 0 || shared {
                original
            } else {
                protos.push(mesh.clone());
                protos.len() - 1
            }
        };
        parent["proto"] = json!(slot(1, share_parent));
        parent["material"] = json!({"mat":"Oak","color":[0.25,0.5,0.75]});
        child["proto"] = json!(slot(2, share_child));
        child["uid"] = json!(id);
        child["name"] = json!("Shelf");
        child["xform"][14] = json!(2.);
        child["layer"] = json!("Roof");
        parent["children"] = json!([child]);
        groups.push(parent);
    }
    scene["protos"] = Value::Array(protos);
    scene["groups"] = Value::Array(groups);
    file
}

fn open(bytes: &[u8]) -> Document {
    let mut doc = Document::from_fm(bytes).unwrap();
    doc.bind_drawing(DrawingLimits {
        placements: 20,
        edges: 1000,
        triangles: 1000,
    })
    .unwrap();
    doc
}

fn check_tree(doc: &Document, share_parent: bool, share_child: bool) {
    let drawing = doc.window_drawing().unwrap();
    let rows = &drawing.items;
    assert_eq!(rows.len(), 6);
    assert!(rows
        .iter()
        .all(|row| row.component && row.visible && row.definition.is_some()));
    assert_eq!(rows[2].definition == rows[4].definition, share_parent);
    assert_eq!(rows[3].definition == rows[5].definition, share_child);
    for (i, (id, name)) in [(PANEL, "Panel"), (PEER, "Peer")].into_iter().enumerate() {
        let x = i as f64 * 6.;
        let root = &rows[2 + i * 2];
        let child = &rows[3 + i * 2];
        assert_eq!(root.object.id, id);
        assert_eq!(root.object.name, name);
        assert_eq!(root.object.child_count, 1);
        assert_eq!(root.object.prototype_id, None);
        assert_ne!(root.definition, child.definition);
        assert_eq!(root.world.origin, [x, 0., 0.]);
        assert_eq!(root.bounds, Some([[x, 0., 0.], [x + 4., 3., 2.]]));
        assert_eq!(root.material, Some("Oak"));
        assert_eq!(child.parent, Some(id));
        assert_eq!(child.object.id, SHELVES[i]);
        assert_eq!(child.object.name, "Shelf");
        assert_eq!(child.world.origin, [x, 0., 2.]);
        assert_eq!(child.display_layer, "Roof");
        assert_eq!(child.object.material, None);
        assert_eq!(child.material, root.material);
    }
    // Plan hides Panel by UID and Roof by layer. Street restores both.
    for (i, expected) in [[true, true, false, false, true, false], [true; 6]]
        .into_iter()
        .enumerate()
    {
        doc.with_scene_drawing(&doc.scenes().views[i].id, |view, _, _| {
            assert!(view.items.iter().map(|item| item.visible).eq(expected));
        })
        .unwrap();
    }
}

#[test]
fn component_container_compat_qt_parent_and_child_meshes_share_independently() {
    for (parent, child) in [(true, true), (true, false), (false, true)] {
        let file = legacy(parent, child);
        let doc = open(&serde_json::to_vec(&file).unwrap());
        check_tree(&doc, parent, child);
        let saved = doc.export_fm();
        let output: Value = serde_json::from_slice(&saved).unwrap();
        let scene = &output["scene"];
        assert_eq!(scene["materials"], file["scene"]["materials"]);
        assert_eq!(scene["protos"], file["scene"]["protos"]);
        for i in 2..4 {
            let old = &file["scene"]["groups"][i];
            let new = &scene["groups"][i];
            assert_eq!(old["proto"], new["proto"]);
            assert_eq!(old["material"], new["material"]);
            assert_eq!(old["children"][0]["proto"], new["children"][0]["proto"]);
        }
        let reopened = open(&saved);
        check_tree(&reopened, parent, child);
        assert_eq!(reopened.export_fm(), saved);
    }
}

fn gesture(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let request = json!({"version":1,"base":doc.status().revision,"action":action,"steps":steps});
    doc.execute_gesture(serde_json::from_value(request).unwrap())
}

fn unique(id: &str) -> Value {
    json!({"op":"make_unique","target":{"id":id}})
}

fn rename_clip() -> Value {
    json!({"op":"edit_objects","targets":[{"id":CLIPS[1]}],
        "edit":{"op":"rename","names":["Clip #2"]}})
}

#[test]
fn component_container_compat_make_unique_rejects_the_whole_mixed_gesture() {
    let mut doc = open(&serde_json::to_vec(&legacy(true, true)).unwrap());
    let before = (doc.status(), doc.export_fm());
    for target in [PANEL, PEER] {
        for steps in [
            json!([unique(target)]),
            json!([unique(CLIPS[1]), unique(target), rename_clip()]),
            json!([unique(target), unique(CLIPS[1]), rename_clip()]),
        ] {
            let reply = gesture(&mut doc, "apply", steps);
            assert!(
                !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
                "{reply:?}"
            );
            assert_eq!(reply.error.as_ref().unwrap().code, "not_component");
            assert_eq!((doc.status(), doc.export_fm()), before);
            check_tree(&doc, true, true);
        }
    }
}

#[test]
fn component_container_compat_make_unique_detaches_only_a_top_level_leaf() {
    let mut doc = open(&serde_json::to_vec(&legacy(true, true)).unwrap());
    let before = doc.export_fm();
    {
        let drawing = doc.window_drawing().unwrap();
        assert_eq!(drawing.items[0].definition, drawing.items[1].definition);
    }
    let reply = gesture(&mut doc, "apply", json!([unique(CLIPS[1]), rename_clip()]));
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let after = doc.export_fm();
    let reopened = open(&after);
    check_tree(&reopened, true, true);
    let drawing = reopened.window_drawing().unwrap();
    let clips = &drawing.items[..2];
    assert_ne!(clips[0].definition, clips[1].definition);
    for (i, name) in ["Clip", "Clip #2"].into_iter().enumerate() {
        assert_eq!(clips[i].object.id, CLIPS[i]);
        assert_eq!(clips[i].object.name, name);
        assert_eq!(clips[i].world.origin, [i as f64 * 6., 6., 0.]);
        assert_eq!(clips[i].object.prototype_id.as_deref(), Some(CLIPS[i]));
    }
    assert_eq!(reopened.export_fm(), after);
    assert!(gesture(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
    assert!(gesture(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), after);
}
