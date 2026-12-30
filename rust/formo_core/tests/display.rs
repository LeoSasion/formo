// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::Reply;
use formo_core::model::{display::DrawingCache, Access, Document};
use serde_json::{json, Value};
use std::sync::Arc;

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let r =
        json!({"version":1,"base":doc.status().revision,"action":action,"unit":"mm","steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&r).unwrap())
}

#[test]
fn dimensions_project_relative_to_the_anchor_without_rounding_the_value() {
    let mut dim = formo_core::model::display::DimensionLine {
        anchors: [[100000., 1., 3.], [100000.0002, 5., 3.]],
        axis: Some("x".into()),
        offset: [0., 2., 0.],
        text: None,
        layer: None,
    };
    let (line, length) = dim.layout();
    assert!((length - 0.0002).abs() < 1e-10);
    assert_eq!(line[0], [100000., 3., 3.]);
    assert!((line[1][0] - 100000.0002).abs() < 1e-10);
    assert_eq!(line[1][1], 3.);
    dim.axis = None;
    assert!((dim.layout().1 - 4.000000005).abs() < 1e-10);
}

fn example(raw: &str) -> Document {
    let mut doc = Document::default();
    let mut recipe: formo_api::Request = serde_json::from_str(raw).unwrap();
    recipe.base = Some(doc.status().revision);
    let reply = doc.execute(Access::OWNER, recipe);
    assert!(reply.ok, "{:?}", reply.error);
    doc
}

#[test]
fn courtyard_draws_both_holes_without_adding_diagonal_edges() {
    let mut doc = example(include_str!("../../../examples/model/courtyard.json"));
    let mut cache = DrawingCache::default();
    let current = doc.status();
    let bytes = doc.export_fm();
    let draw = doc.drawing(&mut cache).unwrap();
    let def = &draw.definitions[0];
    assert_eq!(def.face_count(), 16);
    assert_eq!(def.edges().len(), 42);
    let mut area = 0.;
    for tri in def.triangles.iter().filter(|t| t.face == 1) {
        let [a, b, c] = tri.vertices.map(|i| def.points()[i]);
        assert!([a, b, c].iter().all(|p| p[2] == 0.25));
        let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(twice > 0.);
        area += twice / 2.;
    }
    assert_eq!(area, 37.);
    let original = def.triangles.clone();
    let id = draw.items[0].object.id.clone();
    let saved = draw.history;
    assert_eq!(doc.status(), current);
    assert_eq!(doc.export_fm(), bytes);
    assert!(
        run(
            &mut doc,
            "apply",
            json!([{"op":"translate","target":{"id":id},"delta":[1000,0,0]}])
        )
        .ok
    );
    let moved = doc.drawing(&mut cache).unwrap();
    assert_eq!(moved.items[0].world.origin, [2., -2., 3.]);
    assert!(Arc::ptr_eq(&original, &moved.definitions[0].triangles));
    assert_ne!(moved.history.state, saved.state);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.history_state().state, saved.state);
    assert!(doc.history_state().can_redo);
    assert_eq!(doc.export_fm(), bytes);
    let reopened = Document::from_fm(&bytes).unwrap();
    let fresh = reopened.drawing(&mut cache).unwrap();
    assert_eq!(fresh.items[0].object.id, id);
    assert!(!fresh.history.can_undo);
    assert_eq!(fresh.history.state, 0);
    assert!(!Arc::ptr_eq(&original, &fresh.definitions[0].triangles));
}

#[test]
fn compact_wires_share_only_local_geometry_across_independent_definitions() {
    use formo_core::model::display::DrawingLimits;

    let limits = DrawingLimits {
        placements: 6,
        triangles: 41,
        edges: 47,
    };
    let mut doc = Document::default();
    doc.bind_drawing(limits).unwrap();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Fixed"},
            {"op":"define_material","name":"Oak","rgb":[120,90,60]},
            {"op":"box","size":[1000,500,2000],"as":"post"},
            {"op":"box","size":[1000,500,2000],"origin":[4000,0,0],"as":"peer"},
            {"op":"rotate_z","target":{"ref":"peer"},"degrees":90},
            {"op":"paint","target":{"ref":"peer"},"material":"Oak"},
            {"op":"assign_layer","target":{"ref":"peer"},"layer":"Fixed"},
            {"op":"box","size":[1000,500,3000],"origin":[6000,0,0]},
            {"op":"rectangle","size":[1000,500]},
            {"op":"polygon","vertices":[[0,0],[1000,0],[0,500]]},
            {"op":"rectangle","size":[1000,500],"origin":[8000,0,0]},
            {"op":"add_dimension","target":{"ref":"post"},
                "binding":{"kind":"span","axis":"z"},"offset":[250,0,0]},
            {"op":"set_layer_state","name":"Fixed","locked":true}
        ]),
    );
    assert!(made.ok, "{:?}", made.error);
    let ids = &made.events[0].changes.created;
    let check = |doc: &Document, height: f64| {
        let drawing = doc.window_drawing().unwrap();
        let defs = &drawing.definitions;
        assert_eq!((drawing.items.len(), defs.len()), (6, 6));
        for (i, item) in drawing.items.iter().enumerate() {
            assert_eq!(item.definition, Some(i));
            assert_eq!(item.object.id, ids[i]);
            assert_eq!(defs[i].id, ids[i]);
        }
        let points = |i: usize| defs[i].points().as_ptr();
        let twin = if height == 2. { 1 } else { 2 };
        assert_eq!(points(0), points(twin));
        assert!(Arc::ptr_eq(&defs[0].triangles, &defs[twin].triangles));
        assert_ne!(points(1), points(2));
        assert_eq!(points(3), points(5));
        assert_eq!((defs[3].points().len(), defs[4].points().len()), (4, 3));
        let post = &drawing.items[0];
        let peer = &drawing.items[1];
        assert!(post.editable && !peer.editable);
        assert_eq!((post.material, peer.material), (None, Some("Oak")));
        let pick = defs[1].pick_source(&peer.world);
        assert_eq!(pick.local_box().1[1], [1., 0.5, 2.]);
        assert_eq!(
            pick.local_box().0.transform_point([1., 0., 0.]),
            [4., 1., 0.]
        );
        assert_eq!(post.bounds.unwrap()[1][2], height);
        assert_eq!(doc.dimension_bindings(0), Some([true; 2]));
        assert_eq!(drawing.dimensions[0].layout().1, height);
    };
    check(&doc, 2.);
    let before = doc.export_fm();
    let change = |i: usize| json!([{"op":"set_height","target":{"id":ids[i]},"height":3000}]);
    assert!(!run(&mut doc, "apply", change(1)).ok);
    assert_eq!(doc.export_fm(), before);
    let moved = run(&mut doc, "apply", change(0));
    assert!(moved.ok, "{:?}", moved.error);
    check(&doc, 3.);
    let after = doc.export_fm();
    assert!(run(&mut doc, "undo", json!([])).ok);
    check(&doc, 2.);
    assert_eq!(doc.export_fm(), before);
    assert!(run(&mut doc, "redo", json!([])).ok);
    check(&doc, 3.);
    assert_eq!(doc.export_fm(), after);
    let mut reopened = Document::from_fm(&after).unwrap();
    reopened.bind_drawing(limits).unwrap();
    check(&reopened, 3.);
    assert_eq!(reopened.export_fm(), after);
}

#[test]
fn drawing_cache_releases_an_old_surface_when_its_id_becomes_a_repeated_box() {
    let mut boxes = Document::default();
    let made = run(
        &mut boxes,
        "apply",
        json!([
            {"op":"box","size":[1200,500,800]},
            {"op":"box","size":[1200,500,800],"origin":[2500,0,0]}
        ]),
    );
    assert!(made.ok, "{:?}", made.error);
    let id = &made.events[0].changes.created[1];
    let mut other = Document::default();
    assert!(
        run(
            &mut other,
            "apply",
            json!([
                {"op":"polygon","vertices":[[0,0],[1200,0],[0,500]]}
            ])
        )
        .ok
    );
    let mut file: Value = serde_json::from_slice(&other.export_fm()).unwrap();
    file["scene"]["groups"][0]["uid"] = json!(id);
    let triangle = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();

    let mut cache = DrawingCache::default();
    let old = triangle.drawing(&mut cache).unwrap();
    assert_eq!(old.definitions[0].id, id);
    assert_eq!(old.definitions[0].triangles.len(), 1);
    let prior = Arc::downgrade(&old.definitions[0].triangles);
    drop(old);
    let current = boxes.drawing(&mut cache).unwrap();
    assert_eq!(current.definitions[1].id, id);
    assert_eq!(current.definitions[1].triangles.len(), 12);
    assert!(prior.upgrade().is_none());
    let restored = triangle.drawing(&mut cache).unwrap();
    assert_eq!(restored.definitions[0].points().len(), 3);
    assert_eq!(current.definitions[1].points().len(), 8);
}

#[test]
fn shared_columns_keep_one_local_definition_and_composed_frames() {
    let mut doc = example(include_str!("../../../examples/model/place-assembly.json"));
    let mut cache = DrawingCache::default();
    let draw = doc.drawing(&mut cache).unwrap();
    assert_eq!(draw.active_layer, "主体");
    assert_eq!(draw.definitions.len(), 1);
    assert_eq!(draw.items.len(), 7);
    assert_eq!(
        draw.items
            .iter()
            .filter(|i| i.definition == Some(0))
            .count(),
        4
    );
    let column = &draw.items[3];
    assert_eq!(column.world.origin, [-11., 20., 0.]);
    assert_eq!(column.depth, 2);
    assert_eq!(column.root, draw.items[1].object.id);
    let owner = draw.items[0].object.id.clone();
    let old = draw.definitions[0].triangles.clone();
    let original = doc.history_state();
    let result = run(
        &mut doc,
        "apply",
        json!([
            {"op":"mirror","target":{"id":owner},"axis":"x","at":0},
            {"op":"assign_layer","target":{"id":owner},"layer":"absent"}
        ]),
    );
    assert!(!result.ok);
    assert_eq!(doc.history_state(), original);
    assert!(!doc.drawing(&mut cache).unwrap().items[0].mirrored);
    let result = run(
        &mut doc,
        "apply",
        json!([{"op":"mirror","target":{"id":owner},"axis":"x","at":0}]),
    );
    assert!(result.ok, "{:?}", result.error);
    let changed = doc.drawing(&mut cache).unwrap();
    assert!(changed.items[0].mirrored);
    assert!(Arc::ptr_eq(&old, &changed.definitions[0].triangles));
    assert!(changed.items[3].mirrored);
}

#[test]
fn saved_dimensions_follow_the_native_project_without_mutating_it() {
    let doc = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    let original = doc.export_fm();
    let draw = doc.drawing(&mut DrawingCache::default()).unwrap();
    assert!(!draw.dimensions.is_empty());
    assert_eq!(doc.export_fm(), original);
}

#[test]
fn returning_to_a_failed_or_abandoned_branch_never_reuses_a_save_point() {
    let mut doc = Document::default();
    let empty = doc.history_state();
    let make = json!([{"op":"box","size":[1000,2000,3000]}]);
    assert!(run(&mut doc, "apply", make.clone()).ok);
    let first = doc.history_state().state;
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.history_state().state, empty.state);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.history_state().state, first);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert!(run(&mut doc, "apply", make).ok);
    assert_ne!(doc.history_state().state, first);
    assert!(!doc.history_state().can_redo);
}

#[test]
fn containers_show_local_surfaces_as_well_as_nested_columns() {
    let mut file: Value =
        serde_json::from_str(include_str!("../../../examples/model/assembly.fm")).unwrap();
    let protos = &mut file["scene"]["protos"];
    protos[1] = protos[2].clone();
    let doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let draw = doc.drawing(&mut DrawingCache::default()).unwrap();
    assert_eq!(draw.definitions.len(), 2);
    let layers: Vec<_> = draw.items.iter().filter(|i| i.depth == 1).collect();
    assert_eq!(layers.len(), 2);
    assert!(layers
        .iter()
        .all(|i| i.component && i.definition.is_some() && i.bounds.is_some()));
    assert_eq!(layers[0].definition, layers[1].definition);
    assert!(draw.items[0].definition.is_none());
    assert!(draw.items.iter().all(|i| i.root == draw.items[0].object.id));
    let n: usize = draw
        .items
        .iter()
        .filter(|i| i.visible)
        .filter_map(|i| i.definition)
        .map(|i| draw.definitions[i].triangles.len())
        .sum();
    assert_eq!(n, 84);
}

#[test]
fn a_failed_display_admission_preserves_the_redo_branch_and_publishes_nothing() {
    use formo_core::model::display::DrawingLimits;
    for limits in [
        DrawingLimits {
            placements: 1,
            triangles: 24,
            edges: 24,
        },
        DrawingLimits {
            placements: 2,
            triangles: 12,
            edges: 24,
        },
        DrawingLimits {
            placements: 2,
            triangles: 24,
            edges: 12,
        },
    ] {
        let mut doc = Document::default();
        doc.bind_drawing(limits).unwrap();
        let make = run(
            &mut doc,
            "apply",
            json!([
                {"op":"box","size":[1000,2000,3000],"as":"post"},
                {"op":"make_component","target":{"ref":"post"}}
            ]),
        );
        assert!(make.ok, "{:?}", make.error);
        let id = make.events[0].changes.created[0].clone();
        assert!(
            run(
                &mut doc,
                "apply",
                json!([{"op":"rename","target":{"id":id},"name":"after"}])
            )
            .ok
        );
        assert!(run(&mut doc, "undo", json!([])).ok);
        let (before, state, bytes) = (doc.status(), doc.history_state(), doc.export_fm());
        let steps = json!([
            {"op":"define_layer","name":"temporary"},
            {"op":"activate_layer","name":"temporary"},
            {"op":"define_material","name":"ink","rgb":[1,2,3]},
            {"op":"translate","target":{"id":id},"delta":[1000,0,0]},
            {"op":"instance","target":{"id":id},"origin":[5000,0,0]}
        ]);
        let fail = run(&mut doc, "apply", steps.clone());
        assert!(!fail.ok && fail.events.is_empty() && fail.results.is_empty());
        assert_eq!(fail.error.unwrap().code, "display_limit");
        assert_eq!(
            (doc.status(), doc.history_state(), doc.export_fm()),
            (before, state, bytes.clone())
        );
        assert_eq!(doc.window_drawing().unwrap().items.len(), 1);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.window_drawing().unwrap().items[0].object.name, "after");
        let mut large = Document::from_fm(&bytes).unwrap();
        assert!(run(&mut large, "apply", steps).ok);
        let mut opened = Document::from_fm(&large.export_fm()).unwrap();
        assert_eq!(
            opened.bind_drawing(limits).unwrap_err().code,
            "display_limit"
        );
        assert!(opened.window_drawing().is_err());
    }
}

#[test]
fn a_desktop_save_overrides_only_the_view_and_is_checked_on_reopen() {
    let camera = json!({
        "target":[1.100000000123,2.,3.],"distance":10.432100001,"yaw":0.23,
        "pitch":0.7,"fov_deg":62.21230001,"perspective":true,"two_point":true,
        "lens":{"shift_x":0.000000000037,"frame_aspect":1.5,"sensor":[36.,24.]}
    });
    let panes = json!({"layout":"two","columns":0.42,"rows":[0.5,0.25],
        "panes":[{"camera":camera,"locked":false},{"camera":camera,"locked":true},null,null]});
    for doc in [
        Document::default(),
        example(include_str!("../../../examples/model/courtyard.json")),
        Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap(),
    ] {
        let original = doc.export_fm();
        let initial = doc.status();
        let state = doc.history_state();
        let view = serde_json::from_value(json!({"camera":camera,"views":panes})).unwrap();
        let mut bytes = Vec::new();
        doc.write_fm_with_view(&mut bytes, &view).unwrap();
        let opened = Document::from_fm(&bytes).unwrap();
        let saved = serde_json::to_value(opened.file_view()).unwrap();
        assert_eq!(saved["camera"], camera);
        assert_eq!(saved["views"], panes);
        assert_eq!(opened.export_fm(), bytes);
        assert_eq!(doc.export_fm(), original);
        assert_eq!((doc.status(), doc.history_state()), (initial, state));
        let mut corrupted = saved;
        corrupted["views"]["panes"][1]["camera"]["distance"] = json!(0.);
        let invalid = serde_json::from_value(corrupted).unwrap();
        let mut sink = Vec::new();
        assert!(doc.write_fm_with_view(&mut sink, &invalid).is_err() && sink.is_empty());
    }
}

#[test]
fn a_valid_outer_extent_does_not_guarantee_drawable_interior_vertices() {
    use formo_core::model::display::DrawingLimits;
    let limits = DrawingLimits {
        placements: 8,
        triangles: 48,
        edges: 48,
    };
    let mut doc = Document::default();
    doc.bind_drawing(limits).unwrap();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"linework","as":"grid","points":[[0,0,0],[100,0,0],[8000,0,0]]},
            {"op":"make_component","target":{"ref":"grid"}}
        ]),
    );
    assert!(made.ok, "{:?}", made.error);
    let id = &made.events[0].changes.created[0];
    let original = doc.export_fm();
    let before = (doc.status(), doc.history_state());
    for mm in [500_000_000_i64, 4_000_000_000, -500_000_000] {
        let instances = json!([
            {"op":"duplicate","target":{"id":id},"as":"peer"},
            {"op":"translate","target":{"ref":"peer"},"delta":[mm,0,0]}
        ]);
        let mut independent = Document::from_fm(&original).unwrap();
        assert!(run(&mut independent, "apply", instances.clone()).ok);
        let saved = independent.export_fm();
        let mut imported = Document::from_fm(&saved).unwrap();
        let mut cache = DrawingCache::default();
        let data = imported.drawing(&mut cache).unwrap();
        let placement = &data.items[1];
        let points = data.definitions[placement.definition.unwrap()].points();
        assert_eq!(points.len(), 3);
        let x = |i: usize| (placement.world.origin[0] + points[i][0]) as f32;
        assert_eq!(x(2) - x(0), 8.);
        assert!((x(1) - x(0) - 0.1).abs() > 0.00005);
        assert_eq!(
            imported.bind_drawing(limits).unwrap_err().code,
            "display_precision"
        );
        assert_eq!(imported.export_fm(), saved);
        let nested = json!([{"op":"place_assembly","name":"floor","origin":[0,mm,0],
            "children":[{"op":"instance","target":{"id":id}}],"as":"unit"},
            {"op":"rotate","target":{"ref":"unit"},"axis":"z","degrees":90}]);
        for recipe in [instances, nested] {
            for action in ["validate", "preview", "apply"] {
                let rejected = run(&mut doc, action, recipe.clone());
                assert_eq!(
                    rejected.error.as_ref().map(|f| f.code.as_str()),
                    Some("display_precision"),
                    "{mm} {action} {rejected:?}"
                );
                assert!(rejected.events.is_empty());
                assert_eq!(doc.export_fm(), original);
                assert_eq!((doc.status(), doc.history_state()), before);
            }
        }
    }
    let nearby = json!([{"op":"instance","target":{"id":id},"origin":[24000,1000,0]}]);
    for action in ["validate", "preview", "apply"] {
        let ok = run(&mut doc, action, nearby.clone());
        assert!(ok.ok, "{action} {ok:?}");
    }
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.window_drawing().unwrap().items.len(), 2);
}

#[test]
fn desktop_checks_the_unrounded_chain_of_assembly_origins() {
    use formo_core::model::display::DrawingLimits;
    let limits = DrawingLimits {
        placements: 12,
        triangles: 72,
        edges: 72,
    };
    let mut doc = Document::default();
    doc.bind_drawing(limits).unwrap();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1000,1000,1000],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}}
        ]),
    );
    assert!(made.ok, "{made:?}");
    let id = &made.events[0].changes.created[0];
    let pair = |mm: i64, turn: bool| {
        let mut steps = json!([{"op":"place_assembly","as":"pair","name":"pair","origin":[mm,0,0],
            "children":[
                {"op":"instance","target":{"id":id},"origin":[100,0,0]},
                {"op":"instance","target":{"id":id},"origin":[105,0,0]}]}]);
        if turn {
            steps.as_array_mut().unwrap().push(json!({"op":"rotate","target":{"ref":"pair"},"pivot":[0,0,0],"axis":"z","degrees":90}));
        }
        steps
    };
    let original = doc.export_fm();
    let initial = (doc.status(), doc.history_state());
    for rotated in [false, true] {
        let far = pair(500_000_000, rotated);
        // The headless document retains two distinct local translations.
        // Composing stored poses one level at a time loses the 5 mm gap.
        let mut raw = Document::from_fm(&original).unwrap();
        let result = run(&mut raw, "apply", far.clone());
        assert!(result.ok, "{result:?}");
        let saved = raw.export_fm();
        let mut opened = Document::from_fm(&saved).unwrap();
        let drawing = opened.drawing(&mut DrawingCache::default()).unwrap();
        let a = &drawing.items[2];
        let b = &drawing.items[3];
        assert_ne!(a.object.translation, b.object.translation);
        assert_eq!(a.world.origin, b.world.origin);
        assert_eq!(
            opened.bind_drawing(limits).unwrap_err().code,
            "display_precision"
        );
        assert_eq!(opened.export_fm(), saved);
        for action in ["validate", "preview", "apply"] {
            let trial = run(&mut doc, action, far.clone());
            assert_eq!(
                trial.error.as_ref().map(|e| e.code.as_str()),
                Some("display_precision"),
                "{action}: {trial:?}"
            );
            assert!(trial.events.is_empty());
            assert_eq!(doc.export_fm(), original);
            assert_eq!((doc.status(), doc.history_state()), initial);
        }
    }
    let near = pair(20_000, true);
    let accepted = run(&mut doc, "apply", near);
    assert!(accepted.ok, "{accepted:?}");
    let placed = doc.export_fm();
    let drawing = doc.window_drawing().unwrap();
    assert_ne!(drawing.items[2].world.origin, drawing.items[3].world.origin);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), placed);
    let mut reopened = Document::from_fm(&placed).unwrap();
    reopened.bind_drawing(limits).unwrap();
    assert_eq!(reopened.export_fm(), placed);
}
