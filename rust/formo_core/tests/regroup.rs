// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the public protocol, including the FM proof after every edit.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn execute(doc: &mut Document, access: Access, action: &str, steps: Value) -> formo_api::Reply {
    let input =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    doc.execute_json(access, &serde_json::to_vec(&input).unwrap())
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = execute(doc, Access::OWNER, action, steps);
    assert!(reply.ok, "{action}: {:?}", reply.error);
    json!(reply)
}
fn reject(doc: &mut Document, action: &str, steps: Value, code: &str) {
    let prior = doc.export_fm();
    let status = doc.status();
    let result = execute(doc, Access::OWNER, action, steps);
    assert!(
        result.events.is_empty() && result.results.is_empty() && !result.ok,
        "{result:?}"
    );
    assert_eq!(result.error.unwrap().code, code);
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), prior);
}

fn saved(doc: &Document) -> Vec<u8> {
    let data = doc.export_fm();
    assert_eq!(Document::from_fm(&data).unwrap().export_fm(), data);
    data
}
fn group(ids: Value) -> Value {
    json!([{"op":"group_objects","name":"门窗组","ids":ids}])
}
fn ungroup(root: &Value) -> Value {
    json!([{"op":"ungroup","id":root}])
}
fn items(doc: &mut Document) -> Value {
    ok(doc, "query", json!([{"op":"list"}]))["results"][0]["items"].clone()
}
fn project() -> (Document, Vec<String>) {
    let data = include_bytes!("../../../tests/data/standalone/revised-building.fm");
    let mut doc = Document::from_fm(data).unwrap();
    let ids = items(&mut doc)
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().into())
        .collect();
    (doc, ids)
}
fn lines(doc: &mut Document) -> Vec<Value> {
    ok(doc, "query", json!([{"op":"list_dimensions","limit":10}]))["results"][0]["items"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn grouping_and_dissolving_keep_both_subsequences_and_inverse_patches() {
    let mut doc = Document::default();
    let steps: Vec<_> = (0..6)
        .map(|i| json!({"op":"box","size":[100,100,100+i],"origin":[i*123,900,0]}))
        .collect();
    let ids = ok(&mut doc, "apply", json!(steps))["events"][0]["changes"]["created"]
        .as_array()
        .unwrap()
        .clone();
    let before = saved(&doc);
    for mask in 1usize..64 {
        let has = |index: usize| mask & (1 << index) != 0;
        let first = mask.trailing_zeros() as usize;
        let wanted: Vec<_> = (0..6).filter(|&i| has(i)).map(|i| ids[i].clone()).collect();
        let selection: Vec<_> = wanted.iter().rev().collect();
        let request = group(json!(selection));
        let rev = doc.status();
        let preview = ok(&mut doc, "preview", request.clone());
        assert_eq!(preview["results"][0]["ids"], json!(wanted));
        assert_eq!(
            preview["results"][0]["parent"]["after"]
                .as_str()
                .unwrap()
                .len(),
            32
        );
        assert_eq!(doc.status(), rev);
        assert_eq!(doc.export_fm(), before);
        let reply = ok(&mut doc, "apply", request);
        let event = &reply["events"][0]["changes"];
        let root = &event["created"][0];
        assert_eq!(event["updated"], json!(wanted));
        assert_eq!(event["reparented"], json!({"before":null,"after":root}));
        let mut survivors: Vec<_> = (0..6)
            .filter(|&i| !has(i))
            .map(|i| ids[i].clone())
            .collect();
        survivors.insert(first, root.clone());
        let after = saved(&doc);
        let actual = items(&mut doc);
        let roots: Vec<_> = actual
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(roots, survivors);
        let listed = ok(
            &mut doc,
            "query",
            json!([{"op":"list_children","target":{"id":root}}]),
        );
        let children: Vec<_> = listed["results"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(children, wanted);
        let back = ok(&mut doc, "undo", json!([]));
        assert_eq!(
            back["events"][0]["changes"]["reparented"],
            json!({"before":root,"after":null})
        );
        assert_eq!(doc.export_fm(), before);
        let redo = ok(&mut doc, "redo", json!([]));
        assert_eq!(redo["events"][0]["changes"], *event);
        assert_eq!(doc.export_fm(), after);
        let flat = ok(&mut doc, "apply", ungroup(root));
        assert_eq!(flat["events"][0]["changes"], back["events"][0]["changes"]);
        survivors.splice(first..=first, wanted);
        let restored: Vec<_> = items(&mut doc)
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(restored, survivors);
        let exploded = saved(&doc);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), after);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), exploded);
        ok(&mut doc, "undo", json!([]));
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn two_dimensioned_walls_can_move_as_one_and_split_after_reopening() {
    let (mut doc, ids) = project();
    let north = &ids[1];
    let south = &ids[2];
    ok(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":south},"binding":{"kind":"span","axis":"z"},"offset":[450,0,0]}]),
    );
    let before = saved(&doc);
    let old = lines(&mut doc);
    let reply = ok(&mut doc, "apply", group(json!([south, north])));
    let root = &reply["events"][0]["changes"]["created"][0];
    let after = saved(&doc);
    let moved = lines(&mut doc);
    let mut num = 0;
    for (prior, current) in old.iter().zip(&moved) {
        let leaf = &prior["paths"][0][0];
        if leaf == north || leaf == south {
            num += 1;
            let mut expected = prior.clone();
            expected["paths"] = json!([[root, leaf], [root, leaf]]);
            assert_eq!(current, &expected);
        } else {
            assert_eq!(current, prior);
        }
    }
    assert_eq!(num, 2);
    reject(
        &mut doc,
        "query",
        json!([{"op":"get","target":{"id":north}}]),
        "not_found",
    );
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let t = json!({"id":root});
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rotate","target":t,"axis":"z","degrees":90},
            {"op":"mirror","target":t,"axis":"x","at":100},
            {"op":"translate","target":t,"delta":[300,-100,250]}
        ]),
    );
    let rotated = saved(&doc);
    let mut reopened = Document::from_fm(&rotated).unwrap();
    let measurements = |doc: &mut Document, parent: Option<&Value>| {
        let ops: Vec<_> = [north, south]
            .iter()
            .map(|id| {
                let target = if let Some(id0) = parent {
                    json!({"root_id":id0,"path":[id]})
                } else {
                    json!({"id":id})
                };
                json!({"op":"measure","target":target})
            })
            .collect();
        let out = ok(doc, "query", json!(ops));
        out["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["geometry"].clone())
            .collect::<Vec<_>>()
    };
    let nested = measurements(&mut reopened, Some(root));
    let shifted = lines(&mut reopened);
    assert_ne!(shifted, moved);
    ok(&mut reopened, "apply", ungroup(root));
    assert_eq!(measurements(&mut reopened, None), nested);
    let dissolved = lines(&mut reopened);
    for ((a, b), c) in old.iter().zip(&shifted).zip(&dissolved) {
        let mut expected = b.clone();
        expected["paths"] = a["paths"].clone();
        assert_eq!(&expected, c);
    }
    let flat = saved(&reopened);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(reopened.export_fm(), rotated);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(reopened.export_fm(), flat);
    assert_eq!(lines(&mut Document::from_fm(&flat).unwrap()), dissolved);
}

#[test]
fn reject_stale_missing_mixed_protected_or_unsupported_placements_as_a_set() {
    let (mut doc, ids) = project();
    let walls = group(json!([ids[1], ids[2]]));
    let before = doc.export_fm();
    let ro = execute(&mut doc, Access::READ, "apply", walls.clone());
    assert_eq!(ro.error.unwrap().code, "permission");
    assert_eq!(doc.export_fm(), before);
    for (bad, why) in [
        (group(json!([])), "limit"),
        (group(json!(vec![&ids[1]; 256])), "limit"),
        (group(json!([ids[1], ids[1]])), "duplicate_target"),
        (group(json!([ids[1], "not-present"])), "not_found"),
        (group(json!([ids[1], ids[5]])), "placement"),
        (group(json!([ids[1], ids[7]])), "placement"),
        (ungroup(&json!(ids[2])), "placement"),
        (json!([{"op":"list"},walls[0]]), "invalid_request"),
        (json!([walls[0],{"op":"list"}]), "invalid_request"),
    ] {
        for action in ["preview", "validate", "apply"] {
            reject(&mut doc, action, bad.clone(), why);
        }
    }
    let rev = doc.status().revision;
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"围护","locked":true}]),
    );
    let payload = json!({"version":1,"action":"apply","base":rev,"steps":walls});
    let stale = doc.execute_json(Access::OWNER, &serde_json::to_vec(&payload).unwrap());
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert!(stale.events.is_empty());
    reject(&mut doc, "apply", group(json!([ids[0], ids[1]])), "locked");
    ok(&mut doc, "undo", json!([]));
    let made = ok(&mut doc, "apply", walls);
    let root = &made["results"][0]["parent"]["after"];
    reject(&mut doc, "apply", group(json!([root, ids[3]])), "placement");
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"围护","locked":true}]),
    );
    reject(&mut doc, "apply", ungroup(root), "locked");
    ok(&mut doc, "undo", json!([]));
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"覆色","rgb":[51,99,170]},
            {"op":"paint","target":{"id":root},"material":"覆色"}
        ]),
    );
    let painted = saved(&doc);
    let lifted = ok(&mut doc, "apply", ungroup(root));
    assert!(lifted["events"][0]["changes"]["topics"]
        .as_array()
        .unwrap()
        .contains(&json!("materials")));
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), painted);
}

#[test]
fn a_binding_to_a_root_or_a_member_blocks_relocation_without_parsing_unknown_json() {
    for typed in [true, false] {
        let (mut doc, ids) = project();
        let mut put = json!({"op":"set_document_data","plugin":"fixture","value":{"note":ids[1]}});
        if typed {
            put["schema"] = json!({"to":{"version":1,"objects":[{"id":ids[1]}]}});
        }
        ok(&mut doc, "apply", json!([put]));
        let mut doc = Document::from_fm(&saved(&doc)).unwrap();
        reject(
            &mut doc,
            "apply",
            group(json!([ids[2], ids[1]])),
            if typed {
                "object_in_use"
            } else {
                "protected_record"
            },
        );
        if typed {
            let done = ok(&mut doc, "apply", group(json!([ids[2], ids[3]])));
            let root = &done["results"][0]["parent"]["after"];
            let target = json!({"root_id":root,"path":[ids[3]]});
            ok(
                &mut doc,
                "apply",
                json!([{"op":"set_document_data","plugin":"child","value":{"x":1},
                "schema":{"to":{"version":1,"objects":[target]}}}]),
            );
            let mut doc = Document::from_fm(&saved(&doc)).unwrap();
            reject(&mut doc, "apply", ungroup(root), "object_in_use");
        }
    }
}

#[test]
fn capacity_failure_reverts_the_published_child_order_and_dimension_paths() {
    use formo_core::model::display::DrawingLimits;
    let (mut doc, ids) = project();
    doc.bind_drawing(DrawingLimits {
        placements: 8,
        triangles: 2000,
        edges: 2000,
    })
    .unwrap();
    let q = group(json!([ids[1], ids[3], ids[0]]));
    let prior = lines(&mut doc);
    for action in ["validate", "preview", "apply"] {
        reject(&mut doc, action, q.clone(), "display_limit");
        assert_eq!(doc.window_drawing().unwrap().items.len(), 8);
        assert_eq!(lines(&mut doc), prior);
        assert!(!doc.history_state().can_undo);
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":{"id":ids[1]},"delta":[300,0,0]}]),
    );
    assert_ne!(lines(&mut doc), prior);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(lines(&mut doc), prior);
}

#[test]
fn no_shift_of_native_rim_ids_or_implicit_detachment_from_an_instance() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48},
            {"op":"box","size":[300,20,50]},
            {"op":"box","size":[300,20,60]}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    reject(
        &mut doc,
        "apply",
        group(json!([ids[0], ids[2]])),
        "protected_curve",
    );
    reject(&mut doc, "apply", group(json!([ids[1]])), "protected_curve");
    let pair = ok(&mut doc, "apply", group(json!([ids[2], ids[3]])));
    let root = &pair["results"][0]["parent"]["after"];
    let mut doc = Document::from_fm(&saved(&doc)).unwrap();
    ok(&mut doc, "apply", ungroup(root));
    assert_eq!(saved(&doc), before);
}

#[test]
fn painted_split_face_and_free_edge_keep_attributes_and_blocked_layers() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"饰面"},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,1300,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2],[3,4]],"faces":[[[0,1,2]],[[0,2,3]]]},
            "attributes":{"edges":[{"edge":1,"layer":"饰面"},{"edge":4,"layer":"饰面","material":"B"},{"edge":5,"material":"A"}],
            "faces":[{"face":0,"material":"A","layer":"饰面","back_material":"B","hidden":true},
            {"face":1,"material":"B","double_sided":true}]}},
            {"op":"box","size":[1,1,1]}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    let group = group(ids.clone());
    let lock = json!([{"op":"set_layer_state","name":"饰面","locked":true}]);
    ok(&mut doc, "apply", lock.clone());
    reject(&mut doc, "apply", group.clone(), "layer");
    ok(&mut doc, "undo", json!([]));
    let done = ok(&mut doc, "apply", group);
    let root = &done["results"][0]["parent"]["after"];
    let mut doc = Document::from_fm(&saved(&doc)).unwrap();
    ok(&mut doc, "apply", lock);
    reject(&mut doc, "apply", ungroup(root), "layer");
    ok(&mut doc, "undo", json!([]));
    ok(&mut doc, "apply", ungroup(root));
    assert_eq!(saved(&doc), before);
}

#[test]
fn flattening_must_not_permanently_round_two_distinct_child_origins_together() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1000,1000,1000],"origin":[5,0,0]},
            {"op":"box","size":[1000,1000,1000],"origin":[6,0,0]}
        ]),
    );
    let joined = ok(
        &mut doc,
        "apply",
        group(made["events"][0]["changes"]["created"].clone()),
    );
    let root = &joined["results"][0]["parent"]["after"];
    let t = json!({"id":root});
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"translate","target":t,"delta":[65536000,0,0]}
        ]),
    );
    let snapshot = saved(&doc);
    let mut doc = Document::from_fm(&snapshot).unwrap();
    for action in ["preview", "validate", "apply"] {
        reject(&mut doc, action, ungroup(root), "precision");
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":t,"delta":[-65536000,0,0]}]),
    );
    ok(&mut doc, "apply", ungroup(root));
    let rows = items(&mut doc);
    assert_ne!(rows[0]["translation"][0], rows[1]["translation"][0]);
}

#[test]
fn dissolve_inherits_group_paint_only_when_the_member_has_none() {
    let mut doc = Document::default();
    let original = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"G","rgb":[216,111,93]},
            {"op":"define_material","name":"B","rgb":[15,69,143]},
            {"op":"box","as":"one","size":[10,20,30]},
            {"op":"box","as":"two","size":[10,20,30]},
            {"op":"box","as":"three","size":[10,20,30]},
            {"op":"paint","target":{"ref":"two"},"material":"G"},
            {"op":"paint","target":{"ref":"three"},"material":"B"},
            {"op":"define_layer","name":"外层"},
            {"op":"activate_layer","name":"外层"}
        ]),
    );
    let joined = ok(
        &mut doc,
        "apply",
        group(original["events"][0]["changes"]["created"].clone()),
    );
    let root = &joined["results"][0]["parent"]["after"];
    assert_eq!(items(&mut doc)[0]["layer"], "外层");
    ok(
        &mut doc,
        "apply",
        json!([{"op":"paint","target":{"id":root},"material":"G"}]),
    );
    let grouped = saved(&doc);
    let mut reopened = Document::from_fm(&grouped).unwrap();
    let changed = ok(&mut reopened, "apply", ungroup(root));
    let topics = changed["events"][0]["changes"]["topics"]
        .as_array()
        .unwrap();
    assert!(topics.contains(&json!("materials")) && topics.contains(&json!("layers")));
    let flat = saved(&reopened);
    let rows = items(&mut reopened);
    let rows = rows.as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["material"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["G", "G", "B"]
    );
    assert!(rows.iter().all(|r| r["layer"].is_null()));
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), grouped);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(saved(&reopened), flat);
}

#[test]
fn moving_a_cylinder_to_the_same_definition_ordinal_is_safe_but_lifting_it_is_not() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"box","size":[250,20,80]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    let done = ok(&mut doc, "apply", group(json!([ids[2], ids[0]])));
    let root = &done["results"][0]["parent"]["after"];
    let after = saved(&doc);
    let proto = |bytes: &[u8]| {
        serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["protos"][2].clone()
    };
    assert_eq!(proto(&before), proto(&after));
    reject(&mut doc, "apply", ungroup(root), "protected_curve");
    let mut open = Document::from_fm(&after).unwrap();
    reject(&mut open, "preview", ungroup(root), "protected_curve");
    ok(&mut doc, "undo", json!([]));
    assert_eq!(saved(&doc), before);
}
