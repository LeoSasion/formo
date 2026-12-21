// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn rotating_about_the_real_roof_normal_preserves_local_axes_and_extrusion() {
    let mut doc = Document::default();
    let p = json!({"ref":"panel"});
    let (a, b) = (30f64.to_radians(), 37.125f64.to_radians());
    let (u, v) = a.sin_cos();
    let (s, c) = b.sin_cos();
    let pivot = [2000., 3000., 4000.];
    let r = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","origin":pivot,"size":[4000,2000]},
            {"op":"rotate","target":p,"axis":"x","degrees":30},
            {"op":"rotate","target":p,"axis":[0.,-1.,3f64.sqrt()],"degrees":37.125,"pivot":pivot},
            {"op":"extrude","target":p,"height":400},
            {"op":"read_meshes","targets":[p]},
            {"op":"inspect","target":p}
        ]),
    );
    let instance = &r["results"][4]["instances"][0];
    for (i, axis) in [[c, -s, 0.], [v * s, v * c, -u], [u * s, u * c, v]]
        .into_iter()
        .enumerate()
    {
        for (j, x) in axis.into_iter().enumerate() {
            let actual = instance["axes"][i][j].as_f64().unwrap();
            assert!((actual - x).abs() < 4e-15, "{actual} {x}");
        }
    }
    assert_eq!(instance["object"]["translation"], json!([2., 3., 4.]));
    assert_eq!(r["events"].as_array().unwrap().len(), 1);
    let before = doc.export_fm();
    let mut reopened = Document::from_fm(&before).unwrap();
    assert_eq!(before, reopened.export_fm());
    let target = json!({"id":instance["object"]["id"]});
    let back = ok(
        &mut reopened,
        "apply",
        json!([
            {"op":"rotate","target":target,"axis":[0.,1.,-3f64.sqrt()],"degrees":37.125,"pivot":pivot},
            {"op":"measure","target":target}
        ]),
    );
    bounds(
        &back["results"][1],
        [
            [2., 3. - 0.4 * u, 4.],
            [6., 3. + 2. * v, 4. + 2. * u + 0.4 * v],
        ],
    );
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(before, reopened.export_fm());
}

#[test]
fn antipodal_sign_and_scaled_axis_are_not_scale_transforms() {
    let mut doc = Document::default();
    let p = json!({"ref":"p"});
    for axis in [[1_f64, 1., 1.], [-4., -4., -4.], [1e280; 3], [1e-280; 3]] {
        let angle = 120. * axis[0].signum();
        let r = ok(
            &mut doc,
            "preview",
            json!([
                {"op":"box","as":"p","size":[1000,2000,3000],"origin":[1000,0,0]},
                {"op":"rotate","axis":axis,"target":p,"degrees":angle,"pivot":[0,0,0]},
                {"op":"measure","target":p}
            ]),
        );
        // Positive 120° around (1, 1, 1) maps (x, y, z) to (z, x, y).
        bounds(&r["results"][2], [[0., 1., 0.], [3., 2., 2.]]);
        assert!(r["events"].as_array().unwrap().is_empty());
    }
}

#[test]
fn coordinate_vectors_keep_exact_quarter_turns_and_are_undoable() {
    let mut doc = Document::default();
    let p = json!({"ref":"p"});
    let r = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"p","size":[1000,2000,3000]},
            {"op":"rotate","target":p,"axis":[0,-2,0],"degrees":90},
            {"op":"read_meshes","targets":[p]}
        ]),
    );
    let instance = &r["results"][2]["instances"][0];
    assert_eq!(instance["axes"], json!([[0, 0, -1], [0, 1, 0], [1, 0, 0]]));
    assert_eq!(
        serde_json::from_slice::<Value>(&doc.export_fm()).unwrap()["igz_format"],
        1
    );
    let original = doc.export_fm();
    let id = json!({"id":instance["object"]["id"]});
    for angle in [0., 21., 90., 360.] {
        let q = send(
            &mut doc,
            "apply",
            json!([
                {"op":"rotate","target":id,"axis":[1,1,0],"degrees":12.},
                {"op":"rotate","target":id,"axis":[0,0,0],"degrees":angle}
            ]),
        );
        assert_eq!(q["error"]["code"], "rotation");
        assert_eq!(q["error"]["step"], 1);
        assert_eq!(q["events"], json!([]));
        assert_eq!(original, doc.export_fm());
    }
}

#[test]
fn a_signed_permutation_must_not_round_the_pivot_before_the_turn() {
    let p = json!({"ref":"p"});
    let seed = json!({"op":"box","as":"p","size":[1000,1000,1000]});
    for axis in [
        json!([1, 1, 0]),
        json!([1, -1, 0]),
        json!([1, 0, 0]),
        json!("x"),
    ] {
        let mut edit = json!({"op":"rotate","axis":axis,"degrees":180,"pivot":[0,0,32768000.8]});
        reject_uncertain(json!([seed,{"op":"edit_objects","targets":[p],"edit":edit}]));
        edit["target"] = p.clone();
        reject_uncertain(json!([seed, edit]));
    }
}

#[test]
fn a_cyclic_permutation_keeps_nested_offsets_when_two_components_cancel() {
    let (p, a) = (json!({"ref":"p"}), json!({"ref":"assembly"}));
    for angle in [-120., 120.] {
        let mut doc = Document::default();
        let r = ok(
            &mut doc,
            "apply",
            json!([
                triangle(),{"op":"make_component","target":p},
                {"op":"place_assembly","as":"assembly","name":"frame","origin":[100000,100000,100000],
                    "children":[{"op":"instance","target":p,"origin":[1000,0,0]}]},
                {"op":"rotate","axis":[1,1,1],"degrees":angle,"target":a},
                {"op":"measure","target":a}
            ]),
        );
        let row = &r["results"][4];
        let expected = if angle > 0. {
            [[100., 101., 100.], [100., 103., 101.]]
        } else {
            [[100., 100., 101.], [101., 100., 103.]]
        };
        bounds(row, expected);
        let before = doc.export_fm();
        let mut opened = Document::from_fm(&before).unwrap();
        assert_eq!(before, opened.export_fm());
        let id = json!({"id":r["results"][2]["object"]["id"]});
        let back = ok(
            &mut opened,
            "apply",
            json!([
                 {"op":"rotate","axis":[1,1,1],"target":id,"degrees":-angle},
                 {"op":"measure","target":id}
            ]),
        );
        bounds(
            &back["results"][1],
            [[101., 100., 100.], [103., 101., 100.]],
        );
        ok(&mut opened, "undo", json!([]));
        assert_eq!(before, opened.export_fm());
    }
}
