// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn top_cursor() -> CursorProjection {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
    let mut camera = Camera::default();
    camera.look_at(CubeFace::Top);
    let frame = camera.frame(rect, Bounds::default());
    CursorProjection {
        frame,
        rect,
        pointer: frame.screen(rect, Vec3::ZERO).unwrap(),
    }
}

#[test]
fn eraser_latches_even_if_modifiers_are_released_in_the_press_frame() {
    use egui::Modifiers;
    for (mods, mode) in [
        (Modifiers::NONE, EraseMode::Erase),
        (Modifiers::SHIFT, EraseMode::Hide),
        (Modifiers::CTRL, EraseMode::Soften),
        (Modifiers::CTRL | Modifiers::SHIFT, EraseMode::Restore),
    ] {
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                events: [true, false]
                    .map(|pressed| egui::Event::PointerButton {
                        pos: Pos2::new(150.0, 130.0),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: if pressed { mods } else { Modifiers::NONE },
                    })
                    .into(),
                ..Default::default()
            },
            |ctx| assert_eq!(ctx.input(EraseMode::from_input), mode),
        );
    }
}

#[test]
fn eraser_restores_only_hidden_seams_without_exposing_them_to_normal_picking() {
    let cursor = top_cursor();
    let geometry = Geometry::new(RenderScene {
        restore_edges: vec![Edge {
            points: [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            id: Some("seam".into()),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert_eq!(
        geometry.eraser_pick(cursor, EraseMode::Restore, None),
        Some(("seam", None))
    );
    for mode in [EraseMode::Erase, EraseMode::Hide, EraseMode::Soften] {
        assert!(geometry.eraser_pick(cursor, mode, None).is_none());
    }
    assert!(geometry.edge_at(cursor, EdgePick::Snap(None)).is_none());
}

#[test]
fn eraser_targets_the_text_block_over_edges_and_the_extension_below_edges() {
    let cursor = top_cursor();
    let mut geometry = Geometry::new(RenderScene {
        edges: vec![Edge {
            points: [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            id: Some("edge".into()),
            ..Default::default()
        }],
        dimensions: vec![Dimension {
            id: "dimension".into(),
            #[cfg(not(target_arch = "wasm32"))]
            source: None,
            editable: true,
            anchors: [[0.0, -1.0, 0.0], [1.0, -1.0, 0.0]],
            line: [[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
            label: "1".into(),
        }],
        ..Default::default()
    });
    assert_eq!(
        geometry.eraser_pick(cursor, EraseMode::Erase, None),
        Some(("edge", None))
    );
    let extension = CursorProjection {
        pointer: cursor
            .frame
            .screen(cursor.rect, Vec3::new(0.0, 0.5, 0.0))
            .unwrap(),
        ..cursor
    };
    assert_eq!(
        geometry.eraser_pick(extension, EraseMode::Erase, None),
        Some(("dimension", None))
    );
    assert!(
        geometry
            .eraser_pick(extension, EraseMode::Hide, None)
            .is_none()
    );
    let at = cursor
        .frame
        .ray(cursor.rect, cursor.pointer + Vec2::new(-10.0, 10.0))
        .ground()
        .unwrap();
    geometry.text_labels.push(LeaderText {
        id: "label".into(),
        editable: true,
        anchor: [-1.0, 0.0, 0.0],
        position: at,
        text: "Label".into(),
    });
    let _ = egui::Context::default().run(Default::default(), |ctx| {
        let painter = ctx.debug_painter();
        assert_eq!(
            geometry.eraser_pick(cursor, EraseMode::Erase, Some(&painter)),
            Some(("label", None))
        );
        assert_eq!(
            geometry.eraser_pick(cursor, EraseMode::Hide, Some(&painter)),
            Some(("edge", None))
        );
    });
}
