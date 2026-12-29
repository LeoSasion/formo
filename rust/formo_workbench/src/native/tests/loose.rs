// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use serde_json::{Value, json};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({"op":"rectangle","start":[x,y,0],"end":[x+w,y+h,0],"normal":[0,0,1]})
}

fn graph(host: &Projects, s: &Snapshot) -> formo_api::MeshTopology {
    let mut d = Document::from_fm(&save(host, s).unwrap()).unwrap();
    let mut q = Request::new(Action::Query);
    q.steps.push(Step::ReadMeshes {
        targets: formo_api::PreviewTargets::Items(vec![Target::Id { id: id(s) }]),
        with_attributes: false,
    });
    let reply = d.execute(Access::READ, q);
    let [formo_api::Outcome::Meshes { definitions, .. }] = reply.results.as_slice() else {
        panic!("{:?}", reply.error)
    };
    definitions[0].clone()
}

#[test]
fn loose_reviewed_whole_instance_history_preserves_the_measured_peer_and_cut_link() {
    // This Qt FM1 file has coincident first and second instances. Only the
    // second is measured. Geometry or position alone cannot identify either.
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../../../examples/model/measured.fm"))
            .unwrap();
    let scene = &mut file["scene"];
    scene["materials"] = json!([
        {"name":"Clay","color":[1.,0.,0.]}, {"name":"Ink","color":[0.,0.,1.]}
    ]);
    let face = &mut scene["protos"][0]["faces"][0];
    face["mat"] = json!("Clay");
    face["color"] = json!([1., 0., 0.]);
    face["back"] = json!({"mat":"Ink","color":[0.,0.,1.]});
    scene["groups"][1]["material"] = json!({"mat":"Ink","color":[0.,0.,1.]});
    let uid = |i: usize| scene["groups"][i]["uid"].as_str().unwrap().to_owned();
    let [owner, measured, other] = [uid(0), uid(1), uid(2)];

    for cut in [false, true] {
        let host = Projects::default();
        let open = |bytes| {
            host.run(Job::Open {
                name: "measured.fm".into(),
                bytes,
            })
            .unwrap()
        };
        let start = open(serde_json::to_vec(&file).unwrap());
        let before = save(&host, &start).unwrap();
        let check_family = |snapshot: &Snapshot, prototype: &str, count: usize| {
            let mut projects = host.lock().unwrap();
            let doc = &mut projects.get_mut(&snapshot.session).unwrap().document;
            assert_eq!(doc.dimension_bindings(0), Some([true; 2]));
            for end in doc.dimension_targets(0).unwrap() {
                assert_eq!(end.unwrap().0, measured.as_str());
            }
            let mut query = Request::new(Action::Query);
            query.steps = serde_json::from_value(json!([{"op":"list"}])).unwrap();
            let reply = doc.execute(Access::READ, query);
            assert!(reply.ok, "{reply:?}");
            let result = json!(reply);
            let items = result["results"][0]["items"].as_array().unwrap();
            assert_eq!(items.len(), count);
            assert!(items.iter().all(|row| row["prototype_id"] == prototype));
        };
        check_family(&start, &owner, 3);
        // Whole Cut and Delete use the same reviewed removal. Cut stages
        // the definition transfer before confirmation, with no guide rows.
        let mut ids = vec![owner.clone()];
        if cut {
            ids.insert(0, other.clone());
        }
        let confirm = |ids| Job::ConfirmedRemoval {
            session: start.session.clone(),
            base: start.revision.clone().unwrap(),
            ids,
            instances: vec![],
        };
        assert!(host.run(confirm(vec![measured.clone()])).is_err());
        let clip = cut.then(|| {
            let frozen = host
                .capture_geometry(
                    &start.session,
                    start.revision.as_deref().unwrap(),
                    &[],
                    ids.iter().map(|id| (id.clone(), vec![])).collect(),
                    super::super::CapturePurpose::Clipboard,
                )
                .unwrap();
            host.transfer_clip(&start.session, &start.session, &frozen)
                .unwrap()
        });
        assert_eq!(save(&host, &start).unwrap(), before);
        let removed = host.run(confirm(ids.clone())).unwrap();
        assert!(removed.selection.is_empty());
        let after = save(&host, &removed).unwrap();
        let original: Value = serde_json::from_slice(&before).unwrap();
        let reduced: Value = serde_json::from_slice(&after).unwrap();
        for field in ["layers", "materials", "dimensions", "protos"] {
            assert_eq!(reduced["scene"][field], original["scene"][field], "{field}");
        }
        assert_eq!(
            reduced["scene"]["groups"][0],
            original["scene"]["groups"][1]
        );
        let left = 3 - ids.len();
        check_family(&removed, &measured, left);
        let check_selection = |s: &Snapshot, expected: &[String]| {
            let picked = s.history_selection.as_deref().unwrap();
            assert_eq!(picked.geometry.whole, expected);
            assert!(picked.geometry.parts.is_empty());
            assert!(
                picked.guides.is_empty()
                    && picked.labels.is_empty()
                    && picked.dimensions.is_empty()
            );
        };
        let undo = host.run(job(&removed, Request::new(Action::Undo))).unwrap();
        check_selection(&undo, &ids);
        assert_eq!(save(&host, &undo).unwrap(), before);
        check_family(&undo, &owner, 3);
        assert!(host.run(confirm(ids.clone())).is_err());
        let redo = host.run(job(&undo, Request::new(Action::Redo))).unwrap();
        check_selection(&redo, &[]);
        assert_eq!(save(&host, &redo).unwrap(), after);
        check_family(&redo, &measured, left);
        if let Some(clip) = clip {
            let placed = host
                .run(Job::PasteGeometry {
                    session: redo.session.clone(),
                    base: redo.revision.clone().unwrap(),
                    path: vec![],
                    clip,
                    motion: ClipMotion::Translate(vec![[4., 0., 0.]]),
                    inserted_source: None,
                    replacement: None,
                })
                .unwrap();
            check_family(&placed, &measured, 3);
        }
        host.close(&start.session);
        let reopened = open(after.clone());
        assert!(reopened.history_selection.is_none());
        assert_eq!(save(&host, &reopened).unwrap(), after);
        check_family(&reopened, &measured, left);
    }
}

#[test]
fn loose_rectangles_share_one_editable_edge_after_reopen() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let a = ui_command(&h, &new, rect(0., 0., 2., 2.)).unwrap();
    let old = save(&h, &a).unwrap();
    let b = ui_command(&h, &a, rect(2., 0., 2., 2.)).unwrap();
    assert_eq!(b.selection, [id(&a)]);
    assert_eq!(b.objects.as_ref().unwrap().len(), 1);
    let g = graph(&h, &b);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (6, 7, 2));
    let seam = g
        .edges
        .iter()
        .position(|e| e.iter().all(|&i| g.points[i][0] == 2.))
        .unwrap();
    let saved = save(&h, &b).unwrap();
    let undo = ui_command(&h, &b, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), old);
    let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redo).unwrap(), saved);
    h.close(&redo.session);
    let opened = h
        .run(Job::Open {
            name: "joint.fm".into(),
            bytes: saved,
        })
        .unwrap();
    let moved = ui_command(
        &h,
        &opened,
        json!({"op":"move_element","id":id(&opened),
        "element":{"kind":"edge","index":seam},"delta":[0.25,0.,0.]}),
    )
    .unwrap();
    let m = graph(&h, &moved);
    assert_eq!(m.faces, g.faces);
    for i in g.edges[seam] {
        assert_eq!(m.points[i][0], 2.25);
        assert!(m.faces.iter().all(|face| face[0].contains(&i)));
    }
    let raised = ui_command(
        &h,
        &moved,
        json!({"op":"push_pull","id":id(&moved),"region":1,"height":1.,"keep_base":false}),
    )
    .unwrap();
    assert!(graph(&h, &raised).faces.len() > 2);
}

#[test]
fn loose_short_edge_splits_both_ends_and_group_protects_its_contents() {
    for grouped in [false, true] {
        let h = Projects::default();
        let mut s = h.run(Job::New).unwrap();
        s = ui_command(&h, &s, rect(0., 0., 2., 4.)).unwrap();
        if grouped {
            s = ui_command(&h, &s, json!({"op":"make_group","ids":[id(&s)],"name":"A"})).unwrap();
        }
        let joined = ui_command(&h, &s, rect(2., 1., 1., 2.)).unwrap();
        if grouped {
            assert_eq!(joined.objects.unwrap().len(), 2);
            assert_eq!(joined.mesh.unwrap().edges.len(), 8);
        } else {
            let g = graph(&h, &joined);
            assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (8, 9, 2));
            assert_eq!(g.faces[0][0].len(), 6);
        }
    }
}

#[test]
fn loose_move_joins_two_boxes_in_one_history_entry() {
    let h = Projects::default();
    let mut s = h.run(Job::New).unwrap();
    for x in [0., 3.] {
        s = ui_command(&h, &s, rect(x, 0., 2., 2.)).unwrap();
        s = ui_command(
            &h,
            &s,
            json!({"op":"push_pull","id":s.selected,"height":1.}),
        )
        .unwrap();
    }
    let old = save(&h, &s).unwrap();
    let uid = s.objects.as_ref().unwrap()[1].id.clone();
    let moved = ui_command(
        &h,
        &s,
        json!({"op":"move","ids":[uid],"copy":false,"delta":[-1.,0.,0.]}),
    )
    .unwrap();
    assert_eq!(moved.objects.as_ref().unwrap().len(), 1);
    assert_eq!(id(&moved), uid);
    let g = graph(&h, &moved);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (12, 20, 11));
    let undo = ui_command(&h, &moved, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), old);
    let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(graph(&h, &redo), g);
}

#[test]
fn loose_bridge_contacts_and_rejection_are_atomic() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let left = ui_command(&h, &new, rect(0., 0., 1., 1.)).unwrap();
    let right = ui_command(&h, &left, rect(2., 0., 1., 1.)).unwrap();
    let old = save(&h, &right).unwrap();
    let bridge = ui_command(&h, &right, rect(1., 0., 1., 1.)).unwrap();
    assert_eq!(bridge.objects.as_ref().unwrap().len(), 1);
    let g = graph(&h, &bridge);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (8, 10, 3));
    let before = save(&h, &bridge).unwrap();
    assert!(ui_command(&h, &bridge, rect(0.5, 0., 1., 1.)).is_err());
    assert_eq!(save(&h, &bridge).unwrap(), before);
    let undo = ui_command(&h, &bridge, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), old);
}

#[test]
fn loose_vertex_and_crossing_wires_follow_the_same_topology() {
    let h = Projects::default();
    let s = h.run(Job::New).unwrap();
    let a = ui_command(&h, &s, rect(0., 0., 2., 2.)).unwrap();
    let b = ui_command(&h, &a, rect(2., 2., 2., 2.)).unwrap();
    let g = graph(&h, &b);
    assert_eq!(g.points.len(), 7);
    let v = g.points.iter().position(|p| *p == [2., 2., 0.]).unwrap();
    let c = ui_command(
        &h,
        &b,
        json!({"op":"move_element","id":id(&b),
        "element":{"kind":"vertex","index":v},"delta":[0.1,0.1,0.]}),
    )
    .unwrap();
    let m = graph(&h, &c);
    assert_eq!(m.faces, g.faces);
    assert!(m.points[v][0] > 2.09 && m.faces.iter().all(|r| r[0].contains(&v)));
    let x = ui_command(
        &h,
        &h.run(Job::New).unwrap(),
        json!({"op":"line","start":[-1,0,0],"end":[1,0,0]}),
    )
    .unwrap();
    let y = ui_command(&h, &x, json!({"op":"line","start":[0,-1,0],"end":[0,1,0]})).unwrap();
    let g = graph(&h, &y);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (5, 4, 0));
    let v = g.points.iter().position(|p| *p == [1., 0., 0.]).unwrap();
    assert!(g.edges.iter().all(|e| e.contains(&v)));
}

#[test]
fn loose_line_continues_after_attachment_and_closes_only_its_own_loop() {
    let h = Projects::default();
    let s = h.run(Job::New).unwrap();
    let a = ui_command(&h, &s, rect(0., 0., 2., 2.)).unwrap();
    let b = ui_command(&h, &a, json!({"op":"line","start":[2,0,0],"end":[3,0,0]})).unwrap();
    let c = ui_command(
        &h,
        &b,
        json!({"op":"line","id":id(&a),"attached":true,
        "start":[3,0,0],"end":[3,1,0],"close":false}),
    )
    .unwrap();
    let g = graph(&h, &c);
    assert_eq!((g.edges.len(), g.faces.len()), (6, 1));
    let d = ui_command(
        &h,
        &c,
        json!({"op":"line","id":id(&a),"attached":true,"origin":[2,0,0],
        "path":[[2,0,0],[3,0,0],[3,1,0]],"eye":[0,0,2],"close":true}),
    )
    .unwrap();
    let g = graph(&h, &d);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (6, 7, 2));
}

#[test]
fn loose_copy_rotated_about_the_shared_edge_joins_the_original() {
    for sign in [-1., 1.] {
        let h = Projects::default();
        let new = h.run(Job::New).unwrap();
        let a = ui_command(&h, &new, rect(0., 0., 3., 2.)).unwrap();
        let b = ui_command(
            &h,
            &a,
            json!({"op":"rotate","copy":true,"ids":[id(&a)],
            "angle_deg":37.123456789,"axis":[sign,0.,0.],"center":[0,0,0]}),
        )
        .unwrap();
        let g = graph(&h, &b);
        assert_eq!(b.selection, [id(&a)]);
        assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (6, 7, 2));
        assert_eq!(g.points.iter().filter(|p| p[2] * sign > 1.2).count(), 2);
    }
}

#[test]
fn loose_join_preserves_face_paints_and_respects_protected_owners() {
    for state in ["paint", "hidden", "locked", "component"] {
        let h = Projects::default();
        let s = h.run(Job::New).unwrap();
        let last = match state {
            "paint" => json!({"op":"paint","target":{"ref":"sheet"},"material":"Clay"}),
            "component" => json!({"op":"make_component","target":{"ref":"sheet"}}),
            "hidden" => {
                json!({"op":"edit_objects","targets":[{"ref":"sheet"}],"edit":{"op":"set_hidden","hidden":true}})
            }
            _ => {
                json!({"op":"edit_objects","targets":[{"ref":"sheet"}],"edit":{"op":"set_locked","locked":true}})
            }
        };
        let seed = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
            {"op":"define_material","name":"Clay","rgb":[190,95,57]},
            {"op":"rectangle","as":"sheet","size":[2.,2.]},last
        ]}))
        .unwrap();
        let a = h.run(job(&s, seed)).unwrap();
        let b = ui_command(&h, &a, rect(2., 0., 2., 2.)).unwrap();
        if state == "paint" {
            assert_eq!(b.objects.as_ref().unwrap().len(), 1);
            let d = Document::from_fm(&save(&h, &b).unwrap()).unwrap();
            let drawing = d.drawing(&mut Default::default()).unwrap();
            let rows = &drawing.definitions[0].attributes.unwrap().faces;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].material.as_deref(), Some("Clay"));
            assert!(rows[0].double_sided && rows[0].face == 0);
            assert!(drawing.items[0].material.is_none());
        } else {
            assert_eq!(b.objects.as_ref().unwrap().len(), 2);
        }
    }
}

#[test]
fn loose_join_does_not_change_explicit_recipe_semantics() {
    let mut d = Document::default();
    for x in [0, 2] {
        let req=serde_json::from_value(json!({"version":1,"base":d.status().revision,
            "action":"apply","unit":"m","steps":[{"op":"rectangle","origin":[x,0,0],"size":[2,2]}]})).unwrap();
        let reply = d.execute_from(
            Access::OWNER,
            req,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
        );
        assert_eq!(reply.events[0].changes.created.len(), 1);
    }
    assert_eq!(d.drawing(&mut Default::default()).unwrap().items.len(), 2);
}

#[test]
fn mixed_many_native_request_preserves_redo_after_bad_binding_or_stale_replay() {
    let h = Projects::default();
    let mut s = h.run(Job::New).unwrap();
    let mut groups = Vec::new();
    for x in [0., 4.] {
        s = ui_command(&h, &s, rect(x, 0., 1., 1.)).unwrap();
        let face = s.selection[0].clone();
        s = ui_command(&h, &s, json!({"op":"make_group","ids":[face],"name":"G"})).unwrap();
        groups.push(s.selection[0].clone());
    }
    s = ui_command(&h, &s, rect(8., 0., 1., 1.)).unwrap();
    let loose = s.selection[0].clone();
    let before = save(&h, &s).unwrap();
    let rows = |path: Vec<String>| RetainedRows::Ungroup {
        path,
        geometry: formo_core::model::CopiedSelection {
            whole: groups.clone(),
            parts: [(loose.clone(), vec![formo_api::Element {
                kind: formo_api::ElementKind::Edge, index: 0,
            }])].into(),
        },
        hits: vec![],
    };
    let send = |request, rows| h.run(Job::EditWithRetainedRows {
        session: s.session.clone(), request, rows,
    });
    let mut request = command(&json!({"op":"explode","ids":groups}), s.objects.as_deref().unwrap()).unwrap();
    request.base = s.revision.clone();
    let mut reversed = request.clone();
    reversed.steps.reverse();
    assert!(send(reversed, rows(vec![])).is_err());
    let mut incomplete = request.clone();
    incomplete.steps.pop();
    assert!(send(incomplete, rows(vec![])).is_err());
    assert!(send(request.clone(), rows(vec![groups[0].clone()])).is_err());
    assert!(send(request.clone(), RetainedRows::Rotation { dimensions: vec![], labels: vec![] }).is_err());
    assert_eq!(save(&h, &s).unwrap(), before);
    let flat = send(request.clone(), rows(vec![])).unwrap();
    let after = save(&h, &flat).unwrap();
    assert_ne!(before, after);
    let undo = ui_command(&h, &flat, json!({"op":"undo"})).unwrap();
    let restored = &undo.history_selection.as_ref().unwrap().geometry;
    assert_eq!(restored.whole, groups);
    assert_eq!(restored.parts[&loose].len(), 1);
    assert!(send(request, rows(vec![])).is_err());
    assert_eq!(save(&h, &undo).unwrap(), before);
    let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redo).unwrap(), after);
}

#[test]
fn loose_explode_joins_visible_neighbors_and_undo_restores_the_group() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let a = ui_command(&h, &new, rect(0., 0., 2., 2.)).unwrap();
    let group = ui_command(&h, &a, json!({"op":"make_group","ids":[id(&a)],"name":"A"})).unwrap();
    let b = ui_command(&h, &group, rect(2., 0., 2., 2.)).unwrap();
    assert_eq!(b.objects.as_ref().unwrap().len(), 2);
    let before = save(&h, &b).unwrap();
    let flat = ui_command(&h, &b, json!({"op":"explode","ids":[id(&group)]})).unwrap();
    assert_eq!(flat.selection, [id(&a)]);
    let g = graph(&h, &flat);
    assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (6, 7, 2));
    let undo = ui_command(&h, &flat, json!({"op":"undo"})).unwrap();
    assert_eq!(undo.selection, [id(&group)]);
    assert_eq!(save(&h, &undo).unwrap(), before);
    let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(graph(&h, &redo), g);
    let undo = ui_command(&h, &redo, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), before);
}

#[test]
fn loose_moves_use_all_final_poses_and_a_single_undo() {
    let h = Projects::default();
    let mut s = h.run(Job::New).unwrap();
    for x in [0., 4., 7.] {
        s = ui_command(&h, &s, rect(x, 0., 2., 2.)).unwrap();
    }
    let ids: Vec<_> = s
        .objects
        .as_ref()
        .unwrap()
        .iter()
        .skip(1)
        .map(|o| o.id.clone())
        .collect();
    let old = save(&h, &s).unwrap();
    let moved = ui_command(
        &h,
        &s,
        json!({"op":"move","ids":ids,"delta":[-2.,0.,0.],"copy":false}),
    )
    .unwrap();
    assert_eq!(moved.objects.as_ref().unwrap().len(), 2);
    assert_eq!(moved.mesh.as_ref().unwrap().edges.len(), 11);
    let undo = ui_command(&h, &moved, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), old);
}

#[test]
fn loose_failed_explode_leaves_the_group_and_history_intact() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let a = ui_command(&h, &new, rect(0., 0., 2., 2.)).unwrap();
    let group = ui_command(&h, &a, json!({"op":"make_group","ids":[id(&a)],"name":"A"})).unwrap();
    let grouped = save(&h, &group).unwrap();
    let overlap = ui_command(&h, &group, rect(1., 0., 2., 2.)).unwrap();
    let before = save(&h, &overlap).unwrap();
    assert!(ui_command(&h, &overlap, json!({"op":"explode","ids":[id(&group)]})).is_err());
    assert_eq!(save(&h, &overlap).unwrap(), before);
    let undo = ui_command(&h, &overlap, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), grouped);
}

#[test]
fn loose_join_preserves_the_measured_edge_and_cannot_retire_its_owner() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let a = ui_command(&h, &new, rect(0., 0., 2., 2.)).unwrap();
    let dim = super::super::building::dimension(&id(&a), formo_api::Axis::X, 250.);
    let measured = h.run(job(&a, dim)).unwrap();
    let far = ui_command(&h, &measured, rect(4., 0., 2., 2.)).unwrap();
    let before = save(&h, &far).unwrap();
    let other = &far.objects.as_ref().unwrap()[1].id;
    let attempted = ui_command(
        &h,
        &far,
        json!({"op":"move","ids":[other],"delta":[-2.,0.,0.],"copy":false}),
    );
    assert!(attempted.is_err());
    assert_eq!(save(&h, &far).unwrap(), before);
    let bridge = ui_command(&h, &far, rect(2., 0., 2., 2.)).unwrap();
    let g = graph(&h, &bridge);
    let seam = g
        .edges
        .iter()
        .position(|e| e.iter().all(|&v| g.points[v][0] == 2.))
        .unwrap();
    let moved = ui_command(
        &h,
        &bridge,
        json!({"op":"move_element","id":id(&a),
        "element":{"kind":"edge","index":seam},"delta":[0.25,0.,0.]}),
    )
    .unwrap();
    let file = save(&h, &moved).unwrap();
    Document::from_fm(&file).unwrap();
    let data: Value = serde_json::from_slice(&file).unwrap();
    let dim = &data["scene"]["dimensions"][0];
    assert_eq!(dim["b"][0], json!(2.25));
    assert_eq!(dim["anchors"]["b"]["path"], json!([id(&a)]));
}

#[test]
fn loose_storage_cannot_turn_a_gap_into_a_shared_interval() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let a = ui_command(&h, &new, rect(-1000., 0., 1000., 2.)).unwrap();
    let before = save(&h, &a).unwrap();
    // Locally adding 0.02 mm to 1 km would round back to 1 km.
    assert!(ui_command(&h, &a, rect(0.00002, 0., 1., 2.)).is_err());
    assert_eq!(save(&h, &a).unwrap(), before);
    let b = ui_command(&h, &a, rect(0., 0., 1., 2.)).unwrap();
    assert_eq!(graph(&h, &b).edges.len(), 7);
}

#[test]
fn mixed_motion_rejects_duplicates_missing_references_and_crossing_a_stationary_wire() {
    let h = Projects::default();
    let s = h.run(Job::New).unwrap();
    let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
        {"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[2,0,0],[2,1,0]],
            "edges":[[4,5],[0,1]],"faces":[[[0,1,2,3]]]
        }}
    ]}))
    .unwrap();
    let drawing = h.run(job(&s, request)).unwrap();
    let bytes = save(&h, &drawing).unwrap();
    let face = json!({"kind":"face","index":0});
    let edge = json!({"kind":"edge","index":1});
    for elements in [
        json!([]),
        json!([face, face]),
        json!([{"kind":"vertex","index":999}]),
        json!([edge, face]),
    ] {
        let result = ui_command(
            &h,
            &drawing,
            json!({"op":"move_element","id":id(&drawing),
            "element":face,"elements":elements,"delta":[3.,0.,0.]}),
        );
        assert!(result.is_err(), "{elements}");
        assert_eq!(save(&h, &drawing).unwrap(), bytes);
    }
    let moved = ui_command(
        &h,
        &drawing,
        json!({"op":"move_element","id":id(&drawing),
        "element":face,"elements":[face,edge],"delta":[0.5,0.,0.]}),
    )
    .unwrap();
    let undo = ui_command(&h, &moved, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), bytes);
}

#[test]
fn subset_paint_layers_and_confirmation_survive_storage_or_rollback() {
    let h = Projects::default();
    let s = h.run(Job::New).unwrap();
    let request=serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
        {"op":"define_layer","name":"Panel"},
        {"op":"define_material","name":"Clay","rgb":[190,95,57]},
        {"op":"define_material","name":"Sand","rgb":[200,200,100]},
        {"op":"build_mesh","as":"sheet","mesh":{"points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[2,0,0],[2,1,0]],
            "edges":[[4,5],[0,1]],"faces":[[[0,1,2,3]]]}},
        {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"set_attributes","attributes":{
            "faces":[{"face":0,"material":"Clay","back_material":"Sand","layer":"Panel"}],
            "edges":[{"edge":1,"material":"Sand","layer":"Panel"}]}}}
    ]})).unwrap();
    let a = h.run(job(&s, request)).unwrap();
    let face = json!({"kind":"face","index":0});
    let copy = json!({"op":"move","id":id(&a),"copy":true,"elements":[face],"delta":[0.,2.,0.]});
    let b = ui_command(&h, &a, copy.clone()).unwrap();
    let bytes = save(&h, &b).unwrap();
    let d = Document::from_fm(&bytes).unwrap();
    let drawing = d.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.definitions.len(), 2);
    for def in &drawing.definitions {
        let attrs = def.attributes.unwrap();
        assert_eq!(attrs.faces[0].material.as_deref(), Some("Clay"));
        assert_eq!(attrs.faces[0].back_material.as_deref(), Some("Sand"));
        assert_eq!(attrs.faces[0].layer.as_deref(), Some("Panel"));
        assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
    }
    let erase = |s: &Snapshot| Job::ConfirmedErase {
        reviewed: None,
        path: vec![],
        extras: crate::native::ReviewedExtras::Remove(Default::default()),
        whole: vec![],
        session: s.session.clone(),
        base: s.revision.clone().unwrap(),
        parts: [(
            id(&a),
            vec![formo_api::Element {
                kind: formo_api::ElementKind::Face,
                index: 0,
            }],
        )]
        .into(),
    };
    assert!(h.run(erase(&a)).is_err());
    let unconfirmed=serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
        {"op":"edit_topology","target":{"id":id(&a)},"edit":{"kind":"erase_elements","elements":[face]}}
    ]})).unwrap();
    assert!(
        h.run(job(&b, unconfirmed))
            .err()
            .is_some_and(|e| e.contains("permission"))
    );
    let c = h.run(erase(&b)).unwrap();
    assert!(graph(&h, &c).faces.is_empty());
    assert_eq!(graph(&h, &c).edges.len(), 5);
    let u = ui_command(&h, &c, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &u).unwrap(), bytes);
    let locked = ui_command(
        &h,
        &u,
        json!({"op":"layer_lock","layer":"Panel","locked":true}),
    )
    .unwrap();
    let before = save(&h, &locked).unwrap();
    assert!(h.run(erase(&locked)).is_err());
    assert!(ui_command(&h, &locked, copy).is_err());
    let component = json!({"op":"component_make","id":id(&a),"name":"Panel A","elements":[face]});
    assert!(ui_command(&h, &locked, component.clone()).is_err());
    assert_eq!(save(&h, &locked).unwrap(), before);
    let unlocked = ui_command(&h, &locked, json!({"op":"undo"})).unwrap();
    let made = ui_command(&h, &unlocked, component).unwrap();
    let disk = save(&h, &made).unwrap();
    let reloaded = Document::from_fm(&disk).unwrap();
    let drawing = reloaded.drawing(&mut Default::default()).unwrap();
    let def = drawing
        .items
        .iter()
        .find(|item| item.component)
        .unwrap()
        .definition
        .unwrap();
    let attrs = drawing.definitions[def].attributes.unwrap();
    assert_eq!(attrs.faces[0].material.as_deref(), Some("Clay"));
    assert_eq!(attrs.faces[0].back_material.as_deref(), Some("Sand"));
    assert_eq!(attrs.faces[0].layer.as_deref(), Some("Panel"));
    assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
    let undone = ui_command(&h, &made, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undone).unwrap(), bytes);
}

#[test]
fn subset_group_cannot_retire_a_dimension_anchor() {
    let h = Projects::default();
    let s = h.run(Job::New).unwrap();
    let a = ui_command(&h, &s, rect(0., 0., 2., 2.)).unwrap();
    let a = h
        .run(job(
            &a,
            super::super::building::dimension(&id(&a), formo_api::Axis::X, 250.),
        ))
        .unwrap();
    let b = ui_command(&h, &a, rect(2., 0., 2., 2.)).unwrap();
    let before = save(&h, &b).unwrap();
    let g = graph(&h, &b);
    let mut elements = vec![json!({"kind":"face","index":0})];
    for (i, e) in g.edges.iter().enumerate() {
        if e.iter().all(|&v| g.points[v][0] <= 2.) {
            elements.push(json!({"kind":"edge","index":i}))
        }
    }
    for op in ["make_group", "component_make"] {
        let result = ui_command(
            &h,
            &b,
            json!({"op":op,"name":"Pad","id":id(&b),"elements":elements}),
        );
        assert!(result.is_err());
        assert_eq!(save(&h, &b).unwrap(), before);
    }
}

fn tilted_arc_partition(h: &Projects, reverse: bool) -> (Snapshot, usize) {
    let s = h.run(Job::New).unwrap();
    let request=serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
            {"op":"define_layer","name":"Panel"},
            {"op":"define_material","name":"Clay","rgb":[190,95,57]},
            {"op":"define_material","name":"Sand","rgb":[200,200,100]},
            {"op":"build_mesh","as":"sheet","mesh":{"points":[[0,0,0],[2,0,0],[2,2,2],[0,2,2]],
                "edges":[[2,3],[1,2],[0,1],[3,0]],"faces":[[[0,1,2,3]]] }},
            {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"set_attributes","attributes":{
                "faces":[{"face":0,"material":"Clay","back_material":"Sand","layer":"Panel"}],
                "edges":[{"edge":0,"material":"Sand","layer":"Panel"}]}}}
        ]})).unwrap();
    let a = h.run(job(&s, request)).unwrap();
    let mut arc = [[1., 0., 0.], [1.5, 0.125, 0.125], [2., 1., 1.]];
    if reverse {
        arc.reverse();
    }
    let b = ui_command(
        &h,
        &a,
        json!({"op":"draw_curve","surface":id(&a),"points":arc}),
    )
    .unwrap();
    let g = graph(&h, &b);
    assert_eq!(g.faces.len(), 2);
    let face = g.faces.iter().position(|f| f[0].len() == 4).unwrap();
    let b = h
        .run(job(
            &b,
            super::super::building::dimension(&id(&b), formo_api::Axis::X, 250.),
        ))
        .unwrap();
    (b, face)
}

#[test]
fn arc_holes_tilted_mixed_seats_keep_material_layer_and_dimension() {
    for reverse in [false, true] {
        let h = Projects::default();
        let s = h.run(Job::New).unwrap();
        let request=serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","steps":[
            {"op":"define_layer","name":"Panel"},
            {"op":"define_material","name":"Clay","rgb":[190,95,57]},
            {"op":"define_material","name":"Sand","rgb":[200,200,100]},
            {"op":"build_mesh","as":"sheet","mesh":{"points":[[0,0,0],[4,0,0],[4,4,4],[0,4,4],
                [1,1,1],[1,2,2],[2,2,2],[2,1,1],[3,0.05,0.05],[3,1,1],[3.94,1,1],[3.94,0.05,0.05]],
                "edges":[[2,3],[1,2],[0,1],[3,0],[5,6],[4,5],[7,6],[7,4],[11,8],[9,8],[9,10],[10,11]],
                "faces":[[[0,1,2,3],[4,5,6,7],[8,9,10,11]],[[5,4,7,6]]] }},
            {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"set_attributes","attributes":{
                "faces":[{"face":0,"material":"Clay","back_material":"Sand","layer":"Panel"},{"face":1,"material":"Sand","back_material":"Clay","layer":"Panel"}],
                "edges":[{"edge":0,"material":"Sand","layer":"Panel"}]}}}
        ]})).unwrap();
        let a = h.run(job(&s, request)).unwrap();
        let edges = if reverse { [2, 1] } else { [1, 2] };
        let round = |distance| json!({"op":"round_corner","id":id(&a),"edges":edges,"distance":distance,"segments":8});
        let original = save(&h, &a).unwrap();
        assert!(
            ui_command(&h, &a, round(0.5)).is_err(),
            "corner would cross the opening"
        );
        assert_eq!(save(&h, &a).unwrap(), original);
        let b = ui_command(&h, &a, round(0.05)).unwrap();
        let b = h
            .run(job(
                &b,
                super::super::building::dimension(&id(&b), formo_api::Axis::X, 250.),
            ))
            .unwrap();
        let pull = |region, height| json!({"op":"push_pull","id":id(&b),"region":region,"height":height,"keep_base":false});
        let flat = save(&h, &b).unwrap();
        let sign = if reverse { -1. } else { 1. };
        let raised = ui_command(&h, &b, pull(0, sign * 0.4 * 2f64.sqrt())).unwrap();
        let saved = save(&h, &raised).unwrap();
        let undo = ui_command(&h, &raised, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&h, &undo).unwrap(), flat);
        let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&h, &redo).unwrap(), saved);
        h.close(&redo.session);
        let reopened = h
            .run(Job::Open {
                name: "rings.fm".into(),
                bytes: saved.clone(),
            })
            .unwrap();
        let d = Document::from_fm(&saved).unwrap();
        let drawing = d.drawing(&mut Default::default()).unwrap();
        let controls = drawing.definitions[0].edit_controls().pulls;
        assert_eq!(controls.len(), 1);
        let cap = controls[0];
        assert!(ui_command(&h, &reopened, pull(cap, -0.7)).is_err());
        assert_eq!(save(&h, &reopened).unwrap(), saved);
        let locked = ui_command(
            &h,
            &reopened,
            json!({"op":"layer_lock","layer":"Panel","locked":true}),
        )
        .unwrap();
        let frozen = save(&h, &locked).unwrap();
        assert!(ui_command(&h, &locked, pull(cap, 0.2)).is_err());
        assert_eq!(save(&h, &locked).unwrap(), frozen);
        let restored = ui_command(&h, &locked, json!({"op":"undo"})).unwrap();
        let next = ui_command(&h, &restored, pull(cap, 0.1 * 2f64.sqrt())).unwrap();
        let g = graph(&h, &next);
        assert_eq!(g.curved.len(), 16);
        assert_eq!((g.faces[cap].len(), g.faces[0].len()), (3, 3));
        for &v in g.faces[cap].iter().flatten() {
            let [_, y, z] = g.points[v];
            assert!((z - y - sign).abs() < 0.0001);
        }
        let next = save(&h, &next).unwrap();
        let d = Document::from_fm(&next).unwrap();
        let drawing = d.drawing(&mut Default::default()).unwrap();
        assert_eq!(drawing.dimensions.len(), 1);
        assert_eq!(drawing.dimensions[0].layout().1, 4.);
        let attrs = drawing.definitions[0].attributes.unwrap();
        // A free pull keeps the original cap finish in both directions.
        for (i, flip) in [(0, !reverse), (1, true), (cap, false)] {
            let row = attrs.faces.iter().find(|a| a.face == i).unwrap();
            assert_eq!(
                row.material.as_deref(),
                Some(if flip { "Sand" } else { "Clay" })
            );
            assert_eq!(
                row.back_material.as_deref(),
                Some(if flip { "Clay" } else { "Sand" })
            );
            assert_eq!(row.layer.as_deref(), Some("Panel"));
        }
        assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
        assert_eq!(attrs.edges[0].layer.as_deref(), Some("Panel"));
        let read = |bytes: &[u8]| {
            serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["dimensions"].clone()
        };
        assert_eq!(read(&next), read(&flat));
    }
}

#[test]
fn arc_junction_tilted_shared_faces_keep_both_loops_attributes_and_dimensions() {
    for reverse in [false, true] {
        let h = Projects::default();
        let (part, _) = tilted_arc_partition(&h, reverse);
        let original = save(&h, &part).unwrap();
        let from = json!([1.25, 0.0625, 0.0625]);
        let branch = |to: Value| json!({"op":"line","start":from,"end":to});
        for bad in [json!([1.25, 0.75, 0.75]), json!([1.5, 0.125, 0.125])] {
            assert!(ui_command(&h, &part, branch(bad)).is_err());
            assert_eq!(save(&h, &part).unwrap(), original);
        }
        let action = branch(json!([1.25, 0.0625, 1.0625]));
        let locked = ui_command(
            &h,
            &part,
            json!({"op":"layer_lock","layer":"Panel","locked":true}),
        )
        .unwrap();
        let frozen = save(&h, &locked).unwrap();
        let state = if let Ok(created) = ui_command(&h, &locked, action.clone()) {
            let prior: Value = serde_json::from_slice(&frozen).unwrap();
            let file: Value = serde_json::from_slice(&save(&h, &created).unwrap()).unwrap();
            assert_eq!(file["scene"]["protos"][0], prior["scene"]["protos"][0]);
            assert_eq!(file["scene"]["protos"].as_array().unwrap().len(), 2);
            ui_command(&h, &created, json!({"op":"undo"})).unwrap()
        } else {
            locked
        };
        assert_eq!(save(&h, &state).unwrap(), frozen);
        let editable = ui_command(&h, &state, json!({"op":"undo"})).unwrap();
        let joined = ui_command(&h, &editable, action).unwrap();
        let saved = save(&h, &joined).unwrap();
        let g = graph(&h, &joined);
        assert_eq!((g.edges.len(), g.faces.len(), g.curved.len()), (10, 2, 3));
        let i = g
            .points
            .iter()
            .position(|p| *p == [1.25, 0.0625, 0.0625])
            .unwrap();
        assert!(g.faces.iter().all(|f| f[0].contains(&i)));
        assert_eq!(g.edges.iter().filter(|e| e.contains(&i)).count(), 3);
        let doc = Document::from_fm(&saved).unwrap();
        assert_eq!(doc.export_fm(), saved);
        let drawing = doc.drawing(&mut Default::default()).unwrap();
        assert_eq!(drawing.dimensions[0].layout().1, 2.);
        let attrs = drawing.definitions[0].attributes.unwrap();
        assert_eq!(attrs.faces.len(), 2);
        for row in &attrs.faces {
            assert_eq!(row.material.as_deref(), Some("Clay"));
            assert_eq!(row.back_material.as_deref(), Some("Sand"));
            assert_eq!(row.layer.as_deref(), Some("Panel"));
        }
        assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
        let restored = ui_command(&h, &joined, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&h, &restored).unwrap(), original);
        let redone = ui_command(&h, &restored, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&h, &redone).unwrap(), saved);
    }
}

#[test]
fn arc_subset_copy_tilted_faces_keep_attributes_and_reject_incomplete_runs() {
    let h = Projects::default();
    let (b, corner) = tilted_arc_partition(&h, true);
    let g = graph(&h, &b);
    let bytes = save(&h, &b).unwrap();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let copy = |kind: &str, index| json!({"op":"move","copy":true,"id":id(&b),"elements":[{"kind":kind,"index":index}],"delta":[4.,0.,0.]});
    for &edge in &g.curved {
        assert!(ui_command(&h, &b, copy("edge", edge)).is_err());
        assert_eq!(save(&h, &b).unwrap(), bytes);
    }
    let locked = ui_command(
        &h,
        &b,
        json!({"op":"layer_lock","layer":"Panel","locked":true}),
    )
    .unwrap();
    let frozen = save(&h, &locked).unwrap();
    assert!(ui_command(&h, &locked, copy("face", 1 - corner)).is_err());
    assert_eq!(save(&h, &locked).unwrap(), frozen);
    let b = ui_command(&h, &locked, json!({"op":"undo"})).unwrap();
    let moved = ui_command(&h, &b, copy("face", 1 - corner)).unwrap();
    let next = save(&h, &moved).unwrap();
    let result: Value = serde_json::from_slice(&next).unwrap();
    for name in ["dimensions", "materials", "layers"] {
        assert_eq!(result["scene"][name], file["scene"][name]);
    }
    for name in ["groups", "protos"] {
        assert_eq!(result["scene"][name][0], file["scene"][name][0]);
    }
    let d = Document::from_fm(&next).unwrap();
    assert_eq!(d.export_fm(), next);
    let drawing = d.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.dimensions.len(), 1);
    assert_eq!(drawing.dimensions[0].layout().1, 2.);
    assert_eq!(drawing.definitions.len(), 2);
    let def = &drawing.definitions[1];
    assert_eq!(def.face_count(), 1);
    let attrs = def.attributes.unwrap();
    assert_eq!(attrs.faces.len(), 1);
    assert_eq!(attrs.faces[0].material.as_deref(), Some("Clay"));
    assert_eq!(attrs.faces[0].back_material.as_deref(), Some("Sand"));
    assert_eq!(attrs.faces[0].layer.as_deref(), Some("Panel"));
    assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
    assert_eq!(attrs.edges[0].layer.as_deref(), Some("Panel"));
    let first = ui_command(&h, &moved, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &first).unwrap(), bytes);
    let redone = ui_command(&h, &first, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redone).unwrap(), next);
}

#[test]
fn arc_subset_erase_protects_other_curve_ids_and_incomplete_or_locked_seams() {
    let h = Projects::default();
    let (part, _) = tilted_arc_partition(&h, false);
    let graph = graph(&h, &part);
    let erase = |s: &Snapshot, count: usize| Job::ConfirmedErase {
        reviewed: None,
        path: vec![],
        extras: crate::native::ReviewedExtras::Remove(Default::default()),
        whole: vec![],
        session: s.session.clone(),
        base: s.revision.clone().unwrap(),
        parts: [(
            id(&part),
            graph
                .curved
                .iter()
                .take(count)
                .map(|&index| formo_api::Element {
                    kind: formo_api::ElementKind::Edge,
                    index,
                })
                .collect(),
        )]
        .into(),
    };
    let original = save(&h, &part).unwrap();
    assert!(h.run(erase(&part, 1)).is_err());
    assert_eq!(save(&h, &part).unwrap(), original);
    let lock = ui_command(
        &h,
        &part,
        json!({"op":"layer_lock","layer":"Panel","locked":true}),
    )
    .unwrap();
    let locked = save(&h, &lock).unwrap();
    assert!(h.run(erase(&lock, 2)).is_err());
    assert_eq!(save(&h, &lock).unwrap(), locked);
    let fresh = ui_command(&h, &lock, json!({"op":"undo"})).unwrap();
    assert!(h.run(erase(&part, 2)).is_err());
    let later = ui_command(
        &h,
        &fresh,
        json!({"op":"draw_curve","points":[[4,0,0],[5,1,0],[6,0,0]]}),
    )
    .unwrap();
    let old = save(&h, &later).unwrap();
    let removed = h.run(erase(&later, 2)).unwrap();
    let bytes = save(&h, &removed).unwrap();
    let before: Value = serde_json::from_slice(&old).unwrap();
    let after: Value = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(before["igz_format"], 23);
    assert_eq!(after["igz_format"], 23);
    assert_eq!(after["scene"]["protos"][1], before["scene"]["protos"][1]);
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    let drawing = reopened.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.dimensions[0].layout().1, 2.);
    let attrs = drawing.definitions[0].attributes.unwrap();
    assert_eq!(attrs.faces[0].material.as_deref(), Some("Clay"));
    assert_eq!(attrs.faces[0].back_material.as_deref(), Some("Sand"));
    assert_eq!(attrs.faces[0].layer.as_deref(), Some("Panel"));
    let restored = ui_command(&h, &removed, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &restored).unwrap(), old);
    let replay = ui_command(&h, &restored, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &replay).unwrap(), bytes);
    let restored = ui_command(&h, &replay, json!({"op":"undo"})).unwrap();
    let back = ui_command(&h, &restored, json!({"op":"undo"})).unwrap();
    let merged = h.run(erase(&back, 2)).unwrap();
    let file = save(&h, &merged).unwrap();
    let d = Document::from_fm(&file).unwrap();
    let drawing = d.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.dimensions.len(), 1);
    assert_eq!(drawing.dimensions[0].layout().1, 2.);
    let def = &drawing.definitions[0];
    assert_eq!(def.face_count(), 1);
    let attrs = def.attributes.unwrap();
    assert_eq!(attrs.faces[0].material.as_deref(), Some("Clay"));
    assert_eq!(attrs.faces[0].back_material.as_deref(), Some("Sand"));
    assert_eq!(attrs.faces[0].layer.as_deref(), Some("Panel"));
    let undone = ui_command(&h, &merged, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undone).unwrap(), original);
}

#[test]
fn arc_subset_group_last_wire_and_protect_later_original_ids() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let first = ui_command(
        &h,
        &new,
        json!({"op":"line","start":[-1,0,0],"end":[0,0,0]}),
    )
    .unwrap();
    let part = ui_command(
        &h,
        &first,
        json!({"op":"draw_curve","points":[[0,0,0],[1,1,0],[2,0,0]]}),
    )
    .unwrap();
    let before = save(&h, &part).unwrap();
    let group = json!({"op":"make_group","name":"Arc","id":id(&part),"elements":[{"kind":"edge","index":1},{"kind":"edge","index":2}]});
    let grouped = ui_command(&h, &part, group.clone()).unwrap();
    let saved = save(&h, &grouped).unwrap();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    let f: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(
        f["scene"]["protos"][0]["edges"].as_array().unwrap().len(),
        1
    );
    assert!(f["scene"]["protos"][2]["edges"][1]["curve"].is_number());
    assert_ne!(f["igz_format"], 23, "no numbering change");
    let undone = ui_command(&h, &grouped, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undone).unwrap(), before);
    let later = ui_command(
        &h,
        &undone,
        json!({"op":"draw_curve","points":[[5,0,0],[6,1,0],[7,0,0]]}),
    )
    .unwrap();
    let stable = save(&h, &later).unwrap();
    let grouped = ui_command(&h, &later, group).unwrap();
    let bytes = save(&h, &grouped).unwrap();
    let prior: Value = serde_json::from_slice(&stable).unwrap();
    let after: Value = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(prior["igz_format"], 23);
    assert_eq!(after["igz_format"], 23);
    let rows = &after["scene"]["protos"];
    assert_eq!(rows[1], prior["scene"]["protos"][1]);
    assert_eq!(
        rows[3]["edges"][1]["curve"],
        prior["scene"]["protos"][0]["edges"][1]["curve"]
    );
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    let restored = ui_command(&h, &grouped, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &restored).unwrap(), stable);
    let redone = ui_command(&h, &restored, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redone).unwrap(), bytes);
}

#[test]
fn arc_subset_group_mixed_whole_cannot_renumber_stationary_curve() {
    let h = Projects::default();
    let (part, corner) = tilted_arc_partition(&h, false);
    let rect = ui_command(&h, &part, rect(5., 0., 2., 2.)).unwrap();
    let later = ui_command(
        &h,
        &rect,
        json!({"op":"draw_curve","points":[[8,0,0],[9,1,0],[10,0,0]]}),
    )
    .unwrap();
    let before = save(&h, &later).unwrap();
    let group = json!({"op":"make_group","whole":[rect.selection[0]],"name":"Arc and sheet","id":id(&part),"elements":[{"kind":"face","index":corner}]});
    let s = ui_command(&h, &later, group).unwrap();
    let bytes = save(&h, &s).unwrap();
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    let prior: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(
        prior["scene"]["protos"][2]["edges"][0]["curve"],
        saved["scene"]["protos"].as_array().unwrap().last().unwrap()["edges"][0]["curve"]
    );
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    let restored = ui_command(&h, &s, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &restored).unwrap(), before);
}

#[test]
fn scope_arc_tilted_member_keeps_paint_layer_dimension_and_coincident_outside_wire() {
    let h = Projects::default();
    let (part, corner) = tilted_arc_partition(&h, true);
    let member = id(&part);
    let g = graph(&h, &part);
    let group = ui_command(
        &h,
        &part,
        json!({"op":"make_group","ids":[member],"name":"Sheet"}),
    )
    .unwrap();
    let path = vec![id(&group)];
    // The outside curve lies exactly over the new arc on the copied face.
    let outside = ui_command(
        &h,
        &group,
        json!({"op":"draw_curve","points":[[2,4,1],[1.5,3.125,0.125],[1,3,0]]}),
    )
    .unwrap();
    let enter = |s: &Snapshot| {
        h.run(Job::ChangeScope {
            session: s.session.clone(),
            base: s.revision.clone().unwrap(),
            from: vec![],
            to: path.clone(),
        })
        .unwrap()
    };
    let scoped = |s: &Snapshot, payload: Value| {
        let mut request = command(&payload, s.objects.as_deref().unwrap()).unwrap();
        request.base = s.revision.clone();
        h.run(Job::ScopedCommand {
            session: s.session.clone(),
            path: path.clone(),
            request,
        })
    };
    let copy = |kind: &str, index| {
        json!({"op":"move","ids":[member],"copy":true,
        "delta":[0,3,0],"elements":[{"kind":kind,"index":index}]})
    };
    let locked = ui_command(
        &h,
        &outside,
        json!({"op":"layer_lock","layer":"Panel","locked":true}),
    )
    .unwrap();
    let entered = enter(&locked);
    let frozen = save(&h, &entered).unwrap();
    assert!(scoped(&entered, copy("face", 1 - corner)).is_err());
    assert_eq!(save(&h, &entered).unwrap(), frozen);
    let s = scoped(&entered, json!({"op":"undo"})).unwrap();
    let before = save(&h, &s).unwrap();
    for &edge in &g.curved {
        assert!(scoped(&s, copy("edge", edge)).is_err());
        assert_eq!(save(&h, &s).unwrap(), before);
    }
    let changed = scoped(&s, copy("face", 1 - corner)).unwrap();
    let bytes = save(&h, &changed).unwrap();
    let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
    let a = scene(&before);
    let b = scene(&bytes);
    for key in ["dimensions", "layers", "materials"] {
        assert_eq!(a[key], b[key], "{key}");
    }
    let outer = |m: &Value| {
        m["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["uid"] != path[0])
            .unwrap()
            .clone()
    };
    assert_eq!(outer(&a), outer(&b));
    let i = outer(&a)["proto"].as_u64().unwrap() as usize;
    assert_eq!(a["protos"][i], b["protos"][i]);
    let doc = Document::from_fm(&bytes).unwrap();
    assert_eq!(doc.export_fm(), bytes);
    let drawing = doc.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.dimensions[0].layout().1, 2.);
    let def = drawing
        .definitions
        .iter()
        .find(|d| d.face_count() == 3)
        .unwrap();
    let attrs = def.attributes.as_ref().unwrap();
    assert_eq!(attrs.faces.len(), 3);
    for face in &attrs.faces {
        assert_eq!(face.material.as_deref(), Some("Clay"));
        assert_eq!(face.back_material.as_deref(), Some("Sand"));
        assert_eq!(face.layer.as_deref(), Some("Panel"));
    }
    assert_eq!(attrs.edges.len(), 2);
    for edge in &attrs.edges {
        assert_eq!(edge.layer.as_deref(), Some("Panel"));
        assert_eq!(edge.material.as_deref(), Some("Sand"));
    }
    let undone = scoped(&changed, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undone).unwrap(), before);
    let redone = scoped(&undone, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redone).unwrap(), bytes);

    // One corner anchors the span. A different corner can be trimmed.
    // Its edge order is intentionally different from the face loop.
    let original = scoped(&redone, json!({"op":"undo"})).unwrap();
    let round = json!({"op":"round_corner","id":member,"edges":[0,3],"distance":0.25,"segments":8});
    let blocked = scoped(&original, round).err().unwrap();
    assert!(
        blocked.contains("protected_mesh") && blocked.contains("dimension endpoint"),
        "{blocked}"
    );
    assert_eq!(save(&h, &original).unwrap(), before);
    let free = json!({"op":"round_corner","id":member,"edges":[2,3],"distance":0.25,"segments":8});
    let trimmed = scoped(&original, free).unwrap();
    let rounded = save(&h, &trimmed).unwrap();
    let c = scene(&rounded);
    for key in ["dimensions", "layers", "materials"] {
        assert_eq!(a[key], c[key], "{key}");
    }
    assert_eq!(outer(&a), outer(&c));
    assert_eq!(a["protos"][i], c["protos"][i]);
    let doc = Document::from_fm(&rounded).unwrap();
    assert_eq!(doc.export_fm(), rounded);
    let drawing = doc.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawing.dimensions[0].layout().1, 2.);
    let def = drawing
        .definitions
        .iter()
        .find(|d| d.face_count() == 2)
        .unwrap();
    let attrs = def.attributes.as_ref().unwrap();
    assert_eq!(attrs.faces.len(), 2);
    for face in &attrs.faces {
        assert_eq!(face.material.as_deref(), Some("Clay"));
        assert_eq!(face.back_material.as_deref(), Some("Sand"));
        assert_eq!(face.layer.as_deref(), Some("Panel"));
    }
    assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
    assert_eq!(attrs.edges[0].layer.as_deref(), Some("Panel"));
    let back = scoped(&trimmed, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &back).unwrap(), before);
    let again = scoped(&back, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &again).unwrap(), rounded);
}

#[test]
fn arc_wire_pull_tilted_materials_layer_dimension_and_blocked_writes() {
    for reverse in [false, true] {
        let h = Projects::default();
        let (b, face) = tilted_arc_partition(&h, reverse);
        let pull = |region, height| json!({"op":"push_pull","id":id(&b),"region":region,"height":height,"keep_base":false});
        let locked = ui_command(
            &h,
            &b,
            json!({"op":"layer_lock","layer":"Panel","locked":true}),
        )
        .unwrap();
        let before = save(&h, &locked).unwrap();
        assert!(ui_command(&h, &locked, pull(face, 0.5)).is_err());
        assert_eq!(save(&h, &locked).unwrap(), before);
        let b = ui_command(&h, &locked, json!({"op":"undo"})).unwrap();
        let flat = save(&h, &b).unwrap();
        let raised = ui_command(&h, &b, pull(face, 0.5)).unwrap();
        let saved = save(&h, &raised).unwrap();
        let d = Document::from_fm(&saved).unwrap();
        let drawing = d.drawing(&mut Default::default()).unwrap();
        assert_eq!(drawing.dimensions.len(), 1);
        assert_eq!(drawing.dimensions[0].layout().1, 2.);
        let def = &drawing.definitions[0];
        let controls = def.edit_controls().pulls;
        assert_eq!(controls.len(), 2);
        assert!(controls.contains(&(1 - face)));
        let cap = *controls.iter().find(|&&id| id != 1 - face).unwrap();
        let attrs = def.attributes.unwrap();
        for (i, front, back) in [
            (face, "Sand", "Clay"),
            (1 - face, "Clay", "Sand"),
            (cap, "Clay", "Sand"),
        ] {
            let row = attrs.faces.iter().find(|a| a.face == i).unwrap();
            assert_eq!(row.material.as_deref(), Some(front));
            assert_eq!(row.back_material.as_deref(), Some(back));
            assert_eq!(row.layer.as_deref(), Some("Panel"));
        }
        assert_eq!(attrs.edges[0].material.as_deref(), Some("Sand"));
        assert_eq!(attrs.edges[0].layer.as_deref(), Some("Panel"));
        let history = ui_command(&h, &raised, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&h, &history).unwrap(), flat);
        let redone = ui_command(&h, &history, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&h, &redone).unwrap(), saved);
        h.close(&redone.session);
        let reopened = h
            .run(Job::Open {
                name: "tilted.fm".into(),
                bytes: saved.clone(),
            })
            .unwrap();
        for (region, height) in [(cap, -0.6), (face, 0.4), (cap + 1, 0.4)] {
            assert!(ui_command(&h, &reopened, pull(region, height)).is_err());
            assert_eq!(save(&h, &reopened).unwrap(), saved);
        }
        let next = ui_command(&h, &reopened, pull(cap, 0.25)).unwrap();
        assert_eq!(graph(&h, &next).curved.len(), 4);
        let read = |bytes: &[u8]| {
            serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["dimensions"].clone()
        };
        let dims = read(&flat);
        assert!(dims.is_array());
        assert_eq!(read(&save(&h, &next).unwrap()), dims);
        // The unraised panel must remain independently pullable on the
        // opposite side of the arc, including after opening a tilted mesh.
        let mut prior = next;
        for (k, delta) in [0.25, 0.75, -0.25, -0.25].into_iter().enumerate() {
            let bytes = save(&h, &prior).unwrap();
            let d = Document::from_fm(&bytes).unwrap();
            let drawing = d.drawing(&mut Default::default()).unwrap();
            let controls = drawing.definitions[0].edit_controls().pulls;
            assert_eq!(controls.len(), 2);
            let other = *controls.iter().find(|&&id| id != cap).unwrap();
            if k == 0 {
                assert_eq!(other, 1 - face);
            }
            let locked = ui_command(
                &h,
                &prior,
                json!({"op":"layer_lock","layer":"Panel","locked":true}),
            )
            .unwrap();
            let locked_bytes = save(&h, &locked).unwrap();
            assert!(ui_command(&h, &locked, pull(other, delta)).is_err());
            assert_eq!(save(&h, &locked).unwrap(), locked_bytes);
            let unlocked = ui_command(&h, &locked, json!({"op":"undo"})).unwrap();
            let adjusted = ui_command(&h, &unlocked, pull(other, delta)).unwrap();
            let after = save(&h, &adjusted).unwrap();
            assert_eq!(read(&after), dims);
            let d = Document::from_fm(&after).unwrap();
            let drawing = d.drawing(&mut Default::default()).unwrap();
            let def = &drawing.definitions[0];
            assert_eq!(drawing.dimensions[0].layout().1, 2.);
            let g = graph(&h, &adjusted);
            assert_eq!(g.curved.len(), if k == 2 { 4 } else { 6 });
            for f in def.edit_controls().pulls {
                let finish = def
                    .attributes
                    .unwrap()
                    .faces
                    .iter()
                    .find(|r| r.face == f)
                    .unwrap();
                assert_eq!(finish.material.as_deref(), Some("Clay"));
                assert_eq!(finish.back_material.as_deref(), Some("Sand"));
                assert_eq!(finish.layer.as_deref(), Some("Panel"));
                let level = if f == cap {
                    0.75
                } else {
                    [0.25, 1., 0.75, 0.5][k]
                };
                for &v in &g.faces[f][0] {
                    let [_, y, z] = g.points[v];
                    assert!(((z - y) / 2f64.sqrt() - level).abs() < 0.00005);
                }
            }
            let undo = ui_command(&h, &adjusted, json!({"op":"undo"})).unwrap();
            assert_eq!(save(&h, &undo).unwrap(), bytes);
            let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
            assert_eq!(save(&h, &redo).unwrap(), after);
            h.close(&redo.session);
            prior = h
                .run(Job::Open {
                    name: "terrace.fm".into(),
                    bytes: after,
                })
                .unwrap();
        }
    }
}

#[test]
fn loose_curve_wire_two_cuts_sort_on_a_tilted_edge_in_either_order() {
    for flipped in [false, true] {
        for reverse in [false, true] {
            let h = Projects::default();
            let new = h.run(Job::New).unwrap();
            let mut line = [[0, 0, 0], [0, 4, 4]];
            if flipped {
                line.reverse();
            }
            let first =
                ui_command(&h, &new, json!({"op":"line","start":line[0],"end":line[1]})).unwrap();
            let mut arc = [[0, 1, 1], [1, 2, 2], [0, 3, 3]];
            if reverse {
                arc.reverse();
            }
            let part = ui_command(&h, &first, json!({"op":"draw_curve","points":arc})).unwrap();
            let data = graph(&h, &part);
            assert_eq!(
                (data.points.len(), data.edges.len(), data.faces.len()),
                (5, 5, 0)
            );
            assert_eq!(data.curved, [3, 4]);
            let ends = [data.edges[0][1], data.edges[1][1]];
            assert_eq!(data.edges[1][0], ends[0]);
            assert_eq!(data.edges[2][0], ends[1]);
            assert_eq!(data.edges[3][0], ends[usize::from(flipped != reverse)]);
            assert_eq!(data.edges[4][1], ends[usize::from(flipped == reverse)]);
            let save_one = save(&h, &part).unwrap();
            let file: Value = serde_json::from_slice(&save_one).unwrap();
            let relations = file["scene"]["groups"][0]["ext"]["formo.topology.v1"][0]["relations"]
                .as_array()
                .unwrap();
            assert!(relations.iter().any(|r| r["source"]["kind"] == "edge"
                && r["source"]["index"] == 0
                && r["targets"] == json!([0, 1, 2])));
            let next = ui_command(
                &h,
                &part,
                json!({"op":"draw_curve","points":[[0,2,2],[-1,2,2],[-1,3,3]]}),
            )
            .unwrap();
            let g = graph(&h, &next);
            assert_eq!(g.curved, [3, 4, 6, 7]);
            let stored: Value = serde_json::from_slice(&save(&h, &next).unwrap()).unwrap();
            let edges = &stored["scene"]["protos"][0]["edges"];
            assert_eq!(
                edges[3]["curve"],
                file["scene"]["protos"][0]["edges"][3]["curve"]
            );
            assert_ne!(edges[3]["curve"], edges[6]["curve"]);
            let undo = ui_command(&h, &next, json!({"op":"undo"})).unwrap();
            assert_eq!(save(&h, &undo).unwrap(), save_one);
        }
    }
}

#[test]
fn loose_curve_wire_contacts_round_trip_in_both_orders() {
    for reverse in [false, true] {
        let h = Projects::default();
        let new = h.run(Job::New).unwrap();
        let mut parts = [
            json!({"op":"line","start":[-1,0,0],"end":[0,0,0]}),
            json!({"op":"draw_curve","points":[[0,0,0],[1,1,0],[2,1,0]]}),
        ];
        if reverse {
            parts.reverse();
        }
        let [first, second] = parts;
        let a = ui_command(&h, &new, first).unwrap();
        let before = save(&h, &a).unwrap();
        let b = ui_command(&h, &a, second).unwrap();
        assert_eq!(b.selection, [id(&a)]);
        assert_eq!(b.objects.as_ref().unwrap().len(), 1);
        let g = graph(&h, &b);
        assert_eq!((g.points.len(), g.edges.len(), g.faces.len()), (4, 3, 0));
        assert_eq!(g.curved, if reverse { vec![0, 1] } else { vec![1, 2] });
        let saved = save(&h, &b).unwrap();
        let undo = ui_command(&h, &b, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&h, &undo).unwrap(), before);
        let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&h, &redo).unwrap(), saved);
        h.close(&redo.session);
        let opened = h
            .run(Job::Open {
                name: "arc.fm".into(),
                bytes: saved.clone(),
            })
            .unwrap();
        // A coincident span would consume a marked interval. A branch
        // or a transverse crossing instead adds one verifiable junction.
        let cover = json!({"op":"line","start":[0,0,0],"end":[1,1,0]});
        assert!(ui_command(&h, &opened, cover).is_err());
        assert_eq!(save(&h, &opened).unwrap(), saved);
        let mut opened = opened;
        for (other, joint, degree, marks) in [
            (
                json!({"op":"line","start":[1,1,0],"end":[1,3,0]}),
                [1., 1., 0.],
                3,
                2,
            ),
            (
                json!({"op":"line","start":[0.5,-1,0],"end":[0.5,2,0]}),
                [0.5, 0.5, 0.],
                4,
                3,
            ),
        ] {
            let joined = ui_command(&h, &opened, other).unwrap();
            let mesh = graph(&h, &joined);
            // The surviving line or arc keeps its own placement. The
            // first point of the curve is the world origin in either order.
            let origin = g.points[g.edges[g.curved[0]][0]];
            let local = std::array::from_fn(|i| origin[i] + joint[i]);
            let vertex = mesh.points.iter().position(|p| *p == local).unwrap();
            assert_eq!(
                mesh.edges.iter().filter(|e| e.contains(&vertex)).count(),
                degree
            );
            assert_eq!(mesh.curved.len(), marks);
            assert!(
                mesh.curved
                    .windows(2)
                    .all(|w| mesh.edges[w[0]][1] == mesh.edges[w[1]][0])
            );
            let bytes = save(&h, &joined).unwrap();
            assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
            opened = ui_command(&h, &joined, json!({"op":"undo"})).unwrap();
            assert_eq!(save(&h, &opened).unwrap(), saved);
        }
        let c = ui_command(
            &h,
            &opened,
            json!({"op":"draw_curve","points":[[2,1,0],[3,1,0],[4,0,0]]}),
        )
        .unwrap();
        let next = graph(&h, &c);
        assert_eq!(
            (next.points.len(), next.edges.len(), next.curved.len()),
            (6, 5, 4)
        );
        assert_eq!(next.edges[..3], g.edges);
        assert_eq!(next.edges[3][0], g.edges[*g.curved.last().unwrap()][1]);
    }
}

#[test]
fn loose_curve_wire_four_rounds_keep_each_curve_and_later_definition() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let root = ui_command(&h, &new, rect(0., 0., 2., 2.)).unwrap();
    let owner = id(&root);
    let round = |edges: [usize; 2]| json!({"op":"round_corner","id":owner,"edges":edges,"distance":0.25,"segments":8});
    let first = ui_command(&h, &root, round([0, 1])).unwrap();
    let second = ui_command(&h, &first, round([1, 2])).unwrap();
    let other = ui_command(
        &h,
        &second,
        json!({"op":"draw_curve","points":[[5,0,0],[6,1,0],[7,0,0]]}),
    )
    .unwrap();
    let before = save(&h, &other).unwrap();
    let third = ui_command(&h, &other, round([2, 3])).unwrap();
    let three = save(&h, &third).unwrap();
    let undo = ui_command(&h, &third, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), before);
    let redo = ui_command(&h, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&h, &redo).unwrap(), three);
    h.close(&redo.session);
    let reopened = h
        .run(Job::Open {
            name: "rounds.fm".into(),
            bytes: three.clone(),
        })
        .unwrap();
    let fourth = ui_command(&h, &reopened, round([3, 0])).unwrap();
    let after = save(&h, &fourth).unwrap();
    let [old, mid, file] = [before, three, after.clone()]
        .map(|b| serde_json::from_slice::<Value>(&b).unwrap()["scene"].clone());
    let edges = |v: &Value| v["protos"][0]["edges"].as_array().unwrap().clone();
    assert_eq!(old["protos"][1], mid["protos"][1]);
    assert_eq!(old["protos"][1], file["protos"][1]);
    assert_eq!(&edges(&old)[4..], &edges(&file)[4..20]);
    assert_eq!(&edges(&mid)[4..], &edges(&file)[4..28]);
    let all = edges(&file);
    assert_eq!(all.len(), 36);
    let mut ids = std::collections::HashSet::new();
    ids.insert(file["protos"][1]["edges"][0]["curve"].as_u64().unwrap());
    for chain in all[4..].chunks_exact(8) {
        assert!(ids.insert(chain[0]["curve"].as_u64().unwrap()));
        assert!(chain.iter().all(|e| e["curve"] == chain[0]["curve"]));
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn loose_curve_wire_refuses_renumbering_and_bent_or_corrupted_paths() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let line = ui_command(
        &h,
        &new,
        json!({"op":"line","start":[-1,0,0],"end":[0,0,0]}),
    )
    .unwrap();
    let other = ui_command(
        &h,
        &line,
        json!({"op":"draw_curve","points":[[5,0,0],[6,1,0],[7,0,0]]}),
    )
    .unwrap();
    let before = save(&h, &other).unwrap();
    let arc = json!({"op":"draw_curve","points":[[0,0,0],[1,1,0],[2,0,0]]});
    assert!(ui_command(&h, &other, arc.clone()).is_err());
    assert_eq!(save(&h, &other).unwrap(), before);
    let line = ui_command(&h, &other, json!({"op":"undo"})).unwrap();
    let joined = ui_command(&h, &line, arc).unwrap();
    let before = save(&h, &joined).unwrap();
    for element in [
        json!({"kind":"vertex","index":1}),
        json!({"kind":"edge","index":1}),
    ] {
        assert!(
            ui_command(
                &h,
                &joined,
                json!({"op":"move_element","id":id(&joined),"element":element,"delta":[0.,0.25,0.]})
            )
            .is_err()
        );
        assert_eq!(save(&h, &joined).unwrap(), before);
    }
    let second = ui_command(
        &h,
        &joined,
        json!({"op":"draw_curve","points":[[2,0,0],[3,-1,0],[4,0,0]]}),
    )
    .unwrap();
    let saved = save(&h, &second).unwrap();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let edges = &file["scene"]["protos"][0]["edges"];
    assert_ne!(edges[1]["curve"], edges[3]["curve"]);
    for change in 0..4 {
        let mut broken = file.clone();
        let scene = &mut broken["scene"];
        match change {
            0 => scene["groups"][0]["ext"]["formo.mesh.v1"] = json!(1),
            1 => scene["protos"][0]["edges"][2]["curve"] = edges[3]["curve"].clone(),
            2 => scene["groups"][0]["ext"]["formo.topology.v1"] = json!([]),
            _ => scene["protos"][0]["edges"][1]["curve"] = json!(42),
        }
        assert!(Document::from_fm(&serde_json::to_vec(&broken).unwrap()).is_err());
    }
    let third = ui_command(
        &h,
        &second,
        json!({"op":"draw_curve","points":[[4,0,0],[5,1,0],[6,0,0]]}),
    )
    .unwrap();
    let three = save(&h, &third).unwrap();
    let reopened = Document::from_fm(&three).unwrap();
    assert_eq!(reopened.export_fm(), three);
    let rows: Value = serde_json::from_slice(&three).unwrap();
    let updated = rows["scene"]["protos"][0]["edges"].as_array().unwrap();
    assert_eq!(&updated[..5], edges.as_array().unwrap().as_slice());
    assert_eq!(updated[5]["curve"], updated[6]["curve"]);
    assert!(updated[5]["curve"].is_number());
    assert_ne!(updated[5]["curve"], edges[1]["curve"]);
    assert_ne!(updated[5]["curve"], edges[3]["curve"]);
    let restored = ui_command(&h, &third, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &restored).unwrap(), saved);
    let next = ui_command(
        &h,
        &restored,
        json!({"op":"line","start":[4,0,0],"end":[5,0,0]}),
    )
    .unwrap();
    assert_eq!(graph(&h, &next).curved, [1, 2, 3, 4]);
}

#[test]
fn loose_curve_contact_and_partial_copy_cannot_strip_a_curve_tag() {
    let h = Projects::default();
    let new = h.run(Job::New).unwrap();
    let pad = ui_command(&h, &new, rect(0., 0., 1., 1.)).unwrap();
    let saved = save(&h, &pad).unwrap();
    for stroke in [
        json!({"op":"draw_curve","points":[[1,1,0],[2,2,0],[3,2,0]]}),
        json!({"op":"circle","center":[2,0,0],"rim":[1,0,0],"normal":[0,0,1],"sides":12}),
    ] {
        assert!(ui_command(&h, &pad, stroke).is_err());
        assert_eq!(save(&h, &pad).unwrap(), saved);
    }
    let curve = ui_command(
        &h,
        &pad,
        json!({"op":"draw_curve","points":[[2,1,0],[2,2,0],[3,2,0]]}),
    )
    .unwrap();
    let before = save(&h, &curve).unwrap();
    assert!(
        ui_command(
            &h,
            &curve,
            json!({"op":"move","copy":true,"id":curve.selection[0],
        "delta":[0,2,0],"elements":[{"kind":"edge","index":0}]})
        )
        .is_err()
    );
    assert_eq!(save(&h, &curve).unwrap(), before);
    let undo = ui_command(&h, &curve, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&h, &undo).unwrap(), saved);
}
