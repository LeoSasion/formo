// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the desktop input queue independently of worker scheduling.
use super::{
    tests::{frame_projected, input, isolated},
    *,
};
use egui::Event;
use formo_plugin_host::{InferenceKind, InputPoint};

fn movement(x: f64) -> ToolEvent {
    ToolEvent::pointer(
        PointerPhase::Move,
        Pointer {
            screen: [x, 0.],
            point: Some(InputPoint {
                kind: InferenceKind::Plane,
                world: [x, 0., 0.],
                normal: [0., 0., 1.],
                source: None,
                edge: None,
            }),
            ..Default::default()
        },
    )
}

#[test]
fn motion_waits_for_the_right_preview_and_survives_a_stationary_cursor() {
    let (mut tool, inbox, _tx) = isolated(32);
    // Activation has not acknowledged an event. Ordered input can already
    // be in flight, so the first preview must not release a pending move.
    assert!(tool.input(movement(0.)));
    tool.preview(Feedback::default(), true, true).unwrap();
    for i in 1..=4096 {
        assert!(tool.input(movement(f64::from(i))));
    }
    assert_eq!(inbox.try_recv().unwrap().0, movement(0.));
    assert!(inbox.try_recv().is_err());
    assert_eq!(tool.motion.outstanding, 1);
    tool.preview(Feedback::default(), true, true).unwrap();
    assert_eq!(inbox.try_recv().unwrap().0, movement(4096.));
    assert!(tool.input(movement(4096.)));
    tool.preview(Feedback::default(), true, true).unwrap();
    assert!(inbox.try_recv().is_err());
    assert!(tool.motion.latest.is_none());
    assert_eq!(tool.motion.outstanding, 0);
    assert!(tool.preview(Feedback::default(), true, true).is_err());
}

#[test]
fn ordered_is_the_default_and_discrete_overflow_never_drops_a_click_silently() {
    let (mut tool, inbox, _tx) = isolated(32);
    tool.preview(Feedback::default(), true, false).unwrap();
    for i in 0..32 {
        assert!(tool.input(movement(f64::from(i))));
    }
    assert!(!tool.input(movement(32.)));
    for i in 0..32 {
        assert_eq!(inbox.try_recv().unwrap().0, movement(f64::from(i)));
    }
    let (mut tool, inbox, _tx) = isolated(2);
    tool.preview(Feedback::default(), true, true).unwrap();
    assert!(tool.input(movement(1.)));
    assert!(tool.input(movement(2.)));
    let click = ToolEvent::pointer(PointerPhase::Click, Pointer::default());
    assert!(!tool.input(click));
    assert_eq!(inbox.try_recv().unwrap().0, movement(1.));
    assert_eq!(inbox.try_recv().unwrap().0, movement(2.));
}

#[test]
fn keep_modifiers_unresolved_positions_handles_buttons_and_keyboard_ordered() {
    let shifted = |x| {
        let mut e = movement(x);
        let ToolEvent::Pointer { sample, .. } = &mut e else {
            unreachable!()
        };
        sample.modifiers.shift = true;
        e
    };
    let mut handle = movement(7.);
    let ToolEvent::Pointer { sample, .. } = &mut handle else {
        unreachable!()
    };
    sample.handle = Some("thickness".into());
    let (mut tool, inbox, _tx) = isolated(32);
    tool.preview(Feedback::default(), true, true).unwrap();
    let items = vec![
        movement(1.),
        movement(2.),
        movement(3.),
        shifted(4.),
        shifted(5.),
        movement(6.),
        handle,
        movement(8.),
        ToolEvent::pointer(PointerPhase::Move, Pointer::default()),
        movement(9.),
        ToolEvent::pointer(PointerPhase::Press, Pointer::default()),
        movement(10.),
        ToolEvent::pointer(PointerPhase::Release, Pointer::default()),
        movement(11.),
        ToolEvent::pointer(PointerPhase::Click, Pointer::default()),
        movement(12.),
        ToolEvent::Length { metres: 2. },
        movement(13.),
        ToolEvent::Text { text: "3m".into() },
        movement(14.),
        ToolEvent::Key {
            key: "Y".into(),
            pressed: true,
            modifiers: Modifiers::default(),
        },
        movement(15.),
        ToolEvent::Confirm,
    ];
    for e in &items {
        assert!(tool.input(e.clone()));
    }
    for (i, e) in items.into_iter().enumerate() {
        if i != 1 && i != 3 {
            assert_eq!(inbox.try_recv().unwrap().0, e);
        }
    }
    assert!(inbox.try_recv().is_err());
    assert!(tool.motion.latest.is_none());
}

#[test]
fn a_replaced_move_keeps_the_latest_camera_projection() {
    let ctx = Context::default();
    let (mut view, _) = input(&ctx);
    let pos = view.tool_pixel([0.5, 0.5, 0.]);
    let (_, projection) = frame_projected(
        &mut view,
        &ctx,
        vec![Event::PointerMoved(pos)],
        &Feedback::default(),
    );
    assert!(projection.is_some());
    let (mut tool, inbox, _tx) = isolated(32);
    tool.providers.push("formo.survey.grid".into());
    tool.preview(Feedback::default(), true, true).unwrap();
    assert!(tool.input(movement(1.)));
    assert!(tool.input(movement(2.)));
    assert!(tool.input_at(movement(2.), projection));
    assert!(tool.input(ToolEvent::Confirm));
    assert_eq!(inbox.try_recv().unwrap().0, movement(1.));
    let (e, p) = inbox.try_recv().unwrap();
    assert_eq!(e, movement(2.));
    assert!(p == projection);
    assert_eq!(inbox.try_recv().unwrap().0, ToolEvent::Confirm);
}

/// Exercise the real UI/worker queues with a reproducible burst of captured
/// frames. Exclude picking and painting, include activation and the final plan.
#[test]
#[ignore = "release measurement with FORMO_TOOL_LOG and compiled desktop modules"]
fn measure_queued_tool_moves() {
    use serde_json::json;
    use std::{
        io::Write,
        time::{Duration, Instant},
    };
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let label = std::env::var("FORMO_AUDIT_LABEL").unwrap();
    let path = std::env::var_os("FORMO_TOOL_LOG").unwrap();
    let mut log = std::fs::File::create_new(path).unwrap();
    let policy = std::env::var("FORMO_QUEUE_EXPECT").unwrap();
    let ctx = Context::default();
    let (mut view, events) = input(&ctx);
    let click = events
        .into_iter()
        .find(|e| {
            matches!(
                e,
                ToolEvent::Pointer {
                    phase: PointerPhase::Click,
                    ..
                }
            )
        })
        .unwrap();
    let mut frames = vec![];
    for i in 1..=24 {
        let p = i as f32 / 48.;
        let pixel = view.tool_pixel([p, p, 0.]) + egui::vec2(2., -1.);
        let (events, projection) = frame_projected(
            &mut view,
            &ctx,
            vec![Event::PointerMoved(pixel)],
            &Feedback::default(),
        );
        assert!(projection.is_some());
        let event = events
            .into_iter()
            .find(|e| replaceable(e).is_some())
            .unwrap();
        frames.push((event, projection));
    }
    let doc = ToolContext {
        document_id: "burst".into(),
        revision: "first".into(),
        path: vec![],
    };
    let _ = plugins::registry().unwrap();
    let next = |tool: &Interaction| {
        tool.replies
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap()
    };
    for (survey, burst) in [(false, false), (false, true), (true, false), (true, true)] {
        let enabled = policy == "1" || (policy == "wall" && !survey);
        let mut samples = vec![];
        let mut expected = None;
        let case = format!(
            "wall.{}.{}",
            if survey { "survey" } else { "alone" },
            if burst { "burst" } else { "paced" }
        );
        for iteration in 0..=9 {
            let providers = if survey {
                json!([{"name":"formo.survey.grid","features":["pick","snap"],"options":{"spacing_mm":500}}])
            } else {
                json!([])
            };
            let launch = serde_json::from_value(
                json!({"tool":"formo.tools.wall","base":"first","providers":providers}),
            )
            .unwrap();
            let mut updates = frames.clone();
            let first = click.clone();
            let start = Instant::now();
            let mut tool = Interaction::start(&ctx, doc.clone(), launch).unwrap();
            let preview = |tool: &mut Interaction| {
                let Frame::Preview(feedback, write, coalesce) = next(tool) else {
                    panic!("expected preview")
                };
                assert!(write);
                assert_eq!(coalesce, enabled);
                tool.preview(feedback, write, coalesce).unwrap();
            };
            preview(&mut tool);
            assert!(tool.input_at(first, frames[0].1));
            preview(&mut tool);
            let mut previews = 0;
            for (event, projection) in updates.drain(..) {
                assert!(tool.input_at(event, projection));
                if !burst {
                    preview(&mut tool);
                    previews += 1;
                }
            }
            assert!(tool.input(ToolEvent::Confirm));
            let request = loop {
                match next(&tool) {
                    Frame::Submit(request) => break request,
                    Frame::Preview(feedback, write, coalesce) => {
                        tool.preview(feedback, write, coalesce).unwrap();
                        previews += 1;
                    }
                    Frame::Cancelled => panic!("unexpected cancellation"),
                }
            };
            let ns = start.elapsed().as_nanos();
            assert_eq!(previews, if burst && enabled { 2 } else { 24 });
            if survey {
                assert_eq!(tool.feedback.segments[0], [[0.; 3], [0.5, 0.5, 0.]]);
                assert!(tool.feedback.prompt.contains("formo.survey.grid / 1,1"));
            }
            let result = json!({"request":request,"endpoints":tool.feedback.segments[0]});
            assert_eq!(expected.get_or_insert_with(|| result.clone()), &result);
            if iteration > 0 {
                samples.push(json!({"ns":ns,"previews":previews,"stable":true}));
            }
        }
        writeln!(
            log,
            "{}",
            json!({"case":case,"values":expected,"samples":samples,"version":label,"moves":24})
        )
        .unwrap();
    }
}
