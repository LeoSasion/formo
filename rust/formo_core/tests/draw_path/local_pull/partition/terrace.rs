// SPDX-License-Identifier: GPL-3.0-or-later
//! Two neighboring lifts share their wall, corners and original controls.
use super::*;
#[path = "terrace/corner.rs"]
mod corner;
#[path = "terrace/level.rs"]
mod level;
#[path = "terrace/precision.rs"]
mod precision;
#[path = "terrace/row.rs"]
mod row;

const HIGH: f64 = 447.2136;
const LOW: f64 = 223.6068;

fn levels(mesh: &Value, f: usize) -> Vec<f64> {
    mesh["faces"][f][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let p = &mesh["points"][i.as_u64().unwrap() as usize];
            (2. * p[2].as_f64().unwrap() - p[1].as_f64().unwrap()) / 5f64.sqrt()
        })
        .collect()
}
fn on(mesh: &Value, f: usize, mm: f64) -> bool {
    levels(mesh, f)
        .iter()
        .all(|&z| (z - mm * 0.001).abs() < 1e-6)
}
fn verify_bands(mesh: &Value, high: f64, low: f64) {
    // On the common line there must be exactly two nonoverlapping
    // wall intervals and three levels with two original stations each.
    let mut bands = Vec::new();
    for (i, f) in mesh["faces"].as_array().unwrap().iter().enumerate() {
        if f[0]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| mesh["points"][p.as_u64().unwrap() as usize][0] == 2.5)
        {
            let mut z = levels(mesh, i);
            z.sort_by(f64::total_cmp);
            assert_eq!(z.len(), 4);
            assert!((z[0] - z[1]).abs() < 1e-6 && (z[2] - z[3]).abs() < 1e-6);
            bands.push([z[0], z[3]]);
        }
    }
    bands.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(bands.len(), 2, "{bands:?}");
    for (z, x) in bands.into_iter().flatten().zip([0., low, low, high]) {
        assert!(
            (z - x / 1000.).abs() < 1e-6,
            "unexpected wall height {z} m vs {x} mm"
        );
    }
}

#[test]
fn each_side_of_an_inclined_cell_can_contribute_an_existing_wall() {
    for next in [1, 3, 5, 7] {
        for reverse in [false, true] {
            let mut seed = grid();
            seed["mesh"]["edges"] = json!([[6, 10], [5, 6], [9, 10], [9, 5]]);
            if reverse {
                for e in seed["mesh"]["edges"].as_array_mut().unwrap() {
                    e.as_array_mut().unwrap().reverse();
                }
                for (i, f) in seed["mesh"]["faces"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .enumerate()
                {
                    f[0].as_array_mut().unwrap().rotate_left((i + 2) % 4);
                }
            }
            let row = check_sequence(
                json!([
                    seed,
                    pull(4, HIGH),
                    pull(next, LOW),
                    read(&json!({"ref":"line"}))
                ]),
                [24, 40, 18],
            );
            assert!(on(&row, 4, HIGH));
            assert!(on(&row, next, 0.));
            let caps: Vec<_> = (0..18).filter(|&f| on(&row, f, LOW)).collect();
            assert_eq!(caps.len(), 1);
            if next == 5 {
                verify_bands(&row, HIGH, LOW);
            }
        }
    }
}

#[test]
fn reload_and_change_each_cap_without_cloning_their_common_wall() {
    let t = json!({"ref":"line"});
    let mut doc = Document::default();
    let built = ok(
        &mut doc,
        "apply",
        json!([grid(), pull(4, HIGH), pull(5, LOW), read(&t)]),
    );
    let initial = &built["results"][3]["definitions"][0];
    let high = (0..18).find(|&i| on(initial, i, HIGH)).unwrap();
    let low = (0..18).find(|&i| on(initial, i, LOW)).unwrap();
    let t = json!({"id":built["results"][3]["instances"][0]["handle"]["path"][0]});
    let mut hi = HIGH;
    let mut lo = LOW;
    for (face, by) in [(low, 50.), (high, 60.), (low, -70.), (high, -80.)] {
        let before = doc.export_fm();
        doc = Document::from_fm(&before).unwrap();
        let q = ok(&mut doc, "query", json!([read(&t)]));
        let h = &q["results"][0]["instances"][0]["handle"];
        let request = |d: f64| json!({"op":"edit_topology","target":t,"expected":h,"edit":{"kind":"pull_face","face":face,"distance":d}});
        let gap = if face == low { hi - lo } else { lo - hi };
        for off in [-0.075, 0.075] {
            expect_reopened_refusal(&mut doc, &before, json!([request(gap + off)]));
        }
        let cross = ok(
            &mut doc,
            "preview",
            json!([request(gap + gap.signum() * 25.), read(&t)]),
        );
        let neighbor = if face == low { hi } else { lo };
        verify_bands(
            &cross["results"][1]["definitions"][0],
            neighbor + gap.signum().max(0.) * 25.,
            neighbor + gap.signum().min(0.) * 25.,
        );
        assert_eq!(before, doc.export_fm());
        let preview = ok(&mut doc, "preview", json!([request(by), read(&t)]));
        assert_eq!(before, doc.export_fm());
        let updated = ok(&mut doc, "apply", json!([request(by), read(&t)]));
        assert_eq!(updated["results"], preview["results"]);
        assert_eq!(updated["events"].as_array().unwrap().len(), 1);
        let m = &updated["results"][1]["definitions"][0];
        if face == low {
            lo += by;
        } else {
            hi += by;
        }
        verify_bands(m, hi, lo);
        assert_eq!(m["edges"], initial["edges"]);
        assert_eq!(m["faces"], initial["faces"]);
        assert!(on(m, high, hi) && on(m, low, lo));
        let after = doc.export_fm();
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
    }
}

fn expect_reopened_refusal(doc: &mut Document, before: &[u8], batch: Value) {
    for mode in ["preview", "apply"] {
        let denied = send(doc, mode, batch.clone());
        assert_eq!(denied["ok"], false, "{denied}");
        assert_eq!(denied["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn initial_lift_can_have_a_retained_base_and_both_outlines_can_be_triangles() {
    // A diagonal across an inclined single sheet makes two triangular
    // cells. Both have free boundaries, so both bases must remain.
    for first in [0, 1] {
        let second = 1 - first;
        let mut s = sheet(true);
        s["mesh"]["faces"] = json!([[[0, 1, 2]], [[2, 3, 0]]]);
        let q = read(&json!({"ref":"line"}));
        let mesh = check_sequence(
            json!([s, pull(first, HIGH), pull(second, LOW), q]),
            [10, 17, 10],
        );
        for f in [0, 1] {
            assert!(on(&mesh, f, 0.));
        }
        for mm in [HIGH, LOW] {
            let deck = (0..10).find(|&i| on(&mesh, i, mm)).unwrap();
            assert_eq!(mesh["faces"][deck][0].as_array().unwrap().len(), 3);
        }
    }
}

#[test]
fn the_lower_cell_can_be_enclosed_and_the_shared_wall_may_be_skewed() {
    let mut seed = grid();
    for (i, p) in seed["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        if i % 4 == 1 {
            p[0] = json!(1250 + 100 * (i / 4));
        }
    }
    let q = read(&json!({"ref":"line"}));
    for keep in [false, true] {
        let mut second = pull(4, LOW);
        second["edit"]["keep_base"] = json!(keep);
        let mesh = check_sequence(
            json!([seed, pull(3, HIGH), second, q]),
            [24, 40, 18 + usize::from(keep)],
        );
        assert!(on(&mesh, 3, 0.));
        assert!(on(&mesh, 4, if keep { 0. } else { LOW }));
        assert!(on(&mesh, 9, HIGH));
        assert_eq!(
            (0..18 + usize::from(keep))
                .filter(|&f| on(&mesh, f, LOW))
                .count(),
            1
        );
    }
}

#[test]
fn a_new_join_does_not_pass_through_a_wire_or_an_unrelated_panel() {
    for loose in [true, false] {
        let mut seed = grid();
        let mesh = &mut seed["mesh"];
        mesh["points"].as_array_mut().unwrap().extend([
            json!([3700, 1400, 800]),
            json!([3800, 1400, 800]),
            json!([3750, 1500, 850]),
        ]);
        if loose {
            mesh["edges"] = json!([[16, 17], [17, 18]]);
        } else {
            mesh["faces"]
                .as_array_mut()
                .unwrap()
                .push(json!([[16, 17, 18]]));
        }
        expect_rejection(json!([seed, pull(4, HIGH), pull(5, LOW)]), "pull_contact");
    }
}

#[test]
fn lifting_the_second_cell_above_the_first_only_adds_the_upper_step() {
    let second = read(&json!({"ref":"line"}));
    let mesh = check_sequence(
        json!([grid(), pull(4, LOW), pull(5, HIGH), second]),
        [24, 40, 18],
    );
    verify_bands(&mesh, HIGH, LOW);
    assert!(on(&mesh, 4, LOW));
    let high = (0..18).find(|&f| on(&mesh, f, HIGH)).unwrap();
    for (first, next) in [(4, high), (high, 4)] {
        let after = check_sequence(
            json!([
                grid(),
                pull(4, LOW),
                pull(5, HIGH),
                pull(first, 60.),
                pull(next, 60.),
                second
            ]),
            [24, 40, 18],
        );
        verify_bands(&after, HIGH + 60., LOW + 60.);
        assert_eq!(after["faces"], mesh["faces"]);
        assert_eq!(after["edges"], mesh["edges"]);
    }
}

#[test]
fn a_third_panel_at_the_foot_can_belong_to_either_side_of_the_joint() {
    // Three squares in an L. One of the two endpoints of the common
    // foot also supports the third square, across only one of the cells.
    for side in [0, 1] {
        let mut seed = pair_for_corner();
        let points = seed["mesh"]["points"].as_array_mut().unwrap();
        for n in [side + 1, side] {
            points.push(json!([n * 1000, 2000, 0]));
        }
        seed["mesh"]["faces"]
            .as_array_mut()
            .unwrap()
            .push(json!([[3 + side, 4 + side, 6, 7]]));
        for (a, b) in [(400., 200.), (200., 400.)] {
            let q = read(&json!({"ref":"line"}));
            let start = check_sequence(json!([seed, pull(0, a), pull(1, b), q]), [16, 26, 13]);
            let find = |height: f64| {
                (0..13)
                    .find(|&f| {
                        start["faces"][f][0].as_array().unwrap().iter().all(|v| {
                            let z = start["points"][v.as_u64().unwrap() as usize][2]
                                .as_f64()
                                .unwrap();
                            (z * 1000. - height).abs() < 0.001
                        })
                    })
                    .unwrap()
            };
            check_sequence(
                json!([
                    seed,
                    pull(0, a),
                    pull(1, b),
                    pull(find(a), 30.),
                    pull(find(b), 30.),
                    q
                ]),
                [16, 26, 13],
            );
        }
    }
}

fn pair_for_corner() -> Value {
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]}})
}

#[test]
fn an_isolated_corner_contact_does_not_become_a_support_when_a_wall_is_joined() {
    let mut bad = pair_for_corner();
    // Build a valid first lift, then reproduce it with a detached fan
    // using only its common endpoint and no edge along the sheet.
    bad["mesh"]["points"].as_array_mut().unwrap().extend([
        json!([0, 0, 400]),
        json!([1000, 0, 400]),
        json!([1000, 1000, 400]),
        json!([0, 1000, 400]),
        json!([1150, 1200, 0]),
        json!([900, 1280, 0]),
    ]);
    bad["mesh"]["faces"] = json!([
        [[3, 4, 1, 0]],
        [[1, 2, 5, 4]],
        [[6, 7, 8, 9]],
        [[0, 1, 7, 6]],
        [[1, 4, 8, 7]],
        [[4, 3, 9, 8]],
        [[3, 0, 6, 9]],
        [[4, 10, 11]]
    ]);
    for by in [200., 600.] {
        expect_rejection(json!([bad, pull(1, by)]), "pull_contact");
    }
}
