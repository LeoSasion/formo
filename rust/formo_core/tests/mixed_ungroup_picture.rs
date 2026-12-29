// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Element, ElementKind, EventEntry, EventSource, Request};
use formo_core::model::{Access, CopiedSelection, Document, RequestControl};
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
fn ungroup_picture_instance_keeps_its_scaled_world_axes() {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([{"op":"place_reference_image","name":"Plan",
            "origin":[0,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),
    );
    let owner = apply(
        &mut doc,
        json!([{"op":"group_reference_image","material":"Plan","component":"Sheet"}]),
    );
    let copy = apply(
        &mut doc,
        json!([{"op":"instance","target":{"id":owner[0]},"origin":[3500,0,0]}]),
    );
    apply(
        &mut doc,
        json!([{"op":"scale_exact","target":{"id":copy[0]},"factors":[2,2,1]}]),
    );
    apply(
        &mut doc,
        json!([{"op":"rotate","target":{"id":copy[0]},"axis":"z","degrees":90,"pivot":[0,0,0]}]),
    );
    let before = doc.export_fm();
    let mut doc = Document::from_fm(&before).unwrap();
    let release = request(&doc, json!([{"op":"ungroup_reference_image","id":copy[0]}]));
    let source = EventSource {
        entry: EventEntry::Workbench,
        ..Default::default()
    };
    let control = RequestControl::default();
    let denied = doc.execute_from(Access::OWNER, release.clone(), &control, &source);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(doc.export_fm(), before);
    let confirmed = Access {
        remove: true,
        ..Access::OWNER
    };
    let reply = doc.execute_from(confirmed, release, &control, &source);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let after = doc.export_fm();
    let scene = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
    let old = scene(&before);
    let new = scene(&after);
    assert_eq!(new["groups"][0], old["groups"][0]);
    assert_eq!(new["material_images"], old["material_images"]);
    let reopened = Document::from_fm(&after).unwrap();
    let [image] = reopened.reference_images() else {
        panic!("expected one released image")
    };
    assert_eq!(image.origin, [0., 3.5, 0.]);
    assert_eq!([image.u, image.v], [[0., 2., 0.], [-1., 0., 0.]]);
    for (action, snapshot) in [("undo", &before), ("redo", &after)] {
        let req = json!({"version":1,"action":action,"base":doc.status().revision,"steps":[]});
        let r = doc.execute_json(confirmed, &serde_json::to_vec(&req).unwrap());
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        assert_eq!(&doc.export_fm(), snapshot);
    }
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
