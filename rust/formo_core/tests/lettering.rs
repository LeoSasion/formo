// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn apply(doc: &mut Document, steps: Value, action: &str, remove: bool, ok: bool) -> Value {
    let bytes = doc.export_fm();
    let status = doc.status();
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"base":status.revision,"unit":"mm","steps":steps}),
    )
    .unwrap();
    let res = doc.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(res.ok, ok, "{res:?}");
    if !ok || action == "preview" {
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), bytes);
        assert!(res.events.is_empty());
    } else {
        assert_eq!(res.events.len(), 1);
    }
    json!(res)
}
fn text(depth: f64) -> Value {
    json!([{"op":"solid_text","settings":{"text":"O i","font":"Sample","height":500,"thickness":depth,"bold":false,"italic":false},
    "glyphs":[{"character":0,"contours":[[[0,0],[4,0],[4,4],[0,4]],[[1,1],[1,3],[3,3],[3,1]]]},
    {"character":2,"contours":[[[6,0],[7,0],[7,2],[6,2]],[[6,3],[7,3],[7,4],[6,4]]]}]}])
}
#[test]
fn lettering_roundtrip_and_replace() {
    let mut doc = Document::default();
    let mut step = text(50.);
    step[0]["origin"] = json!([1000, 0, 2200]);
    step[0]["normal"] = json!([0, -1, 1]);
    apply(&mut doc, step.clone(), "preview", false, true);
    let result = apply(&mut doc, step, "apply", false, true);
    let id = result["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    assert_eq!(doc.text_settings(id).unwrap().height, 0.5);
    let placed = doc.export_fm();
    let mut doc = Document::from_fm(&placed).unwrap();
    assert_eq!(doc.text_settings(id).unwrap().thickness, 0.05);
    let mut update = text(0.);
    update[0]["replace"] = json!(id);
    apply(&mut doc, update.clone(), "apply", false, false);
    apply(&mut doc, update.clone(), "preview", true, true);
    let result = apply(&mut doc, update, "apply", true, true);
    let change = &result["events"][0]["changes"];
    assert_eq!(change["updated"][0], id);
    assert_eq!(change["members"]["removed"].as_array().unwrap().len(), 2);
    assert_eq!(change["members"]["created"].as_array().unwrap().len(), 2);
    let flat = doc.export_fm();
    let flat_file: Value = serde_json::from_slice(&flat).unwrap();
    assert_eq!(flat_file["igz_format"], 8);
    assert_eq!(
        flat_file["scene"]["groups"][0]["xform"],
        serde_json::from_slice::<Value>(&placed).unwrap()["scene"]["groups"][0]["xform"]
    );
    assert_eq!(
        Document::from_fm(&flat)
            .unwrap()
            .text_settings(id)
            .unwrap()
            .thickness,
        0.
    );
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(placed, doc.export_fm());
    apply(&mut doc, json!([]), "redo", false, false);
    apply(&mut doc, json!([]), "redo", true, true);
    assert_eq!(flat, doc.export_fm());
}
#[test]
fn lettering_protects_bound_letter_and_preserves_parent_paint() {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([{"op":"define_material","name":"Sand","rgb":[200,180,120]}]),
        "apply",
        false,
        true,
    );
    let result = apply(&mut doc, text(80.), "apply", false, true);
    let id = result["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    apply(
        &mut doc,
        json!([{"op":"paint","target":{"id":id},"material":"Sand"}]),
        "apply",
        false,
        true,
    );
    let mut update = text(20.);
    update[0]["replace"] = json!(id);
    apply(&mut doc, update.clone(), "apply", true, true);
    let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let sign = &file["scene"]["groups"][0];
    assert_eq!(sign["material"]["mat"], "Sand");
    let target = json!({"root_id":id,"path":[sign["children"][0]["uid"]]});
    let query = serde_json::from_value(
        json!({"version":1,"action":"query","steps":[{"op":"read_meshes","targets":[target]}]}),
    )
    .unwrap();
    let read = json!(doc.execute(Access::OWNER, query));
    assert_eq!(read["ok"], true, "{read}");
    let handle = &read["results"][0]["instances"][0]["handle"];
    let graph = &read["results"][0]["definitions"][0];
    assert!(graph["faces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f.as_array().unwrap().len() == 2));
    apply(
        &mut doc,
        json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":handle,"vertices":[0,1]},"offset":[100,0,200]}]),
        "apply",
        false,
        true,
    );
    update[0]["settings"]["thickness"] = json!(90);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    let err = apply(&mut doc, update, "apply", true, false);
    assert_eq!(err["error"]["code"], "object_in_use");
}
#[test]
fn lettering_rejects_invalid_or_untrusted_contours() {
    let mut doc = Document::default();
    for depth in [-1., 1e-12, 1e7] {
        apply(&mut doc, text(depth), "apply", false, false);
    }
    let mut bad = text(40.);
    bad[0]["glyphs"][0]["character"] = json!(1);
    apply(&mut doc, bad, "apply", false, false);
    let req=serde_json::from_value(json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"mm","steps":text(50.)})).unwrap();
    assert!(!doc.execute(Access::OWNER, req).ok);
}
