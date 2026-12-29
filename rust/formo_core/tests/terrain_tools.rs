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

fn edit(doc: &mut Document, body: Value, ok: bool) -> Value {
    apply(
        doc,
        json!([{"op":"terrain","edit":body}]),
        "apply",
        false,
        ok,
    )["events"][0]["changes"]
        .clone()
}
#[test]
fn grid_brush_history_and_roundtrip() {
    let mut doc = Document::default();
    let grid = json!({"kind":"grid","start":[4000,3000,1000],"end":[0,0,6500],"cell":1000});
    let step = json!({"op":"terrain","edit":grid});
    let req = serde_json::from_value(json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"mm","steps":[step]})).unwrap();
    let untouched = doc.export_fm();
    assert!(!doc.execute(Access::OWNER, req).ok);
    assert_eq!(doc.export_fm(), untouched);
    apply(&mut doc, json!([step, step]), "apply", false, false);
    apply(
        &mut doc,
        json!([{"op":"terrain","edit":grid}]),
        "preview",
        false,
        true,
    );
    let id = edit(&mut doc, grid, true)["created"][0].clone();
    let flat = doc.export_fm();
    let mut file: Value = serde_json::from_slice(&flat).unwrap();
    assert_eq!(file["igz_format"], 9);
    file["igz_format"] = json!(8);
    assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    file["igz_format"] = json!(9);
    file["scene"]["groups"][0]["terrain"]["spacing"] = json!(0);
    assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    let mut doc = Document::from_fm(&flat).unwrap();
    let brush =
        json!({"kind":"deform","target":id,"start":[2000,2000,1000],"radius":2000,"height":700});
    let mut overlay = Vec::new();
    {
        let scene = doc.drawing(&mut Default::default()).unwrap();
        let child = scene.items.iter().find(|i| i.definition.is_some()).unwrap();
        let source = scene.definitions[child.definition.unwrap()].pick_source(&child.world);
        for height in [0., f64::NAN, 0.7] {
            assert!(overlay.is_empty());
            source.terrain_brush([2., 2., 1.], 2., height, &scene.cuts, |line| {
                overlay.push(line)
            });
        }
        assert!(!overlay.is_empty());
    }
    assert_eq!(doc.export_fm(), flat);
    let change = edit(&mut doc, brush.clone(), true);
    {
        let scene = doc.drawing(&mut Default::default()).unwrap();
        let child = scene.items.iter().find(|i| i.definition.is_some()).unwrap();
        let mesh = &scene.definitions[child.definition.unwrap()];
        let expected: Vec<_> = mesh
            .edges()
            .iter()
            .map(|e| {
                e.map(|v| {
                    child
                        .world
                        .transform_point(mesh.points()[v])
                        .map(|p| p as f32)
                })
            })
            .filter(|line| line.iter().any(|p| p[2] != 1.))
            .collect();
        assert_eq!(overlay, expected);
    }
    assert_eq!(change["updated"][0], id);
    assert_eq!(change["members"]["updated"].as_array().unwrap().len(), 1);
    let hill = doc.export_fm();
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), flat);
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(doc.export_fm(), hill);
    let mut doc = Document::from_fm(&hill).unwrap();
    edit(&mut doc, brush, true);
    edit(
        &mut doc,
        json!({"kind":"deform","target":id,"start":[8000,9000,0],"radius":1000,"height":300}),
        false,
    );
    edit(
        &mut doc,
        json!({"kind":"grid","start":[0,0,0],"end":[200000,200000,0],"cell":1000}),
        false,
    );
    edit(
        &mut doc,
        json!({"kind":"grid","start":[0,0,1000],"end":[2000,-3000,0],"cell":1000,"relief":500,"seed":9}),
        true,
    );
}
#[test]
fn downward_brush_clips_changed_edges_at_the_section_plane() {
    let mut doc = Document::default();
    doc.bind_drawing(formo_core::model::display::DrawingLimits {
        placements: 4,
        triangles: 200,
        edges: 200,
    })
    .unwrap();
    edit(
        &mut doc,
        json!({"kind":"grid","start":[0,0,1000],"end":[4000,3000,1000],"cell":1000}),
        true,
    );
    apply(
        &mut doc,
        json!([{"op":"edit_section","edit":{"kind":"place","plane":{"origin":[2250,0,0],"normal":[1,0,0]}}}]),
        "apply",
        false,
        true,
    );
    let saved = doc.export_fm();
    let scene = doc.window_drawing().unwrap();
    let child = scene.items.iter().find(|i| i.definition.is_some()).unwrap();
    let source = scene.definitions[child.definition.unwrap()].pick_source(&child.world);
    let lines = |cuts: &formo_core::model::display::SectionVolume| {
        let mut out = Vec::new();
        source.terrain_brush([2., 2., 1.], 2., -0.6, cuts, |line| out.push(line));
        out
    };
    let all = lines(&Default::default());
    let clipped = lines(&scene.cuts);
    assert!(!clipped.is_empty() && clipped.len() < all.len());
    assert!(clipped.iter().flatten().any(|p| p[0] == 2.25 && p[2] < 1.));
    assert_eq!(
        clipped,
        all.into_iter()
            .filter_map(|e| scene.cuts.segment(e))
            .collect::<Vec<_>>()
    );
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn layer_material_and_dimension_survive_split_and_lift() {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([{"op":"define_layer","name":"Survey"},{"op":"activate_layer","name":"Survey"},{"op":"define_material","name":"Sand","rgb":[200,180,120]}]),
        "apply",
        false,
        true,
    );
    let id = edit(
        &mut doc,
        json!({"kind":"grid","start":[0,0,0],"end":[3000,3000,0],"cell":1000}),
        true,
    )["created"][0]
        .clone();
    let result = apply(
        &mut doc,
        json!([{"op":"paint","target":{"id":id},"material":"Sand"},{"op":"activate_layer","name":"Layer 0"},{"op":"linework","points":[[500,0,7000],[500,3000,7000]]}]),
        "apply",
        false,
        true,
    );
    let line = &result["events"][0]["changes"]["created"][0];
    let saved: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let group = &saved["scene"]["groups"][0];
    let target = json!({"root_id":id,"path":[group["children"][0]["uid"]]});
    let query = serde_json::from_value(
        json!({"version":1,"action":"query","steps":[{"op":"read_meshes","targets":[target]}]}),
    )
    .unwrap();
    let read = json!(doc.execute(Access::OWNER, query));
    let graph = &read["results"][0]["definitions"][0];
    assert_eq!(graph["points"].as_array().unwrap().len(), 16);
    assert_eq!(graph["edges"].as_array().unwrap().len(), 33);
    assert_eq!(graph["soft"].as_array().unwrap().len(), 21);
    let handle = &read["results"][0]["instances"][0]["handle"];
    apply(
        &mut doc,
        json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":handle,"vertices":[0,1]},"offset":[0,0,200]},{"op":"set_layer_state","name":"Survey","locked":true}]),
        "apply",
        false,
        true,
    );
    let brush = json!({"kind":"deform","target":id,"start":[0,0,0],"radius":1000,"height":750});
    let drape = json!({"kind":"drape","target":id,"sources":[{"id":line,"elements":[]}]});
    edit(&mut doc, brush.clone(), false);
    edit(&mut doc, drape.clone(), false);
    apply(
        &mut doc,
        json!([{"op":"set_layer_state","name":"Survey","locked":false}]),
        "apply",
        false,
        true,
    );
    edit(&mut doc, drape, true);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    edit(&mut doc, brush, true);
    let saved: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    assert_eq!(saved["scene"]["groups"][0]["material"]["mat"], "Sand");
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    let query = serde_json::from_value(
        json!({"version":1,"action":"query","steps":[{"op":"list_dimensions","limit":50}]}),
    )
    .unwrap();
    let dims = json!(doc.execute(Access::OWNER, query));
    assert_eq!(dims["results"][0]["items"][0]["length_m"], 1.25, "{dims}");
}
#[test]
fn projected_edges_and_platform_are_one_edit_each() {
    let mut doc = Document::default();
    let id = edit(
        &mut doc,
        json!({"kind":"grid","start":[0,0,0],"end":[6000,4000,0],"cell":1000,"relief":400}),
        true,
    )["created"][0]
        .clone();
    let change = apply(
        &mut doc,
        json!([
            {"op":"linework","points":[[230,1410,7000],[5510,2130,8000],[8500,1300,7100]],"edges":[[0,1],[1,2]]},
            {"op":"rectangle","origin":[1200,1300,5000],"size":[2400,1700]}
        ]),
        "apply",
        false,
        true,
    );
    let ids = &change["events"][0]["changes"]["created"];
    let cut = |edge| json!({"kind":"drape","target":id,"sources":[{"id":ids[0],"elements":[{"kind":"edge","index":edge}]}]});
    edit(&mut doc, cut(1), false);
    let flat = doc.export_fm();
    apply(
        &mut doc,
        json!([{"op":"terrain","edit":cut(0)}]),
        "preview",
        false,
        true,
    );
    edit(&mut doc, cut(0), true);
    let etched = doc.export_fm();
    assert_eq!(
        serde_json::from_slice::<Value>(&etched).unwrap()["igz_format"],
        9
    );
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), flat);
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(doc.export_fm(), etched);
    let mut doc = Document::from_fm(&etched).unwrap();
    edit(
        &mut doc,
        json!({"kind":"stamp","target":id,"footprint":ids[1],"height":1400,"slope":1200}),
        true,
    );
    let platform = doc.export_fm();
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), etched);
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(doc.export_fm(), platform);
    let mut doc = Document::from_fm(&platform).unwrap();
    edit(
        &mut doc,
        json!({"kind":"deform","target":id,"start":[2000,2000,0],"radius":2000,"height":100}),
        true,
    );
}
#[test]
fn survey_guides_height_preserves_source_and_isolation() {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([{"op":"add_guide","point":[0,0,0]},{"op":"add_guide","point":[0,3500,0]},{"op":"add_guide","point":[1000,0,1500]}]),
        "apply",
        false,
        true,
    );
    edit(
        &mut doc,
        json!({"kind":"guide_height","index":0,"height":900}),
        true,
    );
    edit(
        &mut doc,
        json!({"kind":"points","sources":[],"guides":[0,1]}),
        false,
    );
    let old = doc.export_fm();
    edit(
        &mut doc,
        json!({"kind":"points","sources":[],"guides":[]}),
        true,
    );
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), old);
}
#[test]
fn survey_peels_only_exposed_long_plan_edges_and_rechecks_the_remaining_ground() {
    let mut doc = Document::default();
    let points = [[0,0,0],[1000,0,4000],[1000,1000,1000],[0,1000,0],[4000,500,0]];
    let source = apply(&mut doc, json!(points.map(|point| json!({"op":"add_guide","point":point}))),
        "apply",false,true);
    assert_eq!(source["events"].as_array().unwrap().len(),1);
    let original = doc.export_fm();
    let limited = |max_side| json!({"kind":"points_with_rim","sources":[],"guides":[],"max_side":max_side});
    edit(&mut doc, limited(999), false);
    edit(&mut doc, limited(-1), false);
    edit(&mut doc, limited(1000), true);
    let bytes = doc.export_fm();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let surface = &file["scene"]["protos"][1];
    assert_eq!(surface["faces"].as_array().unwrap().len(),2);
    assert_eq!(surface["edges"].as_array().unwrap().len(),5);
    assert_eq!(file["scene"]["guides"].as_array().unwrap().len(),5);
    assert!(Document::from_fm(&bytes).is_ok());
    apply(&mut doc,json!([]),"undo",false,true);
    assert_eq!(doc.export_fm(),original);
    apply(&mut doc,json!([]),"redo",false,true);
    assert_eq!(doc.export_fm(),bytes);
}

#[test]
fn stored_rim_cannot_grow_beyond_the_requested_plan_length() {
    let mut doc = Document::default();
    let points = [[-1000, 0, 0], [100, 0, 0], [-450, 400, 0]];
    apply(&mut doc, json!(points.map(|point| json!({"op":"add_guide","point":point}))),
        "apply", false, true);
    // Relative to the first guide, the stored edge is 1.10000002384 m.
    let limited = |max_side| json!({"kind":"points_with_rim","sources":[],"guides":[],"max_side":max_side});
    let failed = apply(&mut doc, json!([{"op":"terrain","edit":limited(1100.00001)}]),
        "apply", false, false);
    assert!(failed.to_string().contains("stored terrain"), "{failed}");
    edit(&mut doc, limited(1100.00003), true);
}

#[test]
fn terrain_corrections_keep_one_creation_both_ids_and_atomic_history() {
    use formo_core::model::ProfileValue::{ContourCell, SurveyRim};
    for survey in [true, false] {
        let mut doc = Document::default();
        let rows = apply(&mut doc, json!([
            {"op":"linework","points":[[0,0,0],[1000,0,4000],[0,1000,0],[1000,1000,1000],[4000,500,0]],
             "edges":[[0,1],[2,3],[3,4]]}
        ]),"apply",false,true);
        let sources = json!([{"id":rows["events"][0]["changes"]["created"][0],"elements":[]}]);
        let source = doc.export_fm();
        let input = if survey { json!({"kind":"points","sources":sources,"guides":[]}) }
            else { json!({"kind":"contours","sources":sources,"cell":0.5}) };
        let req = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
            "base":doc.status().revision,"steps":[{"op":"terrain","edit":input}]})).unwrap();
        let result = doc.execute_gesture(req);
        assert!(result.ok, "{result:?}");
        let initial = doc.export_fm();
        let base = doc.status().revision;
        let name = result.events[0].changes.created[0].clone();
        let revise = || if survey { SurveyRim(1.) } else { ContourCell(0.25) };
        let invalid = || if survey { SurveyRim(0.1) } else { ContourCell(0.001) };
        for rejected in [
            doc.revise_profile(&base, &[name.clone()], revise()),
            doc.revise_profile(&base, &[], if survey { ContourCell(1.) } else { SurveyRim(1.) }),
            doc.revise_profile(&base, &[], invalid()),
        ] {
            assert!(!rejected.ok && rejected.events.is_empty());
        }
        assert_eq!(doc.export_fm(), initial);
        let changed = doc.revise_profile(&base, &[], revise());
        assert!(changed.ok, "{changed:?}");
        assert_eq!(changed.events.len(), 1);
        assert_eq!(changed.events[0].changes.updated, [name]);
        assert!(changed.events[0].changes.created.is_empty());
        let saved = doc.export_fm();
        let read = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
        let a = read(&initial);
        let b = read(&saved);
        // Regridding can change the first sampled height and thus the local origin.
        assert_eq!(a["groups"][0], b["groups"][0]);
        for key in ["uid", "children", "terrain"] {
            assert_eq!(a["groups"][1][key], b["groups"][1][key]);
        }
        assert_eq!(a["protos"][0], b["protos"][0]);
        assert_ne!(a["protos"][2], b["protos"][2]);
        assert!(!doc.revise_profile(&base, &[], revise()).ok);
        assert!(!doc.revise_profile(&doc.status().revision, &[], invalid()).ok);
        assert_eq!(doc.export_fm(), saved);
        let mut fresh = Document::from_fm(&saved).unwrap();
        assert!(!fresh.revise_profile(&fresh.status().revision, &[], revise()).ok);
        let again = doc.revise_profile(&doc.status().revision, &[],
            if survey { SurveyRim(0.) } else { ContourCell(0.5) });
        assert!(again.ok, "{again:?}");
        assert_eq!(doc.export_fm(), initial);
        apply(&mut doc, json!([]), "undo", false, true);
        assert_eq!(doc.export_fm(), source);
        apply(&mut doc, json!([]), "redo", false, true);
        assert_eq!(doc.export_fm(), initial);
        assert!(!doc.revise_profile(&doc.status().revision, &[], revise()).ok);
    }
}

#[test]
fn survey_contours_and_one_chain() {
    let mut doc = Document::default();
    let change = apply(
        &mut doc,
        json!([{"op":"linework","points":[[0,0,0],[1000,0,0],[2000,0,0],[0,4000,2000],[2000,4000,2000]],"edges":[[0,1],[1,2],[3,4]]}]),
        "apply",
        false,
        true,
    );
    let id = &change["events"][0]["changes"]["created"][0];
    let sources = json!([{"id":id,"elements":[]}]);
    edit(
        &mut doc,
        json!({"kind":"edge_height","target":id,"edge":0,"height":500}),
        true,
    );
    edit(
        &mut doc,
        json!({"kind":"edge_height","target":id,"edge":1,"height":500}),
        false,
    );
    edit(
        &mut doc,
        json!({"kind":"edge_height","target":id,"edge":2,"height":2000}),
        false,
    );
    edit(
        &mut doc,
        json!({"kind":"contours","sources":sources,"cell":500}),
        true,
    );
    edit(
        &mut doc,
        json!({"kind":"points","sources":sources,"guides":[]}),
        true,
    );
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    edit(
        &mut doc,
        json!({"kind":"points","sources":[{"id":id,"elements":[{"kind":"edge","index":1}]}],"guides":[]}),
        false,
    );
}
