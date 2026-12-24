// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{
    display::{DrawingCache, DrawingLimits},
    Access, Document,
};
use serde_json::{json, Value};

fn apply(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let req =
        json!({"version":1,"action":action,"unit":"m","base":doc.status().revision,"steps":steps});
    let reply = doc.execute_from(
        Access::OWNER,
        serde_json::from_value(req).unwrap(),
        &formo_core::model::RequestControl::default(),
        &formo_api::EventSource {
            entry: formo_api::EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(reply.ok, "{action}: {:?}", reply.error);
    reply
}
fn create(steps: Value) -> (Document, String) {
    let mut d = Document::default();
    let r = apply(&mut d, "apply", steps);
    (d, r.events[0].changes.created[0].clone())
}
fn beams() -> (Document, String) {
    create(serde_json::from_str(include_str!("twin-beams.json")).unwrap())
}
fn saved(doc: &Document) -> Vec<u8> {
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    bytes
}

#[test]
fn rotated_beams_keep_local_geometry_style_and_history() {
    let (mut doc, id) = beams();
    apply(
        &mut doc,
        "apply",
        json!([
            {"op":"rotate","target":{"id":id},"axis":"z","degrees":30,"pivot":[3,4,0]},
            {"op":"cylinder","radius":0.5,"height":1.,"segments":16,"origin":[8,0,0]}
        ]),
    );
    let before = saved(&doc);
    let base = doc.status().revision;
    let mut cache = DrawingCache::default();
    let world = doc.drawing(&mut cache).unwrap().items[0].world.clone();
    let reply = doc.split_parts(&base, &id, false);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let change = &reply.events[0].changes;
    assert_eq!(change.updated, [id.clone()]);
    let members = change.members.as_ref().unwrap();
    assert_eq!(members.path, [id.clone()]);
    assert_eq!(members.created.len(), 2);
    assert!(members.removed.is_empty());
    let after = saved(&doc);
    let reopened = Document::from_fm(&after).unwrap();
    for model in [&doc, &reopened] {
        let d = model.drawing(&mut cache).unwrap();
        assert_eq!(d.items[0].object.id, id);
        assert_eq!(d.items[0].world, world);
        assert_eq!(d.items[0].object.name, "Twin beams");
        assert_eq!(d.items[0].object.material.as_deref(), Some("Oak"));
        assert_eq!(d.items.len(), 4);
        for (i, row) in d.items[1..3].iter().enumerate() {
            assert_eq!(row.object.id, members.created[i]);
            assert_eq!(row.world, world);
            assert!(!row.component);
            let def = &d.definitions[row.definition.unwrap()];
            assert_eq!(
                (def.points().len(), def.edges().len(), def.face_count()),
                (8, 12, 6)
            );
            assert!(def.soft(1));
            let table = def.attributes.unwrap();
            let f = &table.faces[0];
            assert_eq!(f.face, 1);
            assert_eq!(f.material.as_deref(), Some("Oak"));
            assert_eq!(f.back_material.as_deref(), Some("Back"));
            assert_eq!(f.layer.as_deref(), Some("Joinery"));
            if i == 1 {
                assert_eq!(table.edges[0].edge, 0);
                assert_eq!(table.edges[0].material.as_deref(), Some("Back"));
            }
        }
        let report = d.parts(&id).unwrap();
        assert_eq!(report.cut.len(), 1);
        assert_eq!(report.cut[0].names, ["Piece 1", "Piece 2"]);
        for (x, y) in report.cut[0].size.into_iter().zip([2.4, 0.06, 0.045]) {
            assert!((x - y).abs() < 1e-6);
        }
    }
    let invalid = doc.split_parts(&base, &id, false);
    assert!(!invalid.ok && invalid.events.is_empty());
    assert_eq!(saved(&doc), after);
    let undo = apply(&mut doc, "undo", json!([]));
    assert_eq!(
        undo.events[0].changes.members.as_ref().unwrap().removed,
        members.created
    );
    assert_eq!(saved(&doc), before);
    apply(&mut doc, "redo", json!([]));
    assert_eq!(saved(&doc), after);
}

#[test]
fn split_refusals_do_not_change_history_or_files() {
    for mode in ["locked", "capacity", "component", "single", "dimension"] {
        let (mut doc, id) = if mode == "single" {
            create(json!([{"op":"box","size":[1,1,1]}]))
        } else {
            beams()
        };
        match mode {
            "locked" => {
                apply(
                    &mut doc,
                    "apply",
                    json!([{"op":"set_layer_state","name":"Joinery","locked":true}]),
                );
            }
            "capacity" => {
                doc = Document::from_fm(&saved(&doc)).unwrap();
                doc.bind_drawing(DrawingLimits {
                    placements: 1,
                    triangles: 100,
                    edges: 100,
                })
                .unwrap();
            }
            "component" => {
                apply(
                    &mut doc,
                    "apply",
                    json!([{"op":"make_component","target":{"id":id}},{"op":"instance","target":{"id":id},"origin":[4,0,0]}]),
                );
            }
            "dimension" => {
                apply(
                    &mut doc,
                    "apply",
                    json!([{"op":"add_dimension","target":{"id":id},"binding":{"kind":"span","axis":"x"},"offset":[0,0.25,0]}]),
                );
            }
            _ => {}
        }
        let before = saved(&doc);
        let rev = doc.status().revision;
        let reply = doc.split_parts(&rev, &id, false);
        assert!(!reply.ok && reply.events.is_empty(), "{mode}");
        assert_eq!(doc.status().revision, rev);
        assert_eq!(saved(&doc), before, "{mode}");
    }
}

// Reuse the authored ring order with a welded, three-board corner.
// Each contact still has two physical faces, one for each side.
fn cabinet(reverse: bool) -> Value {
    boards(reverse, [(0, 0), (1, 0), (0, 1)])
}
fn boards(reverse: bool, locations: impl IntoIterator<Item = (i32, i32)>) -> Value {
    let mut points = Vec::<[i32; 3]>::new();
    let mut edges = Vec::<[usize; 2]>::new();
    let mut faces = Vec::new();
    for (x, z) in locations {
        let ids: [usize; 8] = std::array::from_fn(|i| {
            let p = [
                x + (i as i32 & 1),
                ((i >> 1) & 1) as i32,
                z + ((i >> 2) & 1) as i32,
            ];
            points.iter().position(|q| q == &p).unwrap_or_else(|| {
                points.push(p);
                points.len() - 1
            })
        });
        for indices in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            let ring = indices.map(|k| ids[k]);
            for k in 0..4 {
                let (a, b) = (ring[k], ring[(k + 1) % 4]);
                if !edges.contains(&[a, b]) && !edges.contains(&[b, a]) {
                    edges.push([a, b]);
                }
            }
            faces.push([ring]);
        }
    }
    if reverse {
        faces.reverse();
        edges.reverse();
        for edge in &mut edges {
            edge.reverse();
        }
    }
    json!([{"op":"build_mesh","mesh":{"points":points,"edges":edges,"faces":faces}}])
}

#[test]
fn many_boards_share_one_transaction_budget() {
    let (mut d, id) = create(boards(true, (0..100).map(|i| (i * 2, 0))));
    let before = saved(&d);
    let r = d.split_parts(&d.status().revision, &id, true);
    assert!(r.ok, "{:?}", r.error);
    assert_eq!(
        r.events[0].changes.members.as_ref().unwrap().created.len(),
        100
    );
    let after = saved(&d);
    apply(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    apply(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

#[test]
fn cabinet_six_faces_at_one_seam_remain_three_complete_boxes() {
    for reverse in [false, true] {
        let (mut doc, id) = create(cabinet(reverse));
        let orig = saved(&doc);
        let change = doc.split_parts(&doc.status().revision, &id, true);
        assert!(change.ok, "{:?}", change.error);
        let after = saved(&doc);
        let d = Document::from_fm(&after).unwrap();
        let mut cache = DrawingCache::default();
        let drawing = d.drawing(&mut cache).unwrap();
        assert_eq!(drawing.items.len(), 4);
        for def in &drawing.definitions {
            assert_eq!(
                (def.points().len(), def.edges().len(), def.face_count()),
                (8, 12, 6)
            );
        }
        let report = drawing.parts(&id).unwrap();
        assert_eq!(report.cut.len(), 1);
        assert_eq!(report.cut[0].names, ["零件 1", "零件 2", "零件 3"]);
        assert_eq!(report.cut[0].size, [1.; 3]);
        apply(&mut doc, "undo", json!([]));
        assert_eq!(saved(&doc), orig);
        apply(&mut doc, "redo", json!([]));
        assert_eq!(saved(&doc), after);
    }
}

#[test]
fn hole_and_loose_wires_keep_order_and_distinct_ownership() {
    let (mut d, id) = create(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[5,0,0],[5,5,0],[0,5,0],[2,2,0],[2,3,0],[3,3,0],[3,2,0],
         [0,0,1],[0,0,2],[7,0,0],[7,1,0],[7,2,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0],[4,5],[5,6],[6,7],[7,4],[0,8],[8,9],[10,11],[11,12]],
        "faces":[[[0,1,2,3],[4,5,6,7]]],"soft":[4,10],"hidden":[1]
    }}]));
    let reply = d.split_parts(&d.status().revision, &id, false);
    assert!(reply.ok, "{:?}", reply.error);
    let after = Document::from_fm(&saved(&d)).unwrap();
    let mut cache = DrawingCache::default();
    let drawing = after.drawing(&mut cache).unwrap();
    assert_eq!(drawing.items.len(), 3);
    let [sheet, wire] = drawing.definitions.as_slice() else {
        panic!("expected sheet and wire")
    };
    assert_eq!(sheet.face_loops(0).count(), 2);
    assert!(sheet.soft(4) && sheet.hidden(1));
    assert_eq!(sheet.edges().len(), 10);
    assert_eq!(wire.edges().len(), 2);
    assert!(wire.soft(0));
}

fn assembly(steps: Value) -> (Document, String, Vec<String>) {
    let mut doc = Document::default();
    let ids = apply(&mut doc, "apply", steps).events[0]
        .changes
        .created
        .clone();
    let reply = apply(
        &mut doc,
        "apply",
        json!([{"op":"group_objects","name":"Bench","ids":ids}]),
    );
    (doc, reply.events[0].changes.created[0].clone(), ids)
}
fn reviewed(d: &mut Document, id: &str, chinese: bool, expected: &[String]) -> formo_api::Reply {
    let before = saved(d);
    let base = d.status().revision;
    let members = d.split_parts_review(&base, id, chinese).unwrap();
    assert_eq!(members, expected);
    let grant = Access {
        remove: true,
        ..Access::OWNER
    };
    for r in [
        d.split_parts(&base, id, chinese),
        d.split_parts_reviewed(Access::OWNER, &base, id, chinese, &members),
        d.split_parts_reviewed(grant, &base, id, chinese, &[id.into()]),
    ] {
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(r.error.unwrap().code, "permission");
    }
    assert_eq!(saved(d), before);
    assert_eq!(base, d.status().revision);
    d.split_parts_reviewed(grant, &base, id, chinese, &members)
}
fn redo_reviewed(d: &mut Document) {
    let req = json!({"version":1,"action":"redo","unit":"m","base":d.status().revision,"steps":[]});
    let bytes = serde_json::to_vec(&req).unwrap();
    assert_eq!(
        d.execute_json(Access::OWNER, &bytes).error.unwrap().code,
        "permission"
    );
    assert!(
        d.execute_json(
            Access {
                remove: true,
                ..Access::OWNER
            },
            &bytes
        )
        .ok
    );
}
#[test]
fn existing_group_splits_only_the_multiple_child() {
    let mut steps: Value = serde_json::from_str(include_str!("twin-beams.json")).unwrap();
    steps[3]["name"] = json!("Carcass");
    steps.as_array_mut().unwrap().extend([
        json!({"op":"box","name":"Worktop","origin":[-1,0,1],"size":[5,2,0.1]}),
        json!({"op":"box","name":"Part 7","origin":[-1,0,2],"size":[4,3,0.1]}),
    ]);
    let (mut d, id, old) = assembly(steps);
    apply(
        &mut d,
        "apply",
        json!([{"op":"rotate","target":{"id":id},"degrees":30,"axis":"z","pivot":[3,4,0]}]),
    );
    let mut cache = DrawingCache::default();
    let before = saved(&d);
    let worlds = d
        .drawing(&mut cache)
        .unwrap()
        .items
        .iter()
        .map(|x| x.world.clone())
        .collect::<Vec<_>>();
    let r = reviewed(&mut d, &id, false, &old[..1]);
    assert!(r.ok, "{:?}", r.error);
    let change = r.events[0].changes.members.as_ref().unwrap();
    assert_eq!(change.created.len(), 2);
    assert_eq!(change.removed, old[..1]);
    assert_eq!(change.updated, old[2..]);
    let after = saved(&d);
    let reopen = Document::from_fm(&after).unwrap();
    for m in [&d, &reopen] {
        let draw = m.drawing(&mut cache).unwrap();
        let items = &draw.items;
        assert_eq!(
            items
                .iter()
                .map(|x| x.object.name.as_str())
                .collect::<Vec<_>>(),
            ["Bench", "Carcass", "Carcass 2", "Worktop", "Piece 4"]
        );
        for (i, orig) in [0, 1, 1, 2, 3].into_iter().enumerate() {
            assert_eq!(items[i].world, worlds[orig]);
            if i >= 3 {
                assert_eq!(items[i].object.id, old[orig - 1]);
            }
            if orig == 1 {
                assert_eq!(items[i].object.material.as_deref(), Some("Oak"));
            }
        }
    }
    let r = d.split_parts(&d.status().revision, &id, true);
    assert!(!r.ok && r.events.is_empty());
    assert_eq!(r.error.unwrap().code, "one_piece");
    apply(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    redo_reviewed(&mut d);
    assert_eq!(saved(&d), after);
}

#[test]
fn complementary_material_fragments_are_one_part() {
    let (mut d, id, old) = assembly(serde_json::from_str(include_str!("two-skins.json")).unwrap());
    let before = saved(&d);
    let r = reviewed(&mut d, &id, true, &old);
    assert!(r.ok, "{:?}", r.error);
    let delta = r.events[0].changes.members.as_ref().unwrap();
    assert_eq!(delta.removed, old);
    assert_eq!(delta.created.len(), 1);
    let after = saved(&d);
    let mut cache = DrawingCache::default();
    let reopened = Document::from_fm(&after).unwrap();
    let drawing = reopened.drawing(&mut cache).unwrap();
    assert_eq!(drawing.items.len(), 2);
    assert_eq!(drawing.items[1].object.name, "零件 1");
    let def = &drawing.definitions[drawing.items[1].definition.unwrap()];
    assert_eq!(
        (def.face_count(), def.edges().len(), def.points().len()),
        (6, 12, 8)
    );
    for name in ["Oak", "Birch"] {
        assert_eq!(
            def.attributes
                .unwrap()
                .faces
                .iter()
                .filter(|f| f.material.as_deref() == Some(name))
                .count(),
            3
        );
    }
    apply(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    redo_reviewed(&mut d);
    assert_eq!(saved(&d), after);
}

#[test]
fn joining_skins_must_keep_the_local_frame_of_inherited_texture() {
    for shift in [0., 0.25] {
        let mut recipe: Value = serde_json::from_str(include_str!("two-skins.json")).unwrap();
        // The second skin inherits Birch from the assembly. Its world points
        // still form exactly the same box in both cases.
        for p in recipe[3]["mesh"]["points"].as_array_mut().unwrap() {
            p[0] = json!(p[0].as_f64().unwrap() - shift);
        }
        recipe[5] = json!({"op":"translate","target":{"ref":"b"},"delta":[shift,0,0]});
        if shift == 0. {
            recipe.as_array_mut().unwrap().pop();
        }
        let (mut doc, id, members) = assembly(recipe);
        apply(
            &mut doc,
            "apply",
            json!([{"op":"set_material_texture","name":"Birch",
                "image":{"pixels":[2,1],"metres":[0.8,0.4],"rgba":"/wAA/wAA//8="}}]),
        );
        apply(
            &mut doc,
            "apply",
            json!([{"op":"paint","target":{"id":id},"material":"Birch"}]),
        );
        let before = saved(&doc);
        let mut doc = Document::from_fm(&before).unwrap();
        if shift == 0. {
            let joined = reviewed(&mut doc, &id, false, &members);
            assert!(joined.ok, "{joined:?}");
            let mut cache = DrawingCache::default();
            let drawing = doc.drawing(&mut cache).unwrap();
            assert_eq!(drawing.items[1].material, Some("Birch"));
            assert!(drawing.items[1].object.material.is_none());
            saved(&doc);
        } else {
            let status = doc.status();
            let review = doc.split_parts_review(&status.revision, &id, false);
            assert_eq!(review.unwrap_err().code, "protected");
            let r = doc.split_parts_reviewed(
                Access {
                    remove: true,
                    ..Access::OWNER
                },
                &status.revision,
                &id,
                false,
                &members,
            );
            assert!(!r.ok && r.events.is_empty());
            assert_eq!(r.error.unwrap().code, "protected");
            assert_eq!(status, doc.status());
            assert_eq!(saved(&doc), before);
        }
    }
}

#[test]
fn material_fragment_guard_rejects_gaps_conflicting_edges_and_layers() {
    for mode in ["gap", "edge", "layer", "locked", "stale"] {
        let mut recipe: Value = serde_json::from_str(include_str!("two-skins.json")).unwrap();
        match mode {
            "gap" => {
                for p in recipe[3]["mesh"]["points"].as_array_mut().unwrap() {
                    p[0] = json!(p[0].as_f64().unwrap() + 0.00001);
                }
            }
            "edge" => recipe[2]["mesh"]["soft"] = json!([0]),
            "layer" | "locked" => recipe.as_array_mut().unwrap().extend([
                json!({"op":"define_layer","name":"Skins"}),
                json!({"op":"assign_layer","target":{"ref":"a"},"layer":"Skins"}),
            ]),
            _ => (),
        }
        let (mut doc, id, ids) = assembly(recipe);
        let rev = doc.status().revision;
        if mode == "locked" {
            apply(
                &mut doc,
                "apply",
                json!([{"op":"set_layer_state","name":"Skins","locked":true}]),
            );
        } else if mode == "stale" {
            assert_eq!(doc.split_parts_review(&rev, &id, false).unwrap(), ids);
            apply(
                &mut doc,
                "apply",
                json!([{"op":"box","origin":[3,0,0],"size":[1,1,1]}]),
            );
        }
        let before = saved(&doc);
        let current = doc.status().revision;
        let base = if mode == "stale" { &rev } else { &current };
        assert!(doc.split_parts_review(base, &id, false).is_err(), "{mode}");
        let r = doc.split_parts_reviewed(
            Access {
                remove: true,
                ..Access::OWNER
            },
            base,
            &id,
            false,
            &ids,
        );
        assert!(!r.ok && r.events.is_empty(), "{mode}");
        assert_eq!(current, doc.status().revision);
        assert_eq!(before, saved(&doc));
    }
}

#[test]
fn split_rejects_member_links_and_per_scene_hidden_members() {
    for linked in [true, false] {
        let (mut d, id, old) =
            assembly(serde_json::from_str(include_str!("two-skins.json")).unwrap());
        if linked {
            apply(
                &mut d,
                "apply",
                json!([{"op":"set_document_data","plugin":"org.beam","value":{"cost":12},
                "schema":{"to":{"version":1,"objects":[{"root_id":id,"path":[old[0]]}]}}}]),
            );
        } else {
            let visibility = |hidden: bool| json!([{"op":"set_member_visibility","path":[id],"ids":[old[0]],"hidden":hidden}]);
            apply(&mut d, "apply", visibility(true));
            apply(
                &mut d,
                "apply",
                json!([{"op":"edit_scene","edit":{"kind":"add","name":"Hidden skin",
                "camera":{"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,"fov_deg":45.0,"perspective":true,"two_point":true,"shift_y":0.2}}}]),
            );
            apply(&mut d, "apply", visibility(false));
            d = Document::from_fm(&saved(&d)).unwrap();
        }
        let before = saved(&d);
        let base = d.status().revision;
        let reply = d.split_parts_reviewed(
            Access {
                remove: true,
                ..Access::OWNER
            },
            &base,
            &id,
            false,
            &old,
        );
        assert_eq!(
            reply.error.unwrap().code,
            if linked { "object_in_use" } else { "protected" }
        );
        assert!(reply.events.is_empty());
        assert_eq!(d.status().revision, base);
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn split_transfers_both_texture_mappings_and_invalidates_the_source_pick() {
    let (mut d, id) = beams();
    let handle = |d: &mut Document| {
        let r = apply(
            d,
            "query",
            json!([{"op":"read_meshes","targets":[{"id":id}]}]),
        );
        json!(r.results)[0]["instances"][0]["handle"].clone()
    };
    for (material, back, uvw) in [
        ("Oak", false, json!([1., 0., 0., 0.25, 0., 2., 0., -0.1])),
        ("Back", true, json!([0., 1., 0., 0.1, -1., 0., 0., 0.])),
    ] {
        apply(
            &mut d,
            "apply",
            json!([{"op":"set_material_texture","name":material,"image":{"pixels":[2,1],"metres":[0.8,0.4],"rgba":"/wAA/wAA//8="}}]),
        );
        let expected = handle(&mut d);
        apply(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":{"id":id},"expected":expected,
            "edit":{"kind":"position_texture","material":material,"face":7,"back":back,"uvw":uvw}}]),
        );
    }
    let expected = handle(&mut d);
    let before = saved(&d);
    let r = d.split_parts(&d.status().revision, &id, false);
    assert!(r.ok, "{:?}", r.error);
    let after = saved(&d);
    let file = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap();
    let a = file(&before);
    let b = file(&after);
    let face = &a["scene"]["protos"][0]["faces"][7];
    assert!(
        face["front_uv"].is_array() && face["back_uv"].is_array(),
        "{face}"
    );
    let matches = b["scene"]["protos"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["faces"].as_array())
        .flatten()
        .filter(|other| other["vertices"] == face["vertices"])
        .collect::<Vec<_>>();
    assert_eq!(matches, vec![face]);
    assert_eq!(a["scene"]["material_images"], b["scene"]["material_images"]);
    let read = json!({"version":1,"action":"query","steps":[{"op":"resolve_elements","target":{"id":id},"from":expected,
        "elements":[{"kind":"face","index":7}]}]});
    let bytes = serde_json::to_vec(&read).unwrap();
    assert!(!d.execute_json(Access::READ, &bytes).ok);
    apply(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    assert!(d.execute_json(Access::READ, &bytes).ok);
    apply(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}
