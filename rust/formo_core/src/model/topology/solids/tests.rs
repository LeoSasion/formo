// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
fn block(a: Point, b: Point) -> Solid {
    let mut builder = stitch::Builder::default();
    let vertices = (0..8)
        .map(|v| std::array::from_fn(|k| if v & (1 << k) == 0 { a[k] } else { b[k] }))
        .collect::<Vec<Point>>();
    for ring in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [1, 3, 7, 5],
        [3, 2, 6, 7],
        [2, 0, 4, 6],
    ] {
        builder
            .add(vec![ring.map(|i: usize| vertices[i]).to_vec()], None)
            .unwrap();
    }
    builder.finish(&[], &mut 10000).unwrap().unwrap()
}
fn volume(s: &Solid) -> f64 {
    let p = |i: usize| point(s.graph.points[i]);
    s.graph
        .faces
        .iter()
        .flatten()
        .map(|ring| {
            ring[1..]
                .windows(2)
                .map(|e| p(ring[0]).dot(p(e[0]).cross(p(e[1]))) / 6.)
                .sum::<f64>()
        })
        .sum()
}
fn run(op: Op, inputs: Vec<Solid>) -> Vec<Solid> {
    apply(op, inputs, || Ok(()))
        .unwrap()
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}
#[test]
fn rotated_solids_partition_original_volume_and_survive_storage() {
    for degrees in [5., 17., 30., 45., 60., 88., 90., 120., 179.] {
        let (sin, cos) = f64::to_radians(degrees).sin_cos();
        let mut cutter = block([-1.; 3], [1.; 3]);
        for p in &mut cutter.graph.points {
            let [x, y, z] = *p;
            *p = [x * cos - y * sin + 0.28, x * sin + y * cos + 0.39, z + 0.15];
        }
        let pieces = run(Op::Split, vec![cutter, block([-1.; 3], [1.; 3])]);
        assert_eq!(pieces.len(), 3);
        let common = volume(&pieces[2]);
        for s in &pieces[..2] {
            assert!((volume(s) + common - 8.).abs() < 1e-8, "{degrees}");
        }
        for s in pieces {
            let (graph, attrs) = s.store([0.; 3]).unwrap();
            let mut stored = Solid { graph, attrs };
            stored
                .prepare()
                .unwrap_or_else(|e| panic!("{degrees} {e:?}"));
            let points = stored.graph.points.clone();
            let next = run(Op::Union, vec![stored, block([4.; 3], [5.; 3])]).remove(0);
            assert!(points.iter().all(|p| next.graph.points.contains(p)));
            next.store([0.; 3]).unwrap();
        }
    }
}
#[test]
fn finish_boundaries_survive_and_invalid_contacts_do_not_produce_groups() {
    let mut a = block([0.; 3], [2.; 3]);
    a.attrs.faces.push(FaceAttributes {
        face: 1,
        material: Some("A".into()),
        ..Default::default()
    });
    let b = block([1., 0., 0.], [3., 2., 2.]);
    let result = run(Op::Union, vec![a, b]);
    assert_eq!(result[0].graph.faces.len(), 7);
    assert_eq!(result[0].attrs.faces[0].material.as_deref(), Some("A"));
    for start in [[2., 2., 0.], [2., 2., 2.], [2.00001, 0., 0.]] {
        let r = apply(
            Op::Union,
            vec![block([0.; 3], [2.; 3]), block(start, [3.; 3])],
            || Ok(()),
        );
        assert!(r.is_err(), "{start:?}");
    }
}
#[test]
fn all_operations_overlap_and_coplanar() {
    let l = run(
        Op::Union,
        vec![block([0.; 3], [2.; 3]), block([1., 1., 0.], [3., 3., 2.])],
    );
    assert_eq!(l[0].graph.faces.len(), 10);
    assert_eq!(l[0].graph.edges.len(), 24);
    for (op, expected) in [
        (Op::Union, vec![12.]),
        (Op::OuterShell, vec![12.]),
        (Op::Intersect, vec![4.]),
        (Op::Subtract, vec![4.]),
        (Op::Trim, vec![4.]),
        (Op::Split, vec![4., 4., 4.]),
    ] {
        let r = run(
            op,
            vec![block([0.; 3], [2.; 3]), block([1., 0., 0.], [3., 2., 2.])],
        );
        assert_eq!(r.len(), expected.len());
        for (s, v) in r.into_iter().zip(expected) {
            assert!((volume(&s) - v).abs() < 1e-9, "{op:?}");
            assert_eq!(s.graph.faces.len(), 6, "{op:?}");
            assert_eq!(s.graph.edges.len(), 12, "{op:?}");
            s.store([0.; 3]).unwrap();
        }
    }
}
#[test]
fn through_cut_void_and_shell() {
    let wall = || block([0.; 3], [4.; 3]);
    let hole = || block([1., 1., -1.], [3., 3., 5.]);
    let s = run(Op::Trim, vec![hole(), wall()]).remove(0);
    assert!((volume(&s) - 48.).abs() < 1e-9);
    assert_eq!(s.graph.faces.iter().filter(|r| r.len() == 2).count(), 2);
    let inner = || run(Op::Subtract, vec![block([1.; 3], [3.; 3]), wall()]).remove(0);
    for (op, v) in [(Op::OuterShell, 72.), (Op::Union, 64.)] {
        let r = run(op, vec![inner(), block([3., 0., 0.], [6., 2., 2.])]);
        assert!((volume(&r[0]) - v).abs() < 1e-9);
    }
}
#[test]
fn oblique_split_and_face_contact() {
    let cube = || block([-1.; 3], [1.; 3]);
    let mut cutter = block([-3., -3., -3.], [0., 3., 3.]);
    for p in &mut cutter.graph.points {
        let [x, y, z] = *p;
        *p = [(x - y) * 0.5, (x + y) * 0.5, z];
    }
    let result = run(Op::Split, vec![cutter, cube()]);
    assert_eq!(result.len(), 3);
    for (s, v) in result.iter().zip([4., 50., 4.]) {
        assert!((volume(s) - v).abs() < 1e-8, "{}", volume(s));
    }
    let next = || block([1., -1., -1.], [2., 1., 1.]);
    assert_eq!(
        apply(Op::Trim, vec![next(), cube()], || Ok(()))
            .err()
            .unwrap()
            .code,
        "no_overlap"
    );
    assert!((volume(&run(Op::Union, vec![next(), cube()])[0]) - 12.).abs() < 1e-8);
}
