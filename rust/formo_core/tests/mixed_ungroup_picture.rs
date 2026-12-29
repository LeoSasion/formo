// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Element, ElementKind, Request};
use formo_core::model::{CopiedSelection, Document};
use serde_json::{json, Value};

fn request(d: &Document, steps: Value) -> Request {
    serde_json::from_value(json!({
        "version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps
    }))
    .unwrap()
}

fn apply(d: &mut Document, steps: Value) -> Vec<String> {
    let reply = d.execute_gesture(request(d, steps));
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    reply.events[0].changes.created.clone()
}

#[test]
fn mixed_ungroup_picture_inside_an_ordinary_wrapper_is_not_a_loose_edit() {
    let mut d = Document::default();
    let panels = apply(
        &mut d,
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[3000,0,0],"size":[1000,1000]}
        ]),
    );
    apply(
        &mut d,
        json!([{"op":"place_reference_image","name":"Survey",
        "origin":[6000,0,0],"u":[1000,0,0],"v":[0,500,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),
    );
    let image = apply(
        &mut d,
        json!([{"op":"group_reference_image","material":"Survey"}]),
    );
    let wrapper = apply(
        &mut d,
        json!([{"op":"group_objects","name":"Assembly","ids":[panels[0],image[0]]}]),
    );
    let explode = request(&d, json!([{"op":"ungroup","id":wrapper[0]}]));
    let peer = Element {
        kind: ElementKind::Face,
        index: 0,
    };
    let pick = CopiedSelection {
        whole: wrapper,
        parts: [(panels[1].clone(), vec![peer])].into(),
    };
    let before = (d.status(), d.export_fm());
    let rejected = d.execute_ungroup_gesture(explode.clone(), pick);
    assert!(
        !rejected.ok && rejected.events.is_empty() && rejected.results.is_empty(),
        "{rejected:?}"
    );
    assert_eq!((d.status(), d.export_fm()), before);

    // A single ordinary wrapper can still release its children. The picture stays grouped.
    let released = d.execute_gesture(explode);
    assert!(released.ok && released.events.len() == 1, "{released:?}");
    let rows = d.regroup_selection(&released.events[0], &[]).unwrap();
    assert!(rows.parts.is_empty());
    assert_eq!(rows.whole, [panels[0].clone(), image[0].clone()]);
    assert!(d.reference_images().is_empty());
    let saved = d.export_fm();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
}
