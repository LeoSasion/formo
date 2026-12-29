// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};

fn call(doc: &mut Document, grant: Access, action: &str, steps: Value) -> formo_api::Reply {
    let req = json!({"version":1, "unit":"mm", "action":action,
        "base":doc.status().revision, "steps":steps});
    doc.execute_json(grant, &serde_json::to_vec(&req).unwrap())
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = call(doc, CONFIRMED, action, steps);
    assert!(reply.ok, "{:?}", reply.error);
    json!(reply)
}

fn reject(doc: &mut Document, grant: Access, action: &str, steps: Value, code: &str) {
    let before = doc.export_fm();
    let revision = doc.status().revision;
    let reply = call(doc, grant, action, steps);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(reply.error.unwrap().code, code);
    assert_eq!(doc.status().revision, revision);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn overlapping_faces_do_not_lose_area_when_dissolving_a_seam() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"build_mesh","as":"panels","mesh":{
                "points":[[0,0,0],[4000,0,0],[2000,4000,0],[2000,1000,0]],
                "edges":[[0,1]],"faces":[[[0,1,2]],[[1,0,3]]]}},
            {"op":"read_meshes","targets":[{"ref":"panels"}]}
        ]),
    );
    let h = &made["results"][1]["instances"][0]["handle"];
    let original = doc.export_fm();
    for edit in [
        json!({"kind":"merge_faces","edge":0}),
        json!({"kind":"erase_elements","elements":[{"kind":"edge","index":0}],"keep_shared":false}),
    ] {
        let steps = json!([{"op":"edit_topology","target":{"id":h["path"][0]},"expected":h,"edit":edit}]);
        for action in ["preview", "apply"] {
            reject(&mut doc, CONFIRMED, action, steps.clone(), "winding");
        }
    }
    ok(&mut doc, "undo", json!([]));
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), original);
}

#[test]
fn circle_wire_erasure_preserves_original_rim_and_turns_only_with_a_complete_guide() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Sketch"},{"op":"activate_layer","name":"Sketch"},
            {"op":"define_material","name":"Violet","rgb":[120,60,190]},
            {"op":"radial_profile","origin":[2000,1000,0],"radius":1000,"smooth":true,"sides":24,"as":"first"},
            {"op":"read_meshes","targets":[{"ref":"first"}]}
        ]),
    );
    let h = &made["results"][4]["instances"][0]["handle"];
    let target = json!({"id":h["path"][0]});
    ok(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[3,15]},"offset":[0,200,0]}]),
    );
    let step = json!({"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"erase_elements","elements":[{"kind":"face","index":0}],"keep_shared":false}});
    let scene = |data: &[u8]| serde_json::from_slice::<Value>(data).unwrap()["scene"].clone();
    let initial = doc.export_fm();
    let denied = call(&mut doc, Access::OWNER, "apply", json!([step]));
    assert!(!denied.ok && denied.events.is_empty());
    for variant in 0..3 {
        let mut bad = step.clone();
        match variant {
            0 => bad["edit"]["elements"][0]["kind"] = json!("edge"),
            1 => bad["expected"]["stamp"] = json!("stale"),
            _ => bad["edit"]["keep_shared"] = json!(true),
        }
        let r = call(&mut doc, CONFIRMED, "apply", json!([bad]));
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(doc.export_fm(), initial);
    }
    ok(&mut doc, "preview", json!([step]));
    assert_eq!(doc.export_fm(), initial);
    let response = ok(&mut doc, "apply", json!([step]));
    assert_eq!(response["events"].as_array().unwrap().len(), 1);
    let wire = doc.export_fm();
    let w = scene(&wire);
    assert_eq!(w["groups"][0]["ext"]["formo.mesh.v1"], 6);
    assert_eq!(w["groups"][0]["layer"], "Sketch");
    assert_eq!(
        w["protos"][0]["edges"],
        scene(&initial)["protos"][0]["edges"]
    );
    assert_eq!(w["protos"][0]["faces"], json!([]));
    assert_eq!(w["dimensions"], scene(&initial)["dimensions"]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), initial);
    assert!(!call(&mut doc, Access::OWNER, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), initial);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), wire);
    doc = Document::from_fm(&wire).unwrap();
    let draw = |d: &mut Document, x: [f64; 3]| {
        let req = json!({"version":1,"action":"apply","base":d.status().revision,"unit":"mm","steps":[
            {"op":"radial_profile","origin":[2000,1000,0],"radius":1000,"smooth":true,"sides":24,
            "plane":{"normal":[x[1],-x[0],0.],"x_hint":x}}]});
        d.execute_gesture(serde_json::from_value(req).unwrap())
    };
    let mut painted = Document::from_fm(&wire).unwrap();
    ok(
        &mut painted,
        "apply",
        json!([{"op":"paint","target":target,"material":"Violet"}]),
    );
    let before = painted.export_fm();
    let lost = draw(&mut painted, [1., 0., 0.]);
    assert!(!lost.ok && lost.events.is_empty());
    assert_eq!(painted.export_fm(), before);
    // If a chord barely grazes the circumference, no stable junction exists.
    let (s, c) = 0.001f64.to_radians().sin_cos();
    let grazing = draw(&mut doc, [c, s, 0.]);
    assert!(!grazing.ok && grazing.events.is_empty());
    assert_eq!(doc.export_fm(), wire);
    for degrees in [30f64, -45., 120.] {
        let (s, c) = degrees.to_radians().sin_cos();
        let mut draft = Document::from_fm(&wire).unwrap();
        let aligned = draw(&mut draft, [c, s, 0.]);
        assert!(aligned.ok, "aligned {degrees} {:?}", aligned.error);
        let data = draft.export_fm();
        let shape = scene(&data);
        assert_eq!(shape["protos"][0]["edges"].as_array().unwrap().len(), 48);
        assert_eq!(shape["protos"][0]["faces"].as_array().unwrap().len(), 1);
        draft = Document::from_fm(&data).unwrap();
        let h = ok(
            &mut draft,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        )["results"][0]["instances"][0]["handle"]
            .clone();
        let path = w["protos"][0]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| [0, 1, 2].map(|i| 1000. * r["a"][i].as_f64().unwrap()))
            .collect::<Vec<_>>();
        ok(
            &mut draft,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"revolve","face":0,"path":path}}]),
        );
        let out = scene(&draft.export_fm());
        let a = out["protos"][0]["edges"].as_array().unwrap();
        assert_eq!(a.len(), 552);
        for i in 0..48 {
            for k in ["a", "b", "curve"] {
                assert_eq!(a[i][k], shape["protos"][0]["edges"][i][k]);
            }
        }
    }
    for degrees in [7.5f64, 33., -7.5, -33., 97.5] {
        let (s, c) = degrees.to_radians().sin_cos();
        let mut draft = Document::from_fm(&wire).unwrap();
        let angled = draw(&mut draft, [c, s, 0.]);
        assert!(angled.ok, "{degrees} {:?}", angled.error);
        assert_eq!(angled.events.len(), 1);
        let pair = draft.export_fm();
        ok(&mut draft, "undo", json!([]));
        assert_eq!(draft.export_fm(), wire);
        ok(&mut draft, "redo", json!([]));
        assert_eq!(draft.export_fm(), pair);
        check_off_station(&pair, &w, &target, h, degrees);
    }
    let added = draw(&mut doc, [1., 0., 0.]);
    assert!(added.ok, "{:?}", added.error);
    let pair = doc.export_fm();
    let paired = scene(&pair);
    assert_eq!(paired["groups"][0]["ext"]["formo.mesh.v1"], 7);
    assert_eq!(paired["dimensions"], w["dimensions"]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), wire);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), pair);
    doc = Document::from_fm(&pair).unwrap();
    let current = |d: &mut Document| {
        ok(d, "query", json!([{"op":"read_meshes","targets":[target]}]))["results"][0]["instances"]
            [0]["handle"]
            .clone()
    };
    let h2 = current(&mut doc);
    ok(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":target,"expected":h2,
        "edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"material":"Violet","double_sided":true}]}}}]),
    );
    let profile = doc.export_fm();
    let path = w["protos"][0]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| [0, 1, 2].map(|i| row["a"][i].as_f64().unwrap() * 1000.))
        .collect::<Vec<_>>();
    let spin = json!({"op":"edit_topology","target":target,"expected":current(&mut doc),"edit":{"kind":"revolve","face":0,"path":path}});
    ok(&mut doc, "preview", json!([spin]));
    assert_eq!(doc.export_fm(), profile);
    let r=doc.execute_gesture(serde_json::from_value(json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,"steps":[spin]})).unwrap());
    assert!(r.ok, "{:?}", r.error);
    assert_eq!(json!(r)["events"].as_array().unwrap().len(), 1);
    let after = doc.export_fm();
    let shell = scene(&after);
    assert_eq!(shell["dimensions"], w["dimensions"]);
    let p = &shell["protos"][0];
    let faces = p["faces"].as_array().unwrap();
    let edges = p["edges"].as_array().unwrap();
    assert_eq!((edges.len(), faces.len()), (552, 288));
    assert!(faces
        .iter()
        .all(|r| r["mat"] == "Violet" && r["back"] == true));
    assert!(edges.iter().all(|e| e["soft"] == true));
    for i in 0..48 {
        for key in ["a", "b", "curve"] {
            assert_eq!(edges[i][key], paired["protos"][0]["edges"][i][key]);
        }
    }
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), profile);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    doc = Document::from_fm(&after).unwrap();
    let refs = ok(
        &mut doc,
        "query",
        json!([{"op":"resolve_elements","target":target,"from":h,
        "elements":[{"kind":"face","index":0},{"kind":"edge","index":12}]}]),
    );
    assert_eq!(refs["results"][0]["matches"][0]["targets"], json!([]));
    assert_eq!(refs["results"][0]["matches"][1]["targets"], json!([12]));
    for (bytes, version) in [(&wire, 6), (&pair, 7), (&after, 7)] {
        let original = std::str::from_utf8(bytes).unwrap();
        let changed = original.replacen(
            &format!("\"formo.mesh.v1\":{version}"),
            "\"formo.mesh.v1\":5",
            1,
        );
        assert_ne!(changed, original);
        assert!(Document::from_fm(changed.as_bytes()).is_err());
    }
}

fn check_off_station(pair: &[u8], w: &Value, target: &Value, first: &Value, degrees: f64) {
    let mut doc = Document::from_fm(pair).unwrap();
    let scene =
        |d: &Document| serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"].clone();
    let paired = scene(&doc);
    let initial = &paired["protos"][0];
    let edges = initial["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 53);
    assert_eq!(initial["faces"].as_array().unwrap().len(), 2);
    assert_eq!(paired["groups"][0]["layer"], "Sketch");
    assert_eq!(paired["groups"][0]["ext"]["formo.mesh.v1"], 10);
    let mut path = Vec::new();
    let mut cuts = Vec::new();
    for i in 0..24 {
        let e = &edges[i];
        assert_eq!(e["a"], w["protos"][0]["edges"][i]["a"]);
        path.push(e["a"].clone());
        if e["b"] != edges[(i + 1) % 24]["a"] {
            let tail = &edges[48 + cuts.len()];
            assert_eq!(tail["a"], e["b"]);
            assert_eq!(tail["b"], edges[(i + 1) % 24]["a"]);
            assert_eq!(tail["curve"], e["curve"]);
            cuts.push(path.len());
            path.push(e["b"].clone());
        }
    }
    assert_eq!(cuts.len(), 2);
    path.rotate_left(4);
    if degrees < 0. {
        path.reverse();
    }
    let current = |d: &mut Document| {
        ok(d, "query", json!([{"op":"read_meshes","targets":[target]}]))["results"][0]["instances"]
            [0]["handle"]
            .clone()
    };
    let h = current(&mut doc);
    let turn = |handle: &Value| json!({"op":"edit_topology","target":target,"expected":handle,"edit":{"kind":"revolve","face":usize::from(degrees<0.),"path":path}});
    let run = |d: &mut Document, step: Value| {
        d.execute_gesture(serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","base":d.status().revision,"steps":[step]})).unwrap())
    };
    for variant in 0..5 {
        let mut other = Document::from_fm(pair).unwrap();
        if variant == 0 {
            ok(
                &mut other,
                "apply",
                json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":cuts},"offset":[0,0,200]}]),
            );
        } else if variant == 1 {
            ok(
                &mut other,
                "apply",
                json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"material":"Violet","double_sided":true}]}}}]),
            );
        } else if variant == 2 {
            ok(
                &mut other,
                "apply",
                json!([{"op":"activate_layer","name":formo_api::DEFAULT_LAYER},{"op":"set_layer_state","name":"Sketch","locked":true}]),
            );
        }
        let mut step = turn(&current(&mut other));
        if variant == 3 {
            step["edit"]["path"][0][0] = json!(99.);
        }
        if variant == 4 {
            step["expected"]["stamp"] = json!("stale");
        }
        let prior = other.export_fm();
        let blocked = run(&mut other, step);
        assert!(
            !blocked.ok && blocked.events.is_empty(),
            "{variant} {degrees}"
        );
        assert_eq!(other.export_fm(), prior);
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"material":"Violet","double_sided":true},{"face":1,"material":"Violet","double_sided":true}]}}}]),
    );
    let original = doc.export_fm();
    let step = turn(&current(&mut doc));
    let preview = call(
        &mut doc,
        Access::OWNER,
        "preview",
        json!([{"op":"edit_topology","target":target,"expected":step["expected"],"edit":{"kind":"revolve","face":step["edit"]["face"],"path":path.iter().map(|p|[0,1,2].map(|i|p[i].as_f64().unwrap()*1000.)).collect::<Vec<_>>()}}]),
    );
    assert!(
        preview.ok && preview.events.is_empty(),
        "{degrees} {:?}",
        preview.error
    );
    assert_eq!(doc.export_fm(), original);
    let result = run(&mut doc, step);
    assert!(result.ok, "{degrees} {:?}", result.error);
    assert_eq!(result.events.len(), 1);
    let shell = scene(&doc);
    assert_eq!(shell["dimensions"], w["dimensions"]);
    let mesh = &shell["protos"][0];
    assert_eq!(mesh["faces"].as_array().unwrap().len(), 288);
    assert!(mesh["faces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["mat"] == "Violet" && f["back"] == true));
    let out = mesh["edges"].as_array().unwrap();
    assert_eq!(out.len(), 552);
    assert!(out.iter().all(|e| e["soft"] == true));
    for i in 0..24 {
        for k in ["a", "b", "curve"] {
            assert_eq!(out[i][k], w["protos"][0]["edges"][i][k]);
        }
        assert_eq!(out[24 + i]["curve"], edges[24 + i]["curve"]);
    }
    let expected: f64 = match degrees {
        7.5 => 0.,
        -7.5 => -15.,
        33. => 30.,
        -33. => -30.,
        97.5 => 90.,
        _ => panic!(),
    };
    let (s, c) = expected.to_radians().sin_cos();
    for edge in &out[24..48] {
        let p = &edge["a"];
        assert!((s * p[0].as_f64().unwrap() - c * p[1].as_f64().unwrap()).abs() < 1e-6);
    }
    assert!((out[24]["a"][0].as_f64().unwrap() - c).abs() < 1e-6);
    assert!((out[24]["a"][1].as_f64().unwrap() - s).abs() < 1e-6);
    let after = doc.export_fm();
    for data in [pair, after.as_slice()] {
        for damage in 0..4 {
            let mut bad: Value = serde_json::from_slice(data).unwrap();
            let ext = &mut bad["scene"]["groups"][0]["ext"];
            match damage {
                0 => ext["formo.mesh.v1"] = json!(7),
                1 => ext["formo.crossing.v1"]["frame"][0][0] = json!(1.1),
                2 => ext["formo.crossing.v1"]["wire"] = json!(1),
                _ => ext["formo.crossing.v1"]["rims"][1]["sides"] = json!(0),
            }
            assert!(
                Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
                "{damage}"
            );
        }
    }
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let mut reopened = Document::from_fm(&after).unwrap();
    let refs = ok(
        &mut reopened,
        "query",
        json!([{"op":"resolve_elements","target":target,"from":h,
        "elements":[{"kind":"vertex","index":cuts[0]},{"kind":"edge","index":50},{"kind":"vertex","index":26},{"kind":"face","index":1}]}]),
    );
    for row in refs["results"][0]["matches"].as_array().unwrap() {
        assert_eq!(row["targets"], json!([]));
    }
    let old = ok(
        &mut reopened,
        "query",
        json!([{"op":"resolve_elements","target":target,"from":first,
        "elements":(0..24).map(|i|json!({"kind":"edge","index":i})).collect::<Vec<_>>()}]),
    );
    for i in 0..24 {
        assert_eq!(old["results"][0]["matches"][i]["targets"], json!([i]));
    }
}

#[test]
fn circle_wire_reunion_keeps_the_original_vertices_dimension_and_curve() {
    for (face, normal) in [
        (true, [0., 0., 1.]),
        (false, [0., 0., 1.]),
        (true, [0., -0.6, 0.8]),
        (false, [0., -0.6, 0.8]),
    ] {
        let mut doc = Document::default();
        let rows = ok(
            &mut doc,
            "apply",
            json!([
                {"op":"define_material","name":"Red","rgb":[180,60,60]},
                {"op":"radial_profile","origin":[2000,1000,0],"radius":1000,"smooth":true,"sides":12,"plane":{"normal":normal,"x_hint":[1.,0.,0.]},"as":"disk"},
                {"op":"read_meshes","targets":[{"ref":"disk"}]}
            ]),
        );
        let h = &rows["results"][2]["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        ok(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":target,"binding":{"kind":"vertices","expected":h,"vertices":[3,9]},"offset":[200,0,0]}]),
        );
        let scene = |d: &Document| {
            serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"].clone()
        };
        let initial = scene(&doc);
        let elements = if face {
            json!([{"kind":"face","index":0}])
        } else {
            Value::Array(
                (0..12)
                    .rev()
                    .map(|i| json!({"kind":"edge","index":i}))
                    .collect(),
            )
        };
        let group = json!({"op":"group_elements","whole":[],"name":"circle","selections":[{"id":target["id"],"expected":h,"elements":elements}]});
        let detach = json!({"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"erase_elements","elements":elements,"keep_shared":true}});
        let r = call(&mut doc, Access::OWNER, "apply", json!([group, detach]));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.events.len(), 1);
        let grouped = doc.export_fm();
        let id = scene(&doc)["groups"][1]["uid"].clone();
        let explode = |d: &mut Document| {
            d.execute_gesture(
                serde_json::from_value(
                    json!({"version":1,"action":"apply","base":d.status().revision,
            "steps":[{"op":"ungroup","id":id}]}),
                )
                .unwrap(),
            )
        };
        let mut painted = Document::from_fm(&grouped).unwrap();
        ok(
            &mut painted,
            "apply",
            json!([{"op":"paint","target":target,"material":"Red"}]),
        );
        let prior = painted.export_fm();
        let r = explode(&mut painted);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(painted.export_fm(), prior);
        doc = Document::from_fm(&grouped).unwrap();
        let r = explode(&mut doc);
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.events.len(), 1);
        let after = scene(&doc);
        assert_eq!(after["groups"][0]["ext"]["formo.mesh.v1"], 8);
        assert_eq!(after["protos"], initial["protos"]);
        assert_eq!(after["dimensions"], initial["dimensions"]);
        let final_bytes = doc.export_fm();
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), grouped);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), final_bytes);
        doc = Document::from_fm(&final_bytes).unwrap();
        let refs = ok(
            &mut doc,
            "query",
            json!([{"op":"resolve_elements","target":target,"from":h,
            "elements":[{"kind":"vertex","index":3},{"kind":"edge","index":10},{"kind":"face","index":0}]}]),
        );
        let links = &refs["results"][0]["matches"];
        assert_eq!(links[0]["targets"], json!([3]));
        assert_eq!(links[1]["targets"], json!([10]));
        assert_eq!(
            links[2]["targets"],
            if face { json!([]) } else { json!([0]) }
        );
        let data = std::str::from_utf8(&final_bytes).unwrap();
        let invalid = data.replacen("\"formo.mesh.v1\":8", "\"formo.mesh.v1\":6", 1);
        assert!(Document::from_fm(invalid.as_bytes()).is_err());
        round_trip_pull(&mut doc, &target, h, normal, if face { 1. } else { -1. });
    }
}

fn round_trip_pull(
    doc: &mut Document,
    target: &Value,
    original: &Value,
    normal: [f64; 3],
    sign: f64,
) {
    let scene =
        |d: &Document| serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"].clone();
    let handle = |d: &mut Document| {
        ok(d, "query", json!([{"op":"read_meshes","targets":[target]}]))["results"][0]["instances"]
            [0]["handle"]
            .clone()
    };
    let h = handle(doc);
    ok(
        doc,
        "apply",
        json!([
            {"op":"define_material","name":"Blue","rgb":[0,0,190]},
            {"op":"define_layer","name":"Skin"},
            {"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"material":"Red","back_material":"Blue","layer":"Skin"}]}}}
        ]),
    );
    let before = scene(doc);
    let pull = |h: &Value, face: usize, d: f64| json!({"op":"edit_topology","target":target,"expected":h,"edit":{"kind":"pull_face","face":face,"distance":d}});
    let first = handle(doc);
    let mut upper = None;
    for (face, distance, z) in [
        (0, sign * 400., sign * 0.4),
        (1, 100., sign * 0.5),
        (1, -125., sign * 0.375),
    ] {
        let h = handle(doc);
        let step = pull(&h, face, distance);
        let old = doc.export_fm();
        let axis = ok(
            doc,
            "query",
            json!([{"op":"pull_target","target":target,"expected":h,"face":face}]),
        );
        for (i, component) in normal.into_iter().enumerate() {
            assert!(
                (axis["results"][0]["axis"][i].as_f64().unwrap()
                    - component * if face == 0 { 1. } else { sign })
                .abs()
                    < 1e-7
            );
        }
        let mut locked = Document::from_fm(&old).unwrap();
        ok(
            &mut locked,
            "apply",
            json!([{"op":"set_layer_state","name":"Skin","locked":true}]),
        );
        let unchanged = locked.export_fm();
        let refuse = call(&mut locked, Access::OWNER, "apply", json!([step]));
        assert!(!refuse.ok && refuse.events.is_empty());
        assert_eq!(locked.export_fm(), unchanged);
        if face == 1 {
            for bad in [pull(&first, 0, 100.), pull(&h, 2, 500.), pull(&h, 1, -600.)] {
                let r = call(doc, Access::OWNER, "apply", json!([bad]));
                assert!(!r.ok && r.events.is_empty());
                assert_eq!(doc.export_fm(), old);
            }
        }
        ok(doc, "preview", json!([step]));
        assert_eq!(doc.export_fm(), old);
        let r = ok(doc, "apply", json!([step]));
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        let now = scene(doc);
        assert_eq!(now["dimensions"], before["dimensions"]);
        assert_eq!(now["groups"][0]["ext"]["formo.mesh.v1"], 9);
        let p = &now["protos"][0];
        let rows = p["edges"].as_array().unwrap();
        assert_eq!(
            &rows[..12],
            before["protos"][0]["edges"].as_array().unwrap().as_slice()
        );
        let new_id = upper.get_or_insert_with(|| rows[12]["curve"].clone());
        assert!(new_id.is_number() && *new_id != rows[0]["curve"]);
        assert!(rows[12..24]
            .iter()
            .all(|e| e["curve"] == *new_id && (e["a"][2].as_f64().unwrap() - z).abs() < 1e-6));
        assert_eq!(rows.len(), 36);
        assert!(rows[24..].iter().all(|e| e["soft"] == true));
        let faces = p["faces"].as_array().unwrap();
        assert_eq!(faces.len(), 14);
        assert_eq!(faces[0]["mat"], if sign > 0. { "Blue" } else { "Red" });
        assert_eq!(faces[1]["mat"], "Red");
        assert_eq!(faces[1]["layer"], "Skin");
        assert!(faces[2..].iter().all(|f| f["mat"] == "Red"));
        let raised = doc.export_fm();
        ok(doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), old);
        ok(doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), raised);
        *doc = Document::from_fm(&raised).unwrap();
        let refs = ok(
            doc,
            "query",
            json!([{"op":"resolve_elements","target":target,"from":original,
                "elements":[{"kind":"edge","index":7},{"kind":"vertex","index":9}]}]),
        );
        let matches = &refs["results"][0]["matches"];
        assert_eq!(matches[0]["targets"], json!([7]));
        assert_eq!(matches[1]["targets"], json!([9]));
        for change in 0..4 {
            let mut bad = serde_json::from_slice::<Value>(&raised).unwrap();
            let ext = &mut bad["scene"]["groups"][0]["ext"];
            match change {
                0 => ext["formo.mesh.v1"] = json!(8),
                1 => ext["formo.section.v1"]["height"] = json!(-z),
                2 => ext["formo.section.v1"]["radius"] = json!(2.),
                _ => bad["scene"]["protos"][0]["edges"][24]["soft"] = json!(false),
            }
            assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
    }
}

#[test]
fn reviewed_root_owner_transfers_to_first_survivor_only_on_confirmation() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"leaf","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0],"as":"peer"},
            {"op":"instance","target":{"ref":"leaf"},"origin":[4000,0,0]},
            {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let id = |i: usize| ids[i].as_str().unwrap().to_owned();
    let remove = |doc: &mut Document, grant| {
        doc.remove_reviewed_groups(grant, doc.status().revision, vec![id(0)], &[])
    };
    let before = d.export_fm();
    reject(
        &mut d,
        CONFIRMED,
        "apply",
        json!([{"op":"remove_objects","ids":[ids[0]]}]),
        "definition_conflict",
    );
    assert!(!remove(&mut d, Access::OWNER).ok);
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_objects","targets":[{"id":ids[2]}],"edit":{"op":"set_locked","locked":true}}]),
    );
    let locked = d.export_fm();
    assert!(!remove(&mut d, CONFIRMED).ok);
    assert_eq!(d.export_fm(), locked);
    ok(&mut d, "undo", json!([]));
    let reply = remove(&mut d, CONFIRMED);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    assert_eq!(reply.events[0].changes.removed, vec![id(0)]);
    assert!(reply.events[0]
        .changes
        .definitions
        .iter()
        .any(|x| x.prototype_id == id(1) && x.membership));
    let after = d.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    let rows = ok(&mut reopened, "query", json!([{"op":"list"}]));
    let rows = rows["results"][0]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["prototype_id"] == ids[1]));
    let read = ok(
        &mut reopened,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":ids[2]}]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    ok(
        &mut reopened,
        "apply",
        json!([{"op":"edit_topology","target":{"id":ids[2]},"expected":handle,
            "scope":{"kind":"definition","expected":2},
            "edit":{"kind":"split_edge","edge":0,"parameter":0.5}}]),
    );
    let edited = reopened.export_fm();
    let file: Value = serde_json::from_slice(&edited).unwrap();
    let scene = &file["scene"];
    assert_eq!(scene["protos"].as_array().unwrap().len(), 1);
    assert_eq!(scene["protos"][0]["edges"].as_array().unwrap().len(), 5);
    assert_eq!(Document::from_fm(&edited).unwrap().export_fm(), edited);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(reopened.export_fm(), after);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    assert!(!call(&mut d, Access::OWNER, "redo", json!([])).ok);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
}

fn building() -> (Document, Vec<String>) {
    let bytes = include_bytes!("../../../tests/data/standalone/revised-building.fm");
    let file: Value = serde_json::from_slice(bytes).unwrap();
    let ids = file["scene"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["uid"].as_str().unwrap().to_string())
        .collect();
    (Document::from_fm(bytes).unwrap(), ids)
}

fn remove(ids: Value) -> Value {
    json!([{"op":"remove_objects", "ids":ids}])
}

#[test]
fn confirmed_group_removal_checks_nested_members_permissions_and_revision_atomically() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_layer","name":"Tiles"},{"op":"activate_layer","name":"Tiles"},
            {"op":"rectangle","size":[1000,1000]},
            {"op":"activate_layer","name":"Layer 0"},{"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let root = ok(
        &mut d,
        "apply",
        json!([{"op":"group_objects","ids":[ids[0]],"name":"Panel"}]),
    )["events"][0]["changes"]["created"][0]
        .clone();
    reject(
        &mut d,
        CONFIRMED,
        "apply",
        remove(json!([root])),
        "placement",
    );
    let targets = vec![
        ids[1].as_str().unwrap().to_owned(),
        root.as_str().unwrap().to_owned(),
    ];
    let before = d.export_fm();
    let base = d.status().revision;
    let denied = d.remove_confirmed_objects(Access::OWNER, base.clone(), targets.clone());
    assert_eq!(denied.error.unwrap().code, "permission");
    assert_eq!(d.export_fm(), before);
    for state in [
        json!({"op":"set_layer_state","name":"Tiles","locked":true}),
        json!({"op":"set_layer_state","name":"Tiles","visible":false}),
    ] {
        ok(&mut d, "apply", json!([state]));
        let locked = d.export_fm();
        let now = d.status().revision;
        for (rev, code) in [(base.clone(), "conflict"), (now.clone(), "locked")] {
            let denied = d.remove_confirmed_objects(CONFIRMED, rev, targets.clone());
            assert_eq!(denied.error.unwrap().code, code);
            assert!(denied.events.is_empty());
            assert_eq!(d.status().revision, now);
            assert_eq!(d.export_fm(), locked);
        }
        ok(&mut d, "undo", json!([]));
    }
    let reply = d.remove_confirmed_objects(CONFIRMED, d.status().revision, targets);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let after = d.export_fm();
    Document::from_fm(&after).unwrap();
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    reject(&mut d, Access::OWNER, "redo", json!([]), "permission");
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
}

#[test]
fn confirmed_group_instances_use_exact_review_and_keep_peer_dimension_paths() {
    for remove_first in [true, false] {
        let mut doc = Document::default();
        ok(
            &mut doc,
            "apply",
            json!([
                {"op":"rectangle","as":"panel","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}]},
                {"op":"place_assembly","name":"B","children":[{"op":"instance","target":{"ref":"panel"},"origin":[4000,0,0]}]}
            ]),
        );
        let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        let roots = &file["scene"]["groups"];
        let row = |i: usize| roots[i]["uid"].as_str().unwrap().to_owned();
        let member = |i: usize| roots[i]["children"][0]["uid"].as_str().unwrap().to_owned();
        let i = if remove_first { 1 } else { 2 };
        let j = 3 - i;
        let target = json!({"root_id":row(j),"path":[member(j)]});
        ok(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":target,"binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}]),
        );
        let before = doc.export_fm();
        let rev = doc.status().revision;
        for guard in [
            json!({"op":"edit_objects","targets":[{"id":row(j)}],"edit":{"op":"set_locked","locked":true}}),
            json!({"op":"edit_objects","targets":[{"id":row(j)}],"edit":{"op":"set_hidden","hidden":true}}),
            json!({"op":"set_document_data","plugin":"fixture","value":{"note":member(j)},
                "schema":{"to":{"version":1,"objects":[target]}}}),
        ] {
            let mut guarded = Document::from_fm(&before).unwrap();
            ok(&mut guarded, "apply", json!([guard]));
            let prior = guarded.export_fm();
            let blocked = guarded.remove_reviewed_groups(
                CONFIRMED,
                guarded.status().revision,
                vec![row(0), row(i)],
                &[member(i)],
            );
            assert!(!blocked.ok && blocked.events.is_empty(), "{blocked:?}");
            assert_eq!(guarded.export_fm(), prior);
        }
        let mut partial = Document::from_fm(&before).unwrap();
        let transferred = partial.remove_reviewed_groups(
            CONFIRMED,
            partial.status().revision,
            vec![row(0), row(i)],
            &[member(i)],
        );
        assert!(transferred.ok, "{transferred:?}");
        let mut survivor = Document::from_fm(&partial.export_fm()).unwrap();
        let lines = json!([{"op":"list_dimensions","limit":10}]);
        assert_eq!(
            ok(&mut survivor, "query", lines.clone())["results"],
            ok(&mut doc, "query", lines)["results"]
        );
        let denied = partial.remove_reviewed_groups(
            CONFIRMED,
            partial.status().revision,
            vec![row(j)],
            &[member(j)],
        );
        assert!(!denied.ok && denied.events.is_empty());
        ok(&mut partial, "undo", json!([]));
        assert_eq!(partial.export_fm(), before);
        for (access, root, links) in [
            (Access::OWNER, row(i), vec![member(i)]),
            (CONFIRMED, row(i), vec![]),
            (CONFIRMED, row(i), vec![member(j)]),
            (CONFIRMED, row(i), vec![member(i), member(i)]),
            (CONFIRMED, row(j), vec![member(j)]),
        ] {
            let result = doc.remove_reviewed_groups(access, rev.clone(), vec![root], &links);
            assert!(!result.ok && result.events.is_empty());
            assert_eq!(doc.status().revision, rev);
            assert_eq!(doc.export_fm(), before);
        }
        let reply = doc.remove_reviewed_groups(CONFIRMED, rev.clone(), vec![row(i)], &[member(i)]);
        assert!(reply.ok, "{reply:?}");
        assert_eq!(reply.events.len(), 1);
        let changes = &reply.events[0].changes;
        assert_eq!(changes.definitions.len(), 1);
        assert!(changes.definitions[0].membership && !changes.definitions[0].geometry);
        assert_eq!(changes.definitions[0].prototype_id, row(0));
        let saved = doc.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(reopened.export_fm(), saved);
        let read = ok(
            &mut reopened,
            "query",
            json!([{"op":"measure","target":target}]),
        );
        assert_eq!(read["results"][0]["geometry"]["edges"], 4);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        let stale = doc.remove_reviewed_groups(CONFIRMED, rev, vec![row(i)], &[member(i)]);
        assert!(!stale.ok && stale.events.is_empty());
        let denied = call(&mut doc, Access::OWNER, "redo", json!([]));
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), saved);
    }
}

#[test]
fn reviewed_owner_and_groups_keep_survivors_linked_and_require_exact_review() {
    for reverse in [false, true] {
        let mut d = Document::default();
        ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","as":"panel","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}]},
                {"op":"place_assembly","name":"B","children":[{"op":"instance","target":{"ref":"panel"},"origin":[4000,0,0]}]},
                {"op":"instance","target":{"ref":"panel"},"origin":[6000,0,0]}
            ]),
        );
        let before = d.export_fm();
        let file: Value = serde_json::from_slice(&before).unwrap();
        let roots = &file["scene"]["groups"];
        let row = |i: usize| roots[i]["uid"].as_str().unwrap().to_owned();
        let child = |i: usize| roots[i]["children"][0]["uid"].as_str().unwrap().to_owned();
        let mut ids = vec![row(0), row(1), row(2), row(3)];
        let mut members = vec![child(1), child(2)];
        let rev = d.status().revision;
        for (access, selection, review) in [
            (CONFIRMED, ids.clone(), vec![]),
            (Access::OWNER, ids.clone(), members.clone()),
            (CONFIRMED, vec![row(0), row(3)], vec![child(1)]),
            (CONFIRMED, vec![row(0), row(1), row(3)], vec![]),
            (CONFIRMED, vec![row(0), row(2), row(3)], vec![child(1)]),
            (CONFIRMED, vec![row(0), row(1), row(2)], vec![child(2)]),
            (CONFIRMED, ids.clone(), vec![child(2), child(1)]),
        ] {
            let reply = d.remove_reviewed_groups(access, rev.clone(), selection, &review);
            assert!(!reply.ok && reply.events.is_empty());
            assert_eq!(d.export_fm(), before);
            assert_eq!(d.status().revision, rev);
        }
        for mask in 0usize..7 {
            let mut selection = vec![row(0)];
            let mut review = Vec::new();
            let mut paths = Vec::new();
            for i in 1..=3 {
                if mask & (1 << (i - 1)) != 0 {
                    selection.push(row(i));
                    if i < 3 {
                        review.push(child(i));
                    }
                } else {
                    let mut path = vec![row(i)];
                    if i < 3 {
                        path.push(child(i));
                    }
                    paths.push(path);
                }
            }
            if reverse {
                selection.reverse();
                review.reverse();
            }
            let mut live = Document::from_fm(&before).unwrap();
            let original_rev = live.status().revision;
            let removed = live.remove_reviewed_groups(
                CONFIRMED,
                original_rev.clone(),
                selection.clone(),
                &review,
            );
            assert!(removed.ok, "{mask} {removed:?}");
            assert_eq!(removed.events.len(), 1);
            assert_eq!(removed.events[0].changes.removed, selection);
            assert!(
                !live
                    .remove_reviewed_groups(CONFIRMED, original_rev, selection, &review)
                    .ok
            );
            let after = live.export_fm();
            let reopened = Document::from_fm(&after).unwrap();
            assert_eq!(reopened.export_fm(), after);
            for doc in [&live, &reopened] {
                for path in paths.iter().filter(|p| p.len() == 2) {
                    doc.capture_family_geometry(
                        &doc.status().revision,
                        path,
                        paths.len(),
                        &[formo_api::Element {
                            kind: formo_api::ElementKind::Face,
                            index: 0,
                        }],
                    )
                    .unwrap();
                }
            }
            ok(&mut live, "undo", json!([]));
            assert_eq!(live.export_fm(), before);
            assert!(!call(&mut live, Access::OWNER, "redo", json!([])).ok);
            ok(&mut live, "redo", json!([]));
            assert_eq!(live.export_fm(), after);
        }
        if reverse {
            ids.reverse();
            members.reverse();
        }
        let reply = d.remove_reviewed_groups(CONFIRMED, rev, ids, &members);
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let definitions = &reply.events[0].changes.definitions;
        assert_eq!(definitions.len(), 1);
        assert_eq!(definitions[0].prototype_id, row(0));
        assert!(definitions[0].geometry && definitions[0].membership);
        let removed = d.export_fm();
        assert_eq!(
            serde_json::from_slice::<Value>(&removed).unwrap()["scene"]["groups"],
            json!([])
        );
        Document::from_fm(&removed).unwrap();
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        Document::from_fm(&d.export_fm()).unwrap();
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), removed);
    }
}

#[test]
fn confirmed_group_without_top_owner_transfers_or_retires_the_nested_definition() {
    for first in [1, 2] {
        let mut d = Document::default();
        ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","as":"a","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"a"}},
                {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]}]},
                {"op":"place_assembly","name":"B","children":[{"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]}]}
            ]),
        );
        let data: Value = serde_json::from_slice(&d.export_fm()).unwrap();
        let id = |i: usize| {
            data["scene"]["groups"][i]["uid"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let member = |i: usize| {
            data["scene"]["groups"][i]["children"][0]["uid"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        ok(
            &mut d,
            "apply",
            json!([{"op":"make_unique","target":{"id":id(0)}}]),
        );
        let original = d.export_fm();
        let mut d = Document::from_fm(&original).unwrap();
        for i in [first, 3 - first] {
            let before = d.export_fm();
            let base = d.status().revision;
            let denied = d.remove_confirmed_objects(CONFIRMED, base.clone(), vec![id(i)]);
            assert!(!denied.ok && denied.events.is_empty());
            let other =
                d.remove_reviewed_groups(CONFIRMED, base.clone(), vec![id(i)], &[member(3 - i)]);
            assert!(!other.ok && other.events.is_empty());
            assert_eq!(d.export_fm(), before);
            let removed = d.remove_reviewed_groups(CONFIRMED, base, vec![id(i)], &[member(i)]);
            assert!(removed.ok && removed.events.len() == 1, "{removed:?}");
            assert!(removed.events[0].changes.definitions.is_empty());
            let after = d.export_fm();
            assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
            ok(&mut d, "undo", json!([]));
            assert_eq!(d.export_fm(), before);
            ok(&mut d, "redo", json!([]));
            assert_eq!(d.export_fm(), after);
            if i == first {
                let survivor = 3 - i;
                let read = ok(
                    &mut d,
                    "query",
                    json!([{"op":"measure","target":{"root_id":id(survivor),"path":[member(survivor)]}}]),
                );
                assert_eq!(read["results"][0]["geometry"]["edges"], 4);
            }
        }
        ok(&mut d, "undo", json!([]));
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), original);
    }
}

#[test]
fn confirmed_group_removal_preserves_referenced_children_and_shared_definitions() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"a"},"binding":{"kind":"span","axis":"x"},"offset":[0,100,0]},
            {"op":"box","size":[200,300,3600],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"place_assembly","name":"hall","children":[{"op":"instance","target":{"ref":"post"}}]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let root = ok(
        &mut d,
        "apply",
        json!([{"op":"group_objects","ids":[ids[0]],"name":"Floor"}]),
    )["events"][0]["changes"]["created"][0]
        .clone();
    let before = d.export_fm();
    let rev = d.status().revision;
    for (id, code) in [(&root, "object_in_use"), (&ids[2], "definition_conflict")] {
        let reply =
            d.remove_confirmed_objects(CONFIRMED, rev.clone(), vec![id.as_str().unwrap().into()]);
        assert_eq!(reply.error.unwrap().code, code);
        assert!(reply.events.is_empty());
        assert_eq!(d.status().revision, rev);
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn confirmed_definition_erase_binds_one_family_and_requires_permission_again_on_redo() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let mut doc = Document::default();
    let added = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]}
        ]),
    );
    let ids = &added["events"][0]["changes"]["created"];
    let target = json!({"id":ids[0]});
    let read = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    let erase = json!({"op":"edit_topology","target":target,"expected":handle,
        "scope":{"kind":"definition","expected":2},
        "edit":{"kind":"erase_elements","elements":[{"kind":"face","index":0}],"keep_shared":false}});
    let native = |doc: &mut Document, access: Access, steps: Value| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","base":doc.status().revision,"steps":steps}),
        )
        .unwrap();
        doc.execute_from(
            access,
            request,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
        )
    };
    let before = doc.export_fm();
    let revision = doc.status().revision;
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([erase]),
        "invalid_request",
    );
    let mut wrong = erase.clone();
    wrong["scope"]["expected"] = json!(1);
    let mut another = erase.clone();
    another["target"]["id"] = ids[1].clone();
    for (access, steps) in [
        (Access::OWNER, json!([erase])),
        (CONFIRMED, json!([wrong])),
        (CONFIRMED, json!([another])),
        (CONFIRMED, json!([erase, erase])),
        (CONFIRMED, json!([erase,{"op":"set_north","degrees":45}])),
    ] {
        let reply = native(&mut doc, access, steps);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!(doc.status().revision, revision);
        assert_eq!(doc.export_fm(), before);
    }
    let reply = native(&mut doc, CONFIRMED, json!([erase]));
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    assert_eq!(json!(reply.events[0].changes.updated), *ids);
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let root = ids[0].as_str().unwrap().to_owned();
    let path = std::slice::from_ref(&root);
    let undo = call(&mut doc, CONFIRMED, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    assert!(doc.erased_selection(&reply.events[0], path).is_none());
    let restored = doc.erased_selection(&undo.events[0], path).unwrap();
    assert!(restored.whole.is_empty());
    assert_eq!(restored.parts.len(), 1);
    assert_eq!(json!(restored.parts[&root]), erase["edit"]["elements"]);
    let sibling = ids[1].as_str().unwrap().to_owned();
    for other in [&[][..], std::slice::from_ref(&sibling)] {
        let rows = doc.erased_selection(&undo.events[0], other).unwrap();
        assert!(rows.parts.is_empty() && rows.whole.is_empty());
    }
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    let redo = call(&mut doc, CONFIRMED, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    assert!(doc.erased_selection(&undo.events[0], path).is_none());
    let rows = doc.erased_selection(&redo.events[0], path).unwrap();
    assert!(rows.parts.is_empty() && rows.whole.is_empty());
}

#[test]
fn mixed_guides_require_an_exact_native_removal_and_rollback_on_a_locked_guide() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let mut doc = Document::default();
    let added = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[500,300,200]},
            {"op":"define_layer","name":"Survey"},
            {"op":"activate_layer","name":"Survey"},
            {"op":"add_guide","point":[100,50,0]},
            {"op":"activate_layer","name":"Layer 0"}
        ]),
    );
    let id = &added["events"][0]["changes"]["created"][0];
    let steps = json!([{"op":"remove_objects","ids":[id]},{"op":"remove_guides","indices":[0]}]);
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        steps.clone(),
        "invalid_request",
    );
    let native = |doc: &mut Document, access, steps: Value, plugin: Option<String>| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","base":doc.status().revision,"steps":steps}),
        )
        .unwrap();
        doc.execute_from(
            access,
            request,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: plugin,
            },
        )
    };
    let before = doc.export_fm();
    for (grant, s, plugin, code) in [
        (Access::OWNER, steps.clone(), None, "permission"),
        (
            CONFIRMED,
            steps.clone(),
            Some("example.cut".into()),
            "permission",
        ),
        (
            CONFIRMED,
            json!([steps[1], steps[0]]),
            None,
            "invalid_request",
        ),
        (
            CONFIRMED,
            json!([steps[0],{"op":"add_guide","point":[0,0,0]},steps[1]]),
            None,
            "invalid_request",
        ),
        (
            CONFIRMED,
            json!([steps[0],{"op":"remove_guides","indices":(0..255).collect::<Vec<_>>()}]),
            None,
            "invalid_request",
        ),
    ] {
        let reply = native(&mut doc, grant, s, plugin);
        assert!(reply.events.is_empty() && reply.results.is_empty());
        assert_eq!(reply.error.unwrap().code, code);
        assert_eq!(doc.export_fm(), before);
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"Survey","locked":true}]),
    );
    let locked = doc.export_fm();
    let rev = doc.status().revision;
    let reply = native(&mut doc, CONFIRMED, steps.clone(), None);
    assert_eq!(reply.error.unwrap().code, "layer");
    assert!(reply.events.is_empty() && reply.results.is_empty());
    assert_eq!(doc.export_fm(), locked);
    assert_eq!(doc.status().revision, rev);
    ok(&mut doc, "undo", json!([]));
    let reply = native(&mut doc, CONFIRMED, steps, None);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let changes = json!(&reply.events[0].changes);
    assert_eq!(changes["removed"], json!([id]));
    assert_eq!(changes["guides_changed"], true);
    let after = doc.export_fm();
    let undo = call(&mut doc, CONFIRMED, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    assert!(doc.erased_selection(&undo.events[0], &[]).is_none());
    let (objects, guides, dimensions, labels) = doc.erased_rows(&undo.events[0], &[]).unwrap();
    assert_eq!(json!(objects.whole), json!([id]));
    assert!(objects.parts.is_empty() && dimensions.is_empty() && labels.is_empty());
    assert_eq!(guides, [0]);
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn native_erase_replays_the_exact_reviewed_rows_only_at_the_live_undo() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;

    let mut doc = Document::default();
    let added = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"add_guide","point":[0,500,0],"parallel_to":[[0,0,0],[1000,0,0]],"distance":-250},
            {"op":"add_guide","point":[100,0,0]},
            {"op":"add_guide","point":[0,0,1000]}
        ]),
    );
    let ids = &added["events"][0]["changes"]["created"];
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"add_fixed_dimension","points":[[0,0,0],[3000,0,0]],"offset":[0,750,0]},
            {"op":"add_dimension","target":{"id":ids[0]},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    let source = EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    };
    for text in ["North", "South"] {
        let request = serde_json::from_value(json!({"version":1,"action":"apply",
            "base":doc.status().revision,"steps":[{"op":"edit_leader","edit":{"kind":"place",
            "anchor":[500,1000,1000],"at":[1000,1000,2000],"text":text}}]}))
        .unwrap();
        let placed = doc.execute_from(CONFIRMED, request, &RequestControl::default(), &source);
        assert!(placed.ok, "{:?}", placed.error);
    }
    let target = json!({"id":ids[1]});
    let read = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    let elements = json!([{"kind":"edge","index":2},{"kind":"face","index":0}]);
    let erase = json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"erase_elements","elements":elements,"keep_shared":false}});
    let roots = json!({"op":"remove_selected_roots","ids":[ids[0]]});
    let guides = json!({"op":"remove_guides","indices":[2,0]});
    let dims = json!({"op":"edit_dimension","edit":{"kind":"remove","indices":[1]}});
    let labels = json!({"op":"edit_leader","edit":{"kind":"remove_many","indices":[0]}});
    let one = json!({"op":"edit_leader","edit":{"kind":"remove","index":1}});
    let before = doc.export_fm();
    let empty = |doc: &Document, event: &formo_api::Event, path: &[String]| {
        let (geometry, g, d, l) = doc.erased_rows(event, path).unwrap();
        assert!(geometry.whole.is_empty() && geometry.parts.is_empty());
        assert!(g.is_empty() && d.is_empty() && l.is_empty());
    };
    for (steps, geometry, g, d, l) in [
        (json!([guides]), false, vec![2, 0], vec![], vec![]),
        (json!([dims]), false, vec![], vec![1], vec![]),
        (json!([one]), false, vec![], vec![], vec![1]),
        (
            json!([dims, guides, labels]),
            false,
            vec![2, 0],
            vec![1],
            vec![0],
        ),
        (
            json!([dims, roots, erase, guides, labels]),
            true,
            vec![2, 0],
            vec![1],
            vec![0],
        ),
    ] {
        let request = serde_json::from_value(json!({"version":1,"action":"apply",
            "base":doc.status().revision,"steps":steps}))
        .unwrap();
        let applied = doc.execute_from(CONFIRMED, request, &RequestControl::default(), &source);
        assert!(applied.ok, "{steps}: {applied:?}");
        assert_eq!(applied.events.len(), 1);
        empty(&doc, &applied.events[0], &[]);
        let after = doc.export_fm();
        assert_ne!(after, before);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let undo = call(&mut doc, CONFIRMED, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        let event = &undo.events[0];
        let (picked, lines, dimensions, leaders) = doc.erased_rows(event, &[]).unwrap();
        assert_eq!((lines, dimensions, leaders), (g, d, l));
        if geometry {
            assert_eq!(json!(picked.whole), json!([ids[0]]));
            assert_eq!(picked.parts.len(), 1);
            assert_eq!(json!(picked.parts[ids[1].as_str().unwrap()]), elements);
        } else {
            assert!(picked.whole.is_empty() && picked.parts.is_empty());
        }
        empty(&doc, event, &[ids[0].as_str().unwrap().to_owned()]);
        let reconstructed = serde_json::from_value(json!(event)).unwrap();
        assert!(doc.erased_rows(&reconstructed, &[]).is_none());
        reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
        let redo = call(&mut doc, CONFIRMED, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
        assert!(doc.erased_rows(event, &[]).is_none());
        empty(&doc, &redo.events[0], &[]);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn crossed_arc_painted_slices_and_healed_pairs_keep_original_references() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let mut edges = [
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 7],
            [7, 6],
            [6, 5],
            [5, 4],
            [4, 0],
            [1, 5],
            [2, 6],
        ];
        let mut faces = [[[0, 1, 5, 4]], [[1, 2, 6, 5]], [[2, 3, 7, 6]]];
        if reverse {
            edges.reverse();
            faces.reverse();
        }
        let made = call(
            &mut doc,
            CONFIRMED,
            "apply",
            json!([
                {"op":"define_layer","name":"Panel"},
                {"op":"define_material","name":"A","rgb":[24,12,99]},
                {"op":"define_material","name":"B","rgb":[92,44,12]},
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[750,0,0],[1500,0,0],[2000,0,0],[0,2000,2000],[750,2000,2000],[1500,2000,2000],[2000,2000,2000]],
                    "edges":edges,"faces":faces},
                 "attributes":{"faces":[{"face":1,"layer":"Panel","material":"A","back_material":"B"}]}}
            ]),
        );
        assert!(made.ok, "{:?}", made.error);

        let t = json!({"id":made.events[0].changes.created[0]});
        let mut points = [[0., 0.75, 0.75], [1., 1., 1.], [2., 0.75, 0.75]];
        if reverse {
            points.reverse();
        }
        let split = doc.execute_gesture(
            serde_json::from_value(
                json!({"version":1,"base":doc.status().revision,"unit":"m","action":"apply",
            "steps":[{"op":"get","target":t},{"op":"draw_curve","points":points}]}),
            )
            .unwrap(),
        );
        assert!(split.ok, "{:?}", split.error);
        let read = json!({"op":"read_meshes","targets":[t],"with_attributes":true});
        let info = ok(&mut doc, "query", json!([read]))["results"][0].clone();
        let h = &info["instances"][0]["handle"];
        let edge = |i: usize| json!({"kind":"edge","index":i});
        let face = |i: usize| json!({"kind":"face","index":i});
        let copy = |e: Value| json!([{"op":"copy_elements","target":t,"expected":h,"elements":e}]);
        let erase = |e: Value| json!([{"op":"edit_topology","target":t,"expected":h,"edit":{"kind":"erase_elements","elements":e,"keep_shared":false}}]);
        let run = (14..18).map(edge).collect::<Vec<_>>();
        let panel = copy(json!([face(1)]));
        let clear = erase(json!(run));
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            copy(json!([edge(15), edge(16)])),
            "curve_selection",
        );
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            copy(json!([face(1), edge(17)])),
            "curve_selection",
        );
        let denied = call(&mut doc, Access::OWNER, "apply", clear.clone());
        assert!(!denied.ok && denied.events.is_empty());
        let plain = doc.export_fm();
        let c = ok(&mut doc, "apply", panel.clone());
        assert_eq!(c["events"].as_array().unwrap().len(), 1);
        let copied = doc.export_fm();
        let file: Value = serde_json::from_slice(&copied).unwrap();
        let p = &file["scene"]["protos"][1];
        assert_eq!(p["faces"].as_array().unwrap().len(), 1);
        let paint = &p["faces"][0];
        assert_eq!(paint["mat"], "A");
        assert_eq!(paint["back"]["mat"], "B");
        let marks = p["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["curve"].as_u64())
            .collect::<Vec<_>>();
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0], marks[1]);
        assert_ne!(file["scene"]["protos"][0]["edges"][14]["curve"], marks[0]);
        assert_eq!(Document::from_fm(&copied).unwrap().export_fm(), copied);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), plain);
        ok(
            &mut doc,
            "apply",
            json!([{"op":"set_layer_state","name":"Panel","locked":true}]),
        );
        reject(&mut doc, CONFIRMED, "apply", clear.clone(), "layer");
        reject(&mut doc, CONFIRMED, "apply", panel, "layer");
        ok(&mut doc, "undo", json!([]));
        let bind = |v: Value| json!([{"op":"add_dimension","target":t,"binding":{"kind":"vertices","expected":h,"vertices":v},"offset":[0,0,100]}]);
        ok(
            &mut doc,
            "apply",
            bind(info["definitions"][0]["edges"][15].clone()),
        );
        let protected = doc.export_fm();
        let blocked = call(&mut doc, CONFIRMED, "apply", clear.clone());
        assert!(!blocked.ok && blocked.events.is_empty());
        assert_eq!(doc.export_fm(), protected);
        ok(&mut doc, "undo", json!([]));
        ok(&mut doc, "apply", bind(json!([1, 5])));
        let before = doc.export_fm();
        let result = ok(&mut doc, "apply", clear);
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let after = doc.export_fm();
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
        let mut reopened = Document::from_fm(&after).unwrap();
        let elements = (0..6)
            .map(face)
            .chain((14..18).map(edge))
            .collect::<Vec<_>>();
        let references = json!({"op":"resolve_elements","target":t,"from":h,"elements":elements});
        let r = ok(&mut reopened, "query", json!([read, references]));
        let mesh = &r["results"][0]["definitions"][0];
        assert_eq!(mesh["faces"].as_array().unwrap().len(), 3);
        assert_eq!(mesh["edges"].as_array().unwrap().len(), 14);
        assert_eq!(
            r["results"][0]["attributes"][0]["faces"],
            json!([{"face":1,"material":"A","back_material":"B","layer":"Panel"}])
        );
        let rows = r["results"][1]["matches"].as_array().unwrap();
        let mut ids = std::collections::BTreeMap::new();
        for row in &rows[..6] {
            assert_eq!(row["state"], "unique");
            *ids.entry(row["targets"][0].as_u64().unwrap()).or_insert(0) += 1;
        }
        assert_eq!(ids.len(), 3);
        assert!(ids.values().all(|&n| n == 2));
        assert!(rows[6..].iter().all(|r| r["targets"] == json!([])));
    }
}

#[test]
fn hidden_boundary_is_not_an_independent_copy_or_erase_target() {
    let mut doc = Document::default();
    let result = ok(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[1500,0,0],[1500,1000,0]],
            "edges":[[4,5],[0,1]],"hidden":[0,1],"faces":[[[0,1,2,3]]]
        }}]),
    );
    let target = json!({"id":result["events"][0]["changes"]["created"][0]});
    let meshes = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &meshes["results"][0]["instances"][0]["handle"];
    let face = json!({"kind":"face","index":0});
    let wire = json!({"kind":"edge","index":0});
    let rim = json!({"kind":"edge","index":1});
    let copy =
        |e: Value| json!([{"op":"copy_elements","target":target,"expected":handle,"elements":e}]);
    for rows in [json!([wire]), json!([rim]), json!([face, wire])] {
        reject(&mut doc, CONFIRMED, "apply", copy(rows), "hidden");
    }
    let erase = json!([{"op":"edit_topology","target":target,"expected":handle,"edit":{
        "kind":"erase_elements","elements":[face,rim],"keep_shared":false}}]);
    reject(&mut doc, CONFIRMED, "apply", erase, "hidden");
    let before = doc.export_fm();
    ok(&mut doc, "apply", copy(json!([face])));
    let after = doc.export_fm();
    let file: Value = serde_json::from_slice(&after).unwrap();
    let new_edges = file["scene"]["protos"][1]["edges"].as_array().unwrap();
    assert_eq!(new_edges.len(), 4);
    assert_eq!(new_edges.iter().filter(|e| e["hidden"] == true).count(), 1);
    assert_eq!(new_edges[0]["hidden"], true);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(
        Document::from_fm(&after).unwrap().export_fm(),
        doc.export_fm()
    );
}

#[test]
fn hole_erase_rejects_a_reveal_and_a_wire_passing_through_the_fill() {
    for wall in [false, true] {
        let mut doc = Document::default();
        let mut mesh = json!({
            "points":[[0,0,0],[4000,0,0],[4000,4000,0],[0,4000,0],[1000,1000,0],[3000,1000,0],[3000,3000,0],[1000,3000,0],[2000,2000,-500],[2000,2000,500]],
            "edges":[[4,5],[8,9]],"faces":[[[0,1,2,3],[7,6,5,4]]]
        });
        if wall {
            mesh["points"][8] = json!([1000, 1000, 500]);
            mesh["points"][9] = json!([3000, 1000, 500]);
            mesh["faces"]
                .as_array_mut()
                .unwrap()
                .push(json!([[4, 5, 9, 8]]));
        }
        let added = ok(&mut doc, "apply", json!([{"op":"build_mesh","mesh":mesh}]));
        let target = json!({"id":added["events"][0]["changes"]["created"][0]});
        let read = ok(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let handle = &read["results"][0]["instances"][0]["handle"];
        let steps = json!([{"op":"edit_topology","target":target,"expected":handle,"edit":{
            "kind":"erase_elements","elements":[{"kind":"edge","index":0}],"keep_shared":false}}]);
        for action in ["preview", "apply"] {
            reject(
                &mut doc,
                CONFIRMED,
                action,
                steps.clone(),
                if wall { "seam" } else { "join_conflict" },
            );
        }
    }
}

#[test]
fn local_component_multiple_sources_are_bound_and_atomic() {
    use formo_api::{EventEntry, EventSource};
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Panel"},
            {"op":"define_material","name":"Sun","rgb":[200,150,50]},
            {"op":"define_material","name":"Shade","rgb":[10,20,30]},
            {"op":"build_mesh","mesh":{"points":[[2000,1000,0],[3000,1000,0],[3000,2000,0],[2000,2000,0]],
            "faces":[[[0,1,2,3]]]},"attributes":{"faces":[{"face":0,"layer":"Panel","material":"Sun","back_material":"Shade"}]}},
            {"op":"rectangle","size":[1000,1000],"origin":[3000,1000,0]},
            {"op":"rectangle","size":[1000,1000],"origin":[2000,1000,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let read = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":ids[0]},{"id":ids[1]},{"id":ids[2]}]}]),
    );
    let selection = |i: usize| json!({"id":ids[i],"expected":read["results"][0]["instances"][i]["handle"],"elements":[{"kind":"face","index":0}]});
    let step =
        |a: Value, b: Value| json!({"op":"component_elements","name":"Pair","selections":[a,b]});
    let valid = step(selection(0), selection(1));
    let send = |doc: &mut Document, action: &str, steps: Value, plugin, success: bool| {
        let original = doc.export_fm();
        let status = doc.status();
        let req = serde_json::from_value(
            json!({"version":1,"base":status.revision,"unit":"mm","action":action,"steps":steps}),
        )
        .unwrap();
        let r = doc.execute_from(
            Access::OWNER,
            req,
            &Default::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: plugin,
            },
        );
        assert_eq!(r.ok, success, "{r:?}");
        if !success || action == "preview" {
            assert!(r.events.is_empty());
            assert_eq!(doc.export_fm(), original);
            assert_eq!(doc.status(), status);
        } else {
            assert_eq!(r.events.len(), 1);
        }
        r
    };
    let mut stale = selection(1);
    stale["expected"] = selection(0)["expected"].clone();
    let mut invalid = selection(1);
    invalid["elements"][0]["index"] = json!(2);
    for steps in [
        json!([step(selection(0), stale)]),
        json!([step(selection(0), invalid)]),
        json!([step(selection(0), selection(0))]),
        json!([step(selection(0), selection(2))]),
        json!([valid,{"op":"rectangle","size":[1000,1000]}]),
    ] {
        send(&mut doc, "apply", steps, None, false);
    }
    reject(&mut doc, CONFIRMED, "apply", json!([valid]), "permission");
    send(
        &mut doc,
        "apply",
        json!([valid]),
        Some("plugin.example".into()),
        false,
    );
    send(&mut doc, "preview", json!([valid]), None, true);
    let before = doc.export_fm();
    let applied = send(&mut doc, "apply", json!([valid]), None, true);
    let changes = &applied.events[0].changes;
    assert_eq!(changes.created.len(), 1);
    assert_eq!(changes.updated.len(), 2);
    assert!(changes.removed.is_empty());
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    let read = ok(
        &mut reopened,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":changes.created[0]}]}]),
    );
    let result = &read["results"][0];
    assert_eq!(
        result["instances"][0]["object"]["translation"],
        json!([2., 1., 0.]),
        "{result}"
    );
    let drawing = reopened.drawing(&mut Default::default()).unwrap();
    let def = drawing.definitions.last().unwrap();
    assert_eq!(def.edges().len(), 7);
    let face = &def.attributes.unwrap().faces[0];
    assert_eq!(face.layer.as_deref(), Some("Panel"));
    assert_eq!(face.material.as_deref(), Some("Sun"));
    assert_eq!(face.back_material.as_deref(), Some("Shade"));
    send(&mut doc, "undo", json!([]), None, true);
    assert_eq!(doc.export_fm(), before);
    send(&mut doc, "redo", json!([]), None, true);
    assert_eq!(doc.export_fm(), after);
    send(&mut doc, "undo", json!([]), None, true);
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"Panel","locked":true}]),
    );
    let denied = send(&mut doc, "apply", json!([valid]), None, false);
    assert_eq!(denied.error.unwrap().code, "layer");
    ok(&mut doc, "undo", json!([]));
    ok(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":ids[1]},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
    );
    let mut full = selection(1);
    for i in 0..4 {
        full["elements"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"edge","index":i}));
    }
    let denied = send(
        &mut doc,
        "apply",
        json!([step(selection(0), full)]),
        None,
        false,
    );
    assert_eq!(denied.error.unwrap().code, "object_in_use");
}

#[test]
fn local_component_only_detaches_the_exact_new_definition_in_one_native_event() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[500,200],"origin":[2000,500,0]},
            {"op":"rectangle","size":[500,200],"origin":[3000,500,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let target = json!({"id":ids[0]});
    let meshes = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &meshes["results"][0]["instances"][0]["handle"];
    let elements = json!([{"kind":"face","index":0}]);
    let copy = json!({"op":"copy_elements","target":target,"as":"panel","expected":handle,"elements":elements});
    let name = json!({"op":"rename","target":{"ref":"panel"},"name":"Panel"});
    let promote = json!({"op":"make_component","target":{"ref":"panel"}});
    let detach = json!({"op":"edit_topology","target":target,"expected":handle,"edit":{"kind":"erase_elements","elements":elements,"keep_shared":true}});
    let plan = json!([copy, name, promote, detach]);
    let before = doc.export_fm();
    reject(
        &mut doc,
        Access::OWNER,
        "apply",
        plan.clone(),
        "invalid_request",
    );
    let native = |doc: &mut Document, steps: Value, plugin| {
        let req = serde_json::from_value(
            json!({"version":1,"action":"apply","base":doc.status().revision,"steps":steps}),
        )
        .unwrap();
        doc.execute_from(
            Access::OWNER,
            req,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: plugin,
            },
        )
    };
    let mut bad_source = detach.clone();
    bad_source["target"]["id"] = ids[1].clone();
    let mut bad_rows = detach.clone();
    bad_rows["edit"]["elements"] = json!([{"kind":"edge","index":0}]);
    for bad in [
        json!([copy, name, promote, bad_source]),
        json!([copy, name, promote, bad_rows]),
        json!([copy, name, detach]),
        json!([copy,name,{"op":"make_component","target":target},detach]),
        json!([copy,name,promote,{"op":"translate","target":{"ref":"panel"},"delta":[1,0,0]},detach]),
    ] {
        let reply = native(&mut doc, bad, None);
        assert_eq!(reply.error.unwrap().code, "invalid_request");
        assert!(reply.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    assert!(!native(&mut doc, plan.clone(), Some("example.cut".into())).ok);
    assert_eq!(doc.export_fm(), before);
    let reply = native(&mut doc, plan, None);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let change = &reply.events[0].changes;
    assert_eq!(change.created.len(), 1);
    assert_eq!(json!(change.updated), json!([ids[0]]));
    assert!(change.removed.is_empty());
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn every_subset_preserves_survivor_order_indexes_and_both_history_directions() {
    let mut doc = Document::default();
    let make = Value::Array(
        (0..6)
            .map(|i| json!({"op":"box","size":[100+i,100,100]}))
            .collect(),
    );
    let reply = ok(&mut doc, "apply", make);
    let ids = reply["events"][0]["changes"]["created"].as_array().unwrap();
    let before = doc.export_fm();
    for mask in 1usize..64 {
        let selected = |i: usize| mask & (1usize << i) != 0;
        let removed: Vec<_> = (0..6)
            .rev()
            .filter(|&i| selected(i))
            .map(|i| &ids[i])
            .collect();
        let keep: Vec<_> = (0..6).filter(|&i| !selected(i)).map(|i| &ids[i]).collect();
        let applied = ok(&mut doc, "apply", remove(json!(removed)));
        assert_eq!(
            applied["results"][0],
            json!({"kind":"removed","ids":removed})
        );
        assert_eq!(applied["events"][0]["changes"]["removed"], json!(removed));
        let after = doc.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let file: Value = serde_json::from_slice(&after).unwrap();
        let order: Vec<_> = file["scene"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| &g["uid"])
            .collect();
        assert_eq!(order, keep);
        for (i, id) in ids.iter().enumerate() {
            let get = json!([{"op":"get","target":{"id":id}}]);
            if selected(i) {
                reject(&mut doc, Access::READ, "query", get, "not_found");
            } else {
                assert_eq!(
                    ok(&mut doc, "query", get)["results"][0]["object"]["id"],
                    *id
                );
            }
        }
        for _ in 0..2 {
            let undo = ok(&mut doc, "undo", json!([]));
            assert_eq!(undo["events"][0]["changes"]["created"], json!(removed));
            assert_eq!(doc.export_fm(), before);
            let redo = ok(&mut doc, "redo", json!([]));
            assert_eq!(
                redo["events"][0]["changes"],
                applied["events"][0]["changes"]
            );
            assert_eq!(doc.export_fm(), after);
        }
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn removing_a_wall_and_one_instance_keeps_all_four_dimensions_and_the_view() {
    let (mut doc, ids) = building();
    let before = doc.export_fm();
    let query =
        json!([{"op":"list_dimensions","limit":10},{"op":"measure","target":{"id":ids[6]}}]);
    let measured = ok(&mut doc, "query", query.clone())["results"].clone();
    let origin = doc.status().revision;
    let selected = json!([ids[7], ids[2]]);
    let req = remove(selected.clone());
    for action in ["validate", "preview"] {
        let preview = call(&mut doc, Access::READ, action, req.clone());
        assert!(
            preview.ok && preview.events.is_empty(),
            "{:?}",
            preview.error
        );
        assert_eq!(doc.status().revision, origin);
        assert_eq!(doc.export_fm(), before);
    }
    let result = ok(&mut doc, "apply", req);
    let changes = &result["events"][0]["changes"];
    assert_eq!(changes["removed"], selected);
    assert_eq!(
        changes["topics"],
        json!([
            "objects",
            "geometry",
            "topology",
            "definitions",
            "placements",
            "materials",
            "layers",
            "dimensions"
        ])
    );
    assert_eq!(changes["definitions"][0]["prototype_id"], ids[5]);
    assert_eq!(changes["definitions"][0]["membership"], true);
    let bytes = doc.export_fm();
    let mut reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(
        ok(&mut reopened, "query", query.clone())["results"],
        measured
    );
    assert_eq!(ok(&mut doc, "query", query)["results"], measured);
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    let start: Value = serde_json::from_slice(&before).unwrap();
    for key in ["views", "camera", "layers", "materials", "ifc_namespace"] {
        assert_eq!(saved["scene"][key], start["scene"][key]);
    }
    let replay = ok(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":origin}]),
    );
    assert_eq!(replay["results"][0]["items"][0]["changes"], *changes);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[3], ids[6]])),
        "object_in_use",
    );
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), bytes);
}

#[test]
fn exact_targets_require_a_separate_confirmation_and_protected_items_stop_the_set() {
    let (mut doc, ids) = building();
    let step = remove(json!([ids[3], ids[7]]));
    for grant in [
        Access::OWNER,
        Access::READ,
        CONFIRMED.intersect(Access::OWNER),
    ] {
        reject(&mut doc, grant, "apply", step.clone(), "permission");
    }
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([step[0], {"op":"list","limit":10}]),
        "invalid_request",
    );
    reject(&mut doc, CONFIRMED, "apply", remove(json!([])), "limit");
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!(vec![&ids[3]; 256])),
        "limit",
    );
    for (id, code) in [
        (&ids[3], "duplicate_target"),
        (&ids[1], "object_in_use"),
        (&ids[5], "definition_conflict"),
        (&ids[0], "object_in_use"),
    ] {
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            remove(json!([ids[3], id])),
            code,
        );
    }
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[3], "missing"])),
        "not_found",
    );
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"结构","locked":true}]),
    );
    reject(&mut doc, CONFIRMED, "apply", step, "locked");
}

#[test]
fn plugin_metadata_and_unversioned_payloads_are_preserved_without_inference() {
    for typed in [true, false] {
        let (mut doc, ids) = building();
        let mut put = json!({"op":"set_document_data","plugin":"fixture","value":{"note":ids[3]}});
        if typed {
            put["schema"] = json!({"to":{"version":1,"objects":[{"id":ids[7]}]}});
        }
        ok(&mut doc, "apply", json!([put]));
        let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            remove(json!([ids[3], ids[7]])),
            if typed {
                "object_in_use"
            } else {
                "protected_record"
            },
        );
        if typed {
            let before: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
            ok(&mut doc, "apply", remove(json!([ids[3]])));
            let after: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
            assert_eq!(
                before["scene"]["plugin_data"],
                after["scene"]["plugin_data"]
            );
            Document::from_fm(&doc.export_fm()).unwrap();
        }
    }
}

#[test]
fn a_cross_scope_definition_still_belongs_to_the_first_instance_after_compaction() {
    let mut doc = Document::default();
    let start = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1,2,3]},
            {"op":"box","size":[4,5,6]},
            {"op":"box","size":[200,300,3600],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"place_assembly","name":"hall","children":[{"op":"instance","target":{"ref":"post"}}]},
            {"op":"instance","target":{"ref":"post"},"origin":[5000,0,0]},
            {"op":"box","size":[20,30,40]}
        ]),
    );
    let ids = &start["events"][0]["changes"]["created"];
    let pivot = json!({"id":ids[2]});
    let assembly = json!({"id":ids[3]});
    let instance = json!({"id":ids[4]});
    ok(
        &mut doc,
        "apply",
        json!([{"op":"make_unique","target":pivot}]),
    );
    let before = doc.export_fm();
    for working in [&mut doc, &mut Document::from_fm(&before).unwrap()] {
        let q = json!([{"op":"measure","target":assembly},{"op":"measure","target":instance}]);
        let prior = ok(working, "query", q.clone());
        reject(
            working,
            CONFIRMED,
            "apply",
            remove(json!([ids[3]])),
            "placement",
        );
        reject(
            working,
            CONFIRMED,
            "apply",
            remove(json!([ids[4]])),
            "definition_conflict",
        );
        let selection = remove(json!([ids[0], ids[1]]));
        ok(working, "apply", selection);
        let saved = working.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        let stored: Value = serde_json::from_slice(&saved).unwrap();
        let rows = &stored["scene"]["groups"];
        assert_eq!(rows[1]["children"][0]["proto"], rows[2]["proto"]);
        assert!(rows[2]["proto"].is_number());
        assert_eq!(stored["scene"]["protos"].as_array().unwrap().len(), 4);
        assert_eq!(ok(&mut reopened, "query", q)["results"], prior["results"]);
        ok(working, "undo", json!([]));
        assert_eq!(working.export_fm(), before);
        ok(working, "redo", json!([]));
        assert_eq!(working.export_fm(), saved);
    }
}

#[test]
fn paste_curved_peer_into_earlier_group_keeps_rims_on_reordered_owner() {
    for embedded in [false, true] {
        let mut d = Document::default();
        let mut steps = json!([
            {"op":"rectangle","size":[500,500],"as":"base"},
            {"op":"make_component","target":{"ref":"base"}},
            {"op":"place_assembly","name":"Porch","children":[
                {"op":"instance","target":{"ref":"base"},"origin":[1000,0,0]}]},
            {"op":"cylinder","origin":[2000,0,0],"radius":120,"height":1300,"segments":32},
            {"op":"cylinder","origin":[4000,0,0],"radius":220,"height":2100,"segments":24,"as":"q"},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"add_dimension","target":{"ref":"q"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}
        ]);
        if embedded {
            steps
                .as_array_mut()
                .unwrap()
                .push(json!({"op":"place_assembly","name":"Rear","children":[
                {"op":"instance","target":{"ref":"q"},"origin":[6000,0,0]}]}));
        }
        ok(&mut d, "apply", steps);
        let before = d.export_fm();
        let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
        let s = scene(&before);
        let id = |i: usize| s["groups"][i]["uid"].as_str().unwrap().to_owned();
        let path = [id(1)];
        let rev = d.status().revision;
        let clip = d
            .capture_geometry(&rev, &[], vec![(id(3), vec![])])
            .unwrap();
        let r = d.paste_geometry_array(&rev, &path, &clip, &[[0., 1., 0.], [0., 2., 0.]]);
        assert!(r.ok && r.events.len() == 1, "{embedded}: {r:?}");
        let after = d.export_fm();
        let a = scene(&after);
        for i in [2usize, 3] {
            let proto = |v: &Value| v["groups"][i]["proto"].as_u64().unwrap() as usize;
            assert_eq!(a["protos"][proto(&a)], s["protos"][proto(&s)]);
        }
        let q = &a["groups"][3]["proto"];
        for i in [1usize, 2] {
            assert_eq!(&a["groups"][1]["children"][i]["proto"], q);
        }
        if embedded {
            assert_eq!(&a["groups"][4]["children"][0]["proto"], q);
        }
        assert_eq!(&a["dimensions"][0]["anchors"]["a"]["proto"], q);
        let mut opened = Document::from_fm(&after).unwrap();
        assert_eq!(opened.export_fm(), after);
        let member = |i: usize| {
            a["groups"][1]["children"][i]["uid"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let r = opened.remove_reviewed_children(
            CONFIRMED,
            opened.status().revision,
            &path,
            vec![member(1), member(2)],
            &[member(1), member(2)],
        );
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let back = opened.export_fm();
        assert_eq!(scene(&back), s);
        assert_eq!(Document::from_fm(&back).unwrap().export_fm(), back);
        ok(&mut opened, "undo", json!([]));
        assert_eq!(opened.export_fm(), after);
        ok(&mut opened, "redo", json!([]));
        assert_eq!(opened.export_fm(), back);
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
    }
}

#[test]
fn reviewed_curve_owners_follow_mixed_and_nested_survivors() {
    // Vary which handle FM sees first. Alternate selection order independently.
    for early in [false, true] {
        let mut steps = json!([
            {"op":"define_layer","name":"Posts"},
            {"op":"define_material","name":"Zinc","rgb":[23,45,67]},
            {"op":"activate_layer","name":"Posts"},
            {"op":"cylinder","radius":150,"height":1200,"segments":24,"as":"q"},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"paint","target":{"ref":"q"},"material":"Zinc"}
        ]);
        let peer = json!({"op":"instance","target":{"ref":"q"},"origin":[6000,0,0]});
        let group = |name: &str, x: i32| {
            json!({"op":"place_assembly","name":name,"children":[
                {"op":"instance","target":{"ref":"q"},"origin":[x,0,0]}
            ]})
        };
        let a = group("A", 2000);
        steps
            .as_array_mut()
            .unwrap()
            .extend(if early { [peer, a] } else { [a, peer] });
        steps.as_array_mut().unwrap().extend([
            group("B",4000),
            json!({"op":"activate_layer","name":"Layer 0"}),
            json!({"op":"cylinder","origin":[8000,0,0],"radius":120,"height":2100,"segments":32,"as":"kept"}),
            json!({"op":"add_dimension","target":{"ref":"kept"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]})
        ]);
        let mut d = Document::default();
        ok(&mut d, "apply", steps);
        let before = d.export_fm();
        let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
        let initial = scene(&before);
        let roots = &initial["groups"];
        let id = |row: &Value| row["uid"].as_str().unwrap().to_owned();
        for mask in 1..15 {
            let mut selection = vec![];
            let mut review = vec![];
            for i in (0..4usize).rev().filter(|i| mask & (1 << i) != 0) {
                selection.push(id(&roots[i]));
                if let Some(children) = roots[i]["children"].as_array() {
                    review.push(id(&children[0]));
                }
            }
            let mut d = Document::from_fm(&before).unwrap();
            let rev = d.status().revision;
            let clip = d
                .capture_geometry(
                    &rev,
                    &[],
                    selection.iter().map(|r| (r.clone(), vec![])).collect(),
                )
                .unwrap();
            // The 32-level limit includes descendants carried by the clip.
            let depth = 32 - usize::from(!review.is_empty());
            let parent = (0..=depth).map(|i| format!("p{i}")).collect::<Vec<_>>();
            assert!(clip.permits_path(&parent[..depth]));
            assert!(clip.permits_transfer(&parent[..depth]));
            assert!(!clip.permits_path(&parent));
            assert!(!clip.permits_transfer(&parent));
            if !review.is_empty() {
                assert!(!clip.permits_path(&selection));
            }
            let clip = d
                .prepare_root_cut(&clip)
                .unwrap_or_else(|e| panic!("{early} {mask}: {e:?}"));
            let denied =
                d.remove_reviewed_groups(Access::OWNER, rev.clone(), selection.clone(), &review);
            assert!(!denied.ok && denied.events.is_empty());
            if !review.is_empty() {
                assert!(
                    !d.remove_reviewed_groups(CONFIRMED, rev.clone(), selection.clone(), &[])
                        .ok
                );
            }
            assert_eq!(d.export_fm(), before);
            let removed = d.remove_reviewed_groups(CONFIRMED, rev, selection.clone(), &review);
            assert!(
                removed.ok && removed.events.len() == 1,
                "{early} {mask}: {removed:?}"
            );
            let after = d.export_fm();
            let check = |b: &[u8], count: usize| {
                let s = scene(b);
                let rows = s["groups"].as_array().unwrap();
                assert_eq!(rows.len(), count + 1);
                let mut family = None;
                for row in rows {
                    let leaf = if row["children"].is_array() {
                        &row["children"][0]
                    } else {
                        row
                    };
                    let p = leaf["proto"].as_u64().unwrap() as usize;
                    if leaf["uid"] == roots[4]["uid"] {
                        assert_eq!(
                            s["protos"][p],
                            initial["protos"][roots[4]["proto"].as_u64().unwrap() as usize]
                        );
                        for end in ["a", "b"] {
                            let a = &s["dimensions"][0]["anchors"][end];
                            assert_eq!(a["proto"], p);
                            assert_eq!(a["path"], json!([id(&roots[4])]));
                        }
                    } else {
                        assert_eq!(*family.get_or_insert(p), p);
                        assert_eq!(s["protos"][p], initial["protos"][0], "{early} {mask}");
                        assert_eq!(leaf["component"], true);
                    }
                }
                assert_eq!(Document::from_fm(b).unwrap().export_fm(), b);
            };
            check(&after, 4 - selection.len());
            if mask == if early { 3 } else { 5 } {
                // The original and its top-level peer left. Remove just
                // the first remaining group after an FM round trip.
                let mut nested = Document::from_fm(&after).unwrap();
                let a = scene(&after);
                let first = &a["groups"][0];
                let rev = nested.status().revision;
                let captured = nested
                    .capture_geometry(&rev, &[], vec![(id(first), vec![])])
                    .unwrap();
                let staged = nested.prepare_root_cut(&captured).unwrap();
                let remove = nested.remove_reviewed_groups(
                    CONFIRMED,
                    rev,
                    vec![id(first)],
                    &[id(&first["children"][0])],
                );
                assert!(remove.ok && remove.events.len() == 1, "{remove:?}");
                let one = nested.export_fm();
                check(&one, 1);
                let paste = nested.paste_geometry(&remove.revision, &[], &staged, [0., 0., 0.]);
                assert!(paste.ok && paste.events.len() == 1, "{paste:?}");
                check(&nested.export_fm(), 2);
                ok(&mut nested, "undo", json!([]));
                assert_eq!(nested.export_fm(), one);
                ok(&mut nested, "undo", json!([]));
                assert_eq!(nested.export_fm(), after);
            }
            let r = d.paste_geometry(&removed.revision, &[], &clip, [0., 1., 0.]);
            assert!(r.ok && r.events.len() == 1, "{early} {mask}: {r:?}");
            let both = d.export_fm();
            check(&both, 4);
            for (action, expected) in [
                ("undo", &after),
                ("undo", &before),
                ("redo", &after),
                ("redo", &both),
            ] {
                ok(&mut d, action, json!([]));
                assert_eq!(&d.export_fm(), expected);
            }
        }
    }
}

#[test]
fn reviewed_top_curve_owner_passes_rims_to_next_instance() {
    for interleaved in [false, true] {
        let mut d = Document::default();
        let mut steps = json!([
            {"op":"define_layer","name":"Posts"},
            {"op":"define_material","name":"Zinc","rgb":[23,45,67]},
            {"op":"activate_layer","name":"Posts"},
            {"op":"cylinder","radius":150,"height":1200,"segments":24,"as":"q"},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"paint","target":{"ref":"q"},"material":"Zinc"}
        ]);
        let other =
            json!({"op":"cylinder","origin":[4000,0,0],"radius":90,"height":1000,"segments":32});
        let peer = json!({"op":"instance","target":{"ref":"q"},"origin":[2000,0,0],"as":"next"});
        steps.as_array_mut().unwrap().extend(if interleaved {
            [other, peer]
        } else {
            [peer, other]
        });
        steps.as_array_mut().unwrap().push(json!({"op":"add_dimension","target":{"ref":"next"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}));
        ok(&mut d, "apply", steps);
        let before = d.export_fm();
        let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
        let s = scene(&before);
        let first = s["groups"][0]["uid"].as_str().unwrap().to_owned();
        let next = usize::from(interleaved);
        let base = d.status().revision;
        let captured = d
            .capture_geometry(&base, &[], vec![(first.clone(), vec![])])
            .unwrap();
        let clip = d.prepare_root_cut(&captured).unwrap();
        let denied = d.remove_confirmed_objects(Access::OWNER, base.clone(), vec![first.clone()]);
        assert!(!denied.ok && denied.events.is_empty());
        let unreviewed = call(
            &mut d,
            CONFIRMED,
            "apply",
            json!([{"op":"remove_objects","ids":[first]}]),
        );
        assert!(!unreviewed.ok && unreviewed.events.is_empty());
        assert_eq!(d.export_fm(), before);
        let r = d.remove_confirmed_objects(CONFIRMED, base, vec![first]);
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let after = d.export_fm();
        let check = |b: &[u8]| {
            let a = scene(b);
            assert_eq!(a["protos"][next], s["protos"][0]);
            assert_eq!(a["protos"][1 - next], s["protos"][1]);
            assert_eq!(a["groups"][next]["uid"], s["groups"][1 + next]["uid"]);
            for end in ["a", "b"] {
                let anchor = &a["dimensions"][0]["anchors"][end];
                assert_eq!(anchor["proto"], next);
                for k in ["path", "edge", "end", "local"] {
                    assert_eq!(anchor[k], s["dimensions"][0]["anchors"][end][k]);
                }
            }
            assert_eq!(Document::from_fm(b).unwrap().export_fm(), b);
        };
        check(&after);
        let r = d.paste_geometry_array(&r.revision, &[], &clip, &[[0., 1., 0.], [0., 2., 0.]]);
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let both = d.export_fm();
        check(&both);
        let a = scene(&both);
        assert_eq!(a["groups"].as_array().unwrap().len(), 4);
        assert_eq!(a["protos"].as_array().unwrap().len(), 2);
        let file: Value = serde_json::from_slice(&both).unwrap();
        assert_eq!(file["igz_format"] == 23, interleaved);
        // The new owner has a binding of its own. Its copies must not
        // silently receive that dimension on a second handoff after reload.
        let mut reopened = Document::from_fm(&both).unwrap();
        let denied = reopened.remove_confirmed_objects(
            CONFIRMED,
            reopened.status().revision,
            vec![a["groups"][next]["uid"].as_str().unwrap().to_owned()],
        );
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(reopened.export_fm(), both);
        for row in &a["groups"].as_array().unwrap()[2..] {
            assert_eq!(row["proto"], next);
            assert_eq!(row["material"]["mat"], "Zinc");
            assert_eq!(row["layer"], "Posts");
        }
        for (action, expected) in [
            ("undo", &after),
            ("undo", &before),
            ("redo", &after),
            ("redo", &both),
        ] {
            ok(&mut d, action, json!([]));
            assert_eq!(&d.export_fm(), expected);
        }
    }
}

#[test]
fn reviewed_curve_family_requires_exact_members_and_keeps_later_rims() {
    for reverse in [false, true] {
        let mut d = Document::default();
        ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_layer","name":"Posts"},
                {"op":"define_material","name":"Zinc","rgb":[23,45,67]},
                {"op":"activate_layer","name":"Posts"},
                {"op":"cylinder","radius":150,"height":1200,"segments":24,"as":"q"},
                {"op":"make_component","target":{"ref":"q"}},
                {"op":"paint","target":{"ref":"q"},"material":"Zinc"},
                {"op":"place_assembly","name":"Porch","children":[
                    {"op":"instance","target":{"ref":"q"},"origin":[1000,0,0]},
                    {"op":"instance","target":{"ref":"q"},"origin":[2000,0,0]}
                ]},
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"cylinder","origin":[3000,0,0],"radius":120,"height":2300,"segments":32,"as":"kept"},
                {"op":"add_dimension","target":{"ref":"kept"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}
            ]),
        );
        let before = d.export_fm();
        let f: Value = serde_json::from_slice(&before).unwrap();
        let rows = &f["scene"]["groups"];
        let id = |v: &Value| v["uid"].as_str().unwrap().to_owned();
        let mut selection = vec![id(&rows[0]), id(&rows[1])];
        if reverse {
            selection.reverse();
        }
        let review = rows[1]["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(id)
            .collect::<Vec<_>>();
        let rev = d.status().revision;
        let mut swapped = review.clone();
        swapped.reverse();
        for (access, ids, members) in [
            (Access::OWNER, selection.clone(), review.clone()),
            (CONFIRMED, selection.clone(), vec![]),
            (CONFIRMED, selection.clone(), swapped),
            (CONFIRMED, vec![id(&rows[0])], review.clone()),
            (CONFIRMED, vec![id(&rows[1])], vec![]),
            (CONFIRMED, vec![id(&rows[2])], vec![]),
        ] {
            let r = d.remove_reviewed_groups(access, rev.clone(), ids, &members);
            assert!(!r.ok && r.events.is_empty(), "{r:?}");
            assert_eq!(d.status().revision, rev);
            assert_eq!(d.export_fm(), before);
        }
        let captured = d
            .capture_geometry(
                &rev,
                &[],
                selection.iter().map(|id| (id.clone(), vec![])).collect(),
            )
            .unwrap();
        let cut = d.prepare_root_cut(&captured).unwrap();
        assert!(cut.permits_embedding());
        for state in [json!({"locked":true}), json!({"visible":false})] {
            let mut edit = state;
            edit["op"] = json!("set_layer_state");
            edit["name"] = json!("Posts");
            ok(&mut d, "apply", json!([edit]));
            let blocked = d.export_fm();
            let r = d.remove_reviewed_groups(
                CONFIRMED,
                d.status().revision,
                selection.clone(),
                &review,
            );
            assert!(!r.ok && r.events.is_empty());
            assert_eq!(d.export_fm(), blocked);
            ok(&mut d, "undo", json!([]));
        }
        let stale = d.remove_reviewed_groups(CONFIRMED, rev, selection.clone(), &review);
        assert!(!stale.ok && stale.events.is_empty());
        assert_eq!(d.export_fm(), before);
        let r = d.remove_reviewed_groups(CONFIRMED, d.status().revision, selection, &review);
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let after = d.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let old = &f["scene"]["protos"][rows[2]["proto"].as_u64().unwrap() as usize];
        assert_eq!(&file["scene"]["protos"][0], old);
        assert_eq!(
            file["scene"]["dimensions"][0]["anchors"]["a"]["path"],
            json!([id(&rows[2])])
        );
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let p = d.paste_geometry_array(&r.revision, &[], &cut, &[[0., 1., 0.], [0., 2., 0.]]);
        assert!(p.ok && p.events.len() == 1, "{p:?}");
        let both = d.export_fm();
        let file: Value = serde_json::from_slice(&both).unwrap();
        let groups = file["scene"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 5);
        let mut members = vec![];
        for row in &groups[1..] {
            if row["component"] == true {
                assert_eq!(row["material"]["mat"], "Zinc");
                assert_eq!(row["layer"], "Posts");
                members.push(row);
            } else {
                members.extend(row["children"].as_array().unwrap());
            }
        }
        assert_eq!(members.len(), 6);
        assert!(members.iter().all(|m| m["proto"] == members[0]["proto"]));
        assert_eq!(&file["scene"]["protos"][0], old);
        assert_eq!(Document::from_fm(&both).unwrap().export_fm(), both);
        for (op, expected) in [
            ("undo", &after),
            ("undo", &before),
            ("redo", &after),
            ("redo", &both),
        ] {
            ok(&mut d, op, json!([]));
            assert_eq!(&d.export_fm(), expected);
        }
    }
}

#[test]
fn native_rim_numbers_must_survive_removal_of_a_different_placement() {
    let mut doc = Document::default();
    let result = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48},
            {"op":"box","size":[300,20,50]}
        ]),
    );
    let ids = &result["events"][0]["changes"]["created"];
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[2], ids[0]])),
        "protected_curve",
    );
    ok(&mut doc, "apply", remove(json!([ids[2]])));
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    ok(&mut doc, "apply", remove(json!([ids[1], ids[0]])));
    Document::from_fm(&doc.export_fm()).unwrap();
}

#[test]
fn cancellation_plugin_source_and_obsolete_revision_cannot_publish_removal() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let (mut doc, ids) = building();
    let before = doc.export_fm();
    let request: formo_api::Request = serde_json::from_value(json!({
        "version":1,"action":"apply","base":doc.status().revision,"steps":remove(json!([ids[7]]))
    }))
    .unwrap();
    let stop = RequestControl::default();
    assert!(stop.cancel());
    let reply = doc.execute_controlled(CONFIRMED, request.clone(), &stop);
    assert_eq!(reply.error.unwrap().code, "cancelled");
    let source = EventSource {
        entry: EventEntry::Mcp,
        plugin_command: Some("example.cut".into()),
    };
    let reply = doc.execute_from(
        CONFIRMED,
        request.clone(),
        &RequestControl::default(),
        &source,
    );
    assert_eq!(reply.error.unwrap().code, "permission");
    assert_eq!(doc.export_fm(), before);
    ok(
        &mut doc,
        "apply",
        json!([{"op":"box","size":[200,150,300]}]),
    );
    let prior = doc.export_fm();
    let reply = doc.execute(CONFIRMED, request);
    assert_eq!(reply.error.unwrap().code, "conflict");
    assert_eq!(doc.export_fm(), prior);
}

#[test]
fn complete_top_level_family_is_allowed_only_if_every_occurrence_is_explicit() {
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[300,200,3000],"as":"c"},
            {"op":"make_component","target":{"ref":"c"}},
            {"op":"instance","target":{"ref":"c"},"origin":[4000,0,0]},
            {"op":"instance","target":{"ref":"c"},"origin":[8000,0,0]},
            {"op":"box","size":[1000,200,3000]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[0], ids[2]])),
        "definition_conflict",
    );
    let done = ok(&mut doc, "apply", remove(json!([ids[2], ids[0], ids[1]])));
    let changes = &done["events"][0]["changes"];
    assert_eq!(changes["removed"], json!([ids[2], ids[0], ids[1]]));
    assert_eq!(changes["definitions"].as_array().unwrap().len(), 1);
    assert_eq!(changes["definitions"][0]["geometry"], true);
    let stored = doc.export_fm();
    let mut opened = Document::from_fm(&stored).unwrap();
    let list = ok(&mut opened, "query", json!([{"op":"list"}]));
    let items = &list["results"][0]["items"];
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["id"], ids[3]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), stored);
}

#[test]
fn mixed_roots_and_bound_faces_are_disjoint_and_share_one_revision() {
    let mut doc = Document::default();
    let added = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &added["events"][0]["changes"]["created"];
    let target = json!({"id":ids[1]});
    let meshes = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &meshes["results"][0]["instances"][0]["handle"];
    let elements = json!([{"kind":"face","index":0}]);
    let erase = json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"erase_elements","elements":elements,"keep_shared":false}});
    let full = json!({"op":"remove_selected_roots","ids":[ids[2],ids[0]]});
    let plan = json!([full, erase]);
    let before = doc.export_fm();
    reject(&mut doc, Access::OWNER, "apply", plan.clone(), "permission");
    for invalid in [
        json!([full]),
        json!([erase, full]),
        json!([full, erase, erase]),
        json!([{"op":"remove_selected_roots","ids":[ids[1]]},erase]),
        json!([{"op":"remove_objects","ids":[ids[0]]},erase]),
        json!([full,{"op":"set_north","degrees":10}]),
    ] {
        reject(&mut doc, CONFIRMED, "apply", invalid, "invalid_request");
    }
    ok(&mut doc, "preview", plan.clone());
    assert_eq!(doc.export_fm(), before);
    let reply = ok(&mut doc, "apply", plan);
    assert_eq!(reply["events"].as_array().unwrap().len(), 1);
    assert_eq!(reply["events"][0]["changes"]["removed"], full["ids"]);
    assert_eq!(reply["events"][0]["changes"]["updated"], json!([ids[1]]));
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    ok(&mut doc, "undo", json!([]));
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"add_dimension","target":{"id":ids[0]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([full, erase]),
        "object_in_use",
    );
    let group = json!({"op":"group_elements","whole":[ids[0]],"name":"Selection",
        "selections":[{"id":ids[1],"expected":handle,"elements":elements}]});
    let mut detach = erase;
    detach["edit"]["keep_shared"] = json!(true);
    let mut invalid = group.clone();
    invalid["whole"] = json!([ids[1]]);
    reject(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([invalid, detach]),
        "invalid_request",
    );
    let prior = doc.export_fm();
    let result = call(&mut doc, Access::OWNER, "apply", json!([group, detach]));
    assert!(result.ok, "{:?}", result.error);
    let change = &result.events[0].changes;
    assert_eq!(change.top_level_delta(), 0);
    assert_eq!(change.updated.len(), 2);
    assert_eq!(
        json!(change.reparented.as_ref().unwrap().members),
        json!([ids[0]])
    );
    let grouped = doc.export_fm();
    assert_eq!(Document::from_fm(&grouped).unwrap().export_fm(), grouped);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), prior);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), grouped);
}

#[test]
fn guides_use_current_layers_precise_units_and_confirmed_rows() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let steps = json!([
        {"op":"define_layer","name":"Survey"},
        {"op":"activate_layer","name":"Survey"},
        {"op":"add_guide","point":[0,500,0],"parallel_to":[[0,0,0],[1000,0,0]],"distance":-250},
        {"op":"add_guide","point":[100,0,0],"origin":[0,0,0],"distance":750},
        {"op":"activate_layer","name":"Layer 0"},
        {"op":"add_guide","point":[0,0,1000]},
        {"op":"list_guides","offset":1,"limit":2}
    ]);
    let preview = ok(&mut doc, "preview", steps.clone());
    assert_eq!(doc.export_fm(), before);
    let rows = &preview["results"][6];
    assert_eq!(rows["total"], 3);
    assert_eq!(rows["items"][0]["point"], json!([0.75, 0., 0.]));
    let added = ok(&mut doc, "apply", steps);
    assert_eq!(added["events"][0]["changes"]["guides_changed"], true);
    assert_eq!(
        added["results"][2]["guide"]["point"],
        json!([0., -0.25, 0.])
    );
    let saved = doc.export_fm();
    let mut doc = Document::from_fm(&saved).unwrap();
    assert_eq!(doc.export_fm(), saved);
    let remove = json!([{"op":"remove_guides","indices":[2,0]}]);
    reject(
        &mut doc,
        Access::OWNER,
        "apply",
        remove.clone(),
        "permission",
    );
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([{"op":"remove_guides","indices":[1,1]}]),
        "duplicate_target",
    );
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([remove[0],{"op":"add_guide","point":[1,1,1]}]),
        "invalid_request",
    );
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"Survey","locked":true}]),
    );
    reject(&mut doc, CONFIRMED, "apply", remove.clone(), "layer");
    ok(&mut doc, "undo", json!([]));
    ok(&mut doc, "apply", remove);
    let after = doc.export_fm();
    let listed = ok(&mut doc, "query", json!([{"op":"list_guides","limit":10}]));
    assert_eq!(listed["results"][0]["items"], json!([rows["items"][0]]));
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), saved);
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    reject(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([{"op":"add_guide","point":[0,1,0],"parallel_to":[[0,0,0],[0,0,0]]}]),
        "guide",
    );
    reject(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([{"op":"add_guide","point":[100000001,0,0]}]),
        "precision",
    );
}

fn cut_request(doc: &Document, steps: Value) -> formo_api::Request {
    serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply",
        "base":doc.status().revision,"steps":steps}))
    .unwrap()
}

#[test]
fn cut_reviewed_geometry_restores_companion_guides_and_only_the_reviewed_rows() {
    for (whole, local) in [(true, false), (false, true), (true, true)] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","as":"panel","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"place_assembly","name":"Outer","children":[{"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}]},
                {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]},
                {"op":"add_guide","point":[250,250,0]},
                {"op":"add_guide","point":[500,500,0]},
                {"op":"add_guide_circle","center":[500,500,0],"normal":[0,0,1],"radius":200}
            ]),
        );
        let before = d.export_fm();
        let fm: Value = serde_json::from_slice(&before).unwrap();
        let member = fm["scene"]["groups"][1]["children"][0]["uid"]
            .as_str()
            .unwrap()
            .to_owned();
        let ids = &made["events"][0]["changes"]["created"];
        let root = ids[1].as_str().unwrap();
        let sheet = ids[2].as_str().unwrap();
        let target = json!({"id":sheet});
        let query = ok(
            &mut d,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let handle = &query["results"][0]["instances"][0]["handle"];
        let elements = json!([{"kind":"face","index":0}]);
        let mut steps = Vec::new();
        if whole {
            let op = if local { "remove_selected_roots" } else { "remove_objects" };
            steps.push(json!({"op":op,"ids":[root]}));
        }
        if local {
            steps.push(
                json!({"op":"edit_topology","target":target,"expected":handle,
                "edit":{"kind":"erase_elements","elements":elements,"keep_shared":false}}),
            );
        }
        let request = cut_request(&d, json!(steps));
        let links = if whole { vec![member.clone()] } else { vec![] };
        let invalid = if whole { vec![] } else { vec![member.clone()] };
        for (grant, instances) in [(Access::OWNER, &links), (CONFIRMED, &invalid)] {
            let rejected = d.cut_reviewed_geometry(grant, request.clone(), instances, vec![0, 2]);
            assert!(!rejected.ok && rejected.events.is_empty(), "{rejected:?}");
            assert_eq!(d.export_fm(), before);
        }
        let cut = d.cut_reviewed_geometry(CONFIRMED, request.clone(), &links, vec![0, 2]);
        assert!(cut.ok, "{cut:?}");
        assert_eq!(cut.events.len(), 1);
        let event = &cut.events[0];
        assert!(!event.changes.guides_changed);
        let after = d.export_fm();
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert!(reopened.erased_rows(event, &[]).is_none());
        ok(
            &mut reopened,
            "apply",
            json!([{"op":"translate_guide","index":2,"delta":[100,0,0]}]),
        );
        let stale = d.cut_reviewed_geometry(CONFIRMED, request, &links, vec![0, 2]);
        assert!(!stale.ok && stale.events.is_empty());
        assert_eq!(d.export_fm(), after);
        let undo = call(&mut d, CONFIRMED, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        assert!(d.erased_rows(event, &[]).is_none());
        let event = &undo.events[0];
        assert!(d.erased_selection(event, &[]).is_none());
        let (geometry, guides, dimensions, labels) = d.erased_rows(event, &[]).unwrap();
        assert_eq!(guides, [0, 2]);
        assert!(dimensions.is_empty() && labels.is_empty());
        if whole {
            assert_eq!(geometry.whole, [root]);
        } else {
            assert!(geometry.whole.is_empty());
        }
        if local {
            assert_eq!(geometry.parts.len(), 1);
            assert_eq!(json!(geometry.parts[sheet]), elements);
        } else {
            assert!(geometry.parts.is_empty());
        }
        reject(&mut d, Access::OWNER, "redo", json!([]), "permission");
        let redo = call(&mut d, CONFIRMED, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        let (geometry, guides, _, _) = d.erased_rows(&redo.events[0], &[]).unwrap();
        assert!(geometry.whole.is_empty() && geometry.parts.is_empty() && guides.is_empty());
    }
}

#[test]
fn cut_reviewed_geometry_does_not_remove_guides_or_skip_revision_and_layer_checks() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"box","size":[500,300,200]},
            {"op":"add_guide","point":[50,0,0]},
            {"op":"define_layer","name":"Survey"},{"op":"activate_layer","name":"Survey"},
            {"op":"add_guide","point":[100,50,0]},{"op":"activate_layer","name":"Layer 0"}
        ]),
    );
    let id = &made["events"][0]["changes"]["created"][0];
    let root = json!({"op":"remove_objects","ids":[id]});
    let stale = cut_request(&d, json!([root]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Survey","locked":true}]),
    );
    let revision = d.status().revision;
    let before = d.export_fm();
    let valid = cut_request(&d, json!([root]));
    let mut wrong = valid.clone();
    wrong.version += 1;
    let mixed = cut_request(&d, json!([root,{"op":"remove_guides","indices":[0]}]));
    for (request, guides) in [
        (stale, vec![0]),
        (wrong, vec![0]),
        (mixed, vec![0]),
        (valid.clone(), vec![1]),
        (valid.clone(), vec![2]),
        (valid.clone(), vec![0, 0]),
        (valid, vec![]),
    ] {
        let failed = d.cut_reviewed_geometry(CONFIRMED, request, &[], guides);
        assert!(!failed.ok && failed.events.is_empty(), "{failed:?}");
        assert_eq!(d.status().revision, revision);
        assert_eq!(d.export_fm(), before);
    }
    let undo = call(&mut d, CONFIRMED, "undo", json!([]));
    assert!(d.erased_rows(&undo.events[0], &[]).is_none());
    ok(&mut d, "apply", json!([{"op":"add_dimension","target":{"id":id},
        "binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}]));
    let protected = d.export_fm();
    let cut = d.cut_reviewed_geometry(CONFIRMED, cut_request(&d, json!([root])), &[], vec![0]);
    assert_eq!(cut.error.unwrap().code, "object_in_use");
    assert_eq!(d.export_fm(), protected);
    ok(&mut d, "undo", json!([]));
    let mut request = cut_request(&d, json!([root]));
    request.operation_id = Some("a".repeat(32));
    let cut = d.cut_reviewed_geometry(CONFIRMED, request.clone(), &[], vec![0]);
    assert!(cut.ok, "{cut:?}");
    let retry = d.cut_reviewed_geometry(CONFIRMED, request, &[], vec![1]);
    assert_eq!(retry.error.unwrap().code, "operation_used");
    let undo = call(&mut d, CONFIRMED, "undo", json!([]));
    assert_eq!(d.erased_rows(&undo.events[0], &[]).unwrap().1, [0]);
}

#[test]
fn reviewed_root_history_restores_only_original_roots_in_pick_order() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}]},
            {"op":"instance","target":{"ref":"panel"},"origin":[4000,0,0]},
            {"op":"rectangle","origin":[6000,0,0],"size":[1000,1000]}
        ]),
    );
    let before = d.export_fm();
    let file: Value = serde_json::from_slice(&before).unwrap();
    let roots = &file["scene"]["groups"];
    let id = |i: usize| roots[i]["uid"].as_str().unwrap().to_owned();
    let picked = vec![id(2), id(1)];
    let reviewed = [roots[1]["children"][0]["uid"].as_str().unwrap().to_owned()];
    let base = d.status().revision;
    let missing = d.remove_reviewed_groups(CONFIRMED, base.clone(), picked.clone(), &[]);
    assert!(!missing.ok && missing.events.is_empty());
    let removed = d.remove_reviewed_groups(CONFIRMED, base, picked.clone(), &reviewed);
    assert!(removed.ok, "{removed:?}");
    assert_eq!(removed.events.len(), 1);
    let after = d.export_fm();
    let undo = call(&mut d, CONFIRMED, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    assert!(d.erased_rows(&removed.events[0], &[]).is_none());
    let event = &undo.events[0];
    let restored = d.erased_selection(event, &[]).unwrap();
    assert_eq!(restored.whole, picked);
    assert!(restored.parts.is_empty());
    assert!(d
        .erased_selection(event, &picked[..1])
        .unwrap()
        .whole
        .is_empty());
    assert!(Document::from_fm(&before)
        .unwrap()
        .erased_rows(event, &[])
        .is_none());
    reject(&mut d, Access::OWNER, "redo", json!([]), "permission");
    let redo = call(&mut d, CONFIRMED, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
    assert!(d.erased_rows(event, &[]).is_none());
    let cleared = d.erased_selection(&redo.events[0], &[]).unwrap();
    assert!(cleared.whole.is_empty() && cleared.parts.is_empty());

    // An ordinary recipe has no native workbench selection to recover.
    ok(
        &mut d,
        "apply",
        json!([{"op":"remove_objects","ids":[id(3)]}]),
    );
    let undo = call(&mut d, CONFIRMED, "undo", json!([]));
    assert!(d.erased_rows(&undo.events[0], &[]).is_none());
}

fn annotated_cut() -> (Document, Vec<String>) {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"place_assembly","name":"Outer","children":[
                {"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]},
            {"op":"add_guide","point":[500,500,0]},
            {"op":"add_guide","point":[750,500,0]},
            {"op":"add_fixed_dimension","points":[[0,0,0],[5000,0,0]],"offset":[0,750,0]}
        ]),
    );
    let ids: Vec<String> =
        serde_json::from_value(made["events"][0]["changes"]["created"].clone()).unwrap();
    for text in ["West", "East"] {
        if text == "East" {
            ok(
                &mut d,
                "apply",
                json!([
                    {"op":"define_layer","name":"Notes"},{"op":"activate_layer","name":"Notes"},
                    {"op":"add_dimension","target":{"id":ids[0]},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
                ]),
            );
        }
        let request = cut_request(
            &d,
            json!([{"op":"edit_leader","edit":{"kind":"place",
            "anchor":[500,1000,1000],"at":[1000,1000,2000],"text":text}}]),
        );
        let placed = d.execute_gesture(request);
        assert!(placed.ok, "{placed:?}");
    }
    ok(
        &mut d,
        "apply",
        json!([{"op":"activate_layer","name":"Layer 0"}]),
    );
    (d, ids)
}

#[test]
fn cut_reviewed_geometry_with_annotations_preserves_the_original_rows_and_restores_exact_picks() {
    for (whole, local, guides, dims, labels) in [
        (true, false, vec![], vec![1], vec![]),
        (false, true, vec![], vec![], vec![1, 0]),
        (true, true, vec![1], vec![1, 0], vec![0]),
    ] {
        let (mut d, ids) = annotated_cut();
        let before = d.export_fm();
        let original: Value = serde_json::from_slice(&before).unwrap();
        let nested = original["scene"]["groups"][1]["children"][0]["uid"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut instances = vec![];
        let mut steps = vec![];
        let elements = json!([{"kind":"face","index":0}]);
        if whole {
            let op = if local {
                "remove_selected_roots"
            } else {
                "remove_objects"
            };
            steps.push(json!({"op":op,"ids":[ids[1]]}));
            instances.push(nested);
        }
        if local {
            let target = json!({"id":ids[2]});
            let read = ok(
                &mut d,
                "query",
                json!([{"op":"read_meshes","targets":[target]}]),
            );
            let handle = &read["results"][0]["instances"][0]["handle"];
            steps.push(
                json!({"op":"edit_topology","target":target,"expected":handle,
                "edit":{"kind":"erase_elements","elements":elements,"keep_shared":false}}),
            );
        }
        let mut request = cut_request(&d, json!(steps));
        request.operation_id = Some("b".repeat(32));
        let run = |doc: &mut Document, grant, links: &[String]| {
            doc.cut_reviewed_geometry_with_annotations(
                grant,
                request.clone(),
                links,
                guides.clone(),
                dims.clone(),
                labels.clone(),
            )
        };
        let denied = run(&mut d, Access::OWNER, &instances);
        assert!(!denied.ok && denied.events.is_empty());
        if whole {
            let missing = run(&mut d, CONFIRMED, &[]);
            assert!(!missing.ok && missing.events.is_empty());
        }
        assert_eq!(d.export_fm(), before);
        let cut = run(&mut d, CONFIRMED, &instances);
        assert!(cut.ok && cut.events.len() == 1, "{cut:?}");
        let event = &cut.events[0];
        assert_eq!(event.source.entry, formo_api::EventEntry::Workbench);
        assert!(!event.changes.labels_changed && !event.changes.guides_changed);
        let after = d.export_fm();
        let saved: Value = serde_json::from_slice(&after).unwrap();
        for key in ["text_labels", "dimensions", "guides"] {
            assert_eq!(saved["scene"][key].as_array().unwrap().len(), 2);
            assert_eq!(saved["scene"][key], original["scene"][key]);
        }
        let groups = saved["scene"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), if whole { 2 } else { 3 });
        assert_eq!(groups[0]["uid"], ids[0].as_str());
        let panel = groups.last().unwrap();
        assert_eq!(panel["uid"], ids[2].as_str());
        let mesh = &saved["scene"]["protos"][panel["proto"].as_u64().unwrap() as usize];
        assert_eq!(
            mesh["faces"].as_array().unwrap().len(),
            if local { 0 } else { 1 }
        );
        let mut opened = Document::from_fm(&after).unwrap();
        assert_eq!(opened.export_fm(), after);
        assert!(opened.erased_rows(event, &[]).is_none());
        let edit = cut_request(
            &opened,
            json!([{"op":"edit_leader","edit":{"kind":"text","index":1,"text":"Changed"}}]),
        );
        let changed = opened.execute_gesture(edit);
        assert!(changed.ok && changed.events[0].changes.labels_changed);
        assert_eq!(opened.labels()[1].text, "Changed");

        for retry in [
            run(&mut d, CONFIRMED, &instances),
            d.cut_reviewed_geometry_with_annotations(
                CONFIRMED,
                request.clone(),
                &instances,
                vec![],
                vec![0],
                vec![1],
            ),
        ] {
            assert_eq!(retry.error.unwrap().code, "operation_used");
            assert!(retry.events.is_empty());
            assert_eq!(
                retry.operation_revision.as_deref(),
                Some(cut.revision.as_str())
            );
        }
        assert_eq!(d.export_fm(), after);
        let undo = call(&mut d, CONFIRMED, "undo", json!([]));
        assert_eq!(d.export_fm(), before);
        let origin = &undo.events[0];
        assert!(d.erased_selection(origin, &[]).is_none());
        let (pick, g, m, l) = d.erased_rows(origin, &[]).unwrap();
        assert_eq!((g, m, l), (guides, dims, labels));
        assert_eq!(
            pick.whole,
            if whole { vec![ids[1].clone()] } else { vec![] }
        );
        assert_eq!(pick.parts.len(), usize::from(local));
        if local {
            assert_eq!(json!(pick.parts[&ids[2]]), elements);
        }
        let empty = |event: &formo_api::Event, path: &[String], doc: &Document| {
            let (pick, g, m, l) = doc.erased_rows(event, path).unwrap();
            assert!(pick.whole.is_empty() && pick.parts.is_empty());
            assert!(g.is_empty() && m.is_empty() && l.is_empty());
        };
        empty(origin, &ids[1..2], &d);
        reject(&mut d, Access::OWNER, "redo", json!([]), "permission");
        let redo = call(&mut d, CONFIRMED, "redo", json!([]));
        assert_eq!(d.export_fm(), after);
        assert!(d.erased_rows(origin, &[]).is_none());
        empty(&redo.events[0], &[], &d);
    }
}

#[test]
fn cut_reviewed_geometry_with_annotations_rejects_changed_invalid_or_protected_rows_atomically() {
    let (mut d, ids) = annotated_cut();
    let root = json!({"op":"remove_objects","ids":[ids[2]]});
    let original = d.export_fm();
    let stale = cut_request(&d, json!([root]));
    let check = |d: &mut Document, req, g, m, l| {
        let status = d.status();
        let before = d.export_fm();
        let denied = d.cut_reviewed_geometry_with_annotations(CONFIRMED, req, &[], g, m, l);
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
        denied.error.unwrap().code
    };
    let mut missing = stale.clone();
    missing.base = None;
    let mut preview = stale.clone();
    preview.action = formo_api::Action::Preview;
    for req in [missing, preview, cut_request(&d, json!([]))] {
        check(&mut d, req, vec![], vec![0], vec![0]);
    }
    for (g, m, l) in [
        (vec![], vec![], vec![]),
        (vec![0, 0], vec![0], vec![0]),
        (vec![0], vec![1, 1], vec![0]),
        (vec![0], vec![0], vec![1, 1]),
        (vec![2], vec![0], vec![0]),
        (vec![0], vec![2], vec![0]),
        (vec![0], vec![0], vec![usize::MAX]),
    ] {
        check(&mut d, stale.clone(), g, m, l);
    }
    let file: Value = serde_json::from_slice(&original).unwrap();
    let member = &file["scene"]["groups"][1]["children"][0]["uid"];
    let target = json!({"root_id":ids[1],"path":[member]});
    let query = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let handle = &query["results"][0]["instances"][0]["handle"];
    let nested = cut_request(
        &d,
        json!([{"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"erase_elements","elements":[{"kind":"face","index":0}],"keep_shared":false}}]),
    );
    check(&mut d, nested, vec![], vec![0], vec![0]);
    for extra in [
        json!({"op":"remove_guides","indices":[0]}),
        json!({"op":"edit_dimension","edit":{"kind":"remove","indices":[0]}}),
        json!({"op":"edit_leader","edit":{"kind":"remove","index":1}}),
    ] {
        let mixed = cut_request(&d, json!([root, extra]));
        check(&mut d, mixed, vec![0], vec![0], vec![1]);
    }
    for state in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
    ] {
        ok(&mut d, "apply", json!([state]));
        let current = cut_request(&d, json!([root]));
        check(&mut d, current.clone(), vec![], vec![1], vec![0]);
        check(&mut d, current, vec![], vec![0], vec![1]);
        assert_eq!(
            check(&mut d, stale.clone(), vec![], vec![0], vec![0]),
            "conflict"
        );
        ok(&mut d, "undo", json!([]));
        assert_eq!(d.export_fm(), original);
    }
    // A reviewed dimension is retained, so it cannot authorize removal
    // of the object to which it is bound.
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":{"id":ids[2]},
        "binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}]),
    );
    let current = cut_request(&d, json!([root]));
    for dims in [vec![0], vec![2]] {
        assert_eq!(
            check(&mut d, current.clone(), vec![0], dims, vec![1]),
            "object_in_use"
        );
    }
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), original);
}

#[test]
fn cut_reviewed_geometry_with_annotations_retained_dimensions_do_not_consume_the_removal_limit() {
    let mut d = Document::default();
    let made = ok(&mut d, "apply", json!([{"op":"box","size":[1000,500,500]}]));
    let ids = &made["events"][0]["changes"]["created"];
    let rows: Vec<_> = (0..=formo_api::MAX_REMOVALS)
        .map(|i| {
            json!({
                "op":"add_fixed_dimension","points":[[0,0,0],[1000,0,0]],"offset":[0,100+i,0]
            })
        })
        .collect();
    for batch in rows.chunks(formo_api::MAX_STEPS) {
        ok(&mut d, "apply", json!(batch));
    }
    let before = d.export_fm();
    let retained: Vec<_> = (0..rows.len()).rev().collect();
    let request = cut_request(&d, remove(ids.clone()));
    let cut = d.cut_reviewed_geometry_with_annotations(
        CONFIRMED,
        request,
        &[],
        vec![],
        retained.clone(),
        vec![],
    );
    assert!(cut.ok && cut.events.len() == 1, "{cut:?}");
    let undo = call(&mut d, CONFIRMED, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    assert_eq!(d.erased_rows(&undo.events[0], &[]).unwrap().2, retained);
}
