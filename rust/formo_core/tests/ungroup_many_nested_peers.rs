// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Element, ElementKind, Request};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn request(doc: &Document, action: &str, steps: Value) -> Request {
    serde_json::from_value(json!({"version":1,"unit":"mm","action":action,
        "base":doc.status().revision,"steps":steps}))
    .unwrap()
}

// Each selected wrapper contains only a subgroup, never a direct instance.
// C holds a peer of the same definition. D looks identical but is unrelated.
fn fixture() -> (Vec<u8>, [[String; 3]; 4]) {
    let mut doc = Document::default();
    let branch = |name: &str, x: i32, source: &str| {
        json!({
            "op":"place_assembly","name":name,"origin":[x,0,0],"children":[
                {"op":"group","name":"Inside","children":[
                    {"op":"instance","target":{"ref":source}}
                ]}
            ]
        })
    };
    let steps = json!([
        {"op":"rectangle","as":"panel","size":[1000,1000]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"rectangle","as":"other","size":[1000,1000],"origin":[2000,0,0]},
        {"op":"make_component","target":{"ref":"other"}},
        branch("A",4000,"panel"), branch("B",6000,"panel"),
        branch("C",8000,"panel"), branch("D",10000,"other")
    ]);
    let reply = doc.execute(Access::OWNER, request(&doc, "apply", steps));
    assert!(reply.ok, "{reply:?}");
    let bytes = doc.export_fm();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let roots = file["scene"]["groups"].as_array().unwrap();
    let paths = ["A", "B", "C", "D"].map(|name| {
        let root = roots.iter().find(|row| row["name"] == name).unwrap();
        let child = &root["children"][0];
        [root, child, &child["children"][0]].map(|row| row["uid"].as_str().unwrap().to_owned())
    });
    (bytes, paths)
}

#[test]
fn ungroup_many_nested_peers_checks_unselected_ancestors_and_declared_paths() {
    let (initial, paths) = fixture();
    let [a, b, c, d] = &paths;
    for outside in [c, d] {
        let [root, middle, leaf] = outside;
        for (step, code) in [
            (
                json!({"op":"edit_objects","targets":[{"root_id":root,"path":[middle]}],
                "edit":{"op":"set_locked","locked":true}}),
                "locked",
            ),
            (
                json!({"op":"set_member_visibility","path":[root],"ids":[middle],"hidden":true}),
                "locked",
            ),
            (
                json!({"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
                "schema":{"to":{"version":1,"objects":[{"root_id":root,"path":[middle,leaf]}]}}}),
                "object_in_use",
            ),
        ] {
            let mut doc = Document::from_fm(&initial).unwrap();
            let guard = request(&doc, "apply", json!([step]));
            let applied = if code == "object_in_use" {
                doc.execute(Access::OWNER, guard)
            } else {
                doc.execute_gesture(guard)
            };
            assert!(applied.ok && applied.events.len() == 1, "{applied:?}");
            let guarded = doc.export_fm();
            let related = outside == c;
            if related {
                for pair in [[a, b], [b, a]] {
                    let before = doc.status();
                    let steps = pair.map(|p| json!({"op":"ungroup","id":p[0]}));
                    let reply = doc.execute_gesture(request(&doc, "apply", json!(steps)));
                    assert!(
                        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
                        "{reply:?}"
                    );
                    assert_eq!(reply.error.unwrap().code, code);
                    assert_eq!(doc.status(), before);
                    assert_eq!(doc.export_fm(), guarded);
                }
                let undo = doc.execute(Access::OWNER, request(&doc, "undo", json!([])));
                assert!(undo.ok, "{undo:?}");
                assert_eq!(doc.export_fm(), initial);
            }
            // After undoing the guard on C, or with D still protected, both
            // orders must lift exactly one level and retain all four peers.
            let before = doc.export_fm();
            for pair in [[a, b], [b, a]] {
                let mut current = Document::from_fm(&before).unwrap();
                let steps = pair.map(|p| json!({"op":"ungroup","id":p[0]}));
                let reply = current.execute_gesture(request(&current, "apply", json!(steps)));
                assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
                let after = current.export_fm();
                let reopened = Document::from_fm(&after).unwrap();
                assert_eq!(reopened.export_fm(), after);
                let face = Element {
                    kind: ElementKind::Face,
                    index: 0,
                };
                for path in [&a[1..], &b[1..], &c[..]] {
                    reopened
                        .capture_family_geometry(
                            &reopened.status().revision,
                            path,
                            4,
                            std::slice::from_ref(&face),
                        )
                        .unwrap();
                }
                let undo = current.execute(Access::OWNER, request(&current, "undo", json!([])));
                assert!(undo.ok, "{undo:?}");
                assert_eq!(current.export_fm(), before);
            }
        }
    }
}
