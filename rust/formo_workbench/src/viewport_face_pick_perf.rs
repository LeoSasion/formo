use super::*;

fn triangle(points: [[f32; 3]; 3], object: Option<&str>) -> Triangle {
    Triangle {
        points,
        object: object.map(str::to_owned),
        ..Default::default()
    }
}

fn quad(faces: &mut Vec<Triangle>, x: f32, y: f32, z: f32, owner: &str, size: f32) {
    let points = [
        [x, y, z],
        [x + size, y, z],
        [x + size, y + size, z],
        [x, y + size, z],
    ];
    for winding in [[0, 1, 2], [0, 2, 3]] {
        faces.push(triangle(winding.map(|i| points[i]), Some(owner)));
    }
}

fn down(x: f32, y: f32, z: f32, limit: f32) -> Ray {
    Ray {
        eye_position: None,
        origin: Vec3::new(x, y, z),
        direction: -Vec3::Z,
        limit,
    }
}

fn hit_signature(faces: &[Triangle], hit: Option<(f32, &Triangle)>) -> Option<(usize, u32)> {
    hit.map(|(distance, triangle)| {
        let ordinal = (std::ptr::from_ref(triangle).addr() - faces.as_ptr().addr())
            / std::mem::size_of::<Triangle>();
        assert!(std::ptr::eq(triangle, &faces[ordinal]));
        (ordinal, distance.to_bits())
    })
}

#[test]
fn face_bvh_reordered_exact_ties_and_ownerless_occluders() {
    let mut faces = vec![triangle(
        [[-0.5, -1., 0.], [12., -1., 0.], [-0.5, 2., 0.]],
        Some("first"),
    )];
    for i in 0..128 {
        let side = if i < 64 { -1. } else { 1. };
        let x = side * (10. + (i % 64) as f32);
        quad(&mut faces, x, 10., 0., &format!("fixture-{i}"), 0.8);
    }
    faces.push(triangle(
        [[0.5, 2., 0.], [-12., -1., 0.], [0.5, -1., 0.]],
        Some("later"),
    ));
    quad(&mut faces, 200., 10., 0., "first", 0.8);

    let compare = |faces: &[Triangle], ray: Ray| {
        let index = FacePickIndex::Hierarchy(FaceHierarchy::new(pick_blocks(faces, |t| t.points)));
        assert!(matches!(index, FacePickIndex::Hierarchy(_)));
        let hit = hit_signature(faces, index.first_hit(faces, ray));
        let full = FacePickIndex::Blocks(vec![]);
        assert_eq!(hit, hit_signature(faces, full.first_hit(faces, ray)));
        hit
    };

    let ray = down(0., 0., 1., 1.);
    assert_eq!(compare(&faces, ray), Some((0, 1.0_f32.to_bits())));
    assert!(compare(&faces, down(0., 0., 1., 0.99)).is_none());

    let occluder = faces.len();
    faces.push(triangle(
        [[-1., -1., 0.5], [1., -1., 0.5], [0., 2., 0.5]],
        None,
    ));
    let hit = compare(&faces, ray).unwrap();
    assert_eq!(hit.0, occluder);
    assert!(faces[hit.0].object.is_none());
    assert_eq!(
        compare(&faces, down(200.2, 10.4, 1., 1.)).unwrap().0,
        occluder - 1
    );
}

#[test]
fn face_bvh_adaptive_gate_and_large_runs() {
    let mut faces = vec![];
    for i in 0..100 {
        quad(
            &mut faces,
            2. * i as f32,
            0.,
            0.,
            &format!("small-{i}"),
            0.8,
        );
    }
    assert!(matches!(
        FacePickIndex::new(&faces),
        FacePickIndex::Blocks(_)
    ));
    assert!(matches!(
        FacePickIndex::new(&faces),
        FacePickIndex::Blocks(_)
    ));
    let mut dense = vec![];
    for i in 0..1000 {
        quad(
            &mut dense,
            (i % 100) as f32,
            (i / 100) as f32,
            0.,
            "dense",
            0.8,
        );
    }
    assert!(matches!(
        FacePickIndex::new(&dense),
        FacePickIndex::Blocks(_)
    ));

    for i in 100..140 {
        quad(
            &mut faces,
            2. * i as f32,
            0.,
            0.,
            &format!("small-{i}"),
            0.8,
        );
    }
    assert!(matches!(
        FacePickIndex::new(&faces),
        FacePickIndex::Blocks(_)
    ));
    let shuffled = fixture(10_000, "shuffled").0;
    assert!(matches!(
        FacePickIndex::new(&shuffled),
        FacePickIndex::Blocks(_)
    ));
    let regular = fixture(10_000, "small").0;
    assert!(matches!(
        FacePickIndex::new(&regular),
        FacePickIndex::Hierarchy(_)
    ));
    let last_dense_x = 1000. + 99.;
    let start = faces.len();
    for i in 0..100 {
        quad(&mut faces, 1000. + i as f32, 0., 0., "dense", 0.8);
    }
    let index = FacePickIndex::Hierarchy(FaceHierarchy::new(pick_blocks(&faces, |t| t.points)));
    assert!(matches!(index, FacePickIndex::Hierarchy(_)));
    let ray = down(last_dense_x + 0.2, 0.4, 1., 1.);
    assert_eq!(
        hit_signature(&faces, index.first_hit(&faces, ray))
            .unwrap()
            .0,
        start + 199,
    );
}

fn fixture(count: usize, layout: &str) -> (Vec<Triangle>, usize, Vec<Ray>, Vec<Ray>) {
    let width = count.isqrt().max(1);
    let mut faces = Vec::with_capacity(count * 2);
    let mut origins = Vec::with_capacity(count);
    let groups = if layout == "dense" { 8 } else { count };
    for row in 0..count {
        let i = if layout == "shuffled" {
            row * 257 % count
        } else {
            row
        };
        let owner = match layout {
            "dense" => format!("dense-{}", row * groups / count),
            _ => format!("object-{i}"),
        };
        let z = if layout == "layered" {
            (i % 10) as f32 * 3.
        } else {
            0.
        };
        let xy = if layout == "layered" { i / 10 } else { i };
        let x = (xy % width) as f32 * 2.;
        let y = (xy / width) as f32 * 2.;
        let dimension = if layout == "mixed" && i < 8 { 32 } else { 1 };
        let tile = 0.8 / dimension as f32;
        for j in 0..dimension {
            for k in 0..dimension {
                quad(
                    &mut faces,
                    x + tile * j as f32,
                    y + tile * k as f32,
                    z,
                    &owner,
                    tile,
                );
            }
        }
        origins.push((x + tile * 0.23, y + tile * 0.43, z + 0.9));
    }
    let hits = (0..128)
        .map(|j| {
            let (x, y, z) = origins[j * 7919 % count];
            down(x, y, z, 1.)
        })
        .collect();
    let misses = (0..128)
        .map(|j| {
            let (x, y, z) = origins[j * 7919 % count];
            down(x - 1., y, z, 1.)
        })
        .collect();
    (faces, groups, hits, misses)
}

fn readout(
    index: &FacePickIndex,
    faces: &[Triangle],
    rays: &[Ray],
    expected: &[Option<(usize, u32)>],
) -> Vec<f64> {
    use std::{hint::black_box, time::Instant};
    rays.iter()
        .zip(expected)
        .map(|(&ray, &expected)| {
            let start = Instant::now();
            let hit = black_box(index.first_hit(faces, ray));
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(hit_signature(faces, hit), expected);
            elapsed
        })
        .collect()
}

#[test]
#[ignore = "CPU-only serialized A/B face picking benchmark"]
fn measure_object_face_bvh() {
    use serde_json::json;
    use std::{hint::black_box, time::Instant};

    let pairs: usize = std::env::var("FORMO_FACE_BVH_PAIRS")
        .ok()
        .map(|count| count.parse().unwrap())
        .unwrap_or(8);
    let against_ungated = std::env::var_os("FORMO_FACE_BVH_AGAINST_UNGATED").is_some();
    for count in [1000, 10_000, 100_000] {
        for layout in ["small", "dense", "mixed", "shuffled", "layered"] {
            if against_ungated
                && !(layout == "shuffled" && count >= 10_000
                    || layout == "small" && count == 100_000)
            {
                continue;
            }
            let (faces, groups, hits, misses) = fixture(count, layout);
            let old = FacePickIndex::Blocks(pick_blocks(&faces, |t| t.points));
            let expected_hits: Vec<_> = hits
                .iter()
                .map(|&ray| hit_signature(&faces, old.first_hit(&faces, ray)))
                .collect();
            let expected_misses: Vec<_> = misses
                .iter()
                .map(|&ray| hit_signature(&faces, old.first_hit(&faces, ray)))
                .collect();
            assert!(expected_hits.iter().all(Option::is_some));
            assert!(expected_misses.iter().all(Option::is_none));

            for pair in 0..pairs {
                for candidate in [pair % 2 == 1, pair % 2 == 0] {
                    let start = Instant::now();
                    let index = if candidate {
                        FacePickIndex::new(black_box(&faces))
                    } else {
                        let blocks = pick_blocks(&faces, |t| t.points);
                        if against_ungated && blocks.len() >= MIN_HIERARCHY_BLOCKS {
                            FacePickIndex::Hierarchy(FaceHierarchy::new(blocks))
                        } else {
                            FacePickIndex::Blocks(blocks)
                        }
                    };
                    let built = Instant::now();
                    let first = black_box(index.first_hit(&faces, hits[0]));
                    let cold = start.elapsed().as_secs_f64() * 1000.;
                    assert_eq!(hit_signature(&faces, first), expected_hits[0]);
                    let hit_times = readout(&index, &faces, &hits, &expected_hits);
                    let miss_times = readout(&index, &faces, &misses, &expected_misses);
                    println!(
                        "FORMO_FACE_BVH {}",
                        json!({
                            "case": layout,
                            "tiles": count,
                            "visible_groups": groups,
                            "triangles": faces.len(),
                            "candidate": candidate,
                            "pair": pair,
                            "uses_objects": matches!(index, FacePickIndex::Hierarchy(_)),
                            "against_ungated": against_ungated,
                            "build_ms": (built - start).as_secs_f64() * 1000.,
                            "build_and_first_pick_ms": cold,
                            "index_bytes": index.allocation_bytes(),
                            "hit_ms": hit_times,
                            "miss_ms": miss_times
                        })
                    );
                }
            }
        }
    }
}

/// Run the same whole batch with and without native boundary confirmation.
/// Setup, validation and logging are outside each timed run.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "CPU-only serialized native boundary check"]
fn measure_native_boundaries() {
    use std::{hint::black_box, time::Instant};
    for layout in ["dense", "shuffled"] {
        let (mut faces, _, mut rays, misses) = fixture(100_000, layout);
        rays.extend(misses);
        // Interior hits, clear misses and deliberate tessellation seams.
        for j in 0..128 {
            let i = j * 7919 % 100_000;
            rays.push(down(
                (i % 316) as f32 * 2. + 0.4,
                (i / 316) as f32 * 2. + 0.4,
                0.9,
                1.,
            ));
        }
        let index = FacePickIndex::new(&faces);
        let expected = rays
            .iter()
            .map(|&ray| hit_signature(&faces, index.first_hit(&faces, ray)))
            .collect::<Vec<_>>();

        for trial in 0..6 {
            for checked in [trial % 2 == 0, trial % 2 != 0] {
                for face in &mut faces {
                    face.native_face = checked;
                }
                let mut picked = Vec::with_capacity(rays.len());
                let start = Instant::now();
                for &r in &rays {
                    picked.push(black_box(index.first_hit(&faces, r)));
                }
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                for (hit, &want) in picked.drain(..).zip(&expected) {
                    let got = hit_signature(&faces, hit);
                    assert_eq!(got.map(|h| h.0 / 2), want.map(|h| h.0 / 2));
                    if let (Some(a), Some(b)) = (got, want) {
                        assert!((f32::from_bits(a.1) - f32::from_bits(b.1)).abs() < 0.00005);
                    }
                }
                println!(
                    "FORMO_BOUNDARY {}",
                    serde_json::json!({"layout":layout,"trial":trial,"checked":checked,"triangles":faces.len(),"rays":rays.len(),"ms":elapsed,"index_bytes":index.allocation_bytes(),"triangle_bytes":std::mem::size_of::<Triangle>()})
                );
            }
        }
    }
}
