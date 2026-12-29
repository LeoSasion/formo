// SPDX-License-Identifier: GPL-3.0-or-later
use super::{json, view};
use crate::viewport::*;
use egui::{Event, Modifiers, PointerButton};

// Concurrent DX12 software captures have exited the entire test process
// with 0xc0000005. Hold the lock until the target and its device drop.
static CAPTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn capture_target() -> CaptureTarget {
    let software = std::env::var_os("FORMO_PART_SOFTWARE").is_some();
    let (adapter, device, queue) = crate::viewport::capture::test_device(software);
    let info = adapter.get_info();
    eprintln!(
        "offscreen {:?} {:?} {}",
        info.backend, info.device_type, info.name
    );
    if software {
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
    CaptureTarget::new(device, queue)
}

#[test]
#[ignore = "requires a graphics adapter"]
fn dark_workspace_softens_only_unpainted_sides_and_restores_pixels() {
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let mut v = top(super::matching_paint_scene());
    let mut sample = |side, dark| {
        v.camera.look_at(side);
        target.dark_workspace = dark;
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(&v.capture_source(), [600, 400], [600, 400], false, move |r| {
            tx.send(r).unwrap()
        });
        let pixels = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap().unwrap().rgba;
        [(0.75, 0.25), (0.25, 0.75)].map(|(x, y)| {
            let p = at(&v, x, y).pointer;
            let i = (p.y as usize * 600 + p.x as usize) * 4;
            <[u8; 3]>::try_from(&pixels[i..i + 3]).unwrap()
        })
    };
    let front = sample(CubeFace::Top, false);
    let dark = sample(CubeFace::Top, true);
    assert_eq!(front[0], front[1]);
    assert_eq!(dark[0], [196; 3]);
    assert_eq!(dark[1], front[1]);
    assert_ne!(dark[0], dark[1]);
    assert_eq!(sample(CubeFace::Top, false), front);
    let back = sample(CubeFace::Bottom, false);
    let dark_back = sample(CubeFace::Bottom, true);
    assert_eq!(dark_back[0], back[0]);
    assert_ne!(dark_back[1], back[1]);
    assert!(dark_back[1].iter().all(|&v| (125..=138).contains(&v)));
    assert_eq!(sample(CubeFace::Bottom, false), back);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn group_display_fades_only_outside_faces_and_restores_original_pixels() {
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let mut sample = |fade| {
        let mut scene = panels();
        scene.outside_fade = fade;
        for tri in &mut scene.triangles {
            tri.outside = tri.points.iter().all(|p| p[0] <= 1.);
        }
        let v = top(scene);
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            false,
            move |r| tx.send(r).unwrap(),
        );
        let pixels = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        [0.5, 1.5].map(|x| {
            let p = at(&v, x, 0.5).pointer;
            let i = (p.y as usize * 600 + p.x as usize) * 4;
            pixels[i..i + 3].to_vec()
        })
    };
    let normal = sample(0);
    let half = sample(128);
    let full = sample(255);
    assert_eq!(normal[1], half[1]);
    assert_eq!(normal[1], full[1]);
    assert_ne!(normal[0], half[0]);
    assert_ne!(half[0], full[0]);
    assert_eq!(sample(0), normal);
}

fn panels() -> RenderScene {
    view(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0],[2500,0,0],[2500,1000,0]],
        "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
    }}]))
}

fn top(scene: RenderScene) -> Viewport {
    let mut v = Viewport::empty_in(1, Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 400.)));
    v.set_scene(scene);
    v.camera.look_at(CubeFace::Top);
    v.camera.target = Vec3::new(1., 0.5, 0.);
    v.camera.keep_height(2.);
    v.display.axes = false;
    v.display.grid = false;
    v
}

fn at(v: &Viewport, x: f32, y: f32) -> CursorProjection {
    let rect = v.last_rect;
    let frame = v.camera.frame(rect, v.geometry.bounds);
    CursorProjection {
        rect,
        frame,
        pointer: frame.screen(rect, Vec3::new(x, y, 0.)).unwrap(),
    }
}

fn selected(pick: Option<BoundaryPick>) -> Arc<PartSelection> {
    let Some(BoundaryPick::Selected(part)) = pick else {
        panic!("expected an element, got {pick:?}")
    };
    part
}

#[test]
fn select_click_chain_uses_original_topology_and_stops_at_an_island() {
    let mut v = top(panels());
    let ctx = egui::Context::default();
    let rect = v.last_rect;
    let points = [(0.4, 0.5), (1., 0.5), (1., 1.), (1.5, 0.5)].map(|(x, y)| at(&v, x, y).pointer);
    let mut step = |p: Option<Pos2>,
                    previous: Option<&Arc<PartSelection>>,
                    tool: ViewportTool<'_>,
                    time: f64| {
        let mut events = Vec::new();
        if let Some(pos) = p {
            events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                events.push(Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let ids: Vec<_> = previous.iter().map(|s| s.id.clone()).collect();
        let mut answer = None;
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        answer = Some(v.show_parts(
                            ui,
                            &ids,
                            tool,
                            true,
                            true,
                            &mut None,
                            false,
                            &Default::default(),
                            previous,
                            None,
                            Default::default(),
                        ));
                    });
            },
        );
        answer.unwrap().boundary_pick
    };
    step(None, None, ViewportTool::Select, 0.);
    let a = selected(step(Some(points[0]), None, ViewportTool::Select, 0.1));
    assert_eq!(a.faces, [0]);
    assert!(a.edges.is_empty());
    let b = selected(step(Some(points[0]), Some(&a), ViewportTool::Select, 0.2));
    assert_eq!(b.faces, [0]);
    assert_eq!(b.edges.len(), 4);
    assert!(b.edges.contains(&0));
    let c = selected(step(Some(points[0]), Some(&b), ViewportTool::Select, 0.3));
    assert_eq!(c.faces, [0, 1]);
    assert_eq!(c.edges.len(), 7);
    assert!(c.grip.connected && !c.whole && !c.edges.contains(&1));
    let other = selected(step(Some(points[3]), Some(&c), ViewportTool::Select, 0.4));
    assert_eq!((other.clicks, other.faces.as_slice()), (1, &[1][..]));
    let reset = selected(step(
        Some(points[3]),
        Some(&other),
        ViewportTool::Select,
        1.,
    ));
    assert_eq!(reset.clicks, 1);
    for (i, kind) in [(1, "edge"), (2, "vertex")] {
        let part = selected(step(
            Some(points[i]),
            Some(&a),
            ViewportTool::Select,
            1.1 + i as f64,
        ));
        assert_eq!(part.grip.kind, kind);
        assert!(part.faces.is_empty());
        assert_eq!(part.edges.len(), usize::from(i == 1));
        assert_eq!(part.vertex().is_some(), i == 2);
    }
    assert!(
        matches!(step(Some(points[0]),None,ViewportTool::Move(None),4.),
        Some(BoundaryPick::Linked(_,grip)) if grip.kind=="face")
    );
}

#[test]
fn copy_parts_requires_selected_edges_or_face_rings_to_cover_every_vertex() {
    let v = top(view(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
            [500,250,0],[500,750,0],[1500,750,0],[1500,250,0]],
        "edges":[[1,2]],"faces":[[[0,1,2,3],[4,5,6,7]]]
    }}])));
    let hit = |x, y| v.geometry.part_pick(at(&v, x, y), None, 0., 0.3, 5.);
    let add = |p: &PartSelection, x, y| {
        selected(
            v.geometry
                .combine_parts(Some(p), &p.ids(), hit(x, y), Modifiers::CTRL),
        )
    };
    let edge = selected(hit(2., 0.5));
    assert!(v.can_copy_parts(&edge));
    assert!(!v.can_copy_parts(&selected(hit(2., 1.))));
    let ends = add(&add(&edge, 2., 1.), 2., 0.);
    assert_eq!(ends.counts(), [2, 1, 0]);
    assert!(v.can_copy_parts(&ends));
    assert!(!v.can_copy_parts(&add(&ends, 0.5, 0.75)));
    let face = selected(hit(0.2, 0.5));
    let corners = add(&add(&face, 0., 1.), 0.5, 0.75);
    assert_eq!(corners.counts(), [2, 0, 1]);
    assert!(v.can_copy_parts(&corners));
    let removed = selected(v.geometry.combine_parts(
        Some(&corners),
        &corners.ids(),
        hit(0.2, 0.5),
        Modifiers::CTRL | Modifiers::SHIFT,
    ));
    assert_eq!(removed.counts(), [2, 0, 0]);
    assert!(!v.can_copy_parts(&removed));
}

#[test]
fn copy_parts_coincident_endpoints_must_belong_to_the_selected_original_rows() {
    use formo_api::{
        Element,
        ElementKind::{Edge, Vertex},
    };
    let v = top(view(json!([
        {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0]],"edges":[[0,1]],"faces":[]}},
        {"op":"build_mesh","mesh":{"points":[[1000,0,0],[1000,1000,0],[2000,1000,0]],
                                    "edges":[[0,1],[1,2]],"faces":[]}}
    ])));
    let edge = |x, y| selected(v.geometry.part_pick(at(&v, x, y), None, 0., 0.3, 5.));
    let a = edge(0.5, 0.);
    let b = edge(1.5, 1.);
    assert_ne!(a.id, b.id);
    let row = |kind, index| Element { kind, index };
    let both = |second| {
        v.regroup_parts(formo_core::model::CopiedSelection {
            whole: vec![],
            parts: [
                (a.id.clone(), vec![row(Edge, 0), row(Vertex, 1)]),
                (b.id.clone(), vec![row(Edge, second), row(Vertex, 0)]),
            ]
            .into(),
        })
        .unwrap()
    };
    let wrong = both(1);
    let points: Vec<_> = wrong.parts().map(|p| p.vertices[0]).collect();
    assert_eq!(points[0].1, points[1].1);
    assert_ne!(points[0].0, points[1].0);
    assert!(!v.can_copy_parts(&wrong));
    assert!(v.can_copy_parts(&both(0)));
}

#[test]
fn select_hole_rims_are_part_of_the_face_and_groups_are_not_loose() {
    let v = top(view(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
            [500,250,0],[500,750,0],[1500,750,0],[1500,250,0]],
        "edges":[[1,2]],"faces":[[[0,1,2,3],[4,5,6,7]]]
    }}])));
    let cursor = at(&v, 0.2, 0.5);
    let pick = |prev| selected(v.geometry.part_pick(cursor, prev, 0.1, 0.3, 5.));
    let face = pick(None);
    let rims = pick(Some(&face));
    assert_eq!(rims.edges.len(), 8);
    assert_eq!(rims.faces, [0]);
    assert!(pick(Some(&rims)).whole);
    let v = top(view(json!([{"op":"rectangle","as":"a","size":[2000,1000]},
        {"op":"make_component","target":{"ref":"a"}}])));
    let cursor = at(&v, 0.2, 0.5);
    assert!(v.geometry.part_pick(cursor, None, 0., 0.3, 5.).is_none());
    assert!(v.geometry.pick(cursor.ray()).is_some());
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn native_scene_fog_and_shadow_change_pixels_and_restore_the_canvas() {
    use crate::app::appearance::PaneAppearance;
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let mut v = top(view(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
                  [900,350,400],[1100,350,400],[1100,650,400],[900,650,400]],
        "faces":[[[0,1,2,3]],[[4,5,6,7]]]
    }}])));
    let mut capture = |style: formo_api::SceneStyle, transparent: bool| {
        v.set_pane_appearance(Some(&PaneAppearance::from_style(style, None, 0., 2026)));
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            transparent,
            move |r| tx.send(r).unwrap(),
        );
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba
    };
    let mut style = formo_api::SceneStyle {
        edges: false,
        ground_grid: false,
        ..Default::default()
    };
    let clear = capture(style, false);
    style.shadow.enabled = true;
    style.shadow.hour = 9;
    style.shadow.darkness = 0.2;
    let morning = capture(style, false);
    style.shadow.hour = 15;
    let afternoon = capture(style, false);
    let darker = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a[0].saturating_sub(b[0]) > 30)
            .count()
    };
    assert!(darker(&clear, &morning) > 200 && darker(&clear, &afternoon) > 200);
    assert!(darker(&morning, &afternoon) > 200 && darker(&afternoon, &morning) > 200);
    style.shadow.hour = 0;
    assert!(clear == capture(style, false));
    style.fog.enabled = true;
    style.fog.color = [1., 0., 0.];
    style.fog.distance = 0.;
    style.fog.thickness = 0.01;
    let fog = capture(style, false);
    let red = fog
        .chunks_exact(4)
        .filter(|p| p[0] > 230 && p[1] < 16 && p[2] < 16)
        .count();
    assert!(red > 230000, "fogged pixels {red}");
    let transparent = capture(style, true);
    assert_eq!(transparent[3], 0);
    let surface = transparent
        .chunks_exact(4)
        .filter(|p| p[0] > 230 && p[1] < 16 && p[2] < 16 && p[3] > 240)
        .count();
    assert!((79000..81000).contains(&surface), "solid pixels {surface}");
    style.fog.enabled = false;
    assert!(clear == capture(style, false));
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn native_textures_draw_both_sides_and_replace_cached_pixels() {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let host = Projects::default();
    let mut doc = host.run(Job::New).unwrap();
    let mut apply = |steps: serde_json::Value| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","unit":"m","base":doc.revision,"steps":steps}),
        )
        .unwrap();
        doc = host
            .run(Job::Command {
                session: doc.session.clone(),
                request,
            })
            .unwrap();
        doc.mesh.take().unwrap()
    };
    apply(json!([
        {"op":"define_material","name":"A","rgb":[62,62,62]},
        {"op":"define_material","name":"B","rgb":[62,62,62]},
        {"op":"build_mesh","mesh":{"points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],"faces":[[[0,1,2,3]]]},
          "attributes":{"faces":[{"face":0,"material":"A","back_material":"B"}]}}
    ]));
    let texture = |name: &str, rgba: &str| json!([{"op":"set_material_texture","name":name,"image":{"pixels":[2,1],"metres":[2.,1.],"rgba":rgba}}]);
    apply(texture("A", "/wAA/wAA//8="));
    let original = apply(texture("B", "AP8A/wD/AP8="));
    let mut render = |scene: RenderScene, face: CubeFace| {
        let mut v = top(scene);
        v.camera.look_at(face);
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        [0.5, 1.5].map(|x| {
            let p = at(&v, x, 0.5).pointer;
            let index = (p.y as usize * 600 + p.x as usize) * 4;
            <[u8; 4]>::try_from(&image[index..index + 4]).unwrap()
        })
    };
    let [red, blue] = render(original, CubeFace::Top);
    assert!(
        red[0] > red[2] + 50 && blue[2] > blue[0] + 50,
        "{red:?} {blue:?}"
    );
    let changed = apply(texture("A", "AAD//wAA//8="));
    let [left, _] = render(changed, CubeFace::Top);
    assert!(left[2] > left[0] + 50, "{left:?}");
    let back = apply(texture("A", "/wAA/wAA//8="));
    let [green, _] = render(back, CubeFace::Bottom);
    assert!(
        green[1] > green[2] + 50 && green[1] > green[0] + 50,
        "{green:?}"
    );
    // Both texture draws obey the layer, then recover the original pixels.
    let opacity = |alpha: f64| json!([
        {"op":"set_layer_face_opacity","name":"Layer 0","opacity":alpha}
    ]);
    let faded = apply(opacity(0.4));
    let faded_back = apply(texture("A", "/wAA/wAA//8="));
    for pixel in render(faded, CubeFace::Top).into_iter().chain(render(faded_back, CubeFace::Bottom)) {
        assert!(pixel[3].abs_diff(102) <= 2, "{pixel:?}");
    }
    assert_eq!(render(apply(opacity(1.)), CubeFace::Bottom)[0], green);
    // A half-tile shift swaps the colours without changing the palette.
    let id = &doc.objects.as_ref().unwrap()[0].id;
    let request=serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","base":doc.revision,
        "steps":[{"op":"edit_topology","target":{"id":id},"edit":{"kind":"position_texture","material":"A","face":0,"back":false,
        "uvw":[0.5,0.,0.,0.5,0.,1.,0.,0.]}}]})).unwrap();
    let moved = host
        .run(Job::Command {
            session: doc.session,
            request,
        })
        .unwrap()
        .mesh
        .unwrap();
    let [blue, red] = render(moved, CubeFace::Top);
    assert!(
        red[0] > red[2] + 50 && blue[2] > blue[0] + 50,
        "{red:?} {blue:?}"
    );
}

fn layer_opacity_scene(face: f64, owner: f64, by_layer: bool, paint_back: bool) -> RenderScene {
    use crate::native::{Job, Projects};
    let host = Projects::default();
    let mut doc = host.run(Job::New).unwrap();
    let mut attrs = json!({"face":0,"layer":"Panel","material":"Red"});
    if paint_back {
        attrs["back_material"] = json!("Blue");
    }
    for steps in [
        json!([
            {"op":"define_layer","name":"Panel"},
            {"op":"define_layer","name":"Frame"},
            {"op":"define_material","name":"Red","rgb":[210,20,10]},
            {"op":"define_material","name":"Blue","rgb":[20,40,205]},
            {"op":"build_mesh","as":"leaf","mesh":{
                "points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],"faces":[[[0,1,2,3]]]},
                "attributes":{"faces":[attrs]}},
            {"op":"assign_layer","target":{"ref":"leaf"},"layer":"Frame"}
        ]),
        json!([{"op":"set_layer_color","name":"Panel","rgba":[24,65,192,102]}]),
        json!([
            {"op":"set_layer_face_opacity","name":"Panel","opacity":face},
            {"op":"set_layer_face_opacity","name":"Frame","opacity":owner}
        ]),
        json!([{"op":"edit_scene","edit":{"kind":"modeling_aids",
            "aids":{"color_by_layer":by_layer}}}]),
    ] {
        let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
            "base":doc.revision,"steps":steps}))
        .unwrap();
        doc = host
            .run(Job::Command {
                session: doc.session,
                request,
            })
            .unwrap();
    }
    doc.mesh.unwrap()
}

#[test]
fn layer_opacity_keeps_precise_paint_and_limits_both_sides_without_stacking() {
    let (swatch, rgba) =
        super::super::face_opacity(([76, 128, 178, 255], Some([0.3, 0.5, 0.7, 0.25])), 0.5);
    assert_eq!(swatch, [76, 128, 178, 64]);
    assert_eq!(rgba, Some([0.3, 0.5, 0.7, 0.25]));
}

#[test]
fn layer_opacity_resolves_owner_override_and_colour_without_changing_picks() {
    for (face, owner, by_layer, expected) in [
        (1., 0.5, false, 0.5),
        (0.75, 0.5, false, 0.75),
        (0.75, 0.5, true, 0.4),
        (0.3337, 0.5, true, 0.3337),
        (1., 0.1, true, 0.1),
    ] {
        let scene = layer_opacity_scene(face, owner, by_layer, true);
        assert_eq!(scene.triangles.len(), 2);
        for t in &scene.triangles {
            assert_eq!(t.color[3], (expected * 255.0_f64).round_ties_even() as u8);
            let a = matte_color(t.color, t.material_rgba, 1.).1;
            assert!((a - expected as f32).abs() < 1e-6, "{face} {owner} {a}");
            if by_layer {
                assert_eq!(t.color[..3], [24, 65, 192]);
                assert!(matches!(t.back, Some(BackMaterial::Shared(true))));
            } else {
                let Some(BackMaterial::Paint {
                    color,
                    material_rgba,
                    ..
                }) = &t.back
                else {
                    panic!("lost the painted back")
                };
                assert_eq!(color[..3], [20, 40, 205]);
                assert_eq!(matte_color(*color, *material_rgba, 1.).1, a);
            }
        }
        let v = top(scene);
        let pick = selected(v.geometry.part_pick(at(&v, 0.35, 0.4), None, 0., 0.3, 5.));
        assert_eq!(pick.faces, [0]);
    }
}

#[test]
fn layer_opacity_preserves_fractional_palette_at_shadow_threshold() {
    use crate::native::{Job, Projects};
    let host = Projects::default();
    let mut doc = host.run(Job::New).unwrap();
    for steps in [
        json!([{"op":"rectangle","size":[2,1]},
            {"op":"set_layer_color","name":"Layer 0","rgba":[10,20,30,102]}]),
        json!([{"op":"edit_scene","edit":{"kind":"modeling_aids",
            "aids":{"color_by_layer":true}}}]),
    ] {
        let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
            "base":doc.revision,"steps":steps}))
        .unwrap();
        doc = host
            .run(Job::Command {
                session: doc.session,
                request,
            })
            .unwrap();
    }
    let bytes = host
        .save(&doc.session, doc.revision.as_deref().unwrap(), None)
        .unwrap();
    let fm: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let color = fm["scene"]["layers"][0]["color"].to_string();
    assert!(color.starts_with('['));
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(text.matches(&color).count(), 1);
    let bytes = text.replace(&color, "[0.1,0.2,0.3,0.7]").into_bytes();
    let opened = host
        .run(Job::Open {
            name: "Palette.fm".into(),
            bytes,
        })
        .unwrap();
    let mesh = opened.mesh.unwrap();
    assert!(mesh.modeling_aids.color_by_layer);
    let t = &mesh.triangles[0];
    assert_eq!(matte_color(t.color, t.material_rgba, 1.).1, 0.7);
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn layer_opacity_shadow_starts_at_seventy_percent() {
    use crate::app::appearance::PaneAppearance;
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    // The floor keeps its own layer. Only the suspended panel varies.
    let mut darkened = |opacity| {
        let mut v = top(view(json!([
            {"op":"define_layer","name":"Glass"},
            {"op":"set_layer_face_opacity","name":"Glass","opacity":opacity},
            {"op":"build_mesh","mesh":{
                "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
                          [900,350,400],[1100,350,400],[1100,650,400],[900,650,400]],
                "faces":[[[0,1,2,3]],[[4,5,6,7]]]},
                "attributes":{"faces":[{"face":1,"layer":"Glass"}]}}
        ])));
        let mut render = |enabled| {
            let mut style = formo_api::SceneStyle {
                edges: false,
                ground_grid: false,
                ..Default::default()
            };
            style.shadow.enabled = enabled;
            style.shadow.hour = 9;
            style.shadow.darkness = 0.2;
            v.set_pane_appearance(Some(&PaneAppearance::from_style(style, None, 0., 2026)));
            let (tx, rx) = std::sync::mpsc::channel();
            target.render(
                &v.capture_source(),
                [600, 400],
                [600, 400],
                false,
                move |r| tx.send(r).unwrap(),
            );
            rx.recv_timeout(std::time::Duration::from_secs(20))
                .unwrap()
                .unwrap()
                .rgba
        };
        let plain = render(false);
        let shaded = render(true);
        let n = plain
            .chunks_exact(4)
            .zip(shaded.chunks_exact(4))
            .filter(|(a, b)| a[0].saturating_sub(b[0]) > 30)
            .count();
        eprintln!("layer opacity {opacity} shadow pixels {n}");
        n
    };
    let solid = darkened(1.);
    assert!(solid > 200);
    assert_eq!(darkened(0.7), solid);
    assert_eq!(darkened(0.6), 0);
    assert_eq!(darkened(0.6999), 0);
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn layer_opacity_pixels_cover_style_back_painted_back_and_opaque_mode() {
    use crate::app::appearance::PaneAppearance;
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let mut sample = |opacity, paint_back, side, transparent| {
        let mut v = top(layer_opacity_scene(opacity, 1., false, paint_back));
        let style = formo_api::SceneStyle {
            material_transparency: transparent,
            ..Default::default()
        };
        v.set_pane_appearance(Some(&PaneAppearance::from_style(style, None, 0., 2026)));
        v.camera.look_at(side);
        let p = at(&v, 0.6, 0.4).pointer;
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap();
        let start = (p.y as usize * 600 + p.x as usize) * 4;
        <[u8; 4]>::try_from(&image.rgba[start..start + 4]).unwrap()
    };
    for (back, side) in [
        (false, CubeFace::Top),
        (false, CubeFace::Bottom),
        (true, CubeFace::Bottom),
    ] {
        let opaque = sample(1., back, side, true);
        let faded = sample(0.4, back, side, true);
        assert_eq!(opaque[3], 255, "{opaque:?}");
        assert!(faded[3].abs_diff(102) <= 2, "{faded:?} vs {opaque:?}");
        assert_eq!(sample(0.4, back, side, false), opaque);
    }
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn native_aids_layer_colors_and_hidden_ink_are_reversible_in_pixels() {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let host = Projects::default();
    let mut doc = host.run(Job::New).unwrap();
    let mut scene = |steps: serde_json::Value| {
        let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
            "base":doc.revision,"steps":steps}))
        .unwrap();
        doc = host
            .run(Job::Command {
                session: doc.session.clone(),
                request,
            })
            .unwrap();
        doc.mesh.take().unwrap()
    };
    let original = scene(json!([
        {"op":"define_layer","name":"Roof"},
        {"op":"define_layer","name":"Facade"},
        {"op":"define_material","name":"Red","rgb":[255,0,0]},
        {"op":"build_mesh","mesh":{"points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]],
            "soft":[4],"hidden":[3]},"attributes":{"faces":[
                {"face":0,"material":"Red","layer":"Roof"},{"face":1,"back_material":"Red","layer":"Facade"}]}}
    ]));
    let mut capture = |scene| {
        let v = top(scene);
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba
    };
    let first = capture(original);
    let mut view = |layer, hidden| {
        scene(json!([{"op":"edit_scene","edit":{"kind":"modeling_aids",
        "aids":{"color_by_layer":layer,"show_hidden_geometry":hidden}}}]))
    };
    let colored = view(true, false);
    assert_eq!(colored.triangles[0].color, [92, 153, 214, 255]);
    assert_eq!(colored.triangles[1].color, [87, 189, 184, 255]);
    assert!(
        colored
            .triangles
            .iter()
            .all(|t| matches!(t.back, Some(BackMaterial::Shared(true))) && t.texture.is_none())
    );
    let blue = capture(colored);
    let changed = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
    };
    assert!(changed(&first, &blue) > 10000);
    let outlined = view(true, true);
    assert_eq!(
        outlined
            .edges
            .iter()
            .filter(|e| e.decorative && e.object.is_none())
            .count(),
        2
    );
    let lines = capture(outlined);
    assert!(changed(&blue, &lines) > 100);
    assert_eq!(changed(&first, &capture(view(false, false))), 0);
}

#[test]
fn crossing_window_ignores_clipped_outlines_and_generated_triangle_corners() {
    use crate::native::{Job, Projects};
    let host = Projects::default();
    let mut current = host.run(Job::New).unwrap();
    for step in [
        json!({"op":"rectangle","size":[2,1]}),
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[1,0,0],"normal":[1,0,0]}}}),
    ] {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","unit":"m","base":current.revision,"steps":[step]}),
        )
        .unwrap();
        current = host.run(Job::Command { session: current.session, request }).unwrap();
    }
    let v = top(current.mesh.unwrap());
    let g = &v.geometry;
    assert_eq!(g.face_outlines.len(), 1);
    let cursor = at(&v, 0., 0.5);
    let window = |x| {
        let area = Rect::from_center_size(at(&v, x, 0.5).pointer, Vec2::splat(20.));
        let owners = g.box_select(cursor.frame, cursor.rect, area, true);
        let parts = g.box_parts(cursor.frame, cursor.rect, area, true, &owners, false);
        (owners, parts)
    };
    // The cut intersects the rendering diagonal at (1, 0.5), and the
    // original edge at x=2 lies entirely on the discarded side.
    for x in [1., 2.] {
        let (owners, parts) = window(x);
        assert!(owners.is_empty() && parts.is_none(), "x={x}");
    }
    let (owners, parts) = window(0.);
    let part = selected(parts);
    assert_eq!(owners, part.ids());
    assert_eq!(part.counts(), [0, 1, 1]);
}

#[cfg(windows)]
#[test]
#[ignore = "offscreen DX12 software adapter"]
fn photo_and_section_survive_resizing_and_single_pass_captures_on_warp() {
    check_photo_and_section(true);
}

#[cfg(windows)]
#[test]
#[ignore = "offscreen wgpu adapter"]
fn photo_and_section_survive_resizing_and_single_pass_captures() {
    check_photo_and_section(false);
}

#[cfg(windows)]
fn check_photo_and_section(software: bool) {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let (adapter, device, queue) = crate::viewport::capture::test_device(software);
    let info = adapter.get_info();
    eprintln!(
        "offscreen {:?} {:?} {}",
        info.backend, info.device_type, info.name
    );
    if software {
        assert_eq!(info.backend, wgpu::Backend::Dx12);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
    let mut target = CaptureTarget::for_window(device, queue, &info);
    let host = Projects::default();
    let mut doc = host.run(Job::New).unwrap();
    let mut plain = None;
    for step in [
        json!({"op":"box","size":[2,1,1]}),
        json!({"op":"edit_section","edit":{"kind":"place","plane":{
            "origin":[0,0,0.5],"normal":[0,0,1]}}}),
        json!({"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{
            "show_section_planes":false,"section_cut_width":4.5,"section_cut":[1.,0.,0.]}}}),
    ] {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"m","base":doc.revision,"steps":[step]
        }))
        .unwrap();
        doc = host
            .run(Job::Command {
                session: doc.session,
                request,
            })
            .unwrap();
        if plain.is_none() {
            plain = Some(top(doc.mesh.take().unwrap()).capture_source());
        }
    }
    let cut = top(doc.mesh.unwrap()).capture_source();
    let ctx = egui::Context::default();
    let image = egui::ColorImage::filled([4, 3], egui::Color32::BLUE);
    let mut photo = PhotoBackdrop {
        texture: ctx.load_texture("fixture", image.clone(), Default::default()),
        image: std::sync::Arc::new(image),
        aspect: 4. / 3.,
        front: false,
        opacity: 1.,
        show_model: true,
    };
    let both = cut.clone().with_photo(photo.clone());
    photo.show_model = false;
    let photo_only = cut.clone().with_photo(photo);
    let mut pixels = |source: &CaptureSource, size| {
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(source, size, size, true, move |r| tx.send(r).unwrap());
        let rgba = rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
            .unwrap()
            .rgba;
        let mut red = 0;
        let mut blue = 0;
        for c in rgba.chunks_exact(4).filter(|c| c[3] > 180) {
            red += usize::from(c[0] > 180 && c[1] < 100 && c[2] < 100);
            blue += usize::from(c[2] > 180 && c[0] < 100 && c[1] < 100);
        }
        (red, blue)
    };
    // Keep one target alive across all passes. A stale screen-size uniform
    // shrinks the full-frame photograph or shifts the section out of view.
    // Warm the geometry cache before an overlay first needs the private device.
    assert_eq!(pixels(plain.as_ref().unwrap(), [200, 150]), (0, 0));
    let mixed = pixels(&both, [640, 480]);
    assert!(mixed.0 > 1000 && mixed.1 > 30_000, "{mixed:?}");
    let background = pixels(&photo_only, [160, 120]);
    assert!(background.0 == 0 && background.1 > 18_900, "{background:?}");
    let foreground = pixels(&cut, [320, 240]);
    assert!(foreground.0 > 500 && foreground.1 == 0, "{foreground:?}");
    let restored = pixels(&both, [640, 480]);
    eprintln!("capture red/blue {mixed:?}, photo {background:?}, section {foreground:?}, restored {restored:?}");
    assert_eq!(restored, mixed);
}

#[cfg(windows)]
#[test]
#[ignore = "offscreen DX12 software adapter"]
fn section_thumbnail_preserves_the_main_overlay_on_warp() {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let (adapter, device, queue) = crate::viewport::capture::test_device(true);
    let info = adapter.get_info();
    eprintln!("offscreen {:?} {:?} {}", info.backend, info.device_type, info.name);
    assert_eq!(info.backend, wgpu::Backend::Dx12);
    assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    let mut main = CaptureTarget::new(device.clone(), queue.clone());
    let host = Projects::default();
    let mut current = host.run(Job::New).unwrap();
    let mut apply = |step: serde_json::Value| {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"m","base":current.revision,"steps":[step]
        })).unwrap();
        current = host.run(Job::Command { session: current.session.clone(), request }).unwrap();
        current.mesh.take().unwrap()
    };
    apply(json!({"op":"box","size":[2,1,1]}));
    apply(json!({"op":"edit_section","edit":{"kind":"place","plane":{
        "origin":[0,0,0.5],"normal":[0,0,1]}}}));
    let v = top(apply(json!({"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{
        "show_section_planes":false,"section_cut_width":4.5,"section_cut":[1.,0.,0.]}}})));
    let render = |target: &mut CaptureTarget, size| {
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(&v.capture_source(), size, size, true, move |r| tx.send(r).unwrap());
        let image = rx.recv_timeout(std::time::Duration::from_secs(30))
            .unwrap().unwrap().rgba;
        image.chunks_exact(4).filter(|c| c[0] > 180 && c[1] < 100 && c[2] < 100).count()
    };
    let before = render(&mut main, [600, 400]);
    assert!(before > 1000);
    let mut thumbnail = CaptureTarget::for_window(device, queue, &info);
    let small = render(&mut thumbnail, [180, 120]);
    assert!(small > 100);
    let during = render(&mut main, [600, 400]);
    drop(thumbnail);
    let after = render(&mut main, [600, 400]);
    eprintln!("WARP overlay pixels before {before}, thumbnail {small}, live {during}, after {after}");
    assert_eq!([during, after], [before; 2]);
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn layer_pen_by_layer_cut_changes_only_the_section_stroke() {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let host = Projects::default();
    let mut current = host.run(Job::New).unwrap();
    let mut apply = |step: serde_json::Value| {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"m","base":current.revision,"steps":[step]
        })).unwrap();
        current = host.run(Job::Command { session: current.session.clone(), request }).unwrap();
        current.mesh.take().unwrap()
    };
    let mut pixels = |scene| {
        let v = top(scene);
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(), [600, 400], [600, 400], true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap().unwrap().rgba;
        // A red section stroke, with plane, grid and axes hidden. Count
        // actual captured pixels instead of inferring width from the scene.
        let red = image.chunks_exact(4).filter(|c| c[0] > 180 && c[1] < 100 && c[2] < 100).count();
        (image, red)
    };
    let pen = |kind, mm| json!({"op":"set_layer_pen","name":"Layer 0","pen":kind,"mm":mm});
    let style = |enabled| json!({"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{
        "show_section_planes":false,"show_section_fill":enabled,"show_section_cuts":true,
        "section_cut_width":2.5,"section_cut":[1.,0.,0.]}}});
    let fill = |pattern| json!({"op":"edit_section","edit":{"kind":"fill","id":1,"pattern":pattern}});
    let (ordinary, _) = pixels(apply(json!({"op":"box","size":[2,1,1]})));
    assert!(ordinary == pixels(apply(pen("normal", 2.1))).0);
    apply(json!({"op":"edit_section","edit":{"kind":"place","plane":{
        "origin":[0,0,0.5],"normal":[0,0,1]}}}));
    apply(style(true));
    let (base_image, base) = pixels(apply(fill("layers")));
    assert!(base > 500, "missing section stroke {base}");
    let (_, thin) = pixels(apply(pen("cut", 0.18)));
    let (_, thick) = pixels(apply(pen("cut", 0.70)));
    let (wide_image, wide) = pixels(apply(pen("cut", 5.0)));
    eprintln!("layer pen capture pixels {thin} {base} {thick} {wide}");
    assert!(thin > 0 && thin < base && base < thick && thick < wide);
    assert!(wide_image == pixels(apply(pen("normal", 0.115))).0);
    assert_eq!(pixels(apply(style(false))).1, base);
    assert!(wide_image == pixels(apply(style(true))).0);
    assert_eq!(pixels(apply(fill("solid"))).1, base);
    assert!(wide_image == pixels(apply(fill("layers"))).0);
    assert!(base_image == pixels(apply(pen("cut", 0.5))).0);
}

#[test]
fn native_section_master_switch_preserves_cut_ink_local_color_and_model_hits() {
    use crate::native::{Job, Projects};
    let host = Projects::default();
    let mut current = host.run(Job::New).unwrap();
    let mut apply = |step: serde_json::Value| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","unit":"m","base":current.revision,"steps":[step]}),
        )
        .unwrap();
        current = host
            .run(Job::Command {
                session: current.session.clone(),
                request,
            })
            .unwrap();
        current.mesh.take().unwrap()
    };
    apply(json!({"op":"box","size":[2,1,1]}));
    apply(
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[0,0,0.5],"normal":[0,0,1]}}}),
    );
    let settings = |shown: bool| json!({"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{"show_section_fill":shown,"section_fill_color":[0.25,0.5,0.75]}}});
    let color = |s: &RenderScene| {
        s.triangles
            .iter()
            .find(|t| t.section_fill != 0)
            .unwrap()
            .material_rgba
            .unwrap()
    };
    let inherited = apply(settings(true));
    assert_eq!(color(&inherited), [0.25, 0.5, 0.75, 1.]);
    let ink = inherited.cut_ink.clone();
    assert!(!ink.is_empty());
    let custom = apply(
        json!({"op":"edit_section","edit":{"kind":"appearance","id":1,"color":[255,0,0],"spacing":0.12}}),
    );
    assert_eq!(color(&custom), [1., 0., 0., 1.]);
    let open = apply(settings(false));
    assert_eq!(open.cut_ink, ink);
    assert!(
        open.triangles
            .iter()
            .all(|t| t.section_fill == 0 && t.points.iter().all(|p| p[2] <= 0.5))
    );
    let v = top(open);
    assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_some());
    let restored = apply(settings(true));
    assert_eq!(color(&restored), [1., 0., 0., 1.]);
    let v = top(restored);
    assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_none());
    let reset = apply(json!({"op":"edit_section","edit":{"kind":"appearance","id":1}}));
    assert_eq!(color(&reset), [0.25, 0.5, 0.75, 1.]);
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn native_section_caps_render_with_distinct_fills_and_do_not_become_faces() {
    use crate::native::{Job, Projects};
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let host = Projects::default();
    let mut scene = host.run(Job::New).unwrap();
    let mut apply = |step: serde_json::Value| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","unit":"m","base":scene.revision,"steps":[step]}),
        )
        .unwrap();
        scene = host
            .run(Job::Command {
                session: scene.session.clone(),
                request,
            })
            .unwrap();
        scene.mesh.take().unwrap()
    };
    apply(json!({"op":"box","size":[2,1,1]}));
    apply(
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[0,0,0.5],"normal":[0,0,1]}}}),
    );
    let mut frames = Vec::new();
    for pattern in ["solid", "cross", "hatch", "layers", "none"] {
        let v = top(apply(
            json!({"op":"edit_section","edit":{"kind":"fill","id":1,"pattern":pattern}}),
        ));
        assert_eq!(
            v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_some(),
            pattern == "none"
        );
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        let region: Vec<_> = (180..220)
            .flat_map(|y| {
                image[(y * 600 + 170) * 4..(y * 600 + 230) * 4]
                    .iter()
                    .copied()
            })
            .collect();
        assert!(
            !frames.contains(&region),
            "indistinguishable pattern {pattern}"
        );
        frames.push(region);
    }
    apply(json!({"op":"edit_section","edit":{"kind":"fill","id":1,"pattern":"layers"}}));
    let mut whole_cuts = Vec::new();
    for pattern in [
        "solid",
        "diagonal",
        "double_diagonal",
        "dashed_diagonal",
        "crosshatch",
        "grid",
        "dots",
        "plus",
        "steel",
        "aluminium",
        "bronze",
        "lead",
        "glass",
        "plastic",
        "mesh",
        "fire_brick",
        "tile",
        "rigid_insulation",
        "parquet",
        "hexagon",
        "crops",
        "water",
        "earth",
        "clay",
        "waterproofing",
        "plywood",
        "clt",
        "concrete",
        "reinforced",
        "lean_concrete",
        "sand",
        "fill",
        "gravel",
        "rammed_earth",
        "plaster",
        "asphalt",
        "stone",
        "rock",
        "rubble",
        "cobblestone",
        "osb",
        "shrubs",
        "grass",
        "wetland",
        "wood_boards",
        "wood_grain",
        "wood_open",
        "wood_flame",
        "acoustic",
        "tactile",
        "canopy",
        "wood_end",
        "chequer_plate",
        "roof_tile",
        "wood",
        "wood_diagonal",
        "herringbone",
        "wood_herringbone",
        "insulation",
        "insulation_zigzag",
        "wood_cross",
        "ashlar",
        "brick",
        "pat",
        "from_section",
    ] {
        let mut hatch = json!({"pattern":pattern});
        if pattern == "stone" {
            hatch["offset_mm"] = json!([1500, 1200]);
        }
        let scene = if pattern == "pat" {
            apply(json!({"op":"import_pat","text":"*Rows\n0,0,0,0,2"}));
            let scene = apply(json!({"op":"set_layer_pat","name":"Layer 0","pat":"Rows",
                "hatch":{"pattern":"pat","ink":[0.,0.,0.],"ground":[1.,1.,1.]}}));
            assert!(!scene.pat_ink.is_empty());
            scene
        } else {
            apply(json!({"op":"set_layer_hatch","name":"Layer 0","hatch":hatch}))
        };
        let v = top(scene);
        assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        let region: Vec<_> = (180..220)
            .flat_map(|y| {
                image[(y * 600 + 170) * 4..(y * 600 + 230) * 4]
                    .iter()
                    .copied()
            })
            .collect();
        // The existing small region is centred at (0.5, 0.5). A cross
        // spanning the 2 × 1 m cut meets at (1, 0.5), outside that crop.
        let whole: Vec<_> = (108..292)
            .flat_map(|y| {
                image[(y * 600 + 108) * 4..(y * 600 + 492) * 4]
                    .iter()
                    .copied()
            })
            .collect();
        assert!(
            !whole_cuts.contains(&whole),
            "indistinguishable whole cut {pattern}"
        );
        whole_cuts.push(whole);
        let ink = |x, y| {
            let p = at(&v, x, y).pointer;
            let (i, j) = (p.x as usize, p.y as usize);
            (j - 1..=j + 1).any(|row| {
                (i - 1..=i + 1).any(|col| {
                    let offset = ((row - 108) * 384 + col - 108) * 4;
                    whole_cuts[0][offset..offset + 3]
                        != whole_cuts.last().unwrap()[offset..offset + 3]
                        && image[(row * 600 + col) * 4] < 160
                })
            })
        };
        if pattern == "stone" {
            // Qt _rand corners (-8,-5), (-5,-4), (-2,-3) and (1,-2).
            for (x, y) in [
                (0.280327, 0.470434),
                (0.777618, 0.572640),
                (1.221490, 0.768055),
                (1.652869, 0.896345),
            ] {
                assert!(ink(x, y), "missing stone corner {x},{y}");
            }
        }
        if pattern == "wood_cross" {
            for (x, y) in [
                (1., 0.5),
                (0.5, 0.25),
                (0.5, 0.75),
                (1.5, 0.25),
                (1.5, 0.75),
            ] {
                assert!(ink(x, y), "missing cross at {x},{y}");
            }
            assert!(!ink(0.5, 0.5), "keep the space between the diagonals clear");
        }
        if pattern == "pat" {
            assert!(ink(0.5, 0.5) && ink(0.8, 0.7));
            assert!(!ink(0.5, 0.55) && !ink(0.8, 0.75));
        }
        if pattern == "ashlar" {
            assert!(ink(0.8, 0.5) && ink(1.6, 0.5));
            assert!(!ink(0.4, 0.5) && !ink(1.2, 0.5));
        }
        if pattern == "from_section" {
            assert_eq!(region, frames[3]);
        }
        if pattern == "solid" {
            assert_eq!(region, frames[0]);
        }
    }
    apply(json!({"op":"set_layer_color","name":"Layer 0","rgba":[255,0,0,255]}));
    for (ink, ground) in [
        (json!("layer"), json!([0., 0., 1.])),
        (json!([1., 0., 0.]), json!([0., 0., 1.])),
    ] {
        let scene = apply(
            json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"brick","ink":ink,"ground":ground}}),
        );
        let face = scene
            .triangles
            .iter()
            .find(|t| t.section_fill != 0)
            .unwrap();
        assert_eq!(face.color, [0, 0, 255, 255]);
        assert_eq!(
            face.material_rgba.unwrap()[0],
            if ink == "layer" { 0.7 } else { 1. }
        );
        let v = top(scene);
        assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        let mut lines = 0;
        let mut paper = 0;
        for y in 180..220 {
            for p in image[(y * 600 + 170) * 4..(y * 600 + 230) * 4].chunks_exact(4) {
                if p[0] > p[2] && p[0] > 100 {
                    lines += 1;
                }
                if p[2] > 245 && p[0] < 5 {
                    paper += 1;
                }
            }
        }
        assert!(lines > 30 && paper > 1000, "ink {lines}, ground {paper}");
    }
    // A wide joint separates the two outlines even at this preview scale.
    for pattern in [
        "brick",
        "brick_auto",
        "brick_bond",
        "brick_one_half",
        "brick_cross",
        "brick_flemish",
        "brick_dutch",
        "brick_honeycomb",
        "block",
        "aac_block",
        "hollow_brick",
        "perforated_block",
        "concrete_brick",
    ] {
        for angle in [0., 25.] {
            let mut samples = Vec::new();
            for (style, mortar) in [
                ("none", true),
                ("single", true),
                ("double", false),
                ("double", true),
            ] {
                let scene = apply(json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
                    "pattern":pattern,"angle":angle,"brick_mm":[200.,110.,80.,30.,40.],"ink":[1.,0.,0.],"ground":[0.,0.,1.],"joints":style,"mortar":mortar
                }}));
                let v = top(scene);
                assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_none());
                let (tx, rx) = std::sync::mpsc::channel();
                target.render(
                    &v.capture_source(),
                    [600, 400],
                    [600, 400],
                    true,
                    move |r| tx.send(r).unwrap(),
                );
                let pixels = rx
                    .recv_timeout(std::time::Duration::from_secs(20))
                    .unwrap()
                    .unwrap()
                    .rgba;
                if angle == 0. && style != "none" {
                    let red_near = |x, y| {
                        let p = at(&v, x, y).pointer;
                        let (i, j) = (p.x as usize, p.y as usize);
                        (j - 1..=j + 1).any(|row| {
                            (i - 1..=i + 1).any(|col| {
                                let index = (row * 600 + col) * 4;
                                pixels[index] > 120 && pixels[index + 1] < 40
                            })
                        })
                    };
                    if pattern == "block" {
                        // Two cells have a 32 mm shell and a 32 mm central web.
                        for x in [0.272, 0.344, 0.376, 0.448] {
                            assert!(red_near(x, 0.5), "{style} {x}");
                        }
                        for x in [0.308, 0.360, 0.412] {
                            assert!(!red_near(x, 0.5), "{style} {x}");
                        }
                    }
                    if pattern == "brick_honeycomb" {
                        // The second 360 mm repeat starts with a 120 mm crossed
                        // opening. Both diagonals meet the quarter-depth lines.
                        for y in [0.25, 0.75] {
                            assert!(red_near(0.39, y) && red_near(0.45, y), "{style} {y}");
                            assert!(!red_near(0.42, y) && !red_near(0.60, y), "{style} {y}");
                        }
                        assert!(red_near(0.42, 0.5));
                    }
                }
                if matches!(
                    pattern,
                    "perforated_block" | "concrete_brick" | "hollow_brick"
                ) && angle == 0.
                    && style != "none"
                {
                    // Fourth of seven staggered rows. The first hole starts
                    // after half a head joint plus the inset of its cell.
                    let mut detail = v;
                    detail.camera.target = Vec3::new(0.40, 0.50, 0.50);
                    detail.camera.keep_height(0.10);
                    let (tx, rx) = std::sync::mpsc::channel();
                    target.render(
                        &detail.capture_source(),
                        [600, 400],
                        [600, 400],
                        true,
                        move |r| tx.send(r).unwrap(),
                    );
                    let rgba = rx
                        .recv_timeout(std::time::Duration::from_secs(20))
                        .unwrap()
                        .unwrap()
                        .rgba;
                    let red = |x| {
                        let p = at(&detail, x, 0.50).pointer;
                        let (i, j) = (p.x as usize, p.y as usize);
                        (i - 1..=i + 1).any(|col| {
                            let index = (j * 600 + col) * 4;
                            rgba[index] > 120 && rgba[index + 1] < 40
                        })
                    };
                    // A 40 mm head joint removes some interior strokes.
                    // Test the actual two borders rather than total ink.
                    assert_eq!(red(0.36), style == "single");
                    assert_eq!(red(0.34), style == "double");
                    assert_eq!(red(0.38), style == "double");
                    match pattern {
                        "perforated_block" => {
                            assert!(red(0.387333) && !red(0.396667) && red(0.406))
                        }
                        "concrete_brick" => assert!(red(0.400) && !red(0.430) && red(0.460)),
                        _ => assert!(!red(0.387333) && !red(0.400)),
                    }
                } else if pattern == "aac_block" && angle == 0. && style == "single" {
                    // Known octagons from the paper hatch at (64,17) and (65,18).
                    // The first index exercises the high word of the lattice seed.
                    let mut detail = v;
                    detail.camera.target = Vec3::new(1.82, 0.50, 0.50);
                    detail.camera.keep_height(0.10);
                    let (tx, rx) = std::sync::mpsc::channel();
                    target.render(
                        &detail.capture_source(),
                        [600, 400],
                        [600, 400],
                        true,
                        move |r| tx.send(r).unwrap(),
                    );
                    let rgba = rx
                        .recv_timeout(std::time::Duration::from_secs(20))
                        .unwrap()
                        .unwrap()
                        .rgba;
                    for (x, y, r) in [(1.796472, 0.493, 0.004458), (1.841773, 0.51349, 0.002341)] {
                        for offset in [-r, 0., r] {
                            let p = at(&detail, x + offset, y).pointer;
                            let i = p.x as usize;
                            let j = p.y as usize;
                            let red = (j - 1..=j + 1).any(|row| {
                                (i - 1..=i + 1).any(|col| {
                                    let index = (row * 600 + col) * 4;
                                    rgba[index] > 120 && rgba[index + 1] < 40
                                })
                            });
                            if offset == 0. {
                                let index = (j * 600 + i) * 4;
                                assert_eq!(&rgba[index..index + 3], &[0, 0, 255]);
                            }
                            assert_eq!(red, offset != 0., "pore {x} {y} offset {offset}");
                        }
                    }
                }
                let mut ink = 0;
                let mut grey = 0;
                let mut ground = 0;
                for y in 155..245 {
                    for p in pixels[(y * 600 + 165) * 4..(y * 600 + 265) * 4].chunks_exact(4) {
                        ink += usize::from(p[0] > 130 && p[1] < 30);
                        grey += usize::from(
                            p[0].abs_diff(205) < 3
                                && p[1].abs_diff(205) < 3
                                && p[2].abs_diff(205) < 3,
                        );
                        ground += usize::from(p[0] < 3 && p[2] > 252);
                    }
                }
                eprintln!(
                    "joints {pattern} {angle} {style} {mortar} red {ink} grey {grey} blue {ground}"
                );
                assert!(ground > 1500);
                if style == "none" {
                    assert_eq!(ground, 9000);
                }
                if style == "double" && mortar {
                    assert!(grey > 300);
                } else {
                    assert_eq!(grey, 0);
                }
                samples.push(ink);
            }
            assert!(
                samples[1] > 40
                    && samples[2] > 40
                    && samples[3] > 40
                    && (samples[2] > samples[1]
                        || angle == 0. && matches!(pattern, "perforated_block" | "concrete_brick")),
                "{pattern} {angle} {samples:?}"
            );
        }
    }
    apply(json!({"op":"edit_section","edit":{"kind":"fill","id":1,"pattern":"hatch"}}));
    let mut runs = Vec::new();
    for spacing in [0.08, 0.16] {
        let v = top(apply(
            json!({"op":"edit_section","edit":{"kind":"appearance","id":1,"color":[230,10,20],"spacing":spacing}}),
        ));
        assert!(v.geometry.pick(at(&v, 0.5, 0.5).ray()).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(
            &v.capture_source(),
            [600, 400],
            [600, 400],
            true,
            move |r| tx.send(r).unwrap(),
        );
        let image = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba;
        let mut red = 0;
        for y in 180..220 {
            let mut last = false;
            for x in 170..430 {
                let rgb = &image[(y * 600 + x) * 4..][..3];
                let ink = rgb[0].saturating_sub(rgb[1]) > 65;
                red += usize::from(!last && ink);
                last = ink;
            }
        }
        runs.push(red);
    }
    eprintln!("Red hatch runs at 80 and 160 mm {runs:?}");
    assert!(runs[1] > 40 && runs[0] * 10 > runs[1] * 17 && runs[0] * 10 < runs[1] * 23);
    let full = apply(json!({"op":"edit_scene","edit":{"kind":"modeling_aids",
        "aids":{"show_section_planes":false,"show_section_cuts":false}}}));
    assert!(full.section_frames.is_empty() && full.cut_ink.is_empty());
    assert!(
        full.triangles
            .iter()
            .any(|t| t.points.iter().all(|p| p[2] == 1.))
    );
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn selected_faces_and_edges_render_independently() {
    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let v = top(panels());
    let source = v.capture_source();
    let pick = |x, prev| selected(v.geometry.part_pick(at(&v, x, 0.5), prev, 0., 0.3, 5.));
    let face = pick(0.5, None);
    let rim = pick(0.5, Some(&face));
    let edge = pick(1., None);
    let mut frame = |part: Option<Arc<PartSelection>>| {
        target.selected_owner = if part.is_some() {
            v.geometry.ids[&face.id]
        } else {
            0.
        };
        target.selected_part = part;
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(&source, [600, 400], [600, 400], true, move |f| {
            tx.send(f).unwrap()
        });
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba
    };
    let plain = frame(None);
    let single = frame(Some(face.clone()));
    let double = frame(Some(rim));
    let line = frame(Some(edge));
    let diff = |a: &Vec<u8>, b: &Vec<u8>, x: usize| {
        (180..220).any(|y| {
            (x - 3..=x + 3).any(|i| {
                let n = (y * 600 + i) * 4;
                a[n..n + 3] != b[n..n + 3]
            })
        })
    };
    assert!(diff(&plain, &single, 200) && !diff(&plain, &single, 400));
    assert!(diff(&single, &double, 300) && !diff(&single, &double, 500));
    assert!(diff(&plain, &line, 300) && !diff(&plain, &line, 200) && !diff(&plain, &line, 400));
    assert_eq!(frame(None), plain);
}

#[test]
#[ignore = "offscreen wgpu adapter"]
fn selected_parts_on_multiple_meshes_use_separate_face_masks() {
    fn changed(plain: &[u8], mixed: &[u8], x: usize) -> bool {
        (180..220).any(|y| {
            ((x - 3)..=x + 3).any(|i| {
                let n = (y * 600 + i) * 4;
                plain[n..n + 3] != mixed[n..n + 3]
            })
        })
    }

    let _guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = capture_target();
    let v = top(view(json!([
        {"op":"rectangle","size":[800,1000]},
        {"op":"rectangle","size":[800,1000],"origin":[1200,0,0]}
    ])));
    let source = v.capture_source();
    let hit = |x| v.geometry.part_pick(at(&v, x, 0.5), None, 0., 0.3, 5.);
    let face = selected(hit(0.4));
    let both =
        selected(
            v.geometry
                .combine_parts(Some(&face), &face.ids(), hit(1.2), Modifiers::CTRL),
        );
    let mut frame = |part: Option<Arc<PartSelection>>| {
        target.selected_owner = part.as_ref().map_or(0., |p| v.geometry.ids[&p.id]);
        target.selected_part = part;
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(&source, [600, 400], [600, 400], true, move |f| {
            tx.send(f).unwrap()
        });
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba
    };
    let plain = frame(None);
    let mixed = frame(Some(both));
    assert_eq!(
        [180, 340, 420, 500].map(|x| changed(&plain, &mixed, x)),
        [true, true, false, false]
    );

    // Ctrl-window the complete right mesh after picking only the left
    // edge. The left face and the edge opposite the pick must stay plain.
    let edge = selected(hit(0.));
    let a = at(&v, 1.1, -0.1);
    let area = Rect::from_two_pos(a.pointer, at(&v, 2.1, 1.1).pointer);
    let owners = v.geometry.box_select(a.frame, a.rect, area, false);
    let pick = v.geometry.box_parts(a.frame, a.rect, area, false, &owners, true);
    let union = selected(v.geometry.combine_hits(
        Some(&edge),
        &edge.ids(),
        pick,
        &owners,
        Modifiers::CTRL,
    ));
    assert_eq!(union.counts(), [0, 5, 1]);
    let boxed = frame(Some(union));
    let samples = [100, 180, 260, 340, 420, 500];
    assert_eq!(
        samples.map(|x| changed(&plain, &boxed, x)),
        [true, false, false, true, true, true]
    );
    assert_eq!(frame(None), plain);

    let v = top(view(json!([
        {"op":"rectangle","size":[800,1000]},
        {"op":"rectangle","size":[800,1000],"origin":[1200,0,0],"as":"p"},
        {"op":"make_component","target":{"ref":"p"}}
    ])));
    let source = v.capture_source();
    let edge = selected(v.geometry.part_pick(at(&v, 0., 0.5), None, 0., 0.3, 5.));
    let closed = v.geometry.pick(at(&v, 1.6, 0.5).ray()).unwrap();
    let all = selected(v.geometry.combine_hits(
        Some(&edge),
        &edge.ids(),
        None,
        &[closed.to_owned()],
        Modifiers::CTRL,
    ));
    let mut render = |part: Option<Arc<PartSelection>>| {
        target.selected_owner = part.as_ref().map_or(0., |p| v.geometry.ids[&p.id]);
        target.selected_part = part;
        let (tx, rx) = std::sync::mpsc::channel();
        target.render(&source, [600, 400], [600, 400], true, move |f| {
            tx.send(f).unwrap()
        });
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .rgba
    };
    let plain = render(None);
    let mixed = render(Some(all));
    assert_eq!(
        samples.map(|x| changed(&plain, &mixed, x)),
        [true, false, false, true, true, true]
    );
    assert_eq!(render(None), plain);
}
