// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let request = json!({"version":1,"action":action,"unit":"mm",
        "base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}

#[test]
fn reversing_an_open_section_checks_paint_on_every_placement() {
    for (row, shared, conflict) in [
        (json!({"face":0,"material":"A"}), false, true),
        (json!({"face":0,"back_material":"A"}), false, true),
        (json!({"face":0,"material":"A"}), true, true),
        (
            json!({"face":0,"material":"A","back_material":"B"}),
            false,
            false,
        ),
        (
            json!({"face":0,"material":"A","double_sided":true}),
            false,
            false,
        ),
    ] {
        check_follow(row, shared, None, conflict);
    }
}

#[test]
fn nested_section_checks_only_its_own_ancestors() {
    for private in [false, true] {
        for depth in [0, 1, 2] {
            check_follow(
                json!({"face":0,"material":"A"}),
                private,
                Some(depth),
                depth != 0,
            );
            check_follow(
                json!({"face":0,"material":"A","back_material":"B"}),
                private,
                Some(depth),
                false,
            );
        }
    }
}

fn group(doc: &mut Document, id: Value) -> Value {
    let made = run(
        doc,
        "apply",
        json!([{"op":"group_objects","ids":[id],"name":"Wrap"}]),
    );
    assert!(made.ok, "{:?}", made.error);
    json!(made.events[0].changes.created[0])
}

fn nested_target(doc: &mut Document, id: Value, depth: usize, private: bool) -> Value {
    let inner = group(doc, id.clone());
    if depth != 0 {
        let paint = run(
            doc,
            "apply",
            json!([{"op":"paint","target":{"id":inner},"material":"B"}]),
        );
        assert!(paint.ok, "{:?}", paint.error);
    }
    let mut target = json!({"root_id":inner,"path":[id]});
    if depth != 2 && !private {
        return target;
    }
    // Load deeper groups and existing components from FM. The grouping
    // command accepts only independent leaves.
    let mut file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let scene = &mut file["scene"];
    if depth == 2 {
        let protos = scene["protos"].as_array_mut().unwrap();
        protos.insert(0, protos[0].clone());
        let group = &mut scene["groups"][0];
        let mut outer = group.clone();
        group["proto"] = json!(1);
        group["children"][0]["proto"] = json!(2);
        outer["uid"] = json!("03010000000000020301000000000002");
        outer.as_object_mut().unwrap().remove("material");
        outer["children"] = json!([group]);
        target = json!({"root_id":outer["uid"], "path":[inner,id]});
        *group = outer;
    }
    if private {
        let groups = scene["groups"].as_array_mut().unwrap();
        let leaf = first_leaf(&mut groups[0]);
        leaf["component"] = json!(true);
        let mut peer = leaf.clone();
        peer["uid"] = json!("03010000000000010301000000000001");
        peer["xform"][12] = json!(3.0);
        peer["material"] = json!({"mat":"B","color":[0.0,0.0,1.0]});
        groups.push(peer);
    }
    *doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    target
}

fn first_leaf(mut node: &mut Value) -> &mut Value {
    while !node["children"].is_null() {
        node = &mut node["children"][0];
    }
    node
}

fn check_caps(saved: &[u8], row: &Value, private: bool) {
    let mut fm: Value = serde_json::from_slice(saved).unwrap();
    let scene = &mut fm["scene"];
    let index = first_leaf(&mut scene["groups"][0])["proto"]
        .as_u64()
        .unwrap() as usize;
    if private {
        let peer = &scene["groups"][1];
        assert_eq!(peer["material"]["mat"], "B");
        let original = peer["proto"].as_u64().unwrap() as usize;
        assert_eq!(
            scene["protos"][original]["faces"].as_array().unwrap().len(),
            1
        );
    }
    let proto = &scene["protos"][index];
    let faces = proto["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 6);
    assert_eq!(proto["edges"].as_array().unwrap().len(), 12);
    assert_eq!(
        faces[0]["vertices"],
        json!([[0., 1., 0.], [1., 1., 0.], [1., 0., 0.], [0., 0., 0.]])
    );
    assert_eq!(
        faces[1]["vertices"],
        json!([[0., 0., 2.], [1., 0., 2.], [1., 1., 2.], [0., 1., 2.]])
    );
    assert_eq!(faces[1]["mat"], "A");
    if row["double_sided"] == true {
        assert_eq!(faces[0]["mat"], "A");
        assert_eq!(faces[0]["back"], true);
        assert_eq!(faces[1]["back"], true);
    } else {
        assert_eq!(faces[0]["mat"], row["back_material"]);
        assert_eq!(faces[0]["back"]["mat"], "A");
        assert_eq!(faces[1]["back"]["mat"], row["back_material"]);
    }
}

fn check_follow(row: Value, shared: bool, parent_depth: Option<usize>, conflict: bool) {
    let mut doc = Document::default();
    let mut setup = vec![
        json!({"op":"define_material","name":"A","rgb":[255,0,0]}),
        json!({"op":"define_material","name":"B","rgb":[0,0,255]}),
        json!({"op":"build_mesh","as":"panel",
                "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                        "faces":[[[0,1,2,3]]]},
                "attributes":{"faces":[row]}}),
    ];
    if shared && parent_depth.is_none() {
        setup.push(json!({"op":"make_component","target":{"ref":"panel"}}));
        setup.push(
            json!({"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0],"as":"copy"}),
        );
    }
    let painted = if shared { "copy" } else { "panel" };
    if parent_depth.is_none() {
        setup.push(json!({"op":"paint","target":{"ref":painted},"material":"B"}));
    }
    let made = run(&mut doc, "apply", json!(setup));
    assert!(made.ok, "{:?}", made.error);
    let id = json!(made.events[0].changes.created[0]);
    let target = match parent_depth {
        Some(depth) => nested_target(&mut doc, id, depth, shared),
        None => json!({"id":id}),
    };
    let read = run(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    assert!(read.ok, "{:?}", read.error);
    let mut step = json!({"op":"edit_topology","target":target,
            "expected":json!(read)["results"][0]["instances"][0]["handle"],
            "edit":{"kind":"follow_path","face":0,"path":[[0,0,0],[0,0,2000]]}});
    if shared {
        step["scope"] = if parent_depth.is_some() {
            json!({"kind":"instance"})
        } else {
            json!({"kind":"definition","expected":2})
        };
    }
    let before = doc.export_fm();
    let revision = doc.status().revision;
    for action in ["preview", "apply"] {
        let reply = run(&mut doc, action, json!([step]));
        if conflict {
            assert_eq!(
                reply.error.map(|e| e.code).as_deref(),
                Some("attribute_conflict")
            );
        } else {
            assert!(reply.ok, "{:?}", reply.error);
        }
        if conflict || action == "preview" {
            assert!(reply.events.is_empty());
            assert_eq!(doc.export_fm(), before);
            assert_eq!(doc.status().revision, revision);
        } else {
            assert_eq!(reply.events.len(), 1);
            let saved = doc.export_fm();
            check_caps(&saved, &row, shared && parent_depth.is_some());
            assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
            assert!(run(&mut doc, "undo", json!([])).ok);
            assert_eq!(doc.export_fm(), before);
            assert!(run(&mut doc, "redo", json!([])).ok);
            assert_eq!(doc.export_fm(), saved);
        }
    }
}
