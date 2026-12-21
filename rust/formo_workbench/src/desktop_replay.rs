// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise real desktop frames. Input is synthetic and is confined to this
//! test process. Only new FM fixtures in a private directory are opened.
#[path = "desktop_replay_inset.rs"]
mod inset;
#[path = "desktop_replay_room.rs"]
mod room;
#[path = "desktop_replay_rotation.rs"]
mod rotation;
#[path = "desktop_replay_window.rs"]
mod window;
use super::{Gesture, Tool, Workbench};
use eframe::{
    App,
    egui::{self, Context, Event, Key, Modifiers, PointerButton, RawInput},
};
use formo_core::model::{Document, display::DrawingCache};
use serde_json::{Value, json};
use std::{
    io::{Error, Write},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

fn check(ok: bool, why: &str) -> Result<(), String> {
    ok.then_some(()).ok_or_else(|| why.to_string())
}

fn key(raw: &mut RawInput, key: Key, modifiers: Modifiers) {
    raw.modifiers = modifiers;
    for pressed in [true, false] {
        raw.events.push(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        });
    }
}

struct Replay {
    app: Workbench,
    path: PathBuf,
    done: mpsc::Sender<Result<(), String>>,
    suite_start: Instant,
    old_save: Option<u64>,
    selection_edit: Option<Instant>,
    blocked: Option<mpsc::Sender<()>>,
    checked_search: bool,
    material_phase: u8,
    offset_phase: u8,
    cut_phase: u8,
    window_phase: u8,
    room: room::Room,
    rotation: rotation::Rotation,
    inset: inset::Inset,
    window_id: Option<String>,
    path_phase: u8,
    path_retry: u8,
    path_id: Option<String>,
    path_pixels: Option<[egui::Pos2; 2]>,
    removal_phase: u8,
    regroup_phase: u8,
    checked_group_click: bool,
    stage: u8,
    skip: u8,
}

impl Replay {
    // Hold the same short-lived project lock as a backup. The real editor
    // or guest may prepare a request, but cannot publish it until released.
    fn hold_project(&mut self) -> Result<(), String> {
        let projects = self.app.native.clone().ok_or("missing project")?;
        let (held, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        std::thread::spawn(move || {
            projects.while_busy(|| {
                if held.send(()).is_ok() {
                    let _ = wait.recv_timeout(Duration::from_secs(10));
                }
            })
        });
        ready
            .recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        self.blocked = Some(release);
        Ok(())
    }

    fn pointer(
        &self,
        raw: &mut RawInput,
        world: [f32; 3],
        pressed: Option<bool>,
    ) -> Result<(), String> {
        let pos = self
            .app
            .viewport
            .replay_position(world)
            .ok_or_else(|| format!("offscreen {world:?}"))?;
        raw.events.push(Event::PointerMoved(pos));
        if let Some(pressed) = pressed {
            raw.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        Ok(())
    }

    fn bounds(&self, height: f32) -> Result<[[f32; 3]; 2], String> {
        let [part] = self.app.objects.as_slice() else {
            return Err("expected one object".into());
        };
        let b = part.bounds.ok_or("no bounds")?;
        for (i, length) in [8., 6., height].into_iter().enumerate() {
            check(
                ((b[1][i] - b[0][i]) - length).abs() < 1e-5,
                &format!("bad extent {i}: {b:?}"),
            )?;
        }
        check(part.can_extrude() == (height == 0.), "wrong profile role")?;
        Ok(b)
    }

    fn path_cycle(&mut self, raw: &mut RawInput) -> Result<(), String> {
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let click = |step: u8| [None, Some(true), Some(false)][step as usize];
        let n = self.path_phase;
        eprintln!(
            "path {n} count={} tool={:?}",
            self.app.objects.len(),
            self.app.tool
        );
        let check_path = |vertices: usize, edges: usize, faces: usize| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let file = Document::from_fm(&bytes).map_err(|e| e.message)?;
            let drawing = file
                .drawing(&mut DrawingCache::default())
                .map_err(|e| e.message)?;
            let [item] = drawing.items.as_slice() else {
                return Err("continuation created another object".into());
            };
            let mesh = &drawing.definitions[item.definition.unwrap()];
            check(
                Some(&item.object.id) == self.path_id.as_ref()
                    && mesh.points().len() == vertices
                    && mesh.edges().len() == edges
                    && mesh.face_count() == faces,
                "path topology or identity changed",
            )?;
            check(file.export_fm() == bytes, "path did not round trip")
        };
        let first = [0., 0., 0.];
        let last = [0., 0.85, 0.];
        if (4..=21).contains(&n) {
            let pixel = |world| {
                self.app
                    .viewport
                    .replay_position(world)
                    .ok_or_else(|| "line anchor moved off screen".to_owned())
            };
            let current = [pixel(first)?, pixel([1.2, 0., 0.])?];
            let previous = *self.path_pixels.get_or_insert(current);
            for (a, b) in previous.into_iter().zip(current) {
                let delta = (a - b).abs()
                    * raw.viewports[&raw.viewport_id]
                        .native_pixels_per_point
                        .unwrap_or(1.);
                if delta.x > 0.5 || delta.y > 0.5 {
                    return Err(format!("line moved the camera at {n}: {a:?} -> {b:?}"));
                }
            }
        }
        match n {
            0 => key(raw, Key::L, plain),
            1..=6 => self.pointer(
                raw,
                if n < 4 { first } else { [1.2, 0., 0.] },
                click((n - 1) % 3),
            )?,
            7 => {
                self.path_id = self.app.selected.first().cloned();
                check(self.path_id.is_some(), "path was not selected")?;
            }
            8..=13 => self.pointer(
                raw,
                if n < 11 { [1.2, 0.85, 0.] } else { last },
                click((n - 8) % 3),
            )?,
            14 => {
                check_path(4, 3, 0)?;
                key(raw, Key::Z, ctrl);
            }
            15..=17 => {
                if n == 15 {
                    check_path(3, 2, 0)?;
                    check(
                        matches!(&self.app.gesture,Gesture::Line { points,owner } if points.len()==3 && *owner==self.path_id),
                        "undo lost line owner",
                    )?;
                    // Escape releases the direction lock first. A rejected
                    // vertex must leave the chain and redo history intact.
                    match self.path_retry {
                        0 => key(raw, Key::ArrowRight, plain),
                        1 => {
                            check(self.app.viewport.axis_lock.is_some(), "axis not locked")?;
                            key(raw, Key::Escape, plain);
                        }
                        k @ 2..=4 => {
                            check(self.app.viewport.axis_lock.is_none(), "axis still locked")?;
                            self.pointer(raw, [1.2, 0., 0.], click(k - 2))?;
                        }
                        5 => {
                            check(
                                self.app.error.take().is_some() && self.app.can_redo,
                                "rejected vertex changed line history",
                            )?;
                        }
                        _ => unreachable!(),
                    }
                    self.path_retry += 1;
                    if self.path_retry < 6 {
                        self.skip = 2;
                        return Ok(());
                    }
                }
                self.pointer(raw, last, click(n - 15))?;
            }
            18..=20 => {
                if n == 18 {
                    check_path(4, 3, 0)?;
                }
                self.pointer(raw, first, click(n - 18))?;
                if n == 20 {
                    // A later motion in the same frame must not place another vertex.
                    self.pointer(raw, [0.35, 0.27, 0.], None)?;
                }
            }
            21 => {
                check_path(4, 4, 1)?;
                check(
                    matches!(self.app.gesture, Gesture::Idle),
                    "closed path stayed active",
                )?;
                key(raw, Key::P, plain);
            }
            22..=24 => self.pointer(raw, [0.57, 0.39, 0.], click(n - 22))?,
            25 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(0),
                            ..
                        }
                    ),
                    "pick newly closed path",
                )?;
                raw.events.push(Event::Text("+120mm".into()));
            }
            26 => key(raw, Key::Enter, plain),
            27 | 29 => {
                check_path(8, 12, 6)?;
                key(raw, Key::Z, ctrl);
            }
            28 => {
                check_path(4, 4, 1)?;
                key(raw, Key::Y, ctrl);
            }
            30..=33 => {
                let steps = 34 - n as usize;
                check_path(
                    if steps == 4 { 4 } else { steps + 1 },
                    steps,
                    usize::from(steps == 4),
                )?;
                key(raw, Key::Z, ctrl);
            }
            34 => {
                check(
                    self.app.objects.is_empty() && !self.app.dirty && !self.app.can_undo,
                    "unexpected path history",
                )?;
                key(raw, Key::L, plain);
            }
            35..=40 => self.pointer(
                raw,
                if n < 38 { first } else { [1.2, 0., 0.] },
                click((n - 35) % 3),
            )?,
            41..=43 => {
                if n == 41 {
                    self.path_id = self.app.selected.first().cloned();
                }
                if n == 43 {
                    self.hold_project()?;
                }
                self.pointer(raw, [1.2, 0.85, 0.], click(n - 41))?;
            }
            44 | 45 => {
                let segments = (46 - n) as usize;
                check_path(segments + 1, segments, 0)?;
                check(
                    matches!(self.app.gesture, Gesture::Idle),
                    "a late reply revived the cancelled chain",
                )?;
                key(raw, Key::Z, ctrl);
            }
            46 => {
                check(
                    self.app.objects.is_empty() && !self.app.dirty && !self.app.can_undo,
                    "lost the in-flight edit or introduced an extra history step",
                )?;
                key(raw, Key::Space, plain);
            }
            _ => unreachable!(),
        }
        self.path_phase += 1;
        self.skip = 2;
        Ok(())
    }

    // Select, cancel two tentative cuts, constrain the third to Y and
    // exercise the entire division as one history entry.
    fn cut_cycle(&mut self, raw: &mut RawInput) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let n = self.cut_phase;
        let [item] = self.app.objects.as_slice() else {
            return Err("cut changed object count".into());
        };
        let [a, b] = item.bounds.ok_or("missing panel bounds")?;
        let mid = std::array::from_fn(|i| (a[i] + b[i]) * 0.5);
        let click = |step: u8| [None, Some(true), Some(false)][step as usize];
        let check_mesh = |count: usize| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
            let drawing = doc
                .drawing(&mut DrawingCache::default())
                .map_err(|e| e.message)?;
            let [one] = drawing.items.as_slice() else {
                return Err("split created an extra object".into());
            };
            let mesh = &drawing.definitions[one.definition.unwrap()];
            check(
                one.object.id == item.id
                    && mesh.face_count() == count
                    && mesh.edges().len() == if count == 1 { 4 } else { 7 }
                    && mesh.points().len() == if count == 1 { 4 } else { 6 },
                "unexpected panel partition",
            )?;
            check(doc.export_fm() == bytes, "cut FM round trip")
        };
        eprintln!(
            "cut {n} {:?} selected={}",
            self.app.tool,
            self.app.selected.len()
        );
        match n {
            0..=2 => self.pointer(raw, mid, click(n))?,
            3 => {
                check(
                    self.app.selected == std::slice::from_ref(&item.id),
                    "missed independent face",
                )?;
                key(raw, Key::L, plain);
            }
            4..=6 | 8..=10 | 12..=14 => {
                check(self.app.tool == Tool::Line, "line shortcut after selection")?;
                if n == 8 || n == 12 {
                    check(
                        matches!(self.app.gesture, Gesture::Idle),
                        "cut anchor survived cancellation",
                    )?;
                    check_mesh(1)?;
                }
                let phase = (n - 4) % 4;
                self.pointer(raw, [mid[0], a[1], mid[2]], click(phase))?;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                // On release the user may already have let go of Ctrl.
                raw.modifiers = if phase == 2 { plain } else { ctrl };
            }
            7 | 11 => {
                check(
                    matches!(self.app.gesture, Gesture::Cut { .. }),
                    "no cut anchor",
                )?;
                check_mesh(1)?;
                if n == 7 {
                    key(raw, Key::Z, ctrl);
                } else {
                    key(raw, Key::Escape, plain);
                }
            }
            15 => key(raw, Key::ArrowLeft, plain),
            16..=18 => {
                check(
                    matches!(self.app.gesture, Gesture::Cut { .. }),
                    "lost cut anchor",
                )?;
                check(
                    self.app.viewport.axis_lock.is_some(),
                    "cut did not lock to Y",
                )?;
                self.pointer(raw, [mid[0], b[1], mid[2]], click(n - 16))?;
                if n == 18 {
                    self.pointer(raw, mid, None)?;
                }
            }
            19 | 21 => {
                check(
                    matches!(self.app.gesture, Gesture::Idle)
                        && self.app.viewport.axis_lock.is_none(),
                    "cut remained active",
                )?;
                check_mesh(2)?;
                key(raw, Key::Z, ctrl);
            }
            20 => {
                check_mesh(1)?;
                key(raw, Key::Y, ctrl);
            }
            22 => {
                check_mesh(1)?;
                key(raw, Key::Space, plain);
            }
            23 => key(raw, Key::Escape, plain),
            24 => check(self.app.selected.is_empty(), "cut left a stale selection")?,
            _ => unreachable!(),
        }
        self.cut_phase += 1;
        self.skip = 2;
        Ok(())
    }

    // F splits the outline. A subsequent P must use the triangle's actual
    // source region, even though both faces select the same root object.
    fn offset_cycle(&mut self, raw: &mut RawInput) -> Result<(), String> {
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let phase = self.offset_phase;
        let [obj] = self.app.objects.as_slice() else {
            return Err("expected one footprint".into());
        };
        let [lo, hi] = obj.bounds.ok_or("missing footprint bounds")?;
        let mid = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2., lo[2]];
        let band = [lo[0] + 0.1, mid[1], lo[2]];
        let check_mesh = |points: usize, edges: usize, faces: usize| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let file = Document::from_fm(&bytes).map_err(|e| e.message)?;
            let drawing = file
                .drawing(&mut DrawingCache::default())
                .map_err(|e| e.message)?;
            let [item] = drawing.items.as_slice() else {
                return Err("changed occurrence".into());
            };
            let mesh = &drawing.definitions[item.definition.unwrap()];
            check(
                item.object.id == obj.id
                    && mesh.points().len() == points
                    && mesh.edges().len() == edges
                    && mesh.face_count() == faces,
                "offset or regional pull changed the wrong boundary",
            )?;
            check(file.export_fm() == bytes, "partition round trip")
        };
        eprintln!(
            "offset {phase} {:?} input={:?}",
            self.app.tool, self.app.value_text
        );
        let click = |step: u8| [None, Some(true), Some(false)][step as usize];
        // Exercise cancellation initiated outside the viewport and a
        // rejected write, then reuse the tool without the previous plane.
        if phase < 12 {
            match phase {
                0 => key(raw, Key::F, plain),
                1..=3 | 6..=8 => self.pointer(raw, band, click((phase - 1) % 5))?,
                4 | 9 => {
                    check(matches!(self.app.gesture, Gesture::Offset { .. }), "pick F")?;
                    let input = if phase == 4 { "+150mm" } else { "+4000mm" };
                    raw.events.push(Event::Text(input.into()));
                }
                5 => {
                    check(!self.app.value_text.is_empty(), "missing F input")?;
                    self.app.select([], plain);
                    check(
                        matches!(self.app.gesture, Gesture::Idle) && self.app.value_text.is_empty(),
                        "selection retained previous F target",
                    )?;
                }
                10 => key(raw, Key::Enter, plain),
                11 => {
                    check_mesh(4, 4, 1)?;
                    check(
                        self.app.error.take().is_some()
                            && matches!(self.app.gesture, Gesture::Idle)
                            && self.app.value_text.is_empty(),
                        "failed F retained target or distance",
                    )?;
                    key(raw, Key::Space, plain);
                }
                _ => unreachable!(),
            }
            self.offset_phase += 1;
            self.skip = 2;
            return Ok(());
        }
        let phase = phase - 12;
        match phase {
            0 | 5 => {
                check_mesh(4, 4, 1)?;
                check(matches!(self.app.gesture, Gesture::Idle), "cancel F")?;
                key(raw, Key::F, plain);
            }
            1..=3 | 6..=8 => {
                check(self.app.tool == Tool::Offset, "offset shortcut")?;
                self.pointer(
                    raw,
                    band,
                    click(if phase < 5 { phase - 1 } else { phase - 6 }),
                )?;
            }
            4 | 9 => {
                check(
                    matches!(self.app.gesture, Gesture::Offset { .. }),
                    "pick offset plane",
                )?;
                if phase == 4 {
                    key(raw, Key::Escape, plain)
                } else {
                    raw.events.push(Event::Text("+200mm".into()));
                }
            }
            10 | 16 | 25 => key(raw, Key::Enter, plain),
            11 | 20 => {
                check_mesh(8, 8, 2)?;
                key(raw, Key::P, plain);
            }
            12..=14 => {
                self.pointer(raw, band, click(phase - 12))?;
                if phase == 14 {
                    // A later move in this frame must not retarget the release.
                    self.pointer(raw, mid, None)?;
                }
            }
            15 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(0),
                            ..
                        }
                    ),
                    "pick wall band",
                )?;
                raw.events.push(Event::Text("+3000mm".into()));
            }
            17 | 19 => {
                check_mesh(16, 24, 11)?;
                check((hi[2] - lo[2] - 3.).abs() < 1e-5, "wall height")?;
                key(raw, Key::Z, ctrl);
            }
            18 => {
                check_mesh(8, 8, 2)?;
                key(raw, Key::Y, ctrl);
            }
            21..=23 => {
                self.pointer(raw, mid, click(phase - 21))?;
                if phase == 23 {
                    self.pointer(raw, band, None)?;
                }
            }
            24 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(1),
                            ..
                        }
                    ),
                    "pick inner panel",
                )?;
                raw.events.push(Event::Text("-300mm".into()));
            }
            26 => {
                check_mesh(12, 16, 6)?;
                check(
                    (lo[2] + 0.3).abs() < 1e-5 && hi[2].abs() < 1e-5,
                    "recess direction",
                )?;
                key(raw, Key::Z, ctrl);
            }
            27 => {
                check_mesh(8, 8, 2)?;
                key(raw, Key::Z, ctrl);
            }
            28 => {
                check_mesh(4, 4, 1)?;
                key(raw, Key::Space, plain);
            }
            29 => key(raw, Key::Escape, plain),
            _ => unreachable!(),
        }
        self.offset_phase += 1;
        self.skip = 2;
        Ok(())
    }

    // Optional, sequential desktop latency check. Measure one complete
    // recipe from submission to the next ready frame, including rendering
    // the new snapshot. Undo and validate outside each timed interval.
    fn selection_cycle(&mut self, ctx: &Context) -> Result<bool, String> {
        if self.stage == 120 {
            check(self.app.objects.len() == 1, "missing master column")?;
            self.app.replay_recipe(
                ctx,
                json!({"version":1,"unit":"mm","action":"apply","steps":[
                    {"op":"place_instances","target":{"id":self.app.objects[0].id},
                     "grid":{"origin":[4000,0,0],"counts":[128,64,1],"spacing":[4000,4000,3000]}}
                ]}),
            )?;
            self.stage += 1;
            return Ok(false);
        }
        let phase = self.stage - 121;
        if phase == 20 {
            check(
                !self.app.can_undo && !self.app.dirty && self.app.objects.is_empty(),
                "seed did not undo",
            )?;
            return Ok(true);
        }
        if phase % 3 == 2 {
            let elapsed = self.selection_edit.take().ok_or("timer missing")?.elapsed();
            let response = self.app.replay_console_result()?;
            check(
                response["ok"] == true
                    && response["events"][0]["changes"]["updated"]
                        == json!([self.app.objects[0].id])
                    && self.app.objects[0].bounds.is_some_and(|b| b[0][0] == 0.25)
                    && self.app.selected.len() == 8193
                    && self
                        .app
                        .selected
                        .iter()
                        .eq(self.app.objects.iter().map(|o| &o.id)),
                "move lost an object, selection or receipt",
            )?;
            eprintln!(
                "selection_update trial={} count=8193 elapsed_us={}",
                phase / 3,
                elapsed.as_micros()
            );
            self.app.run(ctx, super::Action::Undo);
        } else if phase % 3 == 0 {
            check(
                self.app.objects.len() == 8193
                    && self.app.objects[0].bounds.is_some_and(|b| b[0][0] == 0.),
                "wrong array or failed undo",
            )?;
            if phase == 18 {
                self.app.run(ctx, super::Action::Undo);
            } else {
                self.app.run(ctx, super::Action::SelectAll);
            }
        } else if phase == 19 {
            check(
                self.app.objects.len() == 1,
                "array did not undo in one step",
            )?;
            self.app.run(ctx, super::Action::Undo);
        } else {
            check(self.app.selected.len() == 8193, "select all placements")?;
            let recipe = json!({"version":1,"action":"apply","steps":[
                {"op":"translate","target":{"id":self.app.objects[0].id},"delta":[0.25,0,0]}
            ]});
            self.selection_edit = Some(Instant::now());
            self.app.replay_recipe(ctx, recipe)?;
        }
        self.stage += 1;
        Ok(false)
    }

    // Interleave a palette transaction with the live A-B-C polyline. Then
    // repeat the original line sequence to exercise ordinary segment undo.
    fn material_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<bool, String> {
        const NAME: &str = "饰面";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let active = matches!(&self.app.gesture, Gesture::Line { points, .. } if points.len() == 3);
        let painted = self.app.materials.iter().any(|m| m.name == NAME);
        let phase = self.material_phase;
        eprintln!(
            "material {phase} segments_active={active} painted={painted} brush={:?} objects={}",
            self.app.paint_material,
            self.app.objects.len()
        );
        match phase {
            0 => {
                check(
                    active && !painted && !self.app.selected.is_empty(),
                    "missing line selection",
                )?;
                self.app.open_materials(ctx);
            }
            1 => {
                check(self.app.materials_modal(), "expected material dialog")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            2 => {
                check(
                    !self.app.materials_modal() && active && !painted,
                    "cancel lost polyline",
                )?;
                self.app.replay_new_color(ctx, NAME, true);
            }
            3 => {
                let error = self.app.error.take().unwrap_or_default();
                check(
                    error.starts_with("conflict") && active && !painted,
                    "failed edit changed polyline",
                )?;
                self.app.replay_new_color(ctx, NAME, false);
            }
            4 => {
                check(painted && self.app.objects.len() == 2, "color edit failed")?;
                self.app.paint_material = Some(NAME.into());
                key(raw, Key::Z, ctrl);
            }
            5 => {
                check(
                    !painted && self.app.objects.len() == 2 && self.app.can_redo,
                    "undo must remove only the color",
                )?;
                eprintln!(
                    "after undo: idle={} brush_cleared={}",
                    matches!(self.app.gesture, Gesture::Idle),
                    self.app.paint_material.is_none()
                );
            }
            6..=8 => {
                check(self.app.tool == Tool::Line, "line tool lost")?;
                let b = self.app.objects[0].bounds.unwrap();
                self.pointer(
                    raw,
                    [b[0][0] + 2., b[0][1] + 4.2, b[1][2]],
                    match phase {
                        6 => None,
                        7 => Some(true),
                        _ => Some(false),
                    },
                )?;
            }
            9 => {
                check(
                    self.app.objects.len() == 2
                        && self.app.can_redo
                        && matches!(&self.app.gesture, Gesture::Line { points, .. } if points.len()==1),
                    "first click after undo connected to a stale anchor",
                )?;
                check(
                    self.app.paint_material.is_none(),
                    "brush still points at removed paint",
                )?;
                key(raw, Key::Z, ctrl);
            }
            10 => key(raw, Key::Y, ctrl),
            11 => {
                check(
                    painted && self.app.paint_material.is_none(),
                    "redo revived old brush",
                )?;
                self.app.set_tool(Tool::Paint);
                self.app.paint_material = Some(NAME.into());
                key(raw, Key::Z, ctrl);
            }
            12 => {
                check(
                    !painted && self.app.paint_material.is_none(),
                    "active brush survived undo",
                )?;
                self.app.replay_new_color(ctx, NAME, false);
            }
            13 => {
                check(
                    painted && self.app.paint_material.is_none(),
                    "same name rebound old brush",
                )?;
                key(raw, Key::Z, ctrl);
            }
            14 | 15 => key(raw, Key::Z, ctrl),
            _ => {
                check(
                    !painted && !self.app.dirty && self.app.objects.len() == 1,
                    "extra history",
                )?;
                self.stage = 21;
            }
        }
        self.material_phase += 1;
        self.skip = 2;
        Ok(false)
    }

    // Use the real tree-selection handler, keyboard shortcut and modal.
    // All three cancellations must leave the original creation as the
    // only undoable action, including a changed selection during a dialog.
    fn removal_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        use super::actions::Dialog;
        match self.removal_phase {
            0 => {
                check(
                    self.app.objects.is_empty() && !self.app.can_undo,
                    "expected an empty tab",
                )?;
                self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                    {"op":"box","name":"A","size":[1,1,1]},
                    {"op":"box","name":"B","as":"b","size":[1,1,1],"origin":[2,0,0]},
                    {"op":"edit_objects","targets":[{"ref":"b"}],"edit":{"op":"set_hidden","hidden":true}}
                ]}))?;
            }
            1 => {
                check(
                    self.app.objects.len() == 2 && self.app.objects[1].hidden,
                    "expected visible and hidden rows",
                )?;
                let a = self.app.objects[0].id.clone();
                let b = self.app.objects[1].id.clone();
                self.app.select_outliner_row(&a, Modifiers::NONE, false);
                self.app.select_outliner_row(&b, Modifiers::CTRL, true);
                check(
                    self.app.selected == [a] && self.app.hidden_selection == [b],
                    "mixed tree selection",
                )?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            2 => {
                check(
                    self.app.dialog.is_none() && self.app.error.take().is_some(),
                    "Delete silently reduced the selection",
                )?;
                let a = self.app.objects[0].id.clone();
                self.app.select_outliner_row(&a, Modifiers::NONE, false);
                key(raw, Key::Delete, Modifiers::NONE);
            }
            3 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "Delete must ask for confirmation",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            4 => {
                check(
                    self.app.dialog.is_none() && self.app.objects.len() == 2,
                    "Escape changed the model",
                )?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            5 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "missing confirmation after cancellation",
                )?;
                self.app.select([], Modifiers::NONE);
            }
            6 => {
                check(
                    self.app.dialog.is_none() && self.app.objects.len() == 2,
                    "changed selection reused confirmation",
                )?;
                self.app.run(ctx, super::Action::Undo);
            }
            _ => unreachable!(),
        }
        self.removal_phase += 1;
        self.skip = 2;
        Ok(())
    }

    // Use the same shortcuts, object selection, hit test and outliner
    // history as the window. The group must stay one selectable object.
    fn regroup_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let selected = |app: &Workbench, n: usize| {
            app.objects.len() == n
                && app.selected.len() == n
                && app
                    .objects
                    .iter()
                    .zip(&app.selected)
                    .all(|(o, id)| o.id == *id)
        };
        eprintln!(
            "regroup {} objects={} selected={}",
            self.regroup_phase,
            self.app.objects.len(),
            self.app.selected.len()
        );
        match self.regroup_phase {
            0 => {
                check(
                    self.app.objects.is_empty() && !self.app.can_undo,
                    "expected empty tab before grouping",
                )?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","steps":[
                        {"op":"box","name":"A","size":[1,1,1],"origin":[-1.5,-0.5,0]},
                        {"op":"box","name":"B","size":[1,1,1],"origin":[0.5,-0.5,0]}
                    ]}),
                )?;
            }
            1 => {
                let a = self.app.objects[0].id.clone();
                let b = self.app.objects[1].id.clone();
                self.app.select_outliner_row(&b, Modifiers::NONE, false);
                self.app.select_outliner_row(&a, Modifiers::CTRL, false);
                check(self.app.selected.len() == 2, "select both objects")?;
                if !self.checked_group_click {
                    self.checked_group_click = true;
                    self.pointer(raw, [1., 0., 0.5], Some(false))?;
                    key(raw, Key::G, ctrl);
                    self.skip = 2;
                    return Ok(());
                }
                check(
                    self.app.error.take().is_some() && self.app.objects.len() == 2,
                    "group shortcut acted on a stale selection in a pointer frame",
                )?;
                key(raw, Key::G, ctrl);
            }
            2 => {
                check(
                    selected(&self.app, 1) && self.app.outliner_groups.len() == 3,
                    "Ctrl+G should select the parent",
                )?;
                self.app.run(ctx, super::Action::SelectNone);
                self.app.run(ctx, super::Action::FitModel);
            }
            phase @ 3..=5 => {
                self.pointer(
                    raw,
                    [1., 0., 0.5],
                    [None, Some(true), Some(false)][(phase - 3) as usize],
                )?;
            }
            6 => {
                check(
                    selected(&self.app, 1),
                    "pick through member must hit its root",
                )?;
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            7 | 9 => {
                check(
                    selected(&self.app, 2) && self.app.objects[0].name == "A",
                    "expected lifted members in document order",
                )?;
                key(raw, Key::Z, ctrl);
            }
            8 => {
                check(
                    selected(&self.app, 1),
                    "undo ungroup must select its parent",
                )?;
                key(raw, Key::Y, ctrl);
            }
            10 => {
                check(selected(&self.app, 1), "repeated undo ungroup")?;
                key(raw, Key::Z, ctrl);
            }
            11 => {
                check(selected(&self.app, 2), "undo group must restore the pair")?;
                key(raw, Key::Z, ctrl);
            }
            _ => unreachable!(),
        }
        self.regroup_phase += 1;
        self.skip = 2;
        Ok(())
    }

    // The independent drawing suites all run before stage 1. Reset only
    // after the final checked input of each suite, never while waiting for
    // a document reply, graphics frame or file operation.
    fn finish_suite(&mut self, name: &str) {
        eprintln!("replay suite {name} passed in {:?}", self.suite_start.elapsed());
        self.suite_start = Instant::now();
    }

    fn drive(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<bool, String> {
        if self.suite_start.elapsed() > Duration::from_secs(90) {
            return Err("replay suite timed out".into());
        }
        if let Some(error) = &self.app.error
            && !(self.stage == 0
                && self.path_phase == 15
                && self.path_retry == 5
                && error.starts_with("折线端点"))
            && !(self.stage == 0 && self.room.expects_rejection() && error.starts_with("贴边分区"))
            && !(self.stage == 10 && self.offset_phase == 11 && error.starts_with("偏移后"))
            && !(self.stage == 119
                && self.checked_group_click
                && self.regroup_phase == 1
                && (error.contains("完成选择") || error.contains("Finish selecting")))
            && !(self.stage == 31 && self.material_phase == 3 && error.starts_with("conflict"))
            && !(self.stage == 119
                && self.removal_phase == 2
                && (error.contains("隐藏构件") || error.contains("hidden objects")))
        {
            return Err(error.clone());
        }
        if self.stage == 0 && self.path_phase == 44 && self.blocked.is_some() {
            check(self.app.busy, "missing in-flight line")?;
            if self.skip == 2 {
                check(
                    matches!(self.app.pending_gesture, Some(Gesture::Line { .. })),
                    "missing next line anchor",
                )?;
                raw.focused = false;
                raw.events.push(Event::WindowFocused(false));
                self.skip -= 1;
            } else {
                check(
                    self.app.pending_gesture.is_none() && matches!(self.app.gesture, Gesture::Idle),
                    "focus loss did not cancel pending anchors",
                )?;
                raw.events.push(Event::WindowFocused(true));
                self.blocked.take();
            }
            return Ok(false);
        }
        if self.stage == 89 && self.blocked.is_some() {
            if self.app.plugin_tool_active() {
                return Ok(false);
            }
            check(
                self.app.busy && self.app.replay_pending_tool().is_some(),
                "missing blocked confirmation",
            )?;
            if !self.app.tools_open {
                key(raw, Key::F3, Modifiers::NONE);
                return Ok(false);
            }
            let cancelled = self.app.replay_pending_tool() == Some(true);
            self.blocked.take();
            check(cancelled, "pending tool survived opening command search")?;
            key(raw, Key::Escape, Modifiers::NONE);
            self.checked_search = true;
            self.stage = 83;
            self.skip = 3;
            eprintln!("cancelled queued confirmation on F3");
            return Ok(false);
        }
        if self.app.busy || self.app.session.is_none() {
            return Ok(false);
        }
        if self.stage >= 120 {
            return self.selection_cycle(ctx);
        }
        if self.skip > 0 {
            self.skip -= 1;
            return Ok(false);
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |stage: u8| match stage {
            0 => None,
            1 => Some(true),
            _ => Some(false),
        };
        let n = self.stage;
        if n == 0 && self.rotation.pending() {
            self.rotation_cycle(ctx, raw)?;
            if !self.rotation.pending() {
                self.finish_suite("rotation");
            }
            return Ok(false);
        }
        if n == 0 && self.inset.pending() {
            self.inset_cycle(ctx, raw)?;
            if !self.inset.pending() {
                self.finish_suite("inset");
            }
            return Ok(false);
        }
        if n == 0 && self.window_phase < window::PHASES {
            self.window_cycle(ctx, raw)?;
            if self.window_phase == window::PHASES {
                self.finish_suite("window");
            }
            return Ok(false);
        }
        if n == 0 && self.room.pending() {
            self.room_cycle(ctx, raw)?;
            if !self.room.pending() {
                self.finish_suite("room");
            }
            return Ok(false);
        }
        if n == 0 && self.path_phase < 47 {
            self.path_cycle(raw)?;
            return Ok(false);
        }
        if n == 10 && self.cut_phase < 25 {
            self.cut_cycle(raw)?;
            return Ok(false);
        }
        if n == 10 && self.offset_phase < 42 {
            self.offset_cycle(raw)?;
            return Ok(false);
        }
        if n == 119 && self.removal_phase == 7 && self.regroup_phase < 12 {
            self.regroup_cycle(ctx, raw)?;
            return Ok(false);
        }
        if n == 119 && self.removal_phase < 7 {
            self.removal_cycle(ctx, raw)?;
            return Ok(false);
        }
        eprintln!(
            "replay {n} tool={:?} count={} selected={} dirty={} input={:?}",
            self.app.tool,
            self.app.objects.len(),
            self.app.selected.len(),
            self.app.dirty,
            self.app.value_text
        );
        match n {
            0 => {
                check(
                    self.app.objects.is_empty()
                        && self.app.document_path.as_ref() == Some(&self.path),
                    "not the private blank FM",
                )?;
                key(raw, Key::R, plain);
            }
            1..=3 => {
                check(self.app.tool == Tool::Rectangle, "rectangle shortcut")?;
                self.pointer(raw, [0.; 3], button(n - 1))?;
            }
            4 => {
                check(
                    matches!(self.app.gesture, Gesture::Drawing(..)),
                    "rectangle start",
                )?;
                self.pointer(raw, [0.8, 0.6, 0.], None)?;
            }
            5 => raw.events.push(Event::Text("8000mm × 6000mm".into())),
            6 | 15 => key(raw, Key::Enter, plain),
            7 => {
                self.bounds(0.)?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            8 => key(raw, Key::Space, plain),
            9 => key(raw, Key::Escape, plain),
            10 => {
                check(
                    self.app.selected.is_empty(),
                    "selection was not cleared before picking",
                )?;
                key(raw, Key::P, plain);
            }
            11..=13 => {
                check(self.app.tool == Tool::Extrude, "push/pull shortcut")?;
                let b = self.bounds(0.)?;
                self.pointer(
                    raw,
                    std::array::from_fn(|i| (b[0][i] + b[1][i]) * 0.5),
                    button(n - 11),
                )?;
            }
            14 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "face was not picked",
                )?;
                raw.events.push(Event::Text("+200mm".into()));
            }
            16 => {
                self.bounds(0.2)?;
                key(raw, Key::Z, ctrl);
            }
            17 => {
                self.bounds(0.)?;
                key(raw, Key::Y, ctrl);
            }
            18 => {
                self.bounds(0.2)?;
                key(raw, Key::Space, plain);
            }
            19 => key(raw, Key::S, ctrl),
            20 => {
                let b = self.bounds(0.2)?;
                check(!self.app.dirty, "save did not reach its history point")?;
                let data = std::fs::read(&self.path).map_err(|e| e.to_string())?;
                let file = Document::from_fm(&data).map_err(|e| e.message)?;
                let drawing = file
                    .drawing(&mut DrawingCache::default())
                    .map_err(|e| e.message)?;
                check(
                    drawing.items.len() == 1
                        && drawing.items[0].object.id == self.app.objects[0].id,
                    "reopened identity",
                )?;
                check(
                    drawing.items[0]
                        .bounds
                        .map(|v| v.map(|p| p.map(|x| x as f32)))
                        == Some(b),
                    "reopened bounds",
                )?;
                check(file.export_fm() == data, "FM round trip")?;
                key(raw, Key::F8, plain);
            }
            21 => key(raw, Key::L, plain),
            22..=30 => {
                check(self.app.tool == Tool::Line, "line shortcut")?;
                let b = self.app.objects[0].bounds.unwrap();
                let (x, y) = [(0.25, 0.25), (0.65, 0.25), (0.65, 0.7)][usize::from((n - 22) / 3)];
                self.pointer(
                    raw,
                    [b[0][0] + 8. * x, b[0][1] + 6. * y, b[1][2]],
                    button((n - 22) % 3),
                )?;
            }
            31 if self.material_phase < 17 => return self.material_cycle(ctx, raw),
            31 => {
                check(
                    self.app.objects.len() == 2
                        && matches!(&self.app.gesture,Gesture::Line { points, .. } if points.len()==3),
                    "three clicks must draw one connected path",
                )?;
                key(raw, Key::Z, ctrl);
            }
            32 => {
                check(
                    self.app.objects.len() == 2
                        && matches!(&self.app.gesture,Gesture::Line { points, .. } if points.len()==2),
                    "undo last segment",
                )?;
                key(raw, Key::Z, ctrl);
            }
            33 => key(raw, Key::Escape, plain),
            34 => {
                self.bounds(0.2)?;
                check(
                    !self.app.dirty && matches!(self.app.gesture, Gesture::Idle),
                    "return to saved solid",
                )?;
                let view = serde_json::from_value(json!({"views":{"layout":"single","columns":0.5,
                    "rows":[0.5,0.5],"panes":[null,
                    {"locked":true,"camera":{"target":[7.125000000012,4.0,3.],
                        "distance":8.000000002,"yaw":1.5,"pitch":0.625,
                        "fov_deg":48.0,"perspective":false}},null,null]}}))
                .map_err(|e| e.to_string())?;
                let path = self.path.with_file_name("pane.fm");
                let mut bytes = Vec::new();
                Document::default()
                    .write_fm_with_view(&mut bytes, &view)
                    .map_err(|e| e.to_string())?;
                std::fs::File::create_new(&path)
                    .and_then(|mut file| file.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                self.old_save = Some(self.app.begin_save(ctx).sequence);
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "pane.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            35 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path.with_file_name("pane.fm"))
                        && self.app.viewport.locked
                        && self.app.viewport.camera_pose().target == [7.125, 4., 3.],
                    "primary pane was not restored",
                )?;
                // Queue late replies from the previous project ahead of a
                // real second save. Neither may clear busy or retarget it.
                let expired = self.old_save.take().unwrap();
                use crate::api::Event as Reply;
                for stale in [
                    Reply::Downloaded(expired, Err("stale download".into()), None),
                    Reply::Saved(expired, Ok(Some(self.path.clone())), None),
                    Reply::SaveBackupWarning(expired, "stale backup".into()),
                ] {
                    self.app.client.0.send(stale).map_err(|e| e.to_string())?;
                }
                self.app.save(ctx, crate::api::SaveMode::Current);
            }
            36 => {
                let read = |name| -> Result<Value, String> {
                    serde_json::from_slice(
                        &std::fs::read(self.path.with_file_name(name))
                            .map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())
                };
                let saved = read("pane.fm")?;
                let before = read("pane.fm.bak")?;
                check(
                    self.app.document_path.as_ref() == Some(&self.path.with_file_name("pane.fm"))
                        && !self.app.dirty
                        && saved["scene"]["camera"].is_null()
                        && saved["scene"]["views"]["panes"][1]
                            == before["scene"]["views"]["panes"][1],
                    "a save rewrote a locked primary camera",
                )?;
                self.app.run(ctx, super::Action::New);
            }
            37 => {
                check(
                    self.app.objects.is_empty()
                        && self.app.document_path.is_none()
                        && !self.app.viewport.locked,
                    "new document retained the prior view or path",
                )?;
                let request = serde_json::from_value(json!({
                    "version":1,"action":"apply","unit":"m","steps":[
                        {"op":"rectangle","origin":[-2,-1,0],"size":[1.5,2],"name":"A"},
                        {"op":"rectangle","origin":[0.5,-1,0],"size":[1.5,2],"name":"B"}
                    ]
                }))
                .map_err(|e| e.to_string())?;
                self.app.submit_native(
                    ctx,
                    request,
                    crate::api::Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
            }
            38 => {
                check(
                    self.app.objects.len() == 2 && self.app.objects.iter().all(|o| o.can_extrude()),
                    "two independent profiles",
                )?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            39 => key(raw, Key::P, plain),
            40..=42 => self.pointer(raw, [-1.25, 0., 0.], button(n - 40))?,
            43 => {
                check(
                    matches!(&self.app.gesture, Gesture::Extrude { id, .. }
                    if *id == self.app.objects[0].id),
                    "select profile A",
                )?;
                key(raw, Key::I, ctrl | Modifiers::SHIFT);
            }
            44 => {
                check(
                    self.app.selected == [self.app.objects[1].id.clone()]
                        && matches!(&self.app.gesture, Gesture::Idle),
                    "invert must cancel the A gesture",
                )?;
                raw.events.push(Event::Text("+300mm".into()));
            }
            45 => key(raw, Key::Enter, plain),
            46 => {
                let [a, b] = self.app.objects.as_slice() else {
                    return Err("profile count".into());
                };
                check(
                    a.can_extrude()
                        && !b.can_extrude()
                        && b.bounds
                            .is_some_and(|p| (p[1][2] - p[0][2] - 0.3).abs() < 1e-5),
                    "only B should be extruded",
                )?;
                key(raw, Key::Z, ctrl);
            }
            47 => {
                check(
                    self.app.selected == [self.app.objects[1].id.clone()]
                        && self.app.objects.iter().all(|o| o.can_extrude()),
                    "B must remain selected after undo",
                )?;
                key(raw, Key::M, plain);
            }
            48..=50 => self.pointer(raw, [1.25, 0., 0.], button(n - 48))?,
            51 => {
                check(
                    matches!(self.app.gesture, Gesture::Move { .. }),
                    "choose move anchor",
                )?;
                raw.modifiers = ctrl;
            }
            52 => {
                check(self.app.alternate_mode, "tap Ctrl to duplicate")?;
                key(raw, Key::ArrowRight, plain);
            }
            53 => raw.events.push(Event::Text("500mm".into())),
            54 | 65 | 68 => key(raw, Key::Enter, plain),
            55 => {
                let [_, b, c] = self.app.objects.as_slice() else {
                    return Err("M must add one copy".into());
                };
                let bx = b.bounds.ok_or("missing B")?[0][0];
                let cx = c.bounds.ok_or("missing copy")?[0][0];
                check(
                    self.app.selected == [c.id.clone()]
                        && (bx - 0.5).abs() < 1e-5
                        && ((bx - cx).abs() - 0.5).abs() < 1e-5,
                    "move copy did not preserve the original or select the new ID",
                )?;
                key(raw, Key::Q, plain);
            }
            56..=58 => self.pointer(raw, [0., 0., 0.], button(n - 56))?,
            59..=61 => self.pointer(raw, [1.25, 0., 0.], button(n - 59))?,
            62 => {
                check(
                    matches!(&self.app.gesture, Gesture::Rotate { arm: Some(_), .. }),
                    "choose rotation reference",
                )?;
                if !self.app.alternate_mode {
                    raw.modifiers = ctrl;
                }
            }
            63 => check(self.app.alternate_mode, "rotate copy is armed")?,
            64 => raw.events.push(Event::Text("90°".into())),
            66 => {
                let [_, _, c, d] = self.app.objects.as_slice() else {
                    return Err("Q must add one copy".into());
                };
                let width = |o: &crate::api::Object| o.bounds.map(|p| p[1][0] - p[0][0]);
                check(
                    self.app.selected == [d.id.clone()]
                        && width(c) == Some(1.5)
                        && width(d) == Some(2.),
                    "rotate selected copy or original width",
                )?;
                key(raw, Key::P, plain);
            }
            67 => raw.events.push(Event::Text("+400mm".into())),
            69 => {
                check(
                    self.app.objects[0..3].iter().all(|o| o.can_extrude())
                        && !self.app.objects[3].can_extrude(),
                    "continued modeling must edit the rotated copy",
                )?;
                key(raw, Key::Z, ctrl);
            }
            70 => {
                check(
                    self.app.objects.len() == 4 && self.app.objects.iter().all(|o| o.can_extrude()),
                    "undo copy's extrusion",
                )?;
                key(raw, Key::Z, ctrl);
            }
            71 => {
                check(self.app.objects.len() == 3, "undo rotate in one step")?;
                key(raw, Key::Y, ctrl);
            }
            72 => {
                check(self.app.objects.len() == 4, "redo rotate in one step")?;
                key(raw, Key::Z, ctrl);
            }
            73 => key(raw, Key::Z, ctrl),
            74 => {
                check(self.app.objects.len() == 2, "undo move in one step")?;
                key(raw, Key::Z, ctrl);
            }
            75 => {
                check(
                    !self.app.dirty && self.app.objects.is_empty(),
                    "return to the blank document",
                )?;
                if std::env::var("FORMO_QA_NATIVE_PLUGINS").as_deref() != Ok("1") {
                    return Ok(true);
                }
                let path = self.path.with_file_name("wall.fm");
                let bytes = Document::default().export_fm();
                std::fs::File::create_new(&path)
                    .and_then(|mut file| file.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "wall.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            76 => {
                check(
                    !self.app.can_undo
                        && self.app.document_path.as_ref()
                            == Some(&self.path.with_file_name("wall.fm")),
                    "wrong plugin test document",
                )?;
                self.app.replay_recipe(ctx, json!({"plugin":"list"}))?;
            }
            77 | 83 => {
                if n == 77 {
                    let info = self.app.replay_console_result()?;
                    let cmds = info["tools"].as_array().ok_or("missing plugin list")?;
                    for name in [
                        "formo.tools.wall",
                        "formo.solid.inspect",
                        "formo.inspect.totals",
                    ] {
                        check(cmds.iter().any(|cmd| cmd["name"] == name), name)?;
                    }
                }
                check(
                    !self.app.plugin_tool_active() && !self.app.dirty && !self.app.can_undo,
                    "preview or cancel published an edit",
                )?;
                self.app.replay_recipe(
                    ctx,
                    json!({"tool":"formo.tools.wall","options":{"name":"SDK Wall"}}),
                )?;
                check(self.app.plugin_tool_active(), "tool activation rejected")?;
            }
            78..=80 | 84..=86 => {
                check(self.app.plugin_tool_active(), "lost tool")?;
                if self.app.replay_plugin_feedback().is_none() {
                    return Ok(false);
                }
                self.pointer(raw, [0.; 3], button((n - 78) % 6))?;
            }
            81 | 87 => {
                self.pointer(raw, [0.9, 0.4, 0.], None)?;
                key(raw, Key::X, plain);
                raw.events.push(Event::Text("3750mm".into()));
            }
            82 | 88 => {
                check(
                    self.app.plugin_tool_active()
                        && !self.app.dirty
                        && !self.app.can_undo
                        && self.app.objects.is_empty(),
                    "wall preview must stay transient",
                )?;
                let feedback = self.app.replay_plugin_feedback().ok_or("missing preview")?;
                let Some([a, b]) = feedback.segments.first() else {
                    return Ok(false);
                };
                if ((b[0] - a[0]) - 3.75).abs() > 1e-5 || (b[1] - a[1]).abs() > 1e-5 {
                    return Ok(false);
                }
                check(feedback.segments.len() == 12, "expected twelve wall edges")?;
                if n == 88 && !self.checked_search {
                    self.hold_project()?;
                }
                key(raw, if n == 82 { Key::Escape } else { Key::Enter }, plain);
            }
            89 => {
                if self.app.plugin_tool_active() {
                    return Ok(false);
                }
                check(
                    self.app.dirty && self.app.can_undo && self.app.objects.len() == 1,
                    "missing confirmed wall",
                )?;
                let made = self.app.replay_console_result()?;
                check(
                    made["events"][0]["source"]
                        == json!({"entry":"workbench","plugin_command":"formo.tools.wall"}),
                    "untrusted command origin",
                )?;
                let wall = &self.app.objects[0];
                let [a, b] = wall.bounds.ok_or("missing wall bounds")?;
                for (i, size) in [3.75, 0.2, 3.].into_iter().enumerate() {
                    check(((b[i] - a[i]) - size).abs() < 1e-5, "typed wall dimensions")?;
                }
                check(
                    made["events"][0]["changes"]["created"] == json!([wall.id]),
                    "wall reference",
                )?;
                key(raw, Key::Z, ctrl);
            }
            90 => {
                check(
                    self.app.objects.is_empty()
                        && !self.app.can_undo
                        && self.app.can_redo
                        && !self.app.dirty,
                    "one wall undo",
                )?;
                key(raw, Key::Y, ctrl);
            }
            91 => {
                check(self.app.objects.len() == 1 && self.app.dirty, "wall redo")?;
                key(raw, Key::S, ctrl);
            }
            92 => {
                check(!self.app.dirty, "save plugin edit")?;
                let path = self.path.with_file_name("wall.fm");
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
                check(doc.export_fm() == bytes, "plugin FM does not round trip")?;
                // Opening a path in an inactive tab reactivates its history.
                // Close the saved tab to exercise a real FM import.
                self.app.run(ctx, super::Action::CloseProject);
            }
            93 => {
                let path = self.path.with_file_name("wall.fm");
                check(
                    self.app.document_path.as_ref() != Some(&path),
                    "wall tab still active",
                )?;
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "wall.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            94 => {
                let made = self.app.replay_console_result()?;
                let id = &made["events"][0]["changes"]["created"][0];
                check(
                    self.app.modeling.document_id() != made["document_id"].as_str(),
                    "old session reused",
                )?;
                check(
                    !self.app.can_undo
                        && self.app.objects.len() == 1
                        && *id == self.app.objects[0].id,
                    "restored plugin wall and empty history",
                )?;
                self.app.replay_recipe(ctx,json!({"plugin":"formo.solid.inspect","action":"query","arguments":{"targets":[{"id":id}]}}))?;
            }
            95 => {
                let result = self.app.replay_console_result()?;
                let data = &result["plugin"]["data"];
                check(
                    data["instances"][0]["id"] == self.app.objects[0].id
                        && data["definitions"][0]["boundary"] == json!([])
                        && data["definitions"][0]["loose"] == json!([]),
                    "reopened wall is not closed",
                )?;
                self.app.replay_recipe(ctx,json!({"plugin":"formo.inspect.totals","action":"query","arguments":{"targets":[{"id":self.app.objects[0].id}]}}))?;
            }
            96 => {
                let result = self.app.replay_console_result()?;
                let volume = result["results"][0]["volume_m3"]
                    .as_f64()
                    .ok_or("wall volume")?;
                check(
                    (volume - 2.25).abs() < 1e-5 && !self.app.can_undo && !self.app.dirty,
                    "quantity or history changed",
                )?;
                self.app.run(ctx, super::Action::New);
            }
            97 => {
                check(
                    self.app.objects.is_empty(),
                    "gesture test needs a blank tab",
                )?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","steps":[
                        {"op":"rectangle","origin":[-0.5,-0.5,0],"size":[1,1]}
                    ]}),
                )?;
            }
            98 => {
                check(
                    self.app.can_undo && self.app.objects.len() == 1,
                    "missing recipe profile",
                )?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            99 => key(raw, Key::P, plain),
            100..=102 | 109..=111 => self.pointer(
                raw,
                [0.; 3],
                button(if n < 109 { n - 100 } else { n - 109 }),
            )?,
            103 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "start extrusion before recipe",
                )?;
                raw.events.push(Event::Text("+700mm".into()));
            }
            104 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"query","steps":[{"op":"list","limit":1}]}),
            )?,
            105 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. })
                        && !self.app.value_text.is_empty(),
                    "a read must not discard a gesture",
                )?;
                self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                    {"op":"rotate","target":{"id":self.app.objects[0].id},"pivot":[0,0,0],"axis":"x","degrees":90}
                ]}))?;
            }
            106 | 114 => {
                check(
                    self.app.replay_console_result()?["ok"] == true,
                    "intervening recipe failed",
                )?;
                check(
                    matches!(self.app.gesture, Gesture::Idle)
                        && self.app.tool == Tool::Select
                        && self.app.value_text.is_empty()
                        && self.app.viewport.axis_lock.is_none()
                        && self.app.pending_gesture.is_none(),
                    "old gesture survived a recipe commit",
                )?;
                key(raw, Key::Enter, plain);
            }
            107 | 115 | 117 | 118 => key(raw, Key::Z, ctrl),
            108 => {
                check(
                    self.app.objects[0].can_extrude()
                        && self.app.objects[0]
                            .bounds
                            .is_some_and(|b| b[0][2] == 0. && b[1][2] == 0.),
                    "one undo must restore horizontal profile",
                )?;
                self.app.run(ctx, super::Action::SelectAll);
                key(raw, Key::M, plain);
            }
            112 => {
                check(
                    matches!(self.app.gesture, Gesture::Move { .. }),
                    "start move before recipe",
                )?;
                key(raw, Key::ArrowRight, plain);
            }
            113 => {
                check(self.app.viewport.axis_lock.is_some(), "lock move axis")?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","steps":[
                        {"op":"translate","target":{"id":self.app.objects[0].id},"delta":[1,0,0]}
                    ]}),
                )?;
            }
            116 => {
                check(
                    self.app.objects[0].bounds.is_some_and(|b| b[0][0] == -0.5),
                    "one undo must restore placement",
                )?;
                key(raw, Key::Y, ctrl);
            }
            _ => {
                check(
                    !self.app.can_undo && !self.app.dirty && self.app.objects.is_empty(),
                    "gesture left an extra edit",
                )?;
                if std::env::var("FORMO_QA_SELECTED").as_deref() != Ok("1") {
                    return Ok(true);
                }
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"unit":"mm","action":"apply","steps":[
                        {"op":"box","size":[400,600,2800],"as":"column"},
                        {"op":"make_component","target":{"ref":"column"}}
                    ]}),
                )?;
            }
        }
        self.stage += 1;
        self.skip = 2;
        Ok(false)
    }
}

impl App for Replay {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
        if self.app.closing {
            return;
        }
        raw.events
            .retain(|event| matches!(event, Event::Screenshot { .. }));
        raw.dropped_files.clear();
        raw.hovered_files.clear();
        raw.focused = true;
        raw.modifiers = Modifiers::NONE;
        let outcome = match self.drive(ctx, raw) {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(error) => Err(format!("stage {}: {error}", self.stage)),
        };
        let _ = self.done.send(outcome);
        self.app.finish_close(ctx);
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.app.update(ctx, frame);
        ctx.request_repaint();
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Windows can report the same temporary directory through an 8.3
    // current path and long-form environment variables.
    let cwd = std::env::current_dir()?;
    let dir = cwd.canonicalize()?;
    let location = |key| std::env::var_os(key).and_then(|v| PathBuf::from(v).canonicalize().ok());
    let data = dir.join("testdata");
    if location("FORMO_WORKBENCH_DATA_DIR").as_ref() != Some(&data)
        || location("FORMO_QA_SCREENSHOTS").as_ref() != Some(&dir)
        || std::fs::read_dir(data)?.next().is_some()
    {
        return Err(
            Error::other("Use a fresh isolated testdata directory and QA capture folder.").into(),
        );
    }
    let path = cwd.join("replay.fm");
    std::fs::File::create_new(&path)?.write_all(&Document::default().export_fm())?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1500., 880.])
            .with_decorations(!cfg!(windows)),
        depth_buffer: 24,
        ..Default::default()
    };
    #[cfg(windows)]
    let options = crate::with_windows_graphics(options)?;
    let (tx, rx) = mpsc::channel();
    eframe::run_native(
        "FORMO · Desktop replay",
        options,
        Box::new(move |cc| {
            let app = Workbench::standalone(cc, Some(path.clone()))?;
            Ok(Box::new(Replay {
                app,
                path,
                done: tx,
                suite_start: Instant::now(),
                old_save: None,
                selection_edit: None,
                blocked: None,
                checked_search: false,
                material_phase: 0,
                offset_phase: 0,
                cut_phase: 0,
                window_phase: 0,
                room: room::Room::default(),
                inset: inset::Inset::default(),
                rotation: rotation::Rotation::default(),
                window_id: None,
                path_phase: 0,
                path_retry: 0,
                path_id: None,
                path_pixels: None,
                removal_phase: 0,
                regroup_phase: 0,
                checked_group_click: false,
                stage: 0,
                skip: 6,
            }))
        }),
    )?;
    rx.try_recv().map_err(Error::other)?.map_err(Error::other)?;
    if std::env::var("FORMO_QA_NATIVE_PLUGINS").as_deref() == Ok("1") {
        println!(
            "PASS WASM tools, cancel, quantities, inspection, reopen, stale gesture invalidation"
        );
    }
    println!(
        "PASS rectangle, face pick, extrusion, history, FM reopen, line continuation, close, regional pull, cancel, pane camera, late saves, selection inversion, move and rotate copies, free window opening and rim edits, connected offset walls with an adjacent floor-level passage"
    );
    Ok(())
}
