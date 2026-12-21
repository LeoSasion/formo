// SPDX-License-Identifier: GPL-3.0-or-later
//! A shared top edge survives a level pull. One side can leave it later.
use super::*;

fn caps_at(mesh: &Value, mm: f64) -> Vec<usize> {
    (0..mesh["faces"].as_array().unwrap().len())
        .filter(|&i| on(mesh, i, mm))
        .collect()
}

#[test]
fn touching_an_existing_ledge_does_not_create_a_zero_height_wall() {
    for first in [4, 5] {
        for keep in [false, true] {
            let mut main = pull(4, LOW);
            main["edit"]["keep_base"] = json!(keep);
            let right = pull(5, LOW);
            let (a, b) = if first == 4 {
                (main, right)
            } else {
                (right, main)
            };
            let mesh = check_sequence(
                json!([grid(), a, b, read(&json!({"ref":"line"}))]),
                [22, 37, 17 + usize::from(keep)],
            );
            assert_eq!(caps_at(&mesh, LOW).len(), 2);
            let common: Vec<_> = mesh["points"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    p[0] == 2.5
                        && (2. * p[2].as_f64().unwrap() - p[1].as_f64().unwrap() - 0.5).abs() < 1e-6
                })
                .map(|(id, _)| json!(id))
                .collect();
            assert_eq!(common.len(), 2);
            let both = |ring: &Value| {
                common
                    .iter()
                    .all(|id| ring.as_array().unwrap().contains(id))
            };
            assert_eq!(
                mesh["edges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| both(e))
                    .count(),
                1
            );
            assert_eq!(
                mesh["faces"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| both(&f[0]))
                    .count(),
                3
            );
            assert_eq!(
                mesh["faces"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| {
                        f[0].as_array()
                            .unwrap()
                            .iter()
                            .all(|p| mesh["points"][p.as_u64().unwrap() as usize][0] == 2.5)
                    })
                    .count(),
                1
            );
        }
    }
}

#[test]
fn either_cap_can_leave_the_seam_without_taking_the_other_cells_vertices() {
    let q = read(&json!({"ref":"line"}));
    for first in [4, 5] {
        let second = 9 - first;
        let setup = json!([grid(), pull(first, LOW), pull(second, LOW), q]);
        let initial = check_sequence(setup.clone(), [22, 37, 17]);
        let ids = caps_at(&initial, LOW);
        assert_eq!(ids.len(), 2);
        for (selected, stationary) in [(ids[0], ids[1]), (ids[1], ids[0])] {
            for step in [-70., 45.] {
                let mesh = check_sequence(
                    json!([
                        grid(),
                        pull(first, LOW),
                        pull(second, LOW),
                        pull(selected, step),
                        q
                    ]),
                    [24, 40, 18],
                );
                assert!(on(&mesh, selected, LOW + step) && on(&mesh, stationary, LOW));
                verify_bands(&mesh, LOW + step.max(0.), LOW + step.min(0.));
                let more = check_sequence(
                    json!([
                        grid(),
                        pull(first, LOW),
                        pull(second, LOW),
                        pull(selected, step),
                        pull(stationary, 10.),
                        pull(selected, 10.),
                        q
                    ]),
                    [24, 40, 18],
                );
                verify_bands(&more, LOW + step.max(0.) + 10., LOW + step.min(0.) + 10.);
                assert_eq!(mesh["faces"], more["faces"]);
                assert_eq!(mesh["edges"], more["edges"]);
            }
        }
    }
}

#[test]
fn the_two_halves_of_a_diagonal_can_meet_and_separate() {
    for first in [0, 1] {
        let mut seed = sheet(true);
        seed["mesh"]["faces"] = json!([[[0, 1, 2]], [[2, 3, 0]]]);
        let q = read(&json!({"ref":"line"}));
        let mesh = check_sequence(
            json!([seed, pull(first, HIGH), pull(1 - first, HIGH), q]),
            [8, 14, 9],
        );
        let ids = caps_at(&mesh, HIGH);
        assert_eq!(ids.len(), 2);
        for &f in &ids {
            for step in [-80., 80.] {
                let after = check_sequence(
                    json!([
                        seed,
                        pull(first, HIGH),
                        pull(1 - first, HIGH),
                        pull(f, step),
                        q
                    ]),
                    [10, 17, 10],
                );
                assert_eq!(caps_at(&after, HIGH + step), vec![f]);
            }
        }
    }
}
