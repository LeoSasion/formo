// SPDX-License-Identifier: GPL-3.0-or-later
//! Fit a pair of independent pictures, then one, without changing either image.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn fit_reference_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "fit-reference.fm";
        const MENU: &str = "qa-ref-fit-selection";
        // The existing two-image gesture places West and East using pointer events.
        if n <= 32 {
            return self.reference_multi_cycle(ctx, raw, n, FILE);
        }
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let camera = self.app.viewport.camera_pose();
        let selected = self.app.reference_selection().len();
        let scene = || self.stored_view_scene();
        let before = || {
            ctx.data(|d| d.get_temp::<Value>(id.with("before")))
                .ok_or("missing picture scene")
        };
        let capture = |name: &str| {
            let path = self
                .path
                .with_file_name(format!("fit-reference-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let west = [0.75, 0.875, 0.];
        // Pointer placement unprojects screen coordinates. Compare exactly to
        // the saved corners of this axis-aligned pair, not ideal click positions.
        let expected_center = |count: usize| -> Result<[f32; 3], String> {
            let stored = before()?;
            let mut center = [0.; 3];
            for (axis, coord) in center.iter_mut().enumerate() {
                let mut low = f32::INFINITY;
                let mut high = f32::NEG_INFINITY;
                for i in 0..count {
                    let row = &stored["reference_images"][i];
                    let value = |key: &str| row[key][axis].as_f64().ok_or("picture coordinate");
                    let origin = value("origin")?;
                    let diagonal = origin + value("u")? + value("v")?;
                    low = low.min(origin as f32);
                    high = high.max(diagonal as f32);
                }
                *coord = low.midpoint(high);
            }
            Ok(center)
        };
        let unchanged = || -> Result<(), String> {
            let a = before()?;
            let b = scene()?;
            for k in ["reference_images", "groups", "protos", "materials"] {
                check(a[k] == b[k], &format!("framing changes {k} at {n}"))?;
            }
            Ok(())
        };
        eprintln!("{FILE} {n} pictures={selected} target={:?}", camera.target);
        match n {
            33 => {
                check(
                    selected == 2 && self.app.enabled(Action::FitSelection, ctx),
                    "frame both selected pictures",
                )?;
                let rev = self
                    .app
                    .modeling
                    .revision()
                    .ok_or("no revision")?
                    .to_owned();
                ctx.data_mut(|d| d.insert_temp(id.with("revision"), rev));
                key(raw, Key::Z, ctrl | Modifiers::ALT);
            }
            35 => {
                unchanged()?;
                check(
                    selected == 2 && !camera.perspective && camera.target == expected_center(2)?,
                    "Ctrl+Alt+Z frames West and East",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("distance"), camera.distance));
                capture("pair");
            }
            36 => key(raw, Key::Escape, Modifiers::NONE),
            37..=39 | 41..=43 => {
                let first = if n < 40 { 37 } else { 41 };
                let p = self
                    .app
                    .viewport
                    .replay_position(west)
                    .ok_or("West center")?;
                raw.events.push(Event::PointerMoved(p));
                if n > first {
                    raw.events.push(Event::PointerButton {
                        pos: p,
                        button: if first == 37 {
                            PointerButton::Primary
                        } else {
                            PointerButton::Secondary
                        },
                        pressed: n == first + 1,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            40 => {
                check(selected == 1, "select only West after framing the pair")?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(MENU)));
            }
            45 => capture("menu"),
            46..=48 => click(ctx, raw, n - 46, MENU)?,
            50 => {
                unchanged()?;
                let distance = ctx
                    .data(|d| d.get_temp::<f32>(id.with("distance")))
                    .ok_or("no pair distance")?;
                let rev = ctx
                    .data(|d| d.get_temp::<String>(id.with("revision")))
                    .ok_or("no initial revision")?;
                check(
                    self.app.modeling.revision() == Some(rev.as_str()),
                    "framing changes the model revision",
                )?;
                check(
                    selected == 1
                        && camera.target == expected_center(1)?
                        && camera.distance < distance
                        && !camera.perspective,
                    "menu isolates West, ignoring East and the site",
                )?;
                capture("west");
            }
            51 => key(raw, Key::S, ctrl),
            53 | 60 => {
                check(!self.app.dirty, "view and pictures saved")?;
                self.app.run(ctx, Action::CloseProject);
            }
            55 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            58 => {
                unchanged()?;
                check(
                    camera.target == expected_center(1)? && !camera.perspective,
                    "reopen with West centered",
                )?;
                capture("reopened");
            }
            34 | 44 | 49 | 52 | 54 | 56 | 57 | 59 | 61 => {}
            _ => unreachable!(),
        }
        Ok(())
    }
}
