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
        let mut doc = Document::default();
        let mut setup = vec![
            json!({"op":"define_material","name":"A","rgb":[255,0,0]}),
            json!({"op":"define_material","name":"B","rgb":[0,0,255]}),
            json!({"op":"build_mesh","as":"panel",
                "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                        "faces":[[[0,1,2,3]]]},
                "attributes":{"faces":[row]}}),
        ];
        if shared {
            setup.push(json!({"op":"make_component","target":{"ref":"panel"}}));
            setup.push(
                json!({"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0],"as":"copy"}),
            );
        }
        let painted = if shared { "copy" } else { "panel" };
        setup.push(json!({"op":"paint","target":{"ref":painted},"material":"B"}));
        let made = run(&mut doc, "apply", json!(setup));
        assert!(made.ok, "{:?}", made.error);
        let target = json!({"id":made.events[0].changes.created[0]});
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
            step["scope"] = json!({"kind":"definition","expected":2});
        }
        let before = doc.export_fm();
        let revision = doc.status().revision;
        for action in ["preview", "apply"] {
            let reply = run(&mut doc, action, json!([step]));
            if conflict {
                assert_eq!(reply.error.unwrap().code, "attribute_conflict");
                assert!(reply.events.is_empty());
            } else {
                assert!(reply.ok, "{:?}", reply.error);
            }
            if conflict || action == "preview" {
                assert_eq!(doc.export_fm(), before);
                assert_eq!(doc.status().revision, revision);
            }
        }
    }
}
