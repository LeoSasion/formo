// SPDX-License-Identifier: GPL-3.0-or-later
//! Original graph vs world-plane cuts. Tests use only the public entry point.
use formo_api::Reply;
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let body =
        json!({"version":1,"action":action,"steps":steps,"unit":"mm","base":doc.status().revision});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap())
}
fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = send(doc, action, steps);
    assert!(reply.ok, "{:?}", reply.error);
    serde_json::to_value(reply.results).unwrap()
}
fn preview(steps: Value) -> Value {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let value = run(&mut doc, "preview", steps);
    assert_eq!(doc.status().revision, rev);
    value
}
fn cube() -> Value {
    json!({"op":"box","size":[1000,1000,1000],"as":"cube"})
}
fn plane(origin: [i32; 3], normal: [i32; 3]) -> Value {
    json!({"origin":origin,"normal":normal})
}
fn cut(planes: Vec<Value>) -> Value {
    json!({"op":"intersect_planes","targets":[{"ref":"cube"}],"planes":planes})
}
fn n(v: &Value) -> usize {
    v.as_array().unwrap().len()
}
fn close(value: &Value, x: f64) {
    assert!((value.as_f64().unwrap() - x).abs() < 1e-9, "{value} != {x}");
}

#[test]
fn compact_inspection_keeps_hole_indices_and_counts_duplicates_only_once_for_walls() {
    let report = preview(json!([
        {"op":"build_mesh","as":"holes","mesh":{
           "points":[[0,0,0],[8000,0,0],[8000,8000,0],[0,8000,0],
                     [1000,1000,0],[1000,2000,0],[2000,2000,0],[2000,1000,0],
                     [5000,5000,0],[5000,6000,0],[6000,6000,0],[6000,5000,0]],
           "faces":[[[0,1,2,3],[4,5,6,7],[8,9,10,11]],
                    [[2,3,0,1],[9,10,11,8],[5,6,7,4]]]}},
        {"op":"make_component","target":{"ref":"holes"}},
        {"op":"instance","as":"other","target":{"ref":"holes"},"origin":[15000,0,0]},
        {"op":"mirror","target":{"ref":"other"},"axis":"y"},
        {"op":"inspect_skin","targets":[{"ref":"holes"},{"ref":"other"}]},
        {"op":"read_meshes","targets":[{"ref":"holes"},{"ref":"other"}]}
    ]));
    let skin = &report[4];
    assert_eq!(skin["instances"], report[5]["instances"]);
    assert_eq!(n(&skin["definitions"]), 1);
    let d = &skin["definitions"][0];
    assert_eq!(d["edges"], 12);
    assert_eq!(d["duplicate_faces"], json!([1]));
    assert_eq!(d["same_direction"], json!((0..12).collect::<Vec<_>>()));
    assert_eq!(d["boundary"], json!([]));
    assert!(d.get("internal_walls").is_none());
    assert!(d.get("points").is_none());
}

#[test]
fn compact_inspection_still_charges_the_entire_input_before_publication() {
    for op in ["inspect_skin", "read_mesh_attributes"] {
        let mut doc = Document::default();
        let rev = doc.status().revision;
        let mut steps =
            vec![json!({"op":"cylinder","as":"many","segments":2048,"radius":800,"height":2400})];
        steps.extend(vec![json!({"op":op,"targets":[{"ref":"many"}]}); 5]);
        let failed = send(&mut doc, "apply", Value::Array(steps));
        assert_eq!(failed.error.unwrap().code, "limit", "{op}");
        assert!(!failed.ok && failed.results.is_empty() && failed.events.is_empty());
        assert_eq!(doc.status().revision, rev);
        assert!(!send(&mut doc, "undo", json!([])).ok);
    }
}

#[test]
fn repeated_warm_spatial_queries_charge_each_projection_and_rollback() {
    let mut doc = Document::default();
    let created = send(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","segments":2048,"radius":800,"height":2400}
        ]),
    );
    let id = &created.events[0].changes.created[0];
    let ray = json!({"op":"cast_rays","targets":[{"id":id}],
        "rays":[{"origin":[0,0,3000],"direction":[0,0,-1]}]});
    let before = doc.export_fm();
    let warm = run(&mut doc, "query", json!([ray]));
    assert_eq!(warm[0]["items"][0]["id"], *id);
    let mut steps = vec![json!({"op":"rectangle","size":[100,100]})];
    steps.extend(vec![ray.clone(); 9]);
    let failed = send(&mut doc, "apply", Value::Array(steps));
    let err = failed.error.unwrap();
    assert_eq!(err.code, "limit");
    assert_eq!(err.step, Some(9));
    assert!(!failed.ok && failed.events.is_empty() && failed.results.is_empty());
    assert_eq!(doc.status().revision, created.revision);
    assert_eq!(doc.export_fm(), before);
    assert_eq!(run(&mut doc, "query", json!([ray])), warm);
    assert!(send(&mut doc, "undo", json!([])).ok);
    assert!(!send(&mut doc, "undo", json!([])).ok);
}

#[test]
fn repeated_skin_queries_keep_source_budget_and_check_read_access() {
    let mut doc = Document::default();
    let created = send(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","segments":2048,"radius":800,"height":2400}
        ]),
    );
    let id = &created.events[0].changes.created[0];
    let q = json!({"op":"inspect_skin","targets":[{"id":id}]});
    let first = run(&mut doc, "query", json!([q]));
    let request = json!({"version":1,"action":"query","steps":[q]});
    let denied = doc.execute_json(Access::default(), &serde_json::to_vec(&request).unwrap());
    assert!(!denied.ok && denied.results.is_empty());
    let four = run(&mut doc, "query", Value::Array(vec![q.clone(); 4]));
    assert_eq!(four.as_array().unwrap(), &vec![first[0].clone(); 4]);
    let rev = doc.status().revision;
    let mut steps = vec![json!({"op":"rectangle","size":[10,30]})];
    steps.extend(vec![q; 5]);
    let reply = send(&mut doc, "apply", Value::Array(steps));
    assert_eq!(reply.error.unwrap().code, "limit");
    assert_eq!(doc.status().revision, rev);
    assert!(reply.results.is_empty() && reply.events.is_empty());
}

#[test]
fn native_skin_follows_staged_edits_property_only_stamps_and_replay() {
    let mut doc = Document::default();
    let points: Vec<_> = (0..=128)
        .flat_map(|x| [[x * 10, 0, 0], [x * 10, 10, 0]])
        .collect();
    let faces: Vec<_> = (0..256)
        .step_by(2)
        .map(|i| [[i, i + 2, i + 3, i + 1]])
        .collect();
    let created = send(
        &mut doc,
        "apply",
        json!([
            {"op":"build_mesh","mesh":{"points":points,"faces":faces}}
        ]),
    );
    let target = json!({"id":created.events[0].changes.created[0]});
    let query = json!({"op":"inspect_skin","targets":[target]});
    let check = |doc: &mut Document| {
        let response = run(
            doc,
            "query",
            json!([query,query,{"op":"read_meshes","targets":[target]}]),
        );
        assert_eq!(response[0], response[1]);
        assert_eq!(response[0]["instances"], response[2]["instances"]);
        response[0].clone()
    };
    let before = check(&mut doc);
    let hide = json!({"op":"edit_topology","target":target,"expected":before["instances"][0]["handle"],
        "edit":{"kind":"set_attributes","attributes":{"faces":[{"face":20,"hidden":true}]}}});
    let edit = run(&mut doc, "apply", json!([hide, query]));
    let painted = check(&mut doc);
    assert_eq!(painted, edit[1]);
    assert_eq!(painted["definitions"], before["definitions"]);
    assert_ne!(painted["instances"], before["instances"]);
    let split = json!({"op":"edit_topology","target":target,"expected":painted["instances"][0]["handle"],
        "edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
    let failed = send(&mut doc, "apply", json!([split, query, hide]));
    assert!(!failed.ok && failed.results.is_empty() && failed.events.is_empty());
    assert_eq!(check(&mut doc), painted);
    let staged = run(&mut doc, "apply", json!([query, split, query]));
    let changed = check(&mut doc);
    assert_eq!(staged[0], painted);
    assert_eq!(staged[2], changed);
    assert_ne!(changed["definitions"], painted["definitions"]);
    for (action, expected) in [
        ("undo", &painted),
        ("undo", &before),
        ("redo", &painted),
        ("redo", &changed),
    ] {
        run(&mut doc, action, json!([]));
        assert_eq!(&check(&mut doc), expected);
    }
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(check(&mut reopened), changed);
}

#[test]
fn scoped_snap_and_attributes_share_one_original_graph_even_for_nonmanifold_edges() {
    let mut doc = Document::default();
    let target = json!({"ref":"mixed"});
    let setup = json!([
        {"op":"define_layer","name":"Line"},
        {"op":"build_mesh","as":"mixed","mesh":{
            "points":[[0,0,0],[2000,0,0],[0,300,0],[0,0,700],[0,-500,0],
                      [4000,0,0],[4000,500,0]],
            "edges":[[0,1],[5,6]],"faces":[[[0,1,2]],[[1,0,3]],[[0,1,4]]]},
         "attributes":{"edges":[{"edge":0,"layer":"Line"},{"edge":1,"layer":"Line"}],
                       "faces":[{"face":0,"hidden":true},{"face":2,"hidden":true}]}},
        {"op":"snap_points","targets":[target],"points":[[1000,0,0]],"tolerance":0,"with_handles":true},
        {"op":"adjacency","target":target,"elements":[{"kind":"edge","index":0},
            {"kind":"face","index":0}],"with_attributes":true}
    ]);
    let data = run(&mut doc, "apply", setup);
    let handle = &data[2]["targets"][0];
    let hit = &data[2]["items"][0];
    assert_eq!(hit["target"], 0);
    assert_eq!(hit["edge"], 0);
    assert_eq!(data[3]["handle"], *handle);
    assert_eq!(data[3]["items"][0]["faces"], json!([0, 1, 2]));
    assert_eq!(
        data[3]["attributes"],
        json!({
            "edges":[{"edge":0,"layer":"Line"}],
            "faces":[{"face":0,"hidden":true},{"face":2,"hidden":true}]
        })
    );
    let target = json!({"id":hit["id"]});
    let request = json!([{"op":"adjacency","target":target,"expected":handle,
        "elements":[{"kind":"edge","index":1}],"with_attributes":true}]);
    let bytes = doc.export_fm();
    let mut reopened = Document::from_fm(&bytes).unwrap();
    let read = run(&mut reopened, "query", request.clone());
    assert_eq!(
        read[0]["attributes"],
        json!({"edges":[{"edge":1,"layer":"Line"}]})
    );
    assert_eq!(read, run(&mut doc, "query", request));
    assert_eq!(doc.export_fm(), bytes);
}

#[test]
fn oblique_and_boundary_cases_preserve_original_vertices_and_faces() {
    let mid = [500; 3];
    let planes = vec![
        plane(mid, [1; 3]),
        plane(mid, [-1; 3]),
        plane([0; 3], [1; 3]),
        plane([0; 3], [0, 0, -1]),
        plane([0; 3], [1, 1, 0]),
        plane([2000; 3], [0, 0, 1]),
        plane([0; 3], [1, -1, 0]),
        plane([0, 0, 1000], [1; 3]),
    ];
    let rows = preview(json!([cube(),cut(planes),{"op":"read_meshes","targets":[{"ref":"cube"}]}]));
    assert_eq!(rows[1]["targets"][0], rows[2]["instances"][0]["handle"]);
    let items = &rows[1]["items"];
    for (i, (points, segments, coplanar)) in [
        (6, 6, 0),
        (6, 6, 0),
        (1, 0, 0),
        (4, 4, 1),
        (2, 1, 0),
        (0, 0, 0),
        (4, 4, 0),
        (3, 3, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let g = &items[i]["cuts"][0];
        assert_eq!(n(&g["points"]), points, "{i} {g}");
        assert_eq!(n(&g["segments"]), segments, "{i} {g}");
        assert_eq!(n(&g["coplanar_faces"]), coplanar);
        assert_eq!(n(&g["ambiguous_faces"]), 0);
        for point in g["points"].as_array().unwrap() {
            assert_eq!(
                point["source"]["kind"],
                if i < 2 { "edge" } else { "vertex" }
            );
        }
        let contour = &g["contours"][0];
        match i {
            0 | 1 => {
                close(&contour["length_m"], 3. * 2f64.sqrt());
                close(&contour["signed_area_m2"], 0.75 * 3f64.sqrt());
            }
            7 => close(&contour["signed_area_m2"], 0.5 * 3f64.sqrt()),
            _ => assert!(g.get("contours").is_none()),
        }
    }
}

#[test]
fn holes_have_opposite_sign_and_vertical_sections_stay_disjoint() {
    let source: Value =
        serde_json::from_str(include_str!("../../../examples/model/plane-sections.json")).unwrap();
    let mut steps = source["steps"].as_array().unwrap().clone();
    steps.push(json!({"op":"section","target":{"ref":"slab"},"z":3125}));
    let rows = preview(Value::Array(steps));
    let items = &rows[2]["items"];
    let horizontal = &items[0]["cuts"][0];
    assert_eq!(n(&horizontal["segments"]), 8);
    let loops = horizontal["contours"].as_array().unwrap();
    assert_eq!(loops.len(), 2);
    let areas: Vec<_> = loops
        .iter()
        .map(|l| l["signed_area_m2"].as_f64().unwrap())
        .collect();
    assert!(areas.contains(&24.) && areas.contains(&-4.));
    close(&rows[4]["area_m2"], areas.iter().sum());
    close(
        &rows[4]["perimeter_m"],
        loops.iter().map(|l| l["length_m"].as_f64().unwrap()).sum(),
    );
    for (i, mut widths) in [(1, [1., 1.]), (4, [2f64.sqrt(), 1.5 * 2f64.sqrt()])] {
        let g = &items[i]["cuts"][0];
        let Some(contours) = g["contours"].as_array() else {
            panic!("section {i} missing loops: {g}")
        };
        assert_eq!(contours.len(), 2);
        let mut ordered: Vec<_> = contours.iter().collect();
        ordered.sort_by(|a, b| {
            a["length_m"]
                .as_f64()
                .unwrap()
                .total_cmp(&b["length_m"].as_f64().unwrap())
        });
        widths.sort_by(f64::total_cmp);
        for (contour, factor) in ordered.into_iter().zip(widths) {
            close(&contour["signed_area_m2"], 0.25 * factor);
            close(&contour["length_m"], 0.5 + 2. * factor);
        }
    }
    // x+y = 5 passes along two vertical hole edges. The original edges
    // retain their stored directions and do not become oriented chords.
    let diagonal = &items[2]["cuts"][0];
    assert!(diagonal.get("contours").is_none());
    assert_eq!(
        diagonal["segments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["source"]["kind"] == "edge")
            .count(),
        2
    );
    assert_eq!(n(&diagonal["segments"]), 8);
    assert_eq!(items[3]["cuts"][0]["coplanar_faces"], json!([1]));
    let cap = &rows[3]["items"][0];
    assert_eq!(n(&cap["faces"]), 8);
    assert_eq!(n(&cap["edges"]), 8);
    assert_eq!(n(&cap["vertices"]), 8);
    for (i, u) in cap["uses"].as_array().unwrap().iter().enumerate() {
        assert_eq!(u["ring"], i / 4);
        assert_eq!(u["corner"], i % 4);
    }
    assert_eq!(rows[2]["targets"][0], rows[3]["handle"]);
}

#[test]
fn concave_profile_hole_edge_and_original_split_stay_explicit() {
    let u = json!({"op":"polygon","as":"cube",
        "vertices":[[0,0],[6000,0],[6000,4000],[4000,4000],[4000,1000],[2000,1000],[2000,4000],[0,4000]]});
    let planes = [2000, 1000, 0].map(|y| plane([0, y, 0], [0, 1, 0]));
    let rows = preview(json!([u, cut(planes.into())]));
    for (i, (points, edges, faces)) in [(4, 0, 2), (4, 1, 2), (2, 1, 0)].into_iter().enumerate() {
        let g = &rows[1]["items"][i]["cuts"][0];
        assert_eq!(n(&g["points"]), points);
        assert_eq!(n(&g["segments"]), edges + faces);
        let c = g["segments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["source"]["kind"] == "edge")
            .count();
        assert_eq!(c, edges);
        assert!(g.get("contours").is_none());
    }
    let split = json!({"op":"build_mesh","as":"cube","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
        "faces":[[[0,1,2]],[[0,2,3]]] }});
    let rows = preview(json!([
        split,
        cut(vec![
            plane([0, 500, 0], [0, 1, 0]),
            plane([0; 3], [1, -1, 0])
        ])
    ]));
    let g = &rows[1]["items"][0]["cuts"][0];
    assert_eq!(n(&g["points"]), 3);
    assert_eq!(n(&g["segments"]), 2);
    let edge = &rows[1]["items"][1]["cuts"][0];
    assert_eq!(n(&edge["segments"]), 1);
    assert_eq!(edge["segments"][0]["source"]["kind"], "edge");
}

#[test]
fn metres_millimetres_and_scaled_normals_describe_the_same_intersections() {
    let mut document = Document::default();
    let built = run(&mut document, "apply", json!([cube()]));
    let id = &built[0]["object"]["id"];
    assert!(id.is_string());
    let mut previous = None;
    for (unit, scale) in [("m", 1.), ("mm", 1000.)] {
        for n in [1e-300, 1., 1e300] {
            let query = json!({"action":"query","version":1,"unit":unit,"steps":[{
                "op":"intersect_planes","targets":[{"id":id}],"planes":[
                    {"origin":[0,0,0.5*scale],"normal":[0,0,n]}
                ],"tolerance":0.001*scale
            }]});
            let reply = document.execute_json(Access::OWNER, &serde_json::to_vec(&query).unwrap());
            assert!(reply.ok, "{:?}", reply.error);
            if let Some(old) = previous.replace(reply.results.clone()) {
                assert_eq!(old, reply.results);
            }
        }
    }
}

#[test]
fn warped_face_has_crossings_but_no_inferred_chords() {
    // The model accepts this 0.04 mm deviation in an authored quad.
    let mesh = json!({"op":"build_mesh","as":"cube","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,1000,0.04],[0,1000,0]],
        "faces":[[[0,1,2,3]]]}});
    let rows = preview(json!([mesh, cut(vec![plane([500, 0, 0], [1, 0, 0])])]));
    let g = &rows[1]["items"][0]["cuts"][0];
    assert_eq!(n(&g["points"]), 2);
    assert_eq!(n(&g["segments"]), 0);
    assert_eq!(g["ambiguous_faces"], json!([0]));
    assert!(g.get("contours").is_none());
}

#[test]
#[ignore = "release-only typed and JSON stages with FORMO_SECTIONS_LOG"]
fn typed_sections() {
    typed_probes("FORMO_SECTIONS_LOG", |targets| {
        let levels: Vec<_> = (0..12)
            .map(|i| plane([0, 125 + 55 * i, 0], [0, 3, 0]))
            .collect();
        let edges: Vec<_> = (0..16).map(|i| json!({"kind":"edge","index":i})).collect();
        let level = plane([0, 0, 1000], [0, 0, 1]);
        let query =
            |planes: Value| json!({"op":"intersect_planes","targets":targets,"planes":planes});
        let adjacency =
            |elements: Value| json!({"op":"adjacency","target":targets[0],"elements":elements});
        vec![
            ("vertical", query(json!([levels[0]])), 1, 4),
            ("twelve", query(json!(levels)), 12, 4),
            ("horizontal", query(json!([level])), 1, 768),
            ("edges", adjacency(json!(edges)), 16, 2),
            ("cap", adjacency(json!([{"kind":"face","index":0}])), 1, 768),
        ]
    });
}

#[test]
#[ignore = "release-only typed and JSON stages with FORMO_CONTAINMENT_LOG"]
fn typed_containment() {
    typed_probes("FORMO_CONTAINMENT_LOG", |targets| {
        let points: Vec<_> = (0i32..128)
            .map(|i| {
                let center = 3000 * (i / 4 % 2);
                let y = 27 + (i * 31) % 250;
                [
                    [center + 312, y, 1000],
                    [center - 312, y, 2000],
                    [center + 1400, y, 1000],
                    [center + 870, 870, 1000],
                ][(i % 4) as usize]
            })
            .collect();
        let far: Vec<_> = points.iter().map(|&[x, y, _]| [x, y, 5000]).collect();
        let classify = |probes: &[[i32; 3]], handles: bool| json!({"op":"classify_points","targets":targets,"points":probes,"with_handles":handles});
        let section = |output: &str| json!({"op":"intersect_planes","planes":[plane([0,0,1000],[0,0,1])],"targets":targets,"output":output});
        vec![
            ("mixed16", classify(&points[..16], false), 16, 2),
            ("mixed128", classify(&points, false), 128, 2),
            ("far128", classify(&far, false), 128, 2),
            ("handles", classify(&points[..16], true), 16, 2),
            ("graph", section("graph"), 1, 768),
            ("measures", section("measures"), 1, 768),
        ]
    });
}

#[test]
#[ignore = "release-only typed and JSON stages with FORMO_INTERSECTIONS_LOG"]
fn typed_intersections() {
    typed_probes("FORMO_INTERSECTIONS_LOG", |targets| {
        let cap = |target: usize| json!({"kind":"face","target":target,"index":0});
        let line = |points: [[i32; 3]; 2]| json!({"kind":"line","points":points});
        let query =
            |pairs: Value| json!({"op":"intersect_elements","targets":targets,"pairs":pairs});
        let (mut hits, mut chords, mut guides) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..128 {
            let (x, y) = (3000 * (i % 2) + 312, 27 + (i * 31) % 250);
            let vertical = line([[x, y, -100], [x, y, 2100]]);
            let horizontal = line([[0, y, 0], [1, y, 0]]);
            hits.push(json!([cap((i % 2) as usize), vertical]));
            chords.push(json!([cap((i % 2) as usize), horizontal]));
            guides.push(json!([vertical, horizontal]));
        }
        vec![
            ("pierce1", query(json!([hits[0]])), 1, 2),
            ("pierce128", query(json!(hits)), 128, 2),
            ("chords16", query(json!(chords[..16])), 16, 2),
            ("cap", query(json!([[cap(0), cap(0)]])), 1, 2),
            ("separate", query(json!([[cap(0), cap(1)]])), 1, 2),
            (
                "guides128",
                json!({"op":"intersect_elements","pairs":guides}),
                128,
                0,
            ),
        ]
    });
}

type Probe = (&'static str, Value, usize, usize);

fn typed_probes(key: &str, queries: impl FnOnce(&Value) -> Vec<Probe>) {
    use formo_api::{Outcome, Request};
    use std::{hint::black_box, io::Write, time::Instant};
    assert!(!black_box(cfg!(debug_assertions)));
    let mut log = std::fs::File::create_new(std::env::var_os(key).unwrap()).unwrap();
    let mut doc = Document::default();
    let initial = send(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","as":"p","radius":1000,"height":2000,"segments":768},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[3000,0,0]}
        ]),
    );
    assert!(initial.ok);
    let first = serde_json::to_value(initial).unwrap();
    let ids = &first["events"][0]["changes"]["created"];
    let targets = json!([{"id":ids[0]},{"id":ids[1]}]);
    for (name, step, rows, count) in queries(&targets) {
        let req: Request = serde_json::from_value(json!({"version":1,"unit":"mm","action":"query",
            "base":doc.status().revision,"steps":[step]}))
        .unwrap();
        let mut expected = None;
        let mut durations: [Vec<Value>; 3] = Default::default();
        let mut length = 0;
        for run in 0..10 {
            let request = req.clone();
            let start = Instant::now();
            let reply = doc.execute(Access::OWNER, black_box(request));
            let kernel = start.elapsed();
            let start = Instant::now();
            let bytes = serde_json::to_vec(black_box(&reply)).unwrap();
            let encode = start.elapsed();
            let start = Instant::now();
            let restored: Reply = serde_json::from_slice(black_box(&bytes)).unwrap();
            let decode = start.elapsed();
            assert!(reply.ok && reply.events.is_empty() && reply.revision == doc.status().revision);
            assert_eq!(restored, reply);
            match &reply.results[0] {
                Outcome::ElementIntersections { items, targets } => {
                    use formo_api::PairIntersection::*;
                    assert_eq!(targets.len(), count);
                    assert_eq!(items.len(), rows);
                    for (i, item) in items.iter().enumerate() {
                        match (name, item) {
                            (
                                "cap",
                                PlanarOverlap {
                                    regions, area_m2, ..
                                },
                            ) => {
                                assert_eq!(regions[0][0].len(), 768);
                                assert!(
                                    (area_m2 - 384. * (std::f64::consts::TAU / 768.).sin()).abs()
                                        < 1e-7
                                );
                            }
                            ("separate", Disjoint) => {}
                            ("chords16", Linear { segments, points }) => {
                                assert_eq!(segments.len(), 1);
                                assert!(points.is_empty());
                                for p in segments[0] {
                                    assert!(
                                        (p[1] - (27 + (i * 31) % 250) as f64 / 1000.).abs() < 1e-12
                                    );
                                    assert_eq!(p[2], 0.);
                                    assert!(
                                        ((p[0] - 3. * (i % 2) as f64).hypot(p[1]) - 1.).abs()
                                            < 9e-6
                                    );
                                }
                            }
                            (
                                "pierce1" | "pierce128" | "guides128",
                                Linear { points, segments },
                            ) => {
                                assert!(segments.is_empty());
                                assert_eq!(points.len(), 1);
                                assert!(
                                    (points[0][0] - (3000 * (i % 2) + 312) as f64 / 1000.).abs()
                                        < 1e-12
                                );
                                assert!(
                                    (points[0][1] - (27 + (i * 31) % 250) as f64 / 1000.).abs()
                                        < 1e-12
                                );
                                assert_eq!(points[0][2], 0.);
                            }
                            _ => panic!("unexpected {name} result {i}: {item:?}"),
                        }
                    }
                }
                Outcome::PlaneSections { items, targets, .. } => {
                    assert_eq!(targets.len(), 2);
                    assert_eq!(items.len(), rows);
                    for item in items {
                        assert_eq!(item.cuts.len(), 2);
                        for g in &item.cuts {
                            assert_eq!(g.points.len(), count);
                            assert_eq!(g.segments.len(), count);
                            assert_eq!(g.contours.as_ref().unwrap().len(), 1);
                            assert!(g.contours.as_ref().unwrap()[0].signed_area_m2 > 0.);
                        }
                    }
                }
                Outcome::Adjacency { items, .. } => {
                    assert_eq!(items.len(), rows);
                    assert!(items.iter().all(|i| i.uses.len() == count));
                }
                Outcome::PlaneMeasures { items, targets, .. } => {
                    assert_eq!(targets.len(), 2);
                    assert_eq!(items.len(), rows);
                    for item in items {
                        assert_eq!(item.cuts.len(), 2);
                        for g in &item.cuts {
                            assert_eq!(g.points, count);
                            assert_eq!(g.segments, count);
                            let contours = g.contours.as_ref().unwrap();
                            assert_eq!(contours.len(), 1);
                            assert_eq!(contours[0].segments, count);
                            assert!(contours[0].signed_area_m2 > 0.);
                        }
                    }
                }
                Outcome::PointClasses { items, targets, .. } => {
                    use formo_api::PointRelation::*;
                    assert_eq!(targets.len(), count);
                    assert_eq!(items.len(), rows);
                    assert!(targets
                        .iter()
                        .all(|t| t.stamp.is_some() == (name == "handles")));
                    for (i, item) in items.iter().enumerate() {
                        assert_eq!(item.relations.len(), count);
                        let active = i / 4 % 2;
                        assert_eq!(item.relations[1 - active], Outside);
                        let next = &item.relations[active];
                        match (name, i % 4) {
                            ("far128", _) => assert_eq!(*next, Outside),
                            (_, 0) => assert_eq!(*next, Inside),
                            (_, 1) => assert!(
                                matches!(next, Boundary{nearest} if nearest.ties==1 && nearest.hit.distance_m==0. && nearest.hit.target==active)
                            ),
                            _ => assert_eq!(*next, Outside),
                        }
                    }
                }
                _ => panic!("unexpected outcome"),
            }
            let stable = &reply == expected.get_or_insert_with(|| reply.clone());
            length = bytes.len();
            if run > 0 {
                for (samples, elapsed) in durations.iter_mut().zip([kernel, encode, decode]) {
                    samples.push(json!({"ns":elapsed.as_nanos(),"stable":stable}));
                }
            }
        }
        for (kind, samples) in ["execute", "encode", "decode"].into_iter().zip(durations) {
            writeln!(log,"{}",json!({"case":format!("typed.{kind}.{name}"),"calls":1,
                "values":{"rows":rows,"incidences":count,"full_reply_bytes":length},"samples":samples})).unwrap();
        }
    }
}
