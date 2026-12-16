// SPDX-License-Identifier: GPL-3.0-or-later
//! Black-box tests of a real compiled plugin. No guest implementation is
//! linked here. The only interface is the same public one as the workbench.
use formo_plugin_host::{
    Entry, InferenceKind, InputPoint, Modifiers, Pick, PickKind, Pointer, PointerPhase, Registry,
    ToolContext, ToolEvent, ToolSession, ToolStep,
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
        assert_eq!(spec["_meta"]["formo/tool"]["session_version"], 1);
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
