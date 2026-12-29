// SPDX-License-Identifier: GPL-3.0-or-later
//! Offset a cabinet door and bore a round hole. Both solids start as R and P
//! gestures in a new empty FM. Only the separate paint swatch is a fixture.
use super::{
    Context, Document, DrawingCache, Event, Key, Modifiers, RawInput, Replay, Value, check, egui,
    json, key, preferences::click,
};
use crate::app::{Action, Gesture};

const TOL: f64 = 0.00005;

fn panel(points: &[[f64; 3]], y: f64) -> bool {
    points.len() == 4
        && [[0.2, 0.2], [1.8, 0.2], [1.8, 1.4], [0.2, 1.4]]
            .iter()
            .all(|&[x, z]| {
                points.iter().any(|p| {
                    (p[0] - x).abs() < TOL && (p[1] - y).abs() < TOL && (p[2] - z).abs() < TOL
                })
            })
}

fn on_circle(p: &[f64; 3]) -> bool {
    ((p[0] - 1.).hypot(p[1] - 0.8) - 0.25).abs() < TOL
}

fn curves(scene: &Value, sides: usize, through: bool) -> Result<(), String> {
    let edges = scene["protos"][0]["edges"]
        .as_array()
        .ok_or("missing plate edges")?;
    let mut ids = std::collections::BTreeMap::new();
    for edge in edges {
        if let Some(id) = edge["curve"].as_u64() {
            *ids.entry(id).or_insert(0usize) += 1;
        }
    }
    check(
        ids.len() == 1 + usize::from(through) && ids.values().all(|&count| count == sides),
        &format!("expected {sides} segments per circular rim, got {ids:?}"),
    )
}

impl Replay {
    // Inspect the stored graph in world space. A freestanding disk coincident
    // with a plate must not pass as a divided face or as a through hole.
    fn panel_task_shape(&self, cabinet: bool, finished: bool) -> Result<Option<usize>, String> {
        let bytes = self.app.native.as_ref().ok_or("missing document")?.save(
            self.app.session.as_deref().ok_or("missing session")?,
            self.app.modeling.revision().ok_or("missing revision")?,
            None,
        )?;
        let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
        let drawing = doc
            .drawing(&mut DrawingCache::default())
            .map_err(|e| e.message)?;
        let [item] = drawing.items.as_slice() else {
            return Err(format!(
                "expected one panel, got {} objects",
                drawing.items.len()
            ));
        };
        let mesh = &drawing.definitions[item.definition.ok_or("missing panel mesh")?];
        let actual = [mesh.points().len(), mesh.edges().len(), mesh.face_count()];
        let sides = if cabinet { 4 } else { self.app.radial_sides() };
        let expected = if !finished {
            [8 + sides, 12 + sides, 7]
        } else if cabinet {
            [16, 24, 11]
        } else {
            [8 + 2 * sides, 12 + 3 * sides, 6 + sides]
        };
        check(
            actual == expected,
            &format!("expected panel graph {expected:?}, got {actual:?}"),
        )?;
        let mut cap = None;
        let mut holes = [0, 0];
        let mut walls = 0;
        for f in 0..mesh.face_count() {
            for (index, ring) in mesh.face_loops(f).enumerate() {
                let points = ring
                    .iter()
                    .map(|&i| item.world.transform_point(mesh.points()[i]))
                    .collect::<Vec<_>>();
                if cabinet {
                    if index > 0 {
                        check(
                            panel(&points, 0.),
                            "200 mm inset around all four sides of the front",
                        )?;
                        holes[0] += 1;
                    } else if panel(&points, if finished { 0.08 } else { 0. }) {
                        check(cap.replace(f).is_none(), "only one inset front")?;
                    } else if finished
                        && points.len() == 4
                        && points.iter().filter(|p| (p[1] - 0.08).abs() < TOL).count() == 2
                        && points.iter().filter(|p| p[1].abs() < TOL).count() == 2
                    {
                        walls += 1;
                    }
                } else if index > 0 {
                    check(
                        points.len() == sides && points.iter().all(on_circle),
                        "250 mm circular inner loop",
                    )?;
                    let lower = points.iter().all(|p| p[2].abs() < TOL);
                    check(
                        lower || points.iter().all(|p| (p[2] - 0.2).abs() < TOL),
                        "a planar rim on a plate skin",
                    )?;
                    holes[usize::from(lower)] += 1;
                } else if points.iter().all(on_circle) {
                    if finished {
                        check(
                            points.len() == 4
                                && points.iter().filter(|p| p[2].abs() < TOL).count() == 2
                                && points.iter().filter(|p| (p[2] - 0.2).abs() < TOL).count() == 2,
                            "through bore walls must join the two skins without a cap",
                        )?;
                        walls += 1;
                    } else {
                        check(
                            points.len() == sides && cap.replace(f).is_none(),
                            "one circular panel",
                        )?;
                    }
                }
            }
        }
        check(
            holes == [1, i32::from(!cabinet && finished)]
                && cap.is_some() == (cabinet || !finished)
                && walls == if finished { sides } else { 0 },
            &format!("unexpected panel closure: holes {holes:?}, cap {cap:?}, walls {walls}"),
        )?;
        Ok(cap)
    }

    pub(super) fn cabinet_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        self.panel_task_cycle(ctx, raw, n, true)
    }

    pub(super) fn plate_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        self.panel_task_cycle(ctx, raw, n, false)
    }

    fn panel_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        cabinet: bool,
    ) -> Result<bool, String> {
        let stem = if cabinet {
            "cabinet-task"
        } else {
            "plate-task"
        };
        let file = format!("{stem}.fm");
        let id = egui::Id::new(stem);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |k: u16| [None, Some(true), Some(false)][usize::from(k)];
        let remember =
            |label: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(label), value));
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        // Cancel a circle on the board before drawing the real one. A face
        // used only as a drawing support must not become a preselection.
        if !cabinet && n == 20 {
            let step = id.with("cancel-circle");
            let phase = ctx.data(|d| d.get_temp::<u16>(step)).unwrap_or(0);
            if phase < 4 {
                if phase == 0 {
                    remember("selection", json!(self.app.selected));
                    remember("revision", json!(self.app.modeling.revision()));
                }
                if phase < 3 {
                    self.pointer(raw, [0.45, 0.45, 0.2], button(phase))?;
                } else {
                    check(
                        matches!(self.app.gesture, Gesture::Drawing(_, Some(_))),
                        "pick a temporary drawing support",
                    )?;
                    key(raw, Key::Escape, plain);
                }
                ctx.data_mut(|d| d.insert_temp(step, phase + 1));
                ctx.request_repaint();
                return Ok(false);
            }
            check(
                matches!(self.app.gesture, Gesture::Idle)
                    && json!(self.app.selected) == recall("selection")?
                    && json!(self.app.modeling.revision()) == recall("revision")?,
                "cancel C without changing the selection or document",
            )?;
        }
        // Use a valid free-circle preference, then correct it on the picked
        // face without clicking the center again or editing the plate twice.
        if !cabinet && matches!(n, 20 | 23) {
            let step = id.with(("segments", n));
            let phase = ctx.data(|d| d.get_temp::<u8>(step)).unwrap_or(0);
            if phase < 2 {
                if phase == 0 {
                    if n == 23 {
                        let hint = self.app.tool_hint(false);
                        check(
                            matches!(self.app.gesture, Gesture::Drawing(_, Some(_)))
                                && hint.contains("12")
                                && hint.contains("256")
                                && hint.contains("24s"),
                            "explain the surface limit at the picked center",
                        )?;
                    }
                    raw.events
                        .push(Event::Text(if n == 20 { "7s" } else { "24s" }.into()));
                } else {
                    key(raw, Key::Enter, plain);
                }
                ctx.data_mut(|d| d.insert_temp(step, phase + 1));
                ctx.request_repaint();
                return Ok(false);
            }
            ctx.data_mut(|d| {
                d.remove::<u8>(step);
                if n == 20 {
                    d.remove::<u16>(id.with("cancel-circle"));
                }
            });
            check(
                self.app.radial_sides() == if n == 20 { 7 } else { 24 },
                "correct the free circle preference after picking the face",
            )?;
        }
        let shot = match n {
            19 => Some("solid"),
            26 => Some(if cabinet { "inset" } else { "circle" }),
            33 => Some(if cabinet { "recess" } else { "bore" }),
            42 if cabinet => Some("eyedropper"),
            48 if cabinet => Some("sample"),
            52 if cabinet => Some("paint"),
            62 if cabinet => Some("reopened"),
            44 if !cabinet => Some("reopened"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let path = self.path.with_file_name(format!("{stem}-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            })
        {
            return Ok(false);
        }
        eprintln!(
            "{stem} n={n} tool={:?} objects={} dirty={}",
            self.app.tool,
            self.app.objects.len(),
            self.app.dirty
        );
        let end = if cabinet { 55 } else { 37 };
        if n >= end {
            match n - end {
                0 => key(raw, Key::Num4, ctrl),
                1 => key(raw, Key::Z, Modifiers::SHIFT),
                2 => {
                    check(
                        self.app.document_path.as_ref() == Some(&self.path.with_file_name(&file))
                            && self.app.dirty,
                        "save only the edited task project",
                    )?;
                    remember("saved", self.stored_view_scene()?);
                    key(raw, Key::S, ctrl);
                }
                3 => {}
                4 | 7 => {
                    check(
                        !self.app.dirty
                            && self.app.document_path.as_ref()
                                == Some(&self.path.with_file_name(&file))
                            && self.stored_view_scene()? == recall("saved")?,
                        "preserve the entire panel, material sides, curve IDs and view on disk",
                    )?;
                    self.app.run(ctx, Action::CloseProject);
                }
                5 | 8 => check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty(),
                    "return to the untouched seed project",
                )?,
                6 => self.child_values_cycle(ctx, raw, 46, &file)?,
                _ => unreachable!(),
            }
            return Ok(true);
        }
        if n > 0 {
            check(
                self.app.document_path.as_ref() == Some(&self.path.with_file_name(&file)),
                "edit only the task fixture",
            )?;
        }
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, &file)?,
            1 => {
                check(
                    !self.app.dirty && self.app.objects.is_empty(),
                    "start from an empty task",
                )?;
                key(raw, Key::Num1, ctrl);
            }
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, plain),
            4..=6 => self.pointer(raw, [0.; 3], button(n - 4))?,
            7 => self.pointer(raw, [0.8, 0.4, 0.], None)?,
            8 => raw.events.push(Event::Text(
                if cabinet {
                    "2000mm × 600mm"
                } else {
                    "2000mm × 1600mm"
                }
                .into(),
            )),
            9 | 16 | 25 | 32 => key(raw, Key::Enter, plain),
            10 => {
                check(self.app.objects.len() == 1, "R creates one footprint")?;
                remember("owner", json!(self.app.objects[0].id));
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            11 => key(raw, Key::P, plain),
            12..=14 => self.pointer(
                raw,
                [1., if cabinet { 0.3 } else { 0.8 }, 0.],
                button(n - 12),
            )?,
            15 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "pick the footprint for P",
                )?;
                raw.events.push(Event::Text(
                    if cabinet { "+1600mm" } else { "+200mm" }.into(),
                ));
            }
            17 => {
                let extent = if cabinet {
                    [2., 0.6, 1.6]
                } else {
                    [2., 1.6, 0.2]
                };
                check(
                    self.app.objects.len() == 1
                        && self.app.objects[0].bounds == Some([[0.; 3], extent])
                        && self.app.objects[0].id == recall("owner")?,
                    "extrude the same board at the exact dimensions",
                )?;
                key(raw, if cabinet { Key::Num2 } else { Key::Num1 }, ctrl);
            }
            18 | 38 => key(raw, Key::Z, Modifiers::SHIFT),
            19 => key(raw, if cabinet { Key::F } else { Key::C }, plain),
            20..=22 => self.pointer(
                raw,
                if cabinet {
                    [0.1, 0., 0.8]
                } else {
                    [1., 0.8, 0.2]
                },
                button(n - 20),
            )?,
            23 => self.pointer(
                raw,
                if cabinet {
                    [0.2, 0., 0.8]
                } else {
                    [1.25, 0.8, 0.2]
                },
                None,
            )?,
            24 => {
                check(
                    if cabinet {
                        matches!(self.app.gesture, Gesture::Offset { .. })
                    } else {
                        matches!(self.app.gesture, Gesture::Drawing(_, Some(_)))
                    },
                    "bind the front offset or the circle center to its support",
                )?;
                raw.events
                    .push(Event::Text(if cabinet { "+200mm" } else { "250mm" }.into()));
            }
            26 | 33 => {
                let finished = n == 33;
                let cap = self.panel_task_shape(cabinet, finished)?;
                let scene = self.stored_view_scene()?;
                check(
                    scene["groups"][0]["uid"] == recall("owner")?,
                    "retain the original board identity",
                )?;
                if cabinet {
                    if finished {
                        remember("face", json!(cap.ok_or("missing recessed panel")?));
                    }
                } else {
                    curves(&scene, self.app.radial_sides(), finished)?;
                    if finished {
                        let original = recall("divided")?;
                        let old = original["protos"][0]["edges"]
                            .as_array()
                            .ok_or("missing top rim")?;
                        let edges = scene["protos"][0]["edges"]
                            .as_array()
                            .ok_or("missing hole")?;
                        check(
                            old.iter().all(|e| edges.contains(e)),
                            "retain every outside edge and the original top curve ID",
                        )?;
                    }
                }
                remember(if finished { "finished" } else { "divided" }, scene);
            }
            27 => key(raw, Key::P, plain),
            28..=30 => self.pointer(
                raw,
                if cabinet {
                    [1., 0., 0.8]
                } else {
                    [1., 0.8, 0.2]
                },
                button(n - 28),
            )?,
            31 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "pick only the inset face for P",
                )?;
                if !cabinet {
                    check(
                        matches!(&self.app.gesture, Gesture::Extrude { stop: Some(s), .. }
                            if s.through_only && (s.depth_m - 0.2).abs() < 0.00005),
                        "stop the circular panel at the opposite face",
                    )?;
                }
                raw.events
                    .push(Event::Text(if cabinet { "-80mm" } else { "-200mm" }.into()));
            }
            34 | 52 => {
                if n == 52 {
                    let mut expected = recall("bare")?;
                    let scene = self.stored_view_scene()?;
                    let i = recall("face")?.as_u64().ok_or("missing panel face")? as usize;
                    let target = &scene["protos"][0]["faces"][i];
                    check(
                        target["mat"] == "Walnut" && target["color"].is_array(),
                        "paint the visible recessed front",
                    )?;
                    let face = &mut expected["protos"][0]["faces"][i];
                    face["mat"] = target["mat"].clone();
                    face["color"] = target["color"].clone();
                    check(
                        scene["protos"] == expected["protos"],
                        "no paint on the back, adjacent frame, returns or sample card",
                    )?;
                    remember("painted", scene);
                }
                key(raw, Key::Z, ctrl);
            }
            35 | 53 => {
                check(
                    self.stored_view_scene()? == recall(if n == 35 { "divided" } else { "bare" })?,
                    "undo one gesture",
                )?;
                key(raw, Key::Y, ctrl);
            }
            36 | 54 => {
                check(
                    self.stored_view_scene()?
                        == recall(if n == 36 { "finished" } else { "painted" })?,
                    "redo one gesture",
                )?;
                key(raw, Key::Space, plain);
            }
            37 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"define_material","name":"Walnut","rgb":[125,72,40]},
                    {"op":"build_mesh","name":"Sample","mesh":{
                        "points":[[2.25,0,0.5],[2.65,0,0.5],[2.65,0,1.1],[2.25,0,1.1]],
                        "faces":[[[0,1,2,3]]]
                    },"attributes":{"faces":[{"face":0,"material":"Walnut","double_sided":true}]}}
                ]}),
            )?,
            39 => {
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-paint-sample")));
                key(raw, Key::B, plain);
            }
            40 => {
                check(
                    self.app.objects.len() == 2,
                    "keep the color sample separate from the cabinet",
                )?;
                remember("bare", self.stored_view_scene()?);
            }
            41..=43 => {
                // Material controls follow the outliner and entity fields in
                // one scroll area. A laid-out label can still be clipped.
                let sample = "qa-paint-sample";
                let pos = ctx
                    .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(sample)))
                    .ok_or("B must show the expanded materials palette")?;
                let screen = ctx.content_rect();
                eprintln!("cabinet eyedropper n={n} center={pos:?} screen={screen:?}");
                if n == 41 && pos.y > screen.bottom() - 90. {
                    let retry = id.with("palette-scroll");
                    let count = ctx.data(|d| d.get_temp::<u8>(retry)).unwrap_or(0);
                    check(count < 18, "scroll the eyedropper into view")?;
                    ctx.data_mut(|d| d.insert_temp(retry, count + 1));
                    let hover = egui::pos2(pos.x, screen.bottom() - 115.);
                    raw.events.push(Event::PointerMoved(hover));
                    if count % 5 == 1 {
                        let steps = ((pos.y - hover.y) / 7.).ceil() as usize;
                        for _ in 0..steps.min(256) {
                            raw.events.push(Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0., -7.),
                                modifiers: plain,
                            });
                        }
                    }
                    ctx.request_repaint();
                    return Ok(false);
                }
                let target = id.with("eyedropper-center");
                if n == 41 {
                    // Wheel smoothing can keep moving the palette for several
                    // frames after the button first comes into view.
                    let settle = id.with("palette-settle");
                    let (last, stable, frames) = ctx
                        .data(|d| d.get_temp::<(egui::Pos2, u8, u8)>(settle))
                        .unwrap_or((pos, 0, 0));
                    let stable = if last == pos { stable + 1 } else { 0 };
                    check(frames < 90, "wait for the paint palette to settle")?;
                    if stable < 4 {
                        ctx.data_mut(|d| d.insert_temp(settle, (pos, stable, frames + 1)));
                        ctx.request_repaint();
                        return Ok(false);
                    }
                    ctx.data_mut(|d| {
                        d.remove::<(egui::Pos2, u8, u8)>(settle);
                        d.remove::<u8>(id.with("palette-scroll"));
                        d.insert_temp(target, pos);
                    });
                } else {
                    check(
                        ctx.data(|d| d.get_temp::<egui::Pos2>(target)) == Some(pos),
                        "eyedropper moved during the click",
                    )?;
                }
                click(ctx, raw, n - 41, sample)?;
            }
            44 => check(self.app.paint_sample_armed, "arm B's eyedropper")?,
            45..=47 => self.pointer(raw, [2.45, 0., 0.8], button(n - 45))?,
            48 => check(
                self.app.paint_material.as_deref() == Some("Walnut")
                    && !self.app.paint_sample_armed
                    && self.stored_view_scene()? == recall("bare")?,
                "sample Walnut without modifying either object",
            )?,
            49..=51 => self.pointer(raw, [1., 0.08, 0.8], button(n - 49))?,
            _ => unreachable!(),
        }
        Ok(true)
    }
}
