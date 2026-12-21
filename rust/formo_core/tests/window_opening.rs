// SPDX-License-Identifier: GPL-3.0-or-later
//! Draw, punch and resize the same piece of geometry, including after a fresh load.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

#[path = "window_opening/connected.rs"]
mod connected;

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap()))
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = run(doc, action, steps);
    assert_eq!(reply["ok"], true, "{}", reply["error"]);
    assert_eq!(
        reply["events"].as_array().unwrap().len(),
        usize::from(!matches!(action, "query" | "preview"))
    );
    reply
}

fn recipe() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("../../../examples/model/free-window.json")).unwrap()
        ["steps"]
        .as_array()
        .unwrap()
        .clone()
}

fn inspect(doc: &mut Document, target: &Value) -> Value {
    ok(
        doc,
        "query",
        json!([
            {"op":"read_meshes","targets":[target],"with_attributes":true},
            {"op":"inspect","target":target}
        ]),
    )["results"]
        .take()
}

fn handle(data: &Value) -> &Value {
    &data[0]["instances"][0]["handle"]
}

fn edit(target: &Value, data: &Value, change: &Value) -> Value {
    json!({"op":"edit_topology","target":target,"expected":handle(data),"edit":change})
}

fn verify(data: &Value, counts: [usize; 3], volume: f64, area: f64) {
    let d = &data[0]["definitions"][0];
    assert_eq!(
        ["points", "edges", "faces"].map(|k| d[k].as_array().unwrap().len()),
        counts
    );
    let t = &data[1]["topology"];
    for k in ["watertight", "consistent_winding"] {
        assert_eq!(t[k], true, "{k}: {t}");
    }
    for k in [
        "boundary_edges",
        "non_manifold_edges",
        "loose_edges",
        "degenerate_faces",
    ] {
        assert_eq!(t[k], 0, "{k}: {t}");
    }
    assert_eq!(t["shells"], 1);
    for (k, expected) in [("volume_m3", volume), ("area_m2", area)] {
        assert!((t[k].as_f64().unwrap() - expected).abs() < 1e-5, "{k}: {t}");
    }
}

fn assert_rejected(doc: &mut Document, steps: Value) {
    let bytes = doc.export_fm();
    let revision = doc.status().revision;
    for mode in ["preview", "apply"] {
        let reply = run(doc, mode, steps.clone());
        assert_eq!(reply["ok"], false, "{steps}");
        assert_eq!(reply["events"], json!([]));
        assert_eq!(reply["results"], json!([]));
        assert_eq!(reply["revision"], revision);
        assert_eq!(doc.export_fm(), bytes);
    }
}

#[test]
fn example_builds_one_editable_solid_and_the_opening_reaches_the_other_side() {
    let mut doc = Document::default();
    let steps = recipe();
    let original = doc.export_fm();
    let dry = ok(&mut doc, "preview", json!(steps));
    assert_eq!(doc.export_fm(), original);
    let made = ok(&mut doc, "apply", json!(steps));
    let id = &made["events"][0]["changes"]["created"][0];
    let target = json!({"id":id});
    let data = inspect(&mut doc, &target);
    verify(&data, [16, 24, 10], 1.95, 23.5);
    assert_eq!(
        made["results"][6]["topology"],
        dry["results"][6]["topology"]
    );
    let hits = &made["results"][7]["items"];
    assert!(hits[0].is_null());
    assert_eq!(hits[1]["face"], 2);
    assert_eq!(hits[2]["normal"], json!([-1.0, 0.0, 0.0]));
    assert!((hits[2]["point"][0].as_f64().unwrap() - 2.9).abs() < 1e-6);
    let after = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    let mut bad = steps;
    bad.push(json!({"op":"edit_topology","target":{"ref":"block"},"edit":{"kind":"move_opening_edge","edge":13,"distance":-1500}}));
    assert_rejected(&mut doc, json!(bad));
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

fn start() -> (Document, Value, Value) {
    let mut doc = Document::default();
    let r = ok(&mut doc, "apply", json!(recipe()[..2]));
    let t = json!({"id":r["events"][0]["changes"]["created"][0]});
    let data = inspect(&mut doc, &t);
    verify(&data, [8, 12, 6], 2.4, 26.8);
    (doc, t, data)
}

fn change(doc: &mut Document, t: &Value, before: &Value, e: &Value) -> Value {
    let old = doc.export_fm();
    let cmd = edit(t, before, e);
    let dry = ok(doc, "preview", json!([cmd]));
    assert_eq!(doc.export_fm(), old);
    let result = ok(doc, "apply", json!([cmd]));
    assert_eq!(dry["results"], result["results"]);
    let now = doc.export_fm();
    let data = inspect(doc, t);
    assert_eq!(*handle(&data), result["results"][0]["handle"]);
    ok(doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), old);
    ok(doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), now);
    *doc = Document::from_fm(&now).unwrap();
    assert_eq!(doc.export_fm(), now);
    assert_eq!(inspect(doc, t), data);
    assert_rejected(doc, json!([cmd]));
    data
}

#[test]
fn a_consumed_panel_does_not_retarget_a_jamb_after_reopening() {
    let (mut doc, t, original) = start();
    let steps = recipe();
    let refs = |topology: &Value, face: usize| {
        json!({"op":"resolve_elements","target":t,"from":handle(topology),"elements":[
        {"kind":"face","index":face},{"kind":"edge","index":0},{"kind":"vertex","index":1}]})
    };
    let panel = change(&mut doc, &t, &original, &steps[2]["edit"]);
    verify(&panel, [12, 16, 7], 2.4, 26.8);
    let a = ok(&mut doc, "query", json!([refs(&original, 2)]));
    assert_eq!(a["results"][0]["matches"][0]["targets"], json!([2, 6]));
    let window = change(&mut doc, &t, &panel, &steps[3]["edit"]);
    verify(&window, [16, 24, 10], 2.04, 24.28);
    let moved = change(&mut doc, &t, &window, &steps[4]["edit"]);
    verify(&moved, [16, 24, 10], 1.95, 23.5);
    let answers = ok(
        &mut doc,
        "query",
        json!([refs(&original, 2), refs(&panel, 6), refs(&window, 6)]),
    );
    for (r, expected) in [json!([2]), json!([]), json!([6])].iter().enumerate() {
        let items = &answers["results"][r]["matches"];
        assert_eq!(&items[0]["targets"], expected);
        assert_eq!(items[1]["targets"], json!([0]));
        assert_eq!(items[2]["targets"], json!([1]));
    }
    assert_eq!(answers["results"][1]["matches"][0]["state"], "removed");
}

#[test]
fn every_axis_and_both_pick_directions_preserve_winding() {
    let (base, t, original) = start();
    let bytes = base.export_fm();
    let mesh = &original[0]["definitions"][0];
    let points = &mesh["points"];
    for n in 0..6 {
        let vertices = mesh["faces"][n][0].as_array().unwrap();
        let idx = |i: usize| vertices[i].as_u64().unwrap() as usize;
        let face = |k: usize| points[idx(0)][k].as_f64().unwrap();
        let axis = (0..3)
            .find(|&k| (1..4).all(|i| points[idx(i)][k] == points[idx(0)][k]))
            .unwrap();
        let size = [4000., 200., 3000.];
        let corner = |t: f64| {
            std::array::from_fn::<_, 3, _>(|k| {
                if k == axis {
                    face(k) * 1000.
                } else {
                    size[k] * t
                }
            })
        };
        for corners in [[corner(0.25), corner(0.75)], [corner(0.75), corner(0.25)]] {
            let mut doc = Document::from_fm(&bytes).unwrap();
            let partition = edit(
                &t,
                &original,
                &json!({"kind":"inset_rectangle","face":n,"corners":corners}),
            );
            let res = ok(&mut doc, "apply", json!([partition]));
            let punch = json!({"op":"edit_topology","target":t,"expected":res["results"][0]["handle"],
                "edit":{"kind":"pull_face","face":6,"distance":-size[axis]}});
            ok(&mut doc, "apply", json!([punch]));
            let outside = size[(axis + 1) % 3] * size[(axis + 2) % 3] * 1e-6;
            let inside = (size[(axis + 1) % 3] + size[(axis + 2) % 3]) * size[axis] * 1e-6;
            verify(
                &inspect(&mut doc, &t),
                [16, 24, 10],
                1.8,
                26.8 - outside * 0.5 + inside,
            );
        }
    }
}

#[test]
fn a_bad_split_depth_or_resize_has_no_partial_effect() {
    let (mut doc, t, base) = start();
    for corners in [
        [[0., 0., 900.], [2400., 0., 2000.]],
        [[0.099, 0., 900.], [2400., 0., 2000.]],
        [[400., 0., 900.], [3999.901, 0., 2000.]],
        [[1400., 0., 900.], [1400.09, 0., 2000.]],
        [[1400., 0., 900.], [2600., 0.06, 2000.]],
        [[1400., 0., 900.], [2600., 0., -2000.]],
    ] {
        let cmd = edit(
            &t,
            &base,
            &json!({"kind":"inset_rectangle","face":2,"corners":corners}),
        );
        assert_rejected(&mut doc, json!([cmd]));
    }
    let steps = recipe();
    let divided = change(&mut doc, &t, &base, &steps[2]["edit"]);
    for (face, distance, keep) in [
        (6, -199.94, false),
        (6, -200.06, false),
        (6, 200., false),
        (2, -200., false),
        (6, -200., true),
    ] {
        let cmd = edit(
            &t,
            &divided,
            &json!({"kind":"pull_face","face":face,"distance":distance,"keep_base":keep}),
        );
        assert_rejected(&mut doc, json!([cmd]));
    }
    // Matching the depth alone cannot prove the opposing skin is intact.
    let flip = edit(&t, &divided, &json!({"kind":"reverse_faces","faces":[3]}));
    ok(&mut doc, "apply", json!([flip]));
    let malformed = inspect(&mut doc, &t);
    assert_rejected(&mut doc, json!([edit(&t, &malformed, &steps[3]["edit"])]));
    ok(&mut doc, "undo", json!([]));
    let pierced = change(&mut doc, &t, &divided, &steps[3]["edit"]);
    for (edge, distance) in [
        (0, 200.),
        (13, 1400.),
        (13, 1399.95),
        (13, -1200.),
        (13, -1199.92),
        (13, 0.),
        (14, 900.),
    ] {
        let cmd = edit(
            &t,
            &pierced,
            &json!({"kind":"move_opening_edge","edge":edge,"distance":distance}),
        );
        assert_rejected(&mut doc, json!([cmd]));
    }
}

#[test]
fn thin_stock_and_a_second_partition_cannot_bypass_the_minimum_gap() {
    let mut doc = Document::default();
    let mut steps = recipe();
    steps[0]["size"] = json!([4000, 0.12]);
    steps[3]["edit"]["distance"] = json!(-0.08);
    assert_rejected(&mut doc, json!(steps[..4]));
    steps[3]["edit"]["distance"] = json!(-0.12);
    ok(&mut doc, "preview", json!(steps[..4]));
    let (mut doc, t, base) = start();
    let divided = change(&mut doc, &t, &base, &steps[2]["edit"]);
    let near =
        json!({"kind":"inset_rectangle","face":2,"corners":[[2600.05,0,1000],[3200,0,2000]]});
    let other =
        json!({"kind":"inset_rectangle","face":1,"corners":[[1400,50,3000],[1800,150,3000]]});
    for e in [&near, &other] {
        let command = edit(&t, &divided, e);
        let r = run(&mut doc, "apply", json!([command]));
        assert_eq!(r["error"]["code"], "opening_exists");
        assert_rejected(&mut doc, json!([command]));
    }
    let open = change(&mut doc, &t, &divided, &recipe()[3]["edit"]);
    assert_rejected(&mut doc, json!([edit(&t, &open, &near)]));
}

fn pair_recipe() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("../../../examples/model/two-windows.json")).unwrap()
        ["steps"]
        .as_array()
        .unwrap()
        .clone()
}

fn jamb(data: &Value, x: f64, y: f64) -> usize {
    let mesh = &data[0]["definitions"][0];
    let points = &mesh["points"];
    mesh["edges"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| {
            row.as_array().unwrap().iter().all(|i| {
                let p = &points[i.as_u64().unwrap() as usize];
                (p[0].as_f64().unwrap() - x).abs() < 0.00005
                    && (p[1].as_f64().unwrap() - y).abs() < 0.00005
            })
        })
        .unwrap()
}

#[test]
fn two_openings_share_a_face_without_sharing_their_rims() {
    let mut doc = Document::default();
    let mut all = pair_recipe();
    let before = doc.export_fm();
    let preview = ok(&mut doc, "preview", json!(all));
    let made = ok(&mut doc, "apply", json!(all));
    assert_eq!(
        preview["results"][8]["topology"],
        made["results"][8]["topology"]
    );
    let id = &made["events"][0]["changes"]["created"][0];
    let t = json!({"id":id});
    let mut data = inspect(&mut doc, &t);
    verify(&data, [24, 36, 14], 1.71, 22.02);
    let hits = &made["results"][9]["items"];
    assert!(hits[0].is_null() && hits[2].is_null());
    assert_eq!(hits[1]["face"], 2);
    for (i, x) in [(3, 1.), (4, 2.9)] {
        assert_eq!(hits[i]["normal"], json!([-1., 0., 0.]));
        assert!((hits[i]["point"][0].as_f64().unwrap() - x).abs() < 1e-6);
    }
    let both = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    all.push(json!({"op":"edit_topology","target":{"ref":"block"},
        "edit":{"kind":"move_opening_edge","edge":15,"distance":400}}));
    assert_rejected(&mut doc, json!(all));
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), both);
    for side in [0., 0.2] {
        doc = Document::from_fm(&both).unwrap();
        data = inspect(&mut doc, &t);
        let edge = jamb(&data, 1., side);
        let right = jamb(&data, 2.9, side);
        let change_edge =
            |distance: f64| json!({"kind":"move_opening_edge","edge":edge,"distance":distance});
        for d in [399.95, 400., 450., -800.] {
            assert_rejected(&mut doc, json!([edit(&t, &data, &change_edge(d))]));
        }
        let resized = change(&mut doc, &t, &data, &change_edge(100.));
        verify(&resized, [24, 36, 14], 1.68, 21.76);
        assert_eq!(jamb(&resized, 2.9, side), right);
        assert_eq!(jamb(&resized, 1.1, side), edge);
        let query = json!({"op":"resolve_elements","target":t,"from":handle(&data),
            "elements":[{"kind":"edge","index":edge},{"kind":"edge","index":right}]});
        let response = ok(&mut doc, "query", json!([query]));
        for (i, expected) in [edge, right].into_iter().enumerate() {
            let hit = &response["results"][0]["matches"][i];
            assert_eq!(hit["state"], "unique");
            assert_eq!(hit["targets"], json!([expected]));
        }
    }
}

#[test]
fn a_second_panel_on_either_skin_keeps_the_first_editable_after_reload() {
    for (face, y) in [(2, 0), (3, 200)] {
        let mut doc = Document::default();
        let all = pair_recipe();
        let made = ok(&mut doc, "apply", json!(all[..4]));
        let t = json!({"id":made["events"][0]["changes"]["created"][0]});
        let data = inspect(&mut doc, &t);
        let inset = |x: f64| {
            json!({"kind":"inset_rectangle","face":face,
            "corners":[[200,y,900],[x,y,2400]]})
        };
        for x in [1399.95, 1400., 1470., 3100.] {
            assert_rejected(&mut doc, json!([edit(&t, &data, &inset(x))]));
        }
        let panel = change(&mut doc, &t, &data, &inset(1000.));
        verify(&panel, [20, 28, 11], 2.04, 24.28);
        let overlap = json!({"kind":"move_opening_edge","edge":jamb(&panel,1.4,0.),"distance":400});
        assert_rejected(&mut doc, json!([edit(&t, &panel, &overlap)]));
        let pending = change(&mut doc, &t, &panel, &all[6]["edit"]);
        verify(&pending, [20, 28, 11], 1.95, 23.5);
        let completed = change(&mut doc, &t, &pending, &all[5]["edit"]);
        verify(&completed, [24, 36, 14], 1.71, 22.02);
        let query = json!({"op":"resolve_elements","target":t,"from":handle(&panel),
            "elements":[{"kind":"face","index":10},{"kind":"face","index":6}]});
        let response = ok(&mut doc, "query", json!([query]));
        let hits = &response["results"][0]["matches"];
        assert_eq!(hits[0]["state"], "removed");
        assert_eq!(hits[1]["targets"], json!([6]));
    }
}

#[test]
fn the_matching_skin_uses_geometry_even_if_the_file_lists_holes_in_opposite_order() {
    let mut original = Document::default();
    let made = ok(&mut original, "apply", json!(pair_recipe()[..7]));
    let t = json!({"id":made["events"][0]["changes"]["created"][0]});
    let data = inspect(&mut original, &t);
    let source = &data[0]["definitions"][0];
    let mut faces = source["faces"].clone();
    faces[3].as_array_mut().unwrap().swap(1, 2);
    for i in 1..=2 {
        faces[3][i].as_array_mut().unwrap().rotate_left(i);
    }
    // Make the back the first perforated face and reverse the edge table.
    // A display index cannot be used to pair the moved vertices.
    faces.as_array_mut().unwrap().swap(2, 3);
    let mut edges = source["edges"].clone();
    edges.as_array_mut().unwrap().reverse();
    let points = source["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| std::array::from_fn::<_, 3, _>(|k| p[k].as_f64().unwrap() * 1000.))
        .collect::<Vec<_>>();
    for broken in [false, true] {
        let mut faces = faces.clone();
        if broken {
            // Legal open edits can include a reversed reveal. The perfect
            // vertex and edge counts alone are insufficient for paired moves.
            faces[6][0].as_array_mut().unwrap().reverse();
        }
        let mut doc = Document::default();
        let block = ok(
            &mut doc,
            "apply",
            json!([{"op":"build_mesh","mesh":{
                "points":points,"edges":edges,"faces":faces
            }}]),
        );
        let t = json!({"id":block["events"][0]["changes"]["created"][0]});
        doc = Document::from_fm(&doc.export_fm()).unwrap();
        let current = inspect(&mut doc, &t);
        let resize = json!({"kind":"move_opening_edge","edge":jamb(&current,1.,0.),"distance":100});
        if broken {
            assert_rejected(&mut doc, json!([edit(&t, &current, &resize)]));
        } else {
            let updated = change(&mut doc, &t, &current, &resize);
            verify(&updated, [24, 36, 14], 1.68, 21.76);
            for side in [0., 0.2] {
                assert_eq!(jamb(&updated, 1.1, side), jamb(&current, 1., side));
                assert_eq!(jamb(&updated, 2.9, side), jamb(&current, 2.9, side));
            }
        }
    }
}

#[test]
fn thirty_two_rectangular_openings_follow_the_existing_face_budget() {
    let mut steps = recipe()[..2].to_vec();
    steps[0]["size"] = json!([66000, 200]);
    for i in 0..32 {
        let x = 500 + 2000 * i;
        let (face, y) = if i % 2 == 0 { (2, 0) } else { (3, 200) };
        steps.extend([
            json!({"op":"edit_topology","target":{"ref":"block"},
                "edit":{"kind":"inset_rectangle","face":face,"corners":[[x,y,1000],[x+1000,y,2000]]}}),
            json!({"op":"edit_topology","target":{"ref":"block"},
                "edit":{"kind":"pull_face","face":6+i*4,"distance":-200}}),
        ]);
    }
    let mut doc = Document::default();
    let made = ok(&mut doc, "apply", json!(steps));
    let t = json!({"id":made["events"][0]["changes"]["created"][0]});
    doc = Document::from_fm(&doc.export_fm()).unwrap();
    let data = inspect(&mut doc, &t);
    verify(&data, [264, 396, 134], 33.2, 385.2);
    let extra = json!({"kind":"inset_rectangle","face":2,
        "corners":[[64500,0,1000],[65500,0,2000]]});
    assert_rejected(&mut doc, json!([edit(&t, &data, &extra)]));
    let resize = json!({"kind":"move_opening_edge","edge":jamb(&data,63.5,0.2),"distance":200});
    let next = change(&mut doc, &t, &data, &resize);
    verify(&next, [264, 396, 134], 33.16, 384.88);
    assert_eq!(jamb(&next, 0.5, 0.), jamb(&data, 0.5, 0.));
}

fn niche_recipe() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("../../../examples/model/window-niche.json"))
        .unwrap()["steps"]
        .as_array()
        .unwrap()
        .clone()
}

fn push(face: usize, distance: f64) -> Value {
    json!({"kind":"pull_face","face":face,"distance":distance})
}

#[test]
fn stop_inside_the_block_and_keep_the_back_and_existing_window_intact() {
    let mut doc = Document::default();
    let made = ok(&mut doc, "apply", json!(niche_recipe()));
    let t = json!({"id":made["events"][0]["changes"]["created"][0]});
    let hits = &made["results"][8]["items"];
    assert_eq!(hits[0]["face"], 10);
    assert_eq!(hits[1]["face"], 3);
    assert!(hits[2].is_null());
    assert_eq!(hits[3]["normal"], json!([-1., 0., 0.]));
    for (i, y) in [(0, 0.08), (1, 0.2)] {
        assert!((hits[i]["point"][1].as_f64().unwrap() - y).abs() < 1e-6);
    }
    let saved = doc.export_fm();
    doc = Document::from_fm(&saved).unwrap();
    let blind = inspect(&mut doc, &t);
    verify(&blind, [24, 36, 15], 1.944, 24.648);
    for d in [-120.06, -119.94, -0.1, 0., 79.94, 80., 100.] {
        assert_rejected(&mut doc, json!([edit(&t, &blind, &push(10, d))]));
    }
    let other = &pair_recipe()[6]["edit"];
    let wide = change(&mut doc, &t, &blind, other);
    verify(&wide, [24, 36, 15], 1.854, 23.868);
    let deeper = change(&mut doc, &t, &wide, &push(10, -40.));
    verify(&deeper, [24, 36, 15], 1.806, 24.052);
    let shallow = change(&mut doc, &t, &deeper, &push(10, 20.));
    verify(&shallow, [24, 36, 15], 1.83, 23.96);
    let aperture = change(&mut doc, &t, &shallow, &push(10, -100.));
    verify(&aperture, [24, 36, 14], 1.71, 22.02);
    let query = json!({"op":"resolve_elements","target":t,"from":handle(&blind),
        "elements":[{"kind":"face","index":10},{"kind":"face","index":11},{"kind":"face","index":14},
            {"kind":"face","index":6},{"kind":"edge","index":13}]});
    let response = ok(&mut doc, "query", json!([query]));
    let refs = &response["results"][0]["matches"];
    assert_eq!(refs[0]["state"], "removed");
    for (i, index) in [(1, 10), (2, 13), (3, 6), (4, 13)] {
        assert_eq!(refs[i]["state"], "unique");
        assert_eq!(refs[i]["targets"], json!([index]));
    }
    let side = jamb(&aperture, 1., 0.2);
    let wider = change(
        &mut doc,
        &t,
        &aperture,
        &json!({"kind":"move_opening_edge","edge":side,"distance":100}),
    );
    verify(&wider, [24, 36, 14], 1.68, 21.76);
}

#[test]
fn partially_pushed_panel_matches_a_single_through_cut_on_all_six_sides() {
    let (_, _, base) = start();
    let mesh = &base[0]["definitions"][0];
    let size = [4000., 200., 3000.];
    for face in 0..6 {
        let ring = mesh["faces"][face][0].as_array().unwrap();
        let point = |i: usize| &mesh["points"][ring[i].as_u64().unwrap() as usize];
        let axis = (0..3)
            .find(|&k| (1..4).all(|i| point(i)[k] == point(0)[k]))
            .unwrap();
        let corner = |t: f64| {
            std::array::from_fn::<_, 3, _>(|k| {
                if k == axis {
                    1000. * point(0)[k].as_f64().unwrap()
                } else {
                    t * size[k]
                }
            })
        };
        let mut all = recipe()[..3].to_vec();
        all[2]["edit"] =
            json!({"kind":"inset_rectangle","face":face,"corners":[corner(0.25),corner(0.75)]});
        let mut doc = Document::default();
        let made = ok(&mut doc, "apply", json!(all));
        let t = json!({"id":made["events"][0]["changes"]["created"][0]});
        let bytes = doc.export_fm();
        let divided = inspect(&mut doc, &t);
        let part = change(&mut doc, &t, &divided, &push(6, -size[axis] * 0.4));
        let extra = 1e-6 * size[axis] * 0.4 * (size[(axis + 1) % 3] + size[(axis + 2) % 3]);
        verify(&part, [16, 24, 11], 2.16, 26.8 + extra);
        let open = change(&mut doc, &t, &part, &push(6, -size[axis] * 0.6));
        let mut from_start = Document::from_fm(&bytes).unwrap();
        let direct = change(&mut from_start, &t, &divided, &push(6, -size[axis]));
        assert_eq!(open[0]["definitions"], direct[0]["definitions"]);
        assert_eq!(open[1], direct[1]);
    }
}

#[test]
fn the_recess_can_precede_the_back_face_and_bad_walls_do_not_consume_redo() {
    let mut original = Document::default();
    let made = ok(&mut original, "apply", json!(niche_recipe()));
    let data = inspect(
        &mut original,
        &json!({"id":made["events"][0]["changes"]["created"][0]}),
    );
    let source = &data[0]["definitions"][0];
    let points = source["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| std::array::from_fn::<_, 3, _>(|k| v[k].as_f64().unwrap() * 1000.))
        .collect::<Vec<_>>();
    let mut faces = source["faces"].clone();
    faces.as_array_mut().unwrap().swap(10, 0);
    faces[2].as_array_mut().unwrap().swap(1, 2);
    let mut edges = source["edges"].clone();
    edges.as_array_mut().unwrap().rotate_left(31);
    let mut doc = Document::default();
    let added = ok(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{"points":points,"faces":faces,"edges":edges}}]),
    );
    let target = json!({"id":added["events"][0]["changes"]["created"][0]});
    doc = Document::from_fm(&doc.export_fm()).unwrap();
    let cap = inspect(&mut doc, &target);
    let reverse = json!({"kind":"reverse_faces","faces":[13]});
    let wrong = change(&mut doc, &target, &cap, &reverse);
    let original_wall =
        json!({"kind":"move_opening_edge","edge":jamb(&wrong,2.6,0.),"distance":300});
    let fixed = edit(&target, &wrong, &reverse);
    ok(&mut doc, "apply", json!([fixed]));
    let expected = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    for op in [push(0, -120.), push(0, -20.), original_wall] {
        assert_rejected(&mut doc, json!([edit(&target, &wrong, &op)]));
    }
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), expected);
    let restored = inspect(&mut doc, &target);
    let cut = change(&mut doc, &target, &restored, &push(0, -120.));
    verify(&cut, [24, 36, 14], 1.80, 22.8);
    let res = ok(
        &mut doc,
        "query",
        json!([{"op":"resolve_elements","target":target,
        "from":handle(&restored),"elements":[{"kind":"face","index":0},{"kind":"face","index":3},
        {"kind":"face","index":13}]}]),
    );
    let matched = &res["results"][0]["matches"];
    assert_eq!(matched[0]["state"], "removed");
    assert_eq!(matched[1]["targets"], json!([2]));
    assert_eq!(matched[2]["targets"], json!([12]));
}
