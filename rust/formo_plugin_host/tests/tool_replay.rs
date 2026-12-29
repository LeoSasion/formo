// SPDX-License-Identifier: GPL-3.0-or-later
//! Black-box tests of a real compiled plugin. No guest implementation is
//! linked here. The only interface is the same public one as the workbench.
use formo_plugin_host::{
    Cancellation, Entry, InferenceKind, InputPoint, Modifiers, Pick, PickKind, Pointer,
    PointerPhase, Registry, ToolContext, ToolEvent, ToolSession, ToolStep,
};
use serde_json::json;

const NAME: &str = "formo.tools.wall";

fn registry() -> Registry {
    Registry::load(&[std::env::var_os("FORMO_WALL_TOOL_WASM").unwrap().into()]).unwrap()
}

fn ctx() -> ToolContext {
    ToolContext {
        document_id: "doc-1".into(),
        revision: "rev-7".into(),
        path: vec![],
    }
}

fn pointer(x: f64, y: f64, phase: PointerPhase) -> ToolEvent {
    let hit = Pick {
        key: "face-x".into(),
        kind: PickKind::Face,
        target: None,
    };
    let endpoint = InputPoint {
        kind: InferenceKind::Endpoint,
        world: [x, y, 1.5],
        normal: [0., 0., 1.],
        source: Some(Pick {
            key: "edge-y".into(),
            kind: PickKind::Edge,
            target: None,
        }),
        edge: Some([[x, y, 1.5], [x, y, 2.5]]),
    };
    ToolEvent::pointer(
        phase,
        Pointer {
            point: Some(endpoint),
            hit: Some(hit),
            ..Default::default()
        },
    )
}

fn baseline(reg: &Registry, writable: bool) -> ToolSession<'_> {
    let mut s = reg
        .activate_tool(NAME, ctx(), json!({"name":"自定义墙"}), writable)
        .unwrap();
    assert!(s.feedback().segments.is_empty());
    for event in [
        pointer(1., 2., PointerPhase::Click),
        pointer(1.5, 3., PointerPhase::Move),
        ToolEvent::Key {
            key: "Y".into(),
            pressed: true,
            modifiers: Modifiers::default(),
        },
        ToolEvent::Text {
            text: "3.75m".into(),
        },
    ] {
        assert!(matches!(
            s.event(&ctx(), event, writable),
            Ok(ToolStep::Preview)
        ));
    }
    assert_eq!(s.feedback().segments.len(), 12);
    assert_eq!(s.feedback().segments[0], [[1., 2., 1.5], [1., 5.75, 1.5]]);
    assert_eq!(s.feedback().handles.len(), 2);
    assert_eq!(s.feedback().snaps.len(), 2);
    s
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn locked_snapped_and_numeric_input_invokes_the_same_command_once() {
    let reg = registry();
    let mut s = baseline(&reg, true);
    let handle = ToolEvent::pointer(
        PointerPhase::Click,
        Pointer {
            handle: Some("thickness".into()),
            ..Default::default()
        },
    );
    assert!(matches!(
        s.event(&ctx(), handle, true),
        Ok(ToolStep::Preview)
    ));
    s.event(&ctx(), ToolEvent::Length { metres: 0.25 }, true)
        .unwrap();
    assert_eq!(s.feedback().segments[6][0], [0.75, 5.75, 1.5]);
    let ToolStep::Submit { arguments, request } =
        s.event(&ctx(), ToolEvent::Confirm, true).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        arguments,
        json!({
            "name":"自定义墙","start_mm":[1000.,2000.,1500.],"end_mm":[1000.,5750.,1500.],
            "height_mm":3000.,"thickness_mm":250.
        })
    );
    assert_eq!(request.steps.len(), 3);
    for entry in [Entry::Workbench, Entry::Cli, Entry::Mcp] {
        let spec = reg.tool(entry, true, NAME).unwrap();
        assert_eq!(spec["_meta"]["formo/tool"]["options"]["type"], "object");
        assert_eq!(spec["_meta"]["formo/tool"]["session_version"], 2);
        let other = reg
            .plan(
                entry,
                true,
                NAME,
                json!({
                    "action":"apply","base":"rev-7","arguments":arguments
                }),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&other).unwrap(),
            serde_json::to_vec(&request).unwrap()
        );
    }
    assert!(!s.active());
    assert!(matches!(s.event(&ctx(),ToolEvent::Confirm,true),Err(e) if e.code=="tool_closed"));
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn invalid_dimensions_never_submit_a_partial_length_or_previous_preview() {
    let reg = registry();
    let text = |s: &str| ToolEvent::Text { text: s.into() };
    let key = |k: &str| ToolEvent::Key {
        key: k.into(),
        pressed: true,
        modifiers: Modifiers::default(),
    };
    for (input, backspaces) in [
        (vec![text("-"), text("250")], 4),
        (vec![text("1"), text("e"), text("3")], 3),
        (vec![text("-250")], 4),
        (vec![text(&"0".repeat(31)), text("1"), text("2")], 1),
        (vec![ToolEvent::Length { metres: -0.25 }], 1),
    ] {
        let mut tool = reg.activate_tool(NAME, ctx(), json!({}), true).unwrap();
        for event in [
            pointer(0., 0., PointerPhase::Click),
            pointer(1., 1., PointerPhase::Move),
            key("Y"),
            text("y"),
        ]
        .into_iter()
        .chain(input)
        .chain([ToolEvent::Confirm, pointer(1., 1., PointerPhase::Click)])
        {
            assert!(matches!(
                tool.event(&ctx(), event, true),
                Ok(ToolStep::Preview)
            ));
        }
        assert!(tool.feedback().segments.is_empty());
        for _ in 0..backspaces {
            tool.event(&ctx(), key("Backspace"), true).unwrap();
        }
        tool.event(&ctx(), text("25cm"), true).unwrap();
        let ToolStep::Submit { arguments, .. } =
            tool.event(&ctx(), ToolEvent::Confirm, true).unwrap()
        else {
            panic!("valid correction must submit")
        };
        assert_eq!(arguments["end_mm"], json!([0., 250., 1500.]));
    }
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn host_can_interrupt_activation_a_callback_and_its_confirmed_plan() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    let reg = registry();
    let options = json!({});
    // Include the input and run exports. A check only at the return from
    // activation or from a complete event would miss these interruptions.
    for at in [1, 5] {
        let stop = Cancellation::default();
        let calls = AtomicUsize::new(0);
        let control = || {
            if calls.fetch_add(1, Relaxed) + 1 == at {
                stop.cancel();
            }
            stop.check()
        };
        let result =
            reg.activate_tool_checked(NAME, ctx(), options.clone(), true, vec![], &control);
        assert!(matches!(result, Err(e) if e.code == "cancelled"));
        assert_eq!(calls.load(Relaxed), at);
    }

    let confirm = |reg: &Registry, at| {
        let stop = Cancellation::default();
        let calls = AtomicUsize::new(0);
        let cutoff = AtomicUsize::new(usize::MAX);
        let control = || {
            if calls.fetch_add(1, Relaxed) + 1 == cutoff.load(Relaxed) {
                stop.cancel();
            }
            stop.check()
        };
        let mut session = reg
            .activate_tool_checked(NAME, ctx(), options.clone(), true, vec![], &control)
            .unwrap();
        for event in [
            pointer(1., 2., PointerPhase::Click),
            pointer(3., 2., PointerPhase::Move),
        ] {
            assert!(matches!(
                session.event(&ctx(), event, true),
                Ok(ToolStep::Preview)
            ));
        }
        assert!(!session.feedback().segments.is_empty());
        calls.store(0, Relaxed);
        cutoff.store(at, Relaxed);
        let result = session.event(&ctx(), ToolEvent::Confirm, true);
        if at == usize::MAX {
            assert!(matches!(result, Ok(ToolStep::Submit { .. })));
        } else {
            assert!(matches!(result, Err(e) if e.code == "cancelled"));
            assert_eq!(calls.load(Relaxed), at);
        }
        assert!(!session.active());
        assert!(session.feedback().segments.is_empty());
        assert!(
            matches!(session.event(&ctx(), ToolEvent::Confirm, true), Err(e) if e.code == "tool_closed")
        );
        calls.load(Relaxed)
    };
    // Wasmi charges lazy translation on first use. Calibrate the response
    // and recipe interruption points separately for fresh and reused modules.
    let cold = confirm(&registry(), usize::MAX);
    assert!(cold >= 10);
    confirm(&registry(), 3);
    confirm(&registry(), cold - 2);

    confirm(&reg, usize::MAX);
    let warm = confirm(&reg, usize::MAX);
    assert!(warm >= 10);
    confirm(&reg, 3);
    confirm(&reg, warm - 2);
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn invalidation_revocation_and_escape_drop_all_temporary_data() {
    let reg = registry();
    for event in [ToolEvent::Cancel, ToolEvent::Deactivate] {
        let mut s = baseline(&reg, true);
        assert!(matches!(
            s.event(&ctx(), event, true),
            Ok(ToolStep::Cancelled)
        ));
        assert!(s.feedback().segments.is_empty());
        assert!(matches!(s.event(&ctx(),ToolEvent::Confirm,true),Err(e) if e.code=="tool_closed"));
    }
    for other in [
        ToolContext {
            document_id: "doc-2".into(),
            ..ctx()
        },
        ToolContext {
            revision: "rev-8".into(),
            ..ctx()
        },
        ToolContext {
            path: vec!["id".into()],
            ..ctx()
        },
    ] {
        let mut s = baseline(&reg, true);
        assert!(matches!(s.event(&other, ToolEvent::Confirm,true), Err(e) if e.code=="conflict"));
        assert!(!s.active());
    }
    let mut s = baseline(&reg, true);
    assert!(
        matches!(s.event(&ctx(),pointer(2.,4.,PointerPhase::Move),false), Err(e) if e.code=="permission")
    );
    assert!(!s.active() && s.feedback().segments.is_empty());
    assert!(matches!(s.event(&ctx(),ToolEvent::Confirm,true), Err(e) if e.code=="tool_closed"));
    let mut read_only = baseline(&reg, false);
    assert!(
        matches!(read_only.event(&ctx(),ToolEvent::Confirm,true),Err(e) if e.code=="permission")
    );
    assert!(!read_only.active());
    assert!(
        matches!(reg.activate_tool(NAME,ctx(),json!({"allow":true}),true),Err(e) if e.code=="plugin_arguments")
    );
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn provider_unload_revokes_all_entries_and_invalidates_outstanding_confirmations() {
    let reg = registry();
    let mut writing = baseline(&reg, true);
    let mut viewing = baseline(&reg, false);
    assert!(reg.unload(NAME).is_err());
    assert!(writing.active());
    reg.unload("formo.tools").unwrap();
    assert!(!writing.active() && !viewing.active());
    for entry in [Entry::Cli, Entry::Mcp, Entry::Workbench] {
        assert_eq!(reg.tools(entry, true).count(), 0);
        assert!(reg.tool(entry, true, NAME).is_none());
        assert!(matches!(reg.permit(entry,NAME),Err(e) if e.code=="plugin_unloaded"));
        assert!(matches!(reg.plan(entry,true,NAME,json!({})),Err(e) if e.code=="plugin_unloaded"));
    }
    for session in [&mut writing, &mut viewing] {
        assert!(
            matches!(session.event(&ctx(),ToolEvent::Confirm,true),Err(e) if e.code=="plugin_unloaded")
        );
        assert!(session.feedback().segments.is_empty());
        assert!(
            matches!(session.event(&ctx(),ToolEvent::Confirm,true),Err(e) if e.code=="tool_closed")
        );
    }
    assert!(
        matches!(reg.activate_tool(NAME,ctx(),json!({}),true),Err(e) if e.code=="plugin_unloaded")
    );
    assert!(matches!(reg.unload("formo.tools"),Err(e) if e.code=="plugin_unloaded"));
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn repeated_preview_and_second_click_use_the_exact_diagonal() {
    let reg = registry();
    let mut s = reg.activate_tool(NAME, ctx(), json!({}), true).unwrap();
    s.event(&ctx(), pointer(0., 0., PointerPhase::Click), true)
        .unwrap();
    for i in 1..=64 {
        assert!(matches!(
            s.event(
                &ctx(),
                pointer(f64::from(i) / 16., 3., PointerPhase::Move),
                true
            ),
            Ok(ToolStep::Preview)
        ));
    }
    let end = pointer(4., 3., PointerPhase::Click);
    let ToolStep::Submit { arguments, .. } = s.event(&ctx(), end, true).unwrap() else {
        panic!()
    };
    assert_eq!(arguments["end_mm"], json!([4000., 3000., 1500.]));
}

#[test]
#[ignore = "requires FORMO_WALL_TOOL_WASM"]
fn simultaneous_sessions_of_one_module_never_share_state() {
    let registry = registry();
    let mut a = baseline(&registry, true);
    let mut b = registry
        .activate_tool(NAME, ctx(), json!({}), true)
        .unwrap();
    b.event(&ctx(), pointer(10., 20., PointerPhase::Click), true)
        .unwrap();
    for i in 1..=512 {
        let end = 10. + f64::from(i) / 256.;
        b.event(&ctx(), pointer(end, 20., PointerPhase::Move), true)
            .unwrap();
        assert_eq!(b.feedback().segments[0], [[10., 20., 1.5], [end, 20., 1.5]]);
    }
    assert_eq!(a.feedback().segments[0], [[1., 2., 1.5], [1., 5.75, 1.5]]);
    assert!(matches!(
        a.event(&ctx(), ToolEvent::Deactivate, true),
        Ok(ToolStep::Cancelled)
    ));
    let ToolStep::Submit { arguments, .. } = b.event(&ctx(), ToolEvent::Confirm, true).unwrap()
    else {
        panic!()
    };
    assert_eq!(arguments["start_mm"], json!([10000., 20000., 1500.]));
    assert_eq!(arguments["end_mm"], json!([12000., 20000., 1500.]));
    assert!(b.feedback().segments.is_empty() && !a.active() && !b.active());
}

#[test]
#[ignore = "release measurement with FORMO_TOOL_LOG"]
fn tool_latency() {
    use std::io::Write;
    use std::time::Instant;
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let mut records =
        std::fs::File::create_new(std::env::var_os("FORMO_TOOL_LOG").unwrap()).unwrap();
    let label = std::env::var("FORMO_AUDIT_LABEL").unwrap();
    let plugin = std::env::var_os("FORMO_WALL_TOOL_WASM").unwrap();
    writeln!(
        records,
        "{}",
        json!({"module_bytes":std::fs::metadata(plugin).unwrap().len()})
    )
    .unwrap();
    let mut trials = Vec::new();
    let mut expected = None;
    for i in 0..=9 {
        let current = ctx();
        let start = Instant::now();
        let reg = registry();
        let mut session = reg.activate_tool(NAME, ctx(), json!({}), true).unwrap();
        let activated = start.elapsed().as_nanos();
        session
            .event(&current, pointer(0., 0., PointerPhase::Click), true)
            .unwrap();
        let mut frames = vec![];
        for step in 1..=64 {
            let t = Instant::now();
            let reply = session
                .event(
                    &current,
                    pointer(f64::from(step) / 16., 3., PointerPhase::Move),
                    true,
                )
                .unwrap();
            frames.push(t.elapsed().as_nanos());
            assert!(matches!(reply, ToolStep::Preview));
            assert_eq!(session.feedback().segments.len(), 12);
        }
        let finish = Instant::now();
        let ToolStep::Submit { arguments, request } =
            session.event(&current, ToolEvent::Confirm, true).unwrap()
        else {
            panic!()
        };
        let submit = finish.elapsed().as_nanos();
        let ns = start.elapsed().as_nanos();
        let data = json!({"arguments":arguments,"request":request});
        if i == 0 {
            expected = Some(data);
            continue;
        }
        let stable = expected.as_ref() == Some(&data);
        assert!(stable);
        trials.push(json!({"stable":stable,"ns":ns,"activation_ns":activated,"pointer_ns":frames,"submit_ns":submit}));
    }
    writeln!(
        records,
        "{}",
        json!({"case":"tool.complete","samples":trials,"calls":1,"values":expected,"version":label})
    )
    .unwrap();
}

mod independent {
    use super::*;
    use formo_plugin_host::{Feature, ProviderBinding, Suggestion};

    const GRID: &str = "formo.survey.grid";

    fn modules() -> Registry {
        Registry::load(
            &["FORMO_WALL_TOOL_WASM", "FORMO_SURVEY_WASM"]
                .map(|key| std::env::var_os(key).unwrap().into()),
        )
        .unwrap()
    }

    fn grid(features: Vec<Feature>) -> ProviderBinding {
        ProviderBinding {
            name: GRID.into(),
            features,
            options: json!({"spacing_mm":500}),
        }
    }

    fn ground(x: f64, y: f64, phase: PointerPhase) -> ToolEvent {
        ToolEvent::pointer(
            phase,
            Pointer {
                screen: [100. * x, 100. * y],
                point: Some(InputPoint {
                    kind: InferenceKind::Plane,
                    world: [x, y, 0.],
                    normal: [0., 0., 1.],
                    source: None,
                    edge: None,
                }),
                ..Default::default()
            },
        )
    }

    fn project([x, y, _]: [f64; 3]) -> Option<[f64; 2]> {
        Some([100. * x, 100. * y])
    }

    #[test]
    #[ignore = "release measurement with FORMO_TOOL_LOG"]
    fn tool_latency_providers() {
        use std::io::Write;
        use std::time::Instant;
        assert!(!std::hint::black_box(cfg!(debug_assertions)));
        let mut log =
            std::fs::File::create_new(std::env::var_os("FORMO_TOOL_LOG").unwrap()).unwrap();
        let reg = modules();
        let mut expected = None;
        for enabled in [false, true] {
            let mut trials = vec![];
            for run in 0..=9 {
                let doc = ctx();
                let bindings = if enabled {
                    vec![grid(vec![Feature::Pick, Feature::Snap])]
                } else {
                    vec![]
                };
                let start = Instant::now();
                let mut s = reg
                    .activate_tool_with_providers(NAME, doc.clone(), json!({}), true, bindings)
                    .unwrap();
                let activated = start.elapsed().as_nanos();
                s.event_projected(&doc, ground(0., 0., PointerPhase::Click), true, project)
                    .unwrap();
                let mut frames = Vec::with_capacity(64);
                for i in 1..=64 {
                    let event = ground(f64::from(i) * 0.5, 1., PointerPhase::Move);
                    let then = Instant::now();
                    let step = s.event_projected(&doc, event, true, project).unwrap();
                    frames.push(then.elapsed().as_nanos());
                    assert!(matches!(step, ToolStep::Preview));
                    assert_eq!(s.feedback().segments.len(), 12);
                    assert_eq!(s.feedback().prompt.contains(GRID), enabled);
                }
                let ToolStep::Submit { arguments, request } =
                    s.event(&doc, ToolEvent::Confirm, true).unwrap()
                else {
                    panic!()
                };
                let ns = start.elapsed().as_nanos();
                assert_eq!(arguments["end_mm"], json!([32000., 1000., 0.]));
                let data = json!({"arguments":arguments,"request":request});
                assert_eq!(expected.get_or_insert_with(|| data.clone()), &data);
                if run > 0 {
                    trials.push(json!({"ns":ns,"stable":true,"activation_ns":activated,"pointer_ns":frames}));
                }
            }
            writeln!(
                log,
                "{}",
                json!({
                    "case":if enabled {"tool.survey"} else {"tool.alone"},
                    "values":expected,"calls":1,"version":"projected","samples":trials
                })
            )
            .unwrap();
        }
    }

    #[test]
    #[ignore = "requires compiled Rust wall and survey modules"]
    fn pointer_providers_are_not_commands_and_bind_explicit_features() {
        let reg = modules();
        let list: Vec<_> = reg.pointer_providers(Entry::Workbench).collect();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, GRID);
        assert_eq!(list[0].provider_version, 1);
        for entry in [Entry::Cli, Entry::Mcp] {
            assert_eq!(reg.pointer_providers(entry).count(), 0);
        }
        for entry in [Entry::Workbench, Entry::Cli, Entry::Mcp] {
            assert!(reg.tool(entry, true, GRID).is_none());
            assert!(reg
                .plan(entry, true, GRID, json!({"action":"apply","arguments":{}}))
                .is_err());
        }
        let snap = grid(vec![Feature::Snap]);
        let start =
            |bindings| reg.activate_tool_with_providers(NAME, ctx(), json!({}), true, bindings);
        assert!(matches!(start(vec![snap.clone();5]), Err(e) if e.code=="limit"));
        for bad in [
            vec![grid(vec![])],
            vec![grid(vec![Feature::Snap; 2])],
            vec![snap.clone(); 2],
            vec![ProviderBinding {
                name: NAME.into(),
                ..snap.clone()
            }],
        ] {
            assert!(matches!(start(bad),Err(e) if e.code=="plugin_provider"));
        }
        for options in [
            json!({}),
            json!({"spacing_mm":0}),
            json!({"spacing_mm":1,"grant":true}),
        ] {
            assert!(
                matches!(start(vec![ProviderBinding{options,..snap.clone()}]),Err(e) if e.code=="plugin_arguments")
            );
        }
        let mut s = start(vec![snap]).unwrap();
        assert!(
            matches!(s.event(&ctx(),ground(1.,2.,PointerPhase::Click),true),Err(e) if e.code=="tool_context")
        );
        assert!(!s.active());
        let mut bare = start(vec![]).unwrap();
        let mut forged = ground(2., 1., PointerPhase::Move);
        let ToolEvent::Pointer { sample, .. } = &mut forged else {
            panic!()
        };
        sample.custom_snap = Some(Suggestion {
            provider: GRID.into(),
            id: "p".into(),
            world: [0.; 3],
        });
        assert!(matches!(bare.event(&ctx(),forged,true),Err(e) if e.code=="permission"));
        assert!(!bare.active());
    }

    #[test]
    #[ignore = "requires compiled Rust wall and survey modules"]
    fn cancelling_during_survey_projection_stops_the_wall_before_it_sees_the_hit() {
        let reg = modules();
        let stop = Cancellation::default();
        let control = || stop.check();
        let mut s = reg
            .activate_tool_checked(
                NAME,
                ctx(),
                json!({}),
                true,
                vec![grid(vec![Feature::Snap, Feature::Pick])],
                &control,
            )
            .unwrap();
        let result = s.event_projected(
            &ctx(),
            ground(0.04, 0.01, PointerPhase::Click),
            true,
            |world| {
                stop.cancel();
                project(world)
            },
        );
        assert!(matches!(result, Err(e) if e.code == "cancelled"));
        assert!(!s.active());
        assert!(s.feedback().prompt.is_empty());
        assert!(
            matches!(s.event(&ctx(), ToolEvent::Confirm, true), Err(e) if e.code == "tool_closed")
        );
    }

    #[test]
    #[ignore = "requires compiled Rust wall and survey modules"]
    fn distinct_hits_and_snaps_follow_the_input_frame_and_revoke_on_unload() {
        let reg = modules();
        let mut sessions: Vec<_> = [
            vec![Feature::Pick],
            vec![Feature::Snap],
            vec![Feature::Pick, Feature::Snap],
        ]
        .into_iter()
        .map(|features| {
            reg.activate_tool_with_providers(NAME, ctx(), json!({}), true, vec![grid(features)])
                .unwrap()
        })
        .collect();
        for (i, s) in sessions.iter_mut().enumerate() {
            for phase in [PointerPhase::Move, PointerPhase::Click] {
                s.event_projected(&ctx(), ground(0.04, 0.01, phase), true, project)
                    .unwrap();
                assert_eq!(
                    s.feedback().prompt.contains("formo.survey.grid / 0,0"),
                    i != 1
                );
            }
            s.event_projected(
                &ctx(),
                ground(1.02, 0.01, PointerPhase::Move),
                true,
                project,
            )
            .unwrap();
            assert_eq!(
                s.feedback().segments[0],
                if i == 0 {
                    [[0.04, 0.01, 0.], [1.02, 0.01, 0.]]
                } else {
                    [[0., 0., 0.], [1., 0., 0.]]
                }
            );
            s.event_projected(&ctx(), ground(2.04, 0.01, PointerPhase::Move), true, |_| {
                None
            })
            .unwrap();
            assert!(!s.feedback().prompt.contains(GRID));
            assert!((s.feedback().segments[0][1][0] - 2.04).abs() < 1e-12);
            let mut moved = ground(2.02, 0.01, PointerPhase::Move);
            let ToolEvent::Pointer { sample, .. } = &mut moved else {
                panic!()
            };
            sample.hit = Some(Pick {
                key: "real".into(),
                kind: PickKind::Face,
                target: None,
            });
            sample.point.as_mut().unwrap().kind = InferenceKind::Endpoint;
            s.event_projected(&ctx(), moved, true, project).unwrap();
            assert!(!s.feedback().prompt.contains(GRID));
            assert_eq!(s.feedback().segments[0][1], [2.02, 0.01, 0.]);
        }
        let ToolStep::Submit { arguments, request } = sessions[2]
            .event_projected(
                &ctx(),
                ground(3.02, 1.01, PointerPhase::Click),
                true,
                project,
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(arguments["end_mm"], json!([3000., 1000., 0.]));
        for entry in [Entry::Mcp, Entry::Cli] {
            let plan = reg
                .plan(
                    entry,
                    true,
                    NAME,
                    json!({"action":"apply","base":ctx().revision,"arguments":arguments}),
                )
                .unwrap();
            assert_eq!(
                serde_json::to_value(&request).unwrap(),
                serde_json::to_value(plan).unwrap()
            );
        }
        assert!(reg
            .permit_with_providers(Entry::Workbench, NAME, &[GRID.into()])
            .is_ok());
        reg.unload("formo.survey").unwrap();
        assert_eq!(reg.pointer_providers(Entry::Workbench).count(), 0);
        assert!(reg.permit(Entry::Workbench, NAME).is_ok());
        assert!(
            matches!(reg.permit_with_providers(Entry::Workbench,NAME,&[GRID.into()]),Err(e) if e.code=="plugin_unloaded")
        );
        for s in &mut sessions[..2] {
            assert!(!s.active());
            assert!(
                matches!(s.event(&ctx(),ToolEvent::Confirm,true), Err(e) if e.code=="plugin_unloaded")
            );
            assert!(s.feedback().segments.is_empty());
        }
    }
}
