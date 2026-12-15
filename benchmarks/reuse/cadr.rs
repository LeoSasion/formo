// SPDX-License-Identifier: GPL-3.0-or-later
//! Model, naming and drawing probes. No conversion of the FORMO document in production.
mod common;
use cadr_brep::*;
use cadr_constraints::{Constraint, ConstraintSystem, Point2, SolveOptions};
use cadr_hlr::*;
use common::{prepared, sample};
use numr::{
    dtype::DType,
    runtime::{
        Runtime,
        cpu::{CpuDevice, CpuRuntime},
    },
};
use serde_json::{Value, json};

fn fan(degree: usize) -> (BrepModel, SolidId, EdgeId) {
    let mut m = BrepModel::new();
    let (solid, shell) = m.create_solid_shell();
    let o = [0.; 3];
    let x = [1., 0., 0.];
    let a = m.add_vertex(o).unwrap();
    let b = m.add_vertex(x).unwrap();
    let edge = m.add_edge(a, b, Curve::line(o, x).unwrap(), (0., 1.));
    for [_, y, z] in [[0., 1., 0.], [0., 0., 1.], [0., -1., 0.]]
        .into_iter()
        .take(degree)
    {
        let p = [0., y, z];
        let c = m.add_vertex(p).unwrap();
        let bc = m.add_edge(
            b,
            c,
            Curve::line(x, [-1., y, z]).unwrap(),
            (0., 2f64.sqrt()),
        );
        let ca = m.add_edge(c, a, Curve::line(p, [0., -y, -z]).unwrap(), (0., 1.));
        let surface = Surface::plane(o, [0., -z, y]).unwrap();
        m.add_face_with_loops(
            shell,
            surface,
            true,
            &[(edge, true, None), (bc, true, None), (ca, true, None)],
            &[],
        )
        .unwrap();
    }
    (m, solid, edge)
}

fn sketch(conflict: bool) -> ConstraintSystem {
    let mut s = ConstraintSystem::new();
    let a = s
        .add_point2(Point2 {
            x: 0.,
            y: 0.,
            fixed: true,
        })
        .unwrap();
    let b = s
        .add_point2(Point2 {
            x: 10.,
            y: 0.,
            fixed: true,
        })
        .unwrap();
    let c = s
        .add_point2(Point2 {
            x: 4.,
            y: 2.,
            fixed: false,
        })
        .unwrap();
    for (p, d) in [(a, 5.), (b, 45f64.sqrt())] {
        s.add_constraint(Constraint::Distance(p.into(), c.into(), d))
            .unwrap();
    }
    if conflict {
        s.add_constraint(Constraint::Distance(a.into(), c.into(), 7.))
            .unwrap();
    }
    s
}

fn box_from_fixture(points: &[[f64; 3]]) -> (BrepModel, SolidId, [f64; 3]) {
    let min = std::array::from_fn(|d| points.iter().map(|p| p[d]).fold(f64::INFINITY, f64::min));
    let size = std::array::from_fn(|d| {
        points
            .iter()
            .map(|p| p[d])
            .fold(f64::NEG_INFINITY, f64::max)
            - min[d]
    });
    assert_eq!(points.len(), 8);
    assert!(
        points
            .iter()
            .all(|p| (0..3).all(|i| p[i] == min[i] || p[i] == min[i] + size[i]))
    );
    let mut m = BrepModel::new();
    let s = m.make_box(min, size).unwrap();
    (m, s, size)
}

fn main() {
    let input: Value =
        serde_json::from_slice(&std::fs::read("fixtures/formo.json").unwrap()).unwrap();
    let points: Vec<Vec<[f64; 3]>> = (0..2)
        .map(|i| serde_json::from_value(input["opening"][i]["positions"].clone()).unwrap())
        .collect();
    sample(
        "convert.two_axis_boxes",
        1,
        || {
            points
                .iter()
                .map(|p| box_from_fixture(p))
                .collect::<Vec<_>>()
        },
        |v| {
            json!(
                v.iter()
                    .map(|(m, s, _)| m.check_manifold_and_euler(*s).unwrap().volume)
                    .collect::<Vec<_>>()
            )
        },
    );
    let (wall, solid, [width, depth, h]) = box_from_fixture(&points[0]);
    let (tool, tool_id, _) = box_from_fixture(&points[1]);
    sample(
        "opening.difference",
        1,
        || boolean_solids(&wall, solid, &tool, tool_id, BooleanOp::Difference),
        |r| match r {
            Ok((out, _)) => {
                json!({"faces":out.faces.len(),"volumes":out.solids.iter().map(|(s,_)|out.check_manifold_and_euler(s).map(|t|t.volume).ok()).collect::<Vec<_>>(),"expect":(width*h-2.)*depth})
            }
            Err(e) => json!({"error":e.to_string()}),
        },
    );
    let top = wall
        .faces
        .iter()
        .find(|(_, f)| f.face_normal_at(0., 0.)[2] > 0.99)
        .unwrap()
        .0;
    let cut = |m: &mut BrepModel| {
        imprint_segment_on_face(
            m,
            solid,
            top,
            [width / 2., 0., h],
            [width / 2., depth, h],
            1e-7,
        )
        .unwrap()
    };
    prepared(
        "imprint.top",
        1,
        || wall.clone(),
        cut,
        |(_, faces, _)| json!({"split":faces.len()}),
    );
    let mut m = wall.clone();
    let (new_solid, halves, history) = cut(&mut m);
    let report = m.check_manifold_and_euler(new_solid).unwrap();
    assert_eq!((report.faces, report.edges, report.vertices), (7, 15, 10));
    assert!((report.volume - width * depth * h).abs() < 1e-7);
    let tag = TopoTag::from_face(0, top);
    let q = FaceQuery::new(tag);
    let chain = [history];
    let describe = |r: &ResolveStatus<FaceId>| json!(format!("{r:?}"));
    sample(
        "resolve.split.no_hint",
        128,
        || resolve_face(&chain, &q),
        describe,
    );
    let sig = FaceSignature::from_model(&m, halves[1]).unwrap();
    let hinted = FaceQuery::new(tag).with_signature(sig);
    sample(
        "resolve.split.geometry",
        1,
        || resolve_face_in_model(&m, &chain, &hinted).unwrap(),
        describe,
    );
    let mut tagged = chain[0].clone();
    let original = PersistentRef::root(
        OriginFeature::new(1, 0),
        EntityKind::Face,
        LocalRole::Side { index: 3 },
    );
    tagged.record_face_source_ref(tag, original);
    let names = [0, 1].map(|i| original.derive_split(OriginFeature::new(2, 1), i));
    let mut merged = EvolutionHistory::new();
    let mut removed = EvolutionHistory::new();
    let sources = halves
        .iter()
        .map(|&id| TopoTag::from_face(0, id))
        .collect::<Vec<_>>();
    for i in 0..2 {
        tagged.record_face_result_ref(halves[i], names[i]);
        merged.record_face_source_ref(sources[i], names[i]);
        merged.push_face(FaceEvolution {
            source: sources[i],
            kind: EvolutionKind::Modified,
            results: vec![top],
            signature: None,
        });
        removed.push_face(FaceEvolution {
            source: sources[i],
            kind: EvolutionKind::Deleted,
            results: Vec::new(),
            signature: None,
        });
    }
    merged.record_face_merge(top, sources);
    merged.record_face_result_ref(top, original);
    let named = FaceQuery::new(tag).with_persistent_ref(names[1]);
    let history = [tagged, merged];
    sample(
        "resolve.split.semantic",
        128,
        || resolve_face(&history[..1], &named),
        describe,
    );
    sample(
        "resolve.split.then_recorded_merge",
        128,
        || resolve_face(&history, &named),
        describe,
    );
    let lost = [history[0].clone(), removed];
    sample("resolve.deleted", 128, || resolve_face(&lost, &q), describe);
    sample("resolve.missing", 128, || resolve_face(&[], &q), describe);
    sample(
        "resolve.stale_id",
        1,
        || resolve_face_in_model(&wall, &chain, &q),
        |r| json!(format!("{r:?}")),
    );
    for n in [0, 1, 3] {
        sample(
            &format!("radial.{n}"),
            1,
            || fan(n),
            |(m, s, e)| json!({"degree":m.edge_coedges(*e).unwrap().len(),"faces":m.faces.len(),"solid_valid":m.check_manifold_and_euler(*s).is_ok()}),
        );
    }
    let mut cyl = BrepModel::new();
    let c = cyl.make_cylinder([0.; 3], [0., 0., 1.], 1., 3.).unwrap();
    let view = ViewProjection::isometric([0., 0., 1.5], 24.).unwrap();
    for (name, model, id) in [
        ("wall", &wall, solid),
        ("split", &m, new_solid),
        ("cylinder", &cyl, c),
    ] {
        sample(
            &format!("hlr.{name}"),
            1,
            || compute_hlr(model, &[id], &view, None, &HlrConfig::default()).unwrap(),
            |r| json!({"segments":r.segments.len(),"visible":r.segments.iter().filter(|s|s.visibility==SegmentVisibility::Visible).count(),"hidden":r.segments.iter().filter(|s|s.visibility==SegmentVisibility::Hidden).count()}),
        );
    }
    let cpu = CpuRuntime::default_client(&CpuDevice::new());
    for conflict in [false, true] {
        prepared(
            &format!("constraints.conflict_{conflict}"),
            1,
            || sketch(conflict),
            |s| s.solve::<CpuRuntime>(&cpu, DType::F64, &SolveOptions::default()),
            |res| match res {
                Ok(r) => {
                    json!({"status":format!("{:?}",r.status),"dof":r.dof,"residual":r.residual_norm})
                }
                Err(e) => json!({"error":e.to_string()}),
            },
        );
    }
}
