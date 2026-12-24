// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, EventTopic, Request};
use formo_core::model::{
    display::radial_profile,
    Access, Document,
    ProfileValue::{Radius, Sides},
};

fn draw(d: &Document) -> Request {
    let mut req = Request::new(Action::Apply);
    req.base = Some(d.status().revision);
    req.steps
        .push(radial_profile([25., 20., 3.], [1., 0., 1.], [25., 21., 3.], None, 7, true).unwrap());
    req
}

#[test]
fn radial_revisions_only_publish_updates_and_undo_as_the_creation() {
    let mut doc = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    doc.set_undo_limit(1);
    let before = doc.export_fm();
    let first = doc.execute_gesture(draw(&doc));
    assert!(first.ok, "{:?}", first.error);
    let id = first.events[0].changes.created[0].clone();
    let mut base = first.revision.clone();
    for input in [Sides(12), Radius(0.67890123), Sides(9)] {
        let result = doc.revise_profile(&base, &[], input);
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.events.len(), 1);
        let event = &result.events[0];
        assert_eq!(event.action, Action::Apply);
        assert_eq!(event.revision, result.revision);
        assert_ne!(base, result.revision);
        assert!(event.changes.created.is_empty() && event.changes.removed.is_empty());
        assert!(event.changes.topics.contains(&EventTopic::Topology));
        assert_eq!(event.changes.updated, std::slice::from_ref(&id));
        base = result.revision;
    }
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    assert!(
        !reopened
            .revise_profile(&reopened.status().revision, &[], Sides(24))
            .ok
    );
    for (action, expected) in [(Action::Undo, &before), (Action::Redo, &after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, req);
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let event = &reply.events[0];
        let changed = if action == Action::Undo {
            &event.changes.removed
        } else {
            &event.changes.created
        };
        assert_eq!(changed, std::slice::from_ref(&id));
        assert_eq!(doc.export_fm(), *expected);
        assert!(!doc.revise_profile(&reply.revision, &[], Sides(24)).ok);
    }
}

#[test]
fn stale_invalid_or_untrusted_redraw_never_rewinds_another_edit() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    let first = doc.execute_gesture(draw(&doc));
    let base = first.revision;
    let saved = doc.export_fm();
    for (path, input) in [
        (vec!["wrong".into()], Sides(12)),
        (vec![], Sides(2)),
        (vec![], Radius(-1.)),
        (vec![], Radius(f64::NAN)),
        (vec![], Sides(513)),
    ] {
        let failed = doc.revise_profile(&base, &path, input.clone());
        assert!(!failed.ok && failed.events.is_empty(), "{input:?}");
        assert_eq!(failed.revision, base);
        assert_eq!(doc.export_fm(), saved);
    }
    let retry = doc.revise_profile(&base, &[], Sides(14));
    assert!(retry.ok, "{:?}", retry.error);
    assert!(!doc.revise_profile(&base, &[], Sides(10)).ok);
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(retry.revision);
    assert!(doc.execute(Access::OWNER, undo).ok);
    assert_eq!(doc.export_fm(), original);
    let recipe = doc.execute(Access::OWNER, draw(&doc));
    assert!(recipe.ok);
    assert!(!doc.revise_profile(&recipe.revision, &[], Sides(15)).ok);
}

#[test]
fn curve_redraw_preserves_the_exact_endpoints_and_does_not_resurrect_a_closed_path() {
    use formo_core::model::ProfileValue::OpenCurve;
    let mut doc = Document::default();
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    let points = vec![[0., 0., 0.], [1., 1., 0.], [2., 0., 0.]];
    request.steps.push(formo_api::Step::DrawCurve {
        alias: None,
        name: None,
        points: points.clone(),
        center: None,
    });
    let original = doc.execute_gesture(request);
    assert!(original.ok, "{:?}", original.error);
    let before = doc.export_fm();
    for index in [0, 2] {
        let mut moved = points.clone();
        moved[index][1] += 0.001;
        let result = doc.revise_profile(&original.revision, &[], OpenCurve(moved));
        assert!(!result.ok && result.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    let result = doc.revise_profile(
        &original.revision,
        &[],
        OpenCurve(vec![
            [0., 0., 0.],
            [0.5, 0.8660254, 0.],
            [1.5, 0.8660254, 0.],
            [2., 0., 0.],
        ]),
    );
    assert!(result.ok, "{:?}", result.error);
    assert_eq!(
        result.events[0].changes.updated,
        original.events[0].changes.created
    );
    let mut request = Request::new(Action::Apply);
    request.base = Some(result.revision.clone());
    request.steps.push(formo_api::Step::DrawCurve {
        alias: None,
        name: None,
        points: vec![[5., 0., 0.], [6., 0., 0.], [6., 1., 0.], [5., 0., 0.]],
        center: None,
    });
    let closed = doc.execute_gesture(request);
    assert!(closed.ok, "{:?}", closed.error);
    let after = doc.export_fm();
    for base in [closed.revision, result.revision] {
        let result = doc.revise_profile(&base, &[], OpenCurve(points.clone()));
        assert!(!result.ok && result.events.is_empty());
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn arc_bridge_revision_keeps_retired_set_and_reports_removal_only_once() {
    use formo_api::Step;
    use formo_core::model::ProfileValue::OpenCurve;
    let mut doc = Document::default();
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    // A third wire must not be pulled into a revision of the first bridge.
    for (a, b) in [
        ([-1., 0., 0.], [0., 0., 0.]),
        ([2., 0., 0.], [3., 0., 0.]),
        ([1., 2., 0.], [1., 3., 0.]),
    ] {
        req.steps.push(Step::Linework {
            origin: [0.; 3],
            alias: None,
            name: None,
            points: vec![a, b],
            edges: None,
        });
    }
    let drawn = doc.execute(Access::OWNER, req);
    assert!(drawn.ok, "{:?}", drawn.error);
    let ids = &drawn.events[0].changes.created;
    let before = doc.export_fm();
    let mut req = Request::new(Action::Apply);
    req.base = Some(drawn.revision);
    req.steps.push(Step::DrawCurve {
        alias: None,
        name: None,
        center: None,
        points: vec![[0.; 3], [1., 1., 0.], [2., 0., 0.]],
    });
    let first = doc.execute_gesture(req);
    assert!(first.ok, "{:?}", first.error);
    assert_eq!(first.events.len(), 1);
    assert_eq!(first.events[0].changes.updated, ids[..1]);
    assert_eq!(first.events[0].changes.removed, ids[1..2]);
    let original = doc.export_fm();
    let rejected = doc.revise_profile(
        &first.revision,
        &[],
        OpenCurve(vec![[0.; 3], [1., 2., 0.], [2., 0., 0.]]),
    );
    assert!(!rejected.ok && rejected.events.is_empty());
    assert_eq!(doc.status().revision, first.revision);
    assert_eq!(doc.export_fm(), original);
    let second = doc.revise_profile(
        &first.revision,
        &[],
        OpenCurve(vec![
            [0.; 3],
            [0.5, 0.75, 0.],
            [1.5, 0.75, 0.],
            [2., 0., 0.],
        ]),
    );
    assert!(second.ok, "{:?}", second.error);
    assert_eq!(second.events.len(), 1);
    let changes = &second.events[0].changes;
    assert_eq!(changes.updated, ids[..1]);
    assert!(changes.removed.is_empty() && changes.created.is_empty());
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, expected) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, req);
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let delta = &reply.events[0].changes;
        if action == Action::Undo {
            assert_eq!(delta.created, ids[1..2]);
        } else {
            assert_eq!(delta.removed, ids[1..2]);
        }
        assert_eq!(doc.export_fm(), expected);
    }
}

#[test]
fn scale_retype_keeps_pivot_bindings_and_the_original_history_slot() {
    use formo_api::{Axis, DimensionBinding, Step, Target};
    use formo_core::model::ProfileValue::Scale;
    use serde_json::{Value, json};
    let mut doc = Document::default();
    let mut make = Request::new(Action::Apply);
    make.base = Some(doc.status().revision);
    make.steps=serde_json::from_value(json!([
        {"op":"define_layer","name":"Outer"},
        {"op":"define_material","name":"Brick","rgb":[200,15,60]},
        {"op":"define_material","name":"Plaster","rgb":[215,220,210]},
        {"op":"build_mesh","mesh":{"points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],"faces":[[[0,1,2,3]]]},
         "attributes":{"faces":[{"face":0,"layer":"Outer","material":"Brick","back_material":"Plaster"}]}},
        {"op":"rectangle","size":[1,1],"origin":[5,0,0]}
    ])).unwrap();
    let made = doc.execute(Access::OWNER, make);
    assert!(made.ok, "{:?}", made.error);
    let ids = &made.events[0].changes.created;
    let target = Target::Id { id: ids[0].clone() };
    let mut bind = Request::new(Action::Apply);
    bind.base = Some(made.revision);
    bind.steps.push(Step::AddDimension {
        target: target.clone(),
        binding: DimensionBinding::Span { axis: Axis::X },
        offset: [0., -0.2, 0.],
    });
    let bound = doc.execute(Access::OWNER, bind);
    assert!(bound.ok, "{:?}", bound.error);
    let before = doc.export_fm();
    doc.set_undo_limit(1);
    let mut scale = Request::new(Action::Apply);
    scale.base = Some(bound.revision.clone());
    scale.steps.push(Step::Scale {
        target,
        factors: [2., 1., 1.],
        anchor: [0.5; 3],
    });
    let first = doc.execute_gesture(scale);
    assert!(first.ok, "{:?}", first.error);
    let scaled = doc.export_fm();
    let value = |k: usize, x: f64| Scale {
        id: ids[k].clone(),
        factors: [x, 1., 1.],
    };
    for (revision, path, v) in [
        (&bound.revision, vec![], value(0, 3.)),
        (&first.revision, vec![ids[0].clone()], value(0, 3.)),
        (&first.revision, vec![], value(1, 3.)),
        (&first.revision, vec![], value(0, 0.)),
        (&first.revision, vec![], value(0, 4.)),
    ] {
        let r = doc.revise_profile(revision, &path, v);
        assert!(!r.ok && r.events.is_empty(), "{:?}", r.error);
        assert_eq!(doc.export_fm(), scaled);
        assert_eq!(doc.status().revision, first.revision);
    }
    let mut base = first.revision;
    for factor in [3., 1.25] {
        let r = doc.revise_profile(&base, &[], value(0, factor));
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.events.len(), 1);
        assert_eq!(r.events[0].changes.updated, &ids[..1]);
        base = r.revision;
    }
    let after = doc.export_fm();
    let scene = |raw: &[u8]| serde_json::from_slice::<Value>(raw).unwrap()["scene"].clone();
    let old = scene(&before);
    let file = scene(&after);
    for key in ["layers", "materials"] {
        assert_eq!(file[key], old[key]);
    }
    for key in ["groups", "protos"] {
        assert_eq!(file[key][1], old[key][1]);
    }
    let dim = &file["dimensions"][0];
    assert_eq!(dim["a"][0], -0.25);
    assert_eq!(dim["b"][0], 2.25);
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    assert!(
        !reopened
            .revise_profile(&reopened.status().revision, &[], value(0, 2.))
            .ok
    );
    for (action, data) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        assert!(doc.execute(Access::OWNER, req).ok);
        assert_eq!(doc.export_fm(), data);
    }
}

#[test]
fn division_retype_rechecks_original_picks_and_preserves_finish_and_anchors() {
    use formo_api::{Axis, DimensionBinding, SnapFeature::Edge, Step, Target};
    use formo_core::model::ProfileValue::Division;
    use serde_json::{json, Value};
    let mut doc = Document::default();
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps=serde_json::from_value(json!([
        {"op":"define_material","name":"Outside","rgb":[100,20,60]},
        {"op":"define_material","name":"Inside","rgb":[10,100,120]},
        {"op":"define_layer","name":"Finish"},
        {"op":"build_mesh","attributes":{"faces":[{"face":0,"layer":"Finish","material":"Outside","back_material":"Inside"}]},
            "mesh":{"points":[[0,0,0],[2,0,0],[2,2,0],[0,2,0]],"faces":[[[0,1,2,3]]]}}
    ])).unwrap();
    let built = doc.execute(Access::OWNER, request);
    assert!(built.ok, "{:?}", built.error);
    let id = built.events[0].changes.created[0].clone();
    let target = Target::Id { id: id.clone() };
    let mut add = Request::new(Action::Apply);
    add.base = Some(built.revision);
    add.steps.push(Step::AddDimension {
        target: target.clone(),
        binding: DimensionBinding::Span { axis: Axis::Y },
        offset: [-0.2, 0., 0.],
    });
    let bound = doc.execute(Access::OWNER, add);
    assert!(bound.ok, "{:?}", bound.error);
    doc.set_undo_limit(1);
    let before = doc.export_fm();
    let ends = |x: f64, y: f64| [([1., 0., 0.], Edge), ([x, y, 0.], Edge)];
    let (handle, edit) = doc
        .resolve_division(&bound.revision, target.clone(), &[0], ends(1., 2.))
        .unwrap();
    let mut cut = Request::new(Action::Apply);
    cut.base = Some(bound.revision);
    cut.steps.push(Step::EditTopology {
        target: target.clone(),
        scope: None,
        expected: Some(handle),
        edit,
    });
    let first = doc.execute_gesture(cut);
    assert!(first.ok, "{:?}", first.error);
    let initial = doc.export_fm();
    let mut base = first.revision;
    for (path, faces, ends) in [
        (vec![], vec![0], ends(0.7, 1.)),
        (
            vec![],
            vec![0],
            [([0.8, 0., 0.], Edge), ([0.6, 2., 0.], Edge)],
        ),
        (vec![], vec![1], ends(0.7, 2.)),
        (vec![id.clone()], vec![0], ends(0.7, 2.)),
    ] {
        let rejected = doc.revise_profile(&base, &path, Division { faces, ends });
        assert!(!rejected.ok && rejected.events.is_empty());
        assert_eq!(doc.status().revision, base);
        assert_eq!(doc.export_fm(), initial);
    }
    for x in [0.7, 1.25] {
        let result = doc.revise_profile(
            &base,
            &[],
            Division {
                faces: vec![0],
                ends: ends(x, 2.),
            },
        );
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.events.len(), 1);
        let c = &result.events[0].changes;
        assert!(c.created.is_empty() && c.removed.is_empty());
        assert_eq!(c.updated, std::slice::from_ref(&id));
        base = result.revision;
    }
    let after = doc.export_fm();
    let scene = |raw: &[u8]| serde_json::from_slice::<Value>(raw).unwrap()["scene"].clone();
    for key in ["materials", "layers"] {
        assert_eq!(scene(&after)[key], scene(&before)[key]);
    }
    // Endpoint proofs are regenerated for the new topology. Check the actual
    // identities and coordinates, and exercise proof validation on reopen.
    let dimension = |raw: &[u8]| {
        let mut dim = scene(raw)["dimensions"][0].clone();
        for end in ["a", "b"] {
            let a = &mut dim["anchors"][end];
            let mesh = &scene(raw)["protos"][a["proto"].as_u64().unwrap() as usize];
            let edge = &mesh["edges"][a["edge"].as_u64().unwrap() as usize];
            let side = ["a", "b"][a["end"].as_u64().unwrap() as usize];
            assert_eq!(edge[side], a["local"]);
            // A cut splits the original horizontal edges. The same vertex
            // may now be identified by the next incident edge.
            for field in ["proof", "edge", "end"] {
                assert!(a.as_object_mut().unwrap().remove(field).is_some());
            }
        }
        dim
    };
    assert_eq!(dimension(&before), dimension(&after));
    assert_ne!(initial, after);
    let mut read = Request::new(Action::Query);
    read.base = Some(base.clone());
    read.steps = serde_json::from_value(
        json!([{"op":"read_meshes","targets":[{"id":id}],"with_attributes":true}]),
    )
    .unwrap();
    let response = doc.execute(Access::READ, read);
    assert!(response.ok, "{:?}", response.error);
    let attrs = json!(response.results)[0]["attributes"][0]["faces"].clone();
    assert_eq!(attrs.as_array().map(Vec::len), Some(2), "{attrs}");
    for item in attrs.as_array().unwrap() {
        assert_eq!(item["material"], "Outside");
        assert_eq!(item["back_material"], "Inside");
        assert_eq!(item["layer"], "Finish");
    }
    for (action, expected) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut request = Request::new(action);
        request.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, request);
        assert!(reply.ok && reply.events.len() == 1);
        assert_eq!(doc.export_fm(), expected);
        assert_eq!(Document::from_fm(&expected).unwrap().export_fm(), expected);
        assert!(
            !doc.revise_profile(
                &base,
                &[],
                Division {
                    faces: vec![0],
                    ends: ends(1., 2.)
                }
            )
            .ok
        );
    }
}

#[test]
fn joined_loop_retype_restores_dimension_and_history_after_refusal() {
    use formo_api::{Axis, DimensionBinding, Step, Target, TopologyEdit};
    use formo_core::model::ProfileValue::Line;
    let mut doc = Document::default();
    doc.set_undo_limit(1);
    let apply = |doc: &mut Document, steps: Vec<Step>| {
        let mut req = Request::new(Action::Apply);
        req.base = Some(doc.status().revision);
        req.steps = steps;
        let reply = doc.execute_gesture(req);
        assert!(reply.ok, "{:?}", reply.error);
        reply
    };
    let origin = [2., 0., 0.];
    let start = [2., 1., 0.];
    let wire = |alias| Step::Linework {
        alias,
        name: None,
        origin,
        points: vec![[0.; 3], [-1., 0., 0.], [0., 1., 0.]],
        edges: None,
    };
    let first = apply(&mut doc, vec![wire(None)]);
    let id = first.events[0].changes.created[0].clone();
    let target = Target::Id { id: id.clone() };
    apply(
        &mut doc,
        vec![Step::AddDimension {
            target: target.clone(),
            binding: DimensionBinding::Span { axis: Axis::X },
            offset: [0., -0.3, 0.],
        }],
    );
    let open = doc.export_fm();
    let eye = [2., 0., 10.];
    let first = apply(
        &mut doc,
        vec![
            Step::Get { target },
            wire(Some("stroke".into())),
            Step::EditTopology {
                target: Target::Ref {
                    alias: "stroke".into(),
                },
                scope: None,
                expected: None,
                edit: TopologyEdit::ClosePath {
                    eye: Some([0., 0., 10.]),
                },
            },
        ],
    );
    let closed = doc.export_fm();
    let mut base = first.revision;
    for (path, from, to) in [
        (vec![id.clone()], start, origin),
        (vec![], [1., 0., 0.], origin),
        (vec![], start, start),
    ] {
        let refused = doc.revise_profile(
            &base,
            &path,
            Line {
                origin,
                start: from,
                end: to,
                eye,
            },
        );
        assert!(!refused.ok && refused.events.is_empty());
        assert_eq!(doc.status().revision, base);
        assert_eq!(doc.export_fm(), closed);
    }
    let scene =
        |raw: &[u8]| serde_json::from_slice::<serde_json::Value>(raw).unwrap()["scene"].clone();
    for end in [[2., 0.4, 0.], [2., -0.5, 0.], origin] {
        let revised = doc.revise_profile(
            &base,
            &[],
            Line {
                origin,
                start,
                end,
                eye,
            },
        );
        assert!(revised.ok, "{:?}", revised.error);
        assert_eq!(revised.events.len(), 1);
        let c = &revised.events[0].changes;
        assert_eq!(c.updated, std::slice::from_ref(&id));
        assert!(c.created.is_empty() && c.removed.is_empty());
        assert_eq!(
            scene(&doc.export_fm())["dimensions"],
            scene(&open)["dimensions"]
        );
        base = revised.revision;
    }
    assert_eq!(doc.export_fm(), closed);
    for (action, expected) in [(Action::Undo, open), (Action::Redo, closed)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, req);
        assert!(reply.ok && reply.events.len() == 1);
        assert_eq!(doc.export_fm(), expected);
        assert_eq!(Document::from_fm(&expected).unwrap().export_fm(), expected);
    }
}

#[test]
fn joined_curve_preserves_the_owner_and_measured_line_in_one_gesture() {
    use formo_api::{Axis, DimensionBinding, Step, Target};
    use formo_core::model::ProfileValue::OpenCurve;
    let mut doc = Document::default();
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::Linework {
        origin: [0.; 3],
        alias: None,
        name: None,
        points: vec![[-1., 0., 0.], [0., 0., 0.]],
        edges: None,
    });
    let line = doc.execute_gesture(req);
    let id = line.events[0].changes.created[0].clone();
    let mut req = Request::new(Action::Apply);
    req.base = Some(line.revision);
    req.steps.push(Step::AddDimension {
        target: Target::Id { id: id.clone() },
        binding: DimensionBinding::Span { axis: Axis::X },
        offset: [0., -0.3, 0.],
    });
    let measured = doc.execute(Access::OWNER, req);
    assert!(measured.ok, "{:?}", measured.error);
    let before = doc.export_fm();
    let mut req = Request::new(Action::Apply);
    req.base = Some(measured.revision);
    req.steps.push(Step::DrawCurve {
        alias: None,
        name: None,
        center: None,
        points: vec![[0.; 3], [1., 1., 0.], [2., 0., 0.]],
    });
    let joined = doc.execute_gesture(req);
    assert!(joined.ok, "{:?}", joined.error);
    let changed = doc.revise_profile(
        &joined.revision,
        &[],
        OpenCurve(vec![
            [0.; 3],
            [0.5, 0.8660254, 0.],
            [1.5, 0.8660254, 0.],
            [2., 0., 0.],
        ]),
    );
    for reply in [joined, changed] {
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let c = &reply.events[0].changes;
        assert_eq!(c.updated, std::slice::from_ref(&id));
        assert!(c.created.is_empty() && c.removed.is_empty());
        assert!(c.topics.contains(&EventTopic::Topology));
    }
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let scene =
        |raw: &[u8]| serde_json::from_slice::<serde_json::Value>(raw).unwrap()["scene"].clone();
    let (initial, edited) = (scene(&before), scene(&after));
    assert_eq!(edited["dimensions"], initial["dimensions"]);
    assert_eq!(
        edited["dimensions"][0]["anchors"]["b"]["path"],
        serde_json::json!([id])
    );
    for (action, expected) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, req);
        assert!(reply.ok && reply.events.len() == 1);
        assert_eq!(doc.export_fm(), expected);
    }
}

#[test]
fn pull_revisions_only_publish_the_accepted_transition_and_preserve_the_base() {
    use formo_core::model::ProfileValue::Pull;
    let mut doc = Document::default();
    doc.set_undo_limit(1);
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(formo_api::Step::Rectangle {
        alias: None,
        name: None,
        origin: [1., 1., 0.],
        size: [2., 1.],
        plane: None,
    });
    let flat = doc.execute_gesture(req);
    let id = flat.events[0].changes.created[0].clone();
    let before = doc.export_fm();
    let mut req = Request::new(Action::Apply);
    req.base = Some(flat.revision);
    req.steps.push(formo_api::Step::Extrude {
        target: formo_api::Target::Id { id: id.clone() },
        height: 0.5,
        reverse: true,
    });
    let pulled = doc.execute_gesture(req);
    assert!(pulled.ok);
    assert!(pulled.events[0]
        .changes
        .topics
        .contains(&EventTopic::Placements));
    let negative = doc.export_fm();
    for input in [Pull(0.), Pull(0.0000001), Pull(f64::INFINITY), Sides(7)] {
        let refused = doc.revise_profile(&pulled.revision, &[], input);
        assert!(!refused.ok && refused.events.is_empty());
        assert_eq!(refused.revision, pulled.revision);
        assert_eq!(doc.export_fm(), negative);
    }
    let revised = doc.revise_profile(&pulled.revision, &[], Pull(0.8));
    assert!(revised.ok, "{:?}", revised.error);
    assert_eq!(revised.events.len(), 1);
    let event = &revised.events[0];
    assert_eq!(event.action, Action::Apply);
    assert_eq!(event.changes.updated, std::slice::from_ref(&id));
    assert!(event.changes.created.is_empty() && event.changes.removed.is_empty());
    for topic in [
        EventTopic::Geometry,
        EventTopic::Topology,
        EventTopic::Placements,
    ] {
        assert!(event.changes.topics.contains(&topic), "{topic:?}");
    }
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, expected) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let result = doc.execute(Access::OWNER, req);
        assert!(result.ok && result.events.len() == 1);
        assert_eq!(doc.export_fm(), expected);
        assert!(!doc.revise_profile(&result.revision, &[], Pull(0.35)).ok);
    }
}

#[test]
fn rectangle_revisions_refuse_another_owner_and_undo_to_the_measured_scene() {
    use formo_core::model::ProfileValue::Rectangle;
    let mut doc = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    let mut draw = |x: f64| {
        let mut req = Request::new(Action::Apply);
        req.base = Some(doc.status().revision);
        req.steps.push(formo_api::Step::Rectangle {
            alias: None,
            name: None,
            origin: [x, 20., 3.],
            size: [1., 1.],
            plane: None,
        });
        let before = doc.export_fm();
        let reply = doc.execute_gesture(req);
        assert!(reply.ok, "{:?}", reply.error);
        (before, reply)
    };
    draw(28.);
    let (before, reply) = draw(25.);
    let original = doc.export_fm();
    let origin = [25., 20., 3.];
    let bad = doc.revise_profile(
        &reply.revision,
        &[],
        Rectangle {
            origin,
            size: [3., 1.],
        },
    );
    assert!(!bad.ok && bad.events.is_empty());
    assert_eq!(doc.export_fm(), original);
    assert_eq!(doc.status().revision, reply.revision);
    let changed = doc.revise_profile(
        &reply.revision,
        &[],
        Rectangle {
            origin,
            size: [2., 1.25],
        },
    );
    assert!(changed.ok, "{:?}", changed.error);
    assert_eq!(changed.events.len(), 1);
    assert_eq!(
        changed.events[0].changes.updated,
        reply.events[0].changes.created
    );
    let after = doc.export_fm();
    assert_ne!(after, original);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, expected) in [(Action::Undo, before), (Action::Redo, after)] {
        let mut req = Request::new(action);
        req.base = Some(doc.status().revision);
        let reply = doc.execute(Access::OWNER, req);
        assert!(reply.ok);
        assert_eq!(reply.events.len(), 1);
        assert_eq!(doc.export_fm(), expected);
    }
}
