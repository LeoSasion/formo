// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered drawing edits use the same mesh, handle and history across a close.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

#[path = "draw_path/inset.rs"]
mod inset;
#[path = "draw_path/linked.rs"]
mod linked;
#[path = "draw_path/local_pull.rs"]
mod local_pull;
#[path = "draw_path/punch.rs"]
mod punch;
#[path = "draw_path/seam.rs"]
mod seam;
#[path = "draw_path/span.rs"]
mod span;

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

fn read(target: &Value) -> Value {
    json!({"op":"read_meshes","targets":[target]})
}

fn start(points: Value) -> Value {
    json!({"op":"linework","as":"line","points":points})
}

fn change(edit: Value) -> Value {
    json!({"op":"edit_topology","target":{"ref":"line"},"edit":edit})
}

fn next(point: [i32; 3]) -> Value {
    change(json!({"kind":"extend_path","point":point}))
}

fn close(eye: Option<[i32; 3]>) -> Value {
    change(json!({"kind":"close_path","eye":eye}))
}

#[test]
fn close_preserves_open_edges_and_commits_the_whole_batch_once() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let target = json!({"ref":"line"});
    let contour = json!([
        start(json!([[0, 0, 0], [0, 2000, 0]])),
        next([1000, 2000, 0]),
        next([4000, 2000, 0]),
        next([4000, 0, 0]),
        read(&target),
        close(Some([0, 0, -3000])),
        read(&target),
        change(json!({"kind":"pull_face","face":0,"distance":2400})),
        read(&target)
    ]);
    let preview = ok(&mut doc, "preview", contour.clone());
    assert_eq!(preview["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
    let applied = ok(&mut doc, "apply", contour);
    assert_eq!(applied["events"].as_array().unwrap().len(), 1);
    let r = &applied["results"];
    let wire = &r[4]["definitions"][0];
    let face = &r[6]["definitions"][0];
    let raised = &r[8]["definitions"][0];
    assert_eq!(wire["faces"], json!([]));
    assert_eq!(wire["points"], face["points"]);
    assert_eq!(wire["edges"], json!([[0, 1], [1, 2], [2, 3], [3, 4]]));
    assert_eq!(
        face["edges"],
        json!([[0, 1], [1, 2], [2, 3], [3, 4], [4, 0]])
    );
    assert_eq!(face["faces"], json!([[[0, 4, 3, 2, 1]]]));
    assert_eq!(face, &preview["results"][6]["definitions"][0]);
    assert_eq!(raised["faces"].as_array().unwrap().len(), 7);
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    let id = json!({"id":applied["events"][0]["changes"]["created"][0]});
    let meshes = ok(&mut reopened, "query", json!([read(&id)]));
    assert_eq!(raised, &meshes["results"][0]["definitions"][0]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn vertical_order_uses_the_local_observer_once_and_keeps_first_corner() {
    for (eye, reverse) in [
        (None, false),
        (Some([1000, -5000, 500]), false),
        (Some([1000, 5000, 500]), true),
        (Some([1000, 0, 500]), true),
    ] {
        let mut doc = Document::default();
        let wire = start(json!([
            [0, 0, 0],
            [2000, 0, 0],
            [2000, 0, 1500],
            [0, 0, 1500]
        ]));
        let result = ok(
            &mut doc,
            "preview",
            json!([wire, close(eye), read(&json!({"ref":"line"}))]),
        );
        let face = &result["results"][2]["definitions"][0]["faces"][0][0];
        assert_eq!(
            *face,
            if reverse {
                json!([0, 3, 2, 1])
            } else {
                json!([0, 1, 2, 3])
            }
        );
    }
}

#[test]
fn malformed_or_unrelated_edges_never_turn_into_a_face() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let simple = start(json!([[0, 0, 0], [1000, 0, 0], [1000, 1000, 0]]));
    let mut branches = start(json!([
        [0, 0, 0],
        [1000, 0, 0],
        [1000, 1000, 0],
        [2000, 0, 0]
    ]));
    branches["edges"] = json!([[0, 1], [1, 2], [1, 3]]);
    for row in [
        json!([simple, next([0, 0, 0])]),
        json!([simple, close(None), next([0, 1000, 0])]),
        json!([simple, close(None), close(None)]),
        json!([simple, next([0, 1000, 1]), close(None)]),
        json!([start(json!([[0, 0, 0], [1, 2, 3]])), close(None)]),
        json!([
            start(json!([
                [0, 0, 0],
                [1000, 1000, 0],
                [0, 1000, 0],
                [1000, 0, 0]
            ])),
            close(None)
        ]),
        json!([branches, close(None)]),
        json!([branches, next([2000, 1000, 0])]),
        json!([
            simple,
            change(json!({"kind":"extend_path","point":[200000000.2,0,0]}))
        ]),
        json!([
            simple,
            change(json!({"kind":"close_path","eye":[1e15,0,0]}))
        ]),
    ] {
        let result = send(&mut doc, "apply", row.clone());
        assert_eq!(result["ok"], false, "{row}");
        assert!(result["error"]["step"].as_u64().unwrap() > 0, "{result}");
        assert_eq!(result["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn edge_split_checks_along_edge_rounding_and_preserves_redo() {
    let mut doc = Document::default();
    let target = json!({"ref":"line"});
    let split =
        |parameter: f64| change(json!({"kind":"split_edge","edge":0,"parameter":parameter}));
    let pair = |x: i32| start(json!([[x, 0, 0], [x + 1000, 0, 0]]));
    let valid = ok(
        &mut doc,
        "apply",
        json!([pair(4_096_000), split(0.5), read(&target)]),
    );
    assert_eq!(
        valid["results"][2]["definitions"][0]["points"][1],
        json!([4096.5, 0., 0.])
    );
    let saved = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    let blank = doc.export_fm();
    let revision = doc.status().revision;
    for (x, t) in [
        (2_048_000, 0.50011),
        (4_096_000, 0.0012),
        (-4_097_000, 0.9988),
    ] {
        for action in ["preview", "apply"] {
            let failed = send(&mut doc, action, json!([pair(x), split(t)]));
            assert_eq!(failed["error"]["code"], "precision", "{failed}");
            assert_eq!(failed["error"]["step"], 1);
            assert_eq!(failed["events"], json!([]));
            assert_eq!(failed["revision"], revision);
            assert_eq!(doc.export_fm(), blank);
        }
    }
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
}

fn cut(face: usize, a: (usize, f64), b: (usize, f64)) -> Value {
    json!({"kind":"cut_face","face":face,"ends":[{"edge":a.0,"parameter":a.1},{"edge":b.0,"parameter":b.1}]})
}

#[test]
fn two_snaps_split_one_face_with_one_lineage_transition_and_one_undo() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","size":[4000,2000]}]),
    );
    let id = &made["events"][0]["changes"]["created"][0];
    let target = json!({"id":id});
    let before = doc.export_fm();
    let previous = ok(
        &mut doc,
        "query",
        json!([read(&target),{
        "op":"snap_points","targets":[target],"feature":"midpoint",
        "points":[[2000,0,0],[2000,2000,0]],"with_handles":true,"tolerance":0}]),
    );
    let snap = &previous["results"][1];
    let expected = &snap["targets"][0];
    let end = |i: usize| {
        let hit = &snap["items"][i];
        (
            hit["edge"].as_u64().unwrap() as usize,
            hit["parameter"].as_f64().unwrap(),
        )
    };
    assert_eq!((end(0), end(1)), ((0, 0.5), (2, 0.5)));
    let divide = json!({"op":"edit_topology","target":target,"expected":expected,"edit":cut(0,end(0),end(1))});
    let resolve = json!({"op":"resolve_elements","target":target,"from":expected,"elements":[
        {"kind":"face","index":0},{"kind":"edge","index":0},{"kind":"edge","index":2},{"kind":"edge","index":3},
        {"kind":"vertex","index":0},{"kind":"vertex","index":1},{"kind":"vertex","index":2},{"kind":"vertex","index":3}]});
    let query = json!([read(&target),resolve,{"op":"inspect","target":target}]);
    let steps = json!([divide, query[0], query[1], query[2]]);
    let dry = ok(&mut doc, "preview", steps.clone());
    assert_eq!(dry["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
    let failed = send(&mut doc, "apply", json!([divide, divide]));
    assert_eq!(failed["error"]["code"], "conflict");
    assert_eq!(failed["error"]["step"], 1);
    assert_eq!(failed["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
    let applied = ok(&mut doc, "apply", steps);
    assert_eq!(applied["events"].as_array().unwrap().len(), 1);
    assert_eq!(applied["results"], dry["results"]);
    let r = &applied["results"];
    let g = &r[1]["definitions"][0];
    assert_eq!(g["points"].as_array().unwrap().len(), 6);
    assert_eq!(g["edges"].as_array().unwrap().len(), 7);
    assert_eq!(g["faces"].as_array().unwrap().len(), 2);
    assert_eq!(r[3]["topology"]["area_m2"], 8.);
    let matches = &r[2]["matches"];
    for (i, targets) in [[0, 1], [0, 4], [2, 5]].iter().enumerate() {
        assert_eq!(matches[i]["state"], "ambiguous");
        assert_eq!(matches[i]["targets"], json!(targets));
    }
    assert_eq!(matches[3]["targets"], json!([3]));
    for i in 0..4 {
        let m = &matches[4 + i];
        assert_eq!(m["state"], "unique");
        let new = m["targets"][0].as_u64().unwrap() as usize;
        assert_eq!(
            g["points"][new],
            previous["results"][0]["definitions"][0]["points"][i]
        );
    }
    let saved = doc.export_fm();
    let mut reopen = Document::from_fm(&saved).unwrap();
    assert_eq!(reopen.export_fm(), saved);
    assert_eq!(
        ok(&mut reopen, "query", query)["results"],
        json!([r[1], r[2], r[3]])
    );
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn mixed_and_corner_cuts_reuse_the_existing_endpoint() {
    for (a, b, n) in [
        ((0, 0.), (2, 0.25), 5),
        ((3, 1.), (1, 1.), 4),
        ((1, 1.), (3, 1.), 4),
    ] {
        let mut doc = Document::default();
        let target = json!({"ref":"line"});
        let r = ok(
            &mut doc,
            "apply",
            json!([{"op":"rectangle","as":"line","size":[4000,2000]},
           change(cut(0,a,b)), read(&target)]),
        );
        let g = &r["results"][2]["definitions"][0];
        assert_eq!(g["points"].as_array().unwrap().len(), n);
        assert_eq!(g["edges"].as_array().unwrap().len(), n + 1);
        assert_eq!(g["faces"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn invalid_chords_preserve_the_entire_redo_branch() {
    let mut doc = Document::default();
    ok(
        &mut doc,
        "apply",
        json!([start(json!([[0, 0, 0], [1000, 0, 0]]))]),
    );
    let archived = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    let revision = doc.status().revision;
    let before = doc.export_fm();
    let rect = json!({"op":"rectangle","as":"line","size":[4000,2000]});
    for (source, edit) in [
        (rect.clone(), cut(1, (0, 0.5), (2, 0.5))),
        (rect.clone(), cut(0, (0, 0.5), (4, 0.5))),
        (rect.clone(), cut(0, (0, 0.5), (0, 0.25))),
        (rect.clone(), cut(0, (0, 0.5), (1, 0.))),
        (rect.clone(), cut(0, (0, 1.), (1, 0.))),
        (rect.clone(), cut(0, (0, 0.000001), (2, 0.5))),
        (rect.clone(), cut(0, (0, -0.01), (2, 0.5))),
        (rect, cut(0, (0, 0.5), (2, 1.1))),
        (
            json!({"op":"polygon","as":"line","vertices":[[0,0],[4000,0],[4000,1000],[1000,1000],[1000,3000],[0,3000]]}),
            cut(0, (1, 0.5), (4, 0.5)),
        ),
    ] {
        let edit = change(edit);
        for action in ["preview", "apply"] {
            let bad = send(&mut doc, action, json!([source, edit]));
            assert_eq!(bad["error"]["step"], 1, "{bad} {edit}");
            assert_eq!(bad["revision"], revision);
            assert_eq!(bad["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), archived);
}

#[test]
fn validate_cut_before_and_after_storage_rounding() {
    let mut doc = Document::default();
    let base = ok(
        &mut doc,
        "apply",
        json!([start(json!([[0, 0, 0], [1000, 0, 0]]))]),
    );
    assert!(base["ok"].as_bool().unwrap());
    let filled = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    let old = doc.export_fm();
    let revision = doc.status().revision;
    let sheet = |points: Value, rings: Value| {
        json!({"op":"build_mesh","as":"line","mesh":{
        "points":points.as_array().unwrap().iter().map(|p|[p[0].as_f64().unwrap()*1000.,p[1].as_f64().unwrap()*1000.,0.]).collect::<Vec<_>>(),
        "faces":[rings]}})
    };
    let with_hole = sheet(
        json!([
            [0, 1024],
            [2, 1024],
            [2, 1026],
            [0, 1026],
            [0.50006103515625, 1024.5],
            [1.00006103515625, 1024.75],
            [1.00006103515625, 1024.25],
            [0.50006103515625, 1024.25]
        ]),
        json!([[0, 1, 2, 3], [4, 5, 6, 7]]),
    );
    for (source, a, b, code) in [
        (
            sheet(
                json!([[0, 1024], [1, 1024.5], [2, 1025], [2, 1026], [0, 1026]]),
                json!([[0, 1, 2, 3, 4]]),
            ),
            (0, 0.24995),
            (1, 0.24995),
            "diagonal",
        ),
        (
            sheet(
                json!([[0, 0], [100, 300], [200, 600], [-100, 400]]),
                json!([[0, 1, 2, 3]]),
            ),
            (0, 0.123),
            (1, 0.5),
            "diagonal",
        ),
        (
            sheet(
                json!([[0, 1024], [10, 1024.25], [10, 1025]]),
                json!([[0, 1, 2]]),
            ),
            (0, 0.0001),
            (2, 0.9999),
            "size",
        ),
        (
            with_hole.clone(),
            (1, 0.6249847412109375),
            (3, 0.8750152587890625),
            "diagonal",
        ),
        // Intended line clears the rim but storage moves it onto the rim.
        (
            sheet(
                json!([
                    [0, 1024],
                    [2, 1024],
                    [2, 1026],
                    [0, 1026],
                    [0.5, 1024.5],
                    [1, 1024.75],
                    [1, 1024.25],
                    [0.5, 1024.25]
                ]),
                json!([[0, 1, 2, 3], [4, 5, 6, 7]]),
            ),
            (1, 0.6250152587890625),
            (3, 0.8749847412109375),
            "diagonal",
        ),
    ] {
        for (p, q) in [(a, b), (b, a)] {
            for action in ["preview", "apply"] {
                let bad = send(&mut doc, action, json!([source, change(cut(0, p, q))]));
                assert_eq!(bad["error"]["code"], code, "{source} {p:?} {q:?} {bad}");
                assert_eq!(bad["error"]["step"], 1);
                assert_eq!(bad["revision"], revision);
                assert_eq!(bad["events"], json!([]));
                assert_eq!(doc.export_fm(), old);
            }
        }
    }
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), filled);
}

fn sheet_with_edge(a: [f64; 3], b: [f64; 3]) -> Value {
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,2000,0],[0,2000,0],a,b],
        "edges":[[0,1],[1,2],[2,3],[3,0],[4,5]],
        "faces":[[[0,1,2,3]]]}})
}

#[test]
fn a_strict_cut_must_not_duplicate_or_cross_unrelated_edges() {
    for (a, b) in [
        ([2000., 500., 0.], [2000., 1500., 0.]),
        ([1000., 1000., 0.], [3000., 1000., 0.]),
        ([1000., 1000., 0.], [2000., 1000., 0.]),
    ] {
        let mut doc = Document::default();
        let blank = doc.export_fm();
        let source = sheet_with_edge(a, b);
        // Explicit authoring retains the unconnected wire, independent of a face below it.
        let original = ok(
            &mut doc,
            "preview",
            json!([source, read(&json!({"ref":"line"}))]),
        );
        assert_eq!(
            original["results"][1]["definitions"][0]["edges"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        for action in ["preview", "apply"] {
            let reply = send(
                &mut doc,
                action,
                json!([source, change(cut(0, (0, 0.5), (2, 0.5)))]),
            );
            assert_eq!(
                reply["error"]["code"], "crossing",
                "{a:?} {b:?} {}",
                reply["ok"]
            );
            assert_eq!(reply["error"]["step"], 1);
            assert_eq!(reply["events"], json!([]));
            assert_eq!(doc.export_fm(), blank);
        }
    }
}

fn joining(mut value: Value) -> Value {
    value["join_crossings"] = json!(true);
    value
}

#[test]
fn one_chord_joins_a_crossing_and_a_t_and_reuses_a_complete_collinear_span() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let mut edges = vec![
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 0],
            [4, 5],
            [6, 7],
            [8, 9],
            [10, 11],
        ];
        if reverse {
            edges[4..].reverse();
            for e in &mut edges[4..] {
                e.reverse()
            }
        }
        let source = json!({"op":"build_mesh","mesh":{
            "points":[[0,0,0],[4000,0,0],[4000,2000,0],[0,2000,0],
                [1000,500,0],[3000,500,0],[2000,1000,0],[3000,1000,0],
                [2000,1250,0],[2000,1750,0],[1000,800,0.02],[3000,800,0.02]],
            "edges":edges,"faces":[[[0,1,2,3]]]
        }});
        let created = ok(&mut doc, "apply", json!([source]));
        let target = json!({"id":created["events"][0]["changes"]["created"][0]});
        let before = doc.export_fm();
        let handles = ok(&mut doc, "query", json!([read(&target)]));
        let handle = &handles["results"][0]["instances"][0]["handle"];
        let [a, b] = if reverse { [2, 0] } else { [0, 2] };
        let split = json!({"op":"edit_topology","target":target,"expected":handle,
                "edit":joining(cut(0,(a,0.5),(b,0.5)))});
        let [horizontal, overlap, offset] = if reverse { [7, 5, 4] } else { [4, 6, 7] };
        let refs = json!({"op":"resolve_elements","target":target,"from":handle,
                "elements":[{"kind":"edge","index":horizontal},{"kind":"edge","index":overlap},
                    {"kind":"edge","index":offset},{"kind":"face","index":0}]});
        let steps = json!([split,read(&target),refs,{"op":"inspect","target":target}]);
        let preview = ok(&mut doc, "preview", steps.clone());
        assert_eq!(preview["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
        let result = ok(&mut doc, "apply", steps);
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let r = &result["results"];
        assert_eq!(r, &preview["results"]);
        let g = &r[1]["definitions"][0];
        let points = g["points"].as_array().unwrap();
        let edges = g["edges"].as_array().unwrap();
        let faces = g["faces"].as_array().unwrap();
        assert_eq!([points.len(), edges.len(), faces.len()], [15, 15, 2]);
        let at = |y: f64| {
            points
                .iter()
                .position(|p| *p == json!([2., y, 0.]))
                .unwrap()
        };
        for (y, degree) in [(0., 3), (0.5, 4), (1., 3), (1.25, 2), (1.75, 2), (2., 3)] {
            let v = json!(at(y));
            assert_eq!(
                edges
                    .iter()
                    .filter(|e| e.as_array().unwrap().contains(&v))
                    .count(),
                degree
            );
            assert!(faces.iter().all(|f| f[0].as_array().unwrap().contains(&v)));
        }
        assert_eq!(r[3]["topology"]["area_m2"], 8.);
        let refs_out = &r[2]["matches"];
        for (i, targets) in [
            json!([horizontal, 10]),
            json!([overlap]),
            json!([offset]),
            json!([0, 1]),
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(refs_out[i]["targets"], *targets);
        }
        let after = doc.export_fm();
        let mut restored = Document::from_fm(&after).unwrap();
        assert_eq!(
            ok(&mut restored, "query", json!([read(&target), refs]))["results"],
            json!([r[1], r[2]])
        );
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn uncertain_intersections_and_protected_wires_are_atomic() {
    let mut doc = Document::default();
    let crossing = || sheet_with_edge([1000., 1000., 0.], [3000., 1000., 0.]);
    let mut hidden = crossing();
    hidden["mesh"]["hidden"] = json!([4]);
    let mut soft = crossing();
    soft["mesh"]["soft"] = json!([4]);
    let mut attached = crossing();
    attached["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([1000, 1000, 1000]));
    attached["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[4, 5, 6]]));
    let mut double = crossing();
    double["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([1500, 500, 0]), json!([2500, 1500, 0])]);
    double["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([6, 7]));
    let blank = doc.export_fm();
    for source in [
        hidden,
        soft,
        attached,
        double,
        sheet_with_edge([2000., -50., 0.], [2000., 500., 0.]),
        sheet_with_edge([1999.95, 1000., 0.], [3000., 1000., 0.]),
        sheet_with_edge([2000., 1000., -500.], [2000., 1000., 500.]),
    ] {
        ok(&mut doc, "preview", json!([source]));
        for action in ["preview", "apply"] {
            let bad = send(
                &mut doc,
                action,
                json!([source, change(joining(cut(0, (0, 0.5), (2, 0.5))))]),
            );
            assert_eq!(bad["error"]["step"], 1, "{bad}");
            assert_eq!(bad["events"], json!([]));
            assert_eq!(doc.export_fm(), blank);
        }
    }
}

// At 1024 m a single f32 step is already larger than the weld tolerance.
const STEP: f64 = 1. / 8192.;
const A_WIRE: [[f64; 2]; 2] = [[1025., 0.625], [1025. + STEP, 1.625]];

fn far_sheet(y: f64, wires: &[[[f64; 2]; 2]]) -> Value {
    let mut points = vec![[1024., y], [1028., y], [1028., y + 2.], [1024., y + 2.]];
    let mut edges = vec![[0, 1], [1, 2], [2, 3], [3, 0]];
    for &wire in wires {
        edges.push([points.len(), points.len() + 1]);
        points.extend(wire);
    }
    let points = points
        .into_iter()
        .map(|[x, y]| [1000. * x, 1000. * y, 0.])
        .collect::<Vec<_>>();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"edges":edges,"faces":[[[0,1,2,3]]]}})
}

fn cannot_join(source: Value, edit: Value) {
    let mut doc = Document::default();
    let before = doc.export_fm();
    ok(&mut doc, "preview", json!([source]));
    for action in ["preview", "apply"] {
        let reply = send(
            &mut doc,
            action,
            json!([source, change(joining(edit.clone()))]),
        );
        assert_eq!(
            reply["error"]["step"], 1,
            "joined unexpected contact {source}"
        );
        assert_eq!(reply["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn crossing_gap_does_not_depend_on_source_edge_order() {
    let b = [[1025., 0.125], [1025. + STEP, 1.125]];
    for wires in [[A_WIRE, b], [b, A_WIRE]] {
        cannot_join(far_sheet(0., &wires), cut(0, (1, 0.5), (3, 0.5)));
    }
}

#[test]
fn rounding_a_split_wire_cannot_cover_a_hidden_edge() {
    let mut sheet = far_sheet(0., &[A_WIRE, [[1025., 0.75], [1025., 0.875]]]);
    sheet["mesh"]["hidden"] = json!([5]);
    cannot_join(sheet, cut(0, (1, 0.5), (3, 0.5)));
}

#[test]
fn rounding_a_joint_cannot_bend_the_seam_across_another_wire() {
    let sheet = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,3000,0],[0,3000,0],
            [125,1000,0],[875,1000,0],[233.333333,700,0],[875,700,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0],[4,5],[6,7]],
        "hidden":[5],"faces":[[[0,1,2,3]]] }});
    cannot_join(sheet, cut(0, (0, 0.), (2, 0.)));
}

#[test]
fn crossing_error_includes_both_endpoint_and_joint_rounding() {
    let sheet = far_sheet(
        1024.,
        &[[[1024.625, 1024.625], [1025.625 + STEP, 1025.625]]],
    );
    let dy = 3. * STEP / 16.;
    cannot_join(sheet, cut(0, (1, 0.5 + dy), (3, 0.5 - dy)));
}

#[test]
fn an_isolated_rounded_contact_is_usable_and_the_join_budget_is_inclusive() {
    let mut doc = Document::default();
    let target = json!({"ref":"line"});
    let steps = |source| {
        json!([
            source,
            change(joining(cut(0, (1, 0.5), (3, 0.5)))),
            read(&target)
        ])
    };
    let moved = ok(&mut doc, "preview", steps(far_sheet(0., &[A_WIRE])));
    let graph = &moved["results"][2]["definitions"][0];
    let v = graph["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|p| *p == json!([1025., 1., 0.]))
        .unwrap();
    assert_eq!(
        graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| edge.as_array().unwrap().contains(&json!(v)))
            .count(),
        4
    );
    let wires: Vec<_> = (1..=65)
        .map(|k| {
            let x = 1024. + f64::from(k) / 32.;
            [[x, 0.25], [x, 1.75]]
        })
        .collect();
    let exact = ok(&mut doc, "preview", steps(far_sheet(0., &wires[..64])));
    let graph = &exact["results"][2]["definitions"][0];
    assert_eq!(graph["faces"][0][0].as_array().unwrap().len(), 68);
    let before = doc.export_fm();
    let overflow = send(&mut doc, "apply", steps(far_sheet(0., &wires)));
    assert_eq!(overflow["error"]["code"], "limit");
    assert_eq!(overflow["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
}
