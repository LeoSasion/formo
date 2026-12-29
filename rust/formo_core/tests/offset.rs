// SPDX-License-Identifier: GPL-3.0-or-later
//! One face and a shared, editable boundary. No overlay objects or detached floors.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Value {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap()))
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = send(doc, action, steps);
    assert_eq!(reply["ok"], true, "{}", reply["error"]);
    reply
}

fn offset(target: &Value, distance: f64) -> Value {
    json!({"op":"edit_topology","target":target,"edit":{"kind":"offset_face","face":0,"distance":distance}})
}

fn read(target: &Value) -> Value {
    json!({"op":"read_meshes","targets":[target]})
}

fn rect() -> Value {
    json!({"op":"rectangle","as":"r","size":[8000,6000]})
}

#[test]
fn offset_on_prism_side_partitions_the_original_support_and_reopens_for_recess() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([rect(), {"op":"extrude","target":{"ref":"r"},"height":3000}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let before = doc.export_fm();
    let input = ok(&mut doc, "query", json!([read(&target)]));
    let graph = &input["results"][0]["definitions"][0];
    let side = graph["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|rings| {
            rings[0]
                .as_array()
                .unwrap()
                .iter()
                .all(|i| graph["points"][i.as_u64().unwrap() as usize][1] == 0.0)
        })
        .unwrap();
    let mut edit = offset(&target, 200.);
    edit["edit"]["face"] = json!(side);
    edit["expected"] = input["results"][0]["instances"][0]["handle"].clone();
    let batch = json!([edit, read(&target)]);
    let preview = ok(&mut doc, "preview", batch.clone());
    assert_eq!(preview["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
    let applied = ok(&mut doc, "apply", batch);
    assert_eq!(preview["results"], applied["results"]);
    assert_eq!(applied["events"].as_array().unwrap().len(), 1);
    let inset = &applied["results"][1]["definitions"][0];
    assert_eq!(inset["faces"].as_array().unwrap().len(), 7);
    for i in 0..6 {
        if i != side {
            assert_eq!(inset["faces"][i], graph["faces"][i]);
        }
    }
    let mut ring = inset["faces"][side][1].as_array().unwrap().clone();
    ring.reverse();
    assert_eq!(inset["faces"][6][0], json!(ring));
    for corner in ring {
        let v = &inset["points"][corner.as_u64().unwrap() as usize];
        assert_eq!(v[1], 0.0);
        for (k, n) in [(0, 8.0), (2, 3.0)] {
            let x = v[k].as_f64().unwrap();
            assert!((x.min(n - x) - 0.2).abs() < 1e-6);
        }
    }
    let frame = doc.export_fm();
    let stale = send(&mut doc, "apply", json!([edit]));
    assert_eq!(stale["error"]["code"], "conflict");
    assert_eq!(doc.export_fm(), frame);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), frame);
    let mut reopened = Document::from_fm(&frame).unwrap();
    let mut repeat = offset(&target, 100.);
    let current = ok(&mut reopened, "query", json!([read(&target)]));
    let handle = &current["results"][0]["instances"][0]["handle"];
    repeat["expected"] = handle.clone();
    repeat["edit"]["face"] = json!(6);
    // The original inset still has a depth handle. A second loop inside
    // it must not silently retire that control.
    let nested = send(&mut reopened, "preview", json!([repeat]));
    assert_eq!(nested["error"]["code"], "opening_controls");
    assert_eq!(nested["events"], json!([]));
    for dist in [-100., 1500.] {
        repeat["edit"]["distance"] = json!(dist);
        let failed = send(&mut reopened, "apply", json!([repeat]));
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["events"], json!([]));
        assert_eq!(reopened.export_fm(), frame);
    }
    let r = ok(
        &mut reopened,
        "apply",
        json!([
        {"op":"edit_topology","target":target,"expected":handle,"edit":{"kind":"pull_face","face":6,"distance":-80}},
        read(&target)]),
    );
    let recessed = &r["results"][1]["definitions"][0];
    assert_eq!(recessed["faces"].as_array().unwrap().len(), 11);
    assert_eq!(
        recessed["points"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| (p[1].as_f64().unwrap() - 0.08).abs() < 1e-6)
            .count(),
        4
    );
    let finished = reopened.export_fm();
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(reopened.export_fm(), frame);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(reopened.export_fm(), finished);
    assert_eq!(Document::from_fm(&finished).unwrap().export_fm(), finished);
}

#[test]
fn directed_offset_reuses_all_old_vertices_and_one_shared_loop() {
    for distance in [200., -200.] {
        let mut doc = Document::default();
        let made = ok(&mut doc, "apply", json!([rect()]));
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let before = doc.export_fm();
        let old = &ok(&mut doc, "query", json!([read(&target)]))["results"][0];
        let previous = &old["instances"][0]["handle"];
        let mut edit = offset(&target, distance);
        edit["expected"] = previous.clone();
        let resolve = json!({"op":"resolve_elements","target":target,"from":previous,"elements":[
            {"kind":"face","index":0},{"kind":"edge","index":3},{"kind":"vertex","index":2}]});
        let batch = json!([edit, read(&target), resolve]);
        let dry = ok(&mut doc, "preview", batch.clone());
        assert_eq!(dry["events"], json!([]));
        let failed = send(&mut doc, "apply", json!([edit, edit]));
        assert_eq!(failed["error"]["code"], "conflict");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
        let applied = ok(&mut doc, "apply", batch);
        assert_eq!(applied["results"], dry["results"]);
        assert_eq!(applied["events"].as_array().unwrap().len(), 1);
        let res = &applied["results"];
        let graph = &res[1]["definitions"][0];
        for key in ["points", "edges"] {
            let rows = graph[key].as_array().unwrap();
            assert_eq!(rows.len(), 8);
            assert_eq!(json!(rows[..4]), old["definitions"][0][key]);
        }
        let (band, center) = if distance > 0. { (0, 1) } else { (1, 0) };
        let mut hole = graph["faces"][band][1].as_array().unwrap().clone();
        hole.reverse();
        assert_eq!(json!(hole), graph["faces"][center][0]);
        let refs = &res[2]["matches"];
        assert_eq!(
            refs[0]["targets"],
            if distance > 0. {
                json!([0, 1])
            } else {
                json!([0])
            }
        );
        assert_eq!(refs[1]["targets"], json!([3]));
        assert_eq!(refs[2]["targets"], json!([2]));
        let saved = doc.export_fm();
        let mut reopen = Document::from_fm(&saved).unwrap();
        assert_eq!(reopen.export_fm(), saved);
        let check = ok(&mut reopen, "query", json!([read(&target), resolve]));
        assert_eq!(check["results"], json!([res[1], res[2]]));
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), saved);
    }
}

#[test]
fn splits_survive_both_directions_on_an_l_shaped_outline() {
    for d in [-200., 200.] {
        let mut doc = Document::default();
        let target = json!({"ref":"r"});
        let r = ok(
            &mut doc,
            "apply",
            json!([
                {"op":"polygon","as":"r","vertices":[[0,0],[3000,0],[8000,0],[8000,3000],[5000,3000],[5000,6000],[0,6000]]},
                offset(&target,d),read(&target)
            ]),
        );
        let graph = &r["results"][2]["definitions"][0];
        let points: Vec<[f64; 3]> = serde_json::from_value(graph["points"].clone()).unwrap();
        assert_eq!(points.len(), 14);
        assert!(
            points.contains(&[3., 0., 0.])
                && points.contains(&[3., f64::from((d / 1000.) as f32), 0.]),
            "{points:?}"
        );
    }
}

#[test]
fn invalid_bands_do_not_commit_preceding_edits() {
    let mut doc = Document::default();
    let target = json!({"ref":"r"});
    let empty = doc.export_fm();
    for (spec, distance) in [
        (rect(), 0.),
        (rect(), 0.1),
        (rect(), 3000.),
        (rect(), 3500.),
        (
            json!({"op":"polygon","as":"r","vertices":[[0,0],[5000,0],[0,2000]]}),
            -200.,
        ),
        (
            json!({"op":"polygon","as":"r","vertices":[[0,0],[8000,0],[8000,6000],[0,6000]],
            "holes":[[[100,1000],[1300,1000],[1300,1500],[100,1500]]]}),
            200.,
        ),
        (json!({"op":"box","as":"r","size":[8000,6000,100]}), -200.),
    ] {
        let failed = send(&mut doc, "apply", json!([spec, offset(&target, distance)]));
        assert_eq!(failed["error"]["step"], 1, "{failed}");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(failed["results"], json!([]));
        assert_eq!(doc.export_fm(), empty);
    }
}

#[test]
fn a_real_partition_can_raise_the_band_or_move_the_center_as_one_undoable_edit() {
    for d in [200., -200.] {
        for (band, keep, counts) in [
            (true, false, [16, 24, 11]),
            (false, false, [12, 16, 6]),
            (false, true, [12, 16, 7]),
        ] {
            for height in [3000., -3000.] {
                let mut doc = Document::default();
                let empty = doc.export_fm();
                let target = json!({"ref":"r"});
                let face = usize::from((d > 0.) != band);
                let pull = json!({"op":"edit_topology","target":target,"edit":{
                    "kind":"pull_face","face":face,"distance":height,"keep_base":keep}});
                let commands = json!([rect(), offset(&target, d), pull, read(&target)]);
                let run = ok(&mut doc, "apply", commands);
                let res = &run["results"];
                let raw = &res[3]["definitions"][0];
                assert_eq!(
                    ["points", "edges", "faces"].map(|k| raw[k].as_array().unwrap().len()),
                    counts
                );
                let points: Vec<[f64; 3]> = serde_json::from_value(raw["points"].clone()).unwrap();
                assert!(points[..8].iter().all(|p| p[2] == 0.));
                assert!(points[8..].iter().all(|p| p[2] == height / 1000.));
                let graph: formo_api::MeshTopology = serde_json::from_value(raw.clone()).unwrap();
                // A free sheet turns its fixed cap or its moved cap over.
                // The attached center always keeps the original orientation.
                let up = |index: usize| {
                    let ring = &graph.faces[index][0];
                    let [a, b, c] = [0, 1, 2].map(|i| points[ring[i]]);
                    (b[0] - a[0]) * (c[1] - a[1]) > (b[1] - a[1]) * (c[0] - a[0])
                };
                assert!(up(1 - face));
                assert_eq!(up(face), !band || height < 0.);
                if band || keep {
                    assert_eq!(up(2), !band || height > 0.);
                }
                let mut uses = vec![0; graph.edges.len()];
                graph.visit_edges(|u| uses[u.edge] += 1).unwrap();
                assert_eq!(
                    uses.iter().filter(|&&n| n == 3).count(),
                    if band || keep { 4 } else { 0 }
                );
                assert_eq!(
                    uses.iter().filter(|&&n| n == 1).count(),
                    if band { 0 } else { 4 }
                );
                let saved = doc.export_fm();
                let mut reopened = Document::from_fm(&saved).unwrap();
                let id = &run["events"][0]["changes"]["created"][0];
                let result = ok(&mut reopened, "query", json!([read(&json!({"id":id}))]));
                assert_eq!(&result["results"][0], &res[3]);
                ok(&mut doc, "undo", json!([]));
                assert_eq!(doc.export_fm(), empty);
                ok(&mut doc, "redo", json!([]));
                assert_eq!(doc.export_fm(), saved);
            }
        }
    }
}

#[test]
fn reject_non_partitions_and_honor_every_layer_even_in_one_batch() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let target = json!({"ref":"r"});
    let pull = json!({"op":"edit_topology","target":target,"edit":{"kind":"pull_face","face":0,"distance":3000}});
    let band = offset(&target, 200.);
    let seam = json!({"op":"edit_topology","target":target,"edit":{"kind":"split_face","face":0,"vertices":[0,2]}});
    for op in [json!([rect(), pull]), json!([rect(), band, pull, pull])] {
        let res = send(&mut doc, "apply", op);
        assert_eq!(res["error"]["code"], "pull_scope", "{res}");
        assert_eq!(doc.export_fm(), empty);
    }
    // A straight division is a valid local support. Lifting one side
    // keeps the other triangle and the original diagonal.
    let divided = ok(
        &mut doc,
        "preview",
        json!([rect(), seam, pull, read(&target)]),
    );
    let half = &divided["results"][3]["definitions"][0];
    assert_eq!(half["faces"].as_array().unwrap().len(), 6);
    assert_eq!(doc.export_fm(), empty);
    let lock = json!({"op":"set_layer_state","name":"边线","locked":true});
    let painted = json!({"op":"edit_topology","target":target,"edit":{"kind":"set_attributes",
        "attributes":{"edges":[{"edge":0,"layer":"边线"}]}}});
    let define = json!({"op":"define_layer","name":"边线"});
    for op in [
        json!([define, rect(), painted, lock, band]),
        json!([define, rect(), painted, band, lock, pull]),
    ] {
        let res = send(&mut doc, "apply", op);
        assert_eq!(res["error"]["code"], "layer", "{res}");
        assert_eq!(doc.export_fm(), empty);
    }
}

#[test]
fn tilted_band_either_supports_a_pull_or_refuses_the_inexact_partition() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let target = json!({"ref":"r"});
    let wall = |a: f64| {
        json!({"op":"build_mesh","as":"r","mesh":{
        "points":[[a,a,0],[a+5000.,a+12000.,0],[a+5000.,a+12000.,3000],[a,a,3000]],
        "faces":[[[0,1,2,3]]] }})
    };
    let failed = send(
        &mut doc,
        "apply",
        json!([wall(1500000.), offset(&target, 200.71)]),
    );
    assert_eq!(failed["error"]["code"], "precision", "{failed}");
    assert_eq!(doc.export_fm(), empty);
    for distance in [200.71, -200.71] {
        let band = usize::from(distance < 0.);
        let pull = json!({"op":"edit_topology","target":target,"edit":{
            "kind":"pull_face","face":band,"distance":1300}});
        let result = ok(
            &mut doc,
            "preview",
            json!([wall(0.), offset(&target, distance), pull, read(&target)]),
        );
        let graph = &result["results"][3]["definitions"][0];
        let points: Vec<[f64; 3]> = serde_json::from_value(graph["points"].clone()).unwrap();
        for p in &points[4..8] {
            let u = (p[0] * 5. + p[1] * 12.) / 13.;
            let d = distance / 1000.;
            assert!((u - d).abs() < 1e-6 || (u + d - 13.).abs() < 1e-6);
            assert!((p[2] - d).abs() < 1e-6 || (p[2] + d - 3.).abs() < 1e-6);
        }
        for p in &points[8..] {
            assert!((p[0] * 12. - p[1] * 5. - 16.9).abs() < 1e-5);
        }
    }
}

#[test]
fn shallow_corner_must_not_become_a_bevel_or_replace_a_lost_segment() {
    let mut doc = Document::default();
    let target = json!({"ref":"r"});
    let roof = json!({"op":"polygon","as":"r","vertices":[[0,0],[8000,0],[8000,6000],[4000,6100],[0,6000]]});
    let result = ok(
        &mut doc,
        "preview",
        json!([roof, offset(&target, -200.), read(&target)]),
    );
    let graph = &result["results"][2]["definitions"][0];
    let points: Vec<[f64; 3]> = serde_json::from_value(graph["points"].clone()).unwrap();
    assert_eq!(points.len(), 10);
    assert!(points.iter().any(
        |&[x, y, _]| (x - 4.).abs() < 1e-6 && (y - 6.1 - 0.2 * 1.000625f64.sqrt()).abs() < 1e-6
    ));
    let notch = json!({"op":"polygon","as":"r","vertices":[[0,0],[4000,100],[8000,0],[8000,5950],[7950,6000],[0,6000]]});
    let failed = send(&mut doc, "apply", json!([notch, offset(&target, 200.)]));
    assert_eq!(failed["error"]["code"], "offset", "{failed}");
    assert_eq!(failed["events"], json!([]));
}

#[test]
fn a_hole_is_owned_by_one_region_even_when_it_is_inside_the_band() {
    let mut doc = Document::default();
    let target = json!({"ref":"r"});
    let slab = |x: u32| {
        json!({"op":"polygon","as":"r","vertices":[[0,0],[8000,0],[8000,6000],[0,6000]],
        "holes":[[[50,1000],[x,1000],[x,1500],[50,1500]],[[1000,1000],[1200,1000],[1200,1500],[1000,1500]]]})
    };
    for face in [0, 1] {
        let pull = json!({"op":"edit_topology","target":target,"edit":{
            "kind":"pull_face","face":face,"distance":3000}});
        let result = ok(
            &mut doc,
            "preview",
            json!([
                slab(150),
                offset(&target, 200.),
                read(&target),
                pull,
                read(&target)
            ]),
        );
        let flat = &result["results"][2]["definitions"][0];
        let raised = &result["results"][4]["definitions"][0];
        assert_eq!(flat["faces"][0].as_array().unwrap().len(), 3);
        assert_eq!(flat["faces"][1].as_array().unwrap().len(), 2);
        assert_eq!(
            raised["faces"].as_array().unwrap().len(),
            if face == 0 { 15 } else { 10 }
        );
    }
    let failed = send(&mut doc, "apply", json!([slab(200), offset(&target, 200.)]));
    assert_eq!(failed["error"]["step"], 1);
    assert_eq!(failed["events"], json!([]));
}

#[test]
fn inner_and_outer_walls_face_free_space_on_both_sides_of_the_ground_plane() {
    let mut doc = Document::default();
    let target = json!({"ref":"r"});
    let slab = json!({"op":"polygon","as":"r","vertices":[[0,0],[8000,0],[8000,6000],[0,6000]],
        "holes":[[[1000,1000],[2000,1000],[2000,2000],[1000,2000]]]});
    for offset_mm in [200., -200.] {
        for height in [3000., -3000.] {
            let pull = json!({"op":"edit_topology","target":target,"edit":{
                "kind":"pull_face","face":usize::from(offset_mm < 0.),"distance":height}});
            let mut result = ok(
                &mut doc,
                "preview",
                json!([slab, offset(&target, offset_mm), pull, read(&target)]),
            );
            let graph: formo_api::MeshTopology =
                serde_json::from_value(result["results"][3]["definitions"][0].take()).unwrap();
            let d = offset_mm / 1000.;
            for (y, north) in [(d.max(0.), true), (d.min(0.), false)] {
                let mut sides = graph.faces.iter().map(|face| &face[0]).filter(|ring| {
                    ring.iter()
                        .all(|&id| (graph.points[id][1] - y).abs() < 1e-6)
                });
                let edge = sides.next().unwrap();
                assert!(sides.next().is_none());
                let [a, b, c] = [0, 1, 2].map(|i| graph.points[edge[i]]);
                let normal_y = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
                assert_eq!(normal_y.signum(), if north { 1. } else { -1. });
            }
        }
    }
}
