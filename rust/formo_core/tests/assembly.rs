// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared leaves inside an editable assembly must survive save and history.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let request = json!({"version":1, "base":doc.status().revision, "action":action, "unit":"mm", "steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}

fn apply(doc: &mut Document, steps: Value) -> Value {
    let reply = run(doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    json!(reply)
}

fn replay(doc: &mut Document, action: &str, expected: &[u8]) {
    assert!(run(doc, action, json!([])).ok);
    assert_eq!(doc.export_fm(), expected);
}

fn snapshot(doc: &Document) -> Vec<u8> {
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    bytes
}

fn fixture() -> Value {
    let recipe: Value =
        serde_json::from_str(include_str!("../../../examples/model/place-assembly.json")).unwrap();
    recipe["steps"].clone()
}

#[test]
fn staged_tree_uses_local_frames_then_world_edits_as_a_single_change() {
    let mut doc = Document::default();
    let empty = snapshot(&doc);
    let steps = fixture();
    let start = doc.status();
    assert_eq!(run(&mut doc, "validate", steps.clone()), start);
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert_eq!(dry.revision, start.revision);
    let preview = json!(dry.results);
    assert_eq!(preview[5]["object"]["id"], "preview:1");
    assert_eq!(preview[8]["items"][0]["id"], "preview:child:0");
    assert_eq!(doc.export_fm(), empty);
    let reply = apply(&mut doc, steps);
    let rows = &reply["results"];
    let source = &rows[0]["object"]["id"];
    let root = &rows[5]["object"]["id"];
    assert_eq!(
        reply["events"][0]["changes"]["created"],
        json!([source, root])
    );
    assert_eq!(rows[5]["object"]["child_count"], 2);
    assert_eq!(
        rows[6]["geometry"]["bounds"],
        json!([[9., 20., 0.], [15., 21., 8.]])
    );
    assert_eq!(
        rows[9]["geometry"],
        json!({"vertices":24,"edges":36,"faces":18,"bounds":[[-15.,20.,0.],[-9.,21.,8.]]})
    );
    let floor = &rows[8]["items"][0];
    assert_eq!(floor["local"]["origin"], json!([1., 0., 0.]));
    assert_eq!(floor["world"]["origin"], json!([-11., 20., 0.]));
    let query = json!([{"op":"list_children","target":{"id":root},"path":[floor["id"]]}]);
    let children = json!(run(&mut doc, "query", query.clone()).results);
    let last = &children[0]["items"][1];
    assert_eq!(last["name"], "东柱");
    assert_eq!(last["layer"], "主体");
    assert_eq!(last["world"]["origin"], json!([-15., 20., 0.]));
    assert_eq!(
        last["world"]["frame"],
        json!([[0, 1, 0], [1, 0, 0], [0, 0, 1]])
    );
    let saved = snapshot(&doc);
    let scene: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(scene["scene"]["protos"].as_array().unwrap().len(), 4);
    assert_eq!(
        json!(run(&mut Document::from_fm(&saved).unwrap(), "query", query).results),
        children
    );
    replay(&mut doc, "undo", &empty);
    replay(&mut doc, "redo", &saved);
}

fn from_source(target: Value) -> Value {
    json!({"op":"place_assembly","as":"tower","name":"Wing",
           "children":[{"op":"instance","target":target},
                       {"op":"place_instances","target":target,"origins":[[0,0,4000],[0,0,8000]]}]})
}

fn resize(target: Value, expected: usize) -> Value {
    json!({"op":"set_component_height","target":target,"expected":expected,"height":4500})
}

#[test]
fn repeated_assemblies_share_one_immutable_source_through_splits() {
    let mut doc = Document::default();
    let init = apply(
        &mut doc,
        json!([fixture()[0],fixture()[1],
         {"op":"instance","target":{"ref":"column"},"origin":[5000,0,0]}]),
    );
    let ids = &init["events"][0]["changes"]["created"];
    let a = json!({"id":ids[0]});
    let b = json!({"id":ids[1]});
    let start = snapshot(&doc);
    let first = apply(
        &mut doc,
        json!([resize(a.clone(),2),from_source(b.clone()),
          {"op":"measure","target":{"ref":"tower"}}]),
    );
    assert_eq!(first["results"][2]["geometry"]["bounds"][1][2], 12.5);
    let one = snapshot(&doc);
    let second = apply(
        &mut doc,
        json!([{"op":"make_unique","target":a},from_source(b.clone())]),
    );
    let two = snapshot(&doc);
    let scene: Value = serde_json::from_slice(&two).unwrap();
    assert_eq!(scene["scene"]["protos"].as_array().unwrap().len(), 4);
    let rejected = run(&mut doc, "apply", json!([resize(b.clone(), 1)]));
    assert_eq!(rejected.error.unwrap().code, "definition_conflict");
    assert_eq!(doc.export_fm(), two);
    apply(
        &mut doc,
        json!([{"op":"make_unique","target":b},from_source(b.clone())]),
    );
    let three = snapshot(&doc);
    let scene: Value = serde_json::from_slice(&three).unwrap();
    assert_eq!(scene["scene"]["protos"].as_array().unwrap().len(), 6);
    let ids = [
        &first["results"][1]["object"]["id"],
        &second["results"][1]["object"]["id"],
    ];
    for id in ids {
        let read = run(
            &mut doc,
            "query",
            json!([{"op":"measure","target":{"id":id}}]),
        );
        assert_eq!(json!(read.results)[0]["geometry"]["bounds"][1][2], 12.5);
    }
    replay(&mut doc, "undo", &two);
    replay(&mut doc, "undo", &one);
    replay(&mut doc, "undo", &start);
    replay(&mut doc, "redo", &one);
    replay(&mut doc, "redo", &two);
    replay(&mut doc, "redo", &three);
}

#[test]
fn quota_is_shared_with_top_level_placements_and_depth_is_bounded() {
    let mut doc = Document::default();
    let target = json!({"ref":"column"});
    let mut branch = json!({"op":"instance","target":target});
    for _ in 1..32 {
        branch = json!({"op":"group","name":"level","children":[branch]});
    }
    let mut root = json!({"op":"place_assembly","name":"block","children":[branch]});
    let empty = snapshot(&doc);
    let make = |root: &Value| json!([fixture()[0], fixture()[1], root]);
    let preview = run(&mut doc, "preview", make(&root));
    assert!(preview.ok, "{:?}", preview.error);
    apply(&mut doc, make(&root));
    let deepest = snapshot(&doc);
    replay(&mut doc, "undo", &empty);
    replay(&mut doc, "redo", &deepest);
    replay(&mut doc, "undo", &empty);
    root["children"][0] = json!({"op":"group","name":"deep","children":[branch]});
    let too_deep = run(&mut doc, "apply", make(&root));
    assert_eq!(too_deep.error.unwrap().code, "limit");
    root["children"][0] = json!({"op":"place_instances","target":target,
        "grid":{"counts":[8190,1,1],"spacing":[2000,0,0]}});
    let valid = run(&mut doc, "preview", make(&root));
    assert!(valid.ok, "{:?}", valid.error);
    let overflow = run(
        &mut doc,
        "apply",
        json!([fixture()[0], fixture()[1], root, fixture()[0]]),
    );
    assert_eq!(overflow.error.unwrap().code, "limit");
    root["children"][0]["grid"]["counts"][0] = json!(8191);
    assert_eq!(
        run(&mut doc, "apply", make(&root)).error.unwrap().code,
        "limit"
    );
    assert_eq!(doc.export_fm(), empty);
}

#[test]
fn grid_rejects_world_collapse_even_when_local_neighbours_differ() {
    let mut doc = Document::default();
    let mut setup = fixture();
    let group = &mut setup[5];
    group["origin"] = json!([1000000000, 0, 0]);
    group["children"] = json!([{"op":"group","name":"A","children":[{"op":"place_instances",
        "target":{"ref":"column"},"grid":{"origin":[5000,0,0],"counts":[2,1,1],"spacing":[1,0,0]}}]}]);
    let before = snapshot(&doc);
    let error = run(&mut doc, "apply", setup).error.unwrap();
    assert_eq!(
        (error.code.as_str(), error.step, error.item),
        ("precision", Some(5), Some(1))
    );
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn assembly_image_uses_the_staged_mirror_and_one_id_across_replay() {
    let mut doc = Document::default();
    let empty = snapshot(&doc);
    let mut steps = fixture();
    steps.as_array_mut().unwrap().push(json!({
        "op":"render_assembly","target":{"ref":"building"},"size":128,"view":"iso"
    }));
    let preview = run(&mut doc, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    let image = json!(preview.results.last().unwrap());
    assert_eq!(image["kind"], "render_selection");
    assert_eq!(image["ids"], json!(["preview:1"]));
    assert_eq!(snapshot(&doc), empty);
    let made = apply(&mut doc, steps);
    let saved = snapshot(&doc);
    let id = &made["results"][5]["object"]["id"];
    let rendered = &made["results"][10];
    assert_eq!(rendered["png_base64"], image["png_base64"]);
    assert_eq!(rendered["ids"], json!([id]));
    let query = json!([{"op":"render_assembly","target":{"id":id},"view":"iso","size":128}]);
    let mut opened = Document::from_fm(&saved).unwrap();
    assert_eq!(
        json!(run(&mut opened, "query", query.clone()).results),
        json!([rendered])
    );
    replay(&mut doc, "undo", &empty);
    replay(&mut doc, "redo", &saved);
    assert_eq!(
        json!(run(&mut doc, "query", query).results),
        json!([rendered])
    );
}

#[test]
fn assembly_preview_checks_expanded_geometry_and_combined_image_quota_before_commit() {
    let mut doc = Document::default();
    let empty = snapshot(&doc);
    let query = json!({"op":"render_assembly","target":{"ref":"wing"},"size":128,"view":"iso"});
    let mut batch = json!([
        {"op":"cylinder","as":"post","radius":100,"height":500,"segments":768},
        {"op":"make_component","target":{"ref":"post"}},
        {"op":"place_assembly","as":"wing","name":"Posts","children":[
            {"op":"place_instances","target":{"ref":"post"},
             "grid":{"counts":[10,10,1],"spacing":[1000,1000,0]}}
        ]}, query
    ]);
    let failed = run(&mut doc, "apply", batch.clone());
    let error = failed.error.unwrap();
    assert_eq!((error.code.as_str(), error.step), ("limit", Some(3)));
    assert!(error.message.contains("262144"));
    assert!(failed.events.is_empty() && failed.results.is_empty());
    assert_eq!(snapshot(&doc), empty);
    batch[0]["segments"] = json!(18);
    let valid = run(&mut doc, "preview", batch.clone());
    assert!(valid.ok, "{:?}", valid.error);
    batch
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"render","target":{"ref":"post"}}));
    let failed = run(&mut doc, "apply", batch);
    assert_eq!(failed.error.unwrap().code, "limit");
    assert_eq!(snapshot(&doc), empty);
}

#[test]
fn image_after_summary_still_checks_each_scan_and_tree_quota() {
    let mut doc = Document::default();
    let column = json!({"ref":"column"});
    let created = apply(
        &mut doc,
        json!([fixture()[0], fixture()[1],
            {"op":"place_assembly","name":"Posts","children":[
                {"op":"place_instances","target":column,
                 "grid":{"counts":[110,50,1],"spacing":[3000,3000,0]}}
            ]}
        ]),
    );
    let id = &created["events"][0]["changes"]["created"][1];
    let root = json!({"id":id});
    let listing = json!({"op":"list_children","target":root,"limit":1});
    let rows = json!(run(&mut doc, "query", json!([listing])).results);
    let path = json!([rows[0]["items"][0]["id"]]);
    let member = json!({"root_id":id,"path":path});
    let status = doc.status();
    let bytes = doc.export_fm();
    // 11 visits to 5,500 placements fit. Counting the following image
    // as a separate logical visit must put this recipe over 65,536.
    for (step, target) in [
        (json!({"op":"measure","target":root}), root.clone()),
        (
            json!({"op":"list_children","target":root,"limit":1,"path":path}),
            member,
        ),
    ] {
        let mut steps = vec![step; 10];
        steps.push(json!({"op":"summarize_assembly","target":target}));
        steps.push(json!({"op":"render_assembly","target":target,"size":128}));
        let failed = run(&mut doc, "query", Value::Array(steps));
        assert!(!failed.ok && failed.results.is_empty() && failed.events.is_empty());
        let reason = failed.error.unwrap();
        assert_eq!((reason.code.as_str(), reason.step), ("limit", Some(11)));
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), bytes);
    }
}

// Two distinct parents, both linked to the first component. Making that
// component unique leaves the original definition entirely inside groups.
fn nested_starter() -> (Document, [[String; 2]; 2]) {
    let mut doc = Document::default();
    let made = apply(&mut doc, json!([fixture()[0], fixture()[1]]));
    let owner = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    assert!(doc.bind_starter("column", owner));
    let preview = doc.starter_instance_preview(owner).unwrap();
    apply(
        &mut doc,
        json!([
            {"op":"place_assembly","name":"A","origin":[12000,0,0],
                "children":[{"op":"instance","target":{"id":owner},"origin":[2000,0,0]}]},
            {"op":"place_assembly","name":"B","origin":[18000,0,0],
                "children":[{"op":"instance","target":{"id":owner},"origin":[4000,0,0]}]}
        ]),
    );
    let saved: Value = serde_json::from_slice(&snapshot(&doc)).unwrap();
    let paths = [1, 2].map(|i: usize| {
        let row = &saved["scene"]["groups"][i];
        [
            row["uid"].as_str().unwrap().to_owned(),
            row["children"][0]["uid"].as_str().unwrap().to_owned(),
        ]
    });
    apply(
        &mut doc,
        json!([
            {"op":"rotate","target":{"id":paths[0][0]},"axis":"z","degrees":90,"pivot":[0,0,0]}
        ]),
    );
    let before = snapshot(&doc);
    apply(
        &mut doc,
        json!([{"op":"make_unique","target":{"id":owner}}]),
    );
    let nested = snapshot(&doc);
    let anchor = paths[0][1].as_str();
    assert_eq!(doc.starter_owner("column"), Some(anchor));
    assert_eq!(doc.starter_instance_preview(anchor).unwrap(), preview);
    replay(&mut doc, "undo", &before);
    assert_eq!(doc.starter_owner("column"), Some(owner));
    replay(&mut doc, "redo", &nested);
    assert_eq!(doc.starter_owner("column"), Some(anchor));
    (doc, paths)
}

#[test]
fn starter_reuses_the_nested_family_and_rejects_a_locked_parent_or_peer() {
    let (mut doc, paths) = nested_starter();
    let anchor = paths[0][1].as_str();
    let before = snapshot(&doc);
    for path in &paths {
        apply(
            &mut doc,
            json!([{"op":"edit_objects","targets":[{"id":path[0]}],
            "edit":{"op":"set_locked","locked":true}}]),
        );
        let locked = snapshot(&doc);
        let base = doc.status().revision;
        assert_eq!(doc.starter_owner("column"), Some(anchor));
        assert!(doc.starter_instance_preview(anchor).is_err());
        let denied = doc.place_starter_instance(&base, anchor, [5., 6., 7.]);
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(doc.status().revision, base);
        assert_eq!(doc.export_fm(), locked);
        replay(&mut doc, "undo", &before);
    }
    for starter in [true, false] {
        let base = doc.status().revision;
        let placed = if starter {
            doc.place_starter_instance(&base, anchor, [5., 6., 7.])
        } else {
            doc.place_library_component(&base, anchor, [5., 6., 7.])
        };
        assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
        let owner = placed.events[0].changes.created[0].as_str();
        assert_eq!(doc.starter_owner("column"), Some(owner));
        assert!(doc.starter_instance_preview(anchor).is_err());
        let after = snapshot(&doc);
        let reopened = Document::from_fm(&after).unwrap();
        assert!(reopened.starter_owner("column").is_none());
        let saved: Value = serde_json::from_slice(&after).unwrap();
        let rows = &saved["scene"]["groups"];
        assert_eq!(rows[3]["proto"], rows[1]["children"][0]["proto"]);
        assert_eq!(rows[3]["proto"], rows[2]["children"][0]["proto"]);
        assert_ne!(rows[3]["proto"], rows[0]["proto"]);
        assert_eq!(
            rows[3]["xform"],
            json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5., 6., 7., 1])
        );
        for model in [&doc, &reopened] {
            model
                .capture_family_geometry(
                    &model.status().revision,
                    &paths[0],
                    3,
                    &[formo_api::Element {
                        kind: formo_api::ElementKind::Face,
                        index: 0,
                    }],
                )
                .unwrap();
        }
        apply(
            &mut doc,
            json!([{"op":"edit_objects","targets":[{"id":paths[1][0]}],
            "edit":{"op":"set_locked","locked":true}}]),
        );
        assert!(doc.starter_instance_preview(owner).is_err());
        assert!(
            !doc.place_starter_instance(&doc.status().revision, owner, [0.; 3])
                .ok
        );
        replay(&mut doc, "undo", &after);
        replay(&mut doc, "undo", &before);
        assert_eq!(doc.starter_owner("column"), Some(anchor));
        replay(&mut doc, "redo", &after);
        assert_eq!(doc.starter_owner("column"), Some(owner));
        replay(&mut doc, "undo", &before);
    }
}

#[test]
fn starter_tracks_only_unchanged_members_after_a_private_edit_or_reviewed_removal() {
    let (mut doc, paths) = nested_starter();
    let before = snapshot(&doc);
    for remove in [false, true] {
        if remove {
            let reviewed = Access {
                remove: true,
                ..Access::OWNER
            };
            let reply = doc.remove_reviewed_groups(
                reviewed,
                doc.status().revision,
                vec![paths[0][0].clone()],
                &paths[0][1..],
            );
            assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        } else {
            let target = json!({"root_id":paths[0][0],"path":[paths[0][1]]});
            let read = run(
                &mut doc,
                "query",
                json!([{"op":"read_meshes","targets":[target]}]),
            );
            assert!(read.ok, "{read:?}");
            let handle = &json!(read.results)[0]["instances"][0]["handle"];
            apply(
                &mut doc,
                json!([{"op":"edit_topology","target":target,"expected":handle,
                "scope":{"kind":"instance"},"edit":{"kind":"split_edge","edge":0,"parameter":0.5}}]),
            );
        }
        let transferred = snapshot(&doc);
        let survivor = paths[1][1].as_str();
        assert_eq!(doc.starter_owner("column"), Some(survivor));
        replay(&mut doc, "undo", &before);
        assert_eq!(doc.starter_owner("column"), Some(paths[0][1].as_str()));
        if remove {
            let base = doc.status().revision;
            let denied = run(&mut doc, "redo", json!([]));
            assert_eq!(denied.error.unwrap().code, "permission");
            assert!(denied.events.is_empty());
            assert_eq!(doc.status().revision, base);
            assert_eq!(doc.export_fm(), before);
            assert_eq!(doc.starter_owner("column"), Some(paths[0][1].as_str()));
            let redo = json!({"version":1, "base":base, "action":"redo", "steps":[]});
            let reply = doc.execute_json(
                Access { remove: true, ..Access::OWNER },
                &serde_json::to_vec(&redo).unwrap(),
            );
            assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
            assert_eq!(doc.export_fm(), transferred);
        } else {
            replay(&mut doc, "redo", &transferred);
        }
        assert_eq!(doc.starter_owner("column"), Some(survivor));
        let placed = doc.place_starter_instance(&doc.status().revision, survivor, [3., 0., 0.]);
        assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
        let saved: Value = serde_json::from_slice(&snapshot(&doc)).unwrap();
        let rows = saved["scene"]["groups"].as_array().unwrap();
        assert_eq!(
            rows.last().unwrap()["proto"],
            rows[rows.len() - 2]["children"][0]["proto"]
        );
        replay(&mut doc, "undo", &transferred);
        replay(&mut doc, "undo", &before);
    }
}

#[test]
fn legacy_shared_floors_keep_occurrence_children_and_protection() {
    let input = include_bytes!("../../../examples/model/assembly.fm");
    let mut doc = Document::from_fm(input).unwrap();
    let before = snapshot(&doc);
    let file: Value = serde_json::from_slice(&before).unwrap();
    let root = &file["scene"]["groups"][0];
    let floors = &root["children"];
    assert_eq!(floors[0]["component"], true);
    assert_eq!(floors[1]["component"], true);
    assert_eq!(floors[0]["proto"], floors[1]["proto"]);
    let column = |floor: usize, index: usize| &floors[floor]["children"][index];
    assert_ne!(column(0, 0)["uid"], column(1, 0)["uid"]);
    assert_eq!(column(0, 1)["hidden"], true);
    assert_eq!(column(1, 0)["locked"], true);
    assert_eq!(column(0, 0)["proto"], column(1, 0)["proto"]);
    let base = doc.status().revision;
    let root_id = root["uid"].as_str().unwrap();
    assert!(doc
        .capture_geometry(&base, &[], vec![(root_id.to_owned(), vec![])])
        .is_err());
    for id in [&floors[0]["uid"], &column(0, 0)["uid"]] {
        let id = id.as_str().unwrap();
        assert!(doc.library_preview(id).is_err());
        let denied = doc.place_library_component(&base, id, [5., 0., 0.]);
        assert!(!denied.ok && denied.events.is_empty());
    }
    assert_eq!(doc.export_fm(), before);
    apply(
        &mut doc,
        json!([{"op":"translate","target":{"id":root_id},"delta":[2000,-3000,1000]}]),
    );
    let moved = snapshot(&doc);
    let saved: Value = serde_json::from_slice(&moved).unwrap();
    assert_eq!(&saved["scene"]["groups"][0]["children"], floors);
    assert_eq!(saved["scene"]["protos"], file["scene"]["protos"]);
    replay(&mut doc, "undo", &before);
    replay(&mut doc, "redo", &moved);
}

fn baked_panel(doc: &mut Document, name: &str, factors: [f64; 3]) -> String {
    let made = apply(
        doc,
        json!([
            {"op":"rectangle","name":name,"size":[1000,1000],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}}
        ]),
    );
    let id = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    apply(
        doc,
        json!([{"op":"scale_exact","target":{"id":id},"factors":factors}]),
    );
    id.to_owned()
}

#[test]
fn nested_placement_keeps_baked_scale_and_axes_but_not_instance_scale() {
    let mut doc = Document::default();
    let id = baked_panel(&mut doc, "Frame", [2., 3., 1.]);
    apply(
        &mut doc,
        json!([{"op":"change_axes","target":{"id":id},"instances":1,
        "origin":[1000,500,0],"red":[1000,1000,0],"green":[0,500,0]}]),
    );
    let peer = apply(
        &mut doc,
        json!([{"op":"instance","target":{"id":id},"origin":[4000,0,0]}]),
    );
    let other = &peer["events"][0]["changes"]["created"][0];
    apply(
        &mut doc,
        json!([{"op":"scale_exact","target":{"id":id},"factors":[6,4,1]}]),
    );
    let grouped = doc.execute_gesture(
        serde_json::from_value(json!({
            "version":1,"unit":"mm","action":"apply","base":doc.status().revision,
            "steps":[{"op":"group_objects","name":"Pair","ids":[id,other]}]
        }))
        .unwrap(),
    );
    assert!(grouped.ok, "{grouped:?}");
    apply(
        &mut doc,
        json!([{"op":"define_layer","name":"Site"},{"op":"activate_layer","name":"Site"}]),
    );
    let before = snapshot(&doc);
    let file: Value = serde_json::from_slice(&before).unwrap();
    let source = &file["scene"]["groups"][0]["children"][0];
    assert_eq!(source["uid"], id);
    assert_eq!(source["scale_factors"], json!([3., 2., 1.]));
    assert_eq!(source["instance_scale"], json!([2., 2., 1.]));
    for starter in [false, true] {
        let base = doc.status().revision;
        assert_eq!(doc.library_preview(&id).unwrap().0, [1., 0.5, 0.]);
        let placed = if starter {
            doc.place_starter_instance(&base, &id, [10., 0., 0.])
        } else {
            doc.place_library_component(&base, &id, [10., 0., 0.])
        };
        assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
        let after = snapshot(&doc);
        let saved: Value = serde_json::from_slice(&after).unwrap();
        let rows = &saved["scene"]["groups"];
        assert_eq!(rows[0], file["scene"]["groups"][0]);
        let placed = &rows[1];
        for field in ["axes", "proto", "scale_factors"] {
            assert_eq!(placed[field], source[field], "{field}");
        }
        assert!(placed["instance_scale"].is_null());
        assert_eq!(placed["layer"], "Site");
        let mut reopened = Document::from_fm(&after).unwrap();
        let measured = run(
            &mut reopened,
            "query",
            json!([{"op":"measure","target":{"id":placed["uid"]}}]),
        );
        assert_eq!(
            json!(measured.results)[0]["geometry"]["bounds"],
            json!([[10., 0., 0.], [12., 3., 0.]])
        );
        replay(&mut doc, "undo", &before);
        replay(&mut doc, "redo", &after);
        replay(&mut doc, "undo", &before);
    }
}

#[test]
fn retained_definition_alone_requires_scale_aware_scene_format() {
    let mut doc = Document::default();
    let a = baked_panel(&mut doc, "Frame", [2., 3., 1.]);
    let plain = apply(
        &mut doc,
        json!([
            {"op":"rectangle","name":"Door","size":[800,2000],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}}
        ]),
    );
    let b = plain["events"][0]["changes"]["created"][0].as_str().unwrap();
    let reply = doc.replace_components(&doc.status().revision, &[a], b);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let mut file: Value = serde_json::from_slice(&snapshot(&doc)).unwrap();
    let scene = &file["scene"];
    assert!(scene["groups"].as_array().unwrap().iter().all(|g| g["scale_factors"].is_null()));
    assert_eq!(scene["kept_components"][0]["scale_factors"], json!([2., 3., 1.]));
    assert_eq!(file["scene_format"], 6);
    file["scene_format"] = json!(5);
    assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
}

#[test]
fn replacement_swaps_baked_scale_and_restores_the_last_scaled_definition() {
    let mut doc = Document::default();
    let a = baked_panel(&mut doc, "Frame", [2., 3., 1.]);
    let b = baked_panel(&mut doc, "Door", [1., 2., 1.]);
    let made = apply(
        &mut doc,
        json!([{"op":"instance","target":{"id":a},"origin":[6000,0,0]}]),
    );
    let peer = made["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut doc,
        json!([{"op":"scale_exact","target":{"id":peer},"factors":[4,9,1]}]),
    );
    let before = snapshot(&doc);
    let reply = doc.replace_components(&doc.status().revision, &[a, peer], &b);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let after = snapshot(&doc);
    let file: Value = serde_json::from_slice(&after).unwrap();
    let rows = file["scene"]["groups"].as_array().unwrap();
    for row in rows {
        assert_eq!(row["scale_factors"], json!([1., 2., 1.]));
        assert_eq!(row["proto"], rows[0]["proto"]);
    }
    assert_eq!(rows[2]["instance_scale"], json!([2., 3., 1.]));
    let kept = &file["scene"]["kept_components"][0];
    assert_eq!(kept["scale_factors"], json!([2., 3., 1.]));
    assert!(kept["instance_scale"].is_null());
    replay(&mut doc, "undo", &before);
    replay(&mut doc, "redo", &after);
    let mut reopened = Document::from_fm(&after).unwrap();
    let key = kept["uid"].as_str().unwrap();
    let placed = reopened.place_library_component(&reopened.status().revision, key, [12., 0., 0.]);
    assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
    let restored = snapshot(&reopened);
    let saved: Value = serde_json::from_slice(&restored).unwrap();
    assert_eq!(
        saved["scene"]["groups"][3]["scale_factors"],
        kept["scale_factors"]
    );
    replay(&mut reopened, "undo", &after);
    replay(&mut reopened, "redo", &restored);
    // Resetting the single surviving occurrence must recover the original metre square.
    apply(
        &mut reopened,
        json!([{"op":"scale_exact","target":{"id":key},"factors":[1,1,1]}]),
    );
    let measured = run(
        &mut reopened,
        "query",
        json!([{"op":"measure","target":{"id":key}}]),
    );
    assert_eq!(
        json!(measured.results)[0]["geometry"]["bounds"],
        json!([[12., 0., 0.], [13., 1., 0.]])
    );
    for (field, value) in [
        ("scale_factors", json!([-1., 1., 1.])),
        ("scale_factors", json!([1., 1., 1.])),
        ("instance_scale", json!([2., 1., 1.])),
        ("locked", json!(true)),
    ] {
        let mut bad = file.clone();
        bad["scene"]["kept_components"][0][field] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
}

#[path = "fixtures/legacy_columns.rs"]
mod legacy_columns;
use legacy_columns::legacy_column_file;

#[test]
fn legacy_plain_components_place_and_replace_without_rewriting_the_shared_tree() {
    let file = legacy_column_file();
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = snapshot(&doc);
    let canonical: Value = serde_json::from_slice(&original).unwrap();
    let rows = &canonical["scene"]["groups"];
    let columns = &rows[0]["children"][0]["children"];
    let anchor = columns[0]["uid"].as_str().unwrap();
    let target = rows[1]["uid"].as_str().unwrap().to_owned();
    let peer = rows[2]["uid"].as_str().unwrap().to_owned();
    let verify = |bytes: &[u8], count: usize| {
        let saved: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(saved["igz_format"], 1);
        assert_eq!(saved["app_version"], canonical["app_version"]);
        for field in [
            "materials",
            "active_layer",
            "layers",
            "dimension_style",
            "protos",
            "ifc_namespace",
        ] {
            assert_eq!(saved["scene"][field], canonical["scene"][field], "{field}");
        }
        let groups = &saved["scene"]["groups"];
        assert_eq!(groups.as_array().unwrap().len(), count);
        assert_eq!(groups[0], rows[0]);
        assert_eq!(groups[2], rows[2]);
        assert!(saved["scene"]["kept_components"].is_null());
        for field in ["uid", "layer", "material", "xform"] {
            assert_eq!(groups[1][field], rows[1][field], "{field}");
        }
        saved
    };
    let base = doc.status().revision;
    assert!(doc.is_library_source(anchor));
    let (pin, edges) = doc.library_preview(anchor).unwrap();
    assert_eq!(pin, [0.; 3]);
    assert_eq!(edges.len(), 12);
    let denied = doc.replace_components(&base, &[target.clone(), peer], anchor);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(denied.error.unwrap().code, "legacy_last_component");
    assert_eq!(doc.status().revision, base);
    assert_eq!(doc.export_fm(), original);

    let placed = doc.place_library_component(&base, anchor, [20., 2., 0.]);
    assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
    let added = placed.events[0].changes.created[0].as_str();
    assert_eq!(added.len(), 32);
    let after = snapshot(&doc);
    let saved = verify(&after, 4);
    assert_eq!(saved["scene"]["groups"][3]["uid"], added);
    assert_eq!(saved["scene"]["groups"][3]["proto"], columns[0]["proto"]);
    let mut reopened = Document::from_fm(&after).unwrap();
    let changed = reopened.replace_components(
        &reopened.status().revision,
        std::slice::from_ref(&target),
        added,
    );
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let switched = snapshot(&reopened);
    let saved = verify(&switched, 4);
    assert_eq!(saved["scene"]["groups"][1]["proto"], columns[0]["proto"]);
    assert_eq!(saved["scene"]["groups"][3]["proto"], columns[0]["proto"]);
    replay(&mut reopened, "undo", &after);
    replay(&mut reopened, "redo", &switched);
    replay(&mut doc, "undo", &original);

    let changed = doc.replace_components(&doc.status().revision, &[target], anchor);
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let replaced = snapshot(&doc);
    let saved = verify(&replaced, 3);
    assert_eq!(saved["scene"]["groups"][1]["proto"], columns[0]["proto"]);
    replay(&mut doc, "undo", &original);
    replay(&mut doc, "redo", &replaced);
}

#[test]
fn legacy_library_limits_apply_before_placement_and_replacement() {
    let file = legacy_column_file();
    let groups = &file["scene"]["groups"];
    let assembly = &groups[0];
    let columns = &assembly["children"][0]["children"];
    let source = columns[0]["uid"].as_str().unwrap();
    let target = groups[1]["uid"].as_str().unwrap().to_owned();
    let blocked = |doc: &mut Document| {
        let before = doc.export_fm();
        let base = doc.status().revision;
        assert!(doc.library_preview(source).is_err());
        let denied = doc.place_library_component(&base, source, [12., 2., 0.]);
        assert!(!denied.ok && denied.events.is_empty());
        let denied = doc.replace_components(&base, std::slice::from_ref(&target), source);
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(doc.status().revision, base);
        assert_eq!(doc.export_fm(), before);
    };
    // Hidden siblings and locked ancestors are ordinary, readable Qt data.
    for column in [true, false] {
        let mut guarded = file.clone();
        let root = &mut guarded["scene"]["groups"][0];
        if column {
            root["children"][0]["children"][1]["hidden"] = json!(true);
        } else {
            root["locked"] = json!(true);
        }
        let mut doc = Document::from_fm(&serde_json::to_vec(&guarded).unwrap()).unwrap();
        blocked(&mut doc);
    }
    // Refuse legacy curves and any later edits requiring a newer file
    // version, even if these affect an unrelated object in the same file.
    for step in [
        json!({"op":"cylinder","radius":200,"height":2000,"segments":48}),
        json!({"op":"scale_exact","target":{"id":target},"factors":[2,1,1]}),
    ] {
        let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        let original = snapshot(&doc);
        apply(&mut doc, json!([step]));
        blocked(&mut doc);
        replay(&mut doc, "undo", &original);
        assert!(doc.library_preview(source).is_ok());
    }
    for field in ["source", "ifc", "plugin_data"] {
        let mut bad = file.clone();
        bad["scene"]["groups"][0]["children"][0]["children"][0][field] = json!("unknown");
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
}
