// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use formo_plugin_host::stream::{
    self, offline_capabilities, Capabilities, Current, Exchange, FramePlan, FrameTask, Quality,
    ScenePart, SceneSync, Status, StreamFrame, VerifiedChanges, ViewStream,
};
type Session = ViewStream<Arc<()>>;

fn active(s: &ViewSnapshot) -> Current<'_> {
    Current {
        view: &s.view,
        producer: &s.id.producer,
        variant: s.id.variant,
        grant: 71,
        read_scene: true,
        present: true,
        max_dimension: 8192,
        max_bytes: 64 << 20,
        quality: Quality::Progressive,
    }
}
fn offer() -> Capabilities {
    offline_capabilities(16384, 128 << 20)
}
fn init(s: &ViewSnapshot) -> Session {
    Session::begin(&offer(), &active(s)).unwrap()
}
fn take(stream: &mut Session, s: &ViewSnapshot) -> FrameTask {
    stream.take_latest(&active(s), None).unwrap().unwrap()
}
fn incoming(plan: &FramePlan, seq: u64, progress: f32) -> StreamFrame {
    let mut img = frame(&plan.snapshot, plan.first_sequence + seq - 1, progress);
    img.image.handle.generation += seq;
    StreamFrame {
        version: stream::VERSION,
        stream: plan.stream,
        image: img,
    }
}
fn allocation(source: &StreamFrame, count: &Arc<()>) -> ImageLease<Arc<()>> {
    ImageLease {
        key: source.image.key.clone(),
        request: source.image.id.clone(),
        role: ImageRole::Output,
        image: source.image.image,
        allocation_bytes: source.image.image.required_bytes().unwrap(),
        resource: count.clone(),
    }
}
fn send(
    stream: &mut Session,
    ctx: &Current<'_>,
    output: StreamFrame,
    count: &Arc<()>,
) -> Result<(), Reason> {
    let lease = allocation(&output, count);
    stream.receive(ctx, output, lease)
}

#[test]
fn latest_of_slow_producer_reuses_scene_without_reusing_pixels() {
    let mut s = snapshot();
    let original = s.clone();
    let mut live = init(&s);
    let session = live.id();
    let count = Arc::new(());
    let task = take(&mut live, &s);
    let early = task.plan().clone();
    assert_eq!(early.scene, SceneSync::Snapshot);
    assert_eq!(early.stream, session);
    send(&mut live, &active(&s), incoming(&early, 1, 0.3), &count).unwrap();
    assert!(live.visible(&active(&s)).unwrap().is_some());
    assert_eq!(Arc::strong_count(&count), 2);
    for i in 1..=1024 {
        s.view.key.view_version += 1;
        s.view.camera.pan_shift[0] = i as f32 / 2048.;
        let ctx = Current {
            quality: Quality::Interactive,
            ..active(&s)
        };
        live.sync(&ctx).unwrap();
        assert!(task.cancelled());
        assert!(live.visible(&ctx).unwrap().is_none());
        assert_eq!(Arc::strong_count(&count), 1);
        // A stalled worker still holds its only slot.
        assert!(live.take_latest(&ctx, None).unwrap().is_none());
    }
    let ctx = Current {
        quality: Quality::Interactive,
        ..active(&s)
    };
    assert_eq!(
        send(&mut live, &ctx, incoming(&early, 2, 0.9), &count),
        Err(Reason::Stale)
    );
    drop(task);
    let mut output = live.take_latest(&ctx, None).unwrap().unwrap();
    assert_eq!(output.plan().snapshot.view, s.view);
    assert_eq!(output.plan().stream, session);
    assert_eq!(output.plan().quality, Quality::Interactive);
    assert_eq!(output.plan().scene, SceneSync::Reuse);
    assert_ne!(output.plan().snapshot.id, early.snapshot.id);
    let mut low = incoming(output.plan(), 1, 0.05);
    low.image.image.dimensions = [800, 450];
    low.image.image.stride_bytes = 3200;
    low.image.region = ImageRegion {
        origin: [0, 0],
        size: [800, 450],
        source: Rect::UNIT,
    };
    send(&mut live, &ctx, low, &count).unwrap();
    let showing = live.visible(&ctx).unwrap().unwrap();
    close(showing.mapping.to_window([400., 225.]), [960., 540.]);
    let stationary = active(&s);
    live.sync(&stationary).unwrap();
    assert!(output.cancelled());
    drop(output);
    output = take(&mut live, &s);
    assert_eq!(output.plan().quality, Quality::Progressive);
    assert_eq!(output.plan().first_sequence, 2);
    let mut repeated = incoming(output.plan(), 1, 0.05);
    repeated.image.sequence = 1;
    assert_eq!(
        send(&mut live, &stationary, repeated, &count),
        Err(Reason::Sequence)
    );
    assert_eq!(output.plan().scene, SceneSync::Reuse);
    for (seq, progress) in [(1, 0.1), (2, 0.8), (3, 1.)] {
        send(
            &mut live,
            &stationary,
            incoming(output.plan(), seq, progress),
            &count,
        )
        .unwrap();
        assert_eq!(Arc::strong_count(&count), 2);
    }
    drop(output);
    assert!(live.visible(&stationary).unwrap().unwrap().result.complete);
    assert!(live.take_latest(&stationary, None).unwrap().is_none());
    s.view.camera = original.view.camera;
    s.view.key.view_version += 1;
    let again = take(&mut live, &s);
    assert_eq!(again.plan().scene, SceneSync::Reuse);
    assert_eq!(again.plan().stream, session);
    assert_eq!(again.plan().first_sequence, 1);
    assert_ne!(again.plan().snapshot.id, early.snapshot.id);
    assert_eq!(
        send(&mut live, &active(&s), incoming(&early, 5, 1.), &count),
        Err(Reason::Stale)
    );
    assert!(live.visible(&active(&s)).unwrap().is_none());
    send(
        &mut live,
        &active(&s),
        incoming(again.plan(), 1, 0.01),
        &count,
    )
    .unwrap();
    assert_eq!(live.status(), Status::Active);
    drop(live);
    assert!(again.cancelled());
    assert_eq!(Arc::strong_count(&count), 1);
}

#[test]
fn renewed_grants_and_worker_lifetime_prevent_restart_or_cross_view_output() {
    let s = snapshot();
    let ctx = active(&s);
    let count = Arc::new(());
    let mut live = init(&s);
    let task = take(&mut live, &s);
    let old = task.plan().clone();
    send(&mut live, &ctx, incoming(&old, 1, 0.2), &count).unwrap();
    live.pause();
    assert_eq!(live.status(), Status::Paused);
    assert!(task.cancelled());
    assert_eq!(Arc::strong_count(&count), 1);
    assert_eq!(
        send(&mut live, &ctx, incoming(&old, 2, 0.3), &count),
        Err(Reason::Stale)
    );
    drop(task);
    assert!(live.take_latest(&ctx, None).unwrap().is_none());
    live.resume(&ctx).unwrap();
    let new = take(&mut live, &s);
    assert_ne!(new.plan().snapshot.id, old.snapshot.id);
    assert_eq!(new.plan().scene, SceneSync::Snapshot);
    assert_eq!(
        send(&mut live, &ctx, incoming(&old, 2, 0.3), &count),
        Err(Reason::Stale)
    );
    send(&mut live, &ctx, incoming(new.plan(), 1, 0.1), &count).unwrap();
    drop(new);
    assert_eq!(live.sync(&ctx), Err(Reason::Interrupted));
    assert_eq!(live.status(), Status::Paused);
    assert_eq!(Arc::strong_count(&count), 1);
    live.resume(&ctx).unwrap();
    let last = take(&mut live, &s);
    live.close();
    assert!(last.cancelled());
    assert_eq!(live.resume(&ctx), Err(Reason::Closed));

    for mode in 0..10 {
        let mut live = init(&s);
        let task = take(&mut live, &s);
        send(&mut live, &ctx, incoming(task.plan(), 1, 0.5), &count).unwrap();
        let mut changed = s.clone();
        match mode {
            0 => changed.view.key.session += 1,
            1 => changed.view.key.document = "other".into(),
            2 => changed.view.key.viewport += 1,
            3 => changed.id.variant += 1,
            4 => changed.id.producer = "other.plugin".into(),
            5 => changed.view.key.view_version -= 1,
            6 => changed.view.camera.lens_shift[0] = 0.1,
            _ => {}
        }
        let bad = Current {
            grant: if mode == 9 { 72 } else { 71 },
            read_scene: mode != 7,
            present: mode != 8,
            ..active(&changed)
        };
        assert!(live.visible(&bad).is_err());
        assert_eq!(live.status(), Status::Closed);
        assert!(task.cancelled());
        assert_eq!(Arc::strong_count(&count), 1);
        assert_eq!(
            send(&mut live, &ctx, incoming(task.plan(), 2, 1.), &count),
            Err(Reason::Closed)
        );
    }
}

#[test]
fn deltas_require_evidence_for_the_exact_acknowledged_interval() {
    let mut s = snapshot();
    let mut live = init(&s);
    let count = Arc::new(());
    let confirm = |stream: &mut Session,
                   s: &ViewSnapshot,
                   proof: Option<&VerifiedChanges<'_>>,
                   expected: SceneSync| {
        let task = stream.take_latest(&active(s), proof).unwrap().unwrap();
        assert_eq!(task.plan().scene, expected);
        send(stream, &active(s), incoming(task.plan(), 1, 1.), &count).unwrap();
    };
    confirm(&mut live, &s, None, SceneSync::Snapshot);
    let previous = s.view.scene;
    s.view.scene.sunlight += 1;
    s.view.scene.environment += 1;
    s.view.scene.visibility += 1;
    s.view.scene.section += 1;
    confirm(
        &mut live,
        &s,
        None,
        SceneSync::Delta {
            from_revision: "rev-10".into(),
            previous,
            affected: vec![
                ScenePart::Visibility,
                ScenePart::Section,
                ScenePart::Environment,
                ScenePart::Sunlight,
            ],
        },
    );

    let previous = s.view.scene;
    s.view.key.revision = "r11".into();
    let moved = VerifiedChanges {
        grant: 71,
        from: "rev-10",
        to: "r11",
        affected: &[ScenePart::Placements],
    };
    confirm(
        &mut live,
        &s,
        Some(&moved),
        SceneSync::Delta {
            from_revision: moved.from.into(),
            previous,
            affected: moved.affected.into(),
        },
    );
    s.view.key.revision = "r12".into();
    s.view.scene.appearance += 1;
    let paint = VerifiedChanges {
        grant: 71,
        from: "r11",
        to: "r12",
        affected: &[ScenePart::Materials, ScenePart::Textures, ScenePart::Lights],
    };
    // Interrupted before any accepted frame. A later proof starting at
    // r12 cannot assume that the producer received this new material.
    let superseded = live
        .take_latest(&active(&s), Some(&paint))
        .unwrap()
        .unwrap();
    assert_eq!(
        superseded.plan().scene,
        SceneSync::Delta {
            from_revision: "r11".into(),
            previous,
            affected: vec![
                ScenePart::Materials,
                ScenePart::Textures,
                ScenePart::Lights,
                ScenePart::Appearance
            ]
        }
    );
    s.view.key.revision = "r13".into();
    live.sync(&active(&s)).unwrap();
    assert!(superseded.cancelled());
    drop(superseded);
    let wrong_base = VerifiedChanges {
        grant: 71,
        from: "r12",
        to: "r13",
        affected: &[ScenePart::Definitions],
    };
    confirm(&mut live, &s, Some(&wrong_base), SceneSync::Snapshot);
    s.view.key.revision = "r14".into();
    let shared = VerifiedChanges {
        grant: 71,
        from: "r13",
        to: "r14",
        affected: &[
            ScenePart::Definitions,
            ScenePart::Placements,
            ScenePart::Definitions,
        ],
    };
    confirm(
        &mut live,
        &s,
        Some(&shared),
        SceneSync::Delta {
            from_revision: "r13".into(),
            previous: s.view.scene,
            affected: vec![ScenePart::Definitions, ScenePart::Placements],
        },
    );
    s.view.key.revision = "undo-15".into();
    confirm(&mut live, &s, None, SceneSync::Snapshot);
    s.view.key.revision = "redo-16".into();
    let irrelevant = VerifiedChanges {
        grant: 71,
        from: "undo-15",
        to: "redo-16",
        affected: &[],
    };
    confirm(
        &mut live,
        &s,
        Some(&irrelevant),
        SceneSync::Delta {
            from_revision: "undo-15".into(),
            previous: s.view.scene,
            affected: vec![],
        },
    );
    s.view.key.revision = "r17".into();
    let wrong_authority = VerifiedChanges {
        grant: 72,
        from: "redo-16",
        to: "r17",
        affected: &[],
    };
    confirm(&mut live, &s, Some(&wrong_authority), SceneSync::Snapshot);
    live.invalidate_scene();
    assert_eq!(Arc::strong_count(&count), 1);
    confirm(&mut live, &s, None, SceneSync::Snapshot);
    let mut conservative = Session::begin(
        &Capabilities {
            scene_deltas: false,
            ..offer()
        },
        &active(&s),
    )
    .unwrap();
    confirm(&mut conservative, &s, None, SceneSync::Snapshot);
    s.view.scene.environment += 1;
    confirm(&mut conservative, &s, None, SceneSync::Snapshot);
}

#[test]
fn negotiation_is_explicit_and_does_not_grant_gpu_access() {
    let s = snapshot();
    for mode in 0..7 {
        let mut caps = offer();
        match mode {
            0 => caps.version += 1,
            1 => caps.exchange = vec![Exchange::Gpu, Exchange::SharedBuffer, Exchange::Chunks],
            2 => caps.formats.clear(),
            3 => caps.projections = vec![Projection::Perspective],
            4 => caps.projections.push(Projection::Orthographic),
            5 => caps.max_bytes = 0,
            _ => caps.max_dimension = 0,
        }
        assert_eq!(
            Session::begin(&caps, &active(&s)).err(),
            Some(Reason::Unsupported)
        );
    }
    let mut caps = offer();
    caps.exchange.push(Exchange::Gpu);
    caps.formats = vec![PixelFormat::Rgb8];
    caps.adaptive = false;
    let ctx = Current {
        quality: Quality::Interactive,
        ..active(&s)
    };
    let mut live = Session::begin(&caps, &ctx).unwrap();
    let agreed = live.capabilities();
    assert_eq!(agreed.max_bytes, ctx.max_bytes);
    assert_eq!(agreed.max_dimension, ctx.max_dimension);
    assert_eq!(agreed.exchange, [Exchange::Handle]);
    let work = live.take_latest(&ctx, None).unwrap().unwrap();
    let encoded = serde_json::to_vec(work.plan()).unwrap();
    let decoded: FramePlan = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(work.plan(), &decoded);
    assert_eq!(decoded.quality, Quality::Progressive);
    let resource = Arc::new(());
    assert_eq!(
        send(&mut live, &ctx, incoming(&decoded, 1, 0.1), &resource),
        Err(Reason::Unsupported)
    );
    assert_eq!(Arc::strong_count(&resource), 1);
}

#[test]
fn isolate_streams_and_apply_a_total_lease_budget() {
    let s = snapshot();
    let mut second = s.clone();
    second.id.variant += 1;
    let mut left = init(&s);
    let mut right = init(&second);
    let a = take(&mut left, &s);
    let b = take(&mut right, &second);
    let count = Arc::new(());
    let ctx = active(&s);
    assert_ne!(a.plan().stream, b.plan().stream);
    let first = incoming(a.plan(), 2, 0.4);
    let wrong = incoming(b.plan(), 2, 0.4);
    send(&mut left, &ctx, first.clone(), &count).unwrap();
    assert_eq!(
        send(&mut left, &ctx, wrong.clone(), &count),
        Err(Reason::Stale)
    );
    let mut forged = wrong.clone();
    forged.stream = a.plan().stream;
    assert_eq!(send(&mut left, &ctx, forged, &count), Err(Reason::Stale));
    for (n, p) in [(1, 0.5), (2, 0.5), (3, 0.2)] {
        assert_eq!(
            send(&mut left, &ctx, incoming(a.plan(), n, p), &count),
            Err(Reason::Sequence)
        );
    }
    let mut bad = incoming(a.plan(), 3, 0.6);
    bad.image.image.handle = first.image.image.handle;
    assert_eq!(send(&mut left, &ctx, bad, &count), Err(Reason::Resource));
    let narrow = Current {
        max_bytes: image().required_bytes().unwrap() * 2 - 1,
        ..active(&s)
    };
    assert_eq!(
        send(&mut left, &narrow, incoming(a.plan(), 4, 0.9), &count),
        Err(Reason::Resource)
    );
    assert_eq!(left.visible(&ctx).unwrap().unwrap().result.sequence, 2);
    assert_eq!(Arc::strong_count(&count), 2);
    send(&mut left, &ctx, incoming(a.plan(), 5, 1.), &count).unwrap();
    assert_eq!(
        send(&mut left, &ctx, incoming(a.plan(), 6, 1.), &count),
        Err(Reason::Sequence)
    );
    send(&mut right, &active(&second), wrong, &count).unwrap();
    assert_eq!(Arc::strong_count(&count), 3);
    assert_eq!(
        left.visible(&Current {
            max_bytes: 1,
            ..active(&s)
        })
        .err(),
        Some(Reason::Resource)
    );
    assert_eq!(Arc::strong_count(&count), 2);
    assert!(right.visible(&active(&second)).unwrap().is_some());
    assert!(!b.cancelled());
    right.close();
    assert_eq!(Arc::strong_count(&count), 1);
}
