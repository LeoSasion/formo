// SPDX-License-Identifier: GPL-3.0-or-later
//! A reviewed cut carries the corner on the clipboard, not into EraseElements.
use formo_api::{Action, Element, ElementKind::*, MeshHandle, Request, Step, Target, TopologyEdit};
use formo_core::model::{Access, Document};
use serde_json::{Value, json};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};
const CORNER: Element = Element {
    kind: Vertex,
    index: 0,
};
const FACE: Element = Element {
    kind: Face,
    index: 0,
};
const SEAM: Element = Element {
    kind: Edge,
    index: 4,
};

fn run(d: &mut Document, action: &str, steps: Value) -> Value {
    let request = serde_json::from_value(json!({"version":1, "action":action,
        "base":d.status().revision, "unit":"mm", "steps":steps}))
    .unwrap();
    let reply = d.execute(CONFIRMED, request);
    assert!(reply.ok, "{reply:?}");
    json!(reply)
}

fn sheet(painted: bool) -> (Document, MeshHandle) {
    let mut d = Document::default();
    let mut mesh = json!({"op":"build_mesh","as":"panel","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]]}});
    if painted {
        mesh["attributes"] = json!({"edges":[{"edge":4,"material":"Front"}],"faces":[
            {"face":0,"material":"Front","back_material":"Back"},
            {"face":1,"material":"Back","back_material":"Front"}]});
    }
    let result = run(
        &mut d,
        "apply",
        json!([
        {"op":"define_material","name":"Front","rgb":[220,160,30]},
        {"op":"define_material","name":"Back","rgb":[40,90,160]},mesh,
        {"op":"read_meshes","targets":[{"ref":"panel"}]}]),
    );
    let h = serde_json::from_value(result["results"][3]["instances"][0]["handle"].clone()).unwrap();
    (d, h)
}

fn cut(d: &Document, h: &MeshHandle, elements: Vec<Element>) -> Request {
    let mut r = Request::new(Action::Apply);
    r.base = Some(d.status().revision);
    r.steps.push(Step::EditTopology {
        target: Target::Id {
            id: h.path[0].clone(),
        },
        expected: Some(h.clone()),
        scope: None,
        edit: TopologyEdit::EraseElements {
            elements,
            keep_shared: false,
        },
    });
    r
}

fn rejected(d: &mut Document, grant: Access, r: Request) -> String {
    let before = d.export_fm();
    let status = d.status();
    let reply = d.cut_reviewed_local_geometry(grant, r);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), before);
    reply.error.unwrap().code
}

#[test]
fn cut_local_corner_keeps_the_diagonal_paint_dimension_and_original_undo_rows() {
    let (mut d, h) = sheet(true);
    let id = &h.path[0];
    run(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":{"id":id},
        "binding":{"kind":"vertices","expected":h,"vertices":[0,2]},"offset":[0,0,100]}]),
    );
    let before = d.export_fm();
    let rows = vec![
        FACE,
        CORNER,
        Element {
            kind: Vertex,
            index: 2,
        },
    ];
    let mut request = cut(&d, &h, rows.clone());
    request.operation_id = Some("1".repeat(32));
    let reply = d.cut_reviewed_local_geometry(CONFIRMED, request.clone());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let after = d.export_fm();
    let retry = d.cut_reviewed_local_geometry(CONFIRMED, request);
    assert_eq!(retry.error.unwrap().code, "operation_used");
    assert_eq!(retry.operation_revision, Some(reply.revision));
    assert!(retry.events.is_empty());
    assert_eq!(d.export_fm(), after);
    let original: Value = serde_json::from_slice(&before).unwrap();
    let saved: Value = serde_json::from_slice(&after).unwrap();
    let old = &original["scene"]["protos"][0];
    let new = &saved["scene"]["protos"][0];
    assert_eq!(new["edges"], old["edges"]);
    assert_eq!(new["faces"], json!([old["faces"][1]]));
    let mut opened = Document::from_fm(&after).unwrap();
    assert_eq!(opened.export_fm(), after);
    let refs = run(
        &mut opened,
        "query",
        json!([{"op":"resolve_elements","target":{"id":id},
        "from":h,"elements":[CORNER,SEAM,FACE,{"kind":"face","index":1}]}]),
    );
    let matches = &refs["results"][0]["matches"];
    assert_eq!(matches[0]["targets"], json!([0]));
    assert_eq!(matches[1]["targets"], json!([4]));
    assert_eq!(matches[2]["targets"], json!([]));
    assert_eq!(matches[3]["targets"], json!([0]));
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(d.status().revision);
    let undo = d.execute(Access::OWNER, undo);
    assert!(undo.ok && undo.events.len() == 1, "{undo:?}");
    let restored = d.erased_selection(&undo.events[0], &[]).unwrap();
    assert!(restored.whole.is_empty() && restored.parts.len() == 1);
    assert_eq!(restored.parts[id], rows);
    assert_eq!(d.export_fm(), before);
    let mut redo = Request::new(Action::Redo);
    redo.base = Some(d.status().revision);
    let denied = d.execute(Access::OWNER, redo.clone());
    assert_eq!(denied.error.unwrap().code, "permission");
    assert!(denied.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let redone = d.execute(CONFIRMED, redo);
    assert!(redone.ok && redone.events.len() == 1, "{redone:?}");
    assert_eq!(d.export_fm(), after);
}

#[test]
fn cut_local_corner_heals_only_the_shared_seam_and_refuses_paint_loss() {
    for painted in [false, true] {
        let (mut d, h) = sheet(painted);
        let r = cut(&d, &h, vec![CORNER, SEAM]);
        if painted {
            assert_eq!(rejected(&mut d, CONFIRMED, r), "attribute_conflict");
            continue;
        }
        let reply = d.cut_reviewed_local_geometry(CONFIRMED, r);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let saved: Value = serde_json::from_slice(&d.export_fm()).unwrap();
        let mesh = &saved["scene"]["protos"][0];
        assert_eq!(mesh["edges"].as_array().unwrap().len(), 4);
        assert_eq!(mesh["faces"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn cut_local_corner_accepts_the_hole_rim_without_removing_either_loop() {
    let mut d = Document::default();
    let result = run(
        &mut d,
        "apply",
        json!([
        {"op":"build_mesh","as":"ring","mesh":{
            "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
                [500,250,0],[500,750,0],[1500,750,0],[1500,250,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[4,5],[5,6],[6,7],[7,4]],
            "faces":[[[0,1,2,3],[4,5,6,7]]]}},
        {"op":"read_meshes","targets":[{"ref":"ring"}]}]),
    );
    let h = serde_json::from_value(result["results"][1]["instances"][0]["handle"].clone()).unwrap();
    let before: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let r = cut(
        &d,
        &h,
        vec![
            FACE,
            Element {
                kind: Vertex,
                index: 5,
            },
        ],
    );
    let applied = d.cut_reviewed_local_geometry(CONFIRMED, r);
    assert!(applied.ok && applied.events.len() == 1, "{applied:?}");
    let after: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let owner = &after["scene"]["protos"][0];
    assert_eq!(owner["edges"], before["scene"]["protos"][0]["edges"]);
    assert_eq!(owner["faces"], json!([]));
}

#[test]
fn cut_local_corner_rejects_uncovered_duplicate_whole_stale_and_unauthorized_picks() {
    let (mut d, h) = sheet(false);
    let good = cut(&d, &h, vec![CORNER, FACE]);
    assert_eq!(rejected(&mut d, Access::OWNER, good.clone()), "permission");
    let mut wrong = h.clone();
    wrong.stamp = "0".repeat(h.stamp.len());
    let invalid = cut(&d, &wrong, vec![CORNER, FACE]);
    assert_eq!(rejected(&mut d, CONFIRMED, invalid), "conflict");
    let mut two = good.clone();
    two.steps.push(good.steps[0].clone());
    rejected(&mut d, CONFIRMED, two);
    let mut whole = vec![
        CORNER,
        FACE,
        Element {
            kind: Face,
            index: 1,
        },
    ];
    whole.extend((0..5).map(|index| Element { kind: Edge, index }));
    for rows in [
        vec![CORNER],
        vec![FACE],
        vec![FACE, CORNER, CORNER],
        vec![CORNER, FACE, FACE],
        vec![
            FACE,
            Element {
                kind: Vertex,
                index: 3,
            },
        ],
        vec![
            SEAM,
            Element {
                kind: Vertex,
                index: 1,
            },
        ],
        whole,
    ] {
        let r = cut(&d, &h, rows);
        rejected(&mut d, CONFIRMED, r);
    }
    run(
        &mut d,
        "apply",
        json!([{"op":"make_component","target":{"id":h.path[0]}}]),
    );
    assert_eq!(rejected(&mut d, CONFIRMED, good), "conflict");
    let shared = cut(&d, &h, vec![CORNER, FACE]);
    assert_eq!(rejected(&mut d, CONFIRMED, shared), "selection");
}

#[test]
fn cut_local_corner_rechecks_hidden_and_locked_boundary_layers_before_cut() {
    let mut d = Document::default();
    let built = run(
        &mut d,
        "apply",
        json!([
            {"op":"define_layer","name":"Boundary"},
            {"op":"build_mesh","as":"panel","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]},
                "attributes":{"edges":[{"edge":2,"layer":"Boundary"}]}},
            {"op":"read_meshes","targets":[{"ref":"panel"}]}
        ]),
    );
    let h = serde_json::from_value(built["results"][2]["instances"][0]["handle"].clone()).unwrap();
    for change in [
        json!({"op":"set_layer_state","name":"Boundary","locked":true}),
        json!({"op":"set_layer_state","name":"Boundary","visible":false}),
    ] {
        run(&mut d, "apply", json!([change]));
        let r = cut(&d, &h, vec![FACE, CORNER]);
        assert_eq!(rejected(&mut d, CONFIRMED, r), "selection");
        run(&mut d, "undo", json!([]));
    }
}
