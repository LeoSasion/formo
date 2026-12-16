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
fn paths_cannot_write_change_owners_or_escape_the_parent() {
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
