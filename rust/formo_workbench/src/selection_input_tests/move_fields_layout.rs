// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn inspector(t: &mut InputTest, size: egui::Vec2, events: Vec<Input>) -> egui::FullOutput {
    t.time += 0.18;
    t.ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                size / t.ctx.zoom_factor(),
            )),
            time: Some(t.time),
            events,
            ..Default::default()
        },
        |ctx| {
            chrome::fit_workspace(ctx);
            t.app.inspector(ctx);
        },
    )
}

fn caption(frame: &egui::FullOutput, text: &str) -> egui::Pos2 {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text && !t.galley.elided => {
                let bounds = Rect::from_min_size(t.pos, t.galley.size());
                s.clip_rect.contains_rect(bounds).then_some(bounds.center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing or clipped {text}"))
}

#[test]
fn move_fields_layout_preserves_axis_order_local_scope_and_single_commit() {
    for (size, copy, chinese, zoom) in [
        (egui::vec2(1024., 720.), false, false, 0.875),
        (egui::vec2(1280., 720.), true, true, 0.875),
        (egui::vec2(1920., 1080.), false, true, 1.125),
        (egui::vec2(1920., 1080.), true, false, 1.125),
    ] {
        let mut t = InputTest::new();
        let before = t.edges();
        t.click(if copy { 0.5 } else { 1. }, 0.5);
        t.key(Key::M);
        if copy {
            crate::CONTROL_PRESS.set(true);
            t.step(vec![]);
        }
        assert_eq!(t.app.alternate_mode, copy);
        t.app.inspector_open = Some(true);
        t.app.panel = Panel::Structure;
        t.app.chinese = chinese;
        let action = if copy {
            t.app.t("Apply copy", "应用复制")
        } else {
            t.app.t("Apply move", "应用移动")
        };
        for _ in 0..3 {
            inspector(&mut t, size, vec![]);
        }
        let frame = inspector(&mut t, size, vec![]);
        assert_eq!(t.ctx.zoom_factor(), zoom);
        let centers = ["X", "Y", "Z"].map(|axis| caption(&frame, axis));
        let [x, y, z] = centers;
        assert_eq!(x.y, y.y);
        assert_eq!(y.y, z.y);
        let step = y.x - x.x;
        assert!(step > 75. && (step - (z.x - y.x)).abs() < 3., "{centers:?}");
        let apply = caption(&frame, action);
        assert!(apply.y > y.y + 46.);
        let click = |pos| InputTest::modified_block_events(pos, pos, Modifiers::NONE);
        // Empty fields must still mean zero. Type a long value into the active
        // axis and the last column so accidental clipping/overlap is observable.
        let axis = usize::from(copy);
        let delta = if copy {
            "2.000000000m"
        } else {
            "125.000000000mm"
        };
        for (i, value) in [(axis, delta), (2, "0.000000000mm")] {
            let pos = centers[i] + egui::vec2(18., 28.);
            inspector(&mut t, size, click(pos));
            let typed = inspector(&mut t, size, vec![Input::Text(value.into())]);
            assert_eq!(t.app.units.move_input[i], value);
            assert_eq!(caption(&typed, action), apply);
        }
        assert_eq!(t.edges(), before);
        // Confirm using the far right side, outside the old text-sized button.
        let right = t.ctx.content_rect().right();
        inspector(&mut t, size, click(egui::pos2(right - 38., apply.y)));
        t.step(vec![]);
        if copy {
            assert_eq!(t.edges().len(), before.len() + 4);
            assert_eq!(t.edges().iter().filter(|e| e[0][1] >= 2.).count(), 4);
            assert_eq!(t.app.selected.len(), 1);
        } else {
            let mut expected = before.clone();
            for p in expected.iter_mut().flatten().filter(|p| p[0] == 1.) {
                p[0] += 0.125;
            }
            assert_eq!(t.edges(), expected);
        }
        t.history(before);
    }
}
