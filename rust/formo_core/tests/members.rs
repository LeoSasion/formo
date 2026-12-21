// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let body =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap()))
}

fn fixture() -> (Document, Value) {
    let doc = Document::from_fm(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let example: Value =
        serde_json::from_str(include_str!("../../../examples/model/query-members.json")).unwrap();
    (doc, example["steps"].clone())
}

#[test]
fn paths_read_local_meshes_in_the_current_world_frame() {
    let (mut doc, steps) = fixture();
    let original = doc.export_fm();
    let result = run(&mut doc, "query", steps.clone());
    assert_eq!(result["ok"], true, "{:?}", result["error"]);
    let rows = &result["results"];
    assert_eq!(rows[0]["geometry"]["faces"], 18);
    assert_eq!(rows[0]["id"], "0200000000000002");
    let tip = &rows[1]["object"];
    assert_eq!(tip["editable"], false);
    assert_eq!(tip["translation"], json!([11., 15., 6.5]));
    assert_eq!(rows[2]["geometry"]["faces"], 6);
    assert_eq!(rows[2]["geometry"]["bounds"][1], json!([11., 15.5, 6.75]));
    assert_eq!(rows[4]["total"], 12);
    assert_eq!(rows[5]["sources"], 1);
    assert_eq!(rows[5]["solids"], 2);
    assert_eq!(doc.export_fm(), original);
    let edit = json!({"op":"translate","target":{"id":"0100000000000001"},"delta":[1000,0,0]});
    let moved = run(
        &mut doc,
        "apply",
        json!([steps[1], edit, steps[1], steps[2], steps[3]]),
    );
    assert_eq!(moved["results"][0], rows[1]);
    assert_eq!(
        moved["results"][2]["object"]["translation"],
        json!([12., 15., 6.5])
    );
    assert_eq!(
        moved["results"][3]["geometry"]["bounds"][1],
        json!([12., 15.5, 6.75])
    );
    assert_eq!(moved["results"][4], rows[3]);
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(
        run(&mut reopened, "query", steps.clone())["results"][1],
        moved["results"][2]
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), original);
    assert_eq!(run(&mut doc, "query", steps)["results"], *rows);
}

#[test]
fn paths_cannot_change_owners_or_escape_the_parent() {
    let (mut doc, steps) = fixture();
    let target = steps[1]["target"].clone();
    let root = json!({"id":target["root_id"]});
    let edit = json!({"op":"rename","target":root,"name":"pending"});
    let original = doc.export_fm();
    for (invalid, code) in [
        (json!({"op":"make_component","target":target}), "read_only"),
        (
            json!({"op":"instance","target":target,"origin":[0,0,0]}),
            "read_only",
        ),
        (
            json!({"op":"edit_objects","targets":[target],"edit":{"op":"set_locked","locked":false}}),
            "read_only",
        ),
        (
            json!({"op":"rename","target":{"id":"0302000000000003"},"name":"hidden"}),
            "not_found",
        ),
        (
            json!({"op":"get","target":{"root_id":target["root_id"],"path":[]}}),
            "limit",
        ),
        (
            json!({"op":"inspect","target":steps[0]["target"]}),
            "placement",
        ),
        (
            json!({"op":"measure","target":{"root_id":target["root_id"],"path":["0200000000000001","0302000000000003"]}}),
            "not_found",
        ),
        (
            json!({"op":"get","target":{"root_id":target["root_id"],"path":["preview:child:2"]}}),
            "id",
        ),
        (
            json!({"op":"summarize_objects","targets":[target,target]}),
            "duplicate_target",
        ),
    ] {
        let reply = run(&mut doc, "apply", json!([edit, steps[3], invalid]));
        assert_eq!(reply["error"]["code"], code, "{reply:?}");
        assert_eq!(reply["error"]["step"], 2);
        assert_eq!(reply["events"], json!([]));
        assert_eq!(reply["results"], json!([]));
        assert_eq!(doc.export_fm(), original);
    }
}

#[test]
fn nested_leaf_split_checks_the_handle_and_replays_with_the_same_file_data() {
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let outer = &mut file["scene"]["groups"][0];
    outer["children"].as_array_mut().unwrap().truncate(1);
    let floor = &mut outer["children"][0];
    floor["component"] = json!(false);
    floor["children"].as_array_mut().unwrap().truncate(1);
    floor["children"][0]["component"] = json!(false);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = doc.export_fm();
    let target = json!({"root_id":"0100000000000001",
        "path":["0200000000000001","0301000000000001"]});
    let read = json!({"op":"read_meshes","targets":[target]});
    let before = run(&mut doc, "query", json!([read]));
    let handle = &before["results"][0]["instances"][0]["handle"];
    let split = json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
    let invalid = run(&mut doc, "apply", json!([split, read, split]));
    assert_eq!(invalid["error"]["code"], "conflict", "{invalid:?}");
    assert_eq!(invalid["error"]["step"], 2);
    assert_eq!(invalid["events"], json!([]));
    assert_eq!(doc.export_fm(), original);
    let applied = run(
        &mut doc,
        "apply",
        json!([split, read, {"op":"measure","target":target}]),
    );
    assert_eq!(applied["ok"], true, "{:?}", applied["error"]);
    let after = &applied["results"][1];
    assert_eq!(
        after["definitions"][0]["points"].as_array().unwrap().len(),
        9
    );
    assert_eq!(
        after["instances"][0]["handle"],
        applied["results"][0]["handle"]
    );
    assert_eq!(applied["results"][2]["geometry"]["edges"], 13);
    assert_eq!(
        applied["events"][0]["changes"]["updated"],
        json!([target["root_id"]])
    );
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(
        run(&mut reopened, "query", json!([read]))["results"][0],
        *after
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), original);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn successive_private_edits_promote_the_first_remaining_member_reversibly() {
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let outer = &mut file["scene"]["groups"][0];
    outer["children"].as_array_mut().unwrap().truncate(1);
    outer["children"][0]["component"] = json!(false);
    // The example hides the second column. All three are edit targets here.
    outer["children"][0]["children"][1]
        .as_object_mut()
        .unwrap()
        .remove("hidden");
    let targets: Vec<_> = (1..=3)
        .map(|i| {
            json!({"root_id":outer["uid"],
        "path":[outer["children"][0]["uid"], format!("0301{i:012x}")]})
        })
        .collect();
    let read = json!({"op":"read_meshes","targets":targets});
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let mut images = vec![doc.export_fm()];
    for (i, definitions) in [(0, 2), (1, 3), (0, 3), (2, 3)] {
        let old = run(&mut doc, "query", json!([read]));
        let before = &old["results"][0]["instances"];
        let step = json!({"op":"edit_topology","target":targets[i],"expected":before[i]["handle"],
            "scope":{"kind":"instance"},"edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
        let made = run(&mut doc, "apply", json!([step, read]));
        assert_eq!(made["ok"], true, "{:?}", made["error"]);
        let after = &made["results"][1];
        assert_eq!(after["definitions"].as_array().unwrap().len(), definitions);
        for j in 0..targets.len() {
            assert_eq!(
                after["instances"][j]["handle"] == before[j]["handle"],
                i != j
            );
        }
        let saved = doc.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(
            run(&mut reopened, "query", json!([read]))["results"][0],
            *after
        );
        assert_eq!(run(&mut doc, "query", json!([read]))["results"][0], *after);
        images.push(saved);
    }
    for image in images.iter().rev().skip(1) {
        assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
        assert_eq!(&doc.export_fm(), image);
    }
    for image in images.iter().skip(1) {
        assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
        assert_eq!(&doc.export_fm(), image);
    }
}

#[test]
fn a_subtree_summary_matches_explicit_addresses_and_preserves_the_file() {
    let (mut doc, _) = fixture();
    let before = doc.export_fm();
    let plan: Value = serde_json::from_str(include_str!(
        "../../../examples/model/summarize-assembly.json"
    ))
    .unwrap();
    let reply = run(&mut doc, "query", plan["steps"].clone());
    assert_eq!(reply["ok"], true, "{reply:?}");
    let floors = 1..=2;
    let targets: Vec<_> = floors
        .flat_map(|i| {
            (1..=3).map(move |j| {
                json!({
                    "root_id":"0100000000000001",
                    "path":[format!("02{i:014x}"),format!("03{i:02x}{j:012x}")]
                })
            })
        })
        .collect();
    let explicit = run(
        &mut doc,
        "query",
        json!([
            {"op":"summarize_objects","targets":targets},
            {"op":"summarize_objects","targets":&targets[3..]}
        ]),
    );
    assert_eq!(reply, explicit);
    assert_eq!(reply["results"][0]["placements"], 6);
    assert_eq!(reply["results"][1]["solids"], 3);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn summarize_unpublished_tree_in_preview_and_after_reopening() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let mut plan: Value =
        serde_json::from_str(include_str!("../../../examples/model/place-assembly.json")).unwrap();
    plan["steps"].as_array_mut().unwrap().push(json!({
        "op":"summarize_assembly","target":{"ref":"building"}
    }));
    let dry = run(&mut doc, "preview", plan["steps"].clone());
    assert_eq!(dry["ok"], true, "{dry:?}");
    assert_eq!(doc.export_fm(), empty);
    let applied = run(&mut doc, "apply", plan["steps"].clone());
    let summary = &applied["results"][10];
    assert_eq!(*summary, dry["results"][10]);
    assert_eq!(summary["geometry"], applied["results"][9]["geometry"]);
    assert_eq!(summary["placements"], 3);
    assert_eq!(summary["area_m2"], 66.);
    assert_eq!(summary["volume_m3"], 18.);
    let final_file = doc.export_fm();
    let mut reopened = Document::from_fm(&final_file).unwrap();
    let id = &applied["results"][5]["object"]["id"];
    let read = json!({"op":"summarize_assembly","target":{"id":id}});
    assert_eq!(
        run(&mut reopened, "query", json!([read]))["results"][0],
        *summary
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), final_file);
}
