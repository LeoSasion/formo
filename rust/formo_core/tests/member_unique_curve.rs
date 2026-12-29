// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::Document;
use serde_json::{Value, json};

fn gesture(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let request = json!({"version":1,"unit":"mm","action":action,
        "base":doc.status().revision,"steps":steps});
    doc.execute_gesture(serde_json::from_value(request).unwrap())
}

fn mesh<'a>(scene: &'a Value, row: &Value) -> &'a Value {
    &scene["protos"][row["proto"].as_u64().unwrap() as usize]
}

#[test]
fn member_unique_curve_keeps_original_and_later_rims_through_history() {
    let mut d = Document::default();
    // The unrelated cylinder follows the assembly. A new private definition
    // shifts its file index but must not renumber either of its rims.
    let setup = gesture(
        &mut d,
        "apply",
        json!([
            {"op":"cylinder","radius":200,"height":1800,"segments":24,"as":"c"},
            {"op":"make_component","target":{"ref":"c"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"c"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"c"},"origin":[4000,0,0]}
            ]},
            {"op":"cylinder","origin":[6000,0,0],"radius":120,"height":1200,"segments":32}
        ]),
    );
    assert!(setup.ok, "{setup:?}");
    let initial: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let old = &initial["scene"];
    let parent = &old["groups"][1];
    let root = &parent["uid"];
    let members = &parent["children"];
    let target = |i: usize| json!({"root_id":root,"path":[members[i]["uid"]]});
    let measure = gesture(
        &mut d,
        "apply",
        json!([
            {"op":"add_dimension","target":target(1),"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}
        ]),
    );
    assert!(measure.ok, "{measure:?}");
    let before = d.export_fm();
    let status = d.status();
    let read = gesture(
        &mut d,
        "query",
        json!([
            {"op":"read_meshes","targets":[target(0),target(1)]}
        ]),
    );
    assert!(read.ok, "{read:?}");
    let rows = json!(read.results[0]);
    let fork = |i: usize| {
        json!([{"op":"make_unique_member","path":[root],
        "id":members[i]["uid"],"expected":rows["instances"][i]["handle"]}])
    };
    let denied = gesture(&mut d, "apply", fork(0));
    assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
    assert_eq!(denied.error.unwrap().code, "protected_curve");
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), before);

    let changed = gesture(&mut d, "apply", fork(1));
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let saved = d.export_fm();
    let result: Value = serde_json::from_slice(&saved).unwrap();
    let scene = &result["scene"];
    let groups = &scene["groups"];
    let private = &groups[1]["children"][1];
    assert_ne!(private["proto"], groups[0]["proto"]);
    let mut expected = old["groups"].clone();
    expected[2]["proto"] = groups[2]["proto"].clone();
    expected[1]["children"][1]["proto"] = private["proto"].clone();
    assert_eq!(groups, &expected);
    for i in [0, 2] {
        assert_eq!(mesh(scene, &groups[i]), mesh(old, &old["groups"][i]));
    }
    let mut ids = std::collections::HashSet::new();
    for row in [&groups[0], private, &groups[2]] {
        let edges = mesh(scene, row)["edges"].as_array().unwrap();
        assert_eq!(edges.len() % 3, 0);
        for k in 0..2 {
            let id = edges[k]["curve"].as_u64().unwrap();
            assert!(id > 0 && ids.insert(id));
            assert!(edges.chunks_exact(3).all(|chunk| chunk[k]["curve"] == id));
        }
    }
    // Renumbering is the only permitted change to the copied mesh.
    let mut copy = mesh(scene, private).clone();
    let original = mesh(scene, &groups[0]);
    for (i, edge) in copy["edges"].as_array_mut().unwrap().iter_mut().enumerate() {
        if i % 3 != 2 {
            edge["curve"] = original["edges"][i]["curve"].clone();
        }
    }
    assert_eq!(&copy, original);
    for end in ["a", "b"] {
        let anchor = &scene["dimensions"][0]["anchors"][end];
        assert_eq!(anchor["path"], json!([root, members[1]["uid"]]));
        assert_eq!(anchor["proto"], private["proto"]);
    }
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    for (action, image) in [("undo", before), ("redo", saved)] {
        let reply = gesture(&mut d, action, json!([]));
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        assert_eq!(d.export_fm(), image);
    }
}
