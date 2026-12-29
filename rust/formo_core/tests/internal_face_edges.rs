// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{
    display::{DrawingCache, PickSource},
    Access, Document,
};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let request = json!({"action":action,"version":1,"unit":"mm",
        "base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok, "{reply:?}");
    if action != "query" {
        assert_eq!(reply.events.len(), 1);
    }
    json!(reply)
}

fn source(doc: &Document) -> PickSource {
    let drawing = doc.drawing(&mut DrawingCache::default()).unwrap();
    let item = &drawing.items[0];
    drawing.definitions[item.definition.unwrap()].pick_source(&item.world)
}

#[test]
fn internal_face_edges_require_every_neighbor_even_when_the_third_is_hidden() {
    for hidden in [false, true] {
        let mut doc = Document::default();
        let mut build = json!({"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1000,0,0],[0,1000,0],[0,-1000,0],[0,0,1000]],
            "edges":[[0,2],[0,3],[1,0]],
            "faces":[[[0,1,2]],[[1,0,3]],[[0,1,4]]] }});
        if hidden {
            build["attributes"] = json!({"faces":[{"face":2,"hidden":true}]});
        }
        run(&mut doc, "apply", json!([build]));
        let before = (doc.status(), doc.export_fm());
        let pick = source(&doc);
        for faces in [&[][..], &[1], &[0, 0], &[0, 1, 1]] {
            assert_eq!(pick.internal_face_edges(faces), Some(vec![]));
        }
        assert_eq!(pick.internal_face_edges(&[usize::MAX]), None);
        assert_eq!(pick.internal_face_edges(&[0, 1, 3]), None);
        assert_eq!(
            pick.internal_face_edges(&[2, 0, 1, 0]),
            (!hidden).then_some(vec![2])
        );
        assert_eq!((doc.status(), doc.export_fm()), before);
    }
}

#[test]
fn internal_face_edges_use_hole_rings_and_original_edge_order() {
    let mut doc = Document::default();
    run(
        &mut doc,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[3000,0,0],[3000,3000,0],[0,3000,0],
                      [1000,1000,0],[1000,2000,0],[2000,2000,0],[2000,1000,0]],
            "edges":[[7,4],[2,3],[5,6],[0,1],[4,5],[1,2],[7,6],[3,0]],
            "faces":[[[0,1,2,3],[4,5,6,7]],[[7,6,5,4]]],
            "hidden":[4],"soft":[6]}}]),
    );
    let pick = source(&doc);
    assert_eq!(pick.internal_face_edges(&[0]), Some(vec![]));
    assert_eq!(pick.internal_face_edges(&[1, 0, 1]), Some(vec![0, 2, 4, 6]));
    assert_eq!(pick.bounding_edges(&[0, 1]), Some(vec![1, 3, 5, 7]));
    // Incidence is structural. The caller still filters the desired visible state.
    assert_eq!(pick.visible_edge_softness(4), None);
    assert_eq!(pick.visible_edge_softness(6), Some(true));
}

#[test]
fn internal_face_edges_follow_radial_seam_references_across_history_and_reopen() {
    let mut doc = Document::default();
    let created = run(
        &mut doc,
        "apply",
        json!([
            {"op":"radial_profile","as":"ring","origin":[1000,2000,1500],
             "plane":{"normal":[0,3,4],"x_hint":[1,0,0]},"sides":12,"smooth":true,"radius":750},
            {"op":"extrude","target":{"ref":"ring"},"height":500},
            {"op":"read_meshes","targets":[{"ref":"ring"}]}
        ]),
    );
    let handle = &created["results"][2]["instances"][0]["handle"];
    let target = json!({"id":handle["path"][0]});
    let original = doc.export_fm();
    let compact = source(&doc);
    let walls: Vec<_> = (2..14).collect();
    let seams = compact.internal_face_edges(&walls).unwrap();
    assert_eq!(seams, (2..36).step_by(3).collect::<Vec<_>>());
    assert_eq!(compact.internal_face_edges(&[2, 3]), Some(vec![5]));
    assert!(seams
        .iter()
        .all(|&e| compact.visible_edge_softness(e) == Some(true)));
    run(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":target,"expected":handle,
            "edit":{"kind":"style_edges","edges":seams,"style":"restore"}}]),
    );
    let saved = doc.export_fm();
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    assert_eq!(source(&doc).internal_face_edges(&walls), Some(seams));
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
    let mut reopened = Document::from_fm(&saved).unwrap();
    let explicit = source(&reopened);
    let seams = explicit.internal_face_edges(&walls).unwrap();
    assert_eq!(seams, (24..36).collect::<Vec<_>>());
    assert!(seams
        .iter()
        .all(|&e| explicit.visible_edge_softness(e) == Some(false)));
    let refs = run(
        &mut reopened,
        "query",
        json!([{"op":"resolve_elements","target":target,"from":handle,
            "elements":[{"kind":"edge","index":5}]}]),
    );
    let shared = explicit.internal_face_edges(&[2, 3]).unwrap();
    assert_eq!(shared, [25]);
    assert_eq!(refs["results"][0]["matches"][0]["targets"], json!(shared));
    assert_eq!(compact.internal_face_edges(&[2, 3]), Some(vec![5]));
    assert_eq!(reopened.export_fm(), saved);
}
