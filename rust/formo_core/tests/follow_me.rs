// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{display::DrawingCache, Access, Document};
use serde_json::{json, Value};
fn run(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let req =
        json!({"version":1,"action":action,"base":doc.status().revision,"steps":steps,"unit":"mm"});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap())
}
fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let r = run(doc, action, steps);
    assert!(r.ok, "{:?}", r.error);
    json!(r)
}
fn profile(doc: &mut Document, path: Value, closed: bool) -> Value {
    let made = ok(
        doc,
        "apply",
        json!([{"op":"rectangle","size":[200,100],"as":"section"}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let read = ok(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    ok(
        doc,
        "apply",
        json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":handle,"vertices":[0,1]},"offset":[0,100,0]}]),
    );
    json!([{"op":"edit_topology","target":target,"expected":handle,
 "edit":{"kind":"follow_path","face":0,"path":path,"closed":closed}}])
}
fn equator_request(d: &Document, step: &Value) -> formo_api::Request {
    serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"unit":"mm","steps":[step]}),
    )
    .unwrap()
}

// Re-encoding the whole snapshot via Value also reorders topology history,
// which by itself invalidates native FM. Replace only the field under test.
fn reject_changed_field(bytes: &[u8], key: &str, original: &Value, changed: &Value) {
    let snapshot = std::str::from_utf8(bytes).unwrap();
    let old = format!(r#""{key}":{original}"#);
    assert_eq!(snapshot.matches(&old).count(), 1, "{key}");
    assert_ne!(original, changed, "{key}");
    let invalid = snapshot.replacen(&old, &format!(r#""{key}":{changed}"#), 1);
    assert!(Document::from_fm(invalid.as_bytes()).is_err(), "{key}");
}

#[test]
fn equator_join_retains_rims_dimensions_paint_and_history() {
    for reverse in [false, true] {
        let mut d = Document::default();
        let (a, b) = if reverse { (1, 0) } else { (0, 1) };
        let mut pair = [
            json!({"op":"radial_profile","as":"guide","origin":[0,0,0],"plane":{"normal":[0,0,1],"x_hint":[1,0,0]},"sides":24,"smooth":true,"radius":1000}),
            json!({"op":"radial_profile","as":"profile","origin":[0,0,0],"plane":{"normal":[0,-1,0],"x_hint":[1,0,0]},"sides":24,"smooth":true,"radius":1000}),
        ];
        if reverse {
            pair.reverse();
        }
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_material","name":"Blue","rgb":[0,0,255]},
                {"op":"define_material","name":"Red","rgb":[255,0,0]},
                pair[0],pair[1],
                {"op":"paint","target":{"ref":"guide"},"material":"Blue"},
                {"op":"paint","target":{"ref":"profile"},"material":"Red"},
                {"op":"read_meshes","targets":[{"ref":"guide"},{"ref":"profile"}]}
            ]),
        );
        let handles = &made["results"][6]["instances"];
        let h = |i: usize| &handles[i]["handle"];
        let target = |i: usize| json!({"id":h(i)["path"][0]});
        for i in 0..2 {
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":target(i),"binding":{"kind":"vertices","expected":h(i),"vertices":if i==0{[3,15]}else{[6,18]}},"offset":[100,0,0]}]),
            );
        }
        let read = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
        if reverse {
            // FM can carry distinct paints on a compact disk. Preserve
            // native key order and number spelling in the input fixture.
            let bytes = String::from_utf8(d.export_fm()).unwrap();
            let (prefix, tail) = bytes.rsplit_once(r#""faces":[{"vertices":"#).unwrap();
            let paints = r#""faces":[{"back":{"color":[1.0,0.0,0.0],"mat":"Red"},"color":[0.0,0.0,1.0],"mat":"Blue","vertices":"#;
            d = Document::from_fm(format!("{prefix}{paints}{tail}").as_bytes()).unwrap();
        }
        let before = d.export_fm();
        let scene = read(&before);
        let path = (0..24)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * i as f64 / 24.).sin_cos();
                [c * 1000., 0., s * 1000.]
            })
            .collect::<Vec<_>>();
        let step = json!({"op":"edit_topology","target":target(1),"expected":h(1),"edit":{"kind":"revolve","face":0,"path":path}});
        let mut preview = equator_request(&d, &step);
        preview.action = formo_api::Action::Preview;
        let dry = d.execute_gesture(preview);
        assert!(dry.ok, "{:?}", dry.error);
        assert_eq!(d.export_fm(), before);
        let res = d.execute_gesture(equator_request(&d, &step));
        assert!(res.ok, "{:?}", res.error);
        assert_eq!(json!(res)["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        let merged = read(&after);
        assert_eq!(merged["groups"].as_array().unwrap().len(), 1);
        let group = &merged["groups"][0];
        assert_eq!(group["uid"], scene["groups"][b]["uid"]);
        assert_eq!(group["ext"]["formo.mesh.v1"], 4);
        assert_eq!(
            group["ext"]["formo.equator.v1"],
            scene["groups"][a]["ext"]["formo.radial.v1"]
        );
        let p = &merged["protos"][0];
        let edges = p["edges"].as_array().unwrap();
        let faces = p["faces"].as_array().unwrap();
        assert_eq!((edges.len(), faces.len()), (552, 289));
        assert_eq!(faces[288]["mat"], "Blue");
        assert!(faces[..288].iter().all(|r| r["mat"] == "Red"));
        assert!(faces[..288].iter().all(|r| r["back"] == true));
        if reverse {
            assert_eq!(faces[288]["back"]["mat"], "Red");
        } else {
            assert_eq!(faces[288]["back"], true);
        }
        for i in [a, b] {
            let id = &scene["protos"][i]["edges"][0]["curve"];
            assert_eq!(edges.iter().filter(|e| e["curve"] == *id).count(), 24);
        }
        for i in 0..2 {
            for end in ["a", "b"] {
                let row = &merged["dimensions"][i];
                assert_eq!(row[end], scene["dimensions"][i][end]);
                assert_eq!(row["anchors"][end]["path"], h(1)["path"]);
            }
        }
        let seam = edges.iter().position(|e| e["soft"] != true).unwrap();
        assert_eq!(edges.iter().filter(|e| e["soft"] != true).count(), 24);
        reject_changed_field(&after, "formo.mesh.v1", &json!(4), &json!(3));
        let equator = &group["ext"]["formo.equator.v1"];
        let mut wrong = equator.clone();
        wrong["radius"] = json!(2.);
        reject_changed_field(&after, "formo.equator.v1", equator, &wrong);
        for (key, value) in [("soft", json!(true)), ("curve", edges[0]["curve"].clone())] {
            let mut bad = p["edges"].clone();
            bad[seam][key] = value;
            reject_changed_field(&after, "edges", &p["edges"], &bad);
        }
        let vertices = &faces[288]["vertices"];
        let mut swapped = vertices.clone();
        swapped.as_array_mut().unwrap().swap(0, 1);
        reject_changed_field(&after, "vertices", vertices, &swapped);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        let refs = ok(
            &mut reopened,
            "query",
            json!([{"op":"resolve_elements","target":target(1),"from":h(1),"elements":[{"kind":"edge","index":12},{"kind":"face","index":0}]}]),
        );
        assert_eq!(refs["results"][0]["matches"][0]["targets"], json!([12]));
        assert_eq!(refs["results"][0]["matches"][1]["targets"], json!([]));
    }
}

#[test]
fn equator_join_requires_complete_exact_contact() {
    for (dx, sides, reverse) in [
        (0., 24, true),
        (0., 12, false),
        (0.00004, 24, false),
        (0., 23, false),
    ] {
        let mut d = Document::default();
        ok(
            &mut d,
            "apply",
            json!([{"op":"define_layer","name":"Turn"},{"op":"activate_layer","name":"Turn"}]),
        );
        let (target, _, op) = radial_turn(&mut d, 0., 24, 24);
        let normal = if reverse { [0, -1, 0] } else { [0, 1, 0] };
        ok(
            &mut d,
            "apply",
            json!([{"op":"radial_profile","origin":[dx,0,0],"plane":{"normal":normal,"x_hint":[1,0,0]},"sides":sides,"smooth":true,"radius":1000}]),
        );
        if reverse {
            // The compact guide and the resulting shell must stay on the
            // same layer. A locked occurrence cannot authorize the join.
            ok(
                &mut d,
                "apply",
                json!([{"op":"activate_layer","name":formo_api::DEFAULT_LAYER},{"op":"set_layer_state","name":"Turn","locked":true}]),
            );
            let locked = d.export_fm();
            let failed = d.execute_gesture(equator_request(&d, &op[0]));
            assert_eq!(failed.error.unwrap().code, "locked");
            assert_eq!(d.export_fm(), locked);
            ok(&mut d, "undo", json!([]));
        }
        let prior = d.export_fm();
        let r = d.execute_gesture(equator_request(&d, &op[0]));
        if !reverse {
            assert!(!r.ok, "{dx} {sides}");
            assert_eq!(d.export_fm(), prior);
            continue;
        }
        assert!(r.ok, "{:?}", r.error);
        let after = d.export_fm();
        ok(
            &mut d,
            "apply",
            json!([{"op":"make_component","target":target},{"op":"instance","target":target,"origin":[3500,0,0]}]),
        );
        let file = d.export_fm();
        let s = serde_json::from_slice::<Value>(&file).unwrap();
        let rows = &s["scene"]["groups"];
        assert_eq!(rows[0]["proto"], rows[1]["proto"]);
        assert_eq!(rows[0]["layer"], "Turn");
        assert_eq!(rows[1]["ext"]["formo.mesh.v1"], 4);
        assert_eq!(Document::from_fm(&file).unwrap().export_fm(), file);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), after);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), file);
    }
}

#[test]
fn crossing_circles_keep_the_diameter_original_curves_and_dimensions() {
    for (first, second, guide, normal) in [
        (24, 24, 0, [0, -1, 0]),
        (16, 24, 1, [0, 1, 0]),
        (24, 16, 0, [1, 0, 0]),
    ] {
        let mut d = Document::default();
        let before = ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_material","name":"Sky","rgb":[50,90,130]},
                {"op":"define_material","name":"Clay","rgb":[200,80,30]},
                {"op":"define_layer","name":"Rings"},{"op":"activate_layer","name":"Rings"},
                {"op":"radial_profile","as":"first","origin":[3000,1500,400],"sides":first,"smooth":true,"radius":1000},
                {"op":"paint","target":{"ref":"first"},"material":"Sky"},
                {"op":"read_meshes","targets":[{"ref":"first"}]}
            ]),
        );
        let h = &before["results"][6]["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        ok(
            &mut d,
            "apply",
            json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[0,first/2]},"offset":[0,100,0]}]),
        );
        let disk = json!({"op":"radial_profile","origin":[3000,1500,400],"plane":{"normal":normal,"x_hint":if normal[0]==0{[1,0,0]}else{[0,1,0]}},"sides":second,"smooth":true,"radius":1000});
        let scene = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
        let original = d.export_fm();
        let mut invalid = disk.clone();
        invalid["radius"] = json!(1001);
        assert!(!d.execute_gesture(equator_request(&d, &invalid)).ok);
        assert_eq!(d.export_fm(), original);
        let r = d.execute_gesture(equator_request(&d, &disk));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(json!(r)["events"].as_array().unwrap().len(), 1);
        let saved = d.export_fm();
        let s = scene(&saved);
        let edges = s["protos"][0]["edges"].as_array().unwrap();
        assert_eq!(edges.len(), first + second + 1);
        assert_eq!(s["groups"][0]["ext"]["formo.mesh.v1"], 5);
        assert_eq!(s["groups"][0]["layer"], "Rings");
        assert_eq!(s["dimensions"], scene(&original)["dimensions"]);
        assert_eq!(
            edges[0]["curve"],
            scene(&original)["protos"][0]["edges"][0]["curve"]
        );
        assert_ne!(edges[0]["curve"], edges[first]["curve"]);
        let panels = s["protos"][0]["faces"].as_array().unwrap();
        assert_eq!(panels.len(), 4);
        for (i, f) in panels.iter().enumerate() {
            assert_eq!(
                f["vertices"].as_array().unwrap().len(),
                if i < 2 { first / 2 + 1 } else { second / 2 + 1 }
            );
            assert_eq!(f["mat"] == "Sky", i < 2);
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), original);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), saved);
        d = Document::from_fm(&saved).unwrap();
        let current = |d: &mut Document| {
            ok(d, "query", json!([{"op":"read_meshes","targets":[target]}]))["results"][0]
                ["instances"][0]["handle"]
                .clone()
        };
        let h2 = current(&mut d);
        let resolve = |d: &mut Document, from: &Value, i: usize| {
            ok(d,"query",json!([{"op":"resolve_elements","target":target,"from":from,"elements":[{"kind":"face","index":i},{"kind":"edge","index":0}]}]))["results"][0]["matches"].clone()
        };
        assert_eq!(resolve(&mut d, h, 0)[0]["targets"], json!([0, 1]));
        let section = 1 - guide;
        let face = section * 2;
        let paint = |two: bool| {
            let mut rows = vec![json!({"face":face,"material":"Clay","back_material":"Sky"})];
            if two {
                rows.push(json!({"face":face+1,"material":"Clay","back_material":"Sky"}));
            }
            json!({"op":"edit_topology","target":target,"expected":h2,"edit":{"kind":"set_attributes","attributes":{"faces":rows}}})
        };
        let mut path = edges[if guide == 0 {
            0..first
        } else {
            first..first + second
        }]
        .iter()
        .map(|e| [0, 1, 2].map(|k| e["a"][k].as_f64().unwrap() * 1000.))
        .collect::<Vec<_>>();
        path.reverse();
        path.rotate_left(3);
        let off_path = json!({"op":"edit_topology","target":target,"expected":h2,"edit":{"kind":"revolve","face":face+1,"path":&path[1..]}});
        assert!(!d.execute_gesture(equator_request(&d, &off_path)).ok);
        assert_eq!(d.export_fm(), saved);
        let turn = |d: &mut Document| {
            let step = json!({"op":"edit_topology","target":target,"expected":current(d),"edit":{"kind":"revolve","face":face+1,"path":path}});
            d.execute_gesture(equator_request(d, &step))
        };
        ok(&mut d, "apply", json!([paint(false)]));
        let partial = d.export_fm();
        assert_eq!(turn(&mut d).error.unwrap().code, "section_finish");
        assert_eq!(d.export_fm(), partial);
        ok(&mut d, "undo", json!([]));
        ok(&mut d, "apply", json!([paint(true)]));
        let painted = d.export_fm();
        let r = turn(&mut d);
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(json!(r)["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        let m = scene(&after);
        assert_eq!(m["dimensions"], s["dimensions"]);
        let p = &m["protos"][0];
        let out = p["faces"].as_array().unwrap();
        assert_eq!(out.len(), 2 + first * second / 2);
        assert!(out[2..]
            .iter()
            .all(|r| r["mat"] == "Clay" && r["back"]["mat"] == "Sky"));
        for (i, e) in edges.iter().enumerate() {
            for k in ["a", "b", "curve"] {
                assert_eq!(p["edges"][i][k], e[k]);
            }
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), painted);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        d = Document::from_fm(&after).unwrap();
        assert_eq!(d.export_fm(), after);
        assert_eq!(resolve(&mut d, &h2, face)[0]["targets"], json!([]));
        assert_eq!(resolve(&mut d, &h2, guide * 2)[0]["targets"], json!([0]));
        assert_eq!(resolve(&mut d, h, 0)[1]["targets"], json!([0]));
        let bytes = std::str::from_utf8(&after).unwrap();
        for (k, v) in [
            (format!("\"guide\":{guide}"), "\"guide\":9"),
            ("\"formo.mesh.v1\":5".to_owned(), "\"formo.mesh.v1\":4"),
            ("\"radius\":1.0".to_owned(), "\"radius\":0.75"),
        ] {
            let invalid = bytes.replacen(&k, v, 1);
            assert_ne!(invalid, bytes);
            assert!(Document::from_fm(invalid.as_bytes()).is_err());
        }
        ok(
            &mut d,
            "apply",
            json!([{"op":"make_component","target":target},{"op":"instance","target":target,"origin":[6000,1500,400]}]),
        );
        let shared = d.export_fm();
        let rows = scene(&shared);
        assert_eq!(rows["groups"][1]["ext"]["formo.mesh.v1"], 5);
        assert_eq!(
            rows["groups"][1]["ext"]["formo.topology.ref.v1"],
            rows["groups"][0]["proto"]
        );
        assert_eq!(Document::from_fm(&shared).unwrap().export_fm(), shared);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), after);
    }
}

fn radial_turn(
    doc: &mut Document,
    offset: f64,
    segments: usize,
    stations: usize,
) -> (Value, Value, Value) {
    let made = ok(
        doc,
        "apply",
        json!([{"op":"radial_profile","origin":[0,0,0],
        "plane":{"normal":[0,0,1],"x_hint":[1,0,0]},"sides":segments,"smooth":true,"radius":1000}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let read = ok(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let h = read["results"][0]["instances"][0]["handle"].clone();
    let path = (0..stations)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * (0.135 + i as f64) / stations as f64).sin_cos();
            [offset + 4000. * c, 0., 4000. * s]
        })
        .collect::<Vec<_>>();
    let op = json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":path}}]);
    (target, h, op)
}

#[test]
fn circle_turn_preserves_the_complete_section_and_poles() {
    for offset in [0., 2500.] {
        let mut d = Document::default();
        let (target, h, op) = radial_turn(&mut d, offset, 24, 24);
        ok(
            &mut d,
            "apply",
            json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[0,12]},"offset":[0,100,0]}]),
        );
        let before = d.export_fm();
        let old: Value = serde_json::from_slice(&before).unwrap();
        ok(&mut d, "apply", op);
        let after = d.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let p = &file["scene"]["protos"][0];
        let e = p["edges"].as_array().unwrap();
        let f = p["faces"].as_array().unwrap();
        let sphere = offset == 0.;
        assert_eq!(
            (e.len(), f.len()),
            if sphere { (552, 288) } else { (1152, 576) }
        );
        let ext = &file["scene"]["groups"][0]["ext"];
        assert_eq!(ext["formo.mesh.v1"], 3);
        assert_eq!(
            ext["formo.section.v1"],
            old["scene"]["groups"][0]["ext"]["formo.radial.v1"]
        );
        assert_eq!(file["scene"]["dimensions"], old["scene"]["dimensions"]);
        let mut poles = 0;
        for (i, row) in e.iter().enumerate() {
            if i < 24 {
                for key in ["a", "b", "curve"] {
                    assert_eq!(row[key], old["scene"]["protos"][0]["edges"][i][key]);
                }
            }
            for point in [&row["a"], &row["b"]] {
                let [x, y, z] = std::array::from_fn(|i| point[i].as_f64().unwrap());
                let radial = (x - offset / 1000.).hypot(z);
                assert!(
                    ((radial - offset / 1000.).hypot(y) - 1.).abs() < 1e-6,
                    "{point}"
                );
                if radial < 1e-8 {
                    poles += 1;
                }
            }
        }
        assert_eq!(poles, if sphere { 48 } else { 0 });
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        let mut opened = Document::from_fm(&after).unwrap();
        assert_eq!(opened.export_fm(), after);
        let mut elements = vec![];
        for kind in ["vertex", "edge"] {
            for i in 0..24 {
                elements.push(json!({"kind":kind,"index":i}));
            }
        }
        let refs = ok(
            &mut opened,
            "query",
            json!([{"op":"resolve_elements","target":target,"from":h,"elements":elements}]),
        );
        let rows = refs["results"][0]["matches"].as_array().unwrap();
        assert_eq!(rows.len(), 48);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["targets"], json!([i % 24]));
        }
        let section = &ext["formo.section.v1"];
        let mut wrong = section.clone();
        wrong["radius"] = json!(2.);
        reject_changed_field(&after, "formo.section.v1", section, &wrong);
        let mut bad = p["edges"].clone();
        bad[2]["curve"] = json!(42);
        reject_changed_field(&after, "edges", &p["edges"], &bad);
        reject_changed_field(&after, "formo.mesh.v1", &json!(3), &json!(2));
    }
}

#[test]
fn circle_turn_protected_material_layer_and_shared_shell() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
          {"op":"define_layer","name":"Profiles"},{"op":"activate_layer","name":"Profiles"},
          {"op":"define_material","name":"Clay","rgb":[72,112,59]}
        ]),
    );
    let (target, _, op) = radial_turn(&mut d, 0., 12, 16);
    ok(
        &mut d,
        "apply",
        json!([{"op":"paint","target":target,"material":"Clay"},{"op":"activate_layer","name":formo_api::DEFAULT_LAYER},{"op":"set_layer_state","name":"Profiles","locked":true}]),
    );
    let locked = d.export_fm();
    assert_eq!(
        run(&mut d, "apply", op.clone()).error.unwrap().code,
        "locked"
    );
    assert_eq!(d.export_fm(), locked);
    ok(&mut d, "undo", json!([]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"paint","target":target,"material":"Clay"}]),
    );
    let before = d.export_fm();
    ok(&mut d, "preview", op.clone());
    assert_eq!(d.export_fm(), before);
    let response = ok(&mut d, "apply", op);
    assert_eq!(response["events"].as_array().unwrap().len(), 1);
    let after = d.export_fm();
    let file: Value = serde_json::from_slice(&after).unwrap();
    let g = &file["scene"]["groups"][0];
    assert_eq!(g["layer"], "Profiles");
    assert!(!g["material"].is_null());
    assert!(
        !run(
            &mut d,
            "apply",
            json!([{"op":"scale","target":target,"factors":[1.,2.,1.],"anchor":[0.,0.,0.]}])
        )
        .ok
    );
    assert_eq!(d.export_fm(), after);
    ok(
        &mut d,
        "apply",
        json!([{"op":"make_component","target":target},{"op":"instance","target":target,"origin":[3500,0,0]}]),
    );
    let saved = d.export_fm();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let g = file["scene"]["groups"].as_array().unwrap();
    assert_eq!(g.len(), 2);
    assert_eq!(g[0]["proto"], g[1]["proto"]);
    assert_eq!(g[1]["ext"]["formo.mesh.v1"], 3);
    assert_eq!(g[1]["ext"]["formo.topology.ref.v1"], g[0]["proto"]);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), after);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), saved);
}

#[test]
fn circle_turn_rejects_unmatched_poles_tangency_and_shared_profiles() {
    for (offset, m, n, shared) in [
        (0., 24, 15, false),
        (0., 14, 24, false),
        (1000., 24, 24, false),
        (750., 24, 24, false),
        (0., 24, 24, true),
    ] {
        let mut d = Document::default();
        let (target, _, op) = radial_turn(&mut d, offset, m, n);
        if shared {
            ok(
                &mut d,
                "apply",
                json!([{"op":"make_component","target":target},{"op":"instance","target":target,"origin":[3500,0,0]}]),
            );
        }
        let before = d.export_fm();
        let rev = d.status().revision;
        let error = run(&mut d, "apply", op).error.unwrap();
        if !shared {
            assert_eq!(
                error.code,
                if offset == 0. {
                    "sphere_poles"
                } else {
                    "revolve"
                }
            );
        }
        assert_eq!(before, d.export_fm());
        assert_eq!(rev, d.status().revision);
    }
}

fn wheel(n: usize, reverse: bool) -> Value {
    json!((0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64 + 0.35) / n as f64
                * if reverse { -1. } else { 1. };
            let (s, c) = a.sin_cos();
            [3500. * c, 3500. * s, -2000.]
        })
        .collect::<Vec<_>>())
}

#[test]
fn revolve_preserves_radii_and_shares_poles() {
    for (x, r) in [(500, 1500), (0, 1500), (-1500, 1500)] {
        for reverse in [false, true] {
            let mut d = Document::default();
            let made = ok(
                &mut d,
                "apply",
                json!([{"op":"build_mesh","mesh":{
                    "points":[[x,0,0],[r,0,0],[r,0,1000],[x,0,1000]],
                    "edges":[[0,1],[1,2],[2,3],[3,0]],
                    "faces":[[[0,1,2,3]]]
                }}]),
            );
            let target = json!({"id":made["events"][0]["changes"]["created"][0]});
            let read = ok(
                &mut d,
                "query",
                json!([{"op":"read_meshes","targets":[target]}]),
            );
            let h = &read["results"][0]["instances"][0]["handle"];
            let command = |path: Value| json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":path}}]);
            let before = d.export_fm();
            let mut bad = wheel(12, reverse);
            bad[2][0] = json!(0);
            assert!(!run(&mut d, "apply", command(bad)).ok);
            assert_eq!(d.export_fm(), before);
            let input = command(wheel(12, reverse));
            ok(&mut d, "apply", input.clone());
            let after = d.export_fm();
            assert!(!run(&mut d, "apply", input).ok);
            let f: Value = serde_json::from_slice(&after).unwrap();
            let p = &f["scene"]["protos"][0];
            let edges = p["edges"].as_array().unwrap();
            let faces = p["faces"].as_array().unwrap();
            let hollow = x > 0;
            assert_eq!(faces.len(), if hollow { 48 } else { 36 });
            assert_eq!(edges.len(), if hollow { 96 } else { 60 });
            let mut poles = [0; 2];
            for e in edges {
                for q in [&e["a"], &e["b"]] {
                    let radius = q[0].as_f64().unwrap().hypot(q[1].as_f64().unwrap());
                    let z = q[2].as_f64().unwrap();
                    assert!(z == 0. || z == 1.);
                    if radius < 1e-8 {
                        poles[z as usize] += 1;
                    } else {
                        assert!(
                            (radius - 1.5).abs() < 1e-6 || hollow && (radius - 0.5).abs() < 1e-6,
                            "{q}"
                        );
                    }
                }
            }
            assert_eq!(poles, if hollow { [0, 0] } else { [12, 12] });
            ok(&mut d, "undo", json!([]));
            assert_eq!(d.export_fm(), before);
            ok(&mut d, "redo", json!([]));
            assert_eq!(d.export_fm(), after);
            let mut opened = Document::from_fm(&after).unwrap();
            assert_eq!(opened.export_fm(), after);
            let matches = ok(
                &mut opened,
                "query",
                json!([{"op":"resolve_elements","target":target,"from":h,"elements":[{"kind":"face","index":0},{"kind":"edge","index":3}]}]),
            );
            let m = &matches["results"][0]["matches"];
            assert_eq!(m[0]["targets"], json!([]));
            if x >= 0 {
                assert_eq!(m[1]["targets"], if hollow { json!([3]) } else { json!([]) });
            }
        }
    }
}

#[test]
fn revolve_rounded_hole_finish_dimension_and_layer() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"Finish"},
            {"op":"build_mesh","mesh":{
                "points":[[1000,0,0],[2000,0,0],[2000,0,1000],[1000,0,1000],[1300,0,300],[1300,0,700],[1700,0,700],[1700,0,300]],
                "edges":[[1,0],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3],[4,5,6,7]]]},
                "attributes":{"faces":[{"face":0,"layer":"Finish","material":"A","back_material":"B"}]}}
        ]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let get = |d: &mut Document| {
        ok(
            d,
            "query",
            json!([{"op":"read_meshes","targets":[target],"with_attributes":true}]),
        )["results"][0]
            .clone()
    };
    let h = get(&mut d)["instances"][0]["handle"].clone();
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"round_corner","edges":[0,1],"distance":250,"segments":8}}]),
    );
    let original = get(&mut d);
    let h = &original["instances"][0]["handle"];
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":original["definitions"][0]["edges"][9]},"offset":[0,100,0]}]),
    );
    let op = json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":wheel(12,false)}}]);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
    );
    let locked = d.export_fm();
    assert!(!run(&mut d, "apply", op.clone()).ok);
    assert_eq!(d.export_fm(), locked);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Finish","locked":false}]),
    );
    let before = d.export_fm();
    ok(&mut d, "apply", op);
    let after = d.export_fm();
    let read = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
    let old = read(&before);
    let scene = read(&after);
    let p = &scene["protos"][0];
    let f = p["faces"].as_array().unwrap();
    assert_eq!(f.len(), 192);
    assert!(f
        .iter()
        .all(|r| r["mat"] == "A" && r["back"]["mat"] == "B" && r["layer"] == "Finish"));
    let e = p["edges"].as_array().unwrap();
    assert_eq!(e.len(), 384);
    let mut ids = std::collections::BTreeMap::new();
    for row in e {
        if let Some(id) = row["curve"].as_u64() {
            *ids.entry(id).or_insert(0) += 1;
        }
    }
    assert_eq!(ids.len(), 12);
    assert!(ids.values().all(|&n| n == 8));
    assert_eq!(scene["dimensions"], old["dimensions"]);
    assert_eq!(e[9], old["protos"][0]["edges"][9]);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
    let loaded = Document::from_fm(&after).unwrap();
    assert_eq!(loaded.export_fm(), after);
}

#[test]
fn revolve_rejects_partial_crossing_pinches_and_lost_dimensions() {
    for (points, bound) in [
        (
            json!([[-500, 0, 0], [1500, 0, 0], [1500, 0, 1000], [-500, 0, 1000]]),
            false,
        ),
        (json!([[0, 0, 0], [1500, 0, 0], [1500, 0, 1000]]), false),
        (
            json!([
                [-1500, 0, 0],
                [1500, 0, 0],
                [1500, 0, 1000],
                [-1500, 0, 1000]
            ]),
            true,
        ),
    ] {
        let mut d = Document::default();
        let ring = (0..points.as_array().unwrap().len()).collect::<Vec<_>>();
        let made = ok(
            &mut d,
            "apply",
            json!([{"op":"build_mesh","mesh":{"points":points,"faces":[[ring]]}}]),
        );
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let read = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let h = &read["results"][0]["instances"][0]["handle"];
        if bound {
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[0,1]},"offset":[0,0,100]}]),
            );
        }
        let before = d.export_fm();
        let rev = d.status().revision;
        let reply = run(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":wheel(12,false)}}]),
        );
        assert!(!reply.ok);
        assert_eq!(d.export_fm(), before);
        assert_eq!(d.status().revision, rev);
    }
}

#[test]
fn revolve_inclined_circle_only_and_preserve_phase() {
    use formo_core::model::display::FollowRoute::*;
    for smooth in [false, true] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"build_mesh","mesh":{"points":[[600,200,300],[1600,200,300],[1600,800,1100],[600,800,1100]],"faces":[[[0,1,2,3]]]}},
                {"op":"radial_profile","origin":[100,200,300],"plane":{"normal":[0,3,4],"x_hint":[4,0.8,-0.6]},"sides":16,"smooth":smooth,"radius":2200}
            ]),
        );
        let mut cache = DrawingCache::default();
        let drawing = d.drawing(&mut cache).unwrap();
        let source = drawing.definitions[0].pick_source(&drawing.items[0].world);
        let guide = drawing.definitions[1].pick_source(&drawing.items[1].world);
        let a = source.follow_preview(0, &guide, Outline(0)).unwrap();
        let b = source
            .follow_preview(0, &guide, Selection(&(0..16).rev().collect::<Vec<_>>()))
            .unwrap();
        assert_eq!((a.revolve, b.revolve), (smooth, smooth));
        if !smooth {
            continue;
        }
        for pt in a.loops.iter().chain(b.loops.iter()).flatten() {
            let [x, y, z] = *pt;
            let r = (x - 0.1).hypot((y - 0.2) * 0.8 - (z - 0.3) * 0.6);
            assert!((r - 0.5).abs() < 1e-6 || (r - 1.5).abs() < 1e-6, "{pt:?}");
        }
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let read = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let h = &read["results"][0]["instances"][0]["handle"];
        let path = a
            .path
            .iter()
            .map(|p| p.map(|x| x * 1000.))
            .collect::<Vec<_>>();
        ok(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":path}}]),
        );
        let bytes = d.export_fm();
        let file: Value = serde_json::from_slice(&bytes).unwrap();
        let rows = file["scene"]["protos"][0]["faces"].as_array().unwrap();
        assert_eq!(rows.len(), 64);
        for (row, ring) in rows.iter().zip(a.loops) {
            assert_eq!(row["vertices"], json!(ring));
        }
        assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    }
}

#[test]
fn follow_arc_hole_miter_colors_and_stale_replay() {
    for reverse in [false, true] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
              {"op":"define_material","name":"A","rgb":[255,0,0]},
              {"op":"define_material","name":"B","rgb":[0,0,255]},
              {"op":"define_layer","name":"Finish"},
              {"op":"build_mesh","mesh":{
               "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[300,300,0],[300,700,0],[700,700,0],[700,300,0]],
               "edges":[[1,0],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3],[4,5,6,7]]]},
               "attributes":{"faces":[{"face":0,"layer":"Finish","material":"A","back_material":"B"}]}}
            ]),
        );
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let read = json!({"op":"read_meshes","targets":[target],"with_attributes":true});
        let get = |d: &mut Document| ok(d, "query", json!([read]))["results"][0].clone();
        let h = get(&mut d)["instances"][0]["handle"].clone();
        let edges = if reverse { [1, 0] } else { [0, 1] };
        ok(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"round_corner","edges":edges,"distance":250,"segments":8}}]),
        );
        let source = get(&mut d);
        let h = &source["instances"][0]["handle"];
        ok(
            &mut d,
            "apply",
            json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":source["definitions"][0]["edges"][9]},"offset":[0,0,100]}]),
        );
        let op = |path: Value, closed: bool| json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"follow_path","face":0,"path":path,"closed":closed}}]);
        let z = if reverse { -3000 } else { 3000 };
        let elbow = op(json!([[0, 0, 0], [0, 0, z], [4000, 0, z]]), false);
        ok(
            &mut d,
            "apply",
            json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
        );
        let locked = d.export_fm();
        let denied = run(&mut d, "apply", elbow.clone());
        assert_eq!(denied.error.unwrap().code, "layer");
        assert_eq!(d.export_fm(), locked);
        ok(&mut d, "undo", json!([]));
        let before = d.export_fm();
        let reject = run(
            &mut d,
            "apply",
            op(json!([[0, 0, 0], [0, 0, 50], [4000, 0, 50]]), false),
        );
        assert!(!reject.ok && reject.events.is_empty());
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "preview", elbow.clone());
        assert_eq!(d.export_fm(), before);
        let result = ok(&mut d, "apply", elbow.clone());
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        let stale = run(&mut d, "apply", elbow.clone());
        assert!(!stale.ok && stale.events.is_empty());
        assert_eq!(d.export_fm(), after);
        let file: Value = serde_json::from_slice(&after).unwrap();
        let p = &file["scene"]["protos"][0];
        let faces = p["faces"].as_array().unwrap();
        assert_eq!(faces.len(), 34);
        assert!(faces.iter().all(|f| f["layer"] == "Finish"));
        assert_eq!(faces[0]["mat"], if reverse { "A" } else { "B" });
        assert_eq!(faces[1]["mat"], if reverse { "B" } else { "A" });
        assert_eq!(faces[0]["back"]["mat"], faces[1]["mat"]);
        assert_eq!(faces[1]["back"]["mat"], faces[0]["mat"]);
        let e = p["edges"].as_array().unwrap();
        assert_eq!(e.len(), 80);
        let mut curves = std::collections::BTreeMap::new();
        for row in e {
            if let Some(id) = row["curve"].as_u64() {
                *curves.entry(id).or_insert(0) += 1;
            }
        }
        assert_eq!(curves.len(), 3);
        assert!(curves.values().all(|&n| n == 8));
        assert!(e.iter().any(|e| e["soft"] == true));
        let original: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(
            e[..16],
            original["scene"]["protos"][0]["edges"].as_array().unwrap()[..]
        );
        assert_eq!(file["scene"]["dimensions"], original["scene"]["dimensions"]);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        let mut opened = Document::from_fm(&after).unwrap();
        assert_eq!(opened.export_fm(), after);
        let references = json!({"op":"resolve_elements","target":target,"from":h,"elements":[{"kind":"face","index":0},{"kind":"edge","index":9}]});
        let response = ok(&mut opened, "query", json!([references]));
        for (i, n) in [0, 9].into_iter().enumerate() {
            let r = &response["results"][0]["matches"][i];
            assert_eq!(r["state"], "unique");
            assert_eq!(r["targets"], json!([n]));
        }
    }
}

#[test]
fn follow_attached_return_checks_the_stationary_sheet() {
    for shared in [false, true] {
        let mut d = Document::default();
        let mesh = if shared {
            json!({"points":[[0,0,0],[1000,0,0],[2000,0,0],[2000,1000,0],[1000,1000,0],[0,1000,0]],"faces":[[[0,1,4,5]],[[1,2,3,4]]]})
        } else {
            json!({"points":[[1000,0,0],[2000,0,0],[2000,1000,0],[1000,1000,0]],"faces":[[[0,1,2,3]]]})
        };
        let made = ok(
            &mut d,
            "apply",
            json!([{"op":"build_mesh","as":"sheet","mesh":mesh},{"op":"read_meshes","targets":[{"ref":"sheet"}]}]),
        );
        let h = &made["results"][1]["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        let before = d.export_fm();
        for height in [200., 0.05, 0., -500.] {
            let mut draft = Document::from_fm(&before).unwrap();
            let step = json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"follow_path","face":usize::from(shared),
                "path":[[1500,0,0],[1500,0,3000],[0,0,3000],[0,0,height]]}}]);
            let pass = !shared || height > 1.;
            for action in ["preview", "apply"] {
                let r = run(&mut draft, action, step.clone());
                assert_eq!(
                    r.ok, pass,
                    "shared={shared}, height={height}, {action}: {:?}",
                    r.error
                );
                if !pass || action == "preview" {
                    assert!(r.events.is_empty());
                    assert_eq!(draft.export_fm(), before);
                }
            }
        }
    }
}

#[test]
fn follow_attached_elbow_retains_sheet_and_lineage() {
    for sign in [1., -1.] {
        for shallow in [true, false] {
            let mut d = Document::default();
            let result = ok(
                &mut d,
                "apply",
                json!([
                    {"op":"define_material","name":"Top","rgb":[255,0,0]},
                    {"op":"define_material","name":"Back","rgb":[0,0,255]},
                    {"op":"define_layer","name":"Surface"},
                    {"op":"build_mesh","as":"sheet","mesh":{
                        "points":[[0,0,0],[1000,0,0],[2000,0,0],[2000,1000,0],[1000,1000,0],[0,1000,0]],
                        "faces":[[[0,1,4,5]],[[1,2,3,4]]]
                    },"attributes":{"faces":[{"face":1,"material":"Top","back_material":"Back","layer":"Surface"}]}},
                    {"op":"read_meshes","targets":[{"ref":"sheet"}]}
                ]),
            );
            let h = &result["results"][4]["instances"][0]["handle"];
            let target = json!({"id":h["path"][0]});
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[0,1]},"offset":[0,100,0]}]),
            );
            let before = d.export_fm();
            let end = if shallow {
                [2800., 0., 3000. * sign]
            } else {
                [4000., 0., 2000. * sign]
            };
            let path = json!([[2500, 0, 0], [2500, 0, 2000. * sign], end]);
            let edit = json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"follow_path","face":1,"path":path}}]);
            ok(&mut d, "preview", edit.clone());
            assert_eq!(d.export_fm(), before);
            let res = ok(&mut d, "apply", edit);
            assert_eq!(res["events"].as_array().unwrap().len(), 1);
            let after = d.export_fm();
            let scene =
                |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
            let a = scene(&before);
            let b = scene(&after);
            assert_eq!(a["dimensions"], b["dimensions"]);
            let p = &b["protos"][0];
            let faces = p["faces"].as_array().unwrap();
            assert_eq!(faces.len(), 11);
            assert_eq!(faces[0], a["protos"][0]["faces"][0]);
            assert_eq!(faces[1]["mat"], if sign > 0. { "Back" } else { "Top" });
            assert_eq!(faces[2]["mat"], if sign > 0. { "Top" } else { "Back" });
            let edges = p["edges"].as_array().unwrap();
            assert_eq!(edges.len(), 23);
            assert_eq!(
                edges.iter().filter(|e| e["soft"] == true).count(),
                if shallow { 2 } else { 0 }
            );
            assert!(edges.starts_with(a["protos"][0]["edges"].as_array().unwrap()));
            ok(&mut d, "undo", json!([]));
            assert_eq!(d.export_fm(), before);
            ok(&mut d, "redo", json!([]));
            assert_eq!(d.export_fm(), after);
            let mut reopened = Document::from_fm(&after).unwrap();
            let q = ok(
                &mut reopened,
                "query",
                json!([{"op":"resolve_elements","target":target,"from":h,"elements":[{"kind":"face","index":1},{"kind":"face","index":0}]}]),
            );
            assert_eq!(q["results"][0]["matches"][0]["targets"], json!([1, 2]));
            assert_eq!(q["results"][0]["matches"][1]["targets"], json!([0]));
        }
    }
}

#[test]
fn follow_attached_inclined_sheet_rejects_a_hidden_or_folded_neighbor() {
    for fault in 0..4 {
        let mut d = Document::default();
        let z = if fault == 1 { 1100 } else { 1500 };
        let made = ok(
            &mut d,
            "apply",
            json!([{"op":"build_mesh","as":"sheet","mesh":{
            "points":[[0,0,0],[4000,0,0],[4000,3000,1500],[0,3000,z]],
            "faces":[[[0,1,2]],[[0,2,3]]]
        }},{"op":"read_meshes","targets":[{"ref":"sheet"}]}]),
        );
        let h = &made["results"][1]["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        if fault >= 2 {
            let attr = if fault == 2 {
                json!({"face":1,"hidden":true})
            } else {
                ok(
                    &mut d,
                    "apply",
                    json!([{"op":"define_layer","name":"Support"}]),
                );
                json!({"face":1,"layer":"Support"})
            };
            ok(
                &mut d,
                "apply",
                json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"set_attributes","attributes":{"faces":[attr]}}}]),
            );
            if fault == 3 {
                ok(
                    &mut d,
                    "apply",
                    json!([{"op":"set_layer_state","name":"Support","locked":true}]),
                );
            }
        }
        let info = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let current = &info["results"][0]["instances"][0]["handle"];
        let before = d.export_fm();
        let result = run(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":current,"edit":{"kind":"follow_path","face":0,"path":[[5000,0,0],[5000,-500,1000]]}}]),
        );
        if fault == 0 {
            assert!(result.ok, "{:?}", result.error);
            let after = d.export_fm();
            let scene = serde_json::from_slice::<Value>(&after).unwrap();
            let faces = &scene["scene"]["protos"][0]["faces"];
            assert_eq!(faces.as_array().unwrap().len(), 6);
            for v in faces[2]["vertices"].as_array().unwrap() {
                assert!((v[2].as_f64().unwrap() * 2. - v[1].as_f64().unwrap() - 2.5).abs() < 1e-6);
            }
            Document::from_fm(&after).unwrap();
        } else {
            assert!(!result.ok && result.events.is_empty());
            assert_eq!(d.export_fm(), before);
        }
    }
}

#[test]
fn follow_attached_straight_panel_on_either_side() {
    for face in 0..2 {
        for signed in [-850., 850.] {
            let mut d = Document::default();
            let make = ok(
                &mut d,
                "apply",
                json!([
                    {"op":"rectangle","size":[2000,1000],"as":"a"},
                    {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"split_face","face":0,"vertices":[0,2]}},
                    {"op":"define_material","name":"Blue","rgb":[0,0,255]},
                    {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":face,"material":"Blue","double_sided":true}]}}},
                    {"op":"read_meshes","targets":[{"ref":"a"}]}
                ]),
            );
            let h = &make["results"][4]["instances"][0]["handle"];
            let target = json!({"id":h["path"][0]});
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[0,2]},"offset":[0,100,0]}]),
            );
            let before = d.export_fm();
            let job = |p: Value| json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"follow_path","face":face,"path":p,"closed":false}}]);
            for path in [
                json!([[3000, 0, 0], [3001, 0, signed]]),
                json!([[3000, 0, 10], [3000, 0, signed]]),
                json!([[3000, 0, 10], [3000, 0, signed], [4500, 0, signed]]),
                json!([[3000, 0, 0], [3000, 0, signed], [3000, 0, -signed]]),
            ] {
                let blocked = run(&mut d, "apply", job(path));
                assert!(!blocked.ok && blocked.events.is_empty());
                assert_eq!(d.export_fm(), before);
            }
            let mut closed = job(json!([
                [3000, 0, 0],
                [3000, 0, signed],
                [4500, 0, signed],
                [4500, 0, 0]
            ]));
            closed[0]["edit"]["closed"] = json!(true);
            for action in ["preview", "apply"] {
                let refused = run(&mut d, action, closed.clone());
                assert!(!refused.ok && refused.events.is_empty());
                assert_eq!(d.export_fm(), before);
            }
            let step = job(json!([[3000, 0, 0], [3000, 0, signed]]));
            let dry = ok(&mut d, "preview", step.clone());
            assert_eq!(dry["events"], json!([]));
            assert_eq!(d.export_fm(), before);
            let reply = ok(&mut d, "apply", step.clone());
            assert_eq!(reply["events"].as_array().unwrap().len(), 1);
            let after = d.export_fm();
            let scene =
                |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
            let a = scene(&before);
            let b = scene(&after);
            let m = &b["protos"][0];
            assert_eq!(m["faces"].as_array().unwrap().len(), 6);
            assert_eq!(m["edges"].as_array().unwrap().len(), 11);
            assert_eq!(b["dimensions"], a["dimensions"]);
            assert_eq!(m["faces"][1 - face], a["protos"][0]["faces"][1 - face]);
            assert_eq!(m["faces"][2]["mat"], "Blue");
            assert_eq!(m["faces"][2]["back"], true);
            for v in m["faces"][2]["vertices"].as_array().unwrap() {
                assert!((v[2].as_f64().unwrap() * 1000. - signed).abs() < 0.0001);
            }
            assert!(!run(&mut d, "apply", step).ok);
            ok(&mut d, "undo", json!([]));
            assert_eq!(d.export_fm(), before);
            ok(&mut d, "redo", json!([]));
            assert_eq!(d.export_fm(), after);
            let mut reopened = Document::from_fm(&after).unwrap();
            let q = ok(
                &mut reopened,
                "query",
                json!([{"op":"resolve_elements","target":target,"from":h,"elements":[{"kind":"face","index":face},{"kind":"face","index":1-face},{"kind":"edge","index":4}]}]),
            );
            let hits = &q["results"][0]["matches"];
            assert_eq!(hits[0]["targets"], json!([face, 2]));
            assert_eq!(hits[1]["targets"], json!([1 - face]));
            assert_eq!(hits[2]["targets"], json!([4]));
        }
    }
}

#[test]
fn miter_uses_the_original_profile_and_one_history_entry() {
    let mut d = Document::default();
    let step = profile(
        &mut d,
        json!([[0, 0, 0], [0, 0, 1000], [2000, 0, 1000]]),
        false,
    );
    let before = d.export_fm();
    ok(&mut d, "preview", step.clone());
    assert_eq!(before, d.export_fm());
    let r = ok(&mut d, "apply", step.clone());
    assert_eq!(r["events"].as_array().unwrap().len(), 1);
    let after = d.export_fm();
    assert!(!run(&mut d, "apply", step).ok);
    ok(&mut d, "undo", json!([]));
    assert_eq!(before, d.export_fm());
    ok(&mut d, "redo", json!([]));
    assert_eq!(after, d.export_fm());
    let d = Document::from_fm(&after).unwrap();
    let mut cache = DrawingCache::default();
    let scene = d.drawing(&mut cache).unwrap();
    assert_eq!(scene.dimensions.len(), 1);
    let mesh = &scene.definitions[0];
    assert_eq!(
        (mesh.points().len(), mesh.edges().len(), mesh.face_count()),
        (12, 20, 10)
    );
    for x in [0.2, 2.] {
        assert!(mesh
            .points()
            .iter()
            .any(|p| (p[2] - 0.8).abs() < 1e-6 && (p[0] - x).abs() < 1e-6));
    }
}
#[test]
fn sweep_softens_only_shallow_dihedrals_and_retains_dimension_bindings() {
    for (dx, soft) in [(0, 0), (1, 0), (300, 2), (1000, 0)] {
        let mut d = Document::default();
        let step = profile(
            &mut d,
            json!([[0, 0, 0], [0, 0, 1000], [dx, 0, 2000]]),
            false,
        );
        let before = d.export_fm();
        ok(&mut d, "preview", step.clone());
        assert_eq!(before, d.export_fm());
        let r = ok(&mut d, "apply", step);
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        let after = d.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let edges = file["scene"]["protos"][0]["edges"].as_array().unwrap();
        assert_eq!(
            edges.iter().filter(|e| e["soft"] == true).count(),
            soft,
            "dx={dx}"
        );
        let reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert_eq!(
            reopened
                .drawing(&mut DrawingCache::default())
                .unwrap()
                .dimensions
                .len(),
            1
        );
        ok(&mut d, "undo", json!([]));
        assert_eq!(before, d.export_fm());
        ok(&mut d, "redo", json!([]));
        assert_eq!(after, d.export_fm());
    }
}

#[test]
fn ring_reuses_first_station_without_a_cap() {
    let mut d = Document::default();
    let step = profile(
        &mut d,
        json!([[0, 0, 0], [0, 0, 1000], [2000, 0, 1000], [2000, 0, 0]]),
        true,
    );
    ok(&mut d, "apply", step);
    let d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let scene = d.drawing(&mut cache).unwrap();
    let mesh = &scene.definitions[0];
    assert_eq!(
        (mesh.points().len(), mesh.edges().len(), mesh.face_count()),
        (16, 32, 16)
    );
}
#[test]
fn section_with_a_hole_keeps_both_finishes_and_reuses_an_attached_rail() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
          {"op":"define_material","name":"A","rgb":[255,0,0]},
          {"op":"define_material","name":"B","rgb":[0,0,255]},
          {"op":"define_layer","name":"Finish"},
          {"op":"build_mesh","mesh":{
           "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[100,100,0],[100,900,0],[900,900,0],[900,100,0],[0,0,2000]],
           "edges":[[0,8]],"faces":[[[0,1,2,3],[4,5,6,7]]]},
           "attributes":{"edges":[{"edge":0,"layer":"Finish","material":"A"}],"faces":[{"face":0,"layer":"Finish","material":"A","back_material":"B"}]}}
        ]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let read = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    let step = json!([{"op":"edit_topology","target":target,"expected":handle,
 "edit":{"kind":"follow_path","face":0,"path":[[0,0,0],[0,0,2000]]}}]);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
    );
    let locked = d.export_fm();
    assert_eq!(
        run(&mut d, "apply", step.clone()).error.unwrap().code,
        "layer"
    );
    assert_eq!(d.export_fm(), locked);
    ok(&mut d, "undo", json!([]));
    ok(&mut d, "apply", step);
    let d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = DrawingCache::default();
    let drawing = d.drawing(&mut cache).unwrap();
    let mesh = &drawing.definitions[0];
    assert_eq!(
        (mesh.points().len(), mesh.edges().len(), mesh.face_count()),
        (16, 24, 10)
    );
    assert_eq!(mesh.face_loops(1).count(), 2);
    let table = mesh.attributes.unwrap();
    assert_eq!(table.edges[0].edge, 0);
    assert_eq!(table.edges[0].material.as_deref(), Some("A"));
    assert_eq!(table.faces.len(), 10);
    for row in &table.faces {
        assert_eq!(row.layer.as_deref(), Some("Finish"));
        let pair = if row.face == 0 {
            ("B", "A")
        } else {
            ("A", "B")
        };
        assert_eq!(
            (
                row.material.as_deref().unwrap(),
                row.back_material.as_deref().unwrap()
            ),
            pair
        );
    }
}

#[test]
fn route_uses_incidence_skips_bridges_and_binds_the_side_of_a_crossing() {
    use formo_core::model::display::FollowRoute::*;
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
           {"op":"rectangle","size":[100,100]},
           {"op":"linework","points":[[0,0,-1000],[0,0,1000],[0,0,2000],[2000,0,2000],[0,2000,2000]],"edges":[[0,1],[1,2],[2,3],[2,4]]}
        ]),
    );
    let mut cache = DrawingCache::default();
    let drawing = d.drawing(&mut cache).unwrap();
    let source = drawing.definitions[0].pick_source(&drawing.items[0].world);
    let guide = drawing.definitions[1].pick_source(&drawing.items[1].world);
    let trace = |r| source.follow_preview(0, &guide, r);
    for (forward, z) in [(true, 1.), (false, -1.)] {
        let p = trace(Trace(&[0], forward)).unwrap();
        assert_eq!(p.path, vec![[0.; 3], [0., 0., z]]);
    }
    assert_eq!(trace(Trace(&[0, 2], true)).unwrap().path.len(), 4);
    assert_eq!(trace(Selection(&[2, 0, 1])).unwrap().path.len(), 4);
    assert!(trace(Selection(&[1, 2, 3])).is_err());
    assert!(trace(Selection(&[0, 2])).is_err());
    assert!(trace(Selection(&[1, 1])).is_err());
    assert!(trace(Trace(&[usize::MAX], true)).is_err());
}

#[test]
fn reject_reversal_parallel_collapsed_inside_and_crossing() {
    for path in [
        json!([[0, 0, 0], [0, 0, 1000], [0, 0, 0]]),
        json!([[0, 0, 0], [100, 0, 0]]),
        json!([[0, 0, 0], [0, 0, 100], [2000, 0, 100]]),
        json!([
            [0, 0, 0],
            [0, 0, 2000],
            [1000, 0, 2000],
            [1000, 0, 600],
            [-500, 0, 600]
        ]),
    ] {
        let mut d = Document::default();
        let step = profile(&mut d, path, false);
        let before = d.export_fm();
        let r = run(&mut d, "apply", step);
        assert!(!r.ok && r.events.is_empty() && r.results.is_empty());
        assert_ne!(r.error.unwrap().code, "invalid_request");
        assert_eq!(before, d.export_fm());
    }
}
