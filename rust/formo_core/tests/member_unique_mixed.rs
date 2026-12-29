// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the picked occurrence is detached. Its companions remain selection data.
use formo_api::{Action, Element, ElementKind, Event, Reply, Request, Step};
use formo_core::model::{CopiedSelection, Document};
use serde_json::{Value, json};

fn run(d: &mut Document, action: &str, steps: Value) -> Reply {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":d.status().revision,"steps":steps});
    let reply = d.execute_gesture(serde_json::from_value(req).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

struct Pick {
    path: [String; 2],
    ids: Vec<String>,
    geometry: CopiedSelection,
}

fn family() -> (Document, Pick) {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","as":"p","name":"Panel","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[2000,0,0]},
            {"op":"instance","target":{"ref":"p"},"origin":[4000,0,0]},
            {"op":"rectangle","as":"s","origin":[6000,0,0],"size":[1000,1000]},
            {"op":"make_component","target":{"ref":"s"}},
            {"op":"define_layer","name":"Finish"},
            {"op":"activate_layer","name":"Finish"},
            {"op":"rectangle","origin":[8000,0,0],"size":[1000,1000]},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"rectangle","origin":[10000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[12000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = made.events[0].changes.created.clone();
    let mut group = |rows: Value| {
        let r = run(
            &mut doc,
            "apply",
            json!([{"op":"group_objects","name":"Room","ids":rows}]),
        );
        r.events[0].changes.created[0].clone()
    };
    let closed = group(json!([ids[3]]));
    let inner = group(json!([ids[1], ids[2], closed, ids[4], ids[5]]));
    let outer = group(json!([inner, ids[6]]));
    let geometry = CopiedSelection {
        whole: vec![closed, ids[2].clone(), ids[5].clone()],
        parts: [(
            ids[4].clone(),
            vec![
                Element {
                    kind: ElementKind::Face,
                    index: 0,
                },
                Element {
                    kind: ElementKind::Edge,
                    index: 1,
                },
            ],
        )]
        .into(),
    };
    (
        doc,
        Pick {
            path: [outer, inner],
            ids,
            geometry,
        },
    )
}

impl Pick {
    fn request(&self, doc: &mut Document) -> Request {
        let id = &self.ids[2];
        let info = run(
            doc,
            "query",
            json!([{"op":"read_meshes","targets":[
                {"root_id":self.path[0],"path":[self.path[1],id]}
            ]}]),
        );
        let mut req = Request::new(Action::Apply);
        req.base = Some(doc.status().revision);
        req.steps.push(Step::MakeUniqueMember {
            path: self.path.to_vec(),
            id: id.clone(),
            expected: serde_json::from_value(
                json!(info.results[0])["instances"][0]["handle"].clone(),
            )
            .unwrap(),
            name: Some("Panel #2".into()),
        });
        req
    }

    fn check(&self, doc: &Document, event: &Event) {
        let members = event.changes.members.as_ref().unwrap();
        assert_eq!(members.path, self.path);
        assert_eq!(members.updated, [self.ids[2].clone()]);
        for wrong in [&self.path[..0], &self.path[..1], &self.path[1..]] {
            assert!(
                doc.make_unique_rows_with_annotations(event, wrong)
                    .is_none()
            );
        }
        let (rows, guides, dims, labels) = doc
            .make_unique_rows_with_annotations(event, &self.path)
            .unwrap();
        assert_eq!(rows.whole, self.geometry.whole);
        assert_eq!(rows.parts, self.geometry.parts);
        assert!(guides.is_empty() && dims.is_empty() && labels.is_empty());
    }
}

#[test]
fn member_unique_mixed_restores_exact_siblings_across_history() {
    let (mut doc, pick) = family();
    let request = pick.request(&mut doc);
    let before = doc.export_fm();
    let made = doc.execute_make_unique_member_gesture(request, pick.geometry.clone());
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    pick.check(&doc, &made.events[0]);
    let after = doc.export_fm();
    let reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    assert!(
        reopened
            .make_unique_rows_with_annotations(&made.events[0], &pick.path)
            .is_none()
    );

    // Compare every companion's properties and mesh, allowing FM to renumber definitions.
    let old: Value = serde_json::from_slice(&before).unwrap();
    let new: Value = serde_json::from_slice(&after).unwrap();
    fn resolve(rows: &mut Value, protos: &Value, target: &str) {
        for row in rows.as_array_mut().unwrap() {
            if row["uid"] == target {
                row["name"] = json!("Panel #2");
            }
            let index = row["proto"].as_u64().unwrap() as usize;
            row["proto"] = protos[index].clone();
            if row["children"].is_array() {
                resolve(&mut row["children"], protos, target);
            }
        }
    }
    fn child<'a>(rows: &'a Value, id: &str) -> &'a Value {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["uid"] == id)
            .unwrap()
    }
    for (f, shared) in [(&old, true), (&new, false)] {
        let roots = &f["scene"]["groups"];
        let top = &child(roots, &pick.ids[0])["proto"];
        let outer = child(roots, &pick.path[0]);
        let rows = &child(&outer["children"], &pick.path[1])["children"];
        assert_eq!(&child(rows, &pick.ids[1])["proto"], top);
        assert_eq!(&child(rows, &pick.ids[2])["proto"] == top, shared);
    }
    let mut original = old["scene"]["groups"].clone();
    let mut current = new["scene"]["groups"].clone();
    resolve(&mut original, &old["scene"]["protos"], &pick.ids[2]);
    resolve(&mut current, &new["scene"]["protos"], "");
    assert_eq!(original, current);
    for (action, bytes) in [("undo", before), ("redo", after)] {
        let reply = run(&mut doc, action, json!([]));
        assert_eq!(reply.events.len(), 1);
        pick.check(&doc, &reply.events[0]);
        assert!(
            doc.make_unique_rows_with_annotations(&made.events[0], &pick.path)
                .is_none()
        );
        assert_eq!(doc.export_fm(), bytes);
    }
}

fn reject(doc: &mut Document, req: Request, geometry: CopiedSelection) {
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_make_unique_member_gesture(req, geometry);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!((doc.status(), doc.export_fm()), before);
}

#[test]
fn member_unique_mixed_rejects_invalid_companions_and_wrong_transactions() {
    let (mut doc, pick) = family();
    let req = pick.request(&mut doc);
    let g = &pick.geometry;
    for id in [
        &pick.ids[0],
        &pick.ids[1],
        &pick.ids[2],
        &pick.ids[3],
        &pick.ids[4],
        &pick.ids[6],
    ] {
        let mut other = g.clone();
        other.whole.push(id.clone());
        reject(&mut doc, req.clone(), other);
    }
    let mut missing = g.clone();
    missing.whole.retain(|id| id != &pick.ids[2]);
    reject(&mut doc, req.clone(), missing);
    let mut empty = g.clone();
    empty.parts.get_mut(&pick.ids[4]).unwrap().clear();
    reject(&mut doc, req.clone(), empty);
    let mut outside = g.clone();
    outside
        .parts
        .insert(pick.ids[6].clone(), g.parts[&pick.ids[4]].clone());
    reject(&mut doc, req.clone(), outside);
    for (kind, index) in [
        (ElementKind::Vertex, 0),
        (ElementKind::Edge, 1),
        (ElementKind::Face, 1),
    ] {
        let mut other = g.clone();
        other
            .parts
            .get_mut(&pick.ids[4])
            .unwrap()
            .push(Element { kind, index });
        reject(&mut doc, req.clone(), other);
    }
    let mut wrong = req.clone();
    wrong.steps.push(Step::DefineLayer {
        name: "Unrelated".into(),
    });
    reject(&mut doc, wrong, g.clone());
    let mut wrong = req.clone();
    wrong.action = Action::Preview;
    reject(&mut doc, wrong, g.clone());
    let mut wrong = req.clone();
    let Step::MakeUniqueMember { path, .. } = &mut wrong.steps[0] else {
        unreachable!()
    };
    path.pop();
    reject(&mut doc, wrong, g.clone());
    for state in [
        json!({"op":"set_layer_state","name":"Finish","locked":true}),
        json!({"op":"set_layer_state","name":"Finish","visible":false}),
    ] {
        run(&mut doc, "apply", json!([state]));
        reject(&mut doc, req.clone(), g.clone());
        let current = pick.request(&mut doc);
        reject(&mut doc, current, g.clone());
        run(&mut doc, "undo", json!([]));
    }
    reject(&mut doc, req, g.clone());
}
