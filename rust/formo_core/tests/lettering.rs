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
    check_bound_sign(reject_sign_copy);
}

fn check_bound_sign(reject: fn(&mut Document, &str)) {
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
    reject(&mut doc, id);
}
fn sign_copies(doc: &Document, id: &str) -> formo_api::Request {
    serde_json::from_value(json!({
        "version":1, "action":"apply", "base":doc.status().revision, "unit":"mm",
        "steps":[
            {"op":"duplicate","target":{"id":id},"as":"one"},
            {"op":"edit_objects","targets":[{"ref":"one"}],"edit":{"op":"translate","delta":[2000,0,0]}},
            {"op":"duplicate","target":{"id":id},"as":"two"},
            {"op":"edit_objects","targets":[{"ref":"two"}],"edit":{"op":"translate","delta":[4000,0,0]}}
        ]
    })).unwrap()
}

fn painted_sign() -> (Document, String) {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([
            {"op":"define_layer","name":"Signs"},
            {"op":"define_material","name":"Sand","rgb":[200,180,120]},
            {"op":"activate_layer","name":"Signs"}
        ]),
        "apply",
        false,
        true,
    );
    let mut sign = text(80.);
    sign[0]["origin"] = json!([1000, 0, 1500]);
    sign[0]["normal"] = json!([0, -1, 0]);
    let created = apply(&mut doc, sign, "apply", false, true);
    let id = created["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    apply(
        &mut doc,
        json!([
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"paint","target":{"id":id},"material":"Sand"}
        ]),
        "apply",
        false,
        true,
    );
    (doc, id.to_owned())
}

#[test]
fn lettering_copy_rebinds_each_glyph_on_duplicate_paste_and_reopened_edit() {
    let (mut doc, id) = painted_sign();
    let id = id.as_str();
    let before = doc.export_fm();
    let request = sign_copies(&doc, id);
    // Ordinary recipes still cannot duplicate a container.
    let denied = doc.execute(Access::OWNER, request.clone());
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(doc.export_fm(), before);
    let first = doc.execute_gesture(request);
    assert!(first.ok, "{first:?}");
    assert_eq!(first.events.len(), 1);
    let copies = &first.events[0].changes.created;
    assert_eq!(copies.len(), 2);
    let three = doc.export_fm();
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), before);
    apply(&mut doc, json!([]), "redo", true, true);
    assert_eq!(doc.export_fm(), three);

    // Freeze the copy, not the original. The clipboard and each placement
    // allocate distinct children. No record may point to an earlier child.
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(copies[0].clone(), vec![])])
        .unwrap();
    let pasted = doc.paste_geometry_array(&base, &[], &clip, &[[0., 2., 0.], [0., 4., 0.]]);
    assert!(pasted.ok, "{pasted:?}");
    assert_eq!(pasted.events.len(), 1);
    let targets = &pasted.events[0].changes.created;
    assert_eq!(targets.len(), 2);
    let five = doc.export_fm();
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), three);
    apply(&mut doc, json!([]), "redo", true, true);
    assert_eq!(doc.export_fm(), five);
    let mut doc = Document::from_fm(&five).unwrap();
    assert_eq!(doc.export_fm(), five);
    let file: Value = serde_json::from_slice(&five).unwrap();
    let groups = file["scene"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 5);
    let mut all_ids = std::collections::HashSet::new();
    let settings = doc.text_settings(id).unwrap();
    for group in groups {
        let root = group["uid"].as_str().unwrap();
        assert!(all_ids.insert(root));
        assert_eq!(doc.text_settings(root), Some(settings));
        assert_eq!(group["layer"], "Signs");
        assert_eq!(group["material"]["mat"], "Sand");
        let glyphs = group["children"].as_array().unwrap();
        let letters = group["text3d"]["letters"].as_array().unwrap();
        assert_eq!(glyphs.len(), 2);
        assert_eq!(letters.len(), glyphs.len());
        for (index, (child, record)) in glyphs.iter().zip(letters).enumerate() {
            assert!(all_ids.insert(child["uid"].as_str().unwrap()));
            assert_eq!(record[0], child["uid"]);
            assert_eq!(record[1], child["name"]);
            assert_eq!(record[2], groups[0]["text3d"]["letters"][index][2]);
        }
    }
    let target = &targets[0];
    let mut edit = text(20.);
    edit[0]["replace"] = json!(target);
    let updated = apply(&mut doc, edit, "apply", true, true);
    let members = &updated["events"][0]["changes"]["members"];
    assert_eq!(members["created"].as_array().unwrap().len(), 2);
    for row in members["created"].as_array().unwrap() {
        assert!(!all_ids.contains(row.as_str().unwrap()));
    }
    let changed = doc.export_fm();
    let current: Value = serde_json::from_slice(&changed).unwrap();
    let reopened = Document::from_fm(&changed).unwrap();
    for (i, old) in groups.iter().enumerate() {
        let next = &current["scene"]["groups"][i];
        let root = old["uid"].as_str().unwrap();
        if root == target {
            assert_eq!(reopened.text_settings(root).unwrap().thickness, 0.02);
            for key in ["uid", "xform", "layer", "material"] {
                assert_eq!(next[key], old[key]);
            }
        } else {
            assert_eq!(next, old);
            assert_eq!(reopened.text_settings(root).unwrap().thickness, 0.08);
        }
    }
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), five);
    apply(&mut doc, json!([]), "redo", true, true);
    assert_eq!(doc.export_fm(), changed);
}

fn reject_sign_copy(doc: &mut Document, id: &str) {
    let before = doc.export_fm();
    let status = doc.status();
    let failed = doc.execute_gesture(sign_copies(doc, id));
    assert!(!failed.ok && failed.events.is_empty(), "{failed:?}");
    assert!(doc
        .capture_geometry(&status.revision, &[], vec![(id.to_owned(), vec![])])
        .is_err());
    let dest = Document::default();
    assert!(dest
        .prepare_model_insert(
            &dest.status().revision,
            doc,
            &status.revision,
            "Sign".into()
        )
        .is_err());
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn lettering_copy_refuses_a_mismatched_record_or_individually_repainted_letter() {
    check_modified_signs(reject_sign_copy);
}

fn check_modified_signs(reject: fn(&mut Document, &str)) {
    let mut doc = Document::default();
    let created = apply(&mut doc, text(50.), "apply", false, true);
    let id = created["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    let saved = String::from_utf8(doc.export_fm()).unwrap();
    let file: Value = serde_json::from_str(&saved).unwrap();
    let sign = &file["scene"]["groups"][0];
    let stamp = sign["text3d"]["letters"][0][2].as_str().unwrap();
    // Preserve canonical native key ordering and a valid record shape.
    // Only the stamp of the first child no longer matches its real mesh.
    let damaged = saved.replacen(stamp, "00000000000000000000000000000000", 1);
    assert_ne!(damaged, saved);
    let mut mismatched = Document::from_fm(damaged.as_bytes()).unwrap();
    assert!(mismatched.text_settings(id).is_none());
    reject(&mut mismatched, id);

    apply(
        &mut doc,
        json!([{"op":"define_material","name":"Sand","rgb":[200,180,120]}]),
        "apply",
        false,
        true,
    );
    let target = json!({"root_id":id, "path":[sign["children"][0]["uid"]]});
    let painted = doc.execute_gesture(serde_json::from_value(json!({
        "version":1,"action":"apply","base":doc.status().revision,
        "steps":[{"op":"edit_objects","targets":[target],"edit":{"op":"paint","material":"Sand"}}]
    })).unwrap());
    // An ordinary group edit cannot paint this child. Reproduce the FM state
    // left by painting an individual glyph inside the desktop editor.
    assert!(!painted.ok && painted.events.is_empty());
    assert!(doc.text_settings(id).is_some());
    apply(
        &mut doc,
        json!([{"op":"paint","target":{"id":id},"material":"Sand"}]),
        "apply",
        false,
        true,
    );
    // Reuse the actual FM paint bytes, preserving numeric precision and key order.
    let painted = String::from_utf8(doc.export_fm()).unwrap();
    let start = painted.find(r#""material":{"#).unwrap();
    let end = start + painted[start..].find(r#""name":"#).unwrap();
    let name = r#""name":"O","#;
    let altered = painted.replacen(name, &format!("{}{name}", &painted[start..end]), 1);
    assert_ne!(painted, altered);
    let mut changed = Document::from_fm(altered.as_bytes()).unwrap();
    assert!(changed.text_settings(id).is_none());
    reject(&mut changed, id);
}

#[test]
fn lettering_copy_flat_sign_and_instance_keep_distinct_links_after_transfer() {
    let mut doc = Document::default();
    let made = apply(&mut doc, text(0.), "apply", false, true);
    let sign = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    let family = apply(
        &mut doc,
        json!([
            {"op":"box","size":[100,100,100],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"instance","target":{"ref":"post"},"origin":[2000,0,0]}
        ]),
        "apply",
        false,
        true,
    );
    let instance = family["events"][0]["changes"]["created"][1]
        .as_str()
        .unwrap();
    let before = doc.export_fm();
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(
            &base,
            &[],
            vec![(sign.into(), vec![]), (instance.into(), vec![])],
        )
        .unwrap();
    assert!(clip.component_selection() && clip.permits_path(&[]));
    assert!(!clip.permits_embedding() && clip.permits_transfer(&[]));
    let mut target = Document::default();
    assert!(target.import_geometry_clip(&doc, &clip).is_err());
    let imported = target.import_component_clip(&doc, &clip).unwrap();
    assert!(imported.creates_definitions() && !imported.permits_embedding());
    let result = target.paste_geometry_array(
        &target.status().revision,
        &[],
        &imported,
        &[[0.; 3], [0., 3., 0.]],
    );
    assert!(result.ok && result.events.len() == 1, "{result:?}");
    let linked = target.export_fm();
    let project = Document::from_fm(&linked).unwrap();
    let file: Value = serde_json::from_slice(&linked).unwrap();
    let rows = &file["scene"]["groups"];
    assert_eq!(rows[1]["proto"], rows[3]["proto"]);
    assert_ne!(rows[1]["uid"], instance);
    assert_ne!(rows[1]["uid"], rows[3]["uid"]);
    for i in [0, 2] {
        let uid = rows[i]["uid"].as_str().unwrap();
        assert_ne!(uid, sign);
        assert_eq!(project.text_settings(uid), doc.text_settings(sign));
    }
    assert!(doc.prepare_root_cut(&clip).is_ok());
    assert!(doc.prepare_component_cut(&clip).is_err());
    assert_eq!(doc.export_fm(), before);
    let copied = doc.paste_geometry(&base, &[], &clip, [0., 3., 0.]);
    assert!(copied.ok && copied.events.len() == 1, "{copied:?}");
    let fm = doc.export_fm();
    let reopened = Document::from_fm(&fm).unwrap();
    let file: Value = serde_json::from_slice(&fm).unwrap();
    let rows = file["scene"]["groups"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    let new_id = rows[3]["uid"].as_str().unwrap();
    assert_ne!(sign, new_id);
    assert_eq!(reopened.text_settings(new_id).unwrap().thickness, 0.);
    assert_ne!(
        rows[0]["children"][0]["proto"],
        rows[3]["children"][0]["proto"]
    );
    assert_eq!(rows[1]["proto"], rows[2]["proto"]);
    assert_eq!(rows[2]["proto"], rows[4]["proto"]);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), before);
    apply(&mut doc, json!([]), "redo", true, true);
    assert_eq!(doc.export_fm(), fm);

    // Re-capture the originals after the first copy. The other post is now
    // another surviving occurrence of the same definition.
    assert!(doc.prepare_root_cut(&clip).is_err());
    let base = doc.status().revision;
    let ids = vec![sign.to_owned(), instance.to_owned()];
    let captured = doc
        .capture_geometry(
            &base,
            &[],
            ids.iter().map(|id| (id.clone(), vec![])).collect(),
        )
        .unwrap();
    let staged = doc.prepare_root_cut(&captured).unwrap();
    assert!(staged.permits_transfer(&[]) && !staged.permits_embedding());
    let cut = doc.remove_reviewed_groups(CONFIRMED, base, ids.clone(), &[]);
    assert!(cut.ok && cut.events.len() == 1, "{cut:?}");
    assert_eq!(cut.events[0].changes.removed, ids);
    assert!(doc.prepare_root_cut(&captured).is_err());
    assert!(target
        .import_component_clip(&doc, &staged)
        .unwrap()
        .creates_definitions());
    assert_eq!(target.export_fm(), linked);
    let pasted = doc.paste_geometry(&doc.status().revision, &[], &staged, [0.; 3]);
    assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
    let restored = doc.export_fm();
    let reopened = Document::from_fm(&restored).unwrap();
    assert_eq!(reopened.export_fm(), restored);
    let file: Value = serde_json::from_slice(&restored).unwrap();
    let live = file["scene"]["groups"].as_array().unwrap();
    assert_eq!(live.len(), 5);
    for (i, old) in [1, 3, 4].into_iter().enumerate() {
        assert_eq!(live[i]["uid"], rows[old]["uid"]);
    }
    assert_eq!(live[0]["proto"], live[2]["proto"]);
    assert_eq!(live[0]["proto"], live[4]["proto"]);
    assert_ne!(live[4]["uid"], instance);
    let replacement = live[3]["uid"].as_str().unwrap();
    assert_ne!(replacement, sign);
    assert_ne!(replacement, new_id);
    assert!(reopened.text_settings(sign).is_none());
    assert_eq!(
        reopened.text_settings(replacement),
        reopened.text_settings(new_id)
    );
    assert_eq!(reopened.text_settings(replacement).unwrap().thickness, 0.);
    for i in 0..2 {
        let child = &live[3]["children"][i]["uid"];
        assert_ne!(child, &rows[0]["children"][i]["uid"]);
        assert_ne!(child, &rows[3]["children"][i]["uid"]);
        assert_eq!(child, &live[3]["text3d"]["letters"][i][0]);
    }
}

fn sign_guards(id: &str) -> [Value; 3] {
    [
        json!({"op":"set_document_data","plugin":"fixture","value":{"note":id}}),
        json!({"op":"set_document_data","plugin":"fixture","value":{"note":id},
            "schema":{"to":{"version":1,"objects":[{"id":id}]}}}),
        json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"set_locked","locked":true}}),
    ]
}

#[test]
fn lettering_copy_keeps_project_scope_protected_records_and_history_intact() {
    let mut doc = Document::default();
    let created = apply(&mut doc, text(50.), "apply", false, true);
    let id = created["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    let source = doc.export_fm();
    let status = doc.status();
    let clip = doc
        .capture_geometry(&status.revision, &[], vec![(id.to_owned(), vec![])])
        .unwrap();
    let mut target = Document::default();
    let empty = target.export_fm();
    let target_status = target.status();
    // Only an explicitly rebound snapshot can enter the other project.
    assert!(clip.permits_transfer(&[]) && !clip.permits_embedding());
    let local = target.import_geometry_clip(&doc, &clip).unwrap();
    assert!(!local.permits_embedding());
    assert!(!local.permits_transfer(&[]));
    assert!(doc.import_geometry_clip(&target, &local).is_err());
    assert!(target
        .prepare_model_insert(
            &target_status.revision,
            &doc,
            &status.revision,
            "Sign".into()
        )
        .is_ok());
    let denied = target.paste_geometry(&target_status.revision, &[], &clip, [2., 0., 0.]);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(target.status(), target_status);
    assert_eq!(target.export_fm(), empty);
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), source);

    for guard in sign_guards(id) {
        apply(&mut doc, json!([guard]), "apply", false, true);
        reject_sign_copy(&mut doc, id);
        // Rejected operations must leave the prior undo intact.
        apply(&mut doc, json!([]), "undo", false, true);
        assert_eq!(doc.export_fm(), source);
    }
    let pad = apply(
        &mut doc,
        json!([{"op":"rectangle","size":[1000,1000]}]),
        "apply",
        false,
        true,
    );
    let group = apply(
        &mut doc,
        json!([{"op":"group_objects","name":"Room",
        "ids":pad["events"][0]["changes"]["created"]}]),
        "apply",
        false,
        true,
    );
    let room = group["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    let before = doc.export_fm();
    let base = doc.status();
    // A second root would require wrapping the text inside a synthetic group.
    assert!(target
        .prepare_model_insert(&target_status.revision, &doc, &base.revision, "Room".into())
        .is_err());
    let mut other = Document::from_fm(&before).unwrap();
    let path = [room.to_owned()];
    let rebound = other.import_geometry_clip(&doc, &clip).unwrap();
    assert!(!clip.permits_transfer(&path) && !rebound.permits_path(&path));
    let denied = other.paste_geometry(&other.status().revision, &path, &rebound, [2., 0., 0.]);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(other.export_fm(), before);
    let denied = doc.paste_geometry(&base.revision, &path, &clip, [2., 0., 0.]);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(doc.status(), base);
    assert_eq!(doc.export_fm(), before);
}

fn check_rebound_sign(original: &Value, fresh: &Value) {
    let mut ids = std::collections::HashSet::new();
    for sign in [original, fresh] {
        assert!(ids.insert(sign["uid"].as_str().unwrap()));
        let children = sign["children"].as_array().unwrap();
        assert_eq!(children.len(), 2);
        for (i, glyph) in children.iter().enumerate() {
            assert!(ids.insert(glyph["uid"].as_str().unwrap()));
            let record = &sign["text3d"]["letters"][i];
            assert_eq!(record[0], glyph["uid"]);
            assert_eq!(record[1], glyph["name"]);
            assert_eq!(record[2], original["text3d"]["letters"][i][2]);
        }
    }
}

#[test]
fn lettering_transfer_copy_cut_and_single_model_insert_reopen_as_independent_editable_signs() {
    for (cut, insert, conflict) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, true, true),
    ] {
        let (mut source, id) = painted_sign();
        let original = source.export_fm();
        let file: Value = serde_json::from_slice(&original).unwrap();
        let old = &file["scene"]["groups"][0];
        let settings = source.text_settings(&id).unwrap().clone();
        let base = source.status().revision;
        let frozen = source
            .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
            .unwrap();
        let mut target = Document::default();
        if !insert {
            apply(
                &mut target,
                json!([
                    {"op":"define_layer","name":"Signs"},
                    {"op":"define_material","name":"Sand","rgb":[200,180,120]}
                ]),
                "apply",
                false,
                true,
            );
        } else if conflict {
            apply(
                &mut target,
                json!([{"op":"define_material","name":"Sand","rgb":[1,2,3]}]),
                "apply",
                false,
                true,
            );
            assert!(target.import_geometry_clip(&source, &frozen).is_err());
        }
        if cut {
            let removed =
                source.remove_reviewed_groups(CONFIRMED, base.clone(), vec![id.clone()], &[]);
            assert!(removed.ok && removed.events.len() == 1, "{removed:?}");
            assert!(source.text_settings(&id).is_none());
        }
        let retained = source.export_fm();
        let before = target.export_fm();
        let revision = target.status().revision;
        let local = if insert {
            let opened = Document::from_fm(&original).unwrap();
            target
                .prepare_model_insert(&revision, &opened, &opened.status().revision, "Sign".into())
                .unwrap()
        } else {
            target.import_geometry_clip(&source, &frozen).unwrap()
        };
        assert_eq!(target.export_fm(), before);
        assert!(local.permits_path(&[]) && !local.permits_embedding());
        let pasted = target.paste_geometry(&revision, &[], &local, [0.; 3]);
        assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
        let [new_id] = pasted.events[0].changes.created.as_slice() else {
            panic!("expected one sign")
        };
        let after = target.export_fm();
        let result: Value = serde_json::from_slice(&after).unwrap();
        let groups = result["scene"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group["uid"], new_id.as_str());
        assert_eq!(group["xform"], old["xform"]);
        assert_eq!(group["layer"], "Signs");
        assert_eq!(
            group["material"]["mat"],
            if conflict { "Sand (2)" } else { "Sand" }
        );
        if conflict {
            let previous: Value = serde_json::from_slice(&before).unwrap();
            let palette = result["scene"]["materials"].as_array().unwrap();
            assert_eq!(palette.len(), 2);
            assert_eq!(palette[0], previous["scene"]["materials"][0]);
        }
        check_rebound_sign(old, group);
        apply(&mut target, json!([]), "undo", false, true);
        assert_eq!(target.export_fm(), before);
        apply(&mut target, json!([]), "redo", true, true);
        assert_eq!(target.export_fm(), after);
        assert_eq!(source.export_fm(), retained);
        if cut {
            apply(&mut source, json!([]), "undo", false, true);
            assert_eq!(source.export_fm(), original);
            apply(&mut source, json!([]), "redo", true, true);
            assert_eq!(source.export_fm(), retained);
            assert_eq!(target.export_fm(), after);
        }
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert_eq!(reopened.text_settings(new_id), Some(&settings));
        let mut edit = text(20.);
        edit[0]["replace"] = json!(new_id);
        apply(&mut reopened, edit, "apply", true, true);
        assert_eq!(reopened.text_settings(new_id).unwrap().thickness, 0.02);
        assert_eq!(source.export_fm(), retained);
        apply(&mut reopened, json!([]), "undo", false, true);
        assert_eq!(reopened.export_fm(), after);
    }
}

#[test]
fn lettering_transfer_rechecks_the_destination_layer_and_paint_before_commit() {
    let (source, id) = painted_sign();
    let before = source.export_fm();
    let base = source.status().revision;
    let clip = source
        .capture_geometry(&base, &[], vec![(id, vec![])])
        .unwrap();
    let mut target = Document::default();
    assert!(target.import_geometry_clip(&source, &clip).is_err());
    apply(
        &mut target,
        json!([
            {"op":"define_layer","name":"Signs"},
            {"op":"define_material","name":"Sand","rgb":[200,180,120]}
        ]),
        "apply",
        false,
        true,
    );
    let valid = target.export_fm();
    let bound = target.import_geometry_clip(&source, &clip).unwrap();
    for step in [
        json!({"op":"set_layer_state","name":"Signs","locked":true}),
        json!({"op":"set_material_color","name":"Sand","rgb":[1,2,3]}),
    ] {
        apply(&mut target, json!([step]), "apply", false, true);
        let prior = target.export_fm();
        let status = target.status();
        if step["op"] == "set_layer_state" {
            assert!(target
                .prepare_model_insert(&status.revision, &source, &base, "Sign".into())
                .is_err());
        } else {
            assert!(target.import_geometry_clip(&source, &clip).is_err());
        }
        let denied = target.paste_geometry(&status.revision, &[], &bound, [0.; 3]);
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!(target.status(), status);
        assert_eq!(target.export_fm(), prior);
        apply(&mut target, json!([]), "undo", false, true);
        assert_eq!(target.export_fm(), valid);
    }
    assert_eq!(source.export_fm(), before);
}

#[test]
fn lettering_transfer_to_a_qt_project_keeps_the_original_tree_and_native_text_editable() {
    let mut source = Document::default();
    let made = apply(&mut source, text(50.), "apply", false, true);
    let id = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    let original = source.export_fm();
    let native: Value = serde_json::from_slice(&original).unwrap();
    let base = source.status().revision;
    let clip = source
        .capture_geometry(&base, &[], vec![(id.into(), vec![])])
        .unwrap();
    for insert in [false, true] {
        let mut target =
            Document::from_fm(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
        let before = target.export_fm();
        let old: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(old["igz_format"], 1);
        let revision = target.status().revision;
        let local = if insert {
            target
                .prepare_model_insert(&revision, &source, &base, "Sign".into())
                .unwrap()
        } else {
            target.import_geometry_clip(&source, &clip).unwrap()
        };
        let pasted = target.paste_geometry(&revision, &[], &local, [10., 0., 0.]);
        assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
        let fresh = &pasted.events[0].changes.created[0];
        let check_original = |file: &Value| {
            assert_eq!(file["app_version"], old["app_version"]);
            assert_eq!(file["scene"]["groups"][0], old["scene"]["groups"][0]);
            for (i, proto) in old["scene"]["protos"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                assert_eq!(file["scene"]["protos"][i], *proto);
            }
            for key in ["dimension_style", "ifc_namespace", "layers", "materials"] {
                assert_eq!(file["scene"][key], old["scene"][key]);
            }
        };
        let after = target.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        check_original(&file);
        let sign = &file["scene"]["groups"][1];
        assert_eq!(sign["uid"], fresh.as_str());
        check_rebound_sign(&native["scene"]["groups"][0], sign);
        apply(&mut target, json!([]), "undo", false, true);
        assert_eq!(target.export_fm(), before);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert_eq!(reopened.text_settings(fresh), source.text_settings(id));
        let mut edit = text(25.);
        edit[0]["replace"] = json!(fresh);
        apply(&mut reopened, edit, "apply", true, true);
        let changed = reopened.export_fm();
        check_original(&serde_json::from_slice(&changed).unwrap());
        let edited = Document::from_fm(&changed).unwrap();
        assert_eq!(edited.text_settings(fresh).unwrap().thickness, 0.025);
        assert_eq!(source.export_fm(), original);

        // Isolate the old Qt text_state layout from JSON key ordering.
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_ok());
        let mut qt = sign["text3d"]["settings"].clone();
        qt["hash"] = json!("0123456789abcdef");
        let mut unsupported = file;
        unsupported["scene"]["groups"][1]["text3d"] = qt;
        assert!(Document::from_fm(&serde_json::to_vec(&unsupported).unwrap()).is_err());
    }
}

#[test]
fn lettering_transfer_mixed_terrain_and_sign_stay_independent_top_level_objects() {
    let mut source = Document::default();
    let made = apply(&mut source, text(0.), "apply", false, true);
    let id = made["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let made = apply(
        &mut source,
        json!([{"op":"terrain","edit":{"kind":"grid",
        "start":[4000,3000,1000],"end":[0,0,6500],"cell":1000}}]),
        "apply",
        false,
        true,
    );
    let terrain = made["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let mut target = Document::default();
    let before = target.export_fm();
    let original = source.export_fm();
    assert!(target
        .prepare_model_insert(
            &target.status().revision,
            &source,
            &source.status().revision,
            "Park".into()
        )
        .is_err());
    for selection in [
        vec![(id.clone(), vec![]), (terrain.clone(), vec![])],
        vec![(terrain.clone(), vec![]), (id.clone(), vec![])],
    ] {
        let first_sign = selection[0].0 == id;
        let mixed = source
            .capture_geometry(&source.status().revision, &[], selection)
            .unwrap();
        assert!(mixed.permits_transfer(&[]) && !mixed.permits_embedding());
        let local = target.import_geometry_clip(&source, &mixed).unwrap();
        assert!(!local.permits_embedding() && !local.permits_transfer(&[]));
        let pasted = target.paste_geometry(&target.status().revision, &[], &local, [0.; 3]);
        assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
        let after = target.export_fm();
        let reopened = Document::from_fm(&after).unwrap();
        let old: Value = serde_json::from_slice(&original).unwrap();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let rows = file["scene"]["groups"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let (sign, grid) = if first_sign {
            (&rows[0], &rows[1])
        } else {
            (&rows[1], &rows[0])
        };
        check_rebound_sign(&old["scene"]["groups"][0], sign);
        assert_eq!(
            reopened.text_settings(sign["uid"].as_str().unwrap()),
            source.text_settings(&id)
        );
        assert_ne!(grid["uid"], terrain.as_str());
        assert_eq!(grid["terrain"], old["scene"]["groups"][1]["terrain"]);
        apply(&mut target, json!([]), "undo", false, true);
        assert_eq!(target.export_fm(), before);
        assert_eq!(source.export_fm(), original);
    }

    // The terrain's profile restricts the whole selection in either pick order.
    apply(
        &mut source,
        json!([{"op":"terrain","edit":{"kind":"add_profile","target":terrain,
            "points":[[500,1500,0],[3500,1500,0]]}}]),
        "apply",
        false,
        true,
    );
    for ids in [[&id, &terrain], [&terrain, &id]] {
        let selection = ids.into_iter().map(|uid| (uid.clone(), vec![])).collect();
        let bound = source
            .capture_geometry(&source.status().revision, &[], selection)
            .unwrap();
        assert!(bound.local_only() && !bound.permits_transfer(&[]));
        assert!(target.import_geometry_clip(&source, &bound).is_err());
    }
    assert_eq!(target.export_fm(), before);
}

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};

#[test]
fn lettering_removal_reviewed_cut_rebinds_the_frozen_sign_and_preserves_both_history_steps() {
    use formo_api::EventTopic::{Geometry, Layers, Materials, Objects, Topology};

    let (mut doc, id) = painted_sign();
    let before = doc.export_fm();
    let initial: Value = serde_json::from_slice(&before).unwrap();
    let original = &initial["scene"]["groups"][0];
    let settings = doc.text_settings(&id).unwrap().clone();
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    assert!(clip.independent() && clip.groups_only() && clip.permits_transfer(&[]));
    let removed = doc.remove_reviewed_groups(CONFIRMED, base, vec![id.clone()], &[]);
    assert!(removed.ok, "{removed:?}");
    assert_eq!(removed.events.len(), 1);
    let cut = doc.export_fm();
    let empty = Document::from_fm(&cut).unwrap();
    assert_eq!(empty.export_fm(), cut);
    assert!(empty.text_settings(&id).is_none());
    let fm: Value = serde_json::from_slice(&cut).unwrap();
    for key in ["protos", "groups"] {
        assert_eq!(fm["scene"][key], json!([]));
    }

    let pasted = doc.paste_geometry(&doc.status().revision, &[], &clip, [0., 0., 0.]);
    assert!(pasted.ok, "{pasted:?}");
    assert_eq!(pasted.events.len(), 1);
    for event in [&removed.events[0], &pasted.events[0]] {
        assert_eq!(event.source.entry, EventEntry::Workbench);
        for topic in [Objects, Geometry, Topology, Layers, Materials] {
            assert!(
                event.changes.topics.contains(&topic),
                "{topic:?} missing: {event:?}"
            );
        }
    }
    assert_eq!(removed.events[0].changes.removed, [id.as_str()]);
    assert!(removed.events[0].changes.created.is_empty());
    assert!(pasted.events[0].changes.removed.is_empty());
    let [new_id] = pasted.events[0].changes.created.as_slice() else {
        panic!("expected one new sign");
    };
    let after = doc.export_fm();
    let reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    assert!(reopened.text_settings(&id).is_none());
    assert_eq!(reopened.text_settings(new_id), Some(&settings));
    let fm: Value = serde_json::from_slice(&after).unwrap();
    let fresh = &fm["scene"]["groups"][0];
    assert_eq!(fresh["uid"], new_id.as_str());
    for key in ["layer", "material", "xform"] {
        assert_eq!(fresh[key], original[key]);
    }
    check_rebound_sign(original, fresh);
    for expected in [&cut, &before] {
        apply(&mut doc, json!([]), "undo", false, true);
        assert_eq!(&doc.export_fm(), expected);
    }
    apply(&mut doc, json!([]), "redo", false, false);
    for expected in [&cut, &after] {
        apply(&mut doc, json!([]), "redo", true, true);
        assert_eq!(&doc.export_fm(), expected);
    }
}

fn reject_sign_removal(doc: &mut Document, id: &str) {
    let before = doc.export_fm();
    let status = doc.status();
    let denied =
        doc.remove_confirmed_objects(CONFIRMED, status.revision.clone(), vec![id.to_owned()]);
    assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn lettering_removal_requires_exact_current_root_and_desktop_authority() {
    let (mut doc, id) = painted_sign();
    let before = doc.export_fm();
    let file: Value = serde_json::from_slice(&before).unwrap();
    let glyph = file["scene"]["groups"][0]["children"][0]["uid"]
        .as_str()
        .unwrap()
        .to_owned();
    let steps = json!([{"op":"remove_objects","ids":[id]}]);
    // A workbench-origin recipe with a removal grant still lacks a group review.
    apply(&mut doc, steps, "apply", true, false);
    reject_sign_removal(&mut doc, &glyph);
    let status = doc.status();
    for (access, instances) in [(Access::OWNER, vec![]), (CONFIRMED, vec![glyph])] {
        let denied = doc.remove_reviewed_groups(
            access,
            status.revision.clone(),
            vec![id.clone()],
            &instances,
        );
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), before);
    }
    apply(
        &mut doc,
        json!([{"op":"set_layer_state","name":"Signs","locked":true}]),
        "apply",
        false,
        true,
    );
    reject_sign_removal(&mut doc, &id);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), before);
    let restored = doc.status();
    let stale = doc.remove_confirmed_objects(CONFIRMED, status.revision, vec![id.clone()]);
    assert!(!stale.ok && stale.events.is_empty(), "{stale:?}");
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert_eq!(doc.status(), restored);
    assert_eq!(doc.export_fm(), before);
    apply(&mut doc, json!([]), "redo", false, true);
    reject_sign_removal(&mut doc, &id);
}

#[test]
fn lettering_removal_protects_bound_changed_locked_and_plugin_referenced_signs() {
    check_bound_sign(reject_sign_removal);
    check_modified_signs(reject_sign_removal);
    let (mut doc, id) = painted_sign();
    let before = doc.export_fm();
    for guard in sign_guards(&id) {
        apply(&mut doc, json!([guard]), "apply", false, true);
        reject_sign_removal(&mut doc, &id);
        apply(&mut doc, json!([]), "undo", false, true);
        assert_eq!(doc.export_fm(), before);
    }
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
