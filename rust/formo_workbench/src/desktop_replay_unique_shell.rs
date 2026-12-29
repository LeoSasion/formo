// SPDX-License-Identifier: GPL-3.0-or-later
//! Pick a Qt component through its visible leaf and verify sharing across edits.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;
use std::{fs::File, io::Write, path::Path};

const ROOTS: [&str; 2] = [
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "cccccccccccccccccccccccccccccccc",
];
const LEAVES: [&str; 2] = [
    "dddddddddddddddddddddddddddddddd",
    "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
];

const LOOSE: &str = "ffffffffffffffffffffffffffffffff";

fn fixture(path: &Path, wrap: bool) -> Result<(), String> {
    let pose = |x: f64, z: f64| json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, 0., z, 1]);
    let groups = [0usize, 1].map(|i| {
        let name = ["Panel", "Peer"][i];
        json!({
            "uid":ROOTS[i],"name":name,"component":true,
            "layer":"Roof","proto":0,"xform":pose(6. * i as f64, 0.),
            "children":[{
                "uid":LEAVES[i],"name":"Sheet","component":true,"proto":1,"xform":pose(0., 2.)
            }]
        })
    });
    let rectangle = |x: f64, y: f64| {
        let corners = [[0., 0., 0.], [x, 0., 0.], [x, y, 0.], [0., y, 0.]];
        let edges = [0usize, 1, 2, 3].map(|i| json!({"a":corners[i],"b":corners[(i+1)%4]}));
        json!({"edges":edges,"faces":[{"vertices":corners}]})
    };
    let mut file = json!({
        "igz_format":1,"app_version":"0.6.3.2","layout":"plain-json",
        "scene":{
            "edges":[],"faces":[],"ifc_namespace":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "groups":groups,"layers":[{"name":"Layer 0"},{"name":"Roof"}],
            "protos":[{"edges":[],"faces":[]},rectangle(4.,3.)],
            "dimension_style":{"decimals":2,"units":"m","font_size":9,"color":[45,55,75],
                "norma":"iso","base_step_mm":8.0,"ends":"arrow","show_unit":true}
        }
    });
    if wrap {
        let scene = &mut file["scene"];
        scene["groups"].as_array_mut().unwrap().push(json!({
            "uid":LOOSE,"name":"Loose","component":false,"proto":2,"xform":pose(4.5,2.)
        }));
        scene["protos"]
            .as_array_mut()
            .unwrap()
            .push(rectangle(1., 1.));
    }
    File::create_new(path)
        .and_then(|mut f| f.write_all(file.to_string().as_bytes()))
        .map_err(|e| e.to_string())
}

impl Replay {
    pub(super) fn unique_shell_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        self.shell_cycle(ctx, raw, n, "unique-shell")
    }

    pub(super) fn release_shell_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        self.shell_cycle(ctx, raw, n, "release-shell")
    }

    pub(super) fn release_copy_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        self.shell_cycle(ctx, raw, n, "release-copy")
    }

    pub(super) fn wrap_shell_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        const FILE: &str = "wrap-shell.fm";
        if n <= 15 {
            return self.shell_cycle(ctx, raw, n, "wrap-shell");
        }
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let remember = |k: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(k), value));
        let recall = |k: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(k)))
                .ok_or_else(|| format!("missing {k} at {n}"))
        };
        let shot = match n {
            23 => Some("mixed"),
            24 => Some("wrapped"),
            25 => Some("undo"),
            35 => Some("reopened"),
            36 => Some("released"),
            43 => Some("local"),
            46 => Some("local-undo"),
            47 => Some("linked"),
            49 => Some("restored"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let path = self.path.with_file_name(format!("wrap-shell-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            })
        {
            return Ok(false);
        }
        eprintln!(
            "{FILE} n={n} selected={:?} dirty={}",
            self.app.selected, self.app.dirty
        );
        let model = || -> Result<Value, String> {
            check(
                self.app.document_path.as_ref() == Some(&self.path.with_file_name(FILE))
                    && self.app.edit_path.is_empty(),
                "operate only on the new top-level shell fixture",
            )?;
            let scene = self.stored_view_scene()?;
            Ok(json!({"groups":scene["groups"],"protos":scene["protos"]}))
        };
        let mixed = || {
            check(
                self.app.selected.len() == 2
                    && [LOOSE, ROOTS[1]]
                        .iter()
                        .all(|&id| self.app.selected.iter().any(|s| s == id))
                    && self.app.part_selection.as_ref().is_none_or(|pick| {
                        pick.matches(&self.app.selected)
                            && pick.counts() == [0, 4, 1]
                            && pick
                                .parts()
                                .any(|p| !p.closed() && p.whole && p.id == LOOSE)
                    })
                    && self.app.enabled(Action::MakeGroup, ctx),
                "pick the whole loose rectangle beside Peer, excluding Panel",
            )
        };
        let wrapped = |selected: bool| -> Result<(), String> {
            let stored = recall("wrapped")?;
            let outer = &stored["groups"][1]["uid"];
            check(
                model()? == stored
                    && self.app.objects.len() == 2
                    && (!selected
                        || self.app.selected.len() == 1 && *outer == self.app.selected[0]),
                "retain the exact saved wrapper and both component trees",
            )
        };
        let local = || -> Result<[f64; 3], String> {
            let pick = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing loose face")?;
            let (whole, parts) = pick.split_owners();
            let hit = pick.grip.anchor.position;
            eprintln!("{FILE} n={n} face anchor={hit:?}");
            check(
                model()? == recall("flat")?
                    && self.app.selected == [LOOSE, ROOTS[1]]
                    && pick.matches(&self.app.selected)
                    && pick.counts() == [0, 0, 1]
                    && pick.faces == [0]
                    && whole == [ROOTS[1]]
                    && parts.len() == 1
                    && parts.contains_key(LOOSE)
                    && self.app.enabled(Action::MakeGroup, ctx),
                "select only the loose face and Peer, retaining the face as the primary hit",
            )?;
            Ok(hit)
        };
        match n {
            16..=19 => {
                // A left-to-right window covers only the square in the gap.
                if n < 18 {
                    self.pointer(raw, [4.375, -0.125, 2.], (n == 17).then_some(true))?;
                } else {
                    self.pointer(raw, [5.625, 1.125, 2.], (n == 19).then_some(false))?;
                }
            }
            20..=22 | 32..=34 | 40..=42 => {
                let add = !(32..=34).contains(&n);
                if n == 20 {
                    check(self.app.selected == [LOOSE], "window selects only Loose")?;
                }
                let index = match n {
                    20..=22 => n - 20,
                    32..=34 => n - 32,
                    _ => n - 40,
                };
                self.pointer(
                    raw,
                    [8., 1.5, 2.],
                    [None, Some(true), Some(false)][usize::from(index)],
                )?;
                if add {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
            }
            23 => {
                mixed()?;
                remember("flat", model()?);
                key(raw, Key::G, ctrl);
            }
            24 => {
                let flat = recall("flat")?;
                let saved = model()?;
                let outer = &saved["groups"][1];
                // The ordinary wrapper inserts a single empty prototype just
                // before Peer. All other mesh slots move together unchanged.
                let mut expected = flat["protos"].clone();
                expected
                    .as_array_mut()
                    .ok_or("missing prototypes")?
                    .insert(2, json!({"edges":[],"faces":[]}));
                let mut peer = flat["groups"][1].clone();
                peer["proto"] = json!(3);
                peer["children"][0]["proto"] = json!(4);
                let mut loose = flat["groups"][2].clone();
                loose["proto"] = json!(5);
                check(
                    saved["groups"][0] == flat["groups"][0]
                        && saved["protos"] == expected
                        && outer["component"] == false
                        && outer["proto"] == 2
                        && outer["children"] == json!([peer, loose]),
                    "wrap Peer with Loose in document order without changing either definition",
                )?;
                remember("wrapped", saved);
                wrapped(true)?;
                key(raw, Key::Z, ctrl);
            }
            25 | 36 => {
                mixed()?;
                check(
                    model()? == recall("flat")?,
                    "restore only the outer layer, keeping both shells intact",
                )?;
                key(raw, if n == 25 { Key::Y } else { Key::T }, ctrl);
            }
            26 => {
                wrapped(true)?;
                key(raw, Key::S, ctrl);
            }
            27 => {}
            28 | 49 => {
                wrapped(true)?;
                check(
                    !self.app.dirty && (n == 28 || self.app.can_redo),
                    "close only the saved wrapper",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 50 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the seed project after wrapping",
            )?,
            30 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            31 => wrapped(false)?,
            35 => {
                wrapped(true)?;
                check(
                    self.app.enabled(Action::Explode, ctx),
                    "release one ordinary wrapper",
                )?;
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            37..=39 => {
                if n == 37 {
                    check(
                        self.app.selected.is_empty(),
                        "clear the released whole selection",
                    )?;
                }
                self.pointer(
                    raw,
                    [5., 0.5, 2.],
                    [None, Some(true), Some(false)][usize::from(n - 37)],
                )?;
            }
            43 => {
                let hit = local()?;
                check(
                    glam::DVec3::from(hit).distance(glam::DVec3::new(5., 0.5, 2.)) < 0.00005,
                    "start from the face center, not a corner",
                )?;
                remember("hit", json!(hit));
                key(raw, Key::G, ctrl);
            }
            44 => {
                let scene = model()?;
                let outer = &scene["groups"][1];
                check(
                    self.app.selected.len() == 1
                        && outer["uid"] == self.app.selected[0]
                        && outer["children"]
                            .as_array()
                            .is_some_and(|rows| rows.len() == 2)
                        && outer["children"][0]["uid"] == ROOTS[1]
                        && outer["children"][0]["children"][0]["uid"] == LEAVES[1]
                        && scene["groups"][2]["uid"] == LOOSE,
                    "wrap Peer and the face, leaving Loose's edges outside",
                )?;
                key(raw, Key::T, ctrl);
            }
            45 => {
                check(
                    self.app.selected.is_empty(),
                    "clear the second wrapper before undo",
                )?;
                key(raw, Key::Z, ctrl);
            }
            46 => {
                check(
                    json!(local()?) == recall("hit")?,
                    "restore the exact original face hit",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            47 => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("M did not start a linked move after undo".into());
                };
                check(
                    json!(grip.anchor.position) == recall("hit")? && !grip.segments.is_empty(),
                    "M keeps the restored face hit as its base point",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            48 => {
                check(
                    matches!(self.app.gesture, crate::app::Gesture::Idle)
                        && model()? == recall("flat")?
                        && self.app.can_undo
                        && self.app.can_redo,
                    "cancel M without changing the model or undo history",
                )?;
                key(raw, Key::Z, ctrl);
            }
            _ => unreachable!(),
        }
        Ok(true)
    }

    fn shell_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        stem: &str,
    ) -> Result<bool, String> {
        const ITEM: &str = "qa-context-unique";
        const EXPLODE: &str = "qa-context-explode";
        let copy = stem == "release-copy";
        let release = copy || stem == "release-shell";
        let wrap = stem == "wrap-shell";
        let file = format!("{stem}.fm");
        let fixture_path = self.path.with_file_name(&file);
        let id = egui::Id::new(file.as_str());
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let enabled = self.app.enabled(Action::MakeUnique, ctx);
        eprintln!(
            "{file} n={n} selected={:?} unique={enabled} undo={} redo={} dirty={}",
            self.app.selected, self.app.can_undo, self.app.can_redo, self.app.dirty
        );
        let shot = match n {
            12 if copy => Some("holder"),
            22 if copy => Some("menu"),
            25 if copy => Some("menu-released"),
            28 if copy => Some("menu-undo"),
            12 => Some("menu"),
            15 if !copy => Some("detached"),
            17 if !copy => Some("undo"),
            19 if !copy => Some("redo"),
            29 if release => Some("peer"),
            30 if release => Some("released"),
            32 if release => Some("release-undo"),
            34 if release => Some("release-redo"),
            33 if !release => Some("reopened"),
            43 if release => Some("reopened"),
            50 if release => Some("sheet-moved"),
            51 if release => Some("move-undo"),
            58 if copy => Some("last-shell"),
            59 if copy => Some("both-released"),
            60 if copy => Some("last-undo"),
            66 if copy => Some("both-reopened"),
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
        let baseline = || -> Result<Value, String> {
            check(
                self.app.document_path.as_ref() == Some(&fixture_path),
                "operate only on the new shell fixture",
            )?;
            ctx.data(|d| d.get_temp::<Value>(id))
                .ok_or_else(|| "missing shared tree".to_owned())
        };
        let verify = |split: bool| -> Result<(), String> {
            let mut expected = baseline()?;
            if split {
                let protos = expected["protos"].as_array_mut().ok_or("missing meshes")?;
                protos.extend_from_within(0..2);
                if wrap {
                    protos[2..].rotate_left(1);
                    expected["groups"][2]["proto"] = json!(4);
                }
                expected["groups"][1]["proto"] = json!(2);
                expected["groups"][1]["children"][0]["proto"] = json!(3);
            }
            let scene = self.stored_view_scene()?;
            check(
                scene["groups"] == expected["groups"]
                    && scene["protos"] == expected["protos"]
                    && self.app.objects.len() == 2 + usize::from(wrap)
                    && self.app.edit_path.is_empty(),
                "preserve all UIDs, names, placements and meshes; only change sharing",
            )?;
            let rows = &self.app.outliner_groups;
            for i in 0..2 {
                check(
                    rows.iter()
                        .any(|r| r.id == ROOTS[i] && r.component && r.parent.is_none())
                        && rows.iter().any(|r| {
                            r.id == LEAVES[i]
                                && r.component
                                && r.parent.as_deref() == Some(ROOTS[i])
                        }),
                    "retain each component leaf under its original shell",
                )?;
            }
            Ok(())
        };
        let picked = |split: bool| -> Result<(), String> {
            verify(split)?;
            check(
                self.app.selected == [ROOTS[1]] && !self.app.local_selection() && enabled != split,
                "only Peer is selected and Make Unique follows its sharing",
            )
        };
        // The private shell and the shared copy take different paths to the
        // same shortcut, undo, reopen and continued-edit checks.
        if (copy && n >= 4) || (release && n >= 29) {
            use crate::app::Gesture;
            let saved = id.with("reopened-scene");
            let shared_pick = |index: usize| -> Result<(), String> {
                verify(false)?;
                check(
                    self.app.selected == [ROOTS[index]]
                        && !self.app.local_selection()
                        && enabled
                        && self.app.enabled(Action::Explode, ctx) == (index == 1)
                        && !self.app.dirty
                        && !self.app.can_undo,
                    "both shells allow Make Unique, only the copy allows Explode",
                )
            };
            let released = |selected: bool| -> Result<(), String> {
                let mut expected = baseline()?;
                let mut sheet = expected["groups"][1]["children"][0].take();
                sheet["xform"][12] = json!(6.);
                if !copy {
                    sheet["proto"] = json!(2);
                    expected["protos"]
                        .as_array_mut()
                        .ok_or("missing meshes")?
                        .extend_from_within(1..2);
                }
                expected["groups"][1] = sheet;
                let scene = self.stored_view_scene()?;
                let rows = &self.app.outliner_groups;
                check(
                    scene["groups"] == expected["groups"]
                        && scene["protos"] == expected["protos"]
                        && self.app.objects.len() == 2
                        && self.app.edit_path.is_empty()
                        && self.app.objects.iter().any(|o| {
                            o.id == LEAVES[1] && o.bounds == Some([[6., 0., 2.], [10., 3., 2.]])
                        })
                        && rows
                            .iter()
                            .any(|r| r.id == LEAVES[1] && r.component && r.parent.is_none())
                        && rows.iter().any(|r| {
                            r.id == LEAVES[0]
                                && r.component
                                && r.parent.as_deref() == Some(ROOTS[0])
                        })
                        && !rows.iter().any(|r| r.id == ROOTS[1]),
                    "lift only Sheet at its world placement and keep Panel intact",
                )?;
                if selected {
                    check(
                        self.app.selected == [LEAVES[1]] && !self.app.local_selection(),
                        "only the released component is selected",
                    )?;
                }
                if n == 39 {
                    ctx.data_mut(|d| d.insert_temp(saved, scene));
                }
                Ok(())
            };
            match n {
                4..=6 | 8..=10 | 14..=16 | 18..=20 => {
                    if n == 14 {
                        shared_pick(0)?;
                        check(!self.app.can_redo, "blocked shortcut leaves no history")?;
                    }
                    let (start, x, right) = match n {
                        4..=6 => (4, 2., false),
                        8..=10 => (8, 2., true),
                        14..=16 => (14, 8., false),
                        _ => (18, 8., true),
                    };
                    self.pointer(
                        raw,
                        [x, 1.5, 2.],
                        [None, Some(true), Some(false)][usize::from(n - start)],
                    )?;
                    if right
                        && let Some(Event::PointerButton { button, .. }) = raw.events.last_mut()
                    {
                        *button = PointerButton::Secondary;
                    }
                }
                7 | 17 => {
                    shared_pick(usize::from(n == 17))?;
                    ctx.data_mut(|d| {
                        for item in [ITEM, EXPLODE] {
                            d.remove::<egui::Pos2>(egui::Id::new(item));
                        }
                    });
                }
                11 | 21 => {}
                12 | 22 => {
                    let peer = n == 22;
                    shared_pick(usize::from(peer))?;
                    let marked = |item: &str| {
                        ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(item)).is_some())
                    };
                    check(
                        egui::Popup::is_any_open(ctx) && marked(ITEM) && marked(EXPLODE) == peer,
                        "the context menu follows the shared shell permissions",
                    )?;
                    if peer {
                        click(ctx, raw, 0, EXPLODE)?;
                    } else {
                        key(raw, Key::Escape, Modifiers::NONE);
                    }
                }
                13 => {
                    check(!egui::Popup::is_any_open(ctx), "dismiss the holder menu")?;
                    key(raw, Key::G, ctrl | Modifiers::SHIFT);
                }
                23 | 24 => click(ctx, raw, n - 22, EXPLODE)?,
                25 => {
                    released(true)?;
                    check(
                        self.app.dirty && self.app.can_undo && !self.app.can_redo,
                        "menu release commits once",
                    )?;
                }
                26 => key(raw, Key::T, ctrl),
                27 => {
                    check(
                        self.app.selected.is_empty(),
                        "clear the menu release selection",
                    )?;
                    key(raw, Key::Z, ctrl);
                }
                28 => {
                    shared_pick(1)?;
                    check(self.app.can_redo, "one undo restores the shared copy")?;
                }
                29 => {
                    picked(!copy)?;
                    check(
                        self.app.enabled(Action::Explode, ctx),
                        "release Peer by shortcut",
                    )?;
                    key(raw, Key::G, ctrl | Modifiers::SHIFT);
                }
                30 => {
                    released(true)?;
                    check(
                        self.app.dirty && self.app.can_undo && !self.app.can_redo,
                        "shortcut release commits once",
                    )?;
                    key(raw, Key::T, ctrl);
                }
                31 | 33 => {
                    check(
                        self.app.selected.is_empty(),
                        "clear the pick before shell history",
                    )?;
                    key(raw, if n == 31 { Key::Z } else { Key::Y }, ctrl);
                }
                32 => {
                    picked(!copy)?;
                    check(
                        self.app.can_redo && !self.app.dirty && !self.app.can_undo,
                        "restore Peer in one undo",
                    )?;
                    key(raw, Key::T, ctrl);
                }
                34 => {
                    released(true)?;
                    check(
                        self.app.dirty && self.app.can_undo && !self.app.can_redo,
                        "redo the release",
                    )?;
                    key(raw, Key::S, ctrl);
                }
                35 => {}
                36 => {
                    released(true)?;
                    check(!self.app.dirty, "close only the saved released pair")?;
                    self.app.run(ctx, Action::CloseProject);
                }
                37 | 52 | 64 | 67 => check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty(),
                    "return to the seed project after release",
                )?,
                38 | 53 | 65 => self.child_values_cycle(ctx, raw, 46, &file)?,
                39 => released(false)?,
                40..=42 => self.pointer(
                    raw,
                    [8., 1.5, 2.],
                    [None, Some(true), Some(false)][usize::from(n - 40)],
                )?,
                43 => {
                    released(true)?;
                    check(!self.app.dirty, "start editing the saved Sheet")?;
                    key(raw, Key::M, Modifiers::NONE);
                }
                44..=46 => {
                    let base = id.with("move-base");
                    if n == 44 {
                        ctx.data_mut(|d| {
                            d.insert_temp(base, matches!(self.app.gesture, Gesture::Idle))
                        });
                    }
                    if ctx.data(|d| d.get_temp::<bool>(base)) == Some(true) {
                        // Inside the lower left quadrant, away from the turn grips.
                        self.pointer(
                            raw,
                            [7., 0.75, 2.],
                            [None, Some(true), Some(false)][usize::from(n - 44)],
                        )?;
                    }
                }
                47 => {
                    check(
                        matches!(self.app.gesture, Gesture::Move { .. }),
                        "move the whole Sheet",
                    )?;
                    raw.events.push(Event::Text("0,125mm,0".into()));
                }
                48 => {
                    check(self.app.value_text == "0,125mm,0", "precise move vector")?;
                    key(raw, Key::Enter, Modifiers::NONE);
                }
                49 => key(raw, Key::Space, Modifiers::NONE),
                50 | 51 => {
                    let mut expected = ctx
                        .data(|d| d.get_temp::<Value>(saved))
                        .ok_or("missing reopened scene")?;
                    if n == 50 {
                        expected["groups"][1]["xform"][13] = json!(0.125);
                        check(
                            self.app.dirty
                                && self.app.can_undo
                                && self.app.objects.iter().any(|o| {
                                    o.id == LEAVES[1]
                                        && o.bounds == Some([[6., 0.125, 2.], [10., 3.125, 2.]])
                                }),
                            "move only the released Sheet by 125 mm along Y",
                        )?;
                    }
                    check(
                        self.app.document_path.as_ref() == Some(&fixture_path)
                            && self.stored_view_scene()? == expected,
                        "preserve the entire scene except for Sheet's requested translation",
                    )?;
                    if n == 50 {
                        key(raw, Key::Z, ctrl);
                    } else {
                        released(false)?;
                        check(
                            !self.app.dirty && self.app.can_redo,
                            "undo to the saved state",
                        )?;
                        self.app.run(ctx, Action::CloseProject);
                    }
                }
                // After the shared copy was released and saved, the original
                // is the only shell. Its leaf still has a peer at the root.
                54 | 58 | 60 if copy => {
                    released(false)?;
                    let original = ctx
                        .data(|d| d.get_temp::<Value>(saved))
                        .ok_or("missing original one-shell scene")?;
                    check(
                        self.stored_view_scene()? == original
                            && !self.app.dirty
                            && !self.app.can_undo
                            && self.app.can_redo == (n == 60),
                        "reopen or restore the saved one-shell model in one undo",
                    )?;
                    if n != 54 {
                        check(
                            self.app.selected == [ROOTS[0]]
                                && !self.app.local_selection()
                                && self.app.enabled(Action::Explode, ctx),
                            "select only the remaining Panel shell",
                        )?;
                        if n == 58 {
                            key(raw, Key::G, ctrl | Modifiers::SHIFT);
                        } else {
                            key(raw, Key::Y, ctrl);
                        }
                    }
                }
                55..=57 if copy => self.pointer(
                    raw,
                    [2., 1.5, 2.],
                    [None, Some(true), Some(false)][usize::from(n - 55)],
                )?,
                59 | 61 | 63 | 66 if copy => {
                    let mut expected = ctx
                        .data(|d| d.get_temp::<Value>(saved))
                        .ok_or("missing original one-shell scene")?;
                    // Panel was at the world origin. Retire its empty mesh,
                    // lifting only its child, without cloning the common sheet.
                    let first = expected["groups"][0]["children"][0].take();
                    expected["groups"][0] = first;
                    for i in 0..2 {
                        expected["groups"][i]["proto"] = json!(0);
                    }
                    expected["protos"] = json!([expected["protos"][1]]);
                    let rows = &self.app.outliner_groups;
                    check(
                        self.app.document_path.as_ref() == Some(&fixture_path)
                            && self.stored_view_scene()? == expected
                            && self.app.edit_path.is_empty()
                            && self.app.objects.len() == 2
                            && rows.len() == 2
                            && rows.iter().zip(LEAVES).all(|(row, uid)| {
                                row.id == uid && row.component && row.parent.is_none()
                            })
                            && self.app.dirty == (n == 59 || n == 61),
                        "two root Sheets in original order with one shared definition and unchanged placements",
                    )?;
                    if n == 59 || n == 61 {
                        check(
                            self.app.selected == [LEAVES[0]]
                                && !self.app.local_selection()
                                && enabled
                                && self.app.can_undo
                                && !self.app.can_redo,
                            "select only the newly lifted shared Sheet",
                        )?;
                        key(raw, if n == 59 { Key::Z } else { Key::S }, ctrl);
                    } else {
                        self.app.run(ctx, Action::CloseProject);
                    }
                }
                62 if copy => {}
                _ => unreachable!(),
            }
            return Ok(true);
        }
        match n {
            0 => {
                fixture(&fixture_path, wrap)?;
                self.child_values_cycle(ctx, raw, 46, &file)?;
            }
            1 | 2 => self.child_values_cycle(ctx, raw, n + 1, &file)?,
            3 => {
                let scene = self.stored_view_scene()?;
                check(
                    scene["protos"]
                        .as_array()
                        .is_some_and(|v| v.len() == 2 + usize::from(wrap))
                        && [0usize, 1].into_iter().all(|i| {
                            let root = &scene["groups"][i];
                            root["proto"] == 0
                                && root["uid"] == ROOTS[i]
                                && root["name"] == ["Panel", "Peer"][i]
                                && root["children"][0]["proto"] == 1
                                && root["children"][0]["uid"] == LEAVES[i]
                        }),
                    "open two Qt shells sharing both definition slots",
                )?;
                ctx.data_mut(|d| d.insert_temp(id, scene));
                verify(false)?;
            }
            4..=6 | 8..=10 | 25..=27 | 29..=31 => {
                let start = match n {
                    4..=6 => 4,
                    8..=10 => 8,
                    25..=27 => 25,
                    _ => 29,
                };
                self.pointer(
                    raw,
                    [8., 1.5, 2.],
                    [None, Some(true), Some(false)][usize::from(n - start)],
                )?;
                if matches!(start, 8 | 29)
                    && let Some(Event::PointerButton { button, .. }) = raw.events.last_mut()
                {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 28 => {
                picked(n == 28)?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            11 | 20 | 32 => {}
            12..=14 => {
                if n == 12 {
                    picked(false)?;
                    check(egui::Popup::is_any_open(ctx), "open the geometry menu")?;
                }
                click(ctx, raw, n - 12, ITEM)?;
            }
            15 | 17 => {
                picked(n == 15)?;
                check(
                    if n == 15 {
                        self.app.can_undo
                    } else {
                        self.app.can_redo
                    },
                    "one history entry",
                )?;
                key(raw, Key::T, ctrl);
            }
            16 | 18 => {
                check(
                    self.app.selected.is_empty(),
                    "clear selection before history",
                )?;
                key(raw, if n == 16 { Key::Z } else { Key::Y }, ctrl);
            }
            19 => {
                picked(true)?;
                key(raw, Key::S, ctrl);
            }
            21 | 34 => {
                verify(true)?;
                check(!self.app.dirty, "close only the saved detached pair")?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 | 35 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the seed project",
            )?,
            23 => self.child_values_cycle(ctx, raw, 46, &file)?,
            24 => verify(true)?,
            33 => {
                picked(true)?;
                check(
                    egui::Popup::is_any_open(ctx)
                        && ctx
                            .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(ITEM)))
                            .is_none(),
                    "no second Make Unique on the reopened private tree",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            _ => unreachable!(),
        }
        Ok(true)
    }
}
