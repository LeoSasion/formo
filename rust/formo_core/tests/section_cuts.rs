// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn call(d: &mut Document, action: &str, edit: Value, remove: bool, ok: bool) {
    let prior = d.export_fm();
    let status = d.status();
    let steps = if edit.is_null() {
        json!([])
    } else {
        json!([{"op":"edit_section","edit":edit}])
    };
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"base":status.revision,"unit":"mm","steps":steps}),
    )
    .unwrap();
    let reply = d.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(reply.ok, ok, "{reply:?}");
    if !ok || action == "preview" {
        assert_eq!(status, d.status());
        assert_eq!(prior, d.export_fm());
        assert!(reply.events.is_empty());
    } else {
        assert_eq!(reply.events.len(), 1);
        assert!(json!(reply)["events"][0]["changes"]["sections_changed"] == true);
    }
}

fn apply_layer_step(d: &mut Document, step: Value) -> formo_api::Reply {
    let request = json!({
        "version":1, "action":"apply", "base":d.status().revision, "steps":[step]
    });
    let reply = d.execute_from(
        Access::OWNER,
        serde_json::from_value(request).unwrap(),
        &RequestControl::default(),
        &EventSource { entry: EventEntry::Workbench, ..Default::default() },
    );
    assert!(reply.ok, "{reply:?}");
    reply
}

#[test]
fn native_sections_keep_box_before_plane_when_their_caps_coincide() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    apply_layer_step(&mut d, json!({"op":"box","size":[2,2,2]}));
    for step in [
        json!({"kind":"box","lo":[-1000,-1000,-1000],"hi":[1000,3000,3000]}),
        json!({"kind":"place","plane":{"origin":[1000,0,0],"normal":[1,0,0]}}),
        json!({"kind":"appearance","id":1,"color":[255,0,0]}),
        json!({"kind":"appearance","id":2,"color":[0,0,255]}),
    ] {
        call(&mut d, "apply", step, false, true);
    }
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    d.bind_drawing(DrawingLimits {
        placements: 16,
        triangles: 4096,
        edges: 4096,
    })
    .unwrap();
    let view = d.window_drawing().unwrap();
    let mut colors = view.clipped[&0]
        .section_caps()
        .map(|c| c.color.unwrap())
        .collect::<Vec<_>>();
    colors.dedup();
    assert_eq!(colors, [[255, 0, 0], [0, 0, 255]]);
}

#[test]
fn qt_sections_plane_and_box_clip_in_the_same_order_regardless_of_uid() {
    use formo_core::model::display::DrawingLimits;
    let collect = |plane_id: u64, box_id: u64| {
        let mut source: Value =
            serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap();
        let scene = &mut source["scene"];
        scene["section_planes"] = json!([{
            "uid":plane_id,"point":[2,0,0],"normal":[1,0,0],"active":true,
            "name":"East","symbol":"E","hidden":true,"fill":{"color":[1,0,0]}
        }]);
        scene["section_boxes"] = json!([{
            "uid":box_id,"lo":[0.5,0.5,-1],"hi":[3.5,3.5,3],
            "name":"Bay","fill":{"color":[0,0,1]}
        }]);
        let mut imported = Document::from_fm(&serde_json::to_vec(&source).unwrap()).unwrap();
        let request = json!({"version":1,"action":"apply","unit":"m",
            "base":imported.status().revision,"steps":[{"op":"box","size":[4,4,4]}]});
        let reply = imported.execute(Access::OWNER, serde_json::from_value(request).unwrap());
        assert!(reply.ok, "{reply:?}");
        let bytes = imported.export_fm();
        let mut d = Document::from_fm(&bytes).unwrap();
        d.bind_drawing(DrawingLimits {
            placements: 16,
            triangles: 4096,
            edges: 4096,
        })
        .unwrap();
        let view = d.window_drawing().unwrap();
        assert!(view.cuts.contains([1., 1., 1.]));
        assert!(!view.cuts.contains([3., 1., 1.]));
        assert!(!view.cuts.contains([1., 0., 1.]));
        let mesh = view
            .clipped
            .values()
            .find(|mesh| !mesh.caps.is_empty())
            .unwrap();
        let caps: Vec<_> = mesh
            .section_caps()
            .map(|c| (c.color.unwrap(), c.points))
            .collect();
        assert!(caps.iter().any(|(c, _)| *c == [0, 0, 255]));
        let mut area = 0.;
        for (color, points) in &caps {
            if *color == [255, 0, 0] {
                assert!(points.iter().all(|p| p[0] == 2.));
                let [a, b, c] = *points;
                area += ((b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2])).abs() * 0.5;
            }
        }
        assert!((area - 9.).abs() < 1e-5, "clipped red plane area {area}");
        assert_eq!(caps[0].0, [255, 0, 0], "plane before box faces");
        (mesh.ink.clone(), caps)
    };
    assert_eq!(collect(43, 7), collect(7, 43));
}

#[test]
fn section_layer_create_rename_and_no_op_preserve_one_history_entry() {
    let mut d = Document::default();
    let plane = json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}});
    call(&mut d, "apply", plane.clone(), false, true);
    let before = d.export_fm();
    let assign = |layer: &str, create| json!({
        "op":"edit_section","edit":{"kind":"assign_layer","id":1,"layer":layer,"create":create}
    });
    call(&mut d, "preview", assign("Cuts", true)["edit"].clone(), false, true);
    let reply = apply_layer_step(&mut d, assign("Cuts", true));
    assert_eq!(reply.events.len(), 1);
    assert_eq!(reply.events[0].changes.layers_added, ["Cuts"]);
    assert!(reply.events[0].changes.sections_changed);
    assert_eq!(d.sections()[0].layer_name(), "Cuts");
    let assigned = d.export_fm();
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), before);
    let status = d.status();
    assert!(apply_layer_step(&mut d, assign("Layer 0", false)).events.is_empty());
    assert_eq!(d.status(), status);
    call(&mut d, "redo", Value::Null, false, true);
    assert_eq!(d.export_fm(), assigned);

    // A reassignment never changes the drawing layer. Only new planes
    // follow the current layer, and a rename follows every existing link.
    call(&mut d, "apply", plane.clone(), false, true);
    assert!(d.sections()[1].layer.is_none());
    apply_layer_step(&mut d, json!({"op":"activate_layer","name":"Cuts"}));
    call(&mut d, "apply", plane, false, true);
    call(&mut d, "apply", json!({"kind":"box","lo":[0,0,0],"hi":[2000,2000,2000]}), false, true);
    let prior = d.export_fm();
    let rename = json!({"op":"rename_layer","name":"Cuts","new_name":"剖面"});
    let reply = apply_layer_step(&mut d, rename);
    assert_eq!(reply.events.len(), 1);
    assert!(reply.events[0].changes.sections_changed);
    let renamed = d.export_fm();
    let opened = Document::from_fm(&renamed).unwrap();
    assert_eq!(opened.export_fm(), renamed);
    assert_eq!(
        opened.sections().iter().map(|s| s.layer.as_deref()).collect::<Vec<_>>(),
        [Some("剖面"), None, Some("剖面"), None]
    );
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), prior);
    call(&mut d, "redo", Value::Null, false, true);
    assert_eq!(d.export_fm(), renamed);
    let back = apply_layer_step(&mut d, assign("Layer 0", false));
    assert!(back.events[0].changes.topics.contains(&formo_api::EventTopic::Layers));
    assert!(back.events[0].changes.topics.contains(&formo_api::EventTopic::DocumentData));
    assert!(d.sections()[0].layer.is_none());
    assert_eq!(d.sections()[2].layer_name(), "剖面");
}

#[test]
fn section_layer_requires_current_workbench_resource_authority() {
    let mut d = Document::default();
    let stale = d.status().revision;
    let plane = json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}});
    call(&mut d, "apply", plane, false, true);
    let before = (d.status(), d.export_fm());
    let edit = json!({"kind":"assign_layer","id":1,"layer":"Cuts","create":true});
    let step = json!({"op":"edit_section","edit":edit});
    let request: formo_api::Request = serde_json::from_value(json!({
        "version":1,"action":"apply","base":before.0.revision,"steps":[step]
    })).unwrap();
    let wb = EventSource { entry: EventEntry::Workbench, ..Default::default() };
    let mut plugin = wb.clone();
    plugin.plugin_command = Some("example.change".into());
    let mut old = request.clone();
    old.base = Some(stale);
    let mut extra = request.clone();
    extra.steps.push(request.steps[0].clone());
    let limited = Access { resources: false, ..Access::OWNER };
    for (access, source, req) in [
        (Access::OWNER, EventSource::default(), request.clone()),
        (Access::OWNER, plugin, request.clone()),
        (limited, wb.clone(), request),
        (Access::OWNER, wb.clone(), old),
        (Access::OWNER, wb, extra),
    ] {
        let denied = d.execute_from(access, req, &RequestControl::default(), &source);
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!((d.status(), d.export_fm()), before);
    }
}

#[test]
fn section_layer_blocks_direct_and_indirect_writes_without_losing_active_cut() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    d.bind_drawing(DrawingLimits { placements: 4, triangles: 200, edges: 200 }).unwrap();
    let plane = json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}});
    call(&mut d, "apply", plane.clone(), false, true);
    call(&mut d, "apply", plane.clone(), false, true);
    let assign = |id, layer: &str, create| json!({
        "kind":"assign_layer","id":id,"layer":layer,"create":create
    });
    call(&mut d, "apply", assign(2, "Cuts", true), false, true);
    for bad in [
        assign(1, "Cuts", true), assign(2, "Missing", false),
        assign(2, "  ", true), assign(8, "Other", true),
    ] {
        call(&mut d, "apply", bad, false, false);
    }
    let state = |visible, locked| json!({
        "op":"set_layer_state","name":"Cuts","visible":visible,"locked":locked
    });
    for visible in [false, true] {
        apply_layer_step(&mut d, state(visible, visible));
        assert!(d.sections()[1].active && d.sections()[1].frame);
        assert_eq!(d.window_drawing().unwrap().cuts.contains([0., 0., 2.]), !visible);
        for blocked in [
            assign(1, "Cuts", false), assign(2, "Cuts", false),
            assign(2, "Layer 0", false), assign(2, "Other", true),
            json!({"kind":"reverse","id":2}),
            json!({"kind":"translate","id":2,"delta":[1,0,0]}),
            json!({"kind":"frame","id":2,"shown":false}),
            json!({"kind":"activate","id":1,"active":true}),
            plane.clone(),
        ] {
            call(&mut d, "apply", blocked, false, false);
        }
        for offset in [0., 0.5] {
            assert!(d.with_section_drawing(
                formo_api::SectionEdit::Translate { id: 2, delta: [0., 0., offset] },
                |_, _| panic!("blocked plane motion reached the renderer"),
            ).is_err());
        }
    }
    // The box is independent even while the active plane layer is locked.
    call(&mut d, "apply", json!({"kind":"box","lo":[0,0,0],"hi":[2000,2000,3000]}), false, true);
    call(&mut d, "apply", assign(3, "Other", true), false, false);
    apply_layer_step(&mut d, state(true, false));
    call(&mut d, "apply", assign(2, "Other", true), false, true);
    assert!(d.sections()[1].active && d.sections()[2].active);
}

#[test]
fn layer_hatch_single_transaction_history_and_reopen() {
    let mut d = Document::default();
    let apply = |d: &mut Document, action: &str, steps: Value, ok: bool| {
        let before = (d.status(), d.export_fm());
        let req = json!({"version":1,"action":action,"base":before.0.revision,"steps":steps});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert_eq!(reply.ok, ok, "{reply:?}");
        if !ok || action == "preview" {
            assert_eq!(before, (d.status(), d.export_fm()));
            assert!(reply.events.is_empty());
        } else {
            assert_eq!(reply.events.len(), 1);
        }
        json!(reply)
    };
    let set = |name: &str, pattern: &str, angle: f64, scale: f64| json!({"op":"set_layer_hatch","name":name,"hatch":{"pattern":pattern,"angle":angle,"scale":scale}});
    let original = d.export_fm();
    let steps = json!([set("Layer 0", "brick", -25., 1.25)]);
    let status = d.status();
    let denied = d.execute(
        Access {
            resources: false,
            ..Access::OWNER
        },
        serde_json::from_value(json!({
            "version":1,"action":"apply","base":status.revision,"steps":steps
        }))
        .unwrap(),
    );
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(status, d.status());
    assert_eq!(original, d.export_fm());
    apply(&mut d, "preview", steps.clone(), true);
    let result = apply(&mut d, "apply", steps, true);
    assert_eq!(
        result["events"][0]["changes"]["layers_updated"],
        json!(["Layer 0"])
    );
    let first = d.export_fm();
    let fm: Value = serde_json::from_slice(&first).unwrap();
    let layer = &fm["scene"]["layers"][0];
    assert_eq!(layer["hatch"], "brick");
    assert_eq!(layer["hatch_angle"], 335.);
    assert_eq!(layer["hatch_scale"], 1.25);
    for (key, value) in [
        ("hatch", json!("unknown_pattern")),
        ("hatch_scale", json!(0.)),
        ("hatch_angle", json!(400.)),
        ("hatch_offset", json!([1, 2, 3])),
        ("hatch_offset", json!([0, 10001])),
        ("brick", json!([240, 110, 60])),
        ("brick", json!([240, 110, 60, 12, 41])),
        ("joints", json!("unknown")),
        ("mortar", json!("true")),
    ] {
        let mut invalid = fm.clone();
        invalid["scene"]["layers"][0][key] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    apply(&mut d, "undo", json!([]), true);
    assert_eq!(d.export_fm(), original);
    apply(&mut d, "redo", json!([]), true);
    assert_eq!(d.export_fm(), first);
    let mut d = Document::from_fm(&first).unwrap();
    assert_eq!(d.export_fm(), first);
    for (pattern, size, ok) in [
        ("from_section", json!([215, 102.5, 65, 10]), false),
        ("brick", json!([215, 102.5, 65, 10, 10]), true),
    ] {
        let mut step = set("Layer 0", pattern, 0., 1.);
        step["hatch"]["brick_mm"] = size;
        apply(&mut d, "apply", json!([step]), ok);
    }
    let compact: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    assert_eq!(
        compact["scene"]["layers"][0]["brick"],
        json!([215., 102.5, 65., 10.])
    );
    apply(&mut d, "undo", json!([]), true);
    assert_eq!(d.export_fm(), first);
    for (angle, scale) in [(361., 1.), (0., 0.), (0., 20.01)] {
        apply(
            &mut d,
            "apply",
            json!([
                set("Layer 0", "grid", 45., 1.),
                set("Layer 0", "dots", angle, scale)
            ]),
            false,
        );
    }
    apply(
        &mut d,
        "apply",
        json!([set("Layer 0", "from_section", 0., 1.)]),
        true,
    );
    assert_eq!(d.export_fm(), original);
    apply(
        &mut d,
        "apply",
        json!([
            {"op":"define_layer","name":"Wall"},set("Wall","crosshatch",15.,0.5),
            {"op":"set_layer_state","name":"Wall","locked":true}
        ]),
        true,
    );
    apply(&mut d, "apply", json!([set("Wall", "grid", 0., 1.)]), false);
    let locked = d.export_fm();
    for pattern in [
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
    ] {
        let step = set("Layer 0", pattern, -30., 1.5);
        apply(&mut d, "preview", json!([step]), true);
        apply(&mut d, "apply", json!([step]), true);
        let data = d.export_fm();
        let fm: Value = serde_json::from_slice(&data).unwrap();
        let layer = &fm["scene"]["layers"][0];
        assert_eq!(layer["hatch"], pattern);
        assert_eq!(layer["hatch_angle"], 330.);
        assert_eq!(layer["hatch_scale"], 1.5);
        assert_eq!(Document::from_fm(&data).unwrap().export_fm(), data);
        apply(&mut d, "undo", json!([]), true);
        assert_eq!(d.export_fm(), locked);
    }
    let fm: Value = serde_json::from_slice(&locked).unwrap();
    assert_eq!(fm["scene"]["layers"][1]["hatch"], "crosshatch");
    assert_eq!(Document::from_fm(&locked).unwrap().export_fm(), locked);
    apply(&mut d, "undo", json!([]), true);
    assert_eq!(d.export_fm(), original);
}

#[test]
fn layer_hatch_paper_scale_is_transient_and_uses_the_real_cut() {
    use formo_api::{HatchPattern, JointStyle};
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    d.bind_drawing(DrawingLimits {
        placements: 3,
        triangles: 500,
        edges: 500,
    })
    .unwrap();
    let req = json!({"version":1,"action":"apply","base":d.status().revision,"unit":"m","steps":[
        {"op":"box","size":[2,0.22,1.5]},
        {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"brick","ground":"layer","brick_mm":[240,100,50,8,12]}}
    ]});
    let r = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
    assert!(r.ok, "{:?}", r.error);
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[500,100,800],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"layers"}),
        false,
        true,
    );
    let before = (d.status(), d.export_fm());
    let original = d.window_drawing().unwrap().layers[0].hatch.unwrap();
    let points = d.window_drawing().unwrap().clipped[&0]
        .section_caps()
        .map(|c| c.points)
        .collect::<Vec<_>>();
    assert!(!points.is_empty());
    for (n, forced, double, hatch) in [
        (1, None, true, false),
        (15, None, true, false),
        (16, None, false, false),
        (74, None, false, false),
        (75, None, false, true),
        (100, None, false, true),
        (100, Some(JointStyle::Double), true, false),
        (10, Some(JointStyle::Single), false, false),
        (100, Some(JointStyle::None), false, false),
    ] {
        let mut draft = original;
        draft.joints = forced;
        d.with_brick_drawing("Layer 0", draft, n, |drawing, _| {
            let shown = drawing.layers[0].hatch.unwrap();
            assert_eq!(shown.ground, original.ground);
            if forced.is_some() {
                assert_eq!(shown, draft);
            }
            let caps = drawing.clipped[&0].section_caps().collect::<Vec<_>>();
            assert_eq!(caps.iter().map(|c| c.points).collect::<Vec<_>>(), points);
            for cap in caps {
                assert_eq!(
                    cap.key,
                    Some(if hatch {
                        HatchPattern::Diagonal
                    } else {
                        HatchPattern::Brick
                    })
                );
                assert_eq!(cap.joint_widths.is_some(), double);
                if hatch {
                    assert_eq!(shown.scale, n as f64 / 50.);
                    assert!(cap.bond.is_none());
                }
            }
        })
        .unwrap();
        assert_eq!((d.status(), d.export_fm()), before);
        assert_eq!(d.window_drawing().unwrap().layers[0].hatch, Some(original));
    }
    assert!(d
        .with_brick_drawing("Layer 0", original, 0, |_, _| ())
        .is_err());
    assert!(d
        .with_brick_drawing("Unknown", original, 10, |_, _| ())
        .is_err());
    assert_eq!((d.status(), d.export_fm()), before);
}

#[test]
fn layer_hatch_joint_modes_share_one_transaction_and_preserve_ground() {
    let mut d = Document::default();
    let go = |doc: &mut Document, action: &str, steps: Value, ok: bool| {
        let before = doc.export_fm();
        let status = doc.status();
        let req = json!({"version":1,"action":action,"base":status.revision,"steps":steps});
        let reply = doc.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert_eq!(reply.ok, ok, "{:?}", reply.error);
        if !ok || action == "preview" {
            assert_eq!(status, doc.status());
            assert_eq!(before, doc.export_fm());
            assert!(reply.events.is_empty());
        } else {
            assert_eq!(reply.events.len(), 1);
        }
    };
    let step = |key: &str, style: &str, mortar: bool| json!([{"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":key,"joints":style,"mortar":mortar,"ground":"layer","brick_mm":[240,115,50,8,12]}}]);
    for (key, style, mortar) in [
        ("brick", "double", true),
        ("brick", "single", false),
        ("brick", "none", true),
        ("grid", "double", true),
    ] {
        let old = d.export_fm();
        go(&mut d, "preview", step(key, style, mortar), true);
        go(&mut d, "apply", step(key, style, mortar), true);
        let file = d.export_fm();
        let fm: Value = serde_json::from_slice(&file).unwrap();
        let layer = &fm["scene"]["layers"][0];
        assert_eq!(layer["joints"], style);
        assert_eq!(layer.get("mortar"), mortar.then_some(&Value::Bool(true)));
        assert_eq!(layer["hatch_ground"], "layer");
        assert_eq!(Document::from_fm(&file).unwrap().export_fm(), file);
        go(&mut d, "undo", json!([]), true);
        assert_eq!(d.export_fm(), old);
        go(&mut d, "redo", json!([]), true);
        assert_eq!(d.export_fm(), file);
    }
    for field in [json!({"joints":"none"}), json!({"mortar":true})] {
        let mut hatch = field;
        hatch["pattern"] = json!("from_section");
        go(
            &mut d,
            "apply",
            json!([{"op":"set_layer_hatch","name":"Layer 0","hatch":hatch}]),
            false,
        );
    }
}

#[test]
fn layer_hatch_timber_depth_per_piece_handles_open_short_and_long_cuts() {
    use formo_api::HatchPattern;
    use formo_core::model::display::DrawingLimits;
    for reverse in [false, true] {
        let mut points = vec![];
        let mut faces = vec![];
        for (x, length, depth, closed) in [
            (0., 1., 2., true),
            (2., 0.4, 0.25, true),
            (4., 0.4, 1., false),
            (6., 1., 2., false),
            (8., 1., 1., true),
        ] {
            let base = points.len();
            for z in [0., depth] {
                for (a, b) in [(0., 0.), (length, 0.), (length, 0.2), (0., 0.2)] {
                    points.push([x + a, b, z]);
                }
            }
            for i in 0..4 {
                let (a, b) = (base + i, base + (i + 1) % 4);
                faces.push([[a, b, b + 4, a + 4]]);
            }
            if closed {
                faces.push([[base, base + 3, base + 2, base + 1]]);
                faces.push([[base + 4, base + 5, base + 6, base + 7]]);
            }
        }
        if reverse {
            faces.reverse();
        }
        let mut doc = Document::default();
        let bind = |d: &mut Document| {
            d.bind_drawing(DrawingLimits {
                placements: 1,
                triangles: 200,
                edges: 200,
            })
            .unwrap()
        };
        bind(&mut doc);
        let apply = |d: &mut Document, step: Value| {
            let req = json!({"version":1,"unit":"m","action":"apply","base":d.status().revision,"steps":[step]});
            let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
            assert!(reply.ok, "{reply:?}");
            assert_eq!(reply.events.len(), 1);
        };
        apply(
            &mut doc,
            json!({"op":"build_mesh","mesh":{"points":points,"faces":faces}}),
        );
        call(
            &mut doc,
            "apply",
            json!({"kind":"place","plane":{"origin":[0,0,100],"normal":[0,0,1]}}),
            false,
            true,
        );
        call(
            &mut doc,
            "apply",
            json!({"kind":"fill","id":1,"pattern":"layers"}),
            false,
            true,
        );
        let set = |cross| {
            json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
                "pattern":"wood_boards","angle":25.,"offset_mm":[40.,-30.],"cross":cross,"on_paper":false
            }})
        };
        apply(&mut doc, set(false));
        let check = |doc: &Document, enabled| {
            let mut seen = [0; 5];
            for cap in doc.window_drawing().unwrap().clipped[&0].section_caps() {
                let index = (cap.points[0][0] / 2.).floor() as usize;
                let cross = enabled && matches!(index, 0 | 2 | 4);
                assert_eq!(
                    cap.key,
                    Some(if cross {
                        HatchPattern::WoodCross
                    } else {
                        HatchPattern::WoodBoards
                    }),
                    "piece {index}"
                );
                if cross {
                    for ([x, y, _], [u, v]) in cap.points.into_iter().zip(cap.uv.unwrap()) {
                        let length = if index == 2 { 0.4 } else { 1. };
                        assert!((u - (x - 2. * index as f32) / length).abs() < 1e-4);
                        assert!((v - y / 0.2).abs() < 1e-4);
                    }
                }
                seen[index] += 1;
            }
            assert!(seen.into_iter().all(|n| n >= 2));
        };
        check(&doc, false);
        apply(&mut doc, set(true));
        check(&doc, true);
        let mut back = Document::from_fm(&doc.export_fm()).unwrap();
        bind(&mut back);
        check(&back, true);
    }
}

#[test]
fn layer_hatch_brick_islands_in_one_mesh_fit_independently() {
    use formo_core::model::display::DrawingLimits;
    for reverse in [false, true] {
        let mut points = vec![];
        let mut faces = vec![];
        for (x, y, u, v) in [(0., 0., 1., 0.), (3., 0., 0., 1.), (4., 0., 0.8, 0.6)] {
            let base = points.len();
            for z in [0., 1.] {
                for (a, b) in [(0., 0.), (2., 0.), (2., 0.22), (0., 0.22)] {
                    points.push([x + a * u - b * v, y + a * v + b * u, z]);
                }
            }
            for i in 0..4 {
                let (a, b) = (base + i, base + (i + 1) % 4);
                faces.push([[a, b, b + 4, a + 4]]);
            }
        }
        if reverse {
            faces.reverse();
        }
        let mut d = Document::default();
        d.bind_drawing(DrawingLimits {
            placements: 1,
            triangles: 200,
            edges: 200,
        })
        .unwrap();
        let req = json!({"version":1,"unit":"m","action":"apply","base":d.status().revision,"steps":[
            {"op":"build_mesh","mesh":{"points":points,"faces":faces}},
            {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"brick","brick_mm":[250.,105.,50.,10.]}}
        ]});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
        call(
            &mut d,
            "apply",
            json!({"kind":"place","plane":{"origin":[0,0,500],"normal":[0,0,1]}}),
            false,
            true,
        );
        call(
            &mut d,
            "apply",
            json!({"kind":"fill","id":1,"pattern":"layers"}),
            false,
            true,
        );
        let mut seen = [0; 3];
        for cap in d.window_drawing().unwrap().clipped[&0].section_caps() {
            for ([x, y, _], uv) in cap.points.into_iter().zip(cap.uv.unwrap()) {
                let (i, a, b) = if x < 2.5 {
                    (0, x, y)
                } else if x < 3.5 {
                    (1, y, 3. - x)
                } else {
                    (2, (x - 4.) * 0.8 + y * 0.6, y * 0.8 - (x - 4.) * 0.6)
                };
                for (v, t) in uv.into_iter().zip([a / 0.26, b / 0.22]) {
                    let diff = v - t;
                    assert!((diff - diff.round()).abs() < 1e-4, "{i}: {uv:?} at {x},{y}");
                }
                seen[i] += 1;
            }
        }
        assert!(seen.into_iter().all(|n| n >= 6));
        for (key, period) in [
            ("wood_cross", 2.),
            ("insulation", 0.22 * 0.44 * 1.5),
            ("insulation_zigzag", 0.22 * 1.5),
        ] {
            let req = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[
                {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":key,"scale":1.5,"angle":60.}}
            ]});
            let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
            assert!(reply.ok, "{reply:?}");
            let mut counts = [0; 3];
            for cap in d.window_drawing().unwrap().clipped[&0].section_caps() {
                for ([x, y, _], uv) in cap.points.into_iter().zip(cap.uv.unwrap()) {
                    let (i, a, b) = if x < 2.5 {
                        (0, x, y)
                    } else if x < 3.5 {
                        (1, y, 3. - x)
                    } else {
                        (2, (x - 4.) * 0.8 + y * 0.6, y * 0.8 - (x - 4.) * 0.6)
                    };
                    assert!(
                        (uv[0] - a / period).abs() < 1e-4 && (uv[1] - b / 0.22).abs() < 1e-4,
                        "{key} at {x},{y} got {uv:?}"
                    );
                    counts[i] += 1;
                }
            }
            assert_eq!(counts, seen);
        }
    }
}

#[test]
fn layer_hatch_seeded_marks_recover_signed_cells_across_triangle_boundaries() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    let bind = |d: &mut Document| {
        d.bind_drawing(DrawingLimits {
            placements: 3,
            triangles: 150,
            edges: 150,
        })
        .unwrap();
    };
    bind(&mut d);
    let set = |d: &mut Document, steps| {
        let req = json!({"version":1,"unit":"m","action":"apply","base":d.status().revision,"steps":steps});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
    };
    set(
        &mut d,
        json!([
            {"op":"box","size":[4,2,1],"origin":[-2,-1,0]},
            {"op":"box","size":[2,1,1],"origin":[114,-91,0]},
            {"op":"box","size":[2,1,1],"origin":[-115,72,0]}
        ]),
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[0,0,500],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"layers"}),
        false,
        true,
    );
    for (key, pitch, rotation, offset) in [
        ("concrete", [0.1, 0.1], 0., [0., 0.]),
        ("stone", [0.15, 0.15], 0., [0.003, -0.017]),
        ("rubble", [0.13, 0.0806], 0., [0., 0.]),
        ("wood_flame", [0.0425, 0.0425], 25., [0., 0.]),
        ("wood_boards", [0.075, 0.075], 0., [0.003, -0.017]),
        ("cobblestone", [0.12, 0.12], 0., [0.003, -0.017]),
    ] {
        let step = json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":key,"angle":-60.,"scale":0.75,"offset_mm":[3.,-17.]}});
        set(&mut d, json!([step]));
        let verify = |doc: &Document| {
            let (s, c) = (rotation - 60.0_f64).to_radians().sin_cos();
            let mut negative = false;
            let mut positive = false;
            let mut seen = 0;
            for mesh in doc.window_drawing().unwrap().clipped.values() {
                for cap in mesh.section_caps() {
                    for ([x, y, _], q) in cap.points.into_iter().zip(cap.uv.unwrap()) {
                        let x = f64::from(x) - offset[0];
                        let y = f64::from(y) - offset[1];
                        let t = [x * c + y * s, y * c - x * s];
                        for i in 0..2 {
                            let actual = f64::from(q[i]) + f64::from(cap.cell_origin[i]);
                            let expected = t[i] / (0.75 * pitch[i]);
                            positive |= cap.cell_origin[i] > 0;
                            negative |= cap.cell_origin[i] < 0;
                            assert!(
                                (actual - expected).abs() < 3e-5,
                                "{key} axis {i} at {x},{y} got {actual}, expected {expected}"
                            );
                        }
                        seen += 1;
                    }
                }
            }
            assert!(negative && positive && seen >= 18);
        };
        verify(&d);
        let mut reopened = Document::from_fm(&d.export_fm()).unwrap();
        bind(&mut reopened);
        verify(&reopened);
    }
}

#[test]
fn layer_hatch_header_origins_use_independent_brick_repeats() {
    use formo_core::model::display::DrawingLimits;
    let mut doc = Document::default();
    doc.bind_drawing(DrawingLimits {
        placements: 1,
        triangles: 150,
        edges: 100,
    })
    .unwrap();
    let go = |doc: &mut Document, step: Value| {
        let req = json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,"steps":[step]});
        let reply = doc.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
    };
    go(
        &mut doc,
        json!({"op":"box","origin":[-7900,-1900,0],"size":[7000,4500,1500]}),
    );
    call(
        &mut doc,
        "apply",
        json!({"kind":"place","plane":{"origin":[0,0,500],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut doc,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"layers"}),
        false,
        true,
    );
    for key in [
        "brick_flemish",
        "brick_dutch",
        "brick_honeycomb",
        "block",
        "aac_block",
        "brick_bond",
        "brick_cross",
        "brick_one_half",
    ] {
        go(
            &mut doc,
            json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
                "pattern":key,"angle":30.,"offset_mm":[-17.,32.],"scale":1.25,"joints":"double","brick_mm":[240.,98.,60.,7.,13.]
            }}),
        );
        let mixed = matches!(key, "brick_flemish" | "brick_dutch");
        let period = match key {
            "brick_honeycomb" => 1.5 * 253.,
            _ if mixed => 364.,
            _ => 253.,
        };
        let rows = if matches!(key, "brick_cross" | "brick_dutch") {
            4.
        } else {
            2.
        };
        let mut seen = 0;
        let same = |v: f64| assert!((v - v.round()).abs() < 1e-4, "{key} {v}");
        for c in doc.window_drawing().unwrap().clipped[&0].section_caps() {
            if matches!(key, "block" | "aac_block") {
                assert!(c.bond.is_none(), "rotated blocks show their face");
                assert_eq!(c.joint_widths, Some([13. / 253., 7. / 67.]));
            } else {
                assert_eq!(c.bond.unwrap().ratio, 253. / 111.);
            }
            for ([x, y, _], uv) in c.points.into_iter().zip(c.uv.unwrap()) {
                let (s, cos) = 30_f64.to_radians().sin_cos();
                let x = f64::from(x) * 1000. + 17.;
                let y = f64::from(y) * 1000. - 32.;
                let a = (cos * x + s * y) / 1.25;
                let b = (cos * y - s * x) / 1.25;
                same(f64::from(uv[0]) - a / period);
                same(f64::from(uv[1]) - b / (67. * rows));
                if let Some(bond) = c.bond {
                    same(f64::from(uv[0]) * period / 111. + bond.header_phase - a / 111.);
                }
                seen += 1;
            }
        }
        assert_eq!(seen, 6);
        let bytes = doc.export_fm();
        assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    }
}

#[test]
fn layer_hatch_english_auto_and_alternating_courses_survive_reopen() {
    use formo_core::model::display::DrawingLimits;
    for upright in [false, true] {
        for (mm, half) in [(60, 0), (102, 0), (215, 2), (330, 3), (440, 4), (670, 6)] {
            let mut d = Document::default();
            let bind = |doc: &mut Document| {
                doc.bind_drawing(DrawingLimits {
                    placements: 1,
                    triangles: 100,
                    edges: 100,
                })
                .unwrap();
            };
            bind(&mut d);
            let go = |doc: &mut Document, step: Value| {
                let req = json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,"steps":[step]});
                let reply = doc.execute(Access::OWNER, serde_json::from_value(req).unwrap());
                assert!(reply.ok, "{:?}", reply.error);
            };
            go(&mut d, json!({"op":"box","size":[2000,mm,1000]}));
            let normal = if upright { [1, 0, 0] } else { [0, 0, 1] };
            call(
                &mut d,
                "apply",
                json!({"kind":"place","plane":{"origin":[500,0,500],"normal":normal}}),
                false,
                true,
            );
            call(
                &mut d,
                "apply",
                json!({"kind":"fill","id":1,"pattern":"layers"}),
                false,
                true,
            );
            for (key, n) in [
                ("brick_auto", half),
                ("brick_bond", half.max(2)),
                ("brick_one_half", 3),
                ("brick_cross", half.max(2)),
                ("brick_flemish", 2),
                ("brick_dutch", 2),
                ("brick_honeycomb", 1),
                ("block", 1),
                ("aac_block", 1),
            ] {
                go(
                    &mut d,
                    json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":key,"joints":"double","mortar":true}}),
                );
                let bytes = d.export_fm();
                let mut back = Document::from_fm(&bytes).unwrap();
                assert_eq!(back.export_fm(), bytes);
                bind(&mut back);
                let mut seen = 0;
                for c in back.window_drawing().unwrap().clipped[&0].section_caps() {
                    assert_eq!(serde_json::to_value(c.key).unwrap(), key);
                    let uv = c.uv.unwrap();
                    if n == 0 {
                        assert!(c.bond.is_none());
                        assert_eq!(c.wythes, 1);
                        if upright {
                            let course = if mm == 60 { 112.5 } else { 75. };
                            let span = uv.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max)
                                - uv.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
                            assert!((span - 1000. / course).abs() < 1e-4);
                        }
                    } else {
                        let bond = c.bond.unwrap();
                        assert_eq!(bond.half_bricks, n);
                        if matches!(key, "block" | "aac_block") {
                            let (length, course, joint) = if key == "block" {
                                (400., 200., 10.)
                            } else {
                                (603., 203., 3.)
                            };
                            let [pitch, depth] = bond.block_mm.unwrap();
                            assert!((depth - mm as f32).abs() < 0.001);
                            assert_eq!(pitch, if upright { course } else { length });
                            let axis = usize::from(upright);
                            let span = uv.iter().map(|v| v[axis]).fold(f32::NEG_INFINITY, f32::max)
                                - uv.iter().map(|v| v[axis]).fold(f32::INFINITY, f32::min);
                            let expected = if upright {
                                1000. / course
                            } else {
                                2000. / length
                            };
                            assert!((span - expected).abs() < 1e-4, "{key} {span}");
                            assert_eq!(c.joint_widths, Some([joint / length, joint / course]));
                        } else {
                            if !upright && key == "brick_honeycomb" {
                                let span =
                                    uv.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max)
                                        - uv.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
                                assert!((span - 2000. / 337.5).abs() < 1e-4);
                            }
                            if upright {
                                let rows = if key == "brick_dutch" { 4. } else { 2. };
                                let span =
                                    uv.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max)
                                        - uv.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
                                assert!((span - 1000. / 75. / rows).abs() < 1e-4, "{key} {span}");
                            }
                            assert_eq!(bond.ratio, 2.);
                            assert_eq!(c.joint_widths, Some([10. / 112.5, 10. / 75.]));
                        }
                        for p in uv {
                            let across = p[usize::from(!upright)];
                            assert!(across.abs() < 1e-4 || (across - 1.).abs() < 1e-4);
                        }
                    }
                    seen += 1;
                }
                assert_eq!(seen, 2);
            }
        }
    }
}

#[test]
fn layer_hatch_bond_repeat_matches_the_visible_brick_edges() {
    use formo_api::SectionFill;
    use formo_core::model::display::DrawingLimits;
    for (normal, wide, up) in [
        ([0, 0, 1], false, false),
        ([0, 0, 1], true, false),
        ([1, 0, 0], false, true),
    ] {
        let mut doc = Document::default();
        let bind = |d: &mut Document| {
            d.bind_drawing(DrawingLimits {
                placements: 1,
                triangles: 100,
                edges: 100,
            })
            .unwrap();
        };
        bind(&mut doc);
        let apply = |doc: &mut Document, step: Value| {
            let req = json!({"version":1,"action":"apply","unit":"m","base":doc.status().revision,"steps":[step]});
            let reply = doc.execute(Access::OWNER, serde_json::from_value(req).unwrap());
            assert!(reply.ok, "{:?}", reply.error);
        };
        let thick = if wide { 2. } else { 0.48 };
        apply(&mut doc, json!({"op":"box","size":[3.,thick,1.]}));
        call(
            &mut doc,
            "apply",
            json!({"kind":"place","plane":{"origin":[500,0,500],"normal":normal}}),
            false,
            true,
        );
        call(
            &mut doc,
            "apply",
            json!({"kind":"fill","id":1,"pattern":"layers"}),
            false,
            true,
        );
        for (key, length, depth, height, count) in [
            ("brick_header", 110., 240., 60., 2.),
            ("brick_on_edge", 240., 60., 110., 1.),
            ("brick_rowlock", 60., 240., 110., 1.),
        ] {
            apply(
                &mut doc,
                json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
                    "pattern":key,"brick_mm":[240.,110.,60.,12.,10.],"joints":"double","mortar":true
                }}),
            );
            let bytes = doc.export_fm();
            let mut back = Document::from_fm(&bytes).unwrap();
            bind(&mut back);
            assert_eq!(bytes, back.export_fm());
            let mut seen = 0;
            for c in back.window_drawing().unwrap().clipped[&0].section_caps() {
                let aligned = up || key == "brick_rowlock" || !wide && key == "brick_header";
                assert_eq!(c.pattern == SectionFill::Cross, aligned, "{key}");
                assert_eq!(c.wythes, if wide { 0 } else { count as u8 });
                let side = 10. / (depth + 10.);
                let head = 10. / (length + 10.);
                let bed = 12. / (height + 12.);
                let gaps = if wide {
                    [head, bed]
                } else if up {
                    [side, bed]
                } else if aligned {
                    [side, head]
                } else {
                    [head, side]
                };
                assert_eq!(c.joint_widths, Some(gaps));
                let uv = c.uv.unwrap();
                for i in 1..3 {
                    let span = |k: usize| (c.points[i][k] - c.points[0][k]).abs() * 1000.;
                    let along = span(0) / (length + 10.);
                    let across = span(1) * count / 480.;
                    let mut expect = if wide {
                        [along, span(1) / (height + 12.)]
                    } else if up {
                        [across, span(2) / (height + 12.)]
                    } else if aligned {
                        [across, along]
                    } else {
                        [along, across]
                    };
                    if !aligned {
                        expect[1] /= 2.;
                    }
                    for j in 0..2 {
                        assert!(
                            ((uv[i][j] - uv[0][j]).abs() - expect[j]).abs() < 1e-4,
                            "{key} {uv:?} {expect:?}"
                        );
                    }
                }
                seen += 1;
            }
            assert_eq!(seen, 2);
        }
    }
}

#[test]
fn layer_hatch_brick_cells_follow_piece_size_and_cut_direction() {
    use formo_core::model::cuts::brick_cells;
    for (pattern, plan, up, course) in [
        ("hollow_brick", None, (3, 2), 180.),
        ("perforated_block", Some((8, 4)), (4, 1), 200.),
        ("concrete_brick", Some((3, 1)), (2, 1), 70.),
    ] {
        let h = serde_json::from_value(json!({"pattern":pattern})).unwrap();
        let a = brick_cells(h, false);
        assert_eq!(a.map(|c| (c.columns, c.rows)), plan);
        if let Some(c) = a {
            assert_eq!(c.joint_fraction, 10. / 260.);
        }
        let b = brick_cells(h, true).unwrap();
        assert_eq!((b.columns, b.rows), up);
        assert_eq!(b.joint_fraction, 10. / course);
    }
}

#[test]
fn layer_hatch_wall_width_sets_wythes_in_plan_and_upright_sections() {
    use formo_api::SectionFill;
    use formo_core::model::display::DrawingLimits;
    for (normal, up, axis) in [
        ([0, 0, 1], false, 0usize),
        ([0, 0, -1], false, 0),
        ([1, 0, 0], true, 0),
        ([-1, 0, 0], true, 0),
        ([0, 0, 1], false, 1),
        ([0, 1, 0], true, 1),
        ([0, -1, 0], true, 1),
    ] {
        let mut doc = Document::default();
        let bind = |d: &mut Document| {
            d.bind_drawing(DrawingLimits {
                placements: 2,
                triangles: 200,
                edges: 100,
            })
            .unwrap();
        };
        bind(&mut doc);
        let apply = |d: &mut Document, step: Value| {
            let req = json!({"version":1,"action":"apply","base":d.status().revision,"unit":"m","steps":[step]});
            let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
            assert!(reply.ok, "{:?}", reply.error);
        };
        let mut size = [0.22, 0.22, 1.2];
        size[axis] = 2.;
        apply(
            &mut doc,
            json!({"op":"box","origin":[-1,-1,0.3],"size":size}),
        );
        call(
            &mut doc,
            "apply",
            json!({"kind":"place","plane":{"origin":[-900,-900,800],"normal":normal}}),
            false,
            true,
        );
        call(
            &mut doc,
            "apply",
            json!({"kind":"fill","id":1,"pattern":"layers"}),
            false,
            true,
        );
        for pattern in [
            "brick",
            "hollow_brick",
            "perforated_block",
            "concrete_brick",
        ] {
            for (width, count, style) in [
                (105., 2., "single"),
                (210., 1., "single"),
                (65., 3., "single"),
                (105., 2., "double"),
                (210., 1., "double"),
                (65., 3., "double"),
            ] {
                apply(
                    &mut doc,
                    json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":pattern,"brick_mm":[240.,width,52.,8.,10.],"scale":2.,"joints":style}}),
                );
                let check = |d: &Document| {
                    let mut seen = 0;
                    for c in d.window_drawing().unwrap().clipped[&0].section_caps() {
                        assert_eq!(serde_json::to_value(c.key).unwrap(), pattern);
                        assert_eq!(
                            c.pattern,
                            if up {
                                SectionFill::Cross
                            } else {
                                SectionFill::Hatch
                            }
                        );
                        let uv = c.uv.unwrap();
                        if style == "double" {
                            assert_eq!(c.wythes, count as u8);
                            let side = (10. / (width + 10.)) as f32;
                            assert_eq!(
                                c.joint_widths,
                                Some(if up {
                                    [side, 8. / 60.]
                                } else {
                                    [10. / 250., side]
                                })
                            );
                            for p in uv {
                                let extent = if up { p[0] } else { 2. * p[1] };
                                assert!(extent.abs() < 1e-4 || (extent - count).abs() < 1e-4);
                            }
                        } else {
                            assert!(c.joint_widths.is_none());
                            assert_eq!(c.wythes, if pattern == "brick" { 0 } else { count as u8 });
                        }
                        for i in 1..3 {
                            let delta = |k: usize| (c.points[i][k] - c.points[0][k]).abs();
                            let across = delta(1 - axis) / 0.22 * count;
                            let expected = if up {
                                [across, delta(2) / 0.12]
                            } else {
                                [delta(axis) / 0.50, across * 0.5]
                            };
                            for k in 0..2 {
                                assert!(
                                    ((uv[i][k] - uv[0][k]).abs() - expected[k]).abs() < 1e-4,
                                    "{normal:?} axis {axis} {uv:?} {expected:?}"
                                );
                            }
                        }
                        seen += 1;
                    }
                    assert_eq!(seen, 2);
                };
                check(&doc);
                let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
                bind(&mut reopened);
                check(&reopened);
            }
        }
    }
}

#[test]
fn layer_hatch_offsets_follow_the_section_frame_and_do_not_move_the_model() {
    use formo_core::model::display::DrawingLimits;
    let mut doc = Document::default();
    let bind = |doc: &mut Document| {
        doc.bind_drawing(DrawingLimits {
            placements: 2,
            triangles: 100,
            edges: 100,
        })
        .unwrap()
    };
    bind(&mut doc);
    let apply = |doc: &mut Document, step: Value, ok: bool| {
        let before = (doc.status(), doc.export_fm());
        let req = json!({"version":1,"action":"apply","base":before.0.revision,"unit":"m","steps":[step]});
        let reply = doc.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert_eq!(reply.ok, ok, "{:?}", reply.error);
        if !ok {
            assert_eq!(before, (doc.status(), doc.export_fm()));
        }
    };
    apply(&mut doc, json!({"op":"box","size":[2,1,1]}), true);
    call(
        &mut doc,
        "apply",
        json!({"kind":"place","plane":{"origin":[0,0,500],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut doc,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"layers"}),
        false,
        true,
    );
    let step = |pattern: &str, offset: [f64; 2]| {
        json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
            "pattern":pattern,"ink":"layer","angle":0.,"scale":2.,"offset_mm":offset
        }})
    };
    let uv = |doc: &Document| {
        doc.window_drawing().unwrap().clipped[&0]
            .section_caps()
            .map(|c| (c.points, c.uv.unwrap()))
            .collect::<Vec<_>>()
    };
    for invalid in [
        json!([59, 40, 30, 0]),
        json!([601, 100, 65, 10]),
        json!([90, 91, 65, 10]),
        json!([240, 29, 65, 10]),
        json!([240, 115, 19, 10]),
        json!([240, 115, 65, -1]),
        json!([240, 115, 65, 8, 41]),
    ] {
        let mut cmd = step("brick", [0., 0.]);
        cmd["hatch"]["brick_mm"] = invalid;
        apply(&mut doc, cmd, false);
    }
    for (pattern, paper, width, height) in [
        ("tile", true, 0.15, 0.15),
        ("tile", false, 0.30, 0.30),
        ("parquet", false, 0.48, 0.48),
        ("wood_boards", false, 0.14, 0.14),
        ("roof_tile", false, 0.25, 0.30),
        ("tactile", false, 0.06, 0.1044),
        ("cobblestone", false, 0.12, 0.12),
        ("water", false, 0.36, 0.28),
    ] {
        let mut cmd = step(pattern, [0., 0.]);
        cmd["hatch"]["on_paper"] = json!(paper);
        apply(&mut doc, cmd, true);
        let bytes = doc.export_fm();
        let fm: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(fm["igz_format"], 25);
        assert_eq!(fm["scene"]["layers"][0]["hatch_on_paper"], paper);
        let mut back = Document::from_fm(&bytes).unwrap();
        bind(&mut back);
        assert_eq!(uv(&doc), uv(&back));
        assert!(!uv(&back).is_empty());
        for (p, tex) in uv(&back) {
            for i in 1..3 {
                for (axis, pitch) in [width, height].into_iter().enumerate() {
                    let span = p[i][axis] - p[0][axis];
                    let delta = tex[i][axis] - tex[0][axis];
                    assert!(
                        (span - delta * pitch * 2.).abs() < 1e-5,
                        "{pattern} {axis} {delta} {span}"
                    );
                }
            }
        }
        let mut old = fm.clone();
        old["igz_format"] = old["base_format"].take();
        old.as_object_mut().unwrap().remove("base_format");
        assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
        old["app_version"] = json!("0.6.3.2");
        old["scene"]["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
          "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
        let imported = Document::from_fm(&serde_json::to_vec(&old).unwrap()).unwrap();
        let upgraded: Value = serde_json::from_slice(&imported.export_fm()).unwrap();
        assert_eq!(upgraded["igz_format"], 25);
        assert_eq!(upgraded["scene"], old["scene"]);
        Document::from_fm(&imported.export_fm()).unwrap();
        old["scene"]["layers"][0]["hatch"] = Value::Null;
        assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
    }
    for (pattern, angle, brick, delta) in [
        ("brick", 0., Value::Null, [-0.1, 0.16875]),
        ("brick", 90., Value::Null, [1. / 12., 0.15]),
        (
            "brick",
            0.,
            json!([240., 115., 52., 8., 10.]),
            [-0.09, 0.15],
        ),
        ("brick", 90., json!([240., 115., 50., 10.]), [0.075, 0.1875]),
        ("grid", 0., json!([240., 115., 50., 10.]), [0.25, -0.3]),
        ("tile", 0., Value::Null, [-0.15, 0.125]),
        ("parquet", 90., Value::Null, [0.0625, 0.075]),
        ("steel", 0., Value::Null, [0., 0.]),
        ("glass", 45., Value::Null, [0., 0.]),
        ("diagonal", 0., Value::Null, [0., 0.]),
    ] {
        let configured = |offset| {
            let mut cmd = step(pattern, offset);
            cmd["hatch"]["angle"] = json!(angle);
            cmd["hatch"]["brick_mm"] = brick.clone();
            cmd
        };
        apply(&mut doc, configured([0., 0.]), true);
        let clean: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        assert!(clean["scene"]["layers"][0].get("hatch_offset").is_none());
        assert_eq!(clean["scene"]["layers"][0]["brick"], brick);
        let a = uv(&doc);
        assert!(!a.is_empty());
        apply(&mut doc, configured([45., -37.5]), true);
        let b = uv(&doc);
        assert_eq!(a.len(), b.len());
        for ((p, first), (q, next)) in a.iter().zip(&b) {
            assert_eq!(p, q);
            for (s, t) in first.iter().zip(next) {
                for i in 0..2 {
                    let diff = t[i] - s[i] - delta[i];
                    assert!((diff - diff.round()).abs() < 1e-5, "{pattern} {diff}");
                }
            }
        }
        let bytes = doc.export_fm();
        let fm: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            fm["scene"]["layers"][0]["hatch_offset"],
            json!([45., -37.5])
        );
        let mut back = Document::from_fm(&bytes).unwrap();
        bind(&mut back);
        assert_eq!(b, uv(&back));
        apply(&mut doc, step(pattern, [10001., 0.]), false);
    }
}

#[test]
fn layer_hatch_colors_round_trip_with_linked_and_fixed_sources() {
    let mut d = Document::default();
    let apply = |d: &mut Document, action: &str, steps: Value, ok: bool| {
        let prior = (d.status(), d.export_fm());
        let req = json!({"version":1,"action":action,"base":prior.0.revision,"steps":steps});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert_eq!(reply.ok, ok, "{reply:?}");
        if !ok {
            assert_eq!(prior, (d.status(), d.export_fm()));
            assert!(reply.events.is_empty());
        } else {
            assert_eq!(reply.events.len(), 1);
        }
    };
    let linked = json!({"op":"set_layer_hatch","name":"Layer 0","hatch":{
        "pattern":"brick","ink":"layer","ground":[0.1234,0.5,0.6543],"angle":60.,"scale":0.5}});
    let paint = json!({"op":"set_layer_color","name":"Layer 0","rgba":[255,153,0,204]});
    let original = d.export_fm();
    apply(&mut d, "apply", json!([linked, paint]), true);
    let first = d.export_fm();
    let data: Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(
        data["scene"]["layers"][0],
        json!({
        "name":"Layer 0","color":[1.,0.6,0.,0.8],"hatch":"brick","hatch_color":"layer",
        "hatch_ground":[0.1234,0.5,0.6543],"hatch_angle":60.,"hatch_scale":0.5})
    );
    apply(&mut d, "undo", json!([]), true);
    assert_eq!(d.export_fm(), original);
    apply(&mut d, "redo", json!([]), true);
    assert_eq!(d.export_fm(), first);
    let mut d = Document::from_fm(&first).unwrap();
    assert_eq!(d.export_fm(), first);
    let reset = json!({"op":"reset_layer_color","name":"Layer 0"});
    for (key, value) in [
        ("ink", json!([0., 1.1, 0.])),
        ("ground", json!([-0.01, 0., 0.])),
        ("pattern", json!("from_section")),
    ] {
        let mut bad = linked.clone();
        bad["hatch"][key] = value;
        apply(&mut d, "apply", json!([reset, bad]), false);
    }
    let mut fixed = linked.clone();
    fixed["hatch"]["ink"] = json!([0.1, 0.2, 0.3]);
    fixed["hatch"]["ground"] = json!("layer");
    apply(&mut d, "apply", json!([fixed, reset]), true);
    let bytes = d.export_fm();
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    let l = &data["scene"]["layers"][0];
    assert!(l.get("color").is_none());
    assert_eq!(l["hatch_color"], json!([0.1, 0.2, 0.3]));
    assert_eq!(l["hatch_ground"], "layer");
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

#[test]
fn layer_pen_clipped_chords_use_original_faces_even_without_hatches() {
    use formo_core::model::display::DrawingLimits;
    for reverse in [false, true] {
        let mut d = Document::default();
        let mut points = Vec::new();
        let mut faces = Vec::new();
        let mut tags = Vec::new();
        // An off-box panel and a hidden panel precede the surviving cuts.
        // The box also trims a chord from each face. The section itself has
        // no hatch, so its layer weights must work without any cap islands.
        let panels = [(-1, "Thin"), (0, "Hidden"), (1, "Thin"), (2, "Thick"),
                      (3, "Plain"), (4, ""), (5, "Bold")];
        let mut order = panels;
        if reverse {
            order.reverse();
        }
        for (x, layer) in order {
            let i = points.len();
            points.extend([[x, 0, 0], [x, 2, 0], [x, 2, 2], [x, 0, 2]]);
            if !layer.is_empty() {
                tags.push(json!({"face":faces.len(),"layer":layer}));
            }
            faces.push([[i, i+1, i+2, i+3]]);
        }
        let req = json!({"version":1,"unit":"m","action":"apply","base":d.status().revision,"steps":[
            {"op":"define_layer","name":"Thin"},
            {"op":"define_layer","name":"Thick"},
            {"op":"define_layer","name":"Plain"},
            {"op":"define_layer","name":"Bold"},
            {"op":"define_layer","name":"Hidden"},
            {"op":"build_mesh","mesh":{"points":points,"faces":faces},"attributes":{"faces":tags}}
        ]});
        let result = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(result.ok, "{result:?}");
        for (name, mm) in [("Thin",0.18),("Thick",0.70),("Bold",5.),("Layer 0",0.32)] {
            apply_layer_step(&mut d, json!({"op":"set_layer_pen","name":name,"pen":"cut","mm":mm}));
        }
        apply_layer_step(&mut d, json!({"op":"set_layer_pen","name":"Plain","pen":"normal","mm":0.8}));
        apply_layer_step(&mut d, json!({"op":"set_layer_state","name":"Hidden","visible":false}));
        for step in [
            json!({"kind":"box","lo":[-500,1100,-1000],"hi":[6000,1900,3000]}),
            json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}}),
            json!({"kind":"fill","id":2,"pattern":"layers"}),
        ] {
            call(&mut d, "apply", step, false, true);
        }
        let mut d = Document::from_fm(&d.export_fm()).unwrap();
        d.bind_drawing(DrawingLimits { placements: 2, triangles: 1024, edges: 1024 }).unwrap();
        let check = |d: &Document, enabled: bool| {
            let drawing = d.window_drawing().unwrap();
            let mesh = &drawing.clipped[&0];
            let mut found = [false; 5];
            let mut box_edges = 0;
            for (points, weight) in mesh.weighted_ink() {
                let [a,b] = points;
                assert!(a[0] == b[0] && (1.0..=5.0).contains(&a[0]));
                if a[2] == 1. && b[2] == 1. {
                    let i = a[0] as usize - 1;
                    found[i] = true;
                    let expected = if enabled { [0.4,1.4,1.,0.64,2.4][i] } else { 1. };
                    assert_eq!(weight, expected, "{points:?} reversed {reverse}");
                } else {
                    box_edges += 1;
                    assert_eq!(weight, 1., "box uses its own fill");
                }
            }
            assert_eq!(found, [true; 5]);
            assert!(box_edges > 0);
        };
        check(&d, true);
        call(&mut d, "apply", json!({"kind":"fill","id":2,"pattern":"solid"}), false, true);
        check(&d, false);
        call(&mut d, "undo", Value::Null, false, true);
        check(&d, true);
        call(&mut d, "redo", Value::Null, false, true);
        check(&d, false);
    }
}

#[test]
fn layer_hatch_and_palette_inherit_nearest_group_without_repainting_shared_definition() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    let run = |d: &mut Document, steps: Value| {
        let req = json!({"version":1,"action":"apply","unit":"m","base":d.status().revision,"steps":steps});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
    };
    run(
        &mut d,
        json!([
            {"op":"define_layer","name":"A"},
            {"op":"define_layer","name":"B"},
            {"op":"set_layer_color","name":"B","rgba":[255,0,0,255]},
            {"op":"set_layer_pen","name":"A","pen":"cut","mm":0.18},
            {"op":"set_layer_pen","name":"B","pen":"cut","mm":0.70},
            {"op":"set_layer_hatch","name":"A","hatch":{"pattern":"grid"}},
            {"op":"set_layer_hatch","name":"B","hatch":{"pattern":"brick","ink":"layer","ground":"layer"}},
            {"op":"box","as":"host","size":[1,1,1]},
            {"op":"make_component","target":{"ref":"host"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"host"},"origin":[2,0,0]}]},
            {"op":"instance","target":{"ref":"host"},"origin":[4,0,0]}
        ]),
    );
    let groups = |d: &Document| {
        serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"]["groups"].clone()
    };
    let items = groups(&d);
    run(
        &mut d,
        json!([{"op":"assign_layer","target":{"id":items[1]["uid"]},"layer":"B"}]),
    );
    let group = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[{"op":"group_objects","name":"Hall","ids":[items[1]["uid"],items[2]["uid"]]}]});
    let reply = d.execute_gesture(serde_json::from_value(group).unwrap());
    assert!(reply.ok, "{:?}", reply.error);
    let outer = groups(&d)[1]["uid"].clone();
    run(
        &mut d,
        json!([{"op":"assign_layer","target":{"id":outer},"layer":"A"}]),
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[0,0,500],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"layers"}),
        false,
        true,
    );
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    d.bind_drawing(DrawingLimits {
        placements: 10,
        triangles: 500,
        edges: 500,
    })
    .unwrap();
    let drawing = d.window_drawing().unwrap();
    let mut checked = 0;
    for (at, item) in drawing
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.definition.is_some())
    {
        let expected = ["Layer 0", "B", "A"][checked];
        assert_eq!(item.display_layer, expected);
        assert_eq!(item.definition, drawing.items[0].definition);
        assert_eq!(item.object.layer, None);
        let cut = &drawing.clipped[&at];
        assert!(!cut.caps.is_empty());
        assert!(!cut.ink.is_empty());
        assert!(cut.weighted_ink().all(|(_, scale)| scale == [1., 1.4, 0.4][checked]));
        for cap in cut.section_caps() {
            assert_eq!(
                cap.layer.map(|i| drawing.layers[i].name.as_str()),
                (checked != 0).then_some(expected)
            );
            if expected == "B" {
                let hatch = drawing.layers[cap.layer.unwrap()].hatch.unwrap();
                let (ink, ground) =
                    formo_core::model::cuts::hatch_colors(hatch, [1., 0., 0.], [0.; 3]);
                assert_eq!(ink, [0.7, 0., 0.]);
                assert_eq!(ground, [1., 0.75, 0.75]);
            }
        }
        checked += 1;
    }
    assert_eq!(checked, 3);
}

#[test]
fn layer_hatch_by_outer_contour_preserves_holes_and_mixed_face_layers() {
    use formo_api::HatchPattern;
    use formo_core::model::display::DrawingLimits;
    for reverse in [false, true] {
        let mut d = Document::default();
        let bind = |doc: &mut Document| {
            doc.bind_drawing(DrawingLimits {
                placements: 3,
                triangles: 200,
                edges: 200,
            })
            .unwrap()
        };
        bind(&mut d);
        let mut points = Vec::new();
        let mut faces = Vec::new();
        let mut tags = Vec::new();
        // A 4 x 3 shell with a 1 x 1 shaft and a separate 2 x 1 shell.
        // On the first only the two long sides are tagged. The inner ring
        // stays a hole even though its faces have a different style.
        for (x, y, w, h, finish) in [(0, 0, 4, 3, true), (1, 1, 1, 1, false), (5, 0, 2, 1, false)] {
            let base = points.len();
            for z in [0, 2] {
                points.extend([[x, y, z], [x + w, y, z], [x + w, y + h, z], [x, y + h, z]]);
            }
            for i in 0..4 {
                let (a, b) = (base + i, base + (i + 1) % 4);
                faces.push([[a, b, b + 4, a + 4]]);
                tags.push(finish && i % 2 == 0);
            }
        }
        if reverse {
            faces.reverse();
            tags.reverse();
        }
        let attrs=tags.iter().enumerate().filter(|(_,b)|**b).map(|(face,_)|json!({"face":face,"layer":"Skin","material":"Front","back_material":"Back"})).collect::<Vec<_>>();
        let req = json!({"version":1,"unit":"m","action":"apply","base":d.status().revision,"steps":[
            {"op":"define_layer","name":"Skin"},
            {"op":"define_material","name":"Front","rgb":[50,40,20]},
            {"op":"define_material","name":"Back","rgb":[170,70,160]},
            {"op":"build_mesh","mesh":{"points":points,"faces":faces},"attributes":{"faces":attrs}},
            {"op":"set_layer_hatch","name":"Skin","hatch":{"pattern":"brick","angle":30.,"scale":1.5}},
            {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"grid"}}
        ]});
        let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
        call(
            &mut d,
            "apply",
            json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}}),
            false,
            true,
        );
        call(
            &mut d,
            "apply",
            json!({"kind":"fill","id":1,"pattern":"layers"}),
            false,
            true,
        );
        let saved = d.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        bind(&mut reopened);
        for doc in [&d, &reopened] {
            let drawing = doc.window_drawing().unwrap();
            let mut area = [0f32; 2];
            for (_, [a, b, c], _, uv, pattern) in drawing.clipped[&0].painted_caps() {
                let index = usize::from(a[0] > 4.);
                assert_eq!(
                    pattern,
                    Some([HatchPattern::Brick, HatchPattern::Grid][index])
                );
                assert!(uv.unwrap().iter().flatten().all(|v| v.is_finite()));
                area[index] +=
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.;
            }
            assert_eq!(area, [11., 2.]);
            assert_eq!(doc.export_fm(), saved);
        }
    }
}

#[test]
fn section_motion_keeps_identity_frames_and_neighboring_box() {
    use formo_core::model::cuts::Shape;
    let mut d = Document::default();
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[100,0,1000],"normal":[0,0,1]}}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"rename","id":1,"name":"Upper level","symbol":"A"}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"cross"}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"box","lo":[-1000,-1000,-1000],"hi":[2000,3000,4000]}),
        false,
        true,
    );
    let before = d.export_fm();
    let original = d.sections().to_vec();
    let translate = json!({"kind":"translate","id":1,"delta":[400,250,500]});
    let turn = json!({"kind":"rotate","id":1,"axis":[-1,0,0],"pivot":[500,250,1000],"degrees":90});
    for bad in [
        json!({"kind":"translate","id":2,"delta":[1,0,0]}),
        json!({"kind":"translate","id":1,"delta":[0,0,0]}),
        json!({"kind":"translate","id":1,"delta":[1.234e14,0,0]}),
        json!({"kind":"rotate","id":1,"axis":[0,0,0],"pivot":[0,0,0],"degrees":90}),
        json!({"kind":"rotate","id":1,"axis":"x","pivot":[0,0,0],"degrees":360}),
    ] {
        call(&mut d, "apply", bad, false, false);
    }
    call(&mut d, "preview", translate.clone(), false, true);
    call(&mut d, "apply", translate, false, true);
    let moved = d.export_fm();
    let Shape::Plane { plane, .. } = d.sections()[0].shape else {
        panic!()
    };
    assert_eq!(plane.origin, [0.5, 0.25, 1.5]);
    call(&mut d, "preview", turn.clone(), false, true);
    call(&mut d, "apply", turn, false, true);
    let after = d.export_fm();
    let mut expected = original.clone();
    let Shape::Plane { plane, .. } = &mut expected[0].shape else {
        panic!()
    };
    plane.origin = [0.5, 0.75, 1.];
    plane.normal = [0., 1., 0.];
    assert_eq!(d.sections(), expected);
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), moved);
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), before);
    for file in [&moved, &after] {
        call(&mut d, "redo", Value::Null, false, true);
        assert_eq!(&d.export_fm(), file);
    }
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.sections(), expected);
    call(
        &mut reopened,
        "apply",
        json!({"kind":"translate","id":1,"delta":[500,0,0]}),
        false,
        true,
    );
    let Shape::Plane { plane, .. } = reopened.sections()[0].shape else {
        panic!()
    };
    assert_eq!(plane.origin, [1., 0.75, 1.]);
}

#[test]
fn section_fill_keeps_shafts_open_and_measured_geometry_intact() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    d.bind_drawing(DrawingLimits {
        placements: 4,
        triangles: 200,
        edges: 200,
    })
    .unwrap();
    let steps = json!([
        {"op":"polygon","as":"a","vertices":[[0,0],[4000,0],[4000,4000],[0,4000]],"holes":[[[1000,1000],[1000,3000],[3000,3000],[3000,1000]]]},
        {"op":"extrude","target":{"ref":"a"},"height":2000},
        {"op":"add_dimension","target":{"ref":"a"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}
    ]);
    let req =
        json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
    let reply = d.execute(Access::OWNER, serde_json::from_value(req).unwrap());
    assert!(reply.ok, "{reply:?}");
    let data = d.export_fm();
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}}),
        false,
        true,
    );
    let view = d.window_drawing().unwrap();
    let area: f32 = view.clipped[&0]
        .caps
        .iter()
        .map(|(_, [a, b, c])| {
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.
        })
        .sum();
    assert!((area - 12.).abs() < 1e-5, "{area}");
    let saved = d.export_fm();
    let original_caps = view.clipped[&0].caps.clone();
    let style = json!({"kind":"appearance","id":1,"color":[130,5,2],"spacing":80});
    call(&mut d, "apply", style, false, true);
    let styled = d.window_drawing().unwrap();
    let mesh = &styled.clipped[&0];
    assert_eq!(mesh.caps, original_caps);
    assert_eq!(mesh.styled_caps().count(), mesh.caps.len());
    for (_, pts, color, uv) in mesh.styled_caps() {
        assert_eq!(color, Some([130, 5, 2]));
        let uv = uv.unwrap();
        for i in 1..3 {
            let distance = (pts[i][0] - pts[0][0]).hypot(pts[i][1] - pts[0][1]);
            let cycles = (uv[i][0] - uv[0][0]).hypot(uv[i][1] - uv[0][1]);
            assert!((distance - cycles * 0.08).abs() < 1e-5);
        }
    }
    call(&mut d, "undo", Value::Null, false, true);
    let revision = d.status().revision;
    d.with_section_drawing(
        formo_api::SectionEdit::Translate {
            id: 1,
            delta: [0., 0., 0.25],
        },
        |preview, _| {
            let caps = &preview.clipped[&0].caps;
            assert!(!caps.is_empty());
            assert!(caps.iter().flat_map(|(_, tri)| tri).all(|p| p[2] == 1.25));
        },
    )
    .unwrap();
    assert_eq!(d.status().revision, revision);
    assert_eq!(d.export_fm(), saved);
    assert!(d.window_drawing().unwrap().clipped[&0]
        .caps
        .iter()
        .flat_map(|(_, tri)| tri)
        .all(|p| p[2] == 1.));
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), data);
}

#[test]
fn clips_are_admitted_before_commit_and_keep_original_geometry() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    let steps = json!([{"op":"rectangle","as":"a","size":[2000,2000]},{"op":"extrude","target":{"ref":"a"},"height":2000}]);
    let req =
        json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
    assert!(
        d.execute(Access::OWNER, serde_json::from_value(req).unwrap())
            .ok
    );
    let mut small = Document::from_fm(&d.export_fm()).unwrap();
    small
        .bind_drawing(DrawingLimits {
            placements: 1,
            triangles: 12,
            edges: 12,
        })
        .unwrap();
    let plane = json!({"kind":"place","plane":{"origin":[0,0,1000],"normal":[0,0,1]}});
    call(&mut small, "apply", plane.clone(), false, false);
    assert!(small.sections().is_empty());
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    d.bind_drawing(DrawingLimits {
        placements: 4,
        triangles: 128,
        edges: 128,
    })
    .unwrap();
    call(&mut d, "apply", plane, false, true);
    let before = d.window_drawing().unwrap();
    let clipped = &before.clipped[&0];
    assert!(!clipped.ink.is_empty());
    assert_eq!(clipped.caps.len(), 2);
    assert_eq!(
        before.cuts.segment([[0., 0., 0.], [0., 0., 2.]]),
        Some([[0., 0., 0.], [0., 0., 1.]])
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"box","lo":[-100,-100,-100],"hi":[1000,3000,3000]}),
        false,
        true,
    );
    let after = d.window_drawing().unwrap();
    let c = &after.clipped[&0];
    assert!(c.caps.iter().any(|(_, t)| t.iter().all(|p| p[0] == 1.)));
    assert!(c.caps.iter().any(|(_, t)| t.iter().all(|p| p[2] == 1.)));
    for (_, t) in &c.caps {
        assert!(t.iter().all(|p| p[0] <= 1. && p[2] <= 1.));
    }
    for (_, t) in &c.faces {
        assert!(t.iter().all(|p| p[0] <= 1. && p[2] <= 1.));
    }
    assert_eq!(after.definitions[0].triangles.len(), 12);
    let before = d.export_fm();
    let status = d.status();
    let face = |value| formo_api::SectionEdit::Face {
        id: 2,
        face: 1,
        value,
    };
    d.with_section_drawing(face(0.75), |draft, _| {
        let clipped = &draft.clipped[&0];
        assert!(clipped
            .caps
            .iter()
            .any(|(_, t)| t.iter().all(|p| p[0] == 0.75)));
        assert!(clipped
            .caps
            .iter()
            .any(|(_, t)| t.iter().all(|p| p[2] == 1.)));
        assert!(clipped
            .faces
            .iter()
            .flat_map(|(_, t)| t)
            .all(|p| p[0] <= 0.75 && p[2] <= 1.));
    })
    .unwrap();
    assert!(d.with_section_drawing(face(-0.095), |_, _| ()).is_err());
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), before);
    assert_eq!(d.window_drawing().unwrap().clipped[&0].caps, c.caps);
}
#[test]
fn section_appearance_is_per_cut_atomic_and_keeps_legacy_defaults() {
    let mut d = Document::default();
    call(
        &mut d,
        "apply",
        json!({"kind":"place","plane":{"origin":[1,2,1000],"normal":[1,1,2]}}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"box","lo":[0,0,0],"hi":[2000,2000,2000]}),
        false,
        true,
    );
    let legacy = d.export_fm();
    let before = json!(d.sections());
    assert!(before[0].get("spacing").is_none() && before[1].get("color").is_none());
    let style = json!({"kind":"appearance","id":1,"color":[12,85,230],"spacing":80});
    call(&mut d, "preview", style.clone(), false, true);
    call(&mut d, "apply", style, false, true);
    let styled = d.export_fm();
    let sections = json!(d.sections());
    assert_eq!(sections[0]["color"], json!([12, 85, 230]));
    assert_eq!(sections[0]["spacing"], json!(0.08));
    assert_eq!(sections[1], before[1]);
    for (id, spacing) in [(1, 0), (1, -1), (3, 50)] {
        call(
            &mut d,
            "apply",
            json!({"kind":"appearance","id":id,"spacing":spacing}),
            false,
            false,
        );
    }
    call(&mut d, "undo", Value::Null, false, true);
    assert_eq!(d.export_fm(), legacy);
    call(&mut d, "redo", Value::Null, false, true);
    assert_eq!(d.export_fm(), styled);
    let mut loaded = Document::from_fm(&styled).unwrap();
    assert_eq!(loaded.sections(), d.sections());
    call(
        &mut loaded,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"cross"}),
        false,
        true,
    );
    call(
        &mut loaded,
        "apply",
        json!({"kind":"appearance","id":2,"color":[210,100,10]}),
        false,
        true,
    );
    let saved = json!(loaded.sections());
    assert_eq!(saved[0]["color"], sections[0]["color"]);
    assert_eq!(saved[0]["spacing"], sections[0]["spacing"]);
    assert_eq!(saved[1]["color"], json!([210, 100, 10]));
    assert!(saved[1].get("spacing").is_none());
    let mut invalid: Value = serde_json::from_slice(&styled).unwrap();
    for value in [json!(0), json!(-0.3), json!(1e120)] {
        invalid["scene"]["sections"][0]["spacing"] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    call(
        &mut loaded,
        "apply",
        json!({"kind":"appearance","id":1}),
        false,
        true,
    );
    let cleared = json!(loaded.sections());
    assert!(cleared[0].get("spacing").is_none() && cleared[0].get("color").is_none());
    assert_eq!(cleared[0]["pattern"], "cross");
    assert_eq!(cleared[1], saved[1]);
}

#[test]
fn section_history_box_ids_and_file_proof() {
    let mut d = Document::default();
    let plane = json!({"kind":"place","plane":{"origin":[1,2,1000],"normal":[1,1,2]}});
    call(&mut d, "preview", plane.clone(), false, true);
    call(&mut d, "apply", plane, false, true);
    let bounds = json!({"kind":"box","lo":[0,0,0],"hi":[2000,2000,2000]});
    call(&mut d, "apply", bounds.clone(), false, true);
    call(&mut d, "apply", bounds, false, true);
    assert_eq!(
        d.sections().iter().map(|s| s.active).collect::<Vec<_>>(),
        vec![true, false, true]
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"activate","id":2,"active":true}),
        false,
        true,
    );
    for face in 0..6 {
        call(
            &mut d,
            "apply",
            json!({"kind":"face","id":2,"face":face,"value":if face%2==0 {500}else{1500}}),
            false,
            true,
        );
    }
    call(
        &mut d,
        "apply",
        json!({"kind":"face","id":2,"face":1,"value":501}),
        false,
        false,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"reverse","id":2}),
        false,
        false,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"reverse","id":1}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"rename","id":1,"name":"立面","symbol":"B"}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"fill","id":1,"pattern":"cross"}),
        false,
        true,
    );
    call(
        &mut d,
        "apply",
        json!({"kind":"frame","id":2,"shown":false}),
        false,
        true,
    );
    let data = d.export_fm();
    let mut loaded = Document::from_fm(&data).unwrap();
    assert_eq!(loaded.sections(), d.sections());
    assert_eq!(loaded.export_fm(), data);
    let remove = json!({"kind":"remove","id":2});
    call(&mut loaded, "apply", remove.clone(), false, false);
    call(&mut loaded, "apply", remove, true, true);
    call(&mut loaded, "undo", Value::Null, false, true);
    assert_eq!(loaded.export_fm(), data);
    call(&mut loaded, "redo", Value::Null, false, false);
    call(&mut loaded, "redo", Value::Null, true, true);
    assert_eq!(loaded.sections().len(), 2);
}
