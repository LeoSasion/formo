// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{display::DrawingCache, Access, Document};
use serde_json::{json, Value};

fn run(d: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let req =
        json!({"version":1,"action":action,"steps":steps,"base":d.status().revision,"unit":"mm"});
    d.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap())
}
fn ok(d: &mut Document, action: &str, steps: Value) -> Value {
    let r = run(d, action, steps);
    assert!(r.ok, "{:?}", r.error);
    json!(r)
}
fn scale(root: &Value, factors: [f64; 3]) -> Value {
    json!({"op":"scale_exact","target":{"id":root},"factors":factors})
}
fn group(d: &mut Document, ids: &Value) -> Value {
    let r = ok(
        d,
        "apply",
        json!([{"op":"group_objects","ids":ids,"name":"Frame"}]),
    );
    r["events"][0]["changes"]["created"][0].clone()
}
fn refuse(d: &mut Document, step: &Value, code: &str) {
    let before = d.export_fm();
    let status = d.status();
    let r = run(d, "apply", json!([step]));
    assert!(!r.ok && r.events.is_empty() && r.results.is_empty());
    assert_eq!(r.error.unwrap().code, code);
    assert_eq!(d.export_fm(), before);
    assert_eq!(status, d.status());
}
#[test]
fn group_scale_is_absolute_across_history_and_reopen_and_keeps_anchors() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"a"},
            {"op":"rectangle","size":[1000,1000],"origin":[3000,0,0]},
            {"op":"add_dimension","target":{"ref":"a"},"binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    let root = group(&mut d, ids);
    let first = scale(&root, [2., 2., 1.]);
    let before = d.export_fm();
    ok(&mut d, "preview", json!([first]));
    assert_eq!(d.export_fm(), before);
    let changed = ok(&mut d, "apply", json!([first]));
    assert_eq!(changed["events"].as_array().unwrap().len(), 1);
    assert_eq!(changed["events"][0]["changes"]["updated"], json!([root]));
    let check = |d: &Document, x: f64| {
        let mut cache = DrawingCache::default();
        let scene = d.drawing(&mut cache).unwrap();
        assert_eq!(scene.items.len(), 3);
        assert_eq!(scene.items[1].object.id, ids[0]);
        assert_eq!(scene.items[2].object.id, ids[1]);
        assert_eq!(
            scene.items[1].world.origin,
            [2. - 2. * x, 0.5 - 0.5 * x, 0.]
        );
        assert_eq!(scene.items[2].world.origin, [2. + x, 0.5 - 0.5 * x, 0.]);
        let [a, b] = scene.dimensions[0].anchors;
        assert_eq!((a[0] - b[0]).abs(), x);
    };
    check(&d, 2.);
    refuse(&mut d, &first, "unchanged");
    let after = d.export_fm();
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
    let mut d = Document::from_fm(&after).unwrap();
    ok(&mut d, "apply", json!([scale(&root, [3., 3., 1.])]));
    check(&d, 3.);
    ok(&mut d, "apply", json!([scale(&root, [1.; 3])]));
    check(&d, 1.);
    ok(&mut d, "undo", json!([]));
    check(&d, 3.);
}
#[test]
fn nested_group_scale_checks_painted_faces_and_layer_before_any_write() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"Finish"},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],"faces":[[[0,1,2,3]]]},
             "attributes":{"faces":[{"face":0,"layer":"Finish","material":"A","back_material":"B"}]}}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    let id = &ids[0];
    let root = group(&mut d, ids);
    let read = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[{"root_id":root,"path":[id]}]}]),
    );
    let expected = &read["results"][0]["instances"][0]["handle"];
    let mut elements = vec![json!({"kind":"face","index":0})];
    elements.extend((0..4).map(|i| json!({"kind":"edge","index":i})));
    ok(
        &mut d,
        "apply",
        json!([{"op":"group_members","name":"Inner","path":[root],
        "selections":[{"id":id,"expected":expected,"elements":elements}]}]),
    );
    let mut step = scale(&root, [3., 2., 1.]);
    step["pivot"] = json!([2000, 0, 0]);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
    );
    refuse(&mut d, &step, "layer");
    ok(&mut d, "undo", json!([]));
    ok(&mut d, "apply", json!([step]));
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let scene = d.drawing(&mut cache).unwrap();
    assert_eq!(scene.items[2].world.origin, [-4., 0., 0.]);
    let face = &scene.definitions[scene.items[2].definition.unwrap()]
        .attributes
        .unwrap()
        .faces[0];
    assert_eq!(face.material.as_deref(), Some("A"));
    assert_eq!(face.back_material.as_deref(), Some("B"));
    assert_eq!(face.layer.as_deref(), Some("Finish"));
    step["factors"] = json!([1, 1, 1]);
    ok(&mut d, "apply", json!([step]));
    assert_eq!(
        d.drawing(&mut cache).unwrap().items[2].world.origin,
        [0.; 3]
    );
}
#[test]
fn a_component_uses_its_own_origin_and_never_resizes_a_peer() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"one","origin":[1000,1000,0],"size":[2000,1000]},
            {"op":"make_component","target":{"ref":"one"}},
            {"op":"instance","target":{"ref":"one"},"origin":[6000,1000,0],"as":"two"},
            {"op":"rotate","target":{"ref":"two"},"degrees":90,"axis":"z"}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    refuse(&mut d, &scale(&ids[1], [0.00001, 1., 1.]), "precision");
    let step = scale(&ids[1], [2., 3., 1.]);
    let saved = d.export_fm();
    ok(&mut d, "preview", json!([step]));
    assert_eq!(d.export_fm(), saved);
    let event = ok(&mut d, "apply", json!([step]));
    assert_eq!(event["events"].as_array().unwrap().len(), 1);
    assert_eq!(event["events"][0]["changes"]["updated"], json!([ids[1]]));
    let joined = d.export_fm();
    let fm: Value = serde_json::from_slice(&joined).unwrap();
    assert_eq!(fm["igz_format"], 24);
    let mut styled = Document::from_fm(&joined).unwrap();
    ok(
        &mut styled,
        "apply",
        json!([{"op":"set_layer_hatch","name":"Layer 0","hatch":{
            "pattern":"wood_boards","on_paper":false,"cross":true
        }}]),
    );
    let packed = styled.export_fm();
    let options: Value = serde_json::from_slice(&packed).unwrap();
    assert_eq!(options["igz_format"], 25);
    for key in ["protos","groups"] {
        assert_eq!(options["scene"][key], fm["scene"][key]);
    }
    assert_eq!(Document::from_fm(&packed).unwrap().export_fm(), packed);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), joined);
    ok(&mut styled, "redo", json!([]));
    assert_eq!(styled.export_fm(), packed);
    ok(&mut styled, "apply", json!([{"op":"import_pat","text":"*Rows\n0,0,0,0,2"}]));
    let with_pat = styled.export_fm();
    let library: Value = serde_json::from_slice(&with_pat).unwrap();
    assert_eq!(library["igz_format"], 26);
    for key in ["protos", "groups", "layers"] {
        assert_eq!(library["scene"][key], options["scene"][key]);
    }
    assert_eq!(Document::from_fm(&with_pat).unwrap().export_fm(), with_pat);
    ok(&mut styled, "apply", json!([{"op":"set_layer_linetype","name":"Layer 0","linetype":"dashdot"}]));
    let with_lines = styled.export_fm();
    let mut expected = library;
    expected["igz_format"] = json!(27);
    expected["scene"]["layers"][0]["linetype"] = json!("dashdot");
    assert_eq!(
        serde_json::from_slice::<Value>(&with_lines).unwrap(),
        expected
    );
    assert_eq!(
        Document::from_fm(&with_lines).unwrap().export_fm(),
        with_lines
    );
    ok(
        &mut styled,
        "apply",
        json!([{"op":"define_lin","name":"Detail","pieces":[3.,-1.,0.,-1.]},
        {"op":"set_layer_lin","name":"Layer 0","lin":"Detail"}]),
    );
    let with_lin = styled.export_fm();
    expected["igz_format"] = json!(28);
    expected["scene"]["layers"][0]["linetype"] = json!("lin:Detail");
    expected["scene"]["line_types"] =
        json!({"Detail":{"label":"Detail","pattern":[3.,-1.,0.,-1.]}});
    assert_eq!(
        serde_json::from_slice::<Value>(&with_lin).unwrap(),
        expected
    );
    assert_eq!(Document::from_fm(&with_lin).unwrap().export_fm(), with_lin);
    ok(&mut styled, "apply", json!([{"op":"set_line_type_color","name":"Layer 0","rgb":[0.125,0.25,0.5]}]));
    expected["igz_format"] = json!(29);
    expected["scene"]["line_types"]["Detail"]["color"] = json!([0.125,0.25,0.5]);
    let ink = styled.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&ink).unwrap(), expected);
    assert_eq!(Document::from_fm(&ink).unwrap().export_fm(), ink);
    ok(
        &mut styled,
        "apply",
        json!([{"op":"define_lin","name":"Detail","pieces":[6.,-8.],
        "lettering":{"text":"GAS","size":2.5,"at":1}}]),
    );
    let words = styled.export_fm();
    expected["igz_format"] = json!(30);
    expected["scene"]["line_types"]["Detail"] = json!({"label":"Detail","pattern":[6.,-8.],
        "color":[0.125,0.25,0.5],"text":"GAS","text_size":2.5,"text_at":1});
    assert_eq!(serde_json::from_slice::<Value>(&words).unwrap(), expected);
    assert_eq!(Document::from_fm(&words).unwrap().export_fm(), words);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), ink);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), with_lin);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), with_lines);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), with_pat);
    ok(&mut styled, "undo", json!([]));
    assert_eq!(styled.export_fm(), packed);
    assert_eq!(fm["scene"]["protos"].as_array().unwrap().len(), 1);
    for doc in [&d, &Document::from_fm(&joined).unwrap()] {
        let mut cache = DrawingCache::default();
        let view = doc.drawing(&mut cache).unwrap();
        assert_eq!(view.items[0].definition, view.items[1].definition);
        assert_eq!(view.items[0].bounds, Some([[1., 1., 0.], [3., 2., 0.]]));
        assert_eq!(view.items[1].bounds, Some([[3., 1., 0.], [6., 5., 0.]]));
        assert_eq!(
            view.items[1].world.transform_point([2., 1., 0.]),
            [3., 5., 0.]
        );
        assert_eq!(view.items[1].world.local_point([3., 5., 0.]), [2., 1., 0.]);
        assert_eq!(view.scale_boxes().len(), 2);
        assert_eq!(doc.export_fm(), joined);
    }
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), saved);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), joined);
    ok(&mut d, "apply", json!([scale(&ids[1], [1.; 3])]));
    assert_eq!(d.export_fm(), saved);
    ok(
        &mut d,
        "apply",
        json!([{"op":"make_unique","target":{"id":ids[1]}}]),
    );
    let r = ok(&mut d, "apply", json!([step]));
    assert_eq!(r["events"][0]["changes"]["updated"], json!([ids[1]]));
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let drawing = d.drawing(&mut cache).unwrap();
    assert_eq!(drawing.items[0].bounds, Some([[1., 1., 0.], [3., 2., 0.]]));
    assert_eq!(drawing.items[1].world.origin, [6., 1., 0.]);
    assert_eq!(drawing.items[1].bounds, Some([[3., 1., 0.], [6., 5., 0.]]));
    assert!(drawing.items[1].component);
    ok(&mut d, "apply", json!([scale(&ids[1], [1.; 3])]));
    assert_eq!(
        d.drawing(&mut cache).unwrap().items[1].bounds,
        Some([[5., 1., 0.], [6., 3., 0.]])
    );
}

#[test]
fn shared_scale_about_unchanged_origin_refreshes_dimension_anchors() {
    let mut d = Document::default();
    let result = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"one","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"one"}},
            {"op":"instance","target":{"ref":"one"},"as":"two","origin":[6000,0,0]},
            {"op":"add_dimension","target":{"ref":"two"},"binding":{"kind":"span","axis":"x"},"offset":[0,-100,0]}
        ]),
    );
    let id = &result["events"][0]["changes"]["created"][1];
    let op = scale(id, [2., 1., 1.]);
    let before = d.export_fm();
    ok(&mut d, "preview", json!([op]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "apply", json!([op]));
    let after = d.export_fm();
    let check = |doc: &Document| {
        let mut cache = DrawingCache::default();
        let drawing = doc.drawing(&mut cache).unwrap();
        assert_eq!(drawing.items[1].world.origin, [6., 0., 0.]);
        let [a, b] = drawing.dimensions[0].anchors;
        assert_eq!((b[0] - a[0]).abs(), 2.);
    };
    check(&d);
    check(&Document::from_fm(&after).unwrap());
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
    check(&d);
}

#[test]
fn plane_contours_measure_scaled_and_mirrored_occurrences_in_world_units() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"one","size":[1000,1000]},
            {"op":"extrude","target":{"ref":"one"},"height":1000},
            {"op":"make_component","target":{"ref":"one"}},
            {"op":"instance","target":{"ref":"one"},"origin":[6000,0,0]}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    ok(&mut d, "apply", json!([scale(&ids[1], [2., 3., 4.])]));
    let cut = |output: &str| {
        json!({"op":"intersect_planes","output":output,
            "targets":[{"id":ids[0]},{"id":ids[1]}],
            "planes":[{"origin":[0,0,500],"normal":[0,0,1]},
                      {"origin":[0,0,2000],"normal":[0,0,-1]}]})
    };
    let check = |doc: &mut Document| {
        let reply = ok(doc, "query", json!([cut("graph"), cut("measures")]));
        let results = reply["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        for (row, kind) in results.iter().zip(["plane_sections", "plane_measures"]) {
            assert_eq!(row["kind"], kind);
            for (plane, instance, length, area) in
                [(0, 0, 4., 1.), (0, 1, 10., 6.), (1, 1, 10., 6.)]
            {
                let contour = &row["items"][plane]["cuts"][instance]["contours"][0];
                assert_eq!(contour["length_m"], length);
                assert_eq!(contour["signed_area_m2"], area);
            }
        }
    };
    check(&mut d);
    ok(
        &mut d,
        "apply",
        json!([{"op":"mirror","target":{"id":ids[1]},"axis":"y"}]),
    );
    check(&mut d);
    check(&mut Document::from_fm(&d.export_fm()).unwrap());
}

#[test]
fn shared_scale_bounds_quantities_anchors_and_fm_validation() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"one","size":[1000,1000]},
            {"op":"extrude","target":{"ref":"one"},"height":1000},
            {"op":"make_component","target":{"ref":"one"}},
            {"op":"instance","target":{"ref":"one"},"as":"two","origin":[6000,0,0]},
            {"op":"add_dimension","target":{"ref":"two"},"binding":{"kind":"span","axis":"x"},"offset":[0,-100,0]}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    let mut op = scale(&ids[1], [2., 3., 4.]);
    op["anchor"] = json!([1., 0., 0.]);
    ok(&mut d, "apply", json!([op]));
    let stored = d.export_fm();
    for mut model in [d, Document::from_fm(&stored).unwrap()] {
        let items = ok(
            &mut model,
            "query",
            json!([
                {"op":"read_meshes","targets":[{"id":ids[0]},{"id":ids[1]}]},
                {"op":"inspect","target":{"id":ids[1]}},
                {"op":"inspect","target":{"id":ids[0]}},
                {"op":"list_edges","target":{"id":ids[1]},"limit":12}
            ]),
        );
        let results = &items["results"];
        assert_eq!(
            results[0]["instances"][1]["axes"],
            json!([[2., 0., 0.], [0., 3., 0.], [0., 0., 4.]])
        );
        let edges = results[3]["items"].as_array().unwrap();
        assert_eq!(edges.len(), 12);
        for edge in edges {
            let span = (0..3)
                .map(|k| edge["end"][k].as_f64().unwrap() - edge["start"][k].as_f64().unwrap())
                .map(|v| v * v)
                .sum::<f64>()
                .sqrt();
            assert_eq!(edge["length_m"].as_f64().unwrap(), span);
        }
        let mut cache = DrawingCache::default();
        let drawing = model.drawing(&mut cache).unwrap();
        assert_eq!(drawing.items[1].bounds, Some([[5., 0., 0.], [7., 3., 4.]]));
        let [a, b] = drawing.dimensions[0].anchors;
        assert_eq!((b[0] - a[0]).abs(), 2.);
        for (i, area, volume) in [(1, 52., 24.), (2, 6., 1.)] {
            let stats = &results[i]["topology"];
            assert!(
                (stats["area_m2"].as_f64().unwrap() - area).abs() < 1e-8,
                "{stats}"
            );
            assert!((stats["volume_m3"].as_f64().unwrap() - volume).abs() < 1e-8);
        }
        let target = json!({"id":ids[1]});
        let handle = &results[0]["instances"][1]["handle"];
        let mesh = &results[0]["definitions"][0];
        let top = mesh["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|f| {
                f[0].as_array().unwrap().iter().all(|v| {
                    mesh["points"][v.as_u64().unwrap() as usize][2]
                        .as_f64()
                        .unwrap()
                        > 0.
                })
            })
            .unwrap();
        let probe = ok(
            &mut model,
            "query",
            json!([{"op":"pull_target","face":top,"target":target,"expected":handle}]),
        );
        assert_eq!(probe["results"][0]["axis"], json!([0., 0., 1.]));
        let pulled = ok(
            &mut model,
            "apply",
            json!([{"op":"edit_topology","target":target,
                "scope":{"kind":"definition","expected":2},"expected":handle,
                "edit":{"kind":"pull_face","face":top,"distance":500,"keep_base":false}
            }]),
        );
        assert_eq!(pulled["events"].as_array().unwrap().len(), 1);
        let next = model.drawing(&mut cache).unwrap();
        assert_eq!(next.items[1].bounds.unwrap()[1][2], 4.5);
        assert_eq!(next.items[0].bounds.unwrap()[1][2], 1.125);
        ok(&mut model, "undo", json!([]));
        assert_eq!(model.export_fm(), stored);
    }
    let fm: Value = serde_json::from_slice(&stored).unwrap();
    for (pointer, value) in [
        ("/scene/groups/1/instance_scale", json!([1e-8, 3, 4])),
        ("/scene/groups/1/instance_scale", json!([0, 3, 4])),
        ("/scene/groups/1/instance_scale", json!([2, -1, 4])),
        ("/scene/groups/1/instance_scale", Value::Null),
        ("/igz_format", json!(23)),
    ] {
        let mut broken = fm.clone();
        *broken.pointer_mut(pointer).unwrap() = value;
        assert!(Document::from_fm(&serde_json::to_vec(&broken).unwrap()).is_err());
    }
}

#[test]
fn shared_scale_copies_follow_parent_rotation_without_scaling_siblings() {
    let mut d = Document::default();
    let init = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Brick","rgb":[150,80,30]},
            {"op":"define_material","name":"Paint","rgb":[35,50,60]},
            {"op":"define_layer","name":"Panels"},
            {"op":"build_mesh","as":"panel","attributes":{"faces":[{"face":0,"material":"Brick","back_material":"Paint","layer":"Panels"}]},
             "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],"faces":[[[0,1,2,3]]]}},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0]}
        ]),
    );
    let ids = &init["events"][0]["changes"]["created"];
    let base = d.export_fm();
    ok(&mut d, "apply", json!([scale(&ids[1], [2., 3., 1.])]));
    let enlarged = d.export_fm();
    let placed = ok(
        &mut d,
        "apply",
        json!([
            {"op":"instance","target":{"id":ids[1]},"origin":[6000,0,0]},
            {"op":"place_assembly","as":"room","name":"Room","origin":[12000,0,0],"children":[
                {"op":"instance","target":{"id":ids[1]},"origin":[0,0,0]}
            ]},
            {"op":"rotate","target":{"ref":"room"},"axis":"z","degrees":90,"pivot":[12000,0,0]}
        ]),
    );
    let copy = &placed["events"][0]["changes"]["created"][0];
    let grouped = d.export_fm();
    let mut reopened = Document::from_fm(&grouped).unwrap();
    assert_eq!(reopened.export_fm(), grouped);
    let read = ok(
        &mut reopened,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":ids[0]},{"id":ids[1]},{"id":copy}],"with_attributes":true}]),
    );
    let attrs = &read["results"][0]["attributes"][0]["faces"][0];
    assert_eq!(attrs["material"], "Brick");
    assert_eq!(attrs["back_material"], "Paint");
    assert_eq!(attrs["layer"], "Panels");
    let mut cache = DrawingCache::default();
    let drawing = reopened.drawing(&mut cache).unwrap();
    for (slot, bounds) in [
        (0, [[0., 0., 0.], [1., 1., 0.]]),
        (1, [[3., 0., 0.], [5., 3., 0.]]),
        (2, [[6., 0., 0.], [8., 3., 0.]]),
        (4, [[9., 0., 0.], [12., 2., 0.]]),
    ] {
        let row = &drawing.items[slot];
        assert_eq!(row.bounds, Some(bounds));
        assert_eq!(row.definition, drawing.items[0].definition);
        let point = [0.5, 0.25, 0.];
        assert_eq!(
            row.world.local_point(row.world.transform_point(point)),
            point
        );
    }
    for (action, bytes) in [
        ("undo", &enlarged),
        ("undo", &base),
        ("redo", &enlarged),
        ("redo", &grouped),
    ] {
        ok(&mut d, action, json!([]));
        assert_eq!(&d.export_fm(), bytes);
    }
}

#[test]
fn shared_scale_clipboard_array_and_make_unique_keep_real_sizes() {
    let mut d = Document::default();
    let init = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0]}
        ]),
    );
    let ids = &init["events"][0]["changes"]["created"];
    ok(&mut d, "apply", json!([scale(&ids[0], [2., 3., 1.])]));
    let original = d.export_fm();
    let revision = d.status().revision;
    let source = ids[0].as_str().unwrap().to_owned();
    let clip = d
        .capture_geometry(&revision, &[], vec![(source, vec![])])
        .unwrap();
    let pasted = d.paste_geometry_array(&revision, &[], &clip, &[[0., 5., 0.], [0., 10., 0.]]);
    assert!(pasted.ok, "{pasted:?}");
    assert_eq!(pasted.events.len(), 1);
    let array = d.export_fm();
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), original);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), array);
    let mut reopened = Document::from_fm(&array).unwrap();
    let copy = &pasted.events[0].changes.created[0];
    for unique in [false, true] {
        if unique {
            ok(
                &mut reopened,
                "apply",
                json!([{"op":"make_unique","target":{"id":copy}}]),
            );
            reopened = Document::from_fm(&reopened.export_fm()).unwrap();
        }
        let mut cache = DrawingCache::default();
        let drawing = reopened.drawing(&mut cache).unwrap();
        let items = &drawing.items;
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].definition != items[2].definition, unique);
        assert_eq!(items[0].definition, items[3].definition);
        for (slot, y) in [(0, 0.), (2, 5.), (3, 10.)] {
            assert_eq!(items[slot].bounds, Some([[0., y, 0.], [2., y + 3., 0.]]));
        }
        assert_eq!(items[1].bounds, Some([[3., 0., 0.], [4., 1., 0.]]));
    }
}

#[test]
fn two_flat_members_keep_spacing_and_never_collapse_at_storage_precision() {
    let mut d = Document::default();
    let plane = |z| json!({"op":"build_mesh","mesh":{"points":[[0,0,z],[1000,0,z],[1000,1000,z],[0,1000,z]],"faces":[[[0,1,2,3]]]}});
    let made = ok(&mut d, "apply", json!([plane(1000), plane(3000)]));
    let root = group(&mut d, &made["events"][0]["changes"]["created"]);
    ok(&mut d, "apply", json!([scale(&root, [1., 1., 2.])]));
    let mut cache = DrawingCache::default();
    let draw = d.drawing(&mut cache).unwrap();
    assert_eq!(draw.items[1].bounds.unwrap()[0][2], 0.);
    assert_eq!(draw.items[2].bounds.unwrap()[0][2], 4.);
    refuse(&mut d, &scale(&root, [1., 1., 0.00000001]), "precision");
}

#[test]
fn group_scale_cannot_shear_a_turned_member_or_change_its_file() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[2000,1000],"as":"panel"},
            {"op":"rotate","target":{"ref":"panel"},"axis":"z","degrees":35}
        ]),
    );
    let root = group(&mut d, &made["events"][0]["changes"]["created"]);
    refuse(&mut d, &scale(&root, [1., 2., 1.]), "shear");
    ok(&mut d, "apply", json!([scale(&root, [2., 2., 1.])]));
    let bytes = d.export_fm();
    assert_eq!(bytes, Document::from_fm(&bytes).unwrap().export_fm());
    let mut bad: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(bad["igz_format"], 6);
    bad["scene"]["groups"][0]["scale_factors"][1] = json!(-1);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}

#[test]
fn leaf_relative_grip_then_absolute_reset_uses_original_local_size() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","size":[1000,2000]}]),
    );
    let id = &r["events"][0]["changes"]["created"][0];
    ok(
        &mut d,
        "apply",
        json!([{"op":"scale","target":{"id":id},"factors":[2,3,1],"anchor":[1,0,0]}]),
    );
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let mut step = scale(id, [1.; 3]);
    step["anchor"] = json!([1, 0, 0]);
    ok(&mut d, "apply", json!([step]));
    let mut cache = DrawingCache::default();
    let scene = d.drawing(&mut cache).unwrap();
    assert_eq!(scene.items[0].bounds, Some([[0.; 3], [1., 2., 0.]]));
}
