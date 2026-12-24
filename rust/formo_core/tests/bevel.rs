// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{display::DrawingCache, Access, Document};
use serde_json::{json, Value};
fn run(d: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let req =
        json!({"version":1,"action":action,"base":d.status().revision,"steps":steps,"unit":"mm"});
    d.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap())
}
fn ok(d: &mut Document, action: &str, steps: Value) -> Value {
    let r = run(d, action, steps);
    assert!(r.ok, "{:?}", r.error);
    json!(r)
}
fn create(d: &mut Document) -> Value {
    create_with_wire(d, None)
}
fn create_with_wire(d: &mut Document, wire: Option<[[i64; 3]; 2]>) -> Value {
    let mut mesh = json!({
    "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,1000],[1000,0,1000],[1000,1000,1000],[0,1000,1000]],
    "edges":[[0,1],[1,2],[2,3],[3,0],[0,4],[1,5],[2,6],[3,7],[4,5],[5,6],[6,7],[7,4]],
    "faces":[[[0,3,2,1]],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]]]
    });
    if let Some(ends) = wire {
        mesh["points"]
            .as_array_mut()
            .unwrap()
            .extend(ends.into_iter().map(|p| json!(p)));
        mesh["edges"].as_array_mut().unwrap().push(json!([8, 9]));
    }
    let made = ok(d, "apply", json!([{"op":"build_mesh","mesh":mesh}]));
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let read = ok(d, "query", json!([{"op":"read_meshes","targets":[target]}]));
    json!({"op":"edit_topology","target":target,"expected":read["results"][0]["instances"][0]["handle"]})
}
fn bevel(base: &Value, kind: &str, items: &[usize], segments: usize) -> Value {
    let mut b = base.clone();
    let elements = items
        .iter()
        .map(|i| json!({"kind":kind,"index":i}))
        .collect::<Vec<_>>();
    b["edit"] =
        json!({"kind":"bevel","elements":elements,"options":{"size":100,"segments":segments}});
    b
}
#[test]
fn round_corner_uses_setback_on_a_vertical_triangle_in_either_order() {
    for reverse in [false, true] {
        let mut d = Document::default();
        let mesh = json!({
            "points":[[0,0,0],[2000,0,0],[1000,0,1732.0508075688772]],
            "edges":[[0,1],[1,2],[2,0]],
            "faces":[[[0,1,2]]]
        });
        let made = ok(&mut d, "apply", json!([{"op":"build_mesh","mesh":mesh}]));
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let read = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let expected = &read["results"][0]["instances"][0]["handle"];
        let edges = if reverse { [2, 0] } else { [0, 2] };
        let step = json!({"op":"edit_topology","target":target,"expected":expected,
            "edit":{"kind":"round_corner","edges":edges,"distance":600,"segments":10}});
        let before = d.export_fm();
        ok(&mut d, "preview", json!([step]));
        assert_eq!(d.export_fm(), before);
        let result = ok(&mut d, "apply", json!([step]));
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        assert!(!run(&mut d, "apply", json!([step])).ok);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        let reopened = Document::from_fm(&after).unwrap();
        let mut cache = DrawingCache::default();
        let view = reopened.drawing(&mut cache).unwrap();
        let item = &view.definitions[0];
        let source = item.pick_source(&view.items[0].world);
        let corners = source.rounded_arc_corners(0);
        assert_eq!(corners.len(), 1);
        assert_eq!(corners[0].edges, [0, 2]);
        let target = corners[0].equal_leg([1., 0., 0.]).unwrap();
        assert!((target[0] - 0.5).abs() < 1e-6 && (target[2] - 3_f64.sqrt() / 2.).abs() < 1e-6);
        let (_, r) = corners[0].sample(1., 12).unwrap();
        assert!((r - 1. / 3_f64.sqrt()).abs() < 1e-6);
        assert_eq!(item.edges().len(), 13);
        let radius = 0.6 / 3_f64.sqrt();
        let mut samples = 0;
        for &[x, y, z] in item.points() {
            if x < 0.7 {
                assert_eq!(y, 0.);
                assert!(((f64::from(x) - 0.6).hypot(f64::from(z) - radius) - radius).abs() < 1e-6);
                samples += 1;
            }
        }
        assert_eq!(samples, 11);
    }
}

#[test]
fn round_corner_survey_recovers_a_small_arc_at_building_scale() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","size":[12000,9000]}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let read = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let expected = &read["results"][0]["instances"][0]["handle"];
    ok(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":target,"expected":expected,
        "edit":{"kind":"round_corner","edges":[1,2],"distance":200,"segments":12}}]),
    );
    let reopened = Document::from_fm(&doc.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let view = reopened.drawing(&mut cache).unwrap();
    let source = view.definitions[0].pick_source(&view.items[0].world);
    assert!(source.rounded_arc_corners(0).is_empty());
    let corners = source.rounded_arc_corners(2);
    assert_eq!(corners.len(), 1);
    assert_eq!(corners[0].equal_leg([11., 9., 0.]), Some([12., 8., 0.]));
    assert!(corners[0].equal_leg([11.9, 9., 0.]).is_none());
    assert!(corners[0].sample(0.15, 8).is_none());
    assert!(corners[0].sample(0.5, 8).is_some());
}

#[test]
fn round_corner_refuses_third_spoke_overrun_and_loss_of_a_dimension() {
    for solid in [false, true] {
        let mut d = Document::default();
        let mut step = if solid {
            create(&mut d)
        } else {
            let made = ok(
                &mut d,
                "apply",
                json!([{"op":"rectangle","size":[1000,1000]}]),
            );
            let target = json!({"id":made["events"][0]["changes"]["created"][0]});
            let read = ok(
                &mut d,
                "query",
                json!([{"op":"read_meshes","targets":[target]}]),
            );
            json!({"op":"edit_topology","target":target,"expected":read["results"][0]["instances"][0]["handle"]})
        };
        step["edit"] = json!({"kind":"round_corner","edges":[0,1],"distance":100,"segments":8});
        if !solid {
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":step["target"],
                "binding":{"kind":"vertices","expected":step["expected"],"vertices":[0,1]},"offset":[0,0,200]}]),
            );
        }
        let before = d.export_fm();
        for (edges, dist, n) in [
            ([0, 1], 100, 8),
            ([2, 3], 1000, 8),
            ([2, 3], 100, 721),
            ([2, 2], 100, 8),
        ] {
            step["edit"] =
                json!({"kind":"round_corner","edges":edges,"distance":dist,"segments":n});
            let r = run(&mut d, "apply", json!([step]));
            assert!(!r.ok && r.events.is_empty() && r.results.is_empty());
            assert_eq!(before, d.export_fm());
        }
        if !solid {
            step["edit"] = json!({"kind":"round_corner","edges":[2,3],"distance":100,"segments":8});
            ok(&mut d, "apply", json!([step]));
            let reopened = Document::from_fm(&d.export_fm()).unwrap();
            let mut cache = DrawingCache::default();
            let view = reopened.drawing(&mut cache).unwrap();
            assert_eq!(view.dimensions[0].anchors, [[0., 0., 0.], [1., 0., 0.]]);
        }
    }
}

#[test]
fn fillet_chain_corner_and_vertex_are_one_reversible_solid_edit() {
    for (kind, ids, n, faces) in [
        ("edge", vec![0], 1, 7),
        ("edge", vec![0], 4, 10),
        ("edge", vec![0, 1], 4, 14),
        ("edge", vec![0, 1, 2, 3], 4, 22),
        ("edge", vec![0, 3, 4], 3, 24),
        ("edge", (0..12).collect(), 3, 114),
        ("edge", (0..12).collect(), 8, 614),
        ("vertex", vec![0], 1, 7),
        ("vertex", vec![0, 2], 3, 24),
    ] {
        let mut d = Document::default();
        let base = create(&mut d);
        let step = bevel(&base, kind, &ids, n);
        let before = d.export_fm();
        ok(&mut d, "preview", json!([step]));
        assert_eq!(before, d.export_fm());
        let result = ok(&mut d, "apply", json!([step]));
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        assert!(!run(&mut d, "apply", json!([step])).ok);
        ok(&mut d, "undo", json!([]));
        assert_eq!(before, d.export_fm());
        ok(&mut d, "redo", json!([]));
        assert_eq!(after, d.export_fm());
        let d = Document::from_fm(&after).unwrap();
        let mut cache = DrawingCache::default();
        let view = d.drawing(&mut cache).unwrap();
        let mesh = &view.definitions[0];
        assert_eq!(mesh.face_count(), faces, "{kind} {ids:?}");
        assert_eq!(mesh.points().len() + faces, mesh.edges().len() + 2);
    }
}
#[test]
fn bevel_measures_profiles_and_changing_the_edge_order() {
    for (measure, size) in [
        ("radius", 100.),
        ("offset", 100.),
        ("width", 100. * 2_f64.sqrt()),
        ("depth", 100. / 2_f64.sqrt()),
    ] {
        let mut d = Document::default();
        let base = create(&mut d);
        let mut step = bevel(&base, "edge", &[0], 1);
        step["edit"]["options"]["measure"] = json!(measure);
        step["edit"]["options"]["size"] = json!(size);
        ok(&mut d, "apply", json!([step]));
        let mut cache = DrawingCache::default();
        let view = d.drawing(&mut cache).unwrap();
        let points = view.definitions[0].points();
        for pos in [[0., 0.1, 0.], [1., 0., 0.1]] {
            assert!(points
                .iter()
                .any(|p| p.iter().zip(pos).all(|(&x, y)| (x - y).abs() < 1e-6)));
        }
    }
    for shape in [
        json!("steps"),
        json!("supports"),
        json!("cornice"),
        json!("crown"),
        json!([[1, 0, false], [0.6, 0.6, true], [0, 1, false]]),
    ] {
        let mut d = Document::default();
        let base = create(&mut d);
        let mut step = bevel(&base, "edge", &[0], 8);
        step["edit"]["options"]["shape"] = shape.clone();
        let result = run(&mut d, "apply", json!([step]));
        assert!(result.ok, "{shape} {:?}", result.error);
        Document::from_fm(&d.export_fm()).unwrap();
    }
    for cut in [true, false] {
        let mut d = Document::default();
        let base = create(&mut d);
        let mut step = bevel(&base, "edge", &[4, 0, 3], 8);
        step["edit"]["options"]["cut"] = json!(cut);
        ok(&mut d, "apply", json!([step]));
        Document::from_fm(&d.export_fm()).unwrap();
    }
}

#[test]
fn beveled_sloped_prism_preserves_labels_and_refuses_locked_or_painted_edges() {
    for lock_edge in [true, false] {
        let mut d = Document::default();
        let painted = (0..5)
            .map(|face| json!({"face":face,"layer":"Finish","material":"A","back_material":"B"}))
            .collect::<Vec<_>>();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_material","name":"A","rgb":[120,0,0]},
                {"op":"define_material","name":"B","rgb":[0,0,255]},
                {"op":"define_layer","name":"Finish"},
                {"op":"build_mesh","attributes":{"faces":painted,"edges":[{"edge":if lock_edge{0}else{1},"material":"B"}]},
                 "mesh":{"points":[[0,0,0],[2000,0,0],[500,1000,0],[0,0,2000],[2000,0,2000],[500,1000,2000]],
                 "edges":[[3,0],[5,2],[4,1]],"faces":[[[0,2,1]],[[3,4,5]],[[0,1,4,3]],[[1,2,5,4]],[[2,0,3,5]]]}}
            ]),
        );
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let read = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let step = bevel(
            &json!({"op":"edit_topology","target":target,"expected":read["results"][0]["instances"][0]["handle"]}),
            "edge",
            &[0],
            4,
        );
        ok(
            &mut d,
            "apply",
            json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
        );
        let before = d.export_fm();
        assert_eq!(
            run(&mut d, "apply", json!([step])).error.unwrap().code,
            "layer"
        );
        assert_eq!(before, d.export_fm());
        ok(&mut d, "undo", json!([]));
        if lock_edge {
            let before = d.export_fm();
            assert!(!run(&mut d, "apply", json!([step])).ok);
            assert_eq!(d.export_fm(), before);
            continue;
        }
        ok(&mut d, "apply", json!([step]));
        let d = Document::from_fm(&d.export_fm()).unwrap();
        let mut cache = DrawingCache::default();
        let view = d.drawing(&mut cache).unwrap();
        let mesh = &view.definitions[0];
        let attrs = mesh.attributes.unwrap();
        assert_eq!(attrs.faces.len(), 9);
        for face in &attrs.faces {
            assert_eq!(face.material.as_deref(), Some("A"));
            assert_eq!(face.back_material.as_deref(), Some("B"));
            assert_eq!(face.layer.as_deref(), Some("Finish"));
        }
        assert_eq!(attrs.edges[0].edge, 0);
        assert_eq!(attrs.edges[0].material.as_deref(), Some("B"));
        let t = 0.1 / (0.5 * 2_f64.atan()).tan();
        assert!(mesh
            .points()
            .iter()
            .any(|p| (p[0] - t).abs() < 1e-6 && p[1] == 0.));
    }
}
#[test]
fn bevel_keeps_wires_out_of_the_entire_cut() {
    for (y, clear) in [(10, false), (300, true)] {
        let mut d = Document::default();
        let base = create_with_wire(&mut d, Some([[100, y, 10], [900, y, 10]]));
        let before = d.export_fm();
        let reply = run(&mut d, "apply", json!([bevel(&base, "edge", &[0], 1)]));
        assert_eq!(reply.ok, clear, "{y} {:?}", reply.error);
        if !clear {
            assert_eq!(before, d.export_fm());
            assert!(reply.events.is_empty());
        }
    }
}
#[test]
fn bevel_rejects_overrun_duplicate_or_lost_anchor_without_editing() {
    let mut d = Document::default();
    let base = create(&mut d);
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":base["target"],"binding":{"kind":"vertices","expected":base["expected"],"vertices":[0,1]},"offset":[0,0,200]}]),
    );
    for (ids, size) in [
        (vec![0], 100),
        (vec![8], 1001),
        (vec![8, 10], 510),
        (vec![8, 8], 100),
        (vec![12], 100),
    ] {
        let mut b = bevel(&base, "edge", &ids, 4);
        b["edit"]["options"]["size"] = json!(size);
        let before = d.export_fm();
        let r = run(&mut d, "apply", json!([b]));
        assert!(
            !r.ok && r.events.is_empty() && r.results.is_empty(),
            "{ids:?}"
        );
        assert_ne!(r.error.unwrap().code, "invalid_request");
        assert_eq!(before, d.export_fm());
    }
    ok(&mut d, "apply", json!([bevel(&base, "edge", &[8], 3)]));
    let d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let view = d.drawing(&mut cache).unwrap();
    assert_eq!(view.dimensions[0].anchors, [[0., 0., 0.], [1., 0., 0.]]);
}
