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
