// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Outcome, PointRelation, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn preview(steps: Value) -> Reply {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let body = json!({"version":1,"unit":"mm","action":"preview","steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap());
    assert_eq!(rev, doc.status().revision);
    assert!(reply.events.is_empty());
    reply
}
fn rows(steps: Value) -> Value {
    let reply = preview(steps);
    assert!(reply.ok, "{:?}", reply.error);
    serde_json::to_value(reply.results).unwrap()
}
fn read(points: Value) -> Value {
    json!({"op":"classify_points","targets":[{"ref":"p"}],"points":points,"with_handles":true})
}
fn cube() -> Value {
    json!({"op":"box","as":"p","size":[2000,1000,1000]})
}
fn cylinder() -> Value {
    json!({"op":"cylinder","as":"p","height":2000,"radius":1000,"segments":768})
}

#[test]
fn shaft_is_outside_and_sheet_does_not_enclose_points() {
    let source: Value =
        serde_json::from_str(include_str!("../../../examples/model/containment.json")).unwrap();
    let mut steps = source["steps"].as_array().unwrap().clone();
    let mut full = steps.last().unwrap().clone();
    full["output"] = json!("graph");
    steps.push(full);
    steps.push(
        json!({"op":"nearest_surfaces","targets":[{"ref":"slab"}],"points":steps[3]["points"]}),
    );
    let data = rows(Value::Array(steps));
    let classes = &data[3];
    assert_eq!(classes["kind"], "point_classes");
    assert_eq!(classes["targets"][0], data[4]["targets"][0]);
    for (i, state) in ["inside", "outside", "boundary", "boundary"]
        .iter()
        .enumerate()
    {
        let row = &classes["items"][i]["relations"];
        assert_eq!(row[0]["state"], *state, "{row}");
        assert_eq!(row[1]["state"], "indeterminate");
        assert_eq!(row[1]["reason"], "open_shell");
        if *state == "boundary" {
            assert_eq!(row[0]["nearest"], data[6]["items"][i]);
        }
    }
    assert_eq!(data[4]["kind"], "plane_measures");
    assert_eq!(data[4]["targets"], data[5]["targets"]);
    let g = &data[4]["items"][0]["cuts"][0];
    let full = &data[5]["items"][0]["cuts"][0];
    for key in ["points", "segments", "ambiguous_faces", "coplanar_faces"] {
        assert_eq!(g[key], full[key].as_array().unwrap().len());
    }
    for i in 0..2 {
        for key in ["length_m", "signed_area_m2"] {
            assert_eq!(g["contours"][i][key], full["contours"][i][key]);
        }
        assert_eq!(g["contours"][i]["segments"], 4);
    }
}

#[test]
fn all_sides_ties_and_an_inclusive_zero_band() {
    let mut q = read(json!([
        [1000, 500, 500],
        [0, 0, 0],
        [500, 0, 0],
        [2000, 10, 400],
        [1000, -0.0001, 500],
        [2000, 1000, 1000]
    ]));
    q["tolerance"] = json!(0);
    let data = rows(json!([cube(), q]));
    let item = |i: usize| &data[1]["items"][i]["relations"][0];
    assert_eq!(item(0)["state"], "inside");
    assert_eq!(item(4)["state"], "outside");
    for (i, ties) in [(1, 3), (2, 2), (3, 1), (5, 3)] {
        assert_eq!(item(i)["state"], "boundary");
        assert_eq!(item(i)["nearest"]["ties"], ties);
        assert_eq!(item(i)["nearest"]["hit"]["distance_m"], 0.);
    }
}

#[test]
fn repeated_prism_inputs_match_the_analytic_box_at_all_tree_sizes() {
    let mut probes = vec![];
    for x in [-1., 0., 1., 100., 1000., 1999., 2000., 2001.] {
        for y in [-1., 0., 100., 1000., 1001.] {
            for z in [-1., 0., 100., 1000., 1001.] {
                probes.push([x, y, z]);
            }
        }
    }
    let reply = preview(json!([cube(), read(json!(probes))]));
    let Outcome::PointClasses { items, .. } = &reply.results[1] else {
        panic!()
    };
    for (p, item) in probes.iter().zip(items) {
        let class = &item.relations[0];
        let xyz = [p[0] / 2., p[1], p[2]];
        if xyz.iter().any(|&x| !(0.0..=1000.).contains(&x)) {
            assert_eq!(*class, PointRelation::Outside, "{p:?}");
        } else if xyz.iter().any(|&x| x == 0. || x == 1000.) {
            assert!(matches!(class, PointRelation::Boundary { .. }), "{p:?}");
        } else {
            assert_eq!(*class, PointRelation::Inside, "{p:?}");
        }
    }
}

#[test]
fn cylinder_queries_use_the_original_faceted_surface() {
    let mut points = vec![];
    for i in 0..96 {
        let a = (i as f64 * 8. + 0.5) * std::f64::consts::TAU / 768.;
        let r = [999.98, 999.999, 1000., 0.][i % 4];
        points.push([r * a.cos(), r * a.sin(), 1000.]);
    }
    let reply = preview(json!([
        cylinder(),
        read(json!(points)),
        read(json!(&points[..16]))
    ]));
    assert!(reply.ok, "{:?}", reply.error);
    let Outcome::PointClasses { items: long, .. } = &reply.results[1] else {
        panic!()
    };
    let Outcome::PointClasses { items: short, .. } = &reply.results[2] else {
        panic!()
    };
    assert_eq!(&long[..short.len()], short);
    for (i, item) in long.iter().enumerate() {
        let expected = match i % 4 {
            0 | 3 => PointRelation::Inside,
            _ => PointRelation::Outside,
        };
        assert_eq!(item.relations[0], expected, "probe {i}");
    }
}
