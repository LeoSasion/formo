// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Job, Projects, json, view};
use crate::api::Snapshot;
use crate::viewport::{
    CubeFace, CursorProjection, EdgePick, EraseMode, Pos2, Rect, RenderScene, Vec2, Vec3, Viewport,
};
use serde_json::Value;

fn panel() -> Value {
    json!({"op":"build_mesh","as":"wall","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]],
        "hidden":[3,4],"soft":[1,4]}})
}

fn shown(steps: Value) -> (Projects, Snapshot) {
    let host = Projects::default();
    let mut sheet = host.run(Job::New).unwrap();
    for batch in [
        json!([{"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{"show_hidden_geometry":true}}}]),
        steps,
    ] {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"mm","base":sheet.revision,"steps":batch
        }))
        .unwrap();
        sheet = host
            .run(Job::Command {
                session: sheet.session,
                request,
            })
            .unwrap();
    }
    (host, sheet)
}

fn top(scene: RenderScene) -> Viewport {
    let mut v = Viewport::empty_in(0, Rect::from_min_size(Pos2::ZERO, Vec2::splat(900.)));
    v.set_scene(scene);
    v.camera.look_at(CubeFace::Top);
    v
}

fn at(v: &Viewport, x: f32, y: f32) -> Pos2 {
    let rect = v.last_rect;
    v.camera
        .frame(rect, v.geometry.bounds)
        .screen(rect, Vec3::new(x, y, 0.))
        .unwrap()
}

#[test]
fn hidden_edge_target_restores_hidden_or_soft_only_and_keeps_eraser_picks() {
    let off = top(view(json!([panel()])));
    assert_eq!(off.hidden_edge_target(at(&off, 1., 1.)), None);
    let (_, sheet) = shown(json!([panel()]));
    let v = top(sheet.mesh.unwrap());
    let owner = v.geometry.groups.iter().next().unwrap();
    let cursor = |pointer| CursorProjection {
        frame: v.camera.frame(v.last_rect, v.geometry.bounds),
        rect: v.last_rect,
        pointer,
    };
    let middle = at(&v, 1., 1.);
    assert_eq!(v.hidden_edge_target(middle), Some((owner.clone(), 4)));
    assert!(
        v.geometry
            .visible_local_edge(cursor(middle), EdgePick::LocalEdge)
            .is_none()
    );
    assert_eq!(v.hidden_edge_target(at(&v, 0., 0.)), None); // ambiguous corner
    let soft = at(&v, 2., 1.);
    assert_eq!(v.hidden_edge_target(soft), Some((owner.clone(), 1)));
    assert_eq!(
        v.hidden_edge_target(at(&v, 0., 1.)),
        Some((owner.clone(), 3))
    );
    assert_eq!(v.hidden_edge_target(at(&v, 1., 0.)), None);
    assert_eq!(
        v.geometry.erase_edge(cursor(soft), EraseMode::Restore),
        Some(Ok((owner.clone(), 1)))
    );
}

#[test]
fn hidden_edge_target_checks_coincident_wires_front_faces_and_reference_images() {
    for z in [-250, 0, 250] {
        let (_, sheet) = shown(json!([panel(),
            {"op":"rectangle","origin":[0,0,z],"size":[3000,2100]}]));
        let v = top(sheet.mesh.unwrap());
        assert_eq!(v.hidden_edge_target(at(&v, 1., 1.)).is_some(), z < 0);
    }
    for hidden in [false, true] {
        let (_, sheet) = shown(json!([panel(), {"op":"build_mesh","mesh":{
            "points":[[0,0,0],[2000,2000,0]],"edges":[[0,1]],"faces":[],
            "hidden":if hidden {vec![0]} else {vec![]}
        }}]));
        let v = top(sheet.mesh.unwrap());
        assert_eq!(v.hidden_edge_target(at(&v, 1., 1.)), None);
    }
    let (_, sheet) = shown(json!([panel()]));
    let mut scene = sheet.mesh.unwrap();
    scene.reference_images.push(
        serde_json::from_value(json!({
            "texture":"scan","opacity":1.0,
            "corners":[[0,0,0.25],[3,0,0.25],[3,2,0.25],[0,2,0.25]]
        }))
        .unwrap(),
    );
    let v = top(scene);
    assert_eq!(v.hidden_edge_target(at(&v, 1., 1.)), None);
}

#[test]
fn hidden_edge_target_needs_an_editable_layer_and_the_open_occurrence() {
    for locked in [false, true] {
        let mut wall = panel();
        wall["attributes"] = json!({"edges":[{"edge":4,"layer":"Trim"}]});
        let (_, sheet) = shown(json!([{"op":"define_layer","name":"Trim"},wall,
            {"op":"set_layer_state","name":"Trim","locked":locked,"visible":locked}]));
        let v = top(sheet.mesh.unwrap());
        assert_eq!(v.hidden_edge_target(at(&v, 1., 1.)), None);
    }
    let (host, sheet) = shown(json!([panel(),
        {"op":"make_component","target":{"ref":"wall"}},
        {"op":"instance","target":{"ref":"wall"},"origin":[3000,0,0]}]));
    let id = sheet.objects.as_ref().unwrap()[0].id.clone();
    let closed = top(sheet.mesh.unwrap());
    assert_eq!(closed.hidden_edge_target(at(&closed, 1., 1.)), None);
    let opened = host
        .run(Job::ChangeScope {
            session: sheet.session,
            base: sheet.revision.unwrap(),
            from: vec![],
            to: vec![id.clone()],
        })
        .unwrap();
    let v = top(opened.mesh.unwrap());
    assert_eq!(v.hidden_edge_target(at(&v, 1., 1.)), Some((id, 4)));
    assert_eq!(v.hidden_edge_target(at(&v, 4., 1.)), None);
}
