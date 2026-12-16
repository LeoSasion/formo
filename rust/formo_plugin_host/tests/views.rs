// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise import-free callbacks with the published Rust Model Info guest.
use formo_api::viewport::{CameraFrame, Layout, Projection, Rect};
use formo_plugin_host::{view::*, Entry, Registry};
use serde_json::json;

const NAME: &str = "formo.info.view";
const TOPICS: [Topic; 6] = [
    Topic::Camera,
    Topic::Selection,
    Topic::Tool,
    Topic::Pointer,
    Topic::Scene,
    Topic::Environment,
];
fn registry() -> Registry {
    Registry::load(&[std::env::var_os("FORMO_INFO_WASM").unwrap().into()]).unwrap()
}
fn key() -> ViewKey {
    ViewKey {
        document: "d".into(),
        session: 90,
        revision: "r0".into(),
        viewport: 10,
        view_version: 1,
    }
}
fn filter() -> ViewFilter {
    ViewFilter {
        version: VERSION,
        topics: TOPICS.to_vec(),
    }
}
fn fields() -> Fields {
    let id = std::array::from_fn(|i| if i % 5 == 0 { 1. } else { 0. });
    let frame = Rect {
        origin: [10., 10.],
        size: [680., 540.],
    };
    Fields {
        camera: Some(CameraFrame {
            kind: Projection::Orthographic,
            view: id,
            projection: id,
            world_to_clip: id,
            near_m: 0.01,
            far_m: 100.,
            fov_y_radians: 0.8,
            lens_shift: [0.; 2],
            pan_shift: [0.; 2],
            sensor_mm: None,
            layout: Layout {
                window_origin: [0.; 2],
                pixels_per_point: 1.5,
                pane: frame,
                projection: frame,
                frame,
                clip: frame,
            },
        }),
        selection: Some(Selection {
            count: 2,
            ids: vec!["x".into(), "y".into()],
        }),
        tool: Some(ActiveTool {
            label: "Select".into(),
            plugin: None,
        }),
        pointer: Some(Cursor {
            point: None,
            primary: false,
        }),
        scene: Some(Scene { active: None }),
        environment: Some(Environment {
            edges: true,
            grid: true,
            axes: false,
            monochrome: false,
            sky: None,
            ground: None,
            fog: None,
            shadow_vector: None,
            shadow_darkness: None,
        }),
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn separate_discovery_capabilities_and_scope() {
    let reg = registry();
    for entry in [Entry::Cli, Entry::Mcp, Entry::Workbench] {
        assert!(reg.tool(entry, true, NAME).is_none());
        assert!(!reg.tools(entry, false).any(|s| s["name"] == NAME));
        assert_eq!(
            reg.prepare(
                entry,
                true,
                NAME,
                json!({"action":"query","arguments":filter()})
            )
            .err()
            .unwrap()
            .code,
            "plugin_command"
        );
        let views = reg.view_observers(entry).collect::<Vec<_>>();
        if entry == Entry::Workbench {
            assert_eq!(views.len(), 1);
            assert_eq!(views[0]["name"], NAME);
            assert_eq!(views[0]["_meta"]["formo/execution"], "view_observer");
            assert_eq!(views[0]["_meta"]["formo/permissions"], json!(["view_read"]));
            assert_eq!(views[0]["inputSchema"], ViewFilter::schema());
        } else {
            assert!(views.is_empty());
            assert!(reg
                .subscribe_view(entry, NAME, "d", 90, filter(), &TOPICS)
                .is_err());
        }
    }
    let entry = Entry::Workbench;
    assert!(reg
        .subscribe_view(entry, "formo.info.activity", "d", 90, filter(), &TOPICS)
        .is_err());
    assert!(reg
        .subscribe_view(entry, NAME, "d", 90, filter(), &TOPICS[1..])
        .is_err());
    for (version, topics) in [
        (2, vec![Topic::Tool]),
        (1, vec![]),
        (1, vec![Topic::Tool, Topic::Tool]),
    ] {
        assert!(reg
            .subscribe_view(
                entry,
                NAME,
                "d",
                90,
                ViewFilter { version, topics },
                &TOPICS
            )
            .is_err());
    }
    let limited = ViewFilter {
        version: VERSION,
        topics: vec![Topic::Selection],
    };
    let mut sub = reg
        .subscribe_view(entry, NAME, "d", 90, limited, &TOPICS)
        .unwrap();
    let mut only = Fields {
        selection: fields().selection,
        ..Fields::default()
    };
    let first = sub
        .poll(key(), only.clone(), &[Topic::Selection], false)
        .unwrap()
        .unwrap();
    assert_eq!(first.output["selected"], 2);
    assert_eq!(first.output["topics"], json!(["selection"]));
    assert!(first.output["tool"].is_null());
    only.tool = fields().tool;
    assert!(sub.poll(key(), only, &TOPICS, false).is_err());
    assert_eq!(
        sub.poll(key(), fields(), &TOPICS, false).unwrap_err().code,
        "cancelled"
    );
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn transient_sequence_deltas_pane_change_and_resync() {
    let reg = registry();
    let mut sub = reg
        .subscribe_view(Entry::Workbench, NAME, "d", 90, filter(), &TOPICS)
        .unwrap();
    let mut id = key();
    let mut current = fields();
    let first = sub
        .poll(id.clone(), current.clone(), &TOPICS, false)
        .unwrap()
        .unwrap();
    assert!(first.snapshot);
    assert_eq!(first.sequence, 1);
    assert_eq!(first.changed, TOPICS);
    assert_eq!(first.output["projection"], "orthographic");
    assert_eq!(first.output["tool"], "Select");
    assert_eq!(first.output["inside"], false);
    id.revision = "r1".into();
    assert!(sub
        .poll(id.clone(), current.clone(), &TOPICS, false)
        .unwrap()
        .is_none());
    id.view_version += 1;
    current.camera.as_mut().unwrap().pan_shift[0] = 0.2;
    current.pointer = Some(Cursor {
        point: Some([30., 100.]),
        primary: true,
    });
    let next = sub
        .poll(id.clone(), current.clone(), &TOPICS, false)
        .unwrap()
        .unwrap();
    assert_eq!(next.key, id);
    assert_eq!(next.sequence, 2);
    assert!(!next.snapshot);
    assert_eq!(next.changed, [Topic::Camera, Topic::Pointer]);
    assert_eq!(next.output["inside"], true);
    current.environment.as_mut().unwrap().grid = false;
    current.scene.as_mut().unwrap().active = Some("scene".into());
    current.tool.as_mut().unwrap().plugin = Some("plugin.tool".into());
    let next = sub
        .poll(id.clone(), current.clone(), &TOPICS, false)
        .unwrap()
        .unwrap();
    assert_eq!(
        next.changed,
        [Topic::Tool, Topic::Scene, Topic::Environment]
    );
    assert_eq!(next.output["tool"], "plugin.tool");
    assert_eq!(next.output["grid"], false);
    id.viewport += 1;
    id.view_version = 1;
    let pane = sub
        .poll(id.clone(), current.clone(), &TOPICS, false)
        .unwrap()
        .unwrap();
    assert!(pane.snapshot);
    let all = sub
        .poll(id.clone(), current.clone(), &TOPICS, true)
        .unwrap()
        .unwrap();
    assert!(all.snapshot);
    assert_eq!(all.sequence, 5);
    current.camera.as_mut().unwrap().pan_shift[0] = 0.;
    assert_eq!(
        sub.poll(id, current, &TOPICS, false).unwrap_err().code,
        "conflict"
    );
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn stopped_instances_cannot_be_reused() {
    let reg = registry();
    let open = || {
        reg.subscribe_view(Entry::Workbench, NAME, "d", 90, filter(), &TOPICS)
            .unwrap()
    };
    for mode in 0..7 {
        let mut sub = open();
        let mut id = key();
        let mut frame = fields();
        let mut topics = &TOPICS[..];
        match mode {
            0 => id.session += 1,
            1 => id.document = "other".into(),
            2 => topics = &TOPICS[1..],
            3 => frame.selection.as_mut().unwrap().ids = vec!["k".into(); MAX_SELECTION + 1],
            4 => sub.cancellation().cancel(),
            5 => frame.environment.as_mut().unwrap().shadow_darkness = Some(f32::NAN),
            _ => reg.unload("formo.info").unwrap(),
        }
        assert!(sub.poll(id, frame, topics, false).is_err());
        assert_eq!(
            sub.poll(key(), fields(), &TOPICS, false).unwrap_err().code,
            "cancelled"
        );
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn bounded_selection_and_reused_guest() {
    let reg = registry();
    let mut sub = reg
        .subscribe_view(Entry::Workbench, NAME, "d", 90, filter(), &TOPICS)
        .unwrap();
    let mut current = fields();
    current.selection = Some(Selection {
        count: 100_000,
        ids: (0..MAX_SELECTION).map(|i| format!("{i:0256}")).collect(),
    });
    let mut id = key();
    for i in 1..=16 {
        id.view_version = i;
        current.camera.as_mut().unwrap().pan_shift[0] = 0.01 * i as f32;
        let next = sub
            .poll(id.clone(), current.clone(), &TOPICS, false)
            .unwrap()
            .unwrap();
        assert_eq!(next.sequence, i);
        assert_eq!(next.output["selected"], 100_000);
    }
}

/// Absolute new capability cost. Registration starts with a loaded module.
/// Each sample measures the whole batch. Print every trial in execution order.
#[test]
#[ignore = "release-only, requires FORMO_INFO_WASM"]
fn measure_view_notifications() {
    use std::time::Instant;
    if cfg!(debug_assertions) {
        return;
    }
    for i in 1..=9 {
        let begin = Instant::now();
        let reg = registry();
        let load_ns = begin.elapsed().as_nanos();
        for mode in ["camera", "all", "bounded"] {
            let mut state = fields();
            let mut filter = filter();
            if mode == "camera" {
                state = Fields {
                    camera: state.camera,
                    ..Default::default()
                };
                filter.topics = vec![Topic::Camera];
            }
            if mode == "bounded" {
                state.selection = Some(Selection {
                    count: 100_000,
                    ids: (0..MAX_SELECTION).map(|j| format!("{j:0256}")).collect(),
                });
            }
            let initial_bytes = serde_json::to_vec(&state).unwrap().len();
            let mut id = key();
            let start = Instant::now();
            let mut observer = reg
                .subscribe_view(Entry::Workbench, NAME, "d", 90, filter, &TOPICS)
                .unwrap();
            let initial = observer
                .poll(id.clone(), state.clone(), &TOPICS, false)
                .unwrap()
                .unwrap();
            let start_ns = start.elapsed().as_nanos();
            assert_eq!(initial.sequence, 1);
            let run = Instant::now();
            for n in 2..=61 {
                id.view_version = n;
                state.camera.as_mut().unwrap().pan_shift[0] = n as f32 * 0.001;
                let delivered = observer
                    .poll(id.clone(), state.clone(), &TOPICS, false)
                    .unwrap()
                    .unwrap();
                assert_eq!(delivered.changed, [Topic::Camera]);
                assert_eq!(delivered.sequence, n);
                assert_eq!(delivered.output["projection"], "orthographic");
            }
            let send_ns = run.elapsed().as_nanos();
            let idle = Instant::now();
            for _ in 0..60 {
                assert!(observer
                    .poll(id.clone(), state.clone(), &TOPICS, false)
                    .unwrap()
                    .is_none());
            }
            let idle_ns = idle.elapsed().as_nanos();
            println!(
                "VIEW_TRIAL {}",
                json!({"trial":i,"case":mode,"initial_fields_bytes":initial_bytes,"load_module_ns":load_ns,
                "subscribe_and_snapshot_ns":start_ns,"deliver_60_ns":send_ns,"same_60_ns":idle_ns})
            );
        }
    }
}
