// SPDX-License-Identifier: GPL-3.0-or-later
//! Start with nothing but a blank FM and drive the native R, P and M tools.
//! The owner is inspected only for validation, never used to make the edits.
use super::super::Action;
use super::*;

const NAME: &str = "window.fm";
pub(super) const PHASES: u8 = 153;

impl Replay {
    fn check_block(&self, counts: [usize; 3], width: Option<f64>) -> Result<(), String> {
        let mut expected = Vec::new();
        if let Some(w) = width {
            expected.push([1.4, 0., w]);
            if counts[2] != 7 {
                expected.push([1.4, 0.2, w]);
            }
        }
        self.check_rims(counts, &expected).map(|_| ())
    }

    fn check_pair(&self, left: f64, right: f64, pending: bool) -> Result<(), String> {
        let mut expected = vec![[0.2, 0., left], [1.4, 0., right], [1.4, 0.2, right]];
        if !pending {
            expected.insert(1, [0.2, 0.2, left]);
        }
        self.check_rims(if pending { [20, 28, 11] } else { [24, 36, 14] }, &expected)
            .map(|_| ())
    }

    fn check_niche(&self, remaining: f64) -> Result<(), String> {
        let pending = self.check_rims(
            [24, 36, 15],
            &[[0.2, 0., 0.8], [1.4, 0., 1.4], [1.4, 0.2, 1.4]],
        )?;
        let face = pending.ok_or("missing uncut panel")?;
        let depth = self
            .app
            .native
            .as_ref()
            .unwrap()
            .pull_probe(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                self.window_id.as_ref().unwrap(),
                face,
            )
            .and_then(|probe| probe.stop);
        check(
            depth.is_some_and(|s| !s.through_only && (s.depth_m - remaining).abs() < 0.00005),
            &format!("remaining depth {depth:?}, expected {remaining}"),
        )
    }

    fn check_rims(
        &self,
        counts: [usize; 3],
        expected: &[[f64; 3]],
    ) -> Result<Option<usize>, String> {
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
            return Err(format!("{} window objects", drawing.items.len()));
        };
        check(
            Some(&one.object.id) == self.window_id.as_ref(),
            "opening replaced the original object",
        )?;
        let mesh = &drawing.definitions[one.definition.unwrap()];
        let shape = [mesh.points().len(), mesh.edges().len(), mesh.face_count()];
        check(
            shape == counts,
            &format!("expected {counts:?}, got {shape:?}"),
        )?;
        // Check each corner on each skin in world space. Neither the order
        // of the holes nor the winding is an opening identifier.
        let mut remaining = expected.to_vec();
        for f in 0..mesh.face_count() {
            for hole in mesh.face_loops(f).skip(1) {
                let actual = hole
                    .iter()
                    .map(|&i| one.world.transform_point(mesh.points()[i]))
                    .collect::<Vec<_>>();
                let Some(index) = remaining.iter().position(|&[x, y, w]| {
                    actual.len() == 4
                        && [[x, 0.9], [x + w, 0.9], [x, 2.4], [x + w, 2.4]]
                            .iter()
                            .all(|&[a, c]| {
                                actual.iter().any(|&[px, py, pz]| {
                                    (px - a).abs() < 0.00005
                                        && (py - y).abs() < 0.00005
                                        && (pz - c).abs() < 0.00005
                                })
                            })
                }) else {
                    return Err(format!("unexpected rim {actual:?}, expected {remaining:?}"));
                };
                remaining.swap_remove(index);
            }
        }
        check(remaining.is_empty(), "missing face opening")?;
        check(doc.export_fm() == bytes, "window FM round trip")?;
        Ok(mesh.opening().and_then(|o| o.panel.map(|p| p.face)))
    }
    pub(super) fn window_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        let n = self.window_phase;
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let click = |step: u8| [None, Some(true), Some(false)][step as usize];
        let name = match n {
            0..=63 => NAME,
            64..=112 => "windows.fm",
            _ => "niche.fm",
        };
        let path = self.path.with_file_name(name);
        let block = [8, 12, 6];
        let partition = [12, 16, 7];
        let open = [16, 24, 10];
        let anchor = [1.4, 0., 0.9];
        let end = [2.6, 0., 2.4];
        let inside = [2., 0., 1.55];
        let edge = [2.6, 0., 1.65];
        let enlarged = [2.9, 0., 1.65];
        if (5..=8).contains(&n) {
            self.check_drawing_frame(raw, [0.8, 0.1, 0.])?;
        }
        // Keep P active after the first extrusion. Pick the top, then
        // the right side, before cutting the same wall in later phases.
        if n == 16 && self.repeat_phase < 12 {
            let step = self.repeat_phase;
            let top = step < 6;
            let target = if top { [2., 0.1, 1.] } else { [3.5, 0.1, 1.5] };
            match step % 6 {
                k @ 0..=2 => self.pointer(raw, target, click(k))?,
                3 => {
                    let axis = if top { [0., 0., 1.] } else { [1., 0., 0.] };
                    let Gesture::Extrude {
                        anchor, region, id, ..
                    } = &self.app.gesture
                    else {
                        return Err(format!(
                            "missed repeat P at {target:?}, tool {:?}",
                            self.app.tool
                        ));
                    };
                    check(
                        region.is_some()
                            && anchor.normal == axis
                            && Some(id) == self.window_id.as_ref(),
                        &format!(
                            "repeat P at {target:?} picked {region:?} along {:?}",
                            anchor.normal
                        ),
                    )?;
                    raw.events
                        .push(Event::Text(if top { "+2000mm" } else { "+500mm" }.into()));
                }
                4 => key(raw, Key::Enter, plain),
                _ => key(raw, Key::Z, Modifiers::SHIFT),
            }
            self.repeat_phase += 1;
            self.skip = 2;
            return Ok(());
        }
        eprintln!(
            "window {n} tool={:?} selected={} input={:?} revision={:?}",
            self.app.tool,
            self.app.selected.len(),
            self.app.value_text,
            self.app.modeling.revision()
        );
        match n {
            0 | 51 | 64 | 100 | 113 | 132 => {
                if n == 0 {
                    std::fs::File::create_new(&path)
                        .and_then(|mut file| file.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                if n == 64 || n == 113 {
                    check(
                        self.app.document_path.as_ref() == Some(&self.path)
                            && self.app.objects.is_empty(),
                        "single window tab still active",
                    )?;
                    let bytes =
                        std::fs::read(self.path.with_file_name(NAME)).map_err(|e| e.to_string())?;
                    std::fs::File::create_new(&path)
                        .and_then(|mut file| file.write_all(&bytes))
                        .map_err(|e| e.to_string())?;
                }
                check(
                    self.app.document_path.as_ref() != Some(&path),
                    "old window tab still active",
                )?;
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: name.into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => {
                check(
                    !self.app.dirty
                        && self.app.objects.is_empty()
                        && self.app.document_path.as_ref() == Some(&path),
                    "need blank window file",
                )?;
                key(raw, Key::R, plain);
            }
            2..=4 => self.pointer(raw, [0.; 3], click(n - 2))?,
            5 => self.pointer(raw, [0.8, 0.1, 0.], None)?,
            6 => raw.events.push(Event::Text("3500mm × 200mm".into())),
            7 | 14 | 59 | 84 | 95 | 107 | 127 | 139 => key(raw, Key::Enter, plain),
            8 => {
                self.drawing_pixels = None;
                self.window_id = self.app.selected.first().cloned();
                self.check_block([4, 4, 1], None)?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            9 => key(raw, Key::P, plain),
            10..=12 => self.pointer(raw, [2., 0.1, 0.], click(n - 10))?,
            13 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "missing initial P",
                )?;
                raw.events.push(Event::Text("+1000mm".into()));
            }
            15 => {
                self.check_block(block, None)?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            16 | 21 => {
                self.check_block(block, None)?;
                check(
                    self.app.objects[0].bounds == Some([[0.; 3], [4., 0.2, 3.]]),
                    "repeat pulls changed the wrong bounds",
                )?;
                key(raw, Key::R, plain);
            }
            17..=19 | 22..=24 => self.pointer(raw, anchor, click((n - 17) % 5))?,
            20 => {
                check(
                    matches!(self.app.gesture, Gesture::Drawing(_, Some(_))),
                    "missing rectangle face binding",
                )?;
                key(raw, Key::Escape, plain);
            }
            25..=27 => {
                check(
                    matches!(self.app.gesture, Gesture::Drawing(_, Some(_))),
                    "lost rectangle face binding",
                )?;
                self.pointer(raw, end, click(n - 25))?;
                if n == 27 {
                    self.pointer(raw, inside, None)?;
                }
            }
            28 => {
                self.check_block(partition, Some(1.2))?;
                key(raw, Key::Z, ctrl);
            }
            29 => {
                self.check_block(block, None)?;
                key(raw, Key::Y, ctrl);
            }
            30 => {
                self.check_block(partition, Some(1.2))?;
                key(raw, Key::P, plain);
            }
            31..=33 => self.pointer(raw, inside, click(n - 31))?,
            34..=36 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(6),
                            ..
                        }
                    ),
                    "missed actual inner panel",
                )?;
                self.pointer(raw, [2., 0.2, 1.55], click(n - 34))?;
                if n == 36 {
                    self.pointer(raw, inside, None)?;
                }
            }
            37 => {
                self.check_block(open, Some(1.2))?;
                key(raw, Key::Z, ctrl);
            }
            38 => {
                self.check_block(partition, Some(1.2))?;
                key(raw, Key::Y, ctrl);
            }
            39 | 44 => {
                self.check_block(open, Some(1.2))?;
                key(raw, Key::M, plain);
            }
            40..=42 => self.pointer(raw, edge, click(n - 40))?,
            43 => {
                check(
                    matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                    "expected rim move",
                )?;
                key(raw, Key::Escape, plain);
            }
            45 => self.pointer(raw, edge, None)?,
            46 => {
                // Fast drag and a later pointer sample arrive in one frame.
                self.pointer(raw, edge, Some(true))?;
                self.pointer(raw, enlarged, None)?;
                self.pointer(raw, enlarged, Some(false))?;
                self.pointer(raw, inside, None)?;
            }
            47 => {
                self.check_block(open, Some(1.5))?;
                key(raw, Key::Z, ctrl);
            }
            48 => {
                self.check_block(open, Some(1.2))?;
                key(raw, Key::Y, ctrl);
            }
            49 => {
                self.check_block(open, Some(1.5))?;
                key(raw, Key::S, ctrl);
            }
            50 | 63 | 99 | 111 | 131 | 151 => {
                check(!self.app.dirty, "window was not saved")?;
                self.app.run(ctx, Action::CloseProject);
            }
            52 => {
                check(
                    !self.app.can_undo && self.app.document_path.as_ref() == Some(&path),
                    "window history survived reopen",
                )?;
                self.check_block(open, Some(1.5))?;
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            53 => key(raw, Key::M, plain),
            54..=56 => self.pointer(raw, enlarged, click(n - 54))?,
            57 => {
                check(
                    matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                    "no rim after FM reopen",
                )?;
                self.pointer(raw, edge, None)?;
            }
            58 => raw.events.push(Event::Text("-100mm".into())),
            60 => {
                self.check_block(open, Some(1.4))?;
                key(raw, Key::Z, ctrl);
            }
            61 => {
                self.check_block(open, Some(1.5))?;
                check(!self.app.dirty, "did not restore saved state")?;
                key(raw, Key::Y, ctrl);
            }
            62 => {
                self.check_block(open, Some(1.4))?;
                key(raw, Key::S, ctrl);
            }
            65 | 101 | 114 | 133 => {
                check(
                    !self.app.dirty
                        && !self.app.can_undo
                        && self.app.document_path.as_ref() == Some(&path),
                    "unexpected two-window file state",
                )?;
                if n == 65 || n == 114 {
                    self.check_block(open, Some(1.4))?;
                } else if n == 133 {
                    self.check_niche(0.12)?;
                } else {
                    self.check_pair(0.9, 1.4, false)?;
                }
                key(raw, Key::Z, Modifiers::SHIFT);
            }
            66 | 115 => key(raw, Key::R, plain),
            67..=69 | 116..=118 => {
                let start = if n <= 69 { 67 } else { 116 };
                self.pointer(raw, [0.2, 0., 0.9], click(n - start))?;
            }
            70..=72 | 119..=121 => {
                check(
                    matches!(self.app.gesture, Gesture::Drawing(_, Some(_))),
                    "lost second R",
                )?;
                let start = if n <= 72 { 70 } else { 119 };
                self.pointer(raw, [1., 0., 2.4], click(n - start))?;
            }
            73 => {
                self.check_pair(0.8, 1.4, true)?;
                key(raw, Key::M, plain);
            }
            74..=76 => self.pointer(raw, [2.8, 0., 1.65], click(n - 74))?,
            77 => {
                check(
                    matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                    "first rim disabled by second panel",
                )?;
                key(raw, Key::Escape, plain);
            }
            78 | 122 => {
                self.check_pair(0.8, 1.4, true)?;
                key(raw, Key::P, plain);
            }
            79..=81 => self.pointer(raw, [0.6, 0., 1.65], click(n - 79))?,
            82 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(10),
                            ..
                        }
                    ),
                    "missed second panel",
                )?;
                self.pointer(raw, [0.6, 0.1, 1.65], None)?;
            }
            83 => raw.events.push(Event::Text("-200mm".into())),
            85 => {
                self.check_pair(0.8, 1.4, false)?;
                key(raw, Key::Z, ctrl);
            }
            86 => {
                self.check_pair(0.8, 1.4, true)?;
                key(raw, Key::Y, ctrl);
            }
            87 | 102 => {
                self.check_pair(if n == 87 { 0.8 } else { 0.9 }, 1.4, false)?;
                key(raw, Key::M, plain);
            }
            88..=90 => self.pointer(raw, [1., 0., 1.65], click(n - 88))?,
            91 => {
                check(
                    matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                    "missing second rim",
                )?;
                self.pointer(raw, [1.2, 0., 1.65], None)?;
            }
            92 | 93 => self.check_pair(0.8, 1.4, false)?,
            94 => raw.events.push(Event::Text("100mm".into())),
            96 | 108 => {
                self.check_pair(0.9, if n == 96 { 1.4 } else { 1.2 }, false)?;
                key(raw, Key::Z, ctrl);
            }
            97 | 109 => {
                self.check_pair(if n == 97 { 0.8 } else { 0.9 }, 1.4, false)?;
                if n == 109 {
                    check(!self.app.dirty, "pair undo did not restore saved state")?;
                }
                key(raw, Key::Y, ctrl);
            }
            98 | 110 => {
                self.check_pair(0.9, if n == 98 { 1.4 } else { 1.2 }, false)?;
                key(raw, Key::S, ctrl);
            }
            103..=105 => self.pointer(raw, [2.8, 0., 1.65], click(n - 103))?,
            106 => {
                check(
                    matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                    "missing first rim after pair reopen",
                )?;
                raw.events.push(Event::Text("-200mm".into()));
            }
            123..=125 => self.pointer(raw, [0.6, 0., 1.65], click(n - 123))?,
            126 | 138 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(10),
                            ..
                        }
                    ),
                    "missed panel before changing depth",
                )?;
                raw.events
                    .push(Event::Text(if n == 126 { "-80mm" } else { "+20mm" }.into()));
            }
            128 => {
                self.check_niche(0.12)?;
                key(raw, Key::Z, ctrl);
            }
            129 => {
                self.check_pair(0.8, 1.4, true)?;
                key(raw, Key::Y, ctrl);
            }
            130 => {
                self.check_niche(0.12)?;
                key(raw, Key::S, ctrl);
            }
            134 => key(raw, Key::P, plain),
            135..=137 => self.pointer(raw, [0.6, 0.08, 1.65], click(n - 135))?,
            140 => {
                self.check_niche(0.14)?;
                key(raw, Key::P, plain);
            }
            141..=143 => self.pointer(raw, [0.6, 0.06, 1.65], click(n - 141))?,
            144 => check(
                matches!(
                    self.app.gesture,
                    Gesture::Extrude {
                        region: Some(10),
                        ..
                    }
                ),
                "missed inset cap after reopening",
            )?,
            145..=147 => self.pointer(raw, [0.6, 0.2, 1.65], click(n - 145))?,
            148 | 150 => {
                self.check_pair(0.8, 1.4, false)?;
                key(raw, if n == 148 { Key::Z } else { Key::S }, ctrl);
            }
            149 => {
                self.check_niche(0.14)?;
                key(raw, Key::Y, ctrl);
            }
            112 | 152 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "did not return to starting tab",
            )?,
            _ => unreachable!(),
        }
        self.window_phase += 1;
        self.skip = 2;
        Ok(())
    }
}
