// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{display::DrawingCache, Access, Document};
use serde_json::{json, Value};

fn apply(d: &mut Document, steps: Value) -> Vec<String> {
    let request =
        json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
    let reply = d.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    reply.events[0].changes.created.clone()
}

fn close(actual: [f64; 3], expected: [f64; 3]) {
    assert!(
        (0..3).all(|i| (actual[i] - expected[i]).abs() < 1e-12),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn face_view_uses_only_outer_vertices_and_follows_the_defined_winding() {
    for reversed in [false, true] {
        let mut d = Document::default();
        let mut rings = [[0, 1, 2, 3], [4, 5, 6, 7]];
        if reversed {
            for ring in &mut rings {
                ring.reverse();
            }
        }
        // The trapezoid's vertex mean differs from its area and bounds centers.
        // Its off-center opening must not contribute to the target.
        apply(
            &mut d,
            json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[4000,0,0],[3000,3000,0],[0,3000,0],
                      [500,500,0],[500,1000,0],[1000,1000,0],[1000,500,0]],
            "faces":[rings]}}]),
        );
        let before = (d.status(), d.export_fm());
        let mut cache = DrawingCache::default();
        let drawing = d.drawing(&mut cache).unwrap();
        let item = &drawing.items[0];
        let definition = &drawing.definitions[item.definition.unwrap()];
        let source = definition.pick_source(&item.world);
        let (center, normal) = source.face_view(0).unwrap();
        close(center, [1.75, 1.5, 0.]);
        close(normal, [0., 0., if reversed { -1. } else { 1. }]);
        assert!(source.face_view(1).is_none());
        assert!(source.face_view(usize::MAX).is_none());
        // A singular basis cannot supply a front direction.
        let mut flat = item.world.clone();
        flat.frame.0[2] = [0.; 3];
        assert!(definition.pick_source(&flat).face_view(0).is_none());
        assert_eq!((d.status(), d.export_fm()), before);
    }
}

fn slope() -> Value {
    json!({"op":"build_mesh","as":"sheet","mesh":{
        "points":[[0,0,0],[2000,0,2000],[2000,2000,2000],[0,2000,0]],
        "faces":[[[0,1,2,3]]]}})
}

#[test]
fn face_view_scaled_mirror_keeps_the_front_side_of_the_shared_definition() {
    let mut d = Document::default();
    let ids = apply(
        &mut d,
        json!([
            slope(),{"op":"make_component","target":{"ref":"sheet"}},
            {"op":"instance","target":{"ref":"sheet"},"origin":[6000,0,0]}
        ]),
    );
    apply(
        &mut d,
        json!([{"op":"scale_exact","target":{"id":ids[1]},"factors":[2,3,4],"anchor":[0,0,0]}]),
    );
    for mirrored in [false, true] {
        if mirrored {
            apply(
                &mut d,
                json!([{"op":"mirror","target":{"id":ids[1]},"axis":"x","at":0}]),
            );
        }
        let mut cache = DrawingCache::default();
        let drawing = d.drawing(&mut cache).unwrap();
        let [first, second] = &drawing.items[..] else {
            panic!("expected two instances")
        };
        assert_eq!(first.definition, second.definition);
        let source = &drawing.definitions[first.definition.unwrap()];
        let (center, normal) = source.pick_source(&first.world).face_view(0).unwrap();
        close(center, [1.; 3]);
        let half = 0.5_f64.sqrt();
        close(normal, [-half, 0., half]);
        let pick = source.pick_source(&second.world);
        let (center, normal) = pick.face_view(0).unwrap();
        let sign = if mirrored { -1. } else { 1. };
        close(center, [8. * sign, 3., 4.]);
        let z = 1. / 5_f64.sqrt();
        close(normal, [-2. * sign * z, 0., z]);
        close(normal, pick.plane(0).unwrap()[1]);
    }
}

#[test]
fn face_view_resolves_the_nested_occurrence_after_reopening() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([
            slope(),{"op":"make_component","target":{"ref":"sheet"}},
            {"op":"place_assembly","as":"frame","name":"Frame","children":[
                {"op":"instance","target":{"ref":"sheet"},"origin":[3000,4000,5000]}]},
            {"op":"rotate","target":{"ref":"frame"},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"ref":"frame"},"delta":[12000,8000,2000]}
        ]),
    );
    let saved = d.export_fm();
    let opened = Document::from_fm(&saved).unwrap();
    let mut cache = DrawingCache::default();
    let drawing = opened.drawing(&mut cache).unwrap();
    let child = drawing.items.iter().find(|item| item.depth == 1).unwrap();
    let source = drawing.definitions[child.definition.unwrap()].pick_source(&child.world);
    let (center, normal) = source.face_view(0).unwrap();
    close(center, [7., 12., 8.]);
    let half = 0.5_f64.sqrt();
    close(normal, [0., -half, half]);
    assert_eq!(opened.export_fm(), saved);
}
