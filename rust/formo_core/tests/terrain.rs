// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, Reply, Request};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};

fn request(doc: &Document, steps: Value) -> Request {
    serde_json::from_value(json!({"version":1,"action":"apply","unit":"mm",
        "base":doc.status().revision,"steps":steps}))
    .unwrap()
}

fn committed(reply: Reply) -> Reply {
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    reply
}

fn apply(doc: &mut Document, steps: Value) -> Reply {
    committed(doc.execute_gesture(request(doc, steps)))
}

fn edit(doc: &mut Document, body: Value) -> Reply {
    apply(doc, json!([{"op":"terrain","edit":body}]))
}

fn history(doc: &mut Document, action: Action, expected: &[u8]) {
    let mut req = Request::new(action);
    req.base = Some(doc.status().revision);
    committed(doc.execute(CONFIRMED, req));
    assert_eq!(doc.export_fm(), expected);
}

fn rejected(doc: &mut Document, run: impl FnOnce(&mut Document) -> Reply) -> Reply {
    let before = doc.export_fm();
    let status = doc.status();
    let reply = run(doc);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), before);
    reply
}

fn grid(doc: &mut Document) -> String {
    let made = edit(
        doc,
        json!({"kind":"grid","start":[4000,3000,1000],
        "end":[0,0,6500],"cell":1000}),
    );
    made.events[0].changes.created[0].clone()
}

fn duplicate(id: &str) -> Value {
    json!([
        {"op":"duplicate","target":{"id":id},"as":"hill"},
        {"op":"edit_objects","targets":[{"ref":"hill"}],"edit":{"op":"translate","delta":[6000,0,0]}}
    ])
}

fn scene(bytes: &[u8]) -> Value {
    serde_json::from_slice::<Value>(bytes).unwrap()["scene"].take()
}

#[test]
fn terrain_group_rotation_keeps_the_ground_upright_and_rejects_a_lossy_array_atomically() {
    let mut doc = Document::default();
    let id = grid(&mut doc);
    let before = doc.export_fm();
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    let rotate = |axis: [i32; 3]| {
        let mut steps = duplicate(&id);
        steps[1]["edit"] = json!({
            "op":"rotate", "axis":axis, "pivot":[1000,2000,0], "degrees":37
        });
        steps
    };
    let tilted = rejected(&mut doc, |d| {
        d.execute_gesture(request(d, rotate([1, 0, 0])))
    });
    assert_eq!(tilted.error.unwrap().code, "terrain");
    rejected(&mut doc, |d| {
        d.paste_geometry_array(&base, &[], &clip, &[[5., 0., 0.], [65_536.003, 0., 0.]])
    });
    let turned = apply(&mut doc, rotate([0, 0, 1]));
    let fresh = &turned.events[0].changes.created[0];
    let saved = doc.export_fm();
    history(&mut doc, Action::Undo, &before);
    let mut reopened = Document::from_fm(&saved).unwrap();
    edit(
        &mut reopened,
        json!({"kind":"deform","target":fresh,
            "start":[1000,2000,1000],"radius":900,"height":150}),
    );
    assert_eq!(
        scene(&reopened.export_fm())["groups"][0],
        scene(&before)["groups"][0]
    );
}

fn painted_grid() -> (Document, String) {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([
            {"op":"define_layer","name":"Hills"},
            {"op":"define_material","name":"Sand","rgb":[200,180,120]},
            {"op":"activate_layer","name":"Hills"}
        ]),
    );
    let id = grid(&mut doc);
    edit(
        &mut doc,
        json!({"kind":"display","target":id,"spacing":250,"show_contours":false}),
    );
    apply(
        &mut doc,
        json!([
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"paint","target":{"id":id},"material":"Sand"}
        ]),
    );
    (doc, id)
}

#[test]
fn terrain_group_baked_scale_survives_sculpt_copy_and_reviewed_cut() {
    let (mut doc, id) = painted_grid();
    let scale = json!([{"op":"scale_exact","target":{"id":id},"factors":[2,1,1],"anchor":[0,0,0]}]);
    apply(&mut doc, scale);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    edit(
        &mut doc,
        json!({"kind":"deform","target":id,
            "start":[4000,2000,1000],"radius":900,"height":150}),
    );
    let saved = doc.export_fm();
    let old = scene(&saved);
    let root = &old["groups"][0];
    assert_eq!(root["scale_factors"], json!([2., 1., 1.]));
    assert!(root["children"][0]["scale_factors"].is_null());
    let mut motion = duplicate(&id);
    motion[1]["edit"]["delta"] = json!([10000, 0, 0]);
    apply(&mut doc, motion);
    let copy = scene(&doc.export_fm());
    assert_eq!(copy["groups"][1]["scale_factors"], root["scale_factors"]);
    let proto = |row: &Value| row["children"][0]["proto"].as_u64().unwrap() as usize;
    let duplicate = proto(&copy["groups"][1]);
    assert_ne!(duplicate, proto(root));
    assert_eq!(copy["protos"][duplicate], old["protos"][proto(root)]);
    history(&mut doc, Action::Undo, &saved);

    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    rejected(&mut doc, |d| {
        d.remove_reviewed_groups(Access::OWNER, base.clone(), vec![id.clone()], &[])
    });
    committed(doc.remove_reviewed_groups(CONFIRMED, base, vec![id.clone()], &[]));
    let cut = doc.export_fm();
    committed(doc.paste_geometry(&doc.status().revision, &[], &clip, [0.; 3]));
    let after = doc.export_fm();
    let pasted = scene(&Document::from_fm(&after).unwrap().export_fm());
    assert_ne!(pasted["groups"][0]["uid"], id.as_str());
    for key in ["terrain", "scale_factors", "xform", "material", "layer"] {
        assert_eq!(pasted["groups"][0][key], root[key]);
    }
    assert_eq!(pasted["protos"], old["protos"]);
    history(&mut doc, Action::Undo, &cut);
    history(&mut doc, Action::Undo, &saved);
    apply(
        &mut doc,
        json!([{"op":"set_layer_state","name":"Hills","locked":true}]),
    );
    protected(&mut doc, &id);
}

#[test]
fn terrain_group_duplicate_cut_in_place_and_deform_after_reopening() {
    let (mut doc, id) = painted_grid();
    let before = doc.export_fm();
    let old_scene = scene(&before);
    let old = &old_scene["groups"][0];
    assert_eq!(old["terrain"]["spacing"], 0.25);
    assert_eq!(old["terrain"]["show_contours"], false);
    assert_eq!(old["layer"], "Hills");
    assert_eq!(old["material"]["mat"], "Sand");
    rejected(&mut doc, |d| {
        d.execute(Access::OWNER, request(d, duplicate(&id)))
    });
    let copy = apply(&mut doc, duplicate(&id));
    let copied = doc.export_fm();
    history(&mut doc, Action::Undo, &before);
    history(&mut doc, Action::Redo, &copied);
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    assert!(clip.independent() && clip.groups_only());
    let removal = json!([{"op":"remove_objects","ids":[id]}]);
    rejected(&mut doc, |d| d.execute(CONFIRMED, request(d, removal)));
    rejected(&mut doc, |d| {
        d.remove_confirmed_objects(Access::OWNER, base.clone(), vec![id.clone()])
    });
    let removed = committed(doc.remove_reviewed_groups(CONFIRMED, base, vec![id.clone()], &[]));
    assert_eq!(removed.events[0].changes.removed, [id.as_str()]);
    let cut = doc.export_fm();
    let pasted = committed(doc.paste_geometry(&doc.status().revision, &[], &clip, [0.; 3]));
    let after = doc.export_fm();
    history(&mut doc, Action::Undo, &cut);
    history(&mut doc, Action::Undo, &copied);
    history(&mut doc, Action::Redo, &cut);
    history(&mut doc, Action::Redo, &after);

    let mut doc = Document::from_fm(&after).unwrap();
    assert_eq!(doc.export_fm(), after);
    let saved = scene(&after);
    let hill = &saved["groups"][0];
    let fresh = &saved["groups"][1];
    let pasted_id = &pasted.events[0].changes.created[0];
    assert_eq!(hill["uid"], copy.events[0].changes.created[0].as_str());
    assert_eq!(fresh["uid"], pasted_id.as_str());
    assert_eq!(fresh["xform"], old["xform"]);
    assert_ne!(hill["xform"], old["xform"]);
    let mut ids = std::collections::HashSet::new();
    for row in [old, hill, fresh] {
        assert!(ids.insert(row["uid"].as_str().unwrap()));
        assert!(ids.insert(row["children"][0]["uid"].as_str().unwrap()));
        for key in ["terrain", "layer", "material"] {
            assert_eq!(row[key], old[key]);
        }
    }
    let proto = |row: &Value| row["children"][0]["proto"].as_u64().unwrap() as usize;
    assert_ne!(proto(hill), proto(fresh));
    let changed = edit(
        &mut doc,
        json!({"kind":"deform","target":pasted_id,
        "start":[2000,2000,1000],"radius":2000,"height":700}),
    );
    assert_eq!(changed.events[0].changes.updated, [pasted_id.as_str()]);
    let result = scene(&doc.export_fm());
    assert_eq!(result["protos"][proto(hill)], saved["protos"][proto(hill)]);
    assert_ne!(
        result["protos"][proto(fresh)],
        saved["protos"][proto(fresh)]
    );
    assert_eq!(result["groups"][1]["terrain"], old["terrain"]);
    history(&mut doc, Action::Undo, &after);
}

#[test]
fn terrain_group_cut_with_component_owner_relinks_the_survivor_and_isolates_another_project() {
    let mut doc = Document::default();
    let id = grid(&mut doc);
    let family = apply(
        &mut doc,
        json!([
            {"op":"box","size":[100,100,100],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"instance","target":{"ref":"post"},"origin":[6000,0,0]},
            {"op":"rectangle","origin":[8000,0,0],"size":[1000,1000]}
        ]),
    );
    let roots = &family.events[0].changes.created;
    let room = apply(
        &mut doc,
        json!([{"op":"group_objects","ids":[roots[2]],"name":"Room"}]),
    );
    let path = &room.events[0].changes.created;
    let base = doc.status().revision;
    let terrain = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    assert!(!terrain.permits_path(path) && terrain.permits_transfer(&[]));
    rejected(&mut doc, |d| {
        d.paste_geometry(&base, path, &terrain, [0.; 3])
    });
    let mut other = Document::from_fm(&doc.export_fm()).unwrap();
    let rebound = other.import_geometry_clip(&doc, &terrain).unwrap();
    assert!(!rebound.permits_path(path) && !terrain.permits_transfer(path));
    rejected(&mut other, |d| {
        d.paste_geometry(&d.status().revision, path, &rebound, [0.; 3])
    });
    assert!(other
        .prepare_model_insert(&other.status().revision, &doc, &base, "Park".into())
        .is_err());
    rejected(&mut other, |d| {
        d.paste_geometry(&d.status().revision, &[], &terrain, [0.; 3])
    });

    let selected = vec![id, roots[0].clone()];
    let clip = doc
        .capture_geometry(
            &base,
            &[],
            selected.iter().map(|i| (i.clone(), vec![])).collect(),
        )
        .unwrap();
    assert!(doc.prepare_component_cut(&clip).is_err());
    let staged = doc.prepare_root_cut(&clip).unwrap();
    assert!(!staged.permits_embedding() && staged.permits_transfer(&[]));
    let before = doc.export_fm();
    committed(doc.remove_reviewed_groups(CONFIRMED, base, selected, &[]));
    let removed = doc.export_fm();
    assert!(doc.prepare_root_cut(&clip).is_err());
    let mut target = Document::default();
    let foreign = target.import_component_clip(&doc, &staged).unwrap();
    assert!(foreign.creates_definitions() && !foreign.permits_embedding());
    let empty = target.export_fm();
    committed(target.paste_geometry_array(
        &target.status().revision,
        &[],
        &foreign,
        &[[0.; 3], [0., 6., 0.]],
    ));
    let transferred = target.export_fm();
    let checked = scene(&Document::from_fm(&transferred).unwrap().export_fm());
    let imported = &checked["groups"];
    assert_eq!(imported.as_array().unwrap().len(), 4);
    assert_eq!(
        imported[0]["terrain"],
        scene(&before)["groups"][0]["terrain"]
    );
    assert_eq!(imported[1]["proto"], imported[3]["proto"]);
    assert_ne!(imported[1]["uid"], roots[1].as_str());
    assert_ne!(
        imported[0]["children"][0]["proto"],
        imported[2]["children"][0]["proto"]
    );
    history(&mut target, Action::Undo, &empty);
    history(&mut target, Action::Redo, &transferred);
    assert_eq!(doc.export_fm(), removed);
    let placed = committed(doc.paste_geometry(&doc.status().revision, &[], &staged, [0.; 3]));
    let after = doc.export_fm();
    let saved = scene(&Document::from_fm(&after).unwrap().export_fm());
    let rows = saved["groups"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["uid"], roots[1].as_str());
    assert_eq!(rows[1]["uid"], path[0].as_str());
    assert_eq!(rows[2]["terrain"], scene(&before)["groups"][0]["terrain"]);
    assert_eq!(rows[2]["uid"], placed.events[0].changes.created[0].as_str());
    assert_eq!(rows[3]["uid"], placed.events[0].changes.created[1].as_str());
    assert_eq!(rows[0]["proto"], rows[3]["proto"]);
    history(&mut doc, Action::Undo, &removed);
    history(&mut doc, Action::Undo, &before);
}

#[test]
fn terrain_group_profile_stays_on_its_grid_and_blocks_confirmed_removal() {
    let mut doc = Document::default();
    let id = grid(&mut doc);
    let profile = edit(
        &mut doc,
        json!({"kind":"add_profile","target":id,
        "points":[[500,1500,0],[3500,1500,0]]}),
    );
    let reply = json!(profile);
    let route = reply["results"][0]["id"].as_str().unwrap();
    let expected = doc.terrain_profile(route).unwrap().csv();
    assert!(scene(&doc.export_fm())["groups"][0]["terrain"]["survey"].is_null());
    apply(&mut doc, duplicate(&id));
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(doc.survey_book().routes.len(), 1);
    assert_eq!(
        doc.survey_book().routes[0].terrain_id.as_deref(),
        Some(id.as_str())
    );
    let denied = rejected(&mut doc, |d| {
        d.remove_confirmed_objects(CONFIRMED, d.status().revision, vec![id])
    });
    assert_eq!(denied.error.unwrap().code, "object_in_use");
    assert_eq!(doc.terrain_profile(route).unwrap().csv(), expected);
}

fn protected(doc: &mut Document, id: &str) {
    let base = doc.status().revision;
    assert!(doc
        .capture_geometry(&base, &[], vec![(id.to_owned(), vec![])])
        .is_err());
    rejected(doc, |d| d.execute_gesture(request(d, duplicate(id))));
    rejected(doc, |d| {
        d.remove_confirmed_objects(CONFIRMED, base, vec![id.to_owned()])
    });
}

#[test]
fn terrain_group_locked_referenced_or_dimensioned_surface_is_preserved() {
    let mut doc = Document::default();
    let id = grid(&mut doc);
    let before = doc.export_fm();
    let original = scene(&before);
    let surface = &original["groups"][0]["children"][0]["uid"];
    let target = json!({"root_id":id,"path":[surface]});
    let query = serde_json::from_value(json!({"version":1,"action":"query",
        "steps":[{"op":"read_meshes","targets":[target]}]}))
    .unwrap();
    let read = json!(doc.execute(Access::OWNER, query));
    assert_eq!(read["ok"], true, "{read}");
    let handle = &read["results"][0]["instances"][0]["handle"];
    for guard in [
        json!({"op":"add_dimension","target":target,"binding":{"kind":"vertices",
            "expected":handle,"vertices":[0,1]},"offset":[0,0,200]}),
        json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"set_document_data","plugin":"fixture","value":{"owner":id},
            "schema":{"to":{"version":1,"objects":[{"id":id}]}}}),
    ] {
        apply(&mut doc, json!([guard]));
        protected(&mut doc, &id);
        history(&mut doc, Action::Undo, &before);
    }
}

fn import_survey(doc: &mut Document, elevation: i32) -> String {
    let csv = format!("Point,Northing,Easting,Elevation\nP1,0,20,0\nP2,0,80,12\nP3,60,80,18\nP4,60,20,6\nP5,30,50,{elevation}\n");
    let made = edit(
        doc,
        json!({"kind":"import_survey","name":"site.csv","csv":csv}),
    );
    made.events[0].changes.created[0].clone()
}

#[test]
fn terrain_group_imported_survey_copies_and_cut_preserve_one_station_book() {
    let mut doc = Document::default();
    let id = import_survey(&mut doc, 9);
    let original = doc.export_fm();
    let book = scene(&original)["site"].clone();
    assert_eq!(book["surveys"].as_array().unwrap().len(), 1);
    let mut motion = duplicate(&id);
    motion[1]["edit"]["delta"] = json!([100000, 0, 0]);
    apply(&mut doc, motion);
    let copied = scene(&doc.export_fm());
    assert_eq!(copied["site"], book);
    for i in 0..2 {
        assert_eq!(copied["groups"][i]["terrain"]["survey"], 0);
    }
    history(&mut doc, Action::Undo, &original);

    // Remove the last terrain. Its original measured stations must outlive
    // the surface and must not be reimported by paste in place.
    let base = doc.status().revision;
    let clip = doc
        .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
        .unwrap();
    committed(doc.remove_reviewed_groups(CONFIRMED, base, vec![id.clone()], &[]));
    let cut = doc.export_fm();
    assert_eq!(scene(&cut)["site"], book);
    assert_eq!(Document::from_fm(&cut).unwrap().export_fm(), cut);
    committed(doc.paste_geometry(&doc.status().revision, &[], &clip, [0.; 3]));
    let pasted = doc.export_fm();
    let saved = scene(&Document::from_fm(&pasted).unwrap().export_fm());
    assert_eq!(saved["site"], book);
    assert_ne!(saved["groups"][0]["uid"], id.as_str());
    assert_eq!(
        saved["groups"][0]["terrain"],
        scene(&original)["groups"][0]["terrain"]
    );
    history(&mut doc, Action::Undo, &cut);
    history(&mut doc, Action::Undo, &original);
}

#[test]
fn terrain_group_clip_follows_redone_survey_but_not_another_import_reusing_its_slot() {
    let mut doc = Document::default();
    let blank = doc.export_fm();
    let id = import_survey(&mut doc, 9);
    let imported = doc.export_fm();
    let clip = doc
        .capture_geometry(&doc.status().revision, &[], vec![(id, vec![])])
        .unwrap();
    assert!(clip.root_only() && clip.local_only() && !clip.permits_transfer(&[]));
    let mut other = Document::default();
    import_survey(&mut other, 11);
    let other_data = other.export_fm();
    assert!(other.import_geometry_clip(&doc, &clip).is_err());
    assert!(other
        .prepare_model_insert(
            &other.status().revision,
            &doc,
            &doc.status().revision,
            "Survey".into()
        )
        .is_err());
    assert_eq!(other.export_fm(), other_data);
    let paste =
        |d: &mut Document| d.paste_geometry(&d.status().revision, &[], &clip, [100., 0., 0.]);
    history(&mut doc, Action::Undo, &blank);
    rejected(&mut doc, paste);
    history(&mut doc, Action::Redo, &imported);
    committed(paste(&mut doc));
    assert_eq!(scene(&doc.export_fm())["groups"][1]["terrain"]["survey"], 0);
    history(&mut doc, Action::Undo, &imported);
    history(&mut doc, Action::Undo, &blank);

    // Same source name, survey index and XY stations, different elevation.
    import_survey(&mut doc, 11);
    assert_eq!(scene(&doc.export_fm())["groups"][0]["terrain"]["survey"], 0);
    assert_eq!(
        doc.survey_book().surveys[0].points[4].east_north_height[2],
        11.
    );
    rejected(&mut doc, paste);
    history(&mut doc, Action::Undo, &blank);
}

#[test]
fn terrain_transfer_copied_cut_or_inserted_grid_keeps_its_finish_and_remains_editable() {
    for (cut, insert) in [(false, false), (true, false), (false, true)] {
        let (mut source, id) = painted_grid();
        let original = source.export_fm();
        let old = scene(&original);
        let root = &old["groups"][0];
        let base = source.status().revision;
        let clip = source
            .capture_geometry(&base, &[], vec![(id.clone(), vec![])])
            .unwrap();
        assert!(clip.permits_transfer(&[]) && !clip.permits_embedding());
        if cut {
            committed(source.remove_confirmed_objects(CONFIRMED, base.clone(), vec![id.clone()]));
            assert_eq!(scene(&source.export_fm())["groups"], json!([]));
        }
        let retained = source.export_fm();
        let mut dest = Document::default();
        if insert {
            apply(
                &mut dest,
                json!([{"op":"define_material","name":"Sand","rgb":[1,2,3]}]),
            );
            assert!(dest.import_geometry_clip(&source, &clip).is_err());
        } else {
            apply(
                &mut dest,
                json!([
                    {"op":"define_layer","name":"Hills"},
                    {"op":"define_material","name":"Sand","rgb":[200,180,120]}
                ]),
            );
        }
        let before = dest.export_fm();
        let local = if insert {
            let file = Document::from_fm(&original).unwrap();
            dest.prepare_model_insert(
                &dest.status().revision,
                &file,
                &file.status().revision,
                "Park".into(),
            )
            .unwrap()
        } else {
            dest.import_geometry_clip(&source, &clip).unwrap()
        };
        assert!(
            local.permits_path(&[]) && !local.permits_transfer(&[]) && !local.permits_embedding()
        );
        assert!(source.import_geometry_clip(&dest, &local).is_err());
        assert_eq!(dest.export_fm(), before);
        if !insert {
            apply(
                &mut dest,
                json!([{"op":"set_layer_state","name":"Hills","locked":true}]),
            );
            rejected(&mut dest, |d| {
                d.paste_geometry(&d.status().revision, &[], &local, [0.; 3])
            });
            history(&mut dest, Action::Undo, &before);
        }
        let placed = committed(dest.paste_geometry(&dest.status().revision, &[], &local, [0.; 3]));
        let after = dest.export_fm();
        let saved = scene(&after);
        let fresh = &saved["groups"][0];
        let new_id = &placed.events[0].changes.created[0];
        assert_eq!(saved["groups"].as_array().unwrap().len(), 1);
        assert_eq!(fresh["uid"], new_id.as_str());
        assert_ne!(fresh["uid"], root["uid"]);
        assert_ne!(fresh["children"][0]["uid"], root["children"][0]["uid"]);
        for key in ["xform", "terrain", "layer"] {
            assert_eq!(fresh[key], root[key]);
        }
        assert_eq!(
            fresh["material"]["mat"],
            if insert { "Sand (2)" } else { "Sand" }
        );
        if insert {
            assert_eq!(saved["materials"][0], scene(&before)["materials"][0]);
        }
        history(&mut dest, Action::Undo, &before);
        history(&mut dest, Action::Redo, &after);
        assert_eq!(source.export_fm(), retained);
        if cut {
            history(&mut source, Action::Undo, &original);
            history(&mut source, Action::Redo, &retained);
            assert_eq!(dest.export_fm(), after);
        }
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        edit(
            &mut reopened,
            json!({"kind":"deform","target":new_id,
            "start":[2000,2000,1000],"radius":2000,"height":700}),
        );
        let changed = scene(&reopened.export_fm());
        assert_ne!(changed["protos"], saved["protos"]);
        assert_eq!(changed["groups"][0]["terrain"], root["terrain"]);
        assert_eq!(source.export_fm(), retained);
        history(&mut reopened, Action::Undo, &after);
    }
}

#[test]
fn terrain_transfer_profiles_follow_capture_time_not_root_ids_in_another_project() {
    let mut source = Document::default();
    let id = grid(&mut source);
    let original = source.export_fm();
    let mut dest = Document::from_fm(&original).unwrap();
    let capture = |d: &Document| {
        d.capture_geometry(&d.status().revision, &[], vec![(id.clone(), vec![])])
            .unwrap()
    };
    let free = capture(&source);
    assert!(free.root_only() && !free.local_only());
    let bind = |doc: &mut Document| {
        let reply = edit(
            doc,
            json!({"kind":"add_profile","target":id,
            "points":[[500,1500,0],[3500,1500,0]]}),
        );
        json!(reply)["results"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let source_route = bind(&mut source);
    let dest_route = bind(&mut dest);
    let profiled = source.export_fm();
    let destination = dest.export_fm();
    let samples = dest.terrain_profile(&dest_route).unwrap().csv();
    let bound = capture(&source);
    assert!(bound.root_only() && bound.local_only() && !bound.permits_transfer(&[]));
    assert!(dest.import_geometry_clip(&source, &bound).is_err());
    assert!(dest
        .prepare_model_insert(
            &dest.status().revision,
            &source,
            &source.status().revision,
            "Park".into()
        )
        .is_err());

    committed(source.paste_geometry(&source.status().revision, &[], &bound, [6., 0., 0.]));
    assert_eq!(source.survey_book().routes.len(), 1);
    history(&mut source, Action::Undo, &profiled);

    // The frozen unbound grid may move between projects with identical old
    // UIDs, but neither of the later profiles belongs to the new placement.
    let local = dest.import_geometry_clip(&source, &free).unwrap();
    committed(dest.paste_geometry(&dest.status().revision, &[], &local, [6., 0., 0.]));
    let pasted = dest.export_fm();
    let restored = Document::from_fm(&pasted).unwrap();
    assert_ne!(scene(&pasted)["groups"][1]["uid"], id.as_str());
    assert_eq!(restored.survey_book().routes.len(), 1);
    assert_eq!(
        restored.survey_book().routes[0].terrain_id.as_deref(),
        Some(id.as_str())
    );
    assert_eq!(
        restored.terrain_profile(&dest_route).unwrap().csv(),
        samples
    );
    assert_eq!(source.export_fm(), profiled);
    assert!(source.terrain_profile(&source_route).is_ok());
    history(&mut dest, Action::Undo, &destination);

    // Removing a profile does not retroactively authorize a bound snapshot.
    history(&mut source, Action::Undo, &original);
    assert!(dest.import_geometry_clip(&source, &bound).is_err());
    assert!(dest
        .import_geometry_clip(&source, &capture(&source))
        .is_ok());
    history(&mut source, Action::Redo, &profiled);
}
