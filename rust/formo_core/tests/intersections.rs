// SPDX-License-Identifier: GPL-3.0-or-later
//! All geometry and transactions go through the public model API.
use formo_api::Reply;
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

#[test]
fn viewport_extension_cut_by_a_plane_obeys_the_carrier_bounds() {
    use formo_core::model::display::SnapLine::{Edge, Guide};
    let z = [0., 0., 3.];
    let start = [0., 0., 1.];
    let end = [2., 1., 0.];
    let guide = Guide {
        point: start,
        direction: [2., 1., -1.],
    };
    assert_eq!(guide.plane_crossing([0.; 3], z), Some(end));
    assert_eq!(guide.plane_crossing(end, [-1., 0., 1.]), Some(end));
    assert_eq!(guide.plane_crossing([0.; 3], [1., -2., 0.]), None);
    assert_eq!(guide.plane_crossing(start, [1., -2., 0.]), None);
    assert_eq!(guide.plane_crossing([0.; 3], [0.; 3]), None);
    assert_eq!(guide.plane_crossing([f64::NAN; 3], z), None);
    let previous = [-2., -1., 2.];
    for pair in [[previous, start], [start, previous]] {
        assert_eq!(Edge(pair).plane_crossing([0.; 3], z), None);
        assert_eq!(Edge(pair).plane_crossing(start, z), Some(start));
        assert_eq!(
            Edge(pair).plane_crossing([0., 0., 1.5], z),
            Some([-1., -0.5, 1.5])
        );
    }
}

#[test]
fn viewport_segment_crossing_requires_a_unique_finite_world_point() {
    use formo_core::model::display::SnapLine::Edge;
    let segment_crossing = |a, b| Edge(a).crossing(Edge(b));
    let across = [[-1., 0., 0.], [3., 0., 0.]];
    let short = [[0., -0.001, 0.], [0., 0.003, 0.]];
    let slope = [[0., -1., -1.], [1., 2., 2.]];
    let expected = segment_crossing(across, slope).unwrap();
    assert!((expected[0] - 1. / 3.).abs() < 1e-15);
    for a in [across, [across[1], across[0]]] {
        for b in [slope, [slope[1], slope[0]]] {
            assert_eq!(segment_crossing(a, b), Some(expected));
            assert_eq!(segment_crossing(b, a), Some(expected));
        }
        assert_eq!(segment_crossing(a, short), Some([0.; 3]));
        assert_eq!(segment_crossing(a, [[0.; 3], [0., 1., 0.]]), Some([0.; 3]));
        for other in [
            [[0., -1., 1e-5], [0., 1., 1e-5]],
            [[0., -2., 0.], [0., -1., 0.]],
            [[5., -1., 0.], [5., 2., 0.]],
            [[0.; 3], [1., 0., 0.]],
            [[0.; 3]; 2],
            [[-1., 0., 0.], [-1., 1., 0.]],
            [[f64::NAN, 0., 0.], [1., 2., 3.]],
        ] {
            assert!(segment_crossing(a, other).is_none(), "{other:?}");
        }
    }
}

#[test]
fn viewport_guide_crossing_uses_the_infinite_line_only_for_guides() {
    use formo_core::model::display::SnapLine::{Edge, Guide};
    let horizontal = Guide {
        point: [20., 1., 0.],
        direction: [-2., 0., 0.],
    };
    let vertical = Guide {
        point: [1., 8., 0.],
        direction: [0., 3., 0.],
    };
    let across = Edge([[-2., 1., 0.], [2., 1., 0.]]);
    for line in [across, horizontal] {
        assert_eq!(line.crossing(vertical), Some([1., 1., 0.]));
        assert_eq!(vertical.crossing(line), Some([1., 1., 0.]));
    }
    assert_eq!(across.crossing(horizontal), None);
    assert_eq!(vertical.crossing(vertical), None);
    for other in [
        Edge([[2., 1., 0.], [3., 1., 0.]]),
        Guide {
            point: [0., 0., 0.00001],
            direction: [1., 0., 0.],
        },
        Guide {
            point: [2., 0., 0.],
            direction: [0., -1., 0.],
        },
        Guide {
            point: [0.; 3],
            direction: [0.; 3],
        },
    ] {
        assert_eq!(vertical.crossing(other), None);
    }
}

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let request = json!({"version":1, "action":action,"base":doc.status().revision,"unit":"mm","steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}

fn preview(steps: Value) -> Value {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let result = send(&mut doc, "preview", steps);
    assert!(result.ok, "{:?}", result.error);
    assert!(result.events.is_empty());
    assert_eq!(doc.status().revision, rev);
    serde_json::to_value(result.results).unwrap()
}
fn example() -> Vec<Value> {
    let v: Value =
        serde_json::from_str(include_str!("../../../examples/model/intersections.json")).unwrap();
    v["steps"].as_array().unwrap().clone()
}

fn guides(kind: &str, a: [i32; 3], b: [i32; 3]) -> Value {
    json!({"kind":kind,"points":[a,b]})
}
fn segment(a: [i32; 3], b: [i32; 3]) -> Value {
    guides("segment", a, b)
}
fn line(a: [i32; 3], b: [i32; 3]) -> Value {
    guides("line", a, b)
}
fn face(k: usize) -> Value {
    json!({"kind":"face","target":k,"index":0})
}
fn only(pairs: Value) -> Value {
    json!({"op":"intersect_elements","pairs":pairs})
}
fn pair(a: Value, b: Value) -> Value {
    let mut steps = example();
    steps[3]["pairs"] = json!([[a, b], [b, a]]);
    let items = preview(json!(steps))[3]["items"].clone();
    assert_eq!(items[0], items[1]);
    items[0].clone()
}
fn panel(points: Value, id: &str) -> Value {
    let ring = (0..points.as_array().unwrap().len()).collect::<Vec<_>>();
    json!({"op":"build_mesh","as":id,"mesh":{"points":points,"faces":[[ring]]}})
}
fn two(a: Value, b: Value) -> Value {
    let q = json!({"op":"intersect_elements","targets":[{"ref":"a"},{"ref":"b"}],"pairs":[[face(0),face(1)],[face(1),face(0)]]});
    let items = preview(json!([a, b, q]))[2]["items"].clone();
    assert_eq!(items[0]["state"], items[1]["state"]);
    assert_eq!(items[0]["area_m2"], items[1]["area_m2"]);
    items[0].clone()
}

#[test]
fn open_atrium_split_into_two_chords_loose_edge_pierces_hole_subtracted() {
    let mut rows = example();
    rows.push(json!({"op":"read_meshes","targets":rows[3]["targets"]}));
    let v = preview(json!(rows));
    let result = &v[3];
    for n in 0..3 {
        assert_eq!(result["targets"][n], v[4]["instances"][n]["handle"]);
    }
    let items = &result["items"];
    assert_eq!(
        items[0]["segments"],
        json!([[[3., 0., 3.], [3., 1., 3.]], [[3., 3., 3.], [3., 4., 3.]]])
    );
    assert_eq!(items[1]["points"], json!([[1., 2., 3.]]));
    let area = &items[2];
    assert_eq!(area["state"], "planar_overlap");
    assert_eq!(area["area_m2"], 12.);
    assert_eq!(area["projection_axis"], 2);
    assert_eq!(area["regions"][0].as_array().unwrap().len(), 2);
    assert_eq!(items[3]["state"], "disjoint");
    assert_eq!(items[4]["segments"], json!([[[0., 0., 3.], [3., 0., 3.]]]));
}

#[test]
fn bounded_unbounded_skew_collinear_parallel_and_reversed_guides() {
    let along = segment([4000, 0, 0], [0; 3]);
    let beam = line([6000, 0, 0], [5000, 0, 0]);
    let cross = segment([5000, -1000, 0], [5000, 1000, 0]);
    let q = only(json!([
        [along,cross],[beam,cross],[beam,along],[beam,beam],
        [along,segment([2000,0,0],[6000,0,0])],
        [along,segment([4000,0,0],[4200,0,0])],
        [along,segment([1000,1000,1],[1000,-1000,1])],
        [beam,line([0,1000,0],[1000,1000,0])],
        [line([0;3],[1000;3]),line([0,1000,0],[1000,0,1000])],
        [beam,{"kind":"line","points":[[0,0,0.00000001],[10000,0,0.00000001]]}],
        [along,segment([2000,-1000,-1000],[2000,1000,1000])]
    ]));
    let v = preview(json!([q]));
    let rows = &v[0]["items"];
    assert_eq!(v[0]["targets"], json!([]));
    for idx in [0, 6, 7, 9] {
        assert_eq!(rows[idx]["state"], "disjoint");
    }
    assert_eq!(rows[1]["points"], json!([[5., 0., 0.]]));
    assert_eq!(rows[2]["segments"], json!([[[0., 0., 0.], [4., 0., 0.]]]));
    assert_eq!(rows[3]["state"], "coincident_lines");
    assert_eq!(rows[4]["segments"], json!([[[2., 0., 0.], [4., 0., 0.]]]));
    assert_eq!(rows[5]["points"], json!([[4., 0., 0.]]));
    assert_eq!(rows[8]["points"], json!([[0.5, 0.5, 0.5]]));
    assert_eq!(rows[10]["points"], json!([[2., 0., 0.]]));
}

#[test]
fn in_plane_guides_tangents_hole_edges_open_and_clipped_intervals() {
    let horizontal = |y| line([500, y, 3000], [501, y, 3000]);
    let f = face(0);
    let chords = pair(f.clone(), horizontal(2000));
    assert_eq!(
        chords["segments"],
        json!([[[0., 2., 3.], [2., 2., 3.]], [[4., 2., 3.], [6., 2., 3.]]])
    );
    assert_eq!(
        pair(f.clone(), horizontal(1000))["segments"],
        json!([[[0., 1., 3.], [6., 1., 3.]]])
    );
    assert_eq!(
        pair(f.clone(), horizontal(0))["segments"],
        json!([[[0., 0., 3.], [6., 0., 3.]]])
    );
    let ends = pair(f.clone(), segment([4000, 2000, 3000], [2000, 2000, 3000]));
    assert_eq!(ends["points"], json!([[2., 2., 3.], [4., 2., 3.]]));
    assert_eq!(
        pair(f.clone(), line([-500, 500, 3000], [500, -500, 3000]))["points"],
        json!([[0., 0., 3.]])
    );
    assert_eq!(
        pair(f.clone(), segment([5000, 2000, 3000], [1000, 2000, 3000]))["segments"],
        json!([[[1., 2., 3.], [2., 2., 3.]], [[4., 2., 3.], [5., 2., 3.]]])
    );
    assert_eq!(
        pair(f.clone(), line([1000, 500, 2999], [2000, 500, 2999]))["state"],
        "disjoint"
    );
    assert_eq!(
        pair(f, line([2000, 2000, 3000], [1000, 2000, 2000]))["points"],
        json!([[2., 2., 3.]])
    );
}

#[test]
fn oblique_piercing_all_dominant_axes_matches_analytic_hole_predicate() {
    let mut queries = Vec::new();
    let mut reference = Vec::new();
    for d in [
        [500, 0, 100],
        [25, -500, 50],
        [0, 0, -500],
        [-100, -250, -1000],
    ] {
        for x in [-1, 0, 1, 2, 3, 4, 5, 6, 7] {
            for y in [-1, 0, 1, 2, 3, 4, 5] {
                let p = [x * 1000, y * 1000, 3000];
                let q = |s| std::array::from_fn(|i| p[i] + s * d[i]);
                queries.push(json!([face(0), line(q(-1), q(1))]));
                reference.push((
                    (0..=6).contains(&x) && (0..=4).contains(&y) && [x, y] != [3, 2],
                    [x, y, 3],
                ));
            }
        }
    }
    let mut steps = example();
    steps[3]["pairs"] = json!(queries);
    let v = preview(json!(steps));
    for (i, (inside, p)) in reference.iter().enumerate() {
        let row = &v[3]["items"][i];
        if *inside {
            assert_eq!(row["state"], "linear", "{i} {} {p:?} {row}", queries[i]);
            for (k, &v) in p.iter().enumerate() {
                assert!(
                    (row["points"][0][k].as_f64().unwrap() - f64::from(v)).abs() < 1e-9,
                    "{i} {row}"
                );
            }
        } else {
            assert_eq!(row["state"], "disjoint", "{i} {row}");
        }
    }
}

#[test]
fn coplanar_regions_common_edges_t_junction_and_tangent() {
    let square = || {
        panel(
            json!([[0, 0, 0], [2000, 0, 0], [2000, 2000, 0], [0, 2000, 0]]),
            "a",
        )
    };
    let other = |v| two(square(), panel(v, "b"));
    let swapped = other(json!([
        [0, 2000, 0],
        [2000, 2000, 0],
        [2000, 0, 0],
        [0, 0, 0]
    ]));
    assert_eq!(swapped["area_m2"], 4.);
    assert_eq!(
        other(json!([
            [2000, 500, 0],
            [3000, 500, 0],
            [3000, 1500, 0],
            [2000, 1500, 0]
        ]))["segments"],
        json!([[[2., 0.5, 0.], [2., 1.5, 0.]]])
    );
    assert_eq!(
        other(json!([[2000, 0, 0], [3000, 500, 0], [3000, -500, 0]]))["points"],
        json!([[2., 0., 0.]])
    );
    assert_eq!(
        other(json!([[2000, 1000, 0], [3000, 0, 0], [3000, 2000, 0]]))["points"],
        json!([[2., 1., 0.]])
    );
    assert_eq!(
        other(json!([[500, 500, 1], [3000, 500, 1], [3000, 1500, 1]]))["state"],
        "disjoint"
    );
    assert_eq!(
        other(json!([
            [0, 0, 0],
            [2000, 0, 0],
            [2000, 2000, 0.04],
            [0, 2000, 0]
        ])),
        json!({"state":"indeterminate","reason":"non_planar"})
    );
    let inclined = two(
        panel(
            json!([[0, 0, 0], [2000, 0, 2000], [2000, 2000, 2000], [0, 2000, 0]]),
            "a",
        ),
        panel(
            json!([
                [1000, 0, 1000],
                [3000, 0, 3000],
                [3000, 2000, 3000],
                [1000, 2000, 1000]
            ]),
            "b",
        ),
    );
    assert!((inclined["area_m2"].as_f64().unwrap() - 2. * 2f64.sqrt()).abs() < 1e-12);
    for p in inclined["regions"][0][0].as_array().unwrap() {
        assert_eq!(p[0], p[2]);
    }
}

#[test]
fn separated_components_through_a_coplanar_concave_profile() {
    let a = panel(
        json!([
            [0, 0, 0],
            [4000, 0, 0],
            [4000, 4000, 0],
            [3000, 4000, 0],
            [3000, 1000, 0],
            [1000, 1000, 0],
            [1000, 4000, 0],
            [0, 4000, 0]
        ]),
        "a",
    );
    let b = panel(
        json!([[0, 2000, 0], [4000, 2000, 0], [4000, 3000, 0], [0, 3000, 0]]),
        "b",
    );
    let v = two(a, b);
    assert_eq!(v["area_m2"], 2.);
    assert_eq!(v["regions"].as_array().unwrap().len(), 2);
}

#[test]
fn invalid_pair_failure_indices_and_limits_rollback_the_batch() {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let valid = json!([line([0; 3], [1000; 3]), line([0; 3], [1000, 0, 0])]);
    let mut steps = example();
    for (operand, code) in [
        (face(3), "element"),
        (json!({"kind":"edge","target":0,"index":200}), "element"),
        (line([1; 3], [1; 3]), "line"),
        (
            json!({"kind":"line","points":[[1e13,0,0],[2e13,0,0]]}),
            "line",
        ),
    ] {
        steps[3]["pairs"] = json!([valid, [operand, face(0)]]);
        let reply = send(&mut doc, "apply", json!(steps));
        let err = reply.error.unwrap();
        assert_eq!(err.code, code);
        assert_eq!(err.item, Some(1));
        assert!(reply.results.is_empty() && reply.events.is_empty());
        assert_eq!(doc.status().revision, rev);
    }
    let max = only(json!(vec![valid.clone(); 256]));
    for requests in [json!([only(json!([]))]), json!([max, only(json!([valid]))])] {
        let r = send(&mut doc, "query", requests);
        assert_eq!(r.error.unwrap().code, "limit");
        assert_eq!(doc.status().revision, rev);
    }
}

#[test]
fn cap_boundary_contacts_on_ring_start_and_block_seams() {
    let mut doc = Document::default();
    let created = send(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","radius":1000,"height":1000,"as":"c","segments":193},
            {"op":"read_meshes","targets":[{"ref":"c"}]}
        ]),
    );
    assert!(created.ok);
    let mesh = serde_json::to_value(&created.results[1]).unwrap();
    let source = &mesh["definitions"][0];
    let vertices = source["faces"][0][0].as_array().unwrap();
    assert_eq!(vertices.len(), 193);
    let mut probes = Vec::new();
    for id in vertices {
        let p = &source["points"][id.as_u64().unwrap() as usize];
        probes.push(json!([face(0), {"kind":"line","points":[[p[0],p[1],2.],[p[0],p[1],-1.]]}]));
    }
    let req = json!({"version":1,"unit":"m","action":"query","steps":[{
        "op":"intersect_elements","targets":[{"id":mesh["instances"][0]["handle"]["path"][0]}],
        "pairs":probes
    }]});
    let reply = doc.execute_json(Access::READ, &serde_json::to_vec(&req).unwrap());
    assert!(reply.ok, "{:?}", reply.error);
    let result = serde_json::to_value(&reply.results[0]).unwrap();
    for (k, id) in vertices.iter().enumerate() {
        assert_eq!(
            result["items"][k]["points"][0],
            source["points"][id.as_u64().unwrap() as usize],
            "{k}"
        );
    }
}
