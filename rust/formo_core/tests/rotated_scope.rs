// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, MeshHandle, Outcome, Request, Step, TopologyEdit, WorkPlane};
use formo_core::model::{
    display::{rotated_rectangle_inset, sketch_rectangle_on_plane, DrawingCache},
    Access, Document,
};
use serde_json::{json, Value};

#[test]
fn rotated_scope_locked_dial_cannot_leave_a_coincident_panel_after_a_quarter_turn() {
    let start = [1., 1., 0.];
    let support = [0., 0., 1.];
    let locked = [0., 1., 0.];
    // On the Y-normal dial the X base starts with width -Z. A quarter
    // turn about X brings the entire panel back to the picked XY sheet.
    for sign in [-1., 1.] {
        let draw = |z| {
            let y = 1. + sign;
            let corners = [start, [3., 1., 0.], [3., y, z], [1., y, z]];
            rotated_rectangle_inset(corners, [Some(2.), Some(1.)], locked, start, support)
        };
        for z in [0., 0.00001, -0.00005] {
            assert_eq!(
                draw(z).unwrap_err().code,
                "coincident_plane",
                "sign={sign}, z={z}"
            );
        }
        assert!(draw(0.001).unwrap().is_none());
    }
    let upright = [start, [3., 1., 0.], [3., 1., -1.], [1., 1., -1.]];
    assert!(
        rotated_rectangle_inset(upright, [None; 2], locked, start, support)
            .unwrap()
            .is_none()
    );
}

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let request = serde_json::from_value(json!({
        "version":1,"action":action,"unit":"m","base":doc.status().revision,"steps":steps
    }))
    .unwrap();
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    json!(reply)
}

fn sheet(shared: bool) -> (Document, Value, Value) {
    let mut doc = Document::default();
    let mut steps = json!([
        {"op":"define_material","name":"Brick","rgb":[160,70,30]},
        {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
        {"op":"define_layer","name":"Panels"},
        {"op":"build_mesh","as":"sheet","attributes":{"faces":[
            {"face":0,"layer":"Panels","material":"Brick","back_material":"Plaster"}
        ]},"mesh":{"points":[[0,0,0],[8,0,0],[8,6,3],[0,6,3]],"faces":[[[0,1,2,3]]]}}
    ]);
    if shared {
        // Create the two instances directly in the assembly. Grouping an
        // existing instance would illegally change its editing scope.
        steps.as_array_mut().unwrap().extend([
            json!({"op":"make_component","target":{"ref":"sheet"}}),
            json!({"op":"place_assembly","name":"Roof","children":[
                {"op":"instance","target":{"ref":"sheet"},"origin":[0,12,0]},
                {"op":"instance","target":{"ref":"sheet"},"origin":[0,24,0]}
            ]}),
        ]);
    } else {
        steps
            .as_array_mut()
            .unwrap()
            .push(json!({"op":"rectangle","size":[1,1],"origin":[11,0,0]}));
    }
    let made = run(&mut doc, "apply", steps);
    if !shared {
        let ids = &made["events"][0]["changes"]["created"];
        run(
            &mut doc,
            "apply",
            json!([
                {"op":"group_objects","name":"Roof","ids":ids}
            ]),
        );
    }
    let fm: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let roof = &fm["scene"]["groups"][usize::from(shared)];
    let root = &roof["uid"];
    let children = &roof["children"];
    if shared {
        assert_eq!(children[0]["proto"], children[1]["proto"]);
        assert_eq!(children[0]["proto"], fm["scene"]["groups"][0]["proto"]);
    }
    run(
        &mut doc,
        "apply",
        json!([
            {"op":"rotate","target":{"id":root},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"id":root},"delta":[21.125,1.5,0.125123]}
        ]),
    );
    let member = |id: &Value| json!({"root_id":root,"path":[id]});
    (
        doc,
        member(&children[0]["uid"]),
        member(&children[1]["uid"]),
    )
}

fn read(doc: &mut Document, target: &Value) -> Value {
    run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    )["results"][0]
        .clone()
}

fn panel_request(doc: &mut Document, target: &Value) -> (Request, [[f64; 3]; 4]) {
    let handle: MeshHandle =
        serde_json::from_value(read(doc, target)["instances"][0]["handle"].clone()).unwrap();
    let mut cache = DrawingCache::default();
    let drawing = doc.drawing(&mut cache).unwrap();
    let member = drawing
        .items
        .iter()
        .find(|item| item.root == handle.path[0] && item.object.id == handle.path[1])
        .unwrap();
    let source = drawing.definitions[member.definition.unwrap()].pick_source(&member.world);
    let (center, _) = source.face_view(0).unwrap();
    let [_, normal] = source.plane(0).unwrap();
    assert!(normal[0].abs() > 0.4 && normal[2].abs() > 0.8);
    let size = [1.250_001, 0.750_002];
    let exact = sketch_rectangle_on_plane(
        center,
        center,
        WorkPlane {
            normal,
            x_hint: Some([1., 1., 0.]),
        },
        Some(size),
        false,
    )
    .unwrap();
    let display = |p: [f64; 3]| p.map(|v| f64::from(v as f32));
    let recovered = rotated_rectangle_inset(
        exact.map(display),
        size.map(Some),
        display(normal),
        center,
        normal,
    )
    .unwrap()
    .unwrap();
    assert_eq!(recovered[0], center);
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps.push(Step::EditTopology {
        target: handle.target().unwrap(),
        expected: Some(handle),
        scope: None,
        edit: TopologyEdit::InsetLoop {
            face: 0,
            points: recovered.map(|p| member.world.local_point(p)).to_vec(),
            join_crossings: true,
        },
    });
    (request, exact)
}

#[test]
fn rotated_scope_slope_center_in_a_transformed_group_survives_history_and_reopen() {
    let (mut doc, panel, sibling) = sheet(false);
    let measured = read(&mut doc, &panel);
    run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":panel,
        "binding":{"kind":"vertices","expected":measured["instances"][0]["handle"],"vertices":[0,1]},
        "offset":[0,0,0.2]}]),
    );
    let peer = read(&mut doc, &sibling);
    let before = doc.export_fm();
    let (request, exact) = panel_request(&mut doc, &panel);
    let mut wrong = request.clone();
    let Step::EditTopology { target, .. } = &mut wrong.steps[0] else {
        unreachable!();
    };
    *target = serde_json::from_value(sibling.clone()).unwrap();
    let rejected = doc.execute_gesture(wrong);
    assert!(!rejected.ok && rejected.events.is_empty());
    assert_eq!(rejected.error.unwrap().code, "conflict");
    assert_eq!(doc.export_fm(), before);
    let reply = doc.execute_gesture(request.clone());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert_eq!(json!(changes.updated), json!([panel["root_id"]]));
    assert!(changes.created.is_empty() && changes.removed.is_empty());
    let [Outcome::TopologyChanged { handle, change, .. }] = reply.results.as_slice() else {
        panic!("expected one in-place partition");
    };
    assert_eq!(
        json!(handle.path),
        json!([panel["root_id"], panel["path"][0]])
    );
    assert_eq!(change.input, [4, 4, 1]);
    assert_eq!(change.output, [8, 8, 2]);
    let saved = doc.export_fm();
    let stale = doc.execute_gesture(request);
    assert!(!stale.ok && stale.events.is_empty());
    assert_eq!(doc.export_fm(), saved);
    for (action, bytes) in [("undo", &before), ("redo", &saved)] {
        let reply = run(&mut doc, action, json!([]));
        assert_eq!(reply["events"].as_array().unwrap().len(), 1);
        assert_eq!(&doc.export_fm(), bytes);
    }
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    assert_eq!(read(&mut reopened, &sibling), peer);
    let dims = run(
        &mut reopened,
        "query",
        json!([{"op":"list_dimensions","limit":10}]),
    );
    assert_eq!(dims["results"][0]["total"], 1);
    let mut cache = DrawingCache::default();
    let drawing = reopened.drawing(&mut cache).unwrap();
    let member = drawing
        .items
        .iter()
        .find(|item| item.object.id == handle.path[1])
        .unwrap();
    let source = drawing.definitions[member.definition.unwrap()].pick_source(&member.world);
    for face in [0, 1] {
        let attrs = source.face_attributes(face).unwrap();
        assert_eq!(attrs.material.as_deref(), Some("Brick"));
        assert_eq!(attrs.back_material.as_deref(), Some("Plaster"));
        assert_eq!(attrs.layer.as_deref(), Some("Panels"));
    }
    let actual: Vec<_> = source.face_corners(1).collect();
    assert_eq!(actual.len(), 4);
    for p in exact {
        assert!(actual
            .iter()
            .any(|q| (0..3).all(|i| (p[i] - q[i]).abs() < 0.00005)));
    }
}

#[test]
fn rotated_scope_ordinary_member_path_cannot_edit_a_shared_leaf() {
    let (mut doc, panel, sibling) = sheet(true);
    let peer = read(&mut doc, &sibling);
    let (request, _) = panel_request(&mut doc, &panel);
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_gesture(request);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(reply.error.unwrap().code, "shared_geometry");
    assert_eq!((doc.status(), doc.export_fm()), before);
    assert_eq!(read(&mut doc, &sibling), peer);
}
