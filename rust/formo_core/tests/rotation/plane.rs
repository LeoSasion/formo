// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn one_profile_step_uses_its_final_plane_even_during_preview_and_reopen() {
    let source: Value = serde_json::from_str(include_str!(
        "../../../../examples/model/inclined-profile.json"
    ))
    .unwrap();
    let steps = &source["steps"];
    let mut doc = Document::default();
    let blank = doc.export_fm();
    let dry = ok(&mut doc, "preview", steps.clone());
    assert_eq!(dry["events"], json!([]));
    assert_eq!(doc.export_fm(), blank);
    let made = ok(&mut doc, "apply", steps.clone());
    assert_eq!(made["events"].as_array().unwrap().len(), 1);
    for result in [dry, made] {
        let rows = &result["results"];
        bounds(&rows[2], [[2., 2.85, 1.], [6., 4.6, 2.4]]);
        let instance = &rows[3]["instances"][0];
        for (i, row) in [[1., 0., 0.], [0., 0.8, -0.6], [0., 0.6, 0.8]]
            .iter()
            .enumerate()
        {
            for (j, &value) in row.iter().enumerate() {
                near(&instance["axes"][i][j], value);
            }
        }
        assert_eq!(instance["object"]["translation"], json!([2., 3., 1.]));
    }
    let saved = doc.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(saved, reopened.export_fm());
    ok(&mut doc, "undo", json!([]));
    assert_eq!(blank, doc.export_fm());
    ok(&mut doc, "redo", json!([]));
    assert_eq!(saved, doc.export_fm());
}

#[test]
fn tilted_profile_does_not_validate_an_unrequested_horizontal_intermediate() {
    // 200 mm in X would be outside display precision here. The chosen plane
    // has exactly zero X span, so every displayed X coordinate is exact.
    let mut doc = Document::default();
    let steps = json!([
        {"op":"rectangle","as":"p","size":[200,4000],"origin":[8192000,0,0],
         "plane":{"normal":[-2,0,0]}},
        {"op":"measure","target":{"ref":"p"}}
    ]);
    let made = ok(&mut doc, "apply", steps);
    bounds(&made["results"][1], [[8192., 0., -4.], [8192., 0.2, 0.]]);
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

#[test]
fn bad_plane_or_a_single_imprecise_corner_rolls_back_the_whole_recipe() {
    for (plane, origin, error) in [
        (json!({"normal":[0,0,0]}), 0., "plane"),
        (json!({"normal":[1,2,3],"x_hint":[0,0,0]}), 0., "plane"),
        (json!({"normal":[1,2,3],"x_hint":[-2,-4,-6]}), 0., "plane"),
        (
            json!({"normal":[0,0,1],"x_hint":[1e-10,0.,1.]}),
            0.,
            "plane",
        ),
        (json!({"normal":[0,-3,4]}), 8192000.3, "precision"),
        // The origin and opposite corner are representable. Neither of
        // the other two X coordinates is within 0.05 mm at this offset.
        (
            json!({"normal":[0,0,1],"x_hint":[1,1,0]}),
            8192000.,
            "precision",
        ),
    ] {
        let mut doc = Document::default();
        let blank = doc.export_fm();
        let stamp = doc.status().revision;
        let failed = send(
            &mut doc,
            "apply",
            json!([
                {"op":"box","size":[250,250,250]},
                {"op":"rectangle","size":[200,200],"plane":plane,"origin":[origin,0,0]}
            ]),
        );
        assert_eq!(failed["error"]["code"], error, "{failed}");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(stamp, doc.status().revision);
        assert_eq!(blank, doc.export_fm());
    }
}

#[test]
fn projected_baseline_preserves_sign_winding_and_nearly_axial_directions() {
    use formo_api::WorkPlane;
    use formo_core::model::work_plane;
    for scale in [1e-250, 1., 1e250] {
        let frame = work_plane(WorkPlane {
            normal: [0., -3. * scale, 4. * scale],
            x_hint: Some([0., 2. * scale, 1. * scale]),
        })
        .unwrap();
        for (actual, expected) in
            frame
                .transposed()
                .0
                .into_iter()
                .zip([[0., 0.8, 0.6], [-1., 0., 0.], [0., -0.6, 0.8]])
        {
            assert!(
                (0..3).all(|i| (actual[i] - expected[i]).abs() < 1e-14),
                "{actual:?}"
            );
        }
    }
    let small = work_plane(WorkPlane {
        normal: [5e-7, 0., 1.],
        x_hint: None,
    })
    .unwrap();
    assert!(small.signed().is_none());
    assert!((small.apply([200., 0., 0.])[2] + 0.0001).abs() < 1e-15);
}
