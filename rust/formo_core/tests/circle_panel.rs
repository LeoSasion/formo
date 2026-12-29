// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{
    display::{circle_edit, DrawingCache},
    Access, Document,
};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value, ok: bool) -> Value {
    let req =
        json!({"version":1,"action":action,"unit":"m","base":doc.status().revision,"steps":steps});
    let prior = (!ok).then(|| (doc.status(), doc.export_fm()));
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap());
    assert_eq!(reply.ok, ok, "{reply:?}");
    assert_eq!(
        reply.events.len(),
        usize::from(ok && action != "query"),
        "{reply:?}"
    );
    if let Some(before) = prior {
        assert_eq!((doc.status(), doc.export_fm()), before);
    }
    json!(reply)["results"][0].clone()
}

fn plate(side: bool) -> (Document, Value, Value) {
    let mut doc = Document::default();
    run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[5,4],"as":"sheet"},
            {"op":"extrude","height":2,"target":{"ref":"sheet"}}
        ]),
        true,
    );
    let mut cache = DrawingCache::default();
    let draw = doc.drawing(&mut cache).unwrap();
    let item = &draw.items[0];
    let target = json!({"id":item.object.id});
    let src = draw.definitions[item.definition.unwrap()].pick_source(&item.world);
    let axis = if side { 1 } else { 2 };
    let (face, center, normal) = (0..6)
        .find_map(|f| {
            let (center, normal) = src.face_view(f)?;
            (normal[axis] > 0.9999).then_some((f, center, normal))
        })
        .unwrap();
    let mut rim = center;
    rim[0] += 0.4;
    let circle = circle_edit(&item.world, face, center, normal, rim, Some(0.5), 24).unwrap();
    (doc, target, json!(circle))
}

fn bound(doc: &mut Document, target: &Value, edit: &Value) -> Value {
    let meshes = run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
        true,
    );
    json!({"op":"edit_topology","target":target,"expected":meshes["instances"][0]["handle"],"edit":edit})
}

#[test]
fn circle_panel_top_and_side_preserve_curve_ids_on_through_cut() {
    for side in [false, true] {
        let (mut doc, target, edit) = plate(side);
        let before = doc.export_fm();
        let inset = bound(&mut doc, &target, &edit);
        run(&mut doc, "apply", json!([inset]), true);
        let divided = doc.export_fm();
        let stored: Value = serde_json::from_slice(&divided).unwrap();
        let front = &stored["scene"]["protos"][0]["edges"][12]["curve"];
        assert!(front.is_number());
        run(&mut doc, "undo", json!([]), true);
        assert_eq!(doc.export_fm(), before);
        run(&mut doc, "redo", json!([]), true);
        assert_eq!(doc.export_fm(), divided);
        let mut doc = Document::from_fm(&divided).unwrap();
        assert_eq!(doc.export_fm(), divided);
        let mut cache = DrawingCache::default();
        let draw = doc.drawing(&mut cache).unwrap();
        assert_eq!(draw.definitions[0].edit_controls().pulls, [6]);
        let tip = run(
            &mut doc,
            "query",
            json!([{"op":"pull_target","target":target,"face":6}]),
            true,
        );
        let depth = if side { 4. } else { 2. };
        assert_eq!(tip["stop"]["depth_m"], depth);
        assert_eq!(tip["stop"]["through_only"], true);
        let mut op = bound(
            &mut doc,
            &target,
            &json!({"kind":"pull_face","face":6,"distance":-depth}),
        );
        for distance in [-depth * 0.5, -depth - 0.01, 0.5] {
            op["edit"]["distance"] = json!(distance);
            run(&mut doc, "apply", json!([op]), false);
        }
        op["edit"]["distance"] = json!(-depth);
        run(&mut doc, "apply", json!([op]), true);
        let after = doc.export_fm();
        let mut file: Value = serde_json::from_slice(&after).unwrap();
        let body = &file["scene"]["protos"][0];
        let edges = body["edges"].as_array().unwrap();
        let faces = body["faces"].as_array().unwrap();
        assert_eq!((edges.len(), faces.len()), (84, 30));
        assert_eq!(faces.iter().filter(|f| f["holes"].is_array()).count(), 2);
        let back = &edges[36]["curve"];
        assert!(back.is_number() && back != front);
        assert!(edges[12..36].iter().all(|e| e["curve"] == *front));
        assert!(edges[36..60].iter().all(|e| e["curve"] == *back));
        assert!(edges[60..].iter().all(|e| e["curve"].is_null()));
        run(&mut doc, "undo", json!([]), true);
        assert_eq!(doc.export_fm(), divided);
        run(&mut doc, "redo", json!([]), true);
        assert_eq!(doc.export_fm(), after);
        let reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        file["scene"]["protos"][0]["edges"][36]["curve"] = front.clone();
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    }
}

#[test]
fn circle_panel_rejects_non_circles_contacts_and_unbound_edits() {
    let (mut doc, target, edit) = plate(false);
    let valid = bound(&mut doc, &target, &edit);
    let mut wrong = valid.clone();
    wrong["edit"]["points"][2][0] = json!(2.8);
    run(&mut doc, "apply", json!([wrong]), false);
    let mut contact = valid.clone();
    for point in contact["edit"]["points"].as_array_mut().unwrap() {
        point[0] = json!(point[0].as_f64().unwrap() + 2.);
    }
    run(&mut doc, "apply", json!([contact]), false);
    run(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":target,"edit":edit}]),
        false,
    );
    run(&mut doc, "apply", json!([valid]), true);
    run(&mut doc, "apply", json!([valid]), false);
}

fn prism_with_wire(x: f64) -> (Document, Value, Value) {
    let mut doc = Document::default();
    // A triangular prism with support first, opposite face last and
    // a loose edge that either misses or crosses the requested sweep.
    run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[6,0,0],[0,6,0],[0,0,1],[6,0,1],[0,6,1],
                      [x,1.3,0.5],[x,1.7,0.5]],
            "edges":[[6,7]],
            "faces":[[[3,4,5]],[[0,1,4,3]],[[1,2,5,4]],[[2,0,3,5]],[[2,1,0]]]
        }}]),
        true,
    );
    let mut cache = DrawingCache::default();
    let draw = doc.drawing(&mut cache).unwrap();
    let item = &draw.items[0];
    let target = json!({"id":item.object.id});
    let center = [1.5, 1.5, 1.];
    let ring = circle_edit(
        &item.world,
        0,
        center,
        [0., 0., -1.],
        [1.8, 1.5, 1.],
        Some(0.5),
        17,
    )
    .unwrap();
    let edit = bound(&mut doc, &target, &json!(ring));
    (doc, target, edit)
}

fn cut_prism(mut doc: Document, target: &Value) -> Document {
    let edit = bound(
        &mut doc,
        target,
        &json!({"kind":"pull_face","face":5,"distance":-1.}),
    );
    run(&mut doc, "apply", json!([edit]), true);
    let bytes = doc.export_fm();
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let body = &file["scene"]["protos"][0];
    assert_eq!(body["faces"].as_array().unwrap().len(), 5 + 17);
    assert_eq!(body["edges"].as_array().unwrap().len(), 10 + 3 * 17);
    reopened
}

#[test]
fn circle_panel_uses_directed_incidence_and_rechecks_an_interior_wire() {
    let (mut doc, _, blocked) = prism_with_wire(1.5);
    run(&mut doc, "apply", json!([blocked]), false);
    let (mut doc, target, valid) = prism_with_wire(3.);
    run(&mut doc, "apply", json!([valid]), true);
    cut_prism(Document::from_fm(&doc.export_fm()).unwrap(), &target);
}

#[test]
fn circle_panel_external_wire_can_move_before_and_after_cut() {
    let (mut doc, target, valid) = prism_with_wire(9.);
    run(&mut doc, "apply", json!([valid]), true);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    move_external_wire(&mut doc, &target);
    let mut doc = cut_prism(doc, &target);
    move_external_wire(&mut doc, &target);
}

fn move_external_wire(doc: &mut Document, target: &Value) {
    let before = doc.export_fm();
    let body =
        |data: &[u8]| serde_json::from_slice::<Value>(data).unwrap()["scene"]["protos"][0].take();
    let mut expected = body(&before);
    let edge = |index, dx| {
        json!({"kind":"move_element","element":{"kind":"edge","index":index},
        "delta":[dx,0,0]})
    };
    // Crossing the plate, moving a support, or moving a rim must all fail.
    for edit in [edge(0, -10.), edge(1, 0.25), edge(10, 0.25)] {
        let op = bound(doc, target, &edit);
        run(doc, "apply", json!([op]), false);
    }
    let step = bound(doc, target, &edge(0, 0.25));
    let req = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
        "base":doc.status().revision,"steps":[step]}))
    .unwrap();
    let moved = doc.execute_gesture(req);
    assert!(moved.ok && moved.events.len() == 1, "{moved:?}");
    let after = doc.export_fm();
    let reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    for end in ["a", "b"] {
        let x = &mut expected["edges"][0][end][0];
        *x = json!(x.as_f64().unwrap() + 0.25);
    }
    let actual = body(&after);
    assert_eq!(actual["edges"], expected["edges"]);
    assert_eq!(actual["faces"], expected["faces"]);
    run(doc, "undo", json!([]), true);
    assert_eq!(doc.export_fm(), before);
    run(doc, "redo", json!([]), true);
    assert_eq!(doc.export_fm(), after);
}
