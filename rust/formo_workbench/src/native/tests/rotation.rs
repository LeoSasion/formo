// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use serde_json::json;

fn reopen(host: &Projects, state: &Snapshot) -> Snapshot {
    let bytes = save(host, state).unwrap();
    host.close(&state.session);
    let reopened = host
        .run(Job::Open {
            name: "斜向摆放.fm".into(),
            bytes: bytes.clone(),
        })
        .unwrap();
    assert_eq!(bytes, save(host, &reopened).unwrap());
    reopened
}

fn check_edges(snapshot: &Snapshot, expected: &[[f64; 3]]) {
    let edges = &snapshot.mesh.as_ref().unwrap().edges;
    for v in expected {
        assert!(
            edges
                .iter()
                .flat_map(|e| e.points)
                .any(|p| (0..3).all(|k| (f64::from(p[k]) - v[k]).abs() < 0.00005)),
            "missing {v:?}"
        );
    }
}

#[test]
fn a_world_rectangle_on_a_turned_sheet_keeps_all_four_displayed_corners() {
    for width in [0.5, 1.] {
        let host = Projects::default();
        let blank = host.run(Job::New).unwrap();
        let sheet = ui_command(
            &host,
            &blank,
            json!({"op":"rectangle",
            "start":[0.,0.,0.],"end":[4.,4.,0.],"normal":[0.,0.,1.]}),
        )
        .unwrap();
        let uid = id(&sheet);
        let rot = ui_command(
            &host,
            &sheet,
            json!({"op":"rotate","ids":[uid],"center":[2.,2.,0.],
            "axis":[0.,0.,1.],"angle_deg":45.}),
        )
        .unwrap();
        let reopened = reopen(&host, &rot);
        let before = save(&host, &reopened).unwrap();
        let shown = [
            [1.5, 1.75, 0.],
            [1.5 + width, 1.75, 0.],
            [1.5 + width, 2.25, 0.],
            [1.5, 2.25, 0.],
        ];
        let rect = json!({"op":"inset_rectangle","id":uid,"face":0,"corners":shown});
        let mut bad = rect.clone();
        bad["corners"][1][2] = json!(0.001);
        assert!(ui_command(&host, &reopened, bad).is_err());
        assert_eq!(before, save(&host, &reopened).unwrap());
        let split = ui_command(&host, &reopened, rect).unwrap();
        check_edges(&split, &shown);
        let raised = ui_command(
            &host,
            &split,
            json!({"op":"push_pull","id":uid,
            "region":1,"height":0.3,"keep_base":false}),
        )
        .unwrap();
        let restored = reopen(&host, &raised);
        assert_eq!(uid, id(&restored));
        check_edges(&restored, &shown.map(|[x, y, _]| [x, y, 0.3]));
        check_edges(&restored, &shown);
    }
}

#[test]
fn fractional_rotation_copy_stays_a_profile_and_extrudes_along_its_local_normal() {
    for sign in [-1., 1.] {
        let host = Projects::default();
        let blank = host.run(Job::New).unwrap();
        let sheet = ui_command(
            &host,
            &blank,
            json!({"op":"rectangle","start":[0.,0.,0.],
            "end":[3.,2.,0.],"normal":[0.,0.,1.]}),
        )
        .unwrap();
        let uid = id(&sheet);
        let src = save(&host, &sheet).unwrap();
        let angle = 37.123456789_f64;
        let rotated = ui_command(
            &host,
            &sheet,
            json!({"op":"rotate","ids":[uid],"copy":true,
            "angle_deg":angle,"axis":[sign,0.,0.],"center":[0.,-3.,0.]}),
        )
        .unwrap();
        let moved = rotated.selection[0].clone();
        assert_ne!(moved, uid);
        let after = save(&host, &rotated).unwrap();
        let undo = ui_command(&host, &rotated, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&host, &undo).unwrap(), src);
        let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&host, &redo).unwrap(), after);
        let opened = reopen(&host, &redo);
        let (s, c) = (angle * sign).to_radians().sin_cos();
        let objects = opened.objects.as_ref().unwrap();
        assert_eq!(objects[0].bounds, Some([[0., 0., 0.], [3., 2., 0.]]));
        let normal = objects[1].profile_axis.unwrap();
        assert!((normal[1] + s).abs() < 1e-12 && (normal[2] - c).abs() < 1e-12);
        let prism = ui_command(
            &host,
            &opened,
            json!({"op":"push_pull","id":moved,"height":1.25}),
        )
        .unwrap();
        let final_state = reopen(&host, &prism);
        check_edges(
            &final_state,
            &[
                [0., -3. + 3. * c - 1.25 * s, 3. * s + 1.25 * c],
                [3., -3. + 5. * c - 1.25 * s, 5. * s + 1.25 * c],
            ],
        );
    }
}

#[test]
fn world_rectangle_with_only_one_axis_aligned_uses_the_inclined_support() {
    let host = Projects::default();
    let seed: Request = serde_json::from_value(json!({
        "version":1,"action":"apply","unit":"mm","steps":[
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[5000,0,0],[5000,4000,2000],[0,4000,2000]],
             "faces":[[[0,1,2,3]]]}}
        ]
    }))
    .unwrap();
    let blank = host.run(Job::New).unwrap();
    let panel = host.run(job(&blank, seed)).unwrap();
    let uid = id(&panel);
    let before = save(&host, &panel).unwrap();
    let corners = [[1., 1., 0.5], [3., 1., 0.5], [3., 3., 1.5], [1., 3., 1.5]];
    let split = ui_command(
        &host,
        &panel,
        json!({"op":"inset_rectangle","id":uid,"face":0,"corners":corners}),
    )
    .unwrap();
    check_edges(&split, &corners);
    let undo = ui_command(&host, &split, json!({"op":"undo"})).unwrap();
    assert_eq!(before, save(&host, &undo).unwrap());
    let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
    let opened = reopen(&host, &redo);
    assert_eq!(id(&opened), uid);
    check_edges(&opened, &corners);
}

#[test]
fn rotation_axis_is_directed_and_never_rounded_to_a_principal_axis() {
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let panel = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0.,0.,0.],
        "end":[200.,12.,0.],"normal":[0.,0.,1.]}),
    )
    .unwrap();
    let source = save(&host, &panel).unwrap();
    let rotate = |axis: [f64; 3], copy| {
        json!({"op":"rotate","ids":[id(&panel)],"copy":copy,
        "center":[0.,0.,0.],"axis":axis,"angle_deg":90.})
    };
    assert!(ui_command(&host, &panel, rotate([0.; 3], true)).is_err());
    assert_eq!(source, save(&host, &panel).unwrap());
    let moved = ui_command(&host, &panel, rotate([0.0000005, 0., 1.], false)).unwrap();
    assert_eq!(id(&moved), id(&panel));
    // Rounding the signed direction to Z loses 0.1 mm here.
    check_edges(&moved, &[[0., 200., 0.0001], [-12., 200., 0.000106]]);
    let undo = ui_command(&host, &moved, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), source);
    let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
    check_edges(&reopen(&host, &redo), &[[0., 200., 0.0001]]);
}

#[test]
fn drawn_plane_has_the_same_corners_in_every_quadrant_and_both_center_modes() {
    use formo_core::model::display::sketch_rectangle;
    use glam::DVec3;
    let base = DVec3::new(2., 3., 1.);
    let u = DVec3::X;
    let n = DVec3::new(0., -0.6, 0.8);
    let v = n.cross(u);
    for center in [false, true] {
        for dx in [-1., 1.] {
            for dy in [-1., 1.] {
                let corners = sketch_rectangle(
                    base.to_array(),
                    (base + dx * u + dy * v).to_array(),
                    n.to_array(),
                    Some([4., 2.]),
                    center,
                )
                .unwrap();
                let first = if center {
                    base - 2. * dx * u - dy * v
                } else {
                    base
                };
                let expected = [
                    first,
                    first + dx * 4. * u,
                    first + dx * 4. * u + dy * 2. * v,
                    first + dy * 2. * v,
                ];
                for (corner, target) in corners.iter().zip(expected) {
                    assert!(DVec3::from(*corner).distance(target) < 1e-12);
                }
                let host = Projects::default();
                let blank = host.run(Job::New).unwrap();
                let sheet = ui_command(&host,&blank,
                    json!({"op":"rectangle","start":corners[0],"end":corners[2],"normal":n.to_array()})
                ).unwrap();
                check_edges(&sheet, &corners);
                let uid = id(&sheet);
                let before = save(&host, &sheet).unwrap();
                let undo = ui_command(&host, &sheet, json!({"op":"undo"})).unwrap();
                assert!(undo.objects.as_ref().unwrap().is_empty());
                let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
                assert_eq!(save(&host, &redo).unwrap(), before);
                let opened = reopen(&host, &redo);
                let height = if center { -0.25 } else { 0.25 };
                let pulled = ui_command(
                    &host,
                    &opened,
                    json!({"op":"push_pull","id":uid,"height":height,"keep_base":false}),
                )
                .unwrap();
                let opened = reopen(&host, &pulled);
                assert_eq!(id(&opened), uid);
                check_edges(&opened, &corners);
                check_edges(&opened, &expected.map(|p| (p + height * n).to_array()));
            }
        }
    }
}

#[test]
fn a_small_inclination_is_not_a_flat_rectangle_and_bad_picks_do_not_commit() {
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let source = save(&host, &blank).unwrap();
    for (end, normal) in [
        ([4., 1., 0.], [0.; 3]),
        ([4., 1., 0.1], [0., 0., 1.]),
        ([4., 0., 0.], [0., 0., 1.]),
    ] {
        let rejected = ui_command(
            &host,
            &blank,
            json!({"op":"rectangle","start":[0.,0.,0.],"end":end,"normal":normal}),
        );
        assert!(rejected.is_err());
        assert_eq!(source, save(&host, &blank).unwrap());
    }
    let sheet = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0.,0.,0.],"end":[200.,12.,-0.0001],"normal":[5e-7,0.,1.]}),
    )
    .unwrap();
    let opened = reopen(&host, &sheet);
    let n = opened.objects.as_ref().unwrap()[0].profile_axis.unwrap();
    assert!((n[0] - 5e-7).abs() < 1e-15, "{n:?}");
    check_edges(
        &opened,
        &[
            [0., 0., 0.],
            [0., 12., 0.],
            [200., 0., -0.0001],
            [200., 12., -0.0001],
        ],
    );
}
