// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise real desktop frames. Input is synthetic and is confined to this
//! test process. Only new FM fixtures in a private directory are opened.
#[path = "desktop_replay_endpoint.rs"]
mod endpoint;
#[path = "desktop_replay_endpoint_group.rs"]
mod endpoint_group;
#[path = "desktop_replay_member_component.rs"]
mod member_component;
#[path = "desktop_replay_member_unique.rs"]
mod member_unique;
#[path = "desktop_replay_selection_feedback.rs"]
mod selection_feedback;
#[path = "desktop_replay_transform_context.rs"]
mod transform_context;
#[path = "desktop_replay_member_unique_mixed.rs"]
mod member_unique_mixed;
#[path = "desktop_replay_member_unique_many.rs"]
mod member_unique_many;
#[path = "desktop_replay_enter_mixed.rs"]
mod enter_mixed;
#[path = "desktop_replay_explode_mixed.rs"]
mod explode_mixed;
#[path = "desktop_replay_unlock_context.rs"]
mod unlock_context;
#[path = "desktop_replay_lock_mixed.rs"]
mod lock_mixed;
#[path = "desktop_replay_align_face.rs"]
mod align_face;
#[path = "desktop_replay_soften_faces.rs"]
mod soften_faces;
#[path = "desktop_replay_show_edge.rs"]
mod show_edge;
#[path = "desktop_replay_explode_many.rs"]
mod explode_many;
#[path = "desktop_replay_unique_container.rs"]
mod unique_container;
#[path = "desktop_replay_explode_complete.rs"]
mod explode_complete;
#[path = "desktop_replay_fit_reference.rs"]
mod fit_reference;
#[path = "desktop_replay_cut_corner.rs"]
mod cut_corner;
#[path = "desktop_replay_member_corner.rs"]
mod member_corner;
#[path = "desktop_replay_rotated_values.rs"]
mod rotated_values;
#[path = "desktop_replay_rotated_front.rs"]
mod rotated_front;
#[path = "desktop_replay_rotated_inset.rs"]
mod rotated_inset;
#[path = "desktop_replay_rotated_scope.rs"]
mod rotated_scope;
#[path = "desktop_replay_rotated_lock.rs"]
mod rotated_lock;
#[path = "desktop_replay_rotated_border.rs"]
mod rotated_border;
#[path = "desktop_replay_rotated_axes.rs"]
mod rotated_axes;
#[path = "desktop_replay_rotated_placed.rs"]
mod rotated_placed;
#[path = "desktop_replay_rotated_alt.rs"]
mod rotated_alt;
#[path = "desktop_replay_mixed_many.rs"]
mod mixed_many;
#[path = "desktop_replay_mixed_corner.rs"]
mod mixed_corner;
#[path = "desktop_replay_mixed_instance.rs"]
mod mixed_instance;
#[path = "desktop_replay_mixed_families.rs"]
mod mixed_families;
#[path = "desktop_replay_mixed_nested.rs"]
mod mixed_nested;
#[path = "desktop_replay_unique_shell.rs"]
mod unique_shell;
#[path = "desktop_replay_inset.rs"]
mod inset;
#[path = "desktop_replay_preferences.rs"]
mod preferences;
#[path = "desktop_replay_furniture_task.rs"]
mod furniture_task;
#[path = "desktop_replay_array_task.rs"]
mod array_task;
#[path = "desktop_replay_panel_tasks.rs"]
mod panel_tasks;
#[path = "desktop_replay_roof_task.rs"]
mod roof_task;
#[path = "desktop_replay_appearance.rs"]
mod appearance;
#[path = "desktop_replay_ui_states.rs"]
mod ui_states;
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

// Each suite opens its own blank project and must leave the seed project intact.
// The default is still the full run. A misspelt selector must never report PASS.
#[derive(Clone)]
struct Suites(Vec<String>);

impl Suites {
    fn requested() -> Result<Self, Error> {
        let Some(raw) = std::env::var_os("FORMO_QA_SUITES") else {
            return Ok(Self(Vec::new()));
        };
        let names: Vec<_> = raw
            .to_string_lossy()
            .split(',')
            .map(|v| v.trim().to_owned())
            .collect();
        if names.iter().any(|name| {
            !matches!(
                name.as_str(),
                "clipboard"
                    | "clipboard-linked-wrapper"
                    | "clipboard-root-paste"
                    | "clipboard-member-rotation"
                    | "clipboard-child-wrap"
                    | "scenes"
                    | "qt-scenes"
                    | "group-display"
                    | "save-history"
                    | "document-units"
                    | "dimension-style"
                    | "dimension-pull"
                    | "crossing"
                    | "line-inference"
                    | "line-lock"
                    | "line-points"
                    | "line-align"
                    | "move-axes"
                    | "tape-axes"
                    | "shape-axes"
                    | "profile-values"
                    | "drawing-values"
                    | "value-readout"
                    | "pull-values"
                    | "arc-values"
                    | "arc-tangent"
                    | "arc-wire"
                    | "arc-partition"
                    | "arc-fillet"
                    | "arc-enlarge"
                    | "arc-series"
                    | "arc-pull"
                    | "arc-copy"
                    | "arc-edit"
                    | "arc-scope"
                    | "arc-scope-pull"
                    | "arc-bridge"
                    | "arc-scope-draw"
                    | "arc-scope-fillet"
                    | "arc-contact"
                    | "arc-legacy"
                    | "arc-junction"
                    | "arc-boundary"
                    | "arc-holes"
                    | "arc-terrace"
                    | "arc-scope-terrace"
                    | "arc-across"
                    | "arc-across-edit"
                    | "arc-across-copy"
                    | "follow-arc"
                    | "revolve"
                    | "sphere"
                    | "torus"
                    | "equator"
                    | "crossed-circles"
                    | "wire-sphere"
                    | "circle-parts"
                    | "circle-rejoin"
                    | "circle-pull"
                    | "angled-sphere"
                    | "follow-panel"
                    | "follow-bend"
                    | "mixed-preview"
                    | "guide-array"
                    | "weld-selection"
                    | "weld-bridge"
                    | "weld-reverse"
                    | "weld-scope"
                    | "weld-family"
                    | "weld-paste"
                    | "move-base"
                    | "move-coordinates"
                    | "motion-coordinates"
                    | "move-turn"
                    | "child-turn"
                    | "direct-turn"
                    | "family-turn"
                    | "zoom-lens"
                    | "focus-return"
                    | "pointer-return"
                    | "fold-move"
                    | "fold-box"
                    | "fold-turn"
                    | "turn-flat"
                    | "sequence"
                    | "section-motion"
                    | "box-motion"
                    | "section-menu"
                    | "section-style"
                    | "section-defaults"
                    | "box-switch"
                    | "joined-line-values"
                    | "division-values"
                    | "trace-soft"
                    | "family-division"
                    | "line-continue"
                    | "scale-values"
                    | "layer-hatch"
                    | "brick-size"
                    | "wall-brick"
                    | "brick-joints"
                    | "brick-bonds"
                    | "brick-english"
                    | "brick-mixed"
                    | "copy-values"
                    | "motion-values"
                    | "child-values"
                    | "multi-values"
                    | "aid-values"
                    | "annotation-values"
                    | "leader-ime"
                    | "solid-text"
                    | "terrain-brush"
                    | "site-trace"
                    | "terrain-contour"
                    | "terrain-build"
                    | "paint-sample"
                    | "texture-pins"
                    | "reference-image"
                    | "solid-mixed"
                    | "reference-opacity"
                    | "reference-move"
                    | "reference-size"
                    | "reference-turn"
                    | "reference-scale"
                    | "reference-lock"
                    | "reference-explode"
                    | "reference-remove"
                    | "reference-group"
                    | "reference-multi"
                    | "reference-review"
                    | "face-me"
                    | "scale-figure"
                    | "model-insert"
                    | "model-file"
                    | "model-legacy"
                    | "model-legacy-paint"
                    | "model-picture"
                    | "pane-fit"
                    | "brick-honeycomb"
                    | "brick-block"
                    | "brick-aac"
                    | "brick-hollow"
                    | "brick-perforated"
                    | "brick-precast"
                    | "hinge"
                    | "hinge-continue"
                    | "guide-weld"
                    | "guide-scale"
                    | "nested-review"
                    | "mixed-review"
                    | "weld-group"
                    | "aid-weld"
                    | "oblique-child"
                    | "transfer-child"
                    | "transfer-curves"
                    | "transfer-twin"
                    | "cut-curves"
                    | "wrap-curves"
                    | "loose-rims"
                    | "owner-rims"
                    | "nested-rims"
                    | "mixed-rims"
                    | "earlier-rims"
                    | "near-panel"
                    | "front-wire"
                    | "tree-move"
                    | "tree-visibility"
                    | "box-extend"
                    | "tree-keys"
                    | "tree-range"
                    | "tree-filter"
                    | "tree-order"
                    | "tree-branch"
                    | "tree-lock"
                    | "tree-isolate"
                    | "tree-flags"
                    | "tree-heading"
                    | "tree-drop"
                    | "tree-instances"
                    | "tree-paint"
                    | "tree-layer"
                    | "tree-child"
                    | "library"
                    | "library-insert"
                    | "library-unique"
                    | "library-hidden"
                    | "library-replace"
                    | "library-kept"
                    | "library-rims"
                    | "library-nested"
                    | "library-replace-selection"
                    | "mixed-unique"
                    | "group-undo-move"
                    | "group-explode-selection"
                    | "component-undo-selection"
                    | "delete-undo-face"
                    | "delete-undo-edge"
                    | "weld-history"
                    | "guide-history-array"
                    | "guide-history-weld"
                    | "guide-history-delete"
                    | "guide-group-history"
                    | "guide-component-history"
                    | "guide-clipboard-copy"
                    | "guide-clipboard-cut"
                    | "annotation-clipboard-copy"
                    | "annotation-clipboard-cut"
                    | "annotation-group-history"
                    | "annotation-component-history"
                    | "annotation-move-copy"
                    | "annotation-move-array"
                    | "annotation-rotate-copy"
                    | "annotation-rotate-array"
                    | "annotation-explode-history"
                    | "annotation-explode-separated"
                    | "annotation-unique-history"
                    | "annotation-unique-vertex"
                    | "mixed-replace"
                    | "selection-layer"
                    | "mixed-layer"
                    | "reference-layer"
                    | "section-layer"
                    | "layer-membership"
                    | "member-layer"
                    | "qt-sections"
                    | "layer-folders"
                    | "layer-filter"
                    | "layer-print"
                    | "layer-template"
                    | "layer-new-hidden"
                    | "layer-merge"
                    | "layer-bricks"
                    | "layer-brick-project"
                    | "layer-opacity"
                    | "layer-pens"
                    | "layer-legend"
                    | "group-delete-history"
                    | "instance-cut-history"
                    | "child-copy-history"
                    | "child-turn-history"
                    | "child-mixed-history"
                    | "terrain-explode"
                    | "solid-explode"
                    | "solid-copy"
                    | "solid-turn"
                    | "solid-clipboard"
                    | "hover-delete"
                    | "hover-delete-priority"
                    | "hover-delete-group"
                    | "solid-cut"
                    | "solid-delete"
                    | "terrain-copy"
                    | "terrain-cut"
                    | "terrain-delete"
                    | "solid-transfer"
                    | "solid-insert"
                    | "terrain-transfer"
                    | "terrain-insert"
                    | "library-starter"
                    | "library-bench"
                    | "library-bench-unique"
                    | "library-bench-nested"
                    | "selection-boundary"
                    | "selection-nested-boundary"
                    | "group-feedback"
                    | "selection-endpoint"
                    | "selection-copy-endpoint"
                    | "endpoint-group"
                    | "member-component"
                    | "member-unique"
                    | "selection-feedback"
                    | "transform-context"
                    | "member-unique-mixed"
                    | "member-unique-many"
                    | "enter-mixed"
                    | "explode-mixed"
                    | "unlock-context"
                    | "lock-mixed"
                    | "align-face"
                    | "soften-faces"
                    | "show-edge"
                    | "explode-many"
                    | "unique-container"
                    | "explode-complete"
                    | "fit-reference"
                    | "cut-corner"
                    | "member-corner"
                    | "rotated-values"
                    | "rotated-front"
                    | "rotated-inset"
                    | "rotated-scope"
                    | "rotated-lock"
                    | "rotated-border"
                    | "rotated-axes"
                    | "rotated-placed"
                    | "rotated-alt"
                    | "mixed-many"
                    | "mixed-corner"
                    | "mixed-instance"
                    | "mixed-families"
                    | "mixed-nested"
                    | "unique-shell"
                    | "release-shell"
                    | "wrap-shell"
                    | "cabinet-task"
                    | "plate-task"
                    | "array-task"
                    | "furniture-task"
                    | "roof-task"
                    | "appearance"
                    | "ui-states"
                    | "release-copy"
                    | "parts-panel"
                    | "split-parts"
                    | "part-skins"
                    | "brick-scale"
                    | "guide-group"
                    | "weld-multi"
                    | "weld-values"
                    | "weld-turn"
                    | "scale-instance"
                    | "paper-hatch"
                    | "aggregate-hatch"
                    | "stone-hatch"
                    | "grain-hatch"
                    | "band-hatch"
                    | "paving-hatch"
                    | "landscape-hatch"
                    | "model-hatch"
                    | "timber-hatch"
                    | "pat-import"
                    | "layer-lines"
                    | "lin-import"
                    | "model-lines"
                    | "line-color"
                    | "line-text"
                    | "line-remove"
                    | "layer-rows"
                    | "layer-isolation"
                    | "layer-order"
                    | "layer-rename"
                    | "layer-active"
                    | "calculation"
                    | "visibility"
                    | "rotation"
                    | "inset"
                    | "window"
                    | "room"
                    | "guide-room"
                    | "modeling"
            )
        }) {
            return Err(Error::other("Unknown FORMO_QA_SUITES entry"));
        }
        Ok(Self(names))
    }

    fn includes(&self, name: &str) -> bool {
        self.0.is_empty() || self.0.iter().any(|s| s == name)
    }
}

struct Replay {
    suites: Suites,
    background: bool,
    app: Workbench,
    path: PathBuf,
    done: mpsc::Sender<Result<(), String>>,
    suite_start: Instant,
    clipboard_checkpoint: Option<Instant>,
    software_adapter: bool,
    last_input_time: Option<f64>,
    // Renderer replies can arrive during a skipped frame. Keep shared image
    // handles until the next scripted step without sending the event twice.
    step_screenshots: Vec<Event>,
    old_save: Option<u64>,
    selection_edit: Option<Instant>,
    blocked: Option<mpsc::Sender<()>>,
    checked_search: bool,
    material_phase: u8,
    offset_phase: u8,
    cut_phase: u8,
    window_phase: u8,
    repeat_phase: u8,
    room: room::Room,
    rotation: rotation::Rotation,
    inset: inset::Inset,
    window_id: Option<String>,
    path_phase: u8,
    path_retry: u8,
    path_id: Option<String>,
    drawing_pixels: Option<[egui::Pos2; 2]>,
    removal_phase: u8,
    regroup_phase: u8,
    clipboard_phase: u16,
    dimension_panel: Option<(super::Panel, bool)>,
    style_phase: u8,
    restore_phase: u8,
    checked_group_click: bool,
    stage: u8,
    skip: u8,
}

impl Replay {
    // Screenshots include the current frame's input. Hold this phase for
    // one frame so the next shortcut cannot change the state being recorded.
    fn before_shortcut(ctx: &Context, id: egui::Id, capture: impl FnOnce()) -> bool {
        if ctx.data_mut(|d| d.remove_temp::<bool>(id)).is_some() {
            return false;
        }
        ctx.data_mut(|d| d.insert_temp(id, true));
        capture();
        ctx.request_repaint();
        true
    }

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

    // An unsnapped click in empty space goes through a floating-point screen
    // projection. Measure that part in pixels, then check edits against the
    // exact coordinates actually picked and stored.
    fn check_unsnapped_pick(
        &self,
        ctx: &Context,
        expected: [f32; 3],
        actual: [f32; 3],
    ) -> Result<(), String> {
        let screen = |p| self.app.viewport.replay_position(p).ok_or("pick offscreen");
        let pixels = screen(actual)?.distance(screen(expected)?) * ctx.pixels_per_point();
        check(
            pixels < 0.01 && (actual[2] - expected[2]).abs() < 1e-6,
            &format!("expected pick {expected:?}, got {actual:?} ({pixels} px)"),
        )
    }

    fn check_drawing_frame(&mut self, ctx: &Context, second: [f32; 3]) -> Result<(), String> {
        let pixel = |world| {
            self.app
                .viewport
                .replay_position(world)
                .ok_or_else(|| "drawing anchor moved off screen".to_owned())
        };
        let current = [pixel([0.; 3])?, pixel(second)?];
        let previous = *self.drawing_pixels.get_or_insert(current);
        for (a, b) in previous.into_iter().zip(current) {
            let delta = (a - b).abs() * ctx.pixels_per_point();
            if delta.x > 0.5 || delta.y > 0.5 {
                return Err(format!("drawing moved the camera: {a:?} -> {b:?}"));
            }
        }
        Ok(())
    }

    fn path_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let click = |step: u8| [None, Some(true), Some(false)][step as usize];
        let n = self.path_phase;
        if (4..=21).contains(&n) {
            self.check_drawing_frame(ctx, [1.2, 0., 0.])?;
        }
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
                        matches!(&self.app.gesture,Gesture::Line { points,owner, .. } if points.len()==3 && *owner==self.path_id),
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

    // Supply a fresh destination in place of the platform Save As picker.
    // Download, stamping, atomic writing and project rebinding run normally.
    fn group_display_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        phase: u16,
    ) -> Result<(), String> {
        use super::Action;
        let path = self.path.with_file_name("group-display.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let visible_edges = |app: &Workbench| -> Result<usize, String> {
            let id = app.session.clone().ok_or("no group session")?;
            let drawing = app
                .native
                .as_ref()
                .unwrap()
                .run(crate::native::Job::Refresh(id))
                .map_err(|e| format!("{e:?}"))?;
            Ok(drawing.mesh.ok_or("no group display mesh")?.edges.len())
        };
        eprintln!("group-display {phase}");
        match phase {
            1217 => {
                let bytes = Document::default().export_fm();
                std::fs::File::create_new(&path)
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "group-display.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1218 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","as":"one","size":[1,1]},
                    {"op":"make_component","target":{"ref":"one"}},
                    {"op":"instance","target":{"ref":"one"},"origin":[3,0,0]},
                    {"op":"rectangle","origin":[6,0,0],"size":[1,1]}
                ]}),
            )?,
            1219 => key(raw, Key::Num1, ctrl),
            1220 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            1221..=1223 => self.pointer(
                raw,
                [3.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(phase - 1221)],
            )?,
            1224 => self.app.run(ctx, Action::EnterGroup),
            1233 => {
                check(visible_edges(&self.app)? == 12, "temporary display reset")?;
                // Wait for the refresh before sending a shortcut in the next phase.
                self.app.load_native_preferences(ctx);
            }
            1225 | 1234 => {
                check(
                    self.app.edit_instances == Some(2)
                        && visible_edges(&self.app)? == if phase == 1225 { 12 } else { 8 },
                    "peer visibility before toggle",
                )?;
                key(raw, Key::Comma, ctrl);
            }
            1226..=1231 | 1235..=1240 => {
                check(self.app.import_modal(), "preferences shortcut")?;
                let step = if phase < 1233 {
                    phase - 1226
                } else {
                    phase - 1235
                };
                let id = if step < 3 {
                    "qa-hide-peers"
                } else {
                    "qa-save-preferences"
                };
                preferences::click(ctx, raw, step, id)?;
            }
            1232 | 1241 => {
                check(
                    !self.app.import_modal()
                        && visible_edges(&self.app)? == if phase == 1232 { 8 } else { 12 },
                    "apply preference to open group",
                )?;
                if phase == 1232 {
                    // Reload from the isolated QA profile through the startup reader.
                    self.app.apply_group_display(ctx, Default::default());
                } else {
                    self.app.run(ctx, Action::LeaveGroup);
                }
            }
            1242 => {
                check(
                    self.app.edit_path.is_empty() && visible_edges(&self.app)? == 12,
                    "restore peers on exit",
                )?;
                key(raw, Key::S, ctrl);
            }
            1243 => self.app.run(ctx, Action::CloseProject),
            1244 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "seed after group display",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn qt_scene_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        phase: u16,
    ) -> Result<(), String> {
        use super::Action;
        let source = self.path.with_file_name("qt-source.fm");
        let copy = self.path.with_file_name("qt-migrated.fm");
        let fixture = include_bytes!("../../formo_core/tests/fixtures/qt-scenes.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        match phase {
            1199 | 1207 | 1213 => {
                let path = if phase == 1199 {
                    std::fs::File::create_new(&source)
                        .and_then(|mut f| f.write_all(fixture))
                        .map_err(|e| e.to_string())?;
                    source
                } else {
                    copy
                };
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: path.file_name().unwrap().to_string_lossy().into_owned(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1200 | 1208 => {
                check(
                    self.app.views.len() == 2
                        && self.app.objects.len() == 2
                        && self.app.animation.transition == 0.375
                        && self.app.views[0].folder.as_deref() == Some("Upper")
                        && self.app.scene_browser.folders.len() == 3,
                    "Qt view and folder import",
                )?;
                if phase == 1200 {
                    check(
                        !self.app.objects[0].hidden
                            && self.app.viewport.face_mode() == formo_api::FaceMode::Monochrome,
                        "original project style and visibility",
                    )?;
                } else {
                    check(
                        self.app.objects[0].hidden
                            && !self.app.objects[1].hidden
                            && self.app.viewport.face_mode() == formo_api::FaceMode::Textures,
                        "reopen Plan without reviving the Qt project style",
                    )?;
                }
                let id = self.app.views[usize::from(phase == 1208)].id.clone();
                self.app.show_scene(ctx, &id);
            }
            1201 | 1203 => {
                check(
                    self.app.objects[0].hidden
                        && !self.app.objects[1].hidden
                        && !self.app.viewport.camera_pose().perspective
                        && self
                            .app
                            .layers
                            .iter()
                            .any(|l| l.name == "Roof" && !l.visible),
                    "Plan hides one peer and Roof",
                )?;
                if phase == 1201 {
                    key(raw, Key::Z, ctrl);
                }
            }
            1202 => {
                check(
                    !self.app.objects[0].hidden && !self.app.objects[1].hidden,
                    "undo scene",
                )?;
                key(raw, Key::Y, ctrl);
            }
            1204 => {
                check(
                    !copy.try_exists().map_err(|e| e.to_string())?,
                    "fresh Qt migration destination",
                )?;
                let reply = self.app.begin_save(ctx);
                crate::api::native_download(
                    self.app.native.clone().unwrap(),
                    self.app.session.clone().unwrap(),
                    self.app.modeling.revision().unwrap().into(),
                    self.app.capture_native_view(),
                    Some(copy),
                    reply,
                );
            }
            1205 | 1211 | 1215 => {
                check(
                    self.app.document_path.as_ref() == Some(&copy)
                        && std::fs::read(&source).map_err(|e| e.to_string())? == fixture,
                    "original Qt file unchanged after Save As",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            1206 | 1212 | 1216 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed after Qt file",
            )?,
            1209 => {
                check(
                    !self.app.objects[0].hidden
                        && self.app.viewport.camera_pose().lens.two_point
                        && self.app.viewport.face_mode() == formo_api::FaceMode::Monochrome,
                    "recall Street in migrated model",
                )?;
                self.app.edit(
                    ctx,
                    json!({"op":"scene_folder_rename","folder":"Upper","name":"Levels"}),
                );
            }
            1210 => key(raw, Key::S, ctrl),
            1214 => check(
                self.app.views[0].folder.as_deref() == Some("Levels")
                    && self.app.views[1].camera.unwrap().lens.two_point
                    && self.app.objects.iter().all(|o| !o.hidden),
                "reopen continued edits after migration",
            )?,
            _ => unreachable!(),
        }
        eprintln!("qt scenes {phase}");
        Ok(())
    }

    // Use the same shortcuts, object selection, hit test and outliner
    // history as the window. The group must stay one selectable object.
    fn clipboard_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        use super::Action;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let phase = self.clipboard_phase;
        let mixed = (292..=310).contains(&phase);
        let name = if phase >= 1163 {
            "element-visibility.fm"
        } else if phase >= 1130 {
            "named-scenes.fm"
        } else if phase >= 1114 {
            "oriented-faces.fm"
        } else if phase >= 1094 {
            "reversed-faces.fm"
        } else if phase >= 1072 {
            "repeat-group.fm"
        } else if phase >= 1046 {
            "mixed-into-group.fm"
        } else if phase >= 1022 {
            "mixed-families.fm"
        } else if phase >= 986 {
            "children-array.fm"
        } else if phase >= 963 {
            "children-wrapper.fm"
        } else if phase >= 916 {
            "linked-wrapper.fm"
        } else if phase >= 884 {
            "subgroup-owner.fm"
        } else if phase >= 863 {
            "single-child.fm"
        } else if phase >= 842 {
            "cross-scope-owner.fm"
        } else if phase >= 821 {
            "root-owner.fm"
        } else if phase >= 795 {
            "inner-family-order.fm"
        } else if phase >= 766 {
            "partial-family.fm"
        } else if phase >= 715 {
            "embedded-owner.fm"
        } else if (657..689).contains(&phase) {
            "family-wrapper.fm"
        } else if phase >= 567 {
            "member-linked-rotation.fm"
        } else if phase >= 530 {
            "member-rotation-array.fm"
        } else if phase >= 486 {
            "member-motion.fm"
        } else if phase >= 430 {
            "nested-closed.fm"
        } else if phase >= 335 {
            "mixed-closed.fm"
        } else if matches!(phase, 311..=315 | 330) {
            "mixed-source.fm"
        } else if phase >= 316 {
            "mixed-placements.fm"
        } else if matches!(phase, 292..=299 | 306) {
            "cut-mixed.fm"
        } else if mixed {
            "cut-destination.fm"
        } else if phase >= 276 {
            "cut-family.fm"
        } else if matches!(phase, 255..=263 | 271) {
            "group-source.fm"
        } else if phase >= 264 {
            "group-transfer.fm"
        } else if phase >= 237 {
            "empty-review.fm"
        } else if matches!(phase, 221..=225 | 232) {
            "leaf-source.fm"
        } else if phase >= 226 {
            "leaf-destination.fm"
        } else if matches!(phase, 201..=209 | 216) {
            "clip-source.fm"
        } else if phase >= 210 {
            "clip-destination.fm"
        } else if phase < 38 {
            "clipboard.fm"
        } else if phase < 60 {
            "component-copy.fm"
        } else if !(112..182).contains(&phase) {
            "linked-clipboard.fm"
        } else {
            "embedded-clipboard.fm"
        };
        let path = self.path.with_file_name(name);
        let reaches = |x: f32| {
            self.app.objects.len() == 2
                && self.app.objects.iter().any(|o| {
                    o.bounds
                        .is_some_and(|[a, b]| a[0].abs() < 1e-5 && (b[0] - x).abs() < 1e-5)
                })
        };
        eprintln!(
            "clipboard {phase} items={} depth={}",
            self.app.objects.len(),
            self.app.edit_path.len()
        );
        if matches!(phase, 923 | 926 | 929 | 932) {
            let pick = self.app.part_selection.as_ref();
            eprintln!(
                "wrapper phase={phase} time={:?} selection={} rows={:?}",
                raw.time, self.app.selected.len(), pick.map(|p| (p.clicks, p.counts()))
            );
            if phase == 932 {
                // Ctrl-adding Room may reduce two complete picks to owner IDs.
                // Require the two original non-component roots and no partial rows.
                let whole: Vec<_> = self.app.outliner_groups.iter()
                    .filter(|r| r.depth == 0 && !r.component).collect();
                check(self.app.selected.len() == 2 && whole.len() == 2
                    && whole.iter().all(|r| self.app.selected.contains(&r.id))
                    && !self.app.local_selection()
                    && pick.is_none_or(|p| p.matches(&self.app.selected)
                        && p.counts() == [0, 4, 1] && p.parts().filter(|r| r.closed()).count() == 1),
                    "select the complete rectangle and Room without the root instance")?;
            } else {
                let clicks = ((phase - 920) / 3) as u8;
                check(self.app.selected.len() == 1 && pick.is_some_and(|p| {
                    p.matches(&self.app.selected) && p.clicks == clicks && !p.closed()
                        && p.counts() == if clicks == 1 { [0, 0, 1] } else { [0, 4, 1] }
                        && (clicks < 3 || p.whole)
                }), "check each click on the connected rectangle before grouping")?;
            }
        }
        if phase == 933 {
            check(self.app.objects.len() == 2, "no loose rim may remain outside the wrapper")?;
        }
        if phase == 976 {
            check(
                self.app.edit_path.len() == 1
                    && self.app.selected.len() == 1
                    && self.app.outliner_groups.iter().any(|r|
                        r.depth == 1 && r.name == "Room" && r.id == self.app.selected[0]),
                "pick Room alone before adding the direct instance with Ctrl",
            )?;
        }
        if matches!(phase, 119 | 123 | 127..=130 | 976 | 979) {
            eprintln!(
                "clipboard selection={} local={} has_clip={} definitions={:?}",
                self.app.selected.len(),
                self.app.local_selection(),
                self.app.current_clip().is_some(),
                self.app.outliner_groups.iter().map(|r| r.definition).collect::<Vec<_>>()
            );
        }
        match phase {
            0 | 35 | 38 | 57 | 60 | 84 | 109 | 112 | 135 | 152 | 179 | 182 | 198 | 201 | 210 | 218 | 221 | 226 | 234 | 237 | 252 | 255 | 264 | 273 | 276 | 289 | 292 | 300 | 308 | 311 | 316 | 332 | 335 | 365 | 381 | 400 | 427 | 430 | 465 | 483 | 486 | 527 | 530 | 564 | 567 | 654 | 657 | 674 | 686 | 689 | 712 | 715 | 736 | 763 | 766 | 780 | 792 | 795 | 818 | 821 | 839 | 842 | 860 | 863 | 881 | 884 | 913 | 916 | 950 | 960 | 963 | 983 | 986 | 1019 | 1022 | 1043 | 1046 | 1069 | 1072 | 1091 | 1094 | 1111 | 1114 | 1127 | 1130 | 1149 | 1163 | 1183 => {
                if matches!(phase, 0 | 38 | 60 | 112 | 201 | 210 | 221 | 226 | 237 | 255 | 264 | 276 | 292 | 300 | 311 | 316 | 335 | 430 | 486 | 530 | 567 | 657 | 715 | 766 | 795 | 821 | 842 | 863 | 884 | 916 | 963 | 986 | 1022 | 1046 | 1072 | 1094 | 1114 | 1130 | 1163) {
                    std::fs::File::create_new(&path)
                        .and_then(|mut file| file.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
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
            1164 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[4,3]},
                {"op":"rectangle","origin":[5,0,0],"size":[1,1]}
            ]}))?,
            1165 | 1184 => key(raw,Key::Num1,ctrl),
            1166 | 1185 => {
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
            }
            1167..=1169 | 1171..=1173 | 1193..=1195 => {
                let start=if phase>=1193 {1193} else if phase>=1171{1171}else{1167};
                self.pointer(raw,[2.,1.5,0.],[None,Some(true),Some(false)][usize::from(phase-start)])?;
            }
            1170 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,0,1]),"hide one loose face")?;
                key(raw,Key::H,ctrl);
            }
            1174 => {
                check(self.app.selected.is_empty() && self.app.part_selection.is_none(),"hidden face cannot be picked")?;
                check(self.app.enabled(Action::UnhideLast,ctx),"face hide history")?;
            }
            1175..=1177 | 1186..=1188 => {
                let start=if phase>=1186 {1186}else{1175};
                self.pointer(raw,[5.5,0.,0.],[None,Some(true),Some(false)][usize::from(phase-start)])?;
            }
            1178 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,1,0]),"hide one loose edge")?;
                key(raw,Key::H,ctrl);
            }
            1179 => check(self.app.selected.is_empty() && self.app.enabled(Action::UnhideLast,ctx),"new edge hide released its pick")?,
            1180 | 1196 => {
                if phase==1196 {check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,0,1]),"pick the restored face")?;}
                key(raw,Key::S,ctrl);
            }
            1181 | 1197 => self.app.run(ctx,Action::CloseProject),
            1189 => {
                check(self.app.part_selection.as_ref().is_none_or(|p|p.edges.is_empty()),"reopened hidden edge cannot be picked")?;
                check(!self.app.enabled(Action::UnhideLast,ctx) && self.app.enabled(Action::UnhideAll,ctx),"recover saved flags without a session history")?;
                key(raw,Key::H,ctrl|Modifiers::SHIFT);
            }
            1190 => {
                check(!self.app.enabled(Action::UnhideAll,ctx),"all active elements are visible")?;
                key(raw,Key::Z,ctrl);
            }
            1191 => {
                check(self.app.enabled(Action::UnhideAll,ctx),"undo simultaneous reveal")?;
                key(raw,Key::Y,ctrl);
            }
            1192 => check(!self.app.enabled(Action::UnhideAll,ctx),"redo simultaneous reveal")?,
            1131 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[4,3]},
                {"op":"rectangle","origin":[5,0,0],"size":[1,1]},
                {"op":"define_layer","name":"Roof"},
                {"op":"set_layer_state","name":"Roof","visible":false}
            ]}))?,
            1132 => key(raw,Key::Num1,ctrl),
            1133 if self.style_phase < 6 => {
                eprintln!("preset step {}", self.style_phase);
                match self.style_phase {
                    0 => {
                        self.app.run(ctx,Action::StyleLibrary);
                        self.app.edit(ctx,json!({"op":"style_apply","collection":"builtin","name":"Architectural"}));
                    }
                    1 => {
                        check(self.app.native_style().background==[1.;3],"apply architectural white")?;
                        self.app.edit(ctx,json!({"op":"style_mix","collection":"builtin","name":"Hidden line","category":"faces"}));
                    }
                    2 => {
                        check(self.app.viewport.face_mode()==formo_api::FaceMode::HiddenLine,"mix only faces")?;
                        key(raw,Key::Z,ctrl);
                    }
                    3 => {
                        check(self.app.viewport.face_mode()==formo_api::FaceMode::Textures && self.app.native_style().background==[1.;3],"undo only face mix")?;
                        key(raw,Key::Y,ctrl);
                    }
                    4 => {
                        check(self.app.viewport.face_mode()==formo_api::FaceMode::HiddenLine,"redo face mix")?;
                        let mut png=std::io::Cursor::new(Vec::new());
                        image::RgbaImage::from_pixel(8,3,image::Rgba([33u8,102,155,140])).write_to(&mut png,image::ImageFormat::Png).map_err(|e|e.to_string())?;
                        self.app.import_native_watermark(ctx,"Proof.png",png.get_ref());
                    }
                    _ => {
                        check(self.app.native_marks().stack.marks.len()==1,"import Plan watermark")?;
                        self.app.run(ctx,Action::ShowPanel(super::Panel::Display));
                    }
                }
                self.style_phase += 1;
                self.skip = 2;
                return Ok(());
            }
            1133 => {
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                self.app.edit(ctx,json!({"op":"modeling_aids","aids":{"show_guides":false,"section_cut_width":4.5,"color_by_layer":true}}));
            }
            1134 => self.app.edit(ctx,json!({"op":"section_place","point":[0,0,1],"normal":[0,0,1]})),
            1135 => {
                self.app.edit(ctx,json!({"op":"appearance_set","style":{"profile_width":3},
                    "shadow":{"enabled":true,"month":12,"day":2,"hour":0,"minute":30},
                    "fog":{"enabled":true,"distance":8.,"thickness":14.,"use_background":true}}));
                self.app.run(ctx,Action::NewScene);
            }
            1136 => raw.events.push(Event::Text("Plan".into())),
            1137 => key(raw,Key::Enter,Modifiers::NONE),
            1138 => {
                check(!self.app.viewport.modeling_aids().show_guides,"record hidden guides in Plan")?;
                check(self.app.views.len()==1 && self.app.views[0].name=="Plan","name the first scene")?;
                self.app.edit(ctx,json!({"op":"section_enable","id":1,"enabled":false}));
            }
            1139 => self.app.edit(ctx,json!({"op":"layer_visible","layer":"Roof","visible":true})),
            1140 => {
                self.app.run(ctx,Action::Isometric);
                self.app.run(ctx,Action::TwoPoint);
                check(self.app.objects.len()==2,"the plan contains both pads")?;
                self.app.edit(ctx,json!({"op":"object_hide","ids":[self.app.objects[1].id]}));
            }
            1141 => {
                check(self.app.enabled(Action::UnhideLast,ctx),"the last hide is available")?;
                self.app.run(ctx,Action::UnhideLast);
            }
            1142 | 1144 => {
                check(self.app.objects.iter().all(|o|!o.hidden),"show the second pad without changing layers")?;
                key(raw,Key::Z,ctrl);
            }
            1143 => {
                check(self.app.objects[1].hidden,"undo shows the last explicit hide in history")?;
                key(raw,Key::H,ctrl|Modifiers::SHIFT);
            }
            1145 if !self.app.viewport.modeling_aids().show_guides => {
                self.app.edit(ctx,json!({"op":"modeling_aids","aids":{"show_guides":true,"color_by_layer":false}}));
                return Ok(());
            }
            1145 if self.style_phase==6 => {
                self.app.edit(ctx,json!({"op":"style_mix","collection":"builtin","name":"Monochrome","category":"faces"}));
                self.style_phase += 1;
                return Ok(());
            }
            1145 if self.style_phase==7 => {
                check(self.app.native_marks().stack.marks.len()==1,"keep image through face mix")?;
                self.app.edit(ctx,json!({"op":"watermark_display","visible":false}));
                self.style_phase+=1;
                return Ok(());
            }
            1145 => {
                check(self.app.native_style().profile_width==3 && self.app.native_style().fog.enabled,"retain Plan edges and fog after mixing")?;
                self.app.edit(ctx,json!({"op":"appearance_set","style":{"profile_width":1,"sky":true},
                    "shadow":{"hour":9,"darkness":0.35},"fog":{"enabled":false}}));
                self.app.edit(ctx,json!({"op":"scene_add","name":"Street","camera":self.app.viewport.camera_pose()}));
            }
            1146 if self.style_phase==8 && self.app.animation.is_default() => {
                self.app.edit(ctx,json!({"op":"animation_settings","enabled":true,"transition":0.4,"pause":0.3}));
                return Ok(());
            }
            1146 | 1150 if matches!(self.style_phase,8|10) => {
                self.app.run(ctx,Action::ShowPanel(super::Panel::Scenes));
                self.style_phase+=1;
                self.skip=2;
                return Ok(());
            }
            1146 | 1150 if matches!(self.style_phase,9|11) => {
                check(self.app.views.len()==2,"both scene rows present")?;
                if !self.app.views.iter().all(|v|self.app.scene_thumbnail_ready(&v.id)) {
                    self.skip=2;
                    return Ok(());
                }
                check(self.app.objects[1].hidden && !self.app.native_marks().stack.visible,"keep Street when previewing Plan")?;
                eprintln!("scene thumbnails ready {phase}");
                self.style_phase+=1;
                self.app.run(ctx,Action::ShowPanel(super::Panel::Display));
                self.skip=2;
                if phase==1146 {key(raw,Key::S,ctrl);}else{return Ok(());}
            }
            1146 | 1160 => {
                if phase==1160 {check(self.app.selected.is_empty() && self.app.hidden_selection.is_empty(),"a restored face never promotes to the whole pad")?;}
                key(raw,Key::S,ctrl);
            }
            1147 | 1161 => self.app.run(ctx,Action::CloseProject),
            1150 if (12..=16).contains(&self.style_phase) => {
                let (shown,paused)=self.app.playback_status();
                let first=self.app.current_view.as_ref().unwrap_or(&self.app.views[0].id);
                match self.style_phase{
                    12=>{
                        check(self.app.animation.enabled && self.app.animation.transition==0.4 && self.app.animation.pause==0.3,"reopen scene playback settings")?;
                        self.app.run(ctx,Action::ShowPanel(super::Panel::Scenes));
                        if !self.app.animation_panel_open(){self.app.toggle_animation_panel();}
                        self.app.start_scene_preview(ctx,false);
                    }
                    13=>{
                        if shown.is_none(){return Ok(());}
                        check(shown==Some(first.as_str()),"preview begins on active scene")?;
                        key(raw,Key::Space,Modifiers::NONE);
                    }
                    14=>{
                        check(paused && shown==Some(first.as_str()),"pause preview")?;
                        key(raw,Key::Space,Modifiers::NONE);
                    }
                    15=>{
                        check(!paused && self.app.preview_active(),"resume preview")?;
                        if shown==Some(first.as_str()){return Ok(());}
                        check(shown.is_some() && self.app.objects[1].hidden && !self.app.native_marks().stack.visible,"preview the other scene without editing Street")?;
                        key(raw,Key::Escape,Modifiers::NONE);
                    }
                    _=>{
                        check(shown.is_none() && !self.app.preview_active() && self.app.scene_playback_source().is_none(),"Escape returns to live viewport")?;
                        self.app.toggle_animation_panel();
                        self.app.run(ctx,Action::ShowPanel(super::Panel::Display));
                        eprintln!("scene preview pause resume escape passed");
                    }
                }
                self.style_phase+=1;
                self.skip=1;
                return Ok(());
            }
            1150 | 1154 | 1159 => {
                check(!self.app.native_marks().stack.visible && self.app.native_marks().images.len()==1,"Street retains a hidden watermark")?;
                let aids = self.app.viewport.modeling_aids();
                check(aids.show_guides && !aids.color_by_layer && aids.section_cut_width == 4.5,"restore Street aids and preserve cut width")?;
                check(self.app.views.len()==2 && self.app.layers.iter().any(|l|l.name=="Roof" && l.visible),"reopen or undo the plan")?;
                check(self.app.objects.len()==2 && !self.app.objects[0].hidden && self.app.objects[1].hidden,"Street hides only the second pad")?;
                if phase==1154 { key(raw,Key::Y,ctrl); } else {
                    check(self.app.viewport.face_mode()==formo_api::FaceMode::Monochrome && self.app.native_style().sky, "restore street style in the pane")?;
                    let style=self.app.viewport.rendered_style().ok_or("street render settings")?;
                    check(!style.fog_enabled && style.shadow_vector.is_some_and(|v|v[2]>0.) && style.shadow_darkness==0.35,"restore daytime shadow after reopening")?;
                    if phase==1159 {
                        check(self.app.viewport.camera_pose().lens.two_point,"restore two-point projection")?;
                        check(self.app.hidden_selection.is_empty() && self.app.part_selection.is_none(),"retire the local pick when hiding the pad")?;
                    }
                    let id=self.app.views[0].id.clone();
                    self.app.show_scene(ctx,&id);
                }
            }
            1151 | 1155 => {
                check(self.app.native_marks().stack.visible && self.app.native_marks().stack.marks.first().is_some_and(|m|m.name=="Proof"),"Plan restores watermark")?;
                check(self.app.native_style().background==[1.;3] && self.app.native_style().front_color==[1.;3],"preset colors after FM reopen")?;
                let aids = self.app.viewport.modeling_aids();
                check(!aids.show_guides && aids.color_by_layer && aids.section_cut_width == 4.5,"restore Plan aids")?;
                check(!self.app.viewport.perspective() && self.app.layers.iter().any(|l|l.name=="Roof" && !l.visible),"restore the plan")?;
                check(self.app.objects.len()==2 && self.app.objects.iter().all(|o|!o.hidden),"Plan shows both pads")?;
                check(self.app.viewport.face_mode()==formo_api::FaceMode::HiddenLine && self.app.native_style().profile_width==3 && !self.app.native_style().sky, "restore plan style and retain it across undo and redo")?;
                let style=self.app.viewport.rendered_style().ok_or("plan render settings")?;
                check(style.fog_enabled && style.shadow_vector.is_none() && [style.fog_start,style.fog_end]==[8.,22.],"restore fog and suppress nighttime shadows")?;
                if phase==1155 { self.pointer(raw,[5.5,0.5,0.],None)?; }
            }
            1156 | 1157 => self.pointer(raw,[5.5,0.5,0.],Some(phase==1156))?,
            1158 => {
                check(self.app.local_selection(),"pick a loose face before changing scenes")?;
                let id=self.app.views[1].id.clone();
                self.app.show_scene(ctx,&id);
            }
            1152 => {}
            1153 => key(raw,Key::Z,ctrl),
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[{"op":"rectangle","size":[2,2]}]}),
            )?,
            2 => key(raw, Key::Num1, ctrl),
            3 => key(raw, Key::Z, Modifiers::SHIFT),
            4 => key(raw, Key::A, ctrl),
            5 => key(raw, Key::G, ctrl),
            6 => key(raw, Key::C, ctrl),
            7 => {
                check(
                    self.app.can_paste_in_place(),
                    "group paste in place unavailable",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            8 => {
                check(
                    self.app.objects.len() == 2
                        && self.app.outliner_groups.len() == 4
                        && self.app.selected.as_slice() == [self.app.objects[1].id.as_str()],
                    "paste in place must select only the independent group copy",
                )?;
                key(raw, Key::Z, ctrl);
            }
            9 => {
                check(self.app.objects.len() == 1, "group paste undo")?;
                key(raw, Key::A, ctrl);
            }
            10 => check(self.app.selected.len() == 1, "group reselection")?,
            11 => self.app.run(ctx, Action::EnterGroup),
            12..=14 => {
                check(self.app.edit_path.len() == 1, "group did not open")?;
                self.pointer(
                    raw,
                    [1., 1., 0.],
                    [None, Some(true), Some(false)][usize::from(phase - 12)],
                )?;
            }
            15 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.faces.len() == 1),
                    "expected one member face",
                )?;
                key(raw, Key::X, ctrl);
            }
            16 => {
                check(
                    matches!(self.app.dialog, Some(super::actions::Dialog::Remove(_)))
                        && self.app.current_clip().is_none(),
                    "cut must wait for confirmation",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            17 => {
                check(
                    self.app.dialog.is_none()
                        && self.app.current_clip().is_none()
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.faces.len() == 1),
                    "cancelling a cut must keep the face and clipboard intact",
                )?;
                key(raw, Key::C, ctrl);
            }
            18 => self.app.run(ctx, Action::LeaveGroup),
            19 => {
                check(
                    self.app.edit_path.is_empty() && self.app.can_paste_in_place(),
                    "lost the clipboard after leaving the group",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            20 => {
                check(
                    self.app.objects.len() == 2 && self.app.selected.len() == 1,
                    "paste should create one selected object",
                )?;
                key(raw, Key::Z, ctrl);
            }
            21 => {
                check(
                    self.app.objects.len() == 1,
                    "undo should leave the original group",
                )?;
                key(raw, Key::Y, ctrl);
            }
            22 => {
                check(self.app.objects.len() == 2, "redo should restore the paste")?;
                key(raw, Key::V, ctrl);
            }
            23 => {
                check(self.app.paste_pending, "missing paste cursor")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            24 => {
                check(
                    !self.app.paste_pending && self.app.objects.len() == 2,
                    "paste cancellation",
                )?;
                key(raw, Key::V, ctrl);
            }
            25..=27 => {
                self.pointer(
                    raw,
                    [2., 0., 0.],
                    [None, Some(true), Some(false)][usize::from(phase - 25)],
                )?;
            }
            28 => {
                check(
                    self.app.array_seed.is_some() && reaches(4.),
                    "pasted face did not weld",
                )?;
                raw.events.push(Event::Text("3x".into()));
            }
            29 => key(raw, Key::Enter, Modifiers::NONE),
            30 => {
                check(
                    reaches(8.),
                    "cross-scope array did not extend the welded row",
                )?;
                key(raw, Key::Z, ctrl);
            }
            31 => {
                check(reaches(4.), "array undo should retain only the first paste")?;
                key(raw, Key::Y, ctrl);
            }
            32 => {
                check(reaches(8.), "array redo")?;
                key(raw, Key::S, ctrl);
            }
            33 | 36 => {
                check(
                    !self.app.dirty
                        && self.app.document_path.as_ref() == Some(&path)
                        && self.app.objects.len() == 2
                        && self.app.outliner_groups.len() == 3
                        && reaches(8.),
                    "paste file contents",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            39 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","as":"panel","size":[2,2]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
                ]}),
            )?,
            40 => key(raw, Key::Num1, ctrl),
            41 => key(raw, Key::Z, Modifiers::SHIFT),
            42..=44 | 46..=48 => {
                if phase >= 46 {
                    check(
                        self.app.edit_instances == Some(2),
                        "second component did not open",
                    )?;
                }
                self.pointer(
                    raw,
                    [5., 1., 0.],
                    [None, Some(true), Some(false)][usize::from((phase - 42) % 4)],
                )?;
            }
            45 => self.app.run(ctx, Action::EnterGroup),
            49 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.faces.len() == 1),
                    "expected one component face",
                )?;
                key(raw, Key::C, ctrl);
            }
            50 => self.app.run(ctx, Action::LeaveGroup),
            51 => key(raw, Key::V, ctrl | Modifiers::ALT),
            52 => {
                check(
                    self.app.objects.len() == 3 && self.app.selected.len() == 1,
                    "select pasted component face",
                )?;
                key(raw, Key::Z, ctrl);
            }
            53 => {
                check(self.app.objects.len() == 2, "undo component face paste")?;
                key(raw, Key::Y, ctrl);
            }
            54 => key(raw, Key::S, ctrl),
            55 | 58 => {
                check(
                    !self.app.dirty
                        && self.app.document_path.as_ref() == Some(&path)
                        && self.app.objects.len() == 3
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.component)
                            .count()
                            == 2
                        && self.app.objects[2].bounds == self.app.objects[1].bounds
                        && self.app.objects[2].bounds != self.app.objects[0].bounds,
                    "component copy lost its world placement or instance identity",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            61 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"panel","size":[1,1]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]},
                {"op":"place_assembly","name":"Hall","children":[{"op":"instance","target":{"ref":"panel"},"origin":[7,0,0]}]}
            ]}))?,
            62 => key(raw, Key::Num1, ctrl),
            63 => key(raw, Key::Z, Modifiers::SHIFT),
            64..=66 | 68..=70 | 73..=75 => {
                let (start, at) = match phase {
                    64..=66 => (64, [2.5, 0.5, 0.]),
                    68..=70 => (68, [7.5, 0.5, 0.]),
                    _ => (73, [4., 0., 0.]),
                };
                self.pointer(
                    raw,
                    at,
                    [None, Some(true), Some(false)][usize::from(phase - start)],
                )?;
            }
            67 => key(raw, Key::C, ctrl),
            71 => self.app.run(ctx, Action::EnterGroup),
            72 => {
                check(
                    self.app.edit_path.len() == 1 && self.app.objects.len() == 1,
                    "open independent assembly",
                )?;
                key(raw, Key::V, ctrl);
            }
            76 => {
                check(
                    self.app.objects.len() == 2 && self.app.array_seed.is_some(),
                    "place shared child",
                )?;
                raw.events.push(Event::Text("2x".into()));
            }
            77 => key(raw, Key::Enter, Modifiers::NONE),
            78 => {
                check(
                    self.app.objects.len() == 3
                        && self.app.objects.iter().all(|o| o.bounds.is_some_and(|[lo, _]| lo[1] == 0.)),
                    "array of nested instances drifted off the zero axis",
                )?;
                key(raw, Key::Z, ctrl);
            }
            79 => {
                check(self.app.objects.len() == 2, "undo nested array")?;
                key(raw, Key::Y, ctrl);
            }
            80 => {
                check(self.app.objects.len() == 3, "redo nested array")?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            81 => key(raw, Key::S, ctrl),
            82 | 85 => {
                let groups = &self.app.outliner_groups;
                check(
                    !self.app.dirty
                        && self.app.document_path.as_ref() == Some(&path)
                        && self.app.objects.len() == 3
                        && groups.len() == 6
                        && groups[0].definition.is_some()
                        && groups
                            .iter()
                            .filter(|g| g.component && g.definition == groups[0].definition)
                            .count()
                            == 5
                        && groups
                            .iter()
                            .filter(|g| g.depth == 1 && g.component)
                            .count()
                            == 3,
                    "missing shared instances after nested paste",
                )?;
                if phase == 82 {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            86 => key(raw, Key::Num1, ctrl),
            87 => key(raw, Key::Z, Modifiers::SHIFT),
            88..=90 | 92..=94 | 97..=99 => {
                let start = if phase < 91 {88} else if phase < 95 {92} else {97};
                self.pointer(raw, [4.5, 0.5, 0.], [None, Some(true), Some(false)][usize::from(phase-start)])?;
            }
            91 | 95 => self.app.run(ctx, Action::EnterGroup),
            96 => {
                check(self.app.edit_path.len()==2 && self.app.edit_instances == Some(5), "open nested instance with all five peers")?;
                key(raw, Key::P, Modifiers::NONE);
            }
            100 => raw.events.push(Event::Text("500mm".into())),
            101 => key(raw, Key::Enter, Modifiers::NONE),
            102 | 103 => self.app.run(ctx, Action::LeaveGroup),
            104 | 105 | 106 | 107 | 110 => {
                let height=if phase==105 {0.} else {0.5};
                check(self.app.edit_path.is_empty() && self.app.objects.len()==3 &&
                    self.app.objects.iter().all(|o|o.bounds.is_some_and(|[_,hi]| hi[2]==height)),
                    "shared height after nested push, history and reopen")?;
                match phase {
                    104 => key(raw, Key::Z, ctrl),
                    105 => key(raw, Key::Y, ctrl),
                    106 => key(raw, Key::S, ctrl),
                    _ => {
                        check(!self.app.dirty && self.app.document_path.as_ref()==Some(&path),"save edited nested family")?;
                        self.app.run(ctx, Action::CloseProject);
                    }
                }
            }
            113 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"a","size":[1,1]},
                {"op":"make_component","target":{"ref":"a"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]},
                    {"op":"instance","target":{"ref":"a"},"origin":[4,0,0]}
                ]}
            ]}))?,
            114 => key(raw, Key::Num1, ctrl),
            115 => key(raw, Key::Z, Modifiers::SHIFT),
            116..=118 | 120..=122 | 124..=126 => {
                let (start,x)=match phase {
                    116..=118 =>(116,0.5),
                    120..=122 =>(120,4.5),
                    _ =>(124,4.5)
                };
                self.pointer(raw,[x,0.5,0.],[None, Some(true), Some(false)][usize::from(phase-start)])?;
            }
            119 => self.app.run(ctx,Action::MakeUnique),
            123 => self.app.run(ctx,Action::EnterGroup),
            127 => {
                check(
                    self.app.edit_path.len() == 1
                        && self.app.selected.len() == 1
                        && self.app.outliner_groups.get(3).is_some_and(|r|
                            r.depth == 1 && r.component && r.id == self.app.selected[0])
                        && self.app.enabled(Action::Copy, ctx),
                    "pick the second inner instance before copying it to the root",
                )?;
                key(raw,Key::C,ctrl);
            }
            128 => self.app.run(ctx,Action::LeaveGroup),
            129 => key(raw,Key::V,ctrl | Modifiers::ALT),
            130 | 132 | 136 => {
                let groups=&self.app.outliner_groups;
                check(groups.len()==5 && groups[0].definition!=groups[2].definition &&
                    groups[2].definition.is_some() && groups[2].definition==groups[3].definition &&
                    groups[2].definition==groups[4].definition,
                    "root paste should share only the two nested originals")?;
                match phase {
                    130 =>key(raw,Key::Z,ctrl),
                    132 =>key(raw,Key::S,ctrl),
                    // This selector ends at the first reopen. The full
                    // suite continues cutting and pasting in this project.
                    136 if !self.suites.includes("clipboard") => self.app.run(ctx, Action::CloseProject),
                    _ => {}
                }
            }
            131 => {
                check(self.app.outliner_groups.len()==4,"undo the first public instance")?;
                key(raw,Key::Y,ctrl);
            }
            133 => {
                check(!self.app.dirty && self.app.document_path.as_ref()==Some(&path),"save reconnected instance")?;
                self.app.run(ctx,Action::CloseProject);
            }
            137 if !self.suites.includes("clipboard") => check(
                self.app.document_path.as_ref() == Some(&self.path)
                    && self.app.objects.is_empty()
                    && self.app.current_clip().is_none(),
                "root paste diagnosis returned to the empty seed",
            )?,
            137 => key(raw, Key::Num1, ctrl),
            138 => key(raw, Key::Z, Modifiers::SHIFT),
            139..=141 => self.pointer(
                raw,
                [2.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(phase - 139)],
            )?,
            142 | 144 => key(raw, Key::X, ctrl),
            143 => {
                check(
                    matches!(self.app.dialog, Some(super::actions::Dialog::Remove(_)))
                        && self.app.outliner_groups.len() == 5,
                    "review group members before cutting",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            145 => {
                let Some(super::actions::Dialog::Remove(mut state)) = self.app.dialog.take() else {
                    return Err("missing group cut confirmation".into());
                };
                self.app.submit_removal(ctx, &mut state);
            }
            146 | 148 => {
                check(self.app.outliner_groups.len() == 2, "cut only the nested pair")?;
                if phase == 146 {
                    key(raw, Key::Z, ctrl);
                } else {
                    key(raw, Key::V, ctrl | Modifiers::ALT);
                }
            }
            147 => {
                check(self.app.outliner_groups.len() == 5, "undo nested group cut")?;
                key(raw, Key::Y, ctrl);
            }
            149 | 153 => {
                let groups = &self.app.outliner_groups;
                check(
                    groups.len() == 5 && groups[1].definition.is_some()
                        && groups[0].definition != groups[1].definition
                        && groups[3].definition == groups[1].definition
                        && groups[4].definition == groups[1].definition,
                    "pasted group must reuse only the surviving original",
                )?;
                if phase == 149 {
                    key(raw, Key::S, ctrl);
                }
            }
            150 => {
                check(!self.app.dirty && self.app.document_path.as_ref() == Some(&path),
                    "save pasted group")?;
                self.app.run(ctx, Action::CloseProject);
            }
            154 => key(raw, Key::Num1, ctrl),
            155 => key(raw, Key::Z, Modifiers::SHIFT),
            156..=158 | 160..=162 | 164..=166 => {
                let start = if phase < 159 { 156 } else if phase < 163 { 160 } else { 164 };
                self.pointer(
                    raw,
                    [2.5, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(phase - start)],
                )?;
            }
            159 | 163 => self.app.run(ctx, Action::EnterGroup),
            167 | 169 => {
                check(
                    self.app.edit_instances == Some(3)
                        && self.app.part_selection.as_ref().is_some_and(|p| p.faces.len() == 1),
                    "pick one linked face for cutting",
                )?;
                key(raw, Key::X, ctrl);
            }
            168 => {
                check(matches!(self.app.dialog, Some(super::actions::Dialog::Remove(_)))
                    && !self.app.dirty, "review cut across three instances")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            170 => {
                let Some(super::actions::Dialog::Remove(mut state)) = self.app.dialog.take() else {
                    return Err("missing component cut confirmation".into());
                };
                self.app.submit_removal(ctx, &mut state);
            }
            171 if self.restore_phase < 5 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(), self.app.modeling.revision().unwrap(), None,
                )?;
                let file = Document::from_fm(&bytes).map_err(|e| e.message)?;
                let drawing = file.drawing(&mut DrawingCache::default()).map_err(|e| e.message)?;
                let item = drawing.items.iter().find(|r| Some(&r.object.id)==self.app.python_console.edit_ids.last())
                    .ok_or("missing open component")?;
                let index = item.definition.ok_or("missing shared definition")?;
                let mesh = &drawing.definitions[index];
                check(self.app.edit_instances == Some(3)
                    && drawing.items.iter().filter(|r| r.definition == Some(index)).count() == 3
                    && mesh.edges().len() == 4 && mesh.face_count() == usize::from(self.restore_phase % 2),
                    "restore the shared face in place without duplicating its perimeter")?;
                match self.restore_phase {
                    0 => key(raw, Key::V, ctrl | Modifiers::ALT),
                    1 | 3 => key(raw, Key::Z, ctrl),
                    2 => key(raw, Key::Y, ctrl),
                    _ => self.app.run(ctx, Action::LeaveGroup),
                }
                self.restore_phase += 1;
                if self.restore_phase < 5 {
                    self.skip = 2;
                    return Ok(());
                }
            }
            172 => self.app.run(ctx, Action::LeaveGroup),
            173 => {
                check(self.app.dirty && self.app.can_paste_in_place(), "leave with one independent face")?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            174 | 176 | 180 => {
                let groups = &self.app.outliner_groups;
                check(
                    groups.len() == 6 && !groups[5].component && self.app.objects.len() == 4
                        && self.app.objects[3].bounds.is_some_and(|[lo,hi]| lo[0] == 2. && hi[0] == 3.),
                    "paste only the picked component face at its original position",
                )?;
                match phase {
                    174 => key(raw, Key::Z, ctrl),
                    176 => key(raw, Key::S, ctrl),
                    _ => self.app.run(ctx, Action::CloseProject),
                }
            }
            175 => {
                check(self.app.objects.len() == 3, "undo the extracted face")?;
                key(raw, Key::Y, ctrl);
            }
            177 => {
                check(!self.app.dirty && self.app.document_path.as_ref() == Some(&path), "save cut face")?;
                self.app.run(ctx, Action::CloseProject);
            }
            183 => key(raw, Key::Num1, ctrl),
            184 => key(raw, Key::Z, Modifiers::SHIFT),
            185..=187 => self.pointer(
                raw,
                [2.5, 0.5, 0.5],
                [None, Some(true), Some(false)][usize::from(phase - 185)],
            )?,
            188 | 190 => key(raw, Key::X, ctrl),
            189 => {
                check(matches!(self.app.dialog, Some(super::actions::Dialog::Remove(_)))
                    && !self.app.dirty, "review a single component copy")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            191 => {
                let Some(super::actions::Dialog::Remove(mut state)) = self.app.dialog.take() else {
                    return Err("missing instance cut confirmation".into());
                };
                self.app.submit_removal(ctx, &mut state);
            }
            192 | 194 => {
                check(self.app.objects.len() == 2 && self.app.outliner_groups.len() == 5,
                    "keep the owner and three nested instances")?;
                if phase == 192 {
                    key(raw, Key::V, ctrl | Modifiers::ALT);
                } else {
                    key(raw, Key::Y, ctrl);
                }
            }
            193 | 195 | 199 => {
                let groups = &self.app.outliner_groups;
                check(self.app.objects.len() == 3 && groups.len() == 6
                    && groups[0].definition.is_some()
                    && groups.iter().filter(|g|g.component && g.definition == groups[0].definition).count() == 5
                    && self.app.objects[2].bounds.is_some_and(|[lo,hi]|lo[0] == 2. && hi[2] == 0.5),
                    "paste a whole component instance and keep its definition")?;
                match phase {
                    193 => key(raw, Key::Z, ctrl),
                    195 => key(raw, Key::S, ctrl),
                    _ => self.app.run(ctx, Action::CloseProject),
                }
            }
            196 => {
                check(!self.app.dirty && self.app.document_path.as_ref() == Some(&path), "save returned copy")?;
                self.app.run(ctx, Action::CloseProject);
            }
            202 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[2,1]}
            ]}))?,
            203 | 214 => key(raw, Key::S, ctrl),
            204 => key(raw, Key::Num1, ctrl),
            205 => key(raw, Key::Z, Modifiers::SHIFT),
            206..=208 => self.pointer(
                raw, [1., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(phase - 206)],
            )?,
            209 => key(raw, Key::C, ctrl),
            211 => {
                check(
                    self.app.objects.is_empty() && !self.app.dirty && self.app.can_paste_in_place(),
                    "preserve independent clipboard without changing the newly opened project",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            212 => {
                check(self.app.objects.len() == 1 && self.app.dirty, "explicit cross-project paste")?;
                key(raw, Key::Z, ctrl);
            }
            213 => {
                check(self.app.objects.is_empty(), "undo destination only")?;
                key(raw, Key::Y, ctrl);
            }
            215 | 216 | 219 => {
                check(
                    self.app.document_path.as_ref() == Some(&path) && !self.app.dirty
                        && self.app.objects.len() == 1
                        && self.app.objects[0].bounds.is_some_and(|[lo,hi]| lo == [0.;3] && hi == [2.,1.,0.]),
                    "source and destination remain separate documents after reopening",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            222 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}
            ]}))?,
            223 | 230 => key(raw, Key::S, ctrl),
            224 => key(raw, Key::A, ctrl),
            225 => key(raw, Key::C, ctrl),
            227 => {
                check(self.app.objects.is_empty() && self.app.can_paste_in_place(), "transfer whole component selection")?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            228 => {
                check(self.app.objects.len() == 2 && self.app.dirty, "import one local family")?;
                key(raw, Key::Z, ctrl);
            }
            229 => {
                check(self.app.objects.is_empty(), "undo both instances together")?;
                key(raw, Key::Y, ctrl);
            }
            231 | 232 | 235 => {
                let groups = &self.app.outliner_groups;
                check(self.app.document_path.as_ref() == Some(&path) && !self.app.dirty
                    && groups.len() == 2 && groups[0].definition.is_some()
                    && groups.iter().all(|g|g.component && g.definition == groups[0].definition),
                    "retain a local shared definition after transfer and reopen")?;
                self.app.run(ctx, Action::CloseProject);
            }
            238 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[1,1]}
            ]}))?,
            239 | 242 => key(raw, Key::A, ctrl),
            240 => key(raw, Key::G, ctrl),
            241 => self.app.run(ctx, Action::EnterGroup),
            243 | 245 => {
                check(self.app.edit_path.len() == 1 && self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,4,1]), "select the entire open member as editable edges and faces")?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            244 => {
                check(matches!(self.app.dialog, Some(super::actions::Dialog::Remove(_))), "review group removal before cancelling")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            246 => {
                let Some(super::actions::Dialog::Remove(mut state))=self.app.dialog.take() else {
                    return Err("missing entire group review".into());
                };
                self.app.submit_removal(ctx,&mut state);
            }
            247 | 249 => {
                check(self.app.objects.is_empty() && self.app.edit_path.is_empty(), "remove the reviewed group and exit")?;
                key(raw, if phase==247 {Key::Z} else {Key::S},ctrl);
            }
            248 => {
                check(self.app.objects.len()==1 && self.app.outliner_groups.len()==2, "undo restores the original hierarchy")?;
                key(raw, Key::Y,ctrl);
            }
            250 | 253 => {
                check(self.app.objects.is_empty() && self.app.document_path.as_ref()==Some(&path) && !self.app.dirty,"save and reopen after removing the last member")?;
                self.app.run(ctx,Action::CloseProject);
            }
            256 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]},
                    {"op":"instance","target":{"ref":"p"},"origin":[4,0,0]}
                ]}
            ]}))?,
            257 => key(raw,Key::S,ctrl),
            258 => key(raw,Key::Num1,ctrl),
            259 => key(raw,Key::Z,Modifiers::SHIFT),
            260..=262 => self.pointer(raw,[2.5,0.5,0.],[None,Some(true),Some(false)][usize::from(phase-260)])?,
            263 => {
                check(self.app.selected.len()==1,"pick one ordinary group with two instances")?;
                key(raw,Key::C,ctrl);
            }
            265 => key(raw,Key::V,ctrl | Modifiers::ALT),
            266 | 269 | 274 => {
                let rows=&self.app.outliner_groups;
                check(self.app.objects.len()==1 && rows.len()==3 && rows[1].definition.is_some()
                    && rows[1].component && rows[2].component && rows[1].definition==rows[2].definition,
                    "share one local definition in the destination group")?;
                match phase {
                    266 => key(raw,Key::Delete,Modifiers::NONE),
                    269 => key(raw,Key::S,ctrl),
                    _ => self.app.run(ctx,Action::CloseProject),
                }
            }
            267 => {
                let Some(super::actions::Dialog::Remove(mut state))=self.app.dialog.take() else {
                    return Err("missing review of imported instances".into());
                };
                self.app.submit_removal(ctx,&mut state);
            }
            268 => {
                check(self.app.objects.is_empty(),"remove reviewed group without a root definition")?;
                key(raw,Key::Z,ctrl);
            }
            270 | 271 => {
                check(self.app.document_path.as_ref()==Some(&path) && !self.app.dirty
                    && self.app.objects.len()==if phase==270 {1} else {2},
                    "independent group transfer and original project")?;
                self.app.run(ctx,Action::CloseProject);
            }
            336..=363 | 366..=379 | 382..=398 | 401..=425 | 428 | 431..=463 | 466..=481 | 484 | 487..=525 | 528 | 531..=562 | 565 | 568..=652 | 655 | 658..=672 | 675..=684 | 687 | 690..=710 | 713 | 716..=734 | 737..=761 | 764 | 767..=778 | 781..=790 | 793 | 796..=816 | 819 | 822..=837 | 840 | 843..=858 | 861 | 864..=879 | 882 | 885..=911 | 914 | 917..=948 | 951..=958 | 961 | 964..=981 | 984 | 987..=1017 | 1020 | 1023..=1041 | 1044 | 1047..=1067 | 1070 | 1073..=1089 | 1092 | 1095..=1109 | 1112 | 1115..=1125 | 1128 => self.mixed_selection_cycle(ctx,raw,phase)?,
            312 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","as":"p","size":[1,1],"origin":[0,3,0]},
                {"op":"make_component","target":{"ref":"p"}}
            ]}))?,
            313 => key(raw,Key::S,ctrl),
            314 => key(raw,Key::A,ctrl),
            315 => {
                check(self.app.selected.len()==2 && !self.app.local_selection(),"select whole geometry and a component")?;
                key(raw,Key::C,ctrl);
            }
            317 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[1,1]}
            ]}))?,
            318 => key(raw,Key::Num1,ctrl),
            319 => key(raw,Key::Z,Modifiers::SHIFT),
            320 => key(raw,Key::V,ctrl),
            321..=323 => {
                self.pointer(raw,[1.,0.,0.],[None,Some(true),Some(false)][usize::from(phase-321)])?;
            }
            324 | 327 => {
                check(self.app.objects.len()==2 && self.app.outliner_groups.iter().filter(|r|r.component).count()==1,"weld only the loose root on paste")?;
                if phase==324 {raw.events.push(Event::Text("2x".into()));} else {key(raw,Key::Y,ctrl);}
            }
            325 => key(raw,Key::Enter,Modifiers::NONE),
            326 | 328 | 333 => {
                let members: Vec<_> = self.app.outliner_groups.iter().filter(|r|r.component).collect();
                check(self.app.objects.len()==3 && members.len()==2 && members[0].definition.is_some()
                    && members[0].definition==members[1].definition,"retain component links after welding loose copies")?;
                match phase {
                    326=>key(raw,Key::Z,ctrl),
                    328=>key(raw,Key::S,ctrl),
                    _=>self.app.run(ctx,Action::CloseProject),
                }
            }
            329 | 330 => {
                check(!self.app.dirty && self.app.document_path.as_ref()==Some(&path)
                    && self.app.objects.len()==if phase==329 {3} else {2},"keep the source and pasted array separate")?;
                self.app.run(ctx,Action::CloseProject);
            }
            293 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]},
                    {"op":"instance","target":{"ref":"p"},"origin":[4,0,0]}
                ]}
            ]}))?,
            277 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}
            ]}))?,
            278 | 294 => key(raw,Key::A,ctrl),
            279 | 281 | 295 | 297 => {
                check(self.app.selected.len()==2 && self.app.enabled(Action::Cut,ctx),"review the two remaining instances")?;
                key(raw,Key::X,ctrl);
            }
            280 | 296 => {
                check(matches!(self.app.dialog,Some(super::actions::Dialog::Remove(_))),"wait for explicit cut confirmation")?;
                key(raw,Key::Escape,Modifiers::NONE);
            }
            282 | 298 => {
                let Some(super::actions::Dialog::Remove(mut state))=self.app.dialog.take() else {
                    return Err("missing whole family review".into());
                };
                self.app.submit_removal(ctx,&mut state);
            }
            299 => {
                check(self.app.objects.is_empty() && self.app.can_paste_in_place(), "cut the whole reviewed tree")?;
                key(raw,Key::S,ctrl);
            }
            306 => {
                check(self.app.document_path.as_ref()==Some(&path) && !self.app.dirty && self.app.objects.is_empty(),"save the empty source independently")?;
                self.app.run(ctx,Action::CloseProject);
            }
            283 | 285 | 301 | 303 => {
                check(self.app.objects.is_empty() && self.app.can_paste_in_place(),"retain the detached definition")?;
                if matches!(phase,283|301) { key(raw,Key::V,ctrl | Modifiers::ALT); } else {key(raw,Key::Y,ctrl);}
            }
            284 | 286 | 290 | 302 | 304 | 309 => {
                let rows=&self.app.outliner_groups;
                let linked:Vec<_>=rows.iter().filter(|r| r.component).collect();
                check(self.app.objects.len()==2 && linked.len()==if mixed {3} else {2}
                    && linked[0].definition.is_some() && linked.iter().all(|r|r.definition==linked[0].definition)
                    && linked.iter().filter(|r|r.depth>0).count()==if mixed {2} else {0},
                    "restore all placements of a single definition")?;
                match phase {
                    284|302=>key(raw,Key::Z,ctrl),
                    286|304=>key(raw,Key::S,ctrl),
                    _=>self.app.run(ctx,Action::CloseProject),
                }
            }
            287 | 305 => {
                check(!self.app.dirty && self.app.document_path.as_ref()==Some(&path),"save the pasted family")?;
                self.app.run(ctx,Action::CloseProject);
            }
            34 | 37 | 56 | 59 | 83 | 108 | 111 | 134 | 151 | 178 | 181 | 197 | 200 | 217 | 220 | 233 | 236 | 251 | 254 | 272 | 275 | 288 | 291 | 307 | 310 | 331 | 334 | 364 | 380 | 399 | 426 | 429 | 464 | 482 | 485 | 526 | 529 | 563 | 566 | 653 | 656 | 673 | 685 | 688 | 711 | 714 | 735 | 762 | 765 | 779 | 791 | 794 | 817 | 820 | 838 | 841 | 859 | 862 | 880 | 883 | 912 | 915 | 949 | 959 | 962 | 982 | 985 | 1018 | 1021 | 1042 | 1045 | 1068 | 1071 | 1090 | 1093 | 1110 | 1113 | 1126 | 1129 | 1148 | 1162 | 1182 | 1198 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty()
                        && self.app.current_clip().is_none(),
                    "paste must not leak between projects",
                )?;
                // Only completed file groups followed by a new fixture may
                // renew the 90 s watchdog. Keep suite_start for total time.
                if phase == 566
                    || self.software_adapter
                        && matches!(phase, 111 | 220 | 334 | 429 | 485 | 656 | 765 | 862 | 962 | 1045)
                {
                    eprintln!(
                        "clipboard checkpoint after {} steps in {:?}",
                        phase + 1,
                        self.suite_start.elapsed()
                    );
                    self.clipboard_checkpoint = Some(Instant::now());
                }
            }
            _ => unreachable!(),
        }
        self.clipboard_phase += 1;
        // Keep press and release on consecutive frames for the subgroup
        // and Ctrl-sibling picks, even when a background frame is slow.
        // The wrapper triple-click needs the move frames between successive
        // clicks too. Nine padded frames can exceed the normal click interval.
        self.skip = if matches!(phase, 900 | 903 | 920..=927 | 974 | 977 | 997 | 1000) { 0 } else { 2 };
        Ok(())
    }

    fn mixed_selection_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        phase: u16,
    ) -> Result<(), String> {
        use super::Action;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let click = [None, Some(true), Some(false)];
        let selected = |app: &Workbench, count| {
            app.selected.len() == 2
                && app.part_selection.as_ref().is_some_and(|p| {
                    p.counts() == count && p.parts().filter(|r| r.closed()).count() == 1
                })
        };
        // Repeat the same source creation, point picks and copy gesture
        // within the open parent, with no direct changes to its children.
        let phase = match phase {
            1116..=1120 => return self.mixed_selection_cycle(ctx, raw, phase - 42),
            1123..=1125 => return self.mixed_selection_cycle(ctx, raw, phase - 16),
            1095..=1100 | 1102..=1104 => return self.mixed_selection_cycle(ctx, raw, phase - 22),
            1109 => 525,
            1074..=1075 => phase - 734,
            1076..=1078 => phase - 692,
            1079 => 338,
            1080..=1082 => phase - 403,
            1089 => 525,
            1047..=1060 => return self.mixed_selection_cycle(ctx, raw, phase - 24),
            1061..=1063 => phase - 487,
            1064 => 437,
            1067 => 525,
            1024..=1025 => phase - 684,
            1026..=1031 => phase - 642,
            1032..=1034 => phase - 130,
            1035 => 754,
            1036 => 376,
            1041 => 525,
            987..=1001 => return self.mixed_selection_cycle(ctx, raw, phase - 23),
            1003..=1012 => phase - 593,
            1014 => 421,
            1017 => 525,
            964..=966 => return self.mixed_selection_cycle(ctx, raw, phase - 79),
            967..=978 => return self.mixed_selection_cycle(ctx, raw, phase - 74),
            981 => 525,
            918..=919 => phase - 578,
            920..=928 => 384 + (phase - 920) % 3,
            929..=931 => phase - 542,
            932 => 338,
            933 => 437,
            934..=935 => phase - 594,
            936..=945 => phase - 594,
            947 => 397,
            948 | 958 => 525,
            951..=952 => phase - 611,
            953..=955 => phase - 276,
            886..=887 => phase - 546,
            888..=890 => phase - 504,
            892 | 906 => 376,
            893..=895 => phase - 216,
            896 => 437,
            897..=898 => phase - 557,
            899..=901 => phase - 222,
            911 => 525,
            864..=869 => return self.mixed_selection_cycle(ctx, raw, phase - 148),
            870..=872 => phase - 193,
            874 => 376,
            879 => 525,
            882 => 764,
            844..=845 => phase - 504,
            846..=851 => phase - 462,
            852 => 728,
            853 => 376,
            858 => 525,
            822..=830 => return self.mixed_selection_cycle(ctx, raw, phase - 164),
            831 => 728,
            832 => 376,
            836 => 683,
            837 => 525,
            840 => 687,
            796..=801 => return self.mixed_selection_cycle(ctx, raw, phase - 80),
            802..=810 => 384 + (phase - 802) % 3,
            811..=813 => phase - 144,
            814 => 776,
            816 => 525,
            767..=775 => return self.mixed_selection_cycle(ctx, raw, phase - 109),
            778 | 790 => 525,
            781..=785 => return self.mixed_selection_cycle(ctx, raw, phase - 106),
            787 => 681,
            789 => 683,
            793 => 687,
            716 => 658,
            717..=718 => phase - 380,
            719 | 742 => 437,
            720..=721 => phase - 380,
            722..=727 => phase - 338,
            729 | 755 => 376,
            733 | 760 => 397,
            734 | 761 => 525,
            737..=738 => phase - 397,
            739..=741 => phase - 355,
            743..=744 => phase - 403,
            745..=750 => phase - 361,
            751..=753 => phase - 84,
            690..=691 => phase - 350,
            692..=694 => phase - 308,
            695 => 437,
            696..=697 => phase - 356,
            698..=700 => phase - 314,
            705 => 376,
            710 => 525,
            713 => 655,
            659..=660 => phase - 319,
            661..=666 => phase - 277,
            672 | 684 => 525,
            675..=676 => phase - 335,
            568 => 339,
            569..=570 => phase - 232,
            572..=573 => phase - 232,
            578..=580 => phase - 194,
            581 => 437,
            587..=588 => phase - 247,
            589..=594 => phase - 205,
            595 => 446,
            598..=627 => return self.mixed_selection_cycle(ctx, raw, phase - 104),
            629 => 352,
            630..=652 => return self.mixed_selection_cycle(ctx, raw, phase - 90),
            431..=434 => phase - 95,
            435..=436 => phase - 98,
            438..=439 => phase - 98,
            440..=445 => phase - 56,
            449..=460 => phase - 65,
            467 => 437,
            468..=469 => phase - 128,
            470..=475 => phase - 86,
            476..=477 => phase - 101,
            487..=490 => phase - 151,
            491..=492 => phase - 154,
            493 => 437,
            494..=506 => phase - 154,
            507..=512 => phase - 123,
            513..=520 => phase - 104,
            531..=534 => phase - 195,
            535..=536 | 538..=539 => phase - 198,
            537 => 437,
            540..=545 => phase - 156,
            546..=556 => phase - 137,
            557..=558 => phase - 163,
            562 => 525,
            _ => phase,
        };
        match phase {
            1115 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[3,0,0],[3,1,0],[4,1,0],[4,2,0],[3,2,0]],
                    "faces":[[[0,1,4,3]],[[1,4,5,2]],[[2,5,7,6]],[[7,10,9,8]]]}}
            ]}))?,
            1121 => {
                check(self.app.enabled(Action::OrientFaces,ctx), "choose one reference face")?;
                self.app.run(ctx,Action::OrientFaces);
            }
            1122 => {
                check(self.app.last_repeatable==Some(Action::OrientFaces),"orientation committed")?;
                key(raw, Key::Z, ctrl);
            }
            1128 => {
                check(self.app.objects.len() == 1 && !self.app.dirty, "reopen oriented sheet")?;
                self.app.run(ctx, Action::CloseProject);
            }
            1101 => {
                check(self.app.enabled(Action::ReverseFaces,ctx), "pick the first editable face")?;
                self.app.run(ctx,Action::ReverseFaces);
            }
            1105 => {
                check(self.app.last_repeatable == Some(Action::ReverseFaces)
                    && self.app.enabled(Action::RepeatLast,ctx), "repeat reverse faces on a new selection")?;
                key(raw, Key::R, Modifiers::SHIFT);
            }
            1106 => key(raw, Key::Z, ctrl),
            1107 => key(raw, Key::Y, ctrl),
            1108 => key(raw, Key::S, ctrl),
            1112 => {
                check(self.app.objects.len() == 2 && !self.app.dirty, "reopen both reversed faces")?;
                self.app.run(ctx, Action::CloseProject);
            }
            1073 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","size":[1,1],"origin":[2,0,0]}
            ]}))?,
            1083 => {
                check(self.app.last_repeatable == Some(Action::MakeGroup)
                    && self.app.enabled(Action::RepeatLast, ctx), "repeat grouping on the second face")?;
                key(raw, Key::R, Modifiers::SHIFT);
            }
            1084..=1088 | 1092 => {
                let groups = self.app.outliner_groups.iter().filter(|r| r.depth == 1).count();
                check(groups == if phase == 1085 { 1 } else { 2 },
                    "repeat affects only the new selection, with one undo")?;
                match phase {
                    1084 => key(raw, Key::Z, ctrl),
                    1085 => key(raw, Key::Y, ctrl),
                    1086 => key(raw, Key::Space, Modifiers::NONE),
                    1087 => key(raw, Key::S, ctrl),
                    1088 => check(!self.app.dirty, "save repeated group")?,
                    _ => {
                        check(self.app.last_repeatable.is_none(), "forget commands on reopen")?;
                        self.app.run(ctx, Action::CloseProject);
                    }
                }
            }
            1065 => {
                check(self.app.edit_path.len() == 1 && self.app.can_paste_in_place(),
                    "paste a complete family and linked placements in the surviving group")?;
                self.app.run(ctx, Action::PasteInPlace);
            }
            1066 | 1070 => {
                let rows = &self.app.outliner_groups;
                let anchor = rows.iter().find(|r| r.depth == 2 && r.component).and_then(|r| r.definition);
                check(anchor.is_some()
                    && rows.iter().filter(|r| r.component && r.definition == anchor).count() == 3
                    && rows.iter().filter(|r| r.component && r.definition != anchor).count() == 1
                    && self.app.objects.len() == if phase == 1066 { 4 } else { 1 },
                    "paste all three children under one root and retain two definitions")?;
                if phase == 1066 {
                    key(raw, Key::S, ctrl);
                } else {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            1023 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}]},
                {"op":"place_assembly","name":"B","children":[{"op":"instance","target":{"ref":"p"},"origin":[4,0,0]}]},
                {"op":"rectangle","as":"q","size":[1,1],"origin":[6,0,0]},
                {"op":"make_component","target":{"ref":"q"}}
            ]}))?,
            1037..=1040 | 1044 => {
                let cut = matches!(phase, 1037 | 1039);
                let mut counts = std::collections::HashMap::new();
                for r in self.app.outliner_groups.iter().filter(|r| r.component) {
                    *counts.entry(r.definition.ok_or("missing shared definition")?).or_insert(0) += 1;
                }
                let mut sizes = counts.into_values().collect::<Vec<_>>();
                sizes.sort_unstable();
                check(if cut {sizes == [1]} else {sizes == [1, 3]},
                    "cut one full family and rejoin the other to its surviving nested instance")?;
                match phase {
                    1037 => key(raw, Key::Z, ctrl),
                    1038 => key(raw, Key::Y, ctrl),
                    1039 => self.app.run(ctx, Action::PasteInPlace),
                    1040 => key(raw, Key::S, ctrl),
                    _ => self.app.run(ctx, Action::CloseProject),
                }
            }
            1002 => {
                check(self.app.edit_path.len() == 1 && self.app.selected.len() == 2
                    && self.app.enabled(Action::Tool(Tool::Rotate), ctx),
                    "rotate just the subgroup and direct instance")?;
                key(raw, Key::Q, Modifiers::NONE);
            }
            1013 => {
                check(self.app.objects.len() == 5 && self.app.array_seed.is_some(),
                    "capture both closed children in one rotation")?;
                raw.events.push(Event::Text("2x".into()));
            }
            1015 | 1016 | 1020 => {
                let rows = &self.app.outliner_groups;
                let definition = rows.iter().find(|r| r.depth == 2 && r.component).and_then(|r| r.definition);
                check(definition.is_some()
                    && rows.iter().filter(|r| r.component && r.definition == definition).count() == 10
                    && rows.iter().filter(|r| r.component && r.definition != definition).count() == 2
                    && self.app.objects.len() == if phase == 1020 { 3 } else { 7 },
                    "retain both families across the child rotation array")?;
                match phase {
                    1015 => key(raw, Key::Space, Modifiers::NONE),
                    1016 => key(raw, Key::S, ctrl),
                    _ => self.app.run(ctx, Action::CloseProject),
                }
            }
            979=>{
                let enabled = self.app.enabled(Action::MakeGroup,ctx);
                check(self.app.edit_path.len()==1 && self.app.selected.len()==2 && enabled,
                    &format!("wrap only the selected subgroup and direct instance (depth {}, selected {}, enabled {enabled})",
                        self.app.edit_path.len(), self.app.selected.len()))?;
                key(raw,Key::G,ctrl);
            }
            980 | 984=>{
                let rows=&self.app.outliner_groups;
                let deep:Vec<_>=rows.iter().filter(|r|r.component&&r.depth==3).collect();
                check(deep.len()==2 && deep[0].definition.is_some()
                    && deep[0].definition==deep[1].definition
                    && rows.iter().filter(|r|r.component&&r.definition==deep[0].definition).count()==4
                    && self.app.objects.len()==if phase==980 {2} else {3},
                    "keep all four instances linked and preserve the unselected sibling")?;
                if phase==980 {key(raw,Key::S,ctrl);} else {self.app.run(ctx,Action::CloseProject);}
            }
            917=>self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","as":"p","size":[1,1],"origin":[4,0,0]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}]}
            ]}))?,
            946=>key(raw,Key::Y,ctrl),
            956 | 957 | 961=>{
                if phase != 956 {
                    let scene = self.stored_view_scene()?;
                    let roots = scene["groups"].as_array().ok_or("wrapper roots")?;
                    let loose = roots.iter().find(|r| r["component"] == false && r["children"].is_null())
                        .ok_or("released loose panel")?;
                    let index = loose["proto"].as_u64().ok_or("released panel geometry")? as usize;
                    let mesh = &scene["protos"][index];
                    check(roots.len() == 3 && mesh["faces"].as_array().is_some_and(|f| f.len() == 1)
                        && mesh["edges"].as_array().is_some_and(|edges| edges.len() == 4
                            && edges.iter().all(|e| ["a", "b"].iter().all(|key| {
                                let x = &e[*key][0];
                                x == 0.25 || x == 1.0
                            }))),
                        "exploding and reopening must preserve the moved rectangle without a stray rim")?;
                }
                let family:Vec<_>=self.app.outliner_groups.iter().filter(|g|g.component).collect();
                check(family.len()==2 && family[0].definition.is_some()
                    && family[0].definition==family[1].definition &&
                    family[0].depth+family[1].depth==if phase==956 {2} else {1},
                    "keep the inner instance linked through a wrapper, mixed move and explode")?;
                match phase {
                    956=>key(raw,Key::G,ctrl|Modifiers::SHIFT),
                    957=>key(raw,Key::S,ctrl),
                    _=>self.app.run(ctx,Action::CloseProject)
                }
            }
            885=>self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"rectangle","as":"q","size":[1,1],"origin":[0,2,0]},
                {"op":"make_component","target":{"ref":"q"}},
                {"op":"place_assembly","name":"Hall","children":[
                    {"op":"group","name":"Room","children":[
                        {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"p"},"origin":[4,0,0]}]},
                    {"op":"instance","target":{"ref":"p"},"origin":[6,0,0]},
                    {"op":"instance","target":{"ref":"q"},"origin":[6,2,0]}]}
            ]}))?,
            891=>key(raw,Key::Delete,Modifiers::NONE),
            902..=904=>{
                self.pointer(raw,[6.5,0.5,0.],click[usize::from(phase-902)])?;
                if let Some(Event::PointerButton{modifiers,..})=raw.events.last_mut(){*modifiers=ctrl;}
                raw.modifiers=ctrl;
            }
            905=>{
                check(self.app.selected.len()==2 && self.app.enabled(Action::Cut,ctx),
                    "select a subgroup with two nested instances and its direct sibling")?;
                key(raw,Key::X,ctrl);
            }
            907..=910 | 914=>{
                let cut=matches!(phase,907|909);
                let children:Vec<_>=self.app.outliner_groups.iter().filter(|g|g.depth==2&&g.component).collect();
                let linked=if cut {children.is_empty()} else {
                    children.len()==2 && children[0].definition.is_some()
                        && children[1].definition==children[0].definition &&
                        self.app.outliner_groups.iter().filter(|g|g.component&&g.definition==children[0].definition).count()==3
                };
                check(linked && self.app.objects.len()==if phase==914 {2} else if cut {1} else {3},
                    "restore the inner group and all three instances together")?;
                match phase {
                    907=>key(raw,Key::Z,ctrl),
                    908=>key(raw,Key::Y,ctrl),
                    909=>self.app.run(ctx,Action::PasteInPlace),
                    910=>key(raw,Key::S,ctrl),
                    _=>self.app.run(ctx,Action::CloseProject)
                }
            }
            873 => {
                check(self.app.selected.len()==1 && self.app.enabled(Action::Cut,ctx)
                    && self.app.enabled(Action::Delete,ctx), "select only a direct instance in the open group")?;
                key(raw,Key::X,ctrl);
            }
            875..=878 => {
                check(self.app.edit_path.len()==1 && self.app.objects.len()==if phase%2==1 {2} else {3},
                    "keep the loose mesh when removing only a direct instance")?;
                match phase {
                    875=>key(raw,Key::Z,ctrl),
                    876=>key(raw,Key::Y,ctrl),
                    877=>self.app.run(ctx,Action::PasteInPlace),
                    _=>key(raw,Key::S,ctrl),
                }
            }
            843 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"A","children":[{"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}]},
                {"op":"place_assembly","name":"B","children":[{"op":"instance","target":{"ref":"p"},"origin":[4,0,0]}]}
            ]}))?,
            854..=857 | 861 => {
                let cut=matches!(phase,854|856);
                let family:Vec<_>=self.app.outliner_groups.iter().filter(|g|g.component).collect();
                check(self.app.objects.len()==if cut {1} else {3}
                    && family.len()==self.app.objects.len()
                    && family[0].definition.is_some()
                    && family.iter().all(|g|g.definition==family[0].definition)
                    && family.iter().filter(|g|g.depth==1).count()==if cut {1} else {2},
                    "keep the unselected nested peer linked after cutting a root and a group")?;
                match phase {
                    854=>key(raw,Key::Z,ctrl),
                    855=>key(raw,Key::Y,ctrl),
                    856=>self.app.run(ctx,Action::PasteInPlace),
                    857=>key(raw,Key::S,ctrl),
                    _=>self.app.run(ctx,Action::CloseProject)
                }
            }
            833..=835 => {
                check(
                    self.app.objects.len() == if phase == 834 { 3 } else { 2 }
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.component)
                            .count()
                            == if phase == 834 { 2 } else { 1 },
                    "keep the other root instance when cutting the original and a face",
                )?;
                match phase {
                    833 => key(raw, Key::Z, ctrl),
                    834 => key(raw, Key::Y, ctrl),
                    _ => self.app.run(ctx, Action::PasteInPlace),
                }
            }
            815 | 819 => {
                let family: Vec<_> = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|g| g.component)
                    .collect();
                check(
                    family.len() == 2
                        && family[0].definition.is_some()
                        && family[0].definition == family[1].definition
                        && family[0].depth == 2
                        && family[1].depth == 1,
                    "wrap a later instance ahead of its peer and keep one linked definition",
                )?;
                if phase == 815 {
                    key(raw, Key::S, ctrl);
                } else {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            776 => {
                check(
                    self.app.selected.len() == 2 && self.app.enabled(Action::MakeGroup, ctx),
                    "group the loose face and only the first of two component instances",
                )?;
                key(raw, Key::G, ctrl);
            }
            777 | 786 | 788 => {
                let family: Vec<_> = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|g| g.component)
                    .collect();
                check(
                    family.len() == 2
                        && family[0].definition.is_some()
                        && family[0].definition == family[1].definition
                        && family[0].depth + family[1].depth == 1
                        && self.app.objects.len() == 3,
                    "keep one peer outside the new group and share its definition",
                )?;
                match phase {
                    777 => key(raw, Key::S, ctrl),
                    786 => key(raw, Key::G, ctrl | Modifiers::SHIFT),
                    _ => key(raw, Key::Y, ctrl),
                }
            }
            728 | 754 => {
                check(
                    self.app.selected.len() == if phase == 728 { 2 } else { 3 },
                    "select the original embedded instance or the complete family",
                )?;
                key(raw, Key::X, ctrl);
            }
            730 | 731 | 756..=758 => {
                let expected = if phase == 757 {
                    3
                } else if phase < 750 {
                    2
                } else {
                    1
                };
                check(
                    self.app.objects.len() == expected && self.app.edit_path.len() == 1,
                    "preserve the parent through the reviewed cut and history",
                )?;
                match phase {
                    756 => key(raw, Key::Z, ctrl),
                    757 => key(raw, Key::Y, ctrl),
                    731 | 758 => self.app.run(ctx, Action::PasteInPlace),
                    _ => {}
                }
            }
            732 | 759 | 764 => {
                let family: Vec<_> = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|g| g.component)
                    .collect();
                check(
                    family.len() == 2
                        && family[0].definition.is_some()
                        && family[0].definition == family[1].definition
                        && family.iter().all(|g| g.depth == 1)
                        && self.app.objects.len() == if phase == 764 { 1 } else { 3 },
                    "keep one definition after removing its anchor and after cutting all instances",
                )?;
                if phase == 764 {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            701..=703 => {
                self.pointer(raw, [-0.5, 2.5, 0.], click[usize::from(phase - 701)])?;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                raw.modifiers = ctrl;
            }
            704 => {
                check(
                    selected(&self.app, [0, 0, 1]) && self.app.edit_path.len() == 1,
                    "select one loose face and a rotated component instance",
                )?;
                key(raw, Key::X, ctrl);
            }
            706 | 708 => {
                check(
                    self.app.objects.len() == 3 && self.app.can_paste_in_place(),
                    "keep both other instances and the remaining loose geometry",
                )?;
                if phase == 706 {
                    key(raw, Key::Z, ctrl);
                } else {
                    self.app.run(ctx, Action::PasteInPlace);
                }
            }
            707 | 709 => {
                check(
                    self.app.objects.len() == 4,
                    "restore the face and extra instance",
                )?;
                key(raw, if phase == 707 { Key::Y } else { Key::S }, ctrl);
            }
            658 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","as":"panel","origin":[2,0,0],"size":[1,1]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
                ]}),
            )?,
            667..=669 => {
                self.pointer(raw, [4.5, 0.5, 0.], click[usize::from(phase - 667)])?;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                raw.modifiers = ctrl;
            }
            670 => {
                check(
                    self.app.selected.len() == 3,
                    "select face and both instances",
                )?;
                key(raw, Key::G, ctrl);
            }
            677..=679 => self.pointer(raw, [2.5, 0.5, 0.], click[usize::from(phase - 677)])?,
            671 | 680..=683 | 687 => {
                let wrapped = matches!(phase, 671 | 680 | 682);
                let family: Vec<_> = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|g| g.component)
                    .collect();
                check(
                    family.len() == 2
                        && family[0].definition.is_some()
                        && family[0].definition == family[1].definition
                        && family.iter().all(|g| g.depth == usize::from(wrapped))
                        && self.app.objects.len() == if wrapped { 2 } else { 3 },
                    "move the complete component family without changing its definition",
                )?;
                match phase {
                    680 => key(raw, Key::G, ctrl | Modifiers::SHIFT),
                    681 => key(raw, Key::Z, ctrl),
                    682 => key(raw, Key::Y, ctrl),
                    687 => self.app.run(ctx, Action::CloseProject),
                    _ => key(raw, Key::S, ctrl),
                }
            }
            571 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","as":"leaf","size":[1,1],"origin":[4,0,0]},
                    {"op":"make_component","target":{"ref":"leaf"}}
                ]}),
            )?,
            574..=576 => self.pointer(raw, [4.5, 0.5, 0.], click[usize::from(phase - 574)])?,
            577 => key(raw, Key::C, ctrl),
            582 => key(raw, Key::V, ctrl),
            583..=585 => self.pointer(raw, [2., 0., 0.], click[usize::from(phase - 583)])?,
            586 => key(raw, Key::Space, Modifiers::NONE),
            596 | 597 => {
                let groups = &self.app.outliner_groups;
                let source = groups
                    .iter()
                    .find(|g| g.depth == 0 && g.component)
                    .ok_or("missing component outside the wrapper")?;
                let depth = if phase == 596 { 2 } else { 1 };
                check(
                    self.app.edit_path.len() == 1
                        && source.definition.is_some()
                        && groups.iter().any(|g| {
                            g.depth == depth && g.component && g.definition == source.definition
                        }),
                    "keep the nested instance linked across grouping and exploding",
                )?;
                if phase == 596 {
                    key(raw, Key::G, ctrl | Modifiers::SHIFT);
                } else {
                    key(raw, Key::Space, Modifiers::NONE);
                }
            }
            655 => {
                let groups = &self.app.outliner_groups;
                let source = groups
                    .iter()
                    .find(|g| g.parent.is_none() && g.component)
                    .ok_or("missing the original component")?;
                check(
                    self.app.objects.len() == 2
                        && source.definition.is_some()
                        && groups
                            .iter()
                            .filter(|g| {
                                g.depth == 1 && g.component && g.definition == source.definition
                            })
                            .count()
                            == 3,
                    "reopen all rotated instances with the original outside definition",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            336 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","size":[1,1],"origin":[2,0,0]}
                ]}),
            )?,
            337 => key(raw, Key::A, ctrl),
            338 => key(raw, Key::G, ctrl),
            339 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","steps":[
                    {"op":"rectangle","size":[1,1]}
                ]}),
            )?,
            340 => key(raw, Key::Num1, ctrl),
            341 => key(raw, Key::Z, Modifiers::SHIFT),
            342..=344 => self.pointer(raw, [0., 0.5, 0.], click[usize::from(phase - 342)])?,
            345..=347 | 356..=358 | 372..=374 | 387..=389 | 406..=408 => {
                let base = if phase < 350 {
                    345
                } else if phase < 370 {
                    356
                } else if phase < 380 {
                    372
                } else if phase < 400 {
                    387
                } else {
                    406
                };
                self.pointer(raw, [2.5, 0.5, 0.], click[usize::from(phase - base)])?;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                raw.modifiers = ctrl;
            }
            348 => {
                check(
                    selected(&self.app, [0, 1, 0]),
                    "one loose edge plus one whole group",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            349 => raw.events.push(Event::Text("250mm,0,0".into())),
            350 => key(raw, Key::Enter, Modifiers::NONE),
            351 => {
                let covers = |a: f32, b: f32| {
                    self.app.objects.iter().any(|o| {
                        o.bounds.is_some_and(|[lo, hi]| {
                            (lo[0] - a).abs() < 1e-5 && (hi[0] - b).abs() < 1e-5
                        })
                    })
                };
                check(
                    covers(0.25, 1.) && covers(2.25, 3.25),
                    "translate the group but leave the opposite loose edge fixed",
                )?;
                key(raw, Key::Z, ctrl);
            }
            352 => key(raw, Key::Space, Modifiers::NONE),
            353..=355 | 369..=371 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                click[usize::from(phase - if phase < 360 { 353 } else { 369 })],
            )?,
            359 => {
                check(
                    selected(&self.app, [0, 0, 1]),
                    "select a loose face and a closed group",
                )?;
                key(raw, Key::G, ctrl);
            }
            360 | 362 => {
                check(
                    self.app.outliner_groups.iter().any(|g| g.depth == 2),
                    "keep the internal group when wrapping the face",
                )?;
                key(raw, if phase == 360 { Key::Z } else { Key::S }, ctrl);
            }
            361 => {
                check(
                    self.app.outliner_groups.iter().all(|g| g.depth < 2),
                    "undo one wrapper",
                )?;
                key(raw, Key::Y, ctrl);
            }
            363 | 379 | 398 => {
                check(!self.app.dirty, "save the mixed selection document")?;
                self.app.run(ctx, Action::CloseProject);
            }
            366 | 382 => key(raw, Key::Num1, ctrl),
            367 | 383 => key(raw, Key::Z, Modifiers::SHIFT),
            368 => {
                let outer = self
                    .app
                    .outliner_groups
                    .iter()
                    .find(|g| {
                        g.depth == 0
                            && self
                                .app
                                .outliner_groups
                                .iter()
                                .any(|c| c.parent.as_ref() == Some(&g.id))
                    })
                    .ok_or("missing saved outer group")?;
                self.app.select([outer.id.clone()], Modifiers::NONE);
                self.app.run(ctx, Action::Explode);
            }
            375 => {
                check(
                    selected(&self.app, [0, 0, 1]),
                    "pick the restored face and inner group after reopening",
                )?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            376 => {
                let Some(super::actions::Dialog::Remove(mut state)) = self.app.dialog.take() else {
                    return Err("missing mixed review".into());
                };
                self.app.submit_removal(ctx, &mut state);
            }
            377 => {
                check(self.app.objects.len() == 1, "keep the original boundary")?;
                key(raw, Key::Z, ctrl);
            }
            378 => {
                check(
                    self.app.objects.len() == 2 && self.app.outliner_groups.len() == 3,
                    "undo mixed removal in one step",
                )?;
                key(raw, Key::S, ctrl);
            }
            384..=386 => self.pointer(raw, [0.5, 0.5, 0.], click[usize::from(phase - 384)])?,
            390 => {
                check(
                    selected(&self.app, [0, 0, 1]),
                    "reselect the face and the group for a copy",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            391 => raw.modifiers = ctrl,
            392 => {
                check(self.app.alternate_mode, "arm mixed local copy")?;
                raw.events.push(Event::Text("0,1m,0".into()));
            }
            393 | 395 => key(raw, Key::Enter, Modifiers::NONE),
            394 => {
                check(
                    self.app.objects.len() == 3 && self.app.array_seed.is_some(),
                    "keep a mixed array available after welding its first face",
                )?;
                raw.events.push(Event::Text("2x".into()));
            }
            396 | 401 => {
                check(
                    self.app.objects.len() == 4
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 1)
                            .count()
                            == 3,
                    "weld three loose faces and keep three independent groups",
                )?;
                if phase == 401 {
                    key(raw, Key::Num1, ctrl);
                }
            }
            397 => key(raw, Key::S, ctrl),
            402 => key(raw, Key::Z, Modifiers::SHIFT),
            403..=405 => self.pointer(raw, [0.5, 0.5, 0.], click[usize::from(phase - 403)])?,
            409 => {
                check(
                    selected(&self.app, [0, 0, 1]),
                    "select one welded face and a group",
                )?;
                key(raw, Key::Q, Modifiers::NONE);
            }
            410 => key(raw, Key::ArrowUp, Modifiers::NONE),
            411..=413 => self.pointer(raw, [0., 0., 0.], click[usize::from(phase - 411)])?,
            414..=416 => self.pointer(raw, [1., 0., 0.], click[usize::from(phase - 414)])?,
            417 => {
                if !self.app.alternate_mode {
                    raw.modifiers = ctrl;
                }
            }
            418 => {
                check(self.app.alternate_mode, "arm mixed rotation copy")?;
                raw.events.push(Event::Text("90°".into()));
            }
            419 | 421 => key(raw, Key::Enter, Modifiers::NONE),
            420 => {
                check(
                    self.app.objects.len() == 5 && self.app.array_seed.is_some(),
                    "rotate the first pair together",
                )?;
                raw.events.push(Event::Text("2x".into()));
            }
            422 | 424 | 428 => {
                check(
                    self.app.objects.len() == 6
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 1)
                            .count()
                            == 5,
                    "keep five groups and one welded mesh after rotation",
                )?;
                match phase {
                    422 => key(raw, Key::Z, ctrl),
                    424 => key(raw, Key::S, ctrl),
                    _ => self.app.run(ctx, Action::CloseProject),
                }
            }
            423 => {
                check(self.app.objects.len() == 5, "undo one rotation array")?;
                key(raw, Key::Y, ctrl);
            }
            437 => key(raw, Key::Enter, ctrl),
            446 => {
                check(
                    self.app.edit_path.len() == 1 && selected(&self.app, [0, 0, 1]),
                    "pick a face and a sibling group in the open parent",
                )?;
                key(raw, Key::G, ctrl);
            }
            447 => {
                check(
                    self.app.outliner_groups.iter().any(|g| g.depth == 3),
                    "maintain the original child within its new group",
                )?;
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            448 => {
                check(
                    self.app.edit_path.len() == 1
                        && self.app.objects.len() == 2
                        && self.app.outliner_groups.iter().all(|g| g.depth < 3),
                    "explode one level without leaving the parent",
                )?;
                key(raw, Key::Space, Modifiers::NONE);
            }
            461 => check(
                self.app.edit_path.len() == 1 && self.app.objects.len() == 4,
                "keep the mixed array inside the parent",
            )?,
            462 => key(raw, Key::S, ctrl),
            466 => {
                check(
                    self.app.objects.len() == 1
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 2)
                            .count()
                            == 3,
                    "reopen the parent with three closed children",
                )?;
                key(raw, Key::A, ctrl);
            }
            478 | 480 => {
                check(
                    self.app.objects.len() == 3 && self.app.edit_path.len() == 1,
                    "remove one reviewed child and one face inside the parent",
                )?;
                key(raw, if phase == 478 { Key::Z } else { Key::S }, ctrl);
            }
            479 => {
                check(
                    self.app.objects.len() == 4 && self.app.edit_path.len() == 1,
                    "restore the face and closed child in one undo",
                )?;
                key(raw, Key::Y, ctrl);
            }
            484 => {
                check(
                    self.app.objects.len() == 1
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 2)
                            .count()
                            == 2,
                    "keep the original parent and both remaining groups after reopening",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            521 => {
                check(
                    !self.app.alternate_mode && self.app.edit_path.len() == 1,
                    "rotate the original child",
                )?;
                let Gesture::Rotate { center, arm: Some(arm), .. } = &self.app.gesture else {
                    return Err("rotation requires a picked center and reference arm".into());
                };
                check(
                    center.position == [0.; 3] && center.normal == [0., 0., 1.] && *arm == [1., 0., 0.],
                    "rotate about the picked origin from the X axis",
                )?;
                let mut objects = self.app.objects.iter().collect::<Vec<_>>();
                objects.sort_by(|a,b| a.bounds.partial_cmp(&b.bounds).unwrap_or(std::cmp::Ordering::Equal));
                check(objects.len() == 2, "expected the loose face and original child")?;
                let mut turned = Vec::new();
                for (object, x) in objects.iter().zip([0., 2.]) {
                    let [lo, hi] = object.bounds.ok_or("missing member bounds")?;
                    self.check_unsnapped_pick(ctx, [x, 0., 0.], lo)?;
                    self.check_unsnapped_pick(ctx, [x + 1., 1., 0.], hi)?;
                    turned.push((object.id.clone(), [
                        [-hi[1], lo[0], lo[2]],
                        [-lo[1], hi[0], hi[2]],
                    ]));
                }
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-turned-members"), turned));
            }
            522 => raw.events.push(Event::Text("90°".into())),
            523 => key(raw, Key::Enter, Modifiers::NONE),
            524 | 628 => {
                let expected = ctx.data_mut(|d| {
                    d.remove_temp::<Vec<(String, [[f32; 3]; 2])>>(egui::Id::new("qa-turned-members"))
                }).ok_or("missing original member bounds")?;
                check(
                    self.app.objects.len() == 2
                        && !self.app.value_invalid
                        && expected.iter().all(|(id, bounds)| {
                            self.app.objects.iter().any(|o| o.id == *id && o.bounds == Some(*bounds))
                        }),
                    &format!("rotate the loose face and original child together at {phase}, expected={expected:?}, actual={:?}",
                        self.app.objects.iter().map(|o| (&o.id, o.bounds)).collect::<Vec<_>>()),
                )?;
                key(raw, if phase == 628 { Key::Z } else { Key::S }, ctrl);
            }
            528 => {
                check(
                    self.app.objects.len() == 1
                        && self.app.objects[0]
                            .bounds
                            .is_some_and(|[lo, hi]| lo[0] == -1. && hi[1] == 3.),
                    "reopen the rotated assembly",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            559 | 561 => {
                check(
                    self.app.edit_path.len() == 1
                        && self.app.objects.len() == 4
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 1)
                            .count()
                            == 4,
                    "keep the three rotated occurrences and one welded mesh inside the parent",
                )?;
                key(raw, if phase == 559 { Key::Z } else { Key::S }, ctrl);
            }
            560 => {
                check(
                    self.app.objects.len() == 3,
                    "undo the second child rotation",
                )?;
                key(raw, Key::Y, ctrl);
            }
            565 => {
                check(
                    self.app.objects.len() == 1
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .filter(|g| g.depth == 2)
                            .count()
                            == 3
                        && self.app.objects[0]
                            .bounds
                            .is_some_and(|[lo, hi]| lo[0] == -3. && hi[1] == 3.),
                    "reopen one parent with both copies rotated about the same pivot",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            425 | 463 | 481 | 525 => {
                check(!self.app.dirty, "save mixed array")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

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
        self.clipboard_checkpoint = None;
    }

    fn drive(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<bool, String> {
        if self.clipboard_checkpoint.unwrap_or(self.suite_start).elapsed() > Duration::from_secs(90) {
            return Err("replay suite timed out".into());
        }
        if let Some(error) = &self.app.error
            && !(self.stage == 0
                && matches!(self.clipboard_phase.checked_sub(20591), Some(13 | 14))
                && self.app.value_invalid && self.app.value_text == "1m;90"
                && rotated_lock::overlap_message(error))
            && !(self.stage == 0 && (self.clipboard_phase == 18548 + 31
                || self.clipboard_phase == 18807 + 15)
                && (error.starts_with("图层模板未导入")
                    || error.starts_with("Layer template not imported")))
            && !(self.stage == 0
                && self.path_phase == 15
                && self.path_retry == 5
                && error.starts_with("折线端点"))
            // Only the shared-component refusal raises an error. Empty
            // selections must use a transient status message instead.
            && !(self.stage == 0
                && matches!(self.clipboard_phase.checked_sub(14452), Some(48 | 49))
                && (error.starts_with("暂不支持在组件内部建组")
                    || error.starts_with("Grouping inside a component is unavailable")))
            && !(self.stage == 0 && self.clipboard_phase == 10366 + 43
                && Some(error.as_str()) == self.app.hidden_motion_hint())
            && !(self.stage == 0 && self.clipboard_phase == 9706 + 31
                && (error.contains("父组的唯一成员") || error.contains("only member of its parent")))
            && !(self.stage == 0 && self.clipboard_phase == 5492 + 23
                && (error.contains("分割线终点") || error.contains("End the division")))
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
        if self.app.busy || self.app.scene_transition_active() || self.app.session.is_none() {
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
        while n == 0 && self.clipboard_phase < ui_states::END {
            let (name, end) = match self.clipboard_phase {
                // These selectors jump only to isolated project boundaries.
                // An unfiltered run or an explicit clipboard request always
                // drives the complete original sequence, without duplicates.
                0..=137 if !self.suites.includes("clipboard") && self.suites.includes("clipboard-root-paste") => {
                    self.clipboard_phase = self.clipboard_phase.max(112);
                    ("clipboard-root-paste", 138)
                }
                0..=656 if !self.suites.includes("clipboard") && self.suites.includes("clipboard-member-rotation") => {
                    self.clipboard_phase = self.clipboard_phase.max(567);
                    ("clipboard-member-rotation", 657)
                }
                0..=962 if !self.suites.includes("clipboard") && self.suites.includes("clipboard-linked-wrapper") => {
                    self.clipboard_phase = self.clipboard_phase.max(916);
                    ("clipboard-linked-wrapper", 963)
                }
                0..=985 if !self.suites.includes("clipboard") && self.suites.includes("clipboard-child-wrap") => {
                    self.clipboard_phase = self.clipboard_phase.max(963);
                    ("clipboard-child-wrap", 986)
                }
                0..=1129 => ("clipboard", 1130),
                1130..=1162 => ("scenes", 1163),
                1163..=1198 => ("visibility", 1199),
                1199..=1216 => ("qt-scenes", 1217),
                1217..=1244 => ("group-display", 1245),
                1245..=1307 => ("save-history", 1308),
                1308..=1350 => ("document-units", 1351),
                1351..=1373 => ("dimension-style", 1374),
                1374..=1432 => ("dimension-pull", 1433),
                1433..=1482 => ("crossing", 1483),
                1483..=1525 => ("line-inference", 1526),
                1526..=1576 => ("line-lock", 1577),
                1577..=1640 => ("line-points", 1641),
                1641..=1735 => ("line-align", 1736),
                1736..=1773 => ("move-axes", 1774),
                1774..=1859 => ("tape-axes", 1860),
                1860..=1910 => ("shape-axes", 1911),
                1911..=1980 => ("profile-values", 1981),
                1981..=2026 => ("drawing-values", 2027),
                2027..=2081 => ("value-readout", 2082),
                2082..=2144 => ("pull-values", 2145),
                2145..=2209 => ("arc-values", 2210),
                2210..=2270 => ("arc-tangent", 2271),
                2271..=2348 => ("arc-wire", 2349),
                2349..=2408 => ("arc-partition", 2409),
                2409..=2497 => ("arc-fillet", 2498),
                2498..=2568 => ("arc-enlarge", 2569),
                2569..=2642 => ("arc-series", 2643),
                2643..=2704 => ("arc-pull", 2705),
                2705..=2795 => ("arc-copy", 2796),
                2796..=2881 => ("arc-edit", 2882),
                2882..=3016 => ("arc-scope", 3017),
                3017..=3102 => ("arc-scope-pull", 3103),
                3103..=3188 => ("arc-bridge", 3189),
                3189..=3274 => ("arc-scope-draw", 3275),
                3275..=3383 => ("arc-scope-fillet", 3384),
                3384..=3469 => ("arc-contact", 3470),
                3470..=3539 => ("arc-legacy", 3540),
                3540..=3595 => ("arc-junction", 3596),
                3596..=3648 => ("arc-boundary", 3649),
                3649..=3720 => ("arc-holes", 3721),
                3721..=3803 => ("arc-terrace", 3804),
                3804..=3918 => ("arc-scope-terrace", 3919),
                3919..=3980 => ("arc-across", 3981),
                3981..=4060 => ("arc-across-edit", 4061),
                4061..=4149 => ("arc-across-copy", 4150),
                4150..=4267 => ("follow-arc", 4268),
                4268..=4316 => ("revolve", 4317),
                4317..=4387 => ("sphere", 4388),
                4388..=4458 => ("torus", 4459),
                4459..=4509 => ("equator", 4510),
                4510..=4580 => ("crossed-circles", 4581),
                4581..=4670 => ("wire-sphere", 4671),
                4671..=4710 => ("circle-parts", 4711),
                4711..=4765 => ("circle-rejoin", 4766),
                4766..=4828 => ("circle-pull", 4829),
                4829..=4918 => ("angled-sphere", 4919),
                4919..=4982 => ("follow-panel", 4983),
                4983..=5049 => ("follow-bend", 5050),
                5050..=5092 => ("mixed-preview", 5093),
                5093..=5147 => ("section-motion", 5148),
                5148..=5210 => ("box-motion", 5211),
                5211..=5311 => ("section-menu", 5312),
                5312..=5360 => ("section-style", 5361),
                5361..=5405 => ("section-defaults", 5406),
                5406..=5457 => ("box-switch", 5458),
                5458..=5491 => ("joined-line-values", 5492),
                5492..=5541 => ("division-values", 5542),
                5542..=5595 => ("trace-soft", 5596),
                5596..=5652 => ("family-division", 5653),
                5653..=5702 => ("line-continue", 5703),
                5703..=5751 => ("scale-values", 5752),
                5752..=5927 => ("layer-hatch", 5928),
                5928..=6043 => ("brick-size", 6044),
                6044..=6101 => ("wall-brick", 6102),
                6102..=6222 => ("brick-joints", 6223),
                6223..=6323 => ("brick-bonds", 6324),
                6324..=6437 => ("brick-english", 6438),
                6438..=6524 => ("brick-mixed", 6525),
                6525..=6597 => ("copy-values", 6598),
                6598..=6655 => ("motion-values", 6656),
                6656..=6714 => ("child-values", 6715),
                6715..=6786 => ("multi-values", 6787),
                6787..=6854 => ("aid-values", 6855),
                6855..=6911 => ("annotation-values", 6912),
                6912..=6955 => ("pane-fit", 6956),
                6956..=7026 => ("brick-honeycomb", 7027),
                7027..=7105 => ("brick-block", 7106),
                7106..=7184 => ("brick-aac", 7185),
                7185..=7263 => ("brick-hollow", 7264),
                7264..=7342 => ("brick-perforated", 7343),
                7343..=7421 => ("brick-precast", 7422),
                7422..=7454 => ("hinge", 7455),
                7455..=7504 => ("hinge-continue", 7505),
                7505..=7537 => ("weld-values", 7538),
                7538..=7575 => ("weld-turn", 7576),
                7576..=7624 => ("scale-instance", 7625),
                7625..=7674 => ("paper-hatch", 7675),
                7675..=7724 => ("aggregate-hatch", 7725),
                7725..=7774 => ("stone-hatch", 7775),
                7775..=7824 => ("grain-hatch", 7825),
                7825..=7874 => ("band-hatch", 7875),
                7875..=7924 => ("paving-hatch", 7925),
                7925..=7974 => ("landscape-hatch", 7975),
                7975..=8024 => ("model-hatch", 8025),
                8025..=8074 => ("timber-hatch", 8075),
                8075..=8129 => ("calculation", 8130),
                8130..=8187 => ("pat-import", 8188),
                8188..=8222 => ("layer-lines", 8223),
                8223..=8272 => ("lin-import", 8273),
                8273..=8303 => ("model-lines", 8304),
                8304..=8351 => ("line-color", 8352),
                8352..=8405 => ("line-text", 8406),
                8406..=8465 => ("line-remove", 8466),
                8466..=8523 => ("layer-rows", 8524),
                8524..=8602 => ("layer-isolation", 8603),
                8603..=8651 => ("layer-order", 8652),
                8652..=8702 => ("layer-rename", 8703),
                8703..=8748 => ("layer-active", 8749),
                8749..=8783 => ("guide-array", 8784),
                8784..=8819 => ("weld-selection", 8820),
                8820..=8855 => ("weld-bridge", 8856),
                8856..=8891 => ("weld-reverse", 8892),
                8892..=8941 => ("weld-scope", 8942),
                8942..=8991 => ("weld-family", 8992),
                8992..=9045 => ("weld-paste", 9046),
                9046..=9083 => ("move-base", 9084),
                9084..=9145 => ("move-coordinates", 9146),
                9146..=9203 => ("motion-coordinates", 9204),
                9204..=9238 => ("move-turn", 9239),
                9239..=9275 => ("child-turn", 9276),
                9276..=9304 => ("direct-turn", 9305),
                9305..=9335 => ("family-turn", 9336),
                9336..=9361 => ("zoom-lens", 9362),
                9362..=9377 => ("focus-return", 9378),
                9378..=9415 => ("fold-move", 9416),
                9416..=9445 => ("fold-box", 9446),
                9446..=9477 => ("fold-turn", 9478),
                9478..=9509 => ("turn-flat", 9510),
                9510..=9536 => ("sequence", 9537),
                9537..=9572 => ("weld-multi", 9573),
                9573..=9608 => ("guide-weld", 9609),
                9609..=9650 => ("guide-group", 9651),
                9651..=9705 => ("guide-scale", 9706),
                9706..=9752 => ("nested-review", 9753),
                9753..=9797 => ("mixed-review", 9798),
                9798..=9840 => ("weld-group", 9841),
                9841..=9908 => ("aid-weld", 9909),
                9909..=9945 => ("oblique-child", 9946),
                9946..=9983 => ("transfer-child", 9984),
                9984..=10021 => ("transfer-curves", 10022),
                10022..=10054 => ("transfer-twin", 10055),
                10055..=10099 => ("cut-curves", 10100),
                10100..=10126 => ("wrap-curves", 10127),
                10127..=10165 => ("loose-rims", 10166),
                10166..=10191 => ("owner-rims", 10192),
                10192..=10217 => ("nested-rims", 10218),
                10218..=10243 => ("mixed-rims", 10244),
                10244..=10299 => ("earlier-rims", 10300),
                10300..=10335 => ("near-panel", 10336),
                10336..=10365 => ("front-wire", 10366),
                10366..=10411 => ("tree-move", 10412),
                10412..=10442 => ("tree-visibility", 10443),
                10443..=10479 => ("box-extend", 10480),
                10480..=10520 => ("tree-keys", 10521),
                10521..=10547 => ("tree-range", 10548),
                10548..=10583 => ("tree-filter", 10584),
                10584..=10627 => ("tree-order", 10628),
                10628..=10682 => ("tree-branch", 10683),
                10683..=10719 => ("tree-lock", 10720),
                10720..=10766 => ("tree-isolate", 10767),
                10767..=10830 => ("tree-flags", 10831),
                10831..=10864 => ("tree-heading", 10865),
                10865..=10928 => ("tree-drop", 10929),
                10929..=10971 => ("tree-instances", 10972),
                10972..=11024 => ("tree-paint", 11025),
                11025..=11100 => ("tree-layer", 11101),
                11101..=11174 => ("tree-child", 11175),
                11175..=11207 => ("library", 11208),
                11208..=11241 => ("library-insert", 11242),
                11242..=11268 => ("library-unique", 11269),
                11269..=11297 => ("library-hidden", 11298),
                11298..=11331 => ("library-replace", 11332),
                11332..=11373 => ("library-kept", 11374),
                11374..=11409 => ("library-rims", 11410),
                11410..=11457 => ("library-nested", 11458),
                11458..=11485 => ("library-starter", 11486),
                11486..=11538 => ("parts-panel", 11539),
                11539..=11574 => ("split-parts", 11575),
                11575..=11614 => ("part-skins", 11615),
                11615..=11680 => ("brick-scale", 11681),
                11681..=11696 => ("pointer-return", 11697),
                11697..=11757 => ("leader-ime", 11758),
                11758..=11809 => ("solid-text", 11810),
                11810..=11896 => ("terrain-brush", 11897),
                11897..=11958 => ("site-trace", 11959),
                11959..=12062 => ("terrain-contour", 12063),
                12063..=12176 => ("terrain-build", 12177),
                12177..=12215 => ("paint-sample", 12216),
                12216..=12276 => ("texture-pins", 12277),
                12277..=12337 => ("reference-image", 12338),
                12338..=12401 => ("solid-mixed", 12402),
                12402..=12522 => ("reference-opacity", 12523),
                12523..=12623 => ("reference-move", 12624),
                12624..=12744 => ("reference-size", 12745),
                12745..=12875 => ("reference-turn", 12876),
                12876..=13005 => ("reference-scale", 13006),
                13006..=13119 => ("reference-lock", 13120),
                13120..=13239 => ("reference-explode", 13240),
                13240..=13372 => ("reference-remove", 13373),
                13373..=13506 => ("reference-group", 13507),
                13507..=13656 => ("reference-multi", 13657),
                13657..=13788 => ("reference-review", 13789),
                13789..=13859 => ("face-me", 13860),
                13860..=13946 => ("scale-figure", 13947),
                13947..=13990 => ("model-insert", 13991),
                13991..=14030 => ("model-file", 14031),
                14031..=14070 => ("model-legacy", 14071),
                14071..=14110 => ("model-picture", 14111),
                14111..=14173 => ("library-bench", 14174),
                14174..=14242 => ("library-bench-unique", 14243),
                14243..=14282 => ("model-legacy-paint", 14283),
                14283..=14339 => ("selection-boundary", 14340),
                14340..=14411 => ("library-bench-nested", 14412),
                14412..=14451 => ("selection-nested-boundary", 14452),
                14452..=14508 => ("group-feedback", 14509),
                14509..=14540 => ("selection-endpoint", 14541),
                14541..=14620 => ("library-replace-selection", 14621),
                14621..=14650 => ("mixed-unique", 14651),
                14651..=14712 => ("terrain-explode", 14713),
                14713..=14781 => ("solid-explode", 14782),
                14782..=14809 => ("group-undo-move", 14810),
                14810..=14837 => ("group-explode-selection", 14838),
                14838..=14871 => ("component-undo-selection", 14872),
                14872..=14896 => ("delete-undo-face", 14897),
                14897..=14921 => ("delete-undo-edge", 14922),
                14922..=14961 => ("weld-history", 14962),
                14962..=14995 => ("guide-history-array", 14996),
                14996..=15029 => ("guide-history-weld", 15030),
                15030..=15063 => ("guide-history-delete", 15064),
                15064..=15095 => ("guide-group-history", 15096),
                15096..=15127 => ("guide-component-history", 15128),
                15128..=15161 => ("guide-clipboard-copy", 15162),
                15162..=15206 => ("guide-clipboard-cut", 15207),
                15207..=15266 => ("group-delete-history", 15267),
                15267..=15326 => ("instance-cut-history", 15327),
                15327..=15373 => ("child-copy-history", 15374),
                15374..=15420 => ("child-turn-history", 15421),
                15421..=15476 => ("child-mixed-history", 15477),
                15477..=15557 => ("solid-copy", 15558),
                15558..=15638 => ("solid-turn", 15639),
                15639..=15719 => ("solid-clipboard", 15720),
                15720..=15750 => ("hover-delete", 15751),
                15751..=15781 => ("hover-delete-priority", 15782),
                15782..=15841 => ("hover-delete-group", 15842),
                15842..=15922 => ("solid-cut", 15923),
                15923..=15976 => ("solid-delete", 15977),
                15977..=16095 => ("terrain-copy", 16096),
                16096..=16198 => ("terrain-cut", 16199),
                16199..=16277 => ("terrain-delete", 16278),
                16278..=16363 => ("solid-transfer", 16364),
                16364..=16449 => ("solid-insert", 16450),
                16450..=16568 => ("terrain-transfer", 16569),
                16569..=16687 => ("terrain-insert", 16688),
                16688..=16745 => ("annotation-clipboard-copy", 16746),
                16746..=16814 => ("annotation-clipboard-cut", 16815),
                16815..=16861 => ("annotation-group-history", 16862),
                16862..=16917 => ("annotation-component-history", 16918),
                16918..=16977 => ("annotation-move-copy", 16978),
                16978..=17059 => ("annotation-move-array", 17060),
                17060..=17160 => ("annotation-rotate-copy", 17161),
                17161..=17283 => ("annotation-rotate-array", 17284),
                17284..=17353 => ("annotation-explode-history", 17354),
                17354..=17434 => ("annotation-explode-separated", 17435),
                17435..=17502 => ("annotation-unique-history", 17503),
                17503..=17576 => ("annotation-unique-vertex", 17577),
                17577..=17659 => ("mixed-replace", 17660),
                17660..=17752 => ("selection-layer", 17753),
                17753..=17853 => ("mixed-layer", 17854),
                17854..=17947 => ("reference-layer", 17948),
                17948..=18039 => ("section-layer", 18040),
                18040..=18128 => ("layer-membership", 18129),
                18129..=18202 => ("member-layer", 18203),
                18203..=18229 => ("qt-sections", 18230),
                18230..=18317 => ("layer-folders", 18318),
                18318..=18441 => ("layer-filter", 18442),
                18442..=18547 => ("layer-print", 18548),
                18548..=18618 => ("layer-template", 18619),
                18619..=18699 => ("layer-new-hidden", 18700),
                18700..=18806 => ("layer-merge", 18807),
                18807..=18897 => ("layer-bricks", 18898),
                18898..=18992 => ("layer-brick-project", 18993),
                18993..=19063 => ("layer-opacity", 19064),
                19064..=19183 => ("layer-pens", 19184),
                19184..=19288 => ("layer-legend", 19289),
                19289..=19345 => ("selection-copy-endpoint", 19346),
                19346..=19385 => ("endpoint-group", 19386),
                19386..=19447 => ("member-component", 19448),
                19448..=19523 => ("member-unique", 19524),
                19524..=19570 => ("selection-feedback", 19571),
                19571..=19642 => ("transform-context", 19643),
                19643..=19689 => ("member-unique-mixed", 19690),
                19690..=19733 => ("member-unique-many", 19734),
                19734..=19783 => ("enter-mixed", 19784),
                19784..=19824 => ("explode-mixed", 19825),
                19825..=19874 => ("unlock-context", 19875),
                19875..=19911 => ("lock-mixed", 19912),
                19912..=19970 => ("align-face", 19971),
                19971..=20025 => ("soften-faces", 20026),
                20026..=20083 => ("show-edge", 20084),
                20084..=20135 => ("explode-many", 20136),
                20136..=20186 => ("unique-container", 20187),
                20187..=20244 => ("explode-complete", 20245),
                20245..=20306 => ("fit-reference", 20307),
                20307..=20348 => ("cut-corner", 20349),
                20349..=20393 => ("member-corner", 20394),
                20394..=20436 => ("rotated-values", 20437),
                20437..=20477 => ("rotated-front", 20478),
                20478..=20528 => ("rotated-inset", 20529),
                20529..=20590 => ("rotated-scope", 20591),
                20591..=20621 => ("rotated-lock", 20622),
                20622..=20667 => ("rotated-border", 20668),
                20668..=20723 => ("rotated-axes", 20724),
                20724..=20755 => ("rotated-placed", 20756),
                20756..=20798 => ("rotated-alt", 20799),
                20799..=20832 => ("mixed-many", 20833),
                20833..=20866 => ("mixed-corner", 20867),
                20867..=20913 => ("mixed-instance", 20914),
                20914..=20960 => ("mixed-families", 20961),
                20961..=21015 => ("mixed-nested", 21016),
                21016..=21051 => ("unique-shell", 21052),
                21052..=21104 => ("release-shell", 21105),
                21105..=21155 => ("wrap-shell", 21156),
                21156..=21223 => ("release-copy", 21224),
                21224..=21287 => ("cabinet-task", 21288),
                21288..=21333 => ("plate-task", 21334),
                21334..=21434 => ("array-task", 21435),
                21435..=21529 => ("furniture-task", 21530),
                21530..=21612 => ("roof-task", 21613),
                21613..ui_states::START => ("appearance", ui_states::START),
                _ => ("ui-states", ui_states::END),
            };
            if !self.suites.includes(name) {
                self.clipboard_phase = end;
                continue;
            }
            match name {
                "qt-scenes" => self.qt_scene_cycle(ctx, raw, self.clipboard_phase)?,
                "group-display" => self.group_display_cycle(ctx, raw, self.clipboard_phase)?,
                "save-history" => self.save_history_cycle(ctx, raw, self.clipboard_phase - 1245)?,
                "document-units" => {
                    self.document_units_cycle(ctx, raw, self.clipboard_phase - 1308)?
                }
                "dimension-style" => {
                    self.dimension_style_cycle(ctx, raw, self.clipboard_phase - 1351)?
                }
                "dimension-pull" => {
                    self.dimension_pull_cycle(ctx, raw, self.clipboard_phase - 1374)?
                }
                "arc-bridge" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3103, name)?
                }
                "arc-scope-draw" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3189, name)?
                }
                "arc-scope-pull" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3017, name)?
                }
                "arc-scope" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 2882, name)?
                }
                "arc-edit" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 2796, name)?
                }
                "arc-copy" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 2705, name)?
                }
                "arc-pull" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 2643, name)?
                }
                "arc-series" => self.arc_series_cycle(ctx, raw, self.clipboard_phase - 2569)?,
                "arc-enlarge" => self.arc_enlarge_cycle(ctx, raw, self.clipboard_phase - 2498)?,
                "arc-fillet" => self.arc_fillet_cycle(ctx, raw, self.clipboard_phase - 2409, name)?,
                "arc-terrace" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3721, name)?
                }
                "arc-across-edit" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3981, name)?
                }
                "sphere" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4317, name)?
                }
                "layer-hatch" => {
                    let n = self.clipboard_phase - 5752;
                    self.layer_hatch_cycle(ctx, raw, n, "layer-hatch.fm")?;
                    self.reveal_hatch_fields(ctx, raw, n)?;
                }
                "wall-brick" => {
                    self.wall_brick_cycle(ctx, raw, self.clipboard_phase - 6044, "wall-brick.fm")?
                }
                "brick-joints" => self.brick_joints_cycle(
                    ctx,
                    raw,
                    self.clipboard_phase - 6102,
                    "brick-joints.fm",
                )?,
                "brick-english" => {
                    self.brick_english_cycle(ctx, raw, self.clipboard_phase - 6324,"brick-english.fm")?
                }
                "copy-values" => self.copy_values_cycle(ctx, raw, self.clipboard_phase - 6525)?,
                "hinge" => self.hinge_cycle(ctx, raw, self.clipboard_phase - 7422, false)?,
                "hinge-continue" => self.hinge_cycle(ctx, raw, self.clipboard_phase - 7455, true)?,
                "weld-values" => self.weld_values_cycle(ctx, raw, self.clipboard_phase - 7505, name)?,
                "weld-turn" => self.weld_values_cycle(ctx, raw, self.clipboard_phase - 7538, name)?,
                "weld-group" => self.weld_values_cycle(ctx, raw, self.clipboard_phase - 9798, name)?,
                "weld-multi" => self.weld_values_cycle(ctx, raw, self.clipboard_phase - 9537, name)?,
                "guide-weld" => self.weld_values_cycle(ctx, raw, self.clipboard_phase - 9573, name)?,
                "guide-group" => self.guide_group_cycle(ctx, raw, self.clipboard_phase - 9609, "guide-group.fm")?,
                "child-copy-history" | "child-turn-history" | "child-mixed-history" => {
                    let length = if name == "child-mixed-history" { 56 } else { 47 };
                    self.child_copy_history_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "group-delete-history" | "instance-cut-history" | "hover-delete-group" => {
                    self.whole_removal_cycle(ctx, raw, self.clipboard_phase + 60 - end, name)?;
                }
                "annotation-unique-history" | "annotation-unique-vertex" => {
                    let length = if name == "annotation-unique-vertex" { 74 } else { 68 };
                    self.annotation_unique_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "annotation-explode-history" | "annotation-explode-separated" => {
                    let length = if name == "annotation-explode-history" { 70 } else { 81 };
                    self.annotation_explode_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "annotation-rotate-copy" | "annotation-rotate-array" => {
                    let length = if name == "annotation-rotate-copy" { 101 } else { 123 };
                    self.annotation_rotate_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "annotation-move-copy" | "annotation-move-array" => {
                    let length = if name == "annotation-move-copy" { 60 } else { 82 };
                    self.annotation_move_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "annotation-clipboard-copy" | "annotation-clipboard-cut" => {
                    let length = if name == "annotation-clipboard-copy" { 58 } else { 69 };
                    self.annotation_clipboard_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "guide-clipboard-copy" | "guide-clipboard-cut" => {
                    let length = if name == "guide-clipboard-copy" { 34 } else { 45 };
                    self.guide_clipboard_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "guide-group-history" | "guide-component-history"
                | "annotation-group-history" | "annotation-component-history" => {
                    let length = match name {
                        "annotation-group-history" => 47,
                        "annotation-component-history" => 56,
                        _ => 32,
                    };
                    self.guide_container_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "motion-values" | "motion-coordinates" => {
                    self.motion_values_cycle(ctx, raw, name, self.clipboard_phase + 58 - end)?
                }
                "earlier-rims" => self.earlier_rims_cycle(ctx, raw, self.clipboard_phase - 10244)?,
                "near-panel" => self.near_panel_cycle(ctx, raw, self.clipboard_phase - 10300)?,
                "front-wire" => self.front_wire_cycle(ctx, raw, self.clipboard_phase - 10336)?,
                "tree-move" => self.tree_move_cycle(ctx, raw, self.clipboard_phase - 10366)?,
                "tree-visibility" => self.tree_visibility_cycle(ctx, raw, self.clipboard_phase - 10412)?,
                "box-extend" => self.box_extend_cycle(ctx, raw, self.clipboard_phase - 10443)?,
                "tree-keys" => self.tree_keys_cycle(ctx, raw, self.clipboard_phase - 10480)?,
                "tree-range" => self.tree_range_cycle(ctx, raw, self.clipboard_phase - 10521)?,
                "tree-filter" => {
                    if !self.tree_filter_cycle(ctx, raw, self.clipboard_phase - 10548)? {
                        return Ok(false);
                    }
                }
                "tree-order" => self.tree_order_cycle(ctx, raw, self.clipboard_phase - 10584)?,
                "tree-branch" => self.tree_branch_cycle(ctx, raw, self.clipboard_phase - 10628)?,
                "tree-lock" => self.tree_lock_cycle(ctx, raw, self.clipboard_phase - 10683)?,
                "tree-isolate" => self.tree_isolate_cycle(ctx, raw, self.clipboard_phase - 10720)?,
                "tree-flags" => self.tree_flags_cycle(ctx, raw, self.clipboard_phase - 10767)?,
                "library-rims" => self.library_rims_cycle(ctx, raw, self.clipboard_phase - 11374)?,
                "library-kept" => self.library_kept_cycle(ctx, raw, self.clipboard_phase - 11332)?,
                "library-replace" => self.library_replace_cycle(ctx, raw, self.clipboard_phase - 11298, "library-replace.fm")?,
                "brick-scale" => self.brick_scale_cycle(ctx, raw, self.clipboard_phase - 11615)?,
                "part-skins" => self.part_skins_cycle(ctx, raw, self.clipboard_phase - 11575)?,
                "split-parts" => self.split_parts_cycle(ctx, raw, self.clipboard_phase - 11539)?,
                "parts-panel" => self.parts_panel_cycle(ctx, raw, self.clipboard_phase - 11486)?,
                "library-bench" | "library-bench-unique" | "library-bench-nested" => {
                    let start = match name {
                        "library-bench-unique" => 14174,
                        "library-bench-nested" => 14340,
                        _ => 14111,
                    };
                    if !self.library_bench_cycle(ctx, raw, self.clipboard_phase - start, name)? {
                        return Ok(false);
                    }
                }
                "selection-endpoint" => self.selection_endpoint_cycle(ctx, raw, self.clipboard_phase - 14509)?,
                "selection-copy-endpoint" => self.endpoint_copy_cycle(ctx, raw, self.clipboard_phase - 19289)?,
                "endpoint-group" => self.endpoint_group_cycle(ctx, raw, self.clipboard_phase - 19346)?,
                "member-component" => self.member_component_cycle(ctx, raw, self.clipboard_phase - 19386)?,
                "member-unique" => self.member_unique_cycle(ctx, raw, self.clipboard_phase - 19448)?,
                "selection-feedback" => self.selection_feedback_cycle(ctx, raw, self.clipboard_phase - 19524)?,
                "transform-context" => self.transform_context_cycle(ctx, raw, self.clipboard_phase - 19571)?,
                "member-unique-mixed" => self.member_unique_mixed_cycle(ctx, raw, self.clipboard_phase - 19643)?,
                "member-unique-many" => self.member_unique_many_cycle(ctx, raw, self.clipboard_phase - 19690)?,
                "enter-mixed" => self.enter_mixed_cycle(ctx, raw, self.clipboard_phase - 19734)?,
                "explode-mixed" => self.explode_mixed_cycle(ctx, raw, self.clipboard_phase - 19784)?,
                "unlock-context" => self.unlock_context_cycle(ctx, raw, self.clipboard_phase - 19825)?,
                "lock-mixed" => self.lock_mixed_cycle(ctx, raw, self.clipboard_phase - 19875)?,
                "align-face" => self.align_face_cycle(ctx, raw, self.clipboard_phase - 19912)?,
                "soften-faces" => self.soften_faces_cycle(ctx, raw, self.clipboard_phase - 19971)?,
                "show-edge" => self.show_edge_cycle(ctx, raw, self.clipboard_phase - 20026)?,
                "explode-many" => self.explode_many_cycle(ctx, raw, self.clipboard_phase - 20084)?,
                "unique-container" => self.unique_container_cycle(ctx, raw, self.clipboard_phase - 20136)?,
                "explode-complete" => self.explode_complete_cycle(ctx, raw, self.clipboard_phase - 20187)?,
                "fit-reference" => self.fit_reference_cycle(ctx, raw, self.clipboard_phase - 20245)?,
                "cut-corner" => self.cut_corner_cycle(ctx, raw, self.clipboard_phase - 20307)?,
                "member-corner" => self.member_corner_cycle(ctx, raw, self.clipboard_phase - 20349)?,
                "rotated-values" => self.rotated_values_cycle(ctx, raw, self.clipboard_phase - 20394)?,
                "rotated-front" => self.rotated_front_cycle(ctx, raw, self.clipboard_phase - 20437)?,
                "rotated-inset" => self.rotated_inset_cycle(ctx, raw, self.clipboard_phase - 20478)?,
                "rotated-scope" => self.rotated_scope_cycle(ctx, raw, self.clipboard_phase - 20529)?,
                "rotated-lock" => self.rotated_lock_cycle(ctx, raw, self.clipboard_phase - 20591)?,
                "rotated-border" => self.rotated_border_cycle(ctx, raw, self.clipboard_phase - 20622)?,
                "rotated-axes" => self.rotated_axes_cycle(ctx, raw, self.clipboard_phase - 20668)?,
                "rotated-placed" => self.rotated_placed_cycle(ctx, raw, self.clipboard_phase - 20724)?,
                "rotated-alt" => self.rotated_alt_cycle(ctx, raw, self.clipboard_phase - 20756)?,
                "mixed-many" => {
                    if !self.mixed_many_cycle(ctx, raw, self.clipboard_phase - 20799)? {
                        return Ok(false);
                    }
                }
                "cabinet-task" => {
                    if !self.cabinet_task_cycle(ctx, raw, self.clipboard_phase - 21224)? {
                        return Ok(false);
                    }
                }
                "plate-task" => {
                    if !self.plate_task_cycle(ctx, raw, self.clipboard_phase - 21288)? {
                        return Ok(false);
                    }
                }
                "array-task" => {
                    if !self.array_task_cycle(ctx, raw, self.clipboard_phase - 21334)? {
                        return Ok(false);
                    }
                }
                "furniture-task" => {
                    if !self.furniture_task_cycle(ctx, raw, self.clipboard_phase - 21435)? {
                        return Ok(false);
                    }
                }
                "appearance" => self.appearance_cycle(ctx, raw, self.clipboard_phase - 21613)?,
                "ui-states" => self.ui_states_cycle(ctx, raw, self.clipboard_phase - ui_states::START)?,
                "roof-task" => {
                    if !self.roof_task_cycle(ctx, raw, self.clipboard_phase - 21530)? {
                        return Ok(false);
                    }
                }
                "release-copy" => {
                    if !self.release_copy_cycle(ctx, raw, self.clipboard_phase - 21156)? {
                        return Ok(false);
                    }
                }
                "wrap-shell" => {
                    if !self.wrap_shell_cycle(ctx, raw, self.clipboard_phase - 21105)? {
                        return Ok(false);
                    }
                }
                "release-shell" => {
                    if !self.release_shell_cycle(ctx, raw, self.clipboard_phase - 21052)? {
                        return Ok(false);
                    }
                }
                "unique-shell" => {
                    if !self.unique_shell_cycle(ctx, raw, self.clipboard_phase - 21016)? {
                        return Ok(false);
                    }
                }
                "mixed-nested" => {
                    if !self.mixed_nested_cycle(ctx, raw, self.clipboard_phase - 20961)? {
                        return Ok(false);
                    }
                }
                "mixed-families" => {
                    if !self.mixed_instance_cycle(
                        ctx, raw, self.clipboard_phase - 20914, mixed_families::Left::Instance,
                    )? {
                        return Ok(false);
                    }
                }
                "mixed-instance" => {
                    if !self.mixed_instance_cycle(
                        ctx, raw, self.clipboard_phase - 20867, mixed_families::Left::Sheet,
                    )? {
                        return Ok(false);
                    }
                }
                "mixed-corner" => {
                    if !self.mixed_corner_cycle(ctx, raw, self.clipboard_phase - 20833)? {
                        return Ok(false);
                    }
                }
                "weld-history" => self.welded_history_cycle(ctx, raw, self.clipboard_phase - 14922)?,
                "guide-history-array" | "guide-history-weld" | "guide-history-delete" => {
                    self.guide_history_cycle(ctx, raw, self.clipboard_phase + 34 - end, name)?;
                }
                "hover-delete" | "hover-delete-priority" => {
                    self.local_history_cycle(ctx, raw, self.clipboard_phase + 31 - end, name)?;
                }
                "component-undo-selection" | "delete-undo-face" | "delete-undo-edge" => {
                    let length = if name == "component-undo-selection" { 34 } else { 25 };
                    self.local_history_cycle(ctx, raw, self.clipboard_phase + length - end, name)?;
                }
                "group-undo-move" | "group-explode-selection" => self.mixed_group_history_cycle(
                    ctx, raw, self.clipboard_phase + 28 - end, name == "group-explode-selection",
                )?,
                "mixed-unique" => self.mixed_unique_cycle(ctx, raw, self.clipboard_phase - 14621)?,
                "mixed-replace" => self.mixed_replace_cycle(ctx, raw, self.clipboard_phase - 17577, name)?,
                "group-feedback" => self.group_feedback_cycle(ctx, raw, self.clipboard_phase - 14452, "group-feedback.fm")?,
                "selection-nested-boundary" => self.selection_nested_boundary_cycle(ctx, raw, self.clipboard_phase - 14412)?,
                "selection-boundary" => self.selection_boundary_cycle(ctx, raw, self.clipboard_phase - 14283)?,
                "library-starter" => self.library_starter_cycle(ctx, raw, self.clipboard_phase - 11458)?,
                "library-replace-selection" => self.library_replace_selection_cycle(ctx, raw, self.clipboard_phase - 14541)?,
                "library-nested" => self.library_nested_cycle(ctx, raw, self.clipboard_phase - 11410)?,
                "library-hidden" => self.library_hidden_cycle(ctx, raw, self.clipboard_phase - 11269)?,
                "library-unique" => self.library_unique_cycle(ctx, raw, self.clipboard_phase - 11242)?,
                "library-insert" => self.library_insert_cycle(ctx, raw, self.clipboard_phase - 11208)?,
                "library" => self.library_cycle(ctx, raw, self.clipboard_phase - 11175)?,
                "tree-child" => self.tree_child_cycle(ctx, raw, self.clipboard_phase - 11101)?,
                "tree-layer" => self.tree_layer_cycle(ctx, raw, self.clipboard_phase - 11025)?,
                "selection-layer" => self.selection_layer_cycle(ctx, raw, self.clipboard_phase - 17660, name)?,
                "mixed-layer" => self.mixed_layer_cycle(ctx, raw, self.clipboard_phase - 17753, name)?,
                "reference-layer" => self.reference_layer_cycle(ctx, raw, self.clipboard_phase - 17854)?,
                "section-layer" => self.section_layer_cycle(ctx, raw, self.clipboard_phase - 17948)?,
                "layer-membership" => self.layer_membership_cycle(ctx, raw, self.clipboard_phase - 18040)?,
                "member-layer" => {
                    if !self.member_layer_cycle(ctx, raw, self.clipboard_phase - 18129)? {
                        return Ok(false);
                    }
                }
                "qt-sections" => self.qt_sections_cycle(ctx, raw, self.clipboard_phase - 18203)?,
                "layer-folders" => self.layer_folders_cycle(ctx, raw, self.clipboard_phase - 18230)?,
                "layer-filter" => self.layer_filter_cycle(ctx, raw, self.clipboard_phase - 18318)?,
                "layer-print" => self.layer_print_cycle(ctx, raw, self.clipboard_phase - 18442)?,
                "layer-template" => self.layer_template_cycle(ctx, raw, self.clipboard_phase - 18548)?,
                "layer-new-hidden" => self.layer_new_hidden_cycle(ctx, raw, self.clipboard_phase - 18619)?,
                "layer-merge" => self.layer_merge_cycle(ctx, raw, self.clipboard_phase - 18700)?,
                "layer-bricks" => self.layer_bricks_cycle(ctx, raw, self.clipboard_phase - 18807)?,
                "layer-brick-project" => self.layer_brick_project_cycle(ctx, raw, self.clipboard_phase - 18898)?,
                "layer-opacity" => self.layer_opacity_cycle(ctx, raw, self.clipboard_phase - 18993)?,
                "layer-pens" => self.layer_pens_cycle(ctx, raw, self.clipboard_phase - 19064)?,
                "layer-legend" => {
                    let step = self.clipboard_phase - 19184;
                    // egui fades the popup over UI time. Two spare frames can
                    // still be translucent on a fast adapter. Keep checking the
                    // original colors and let the existing wall-clock guard run.
                    if matches!(step, 23 | 81 | 99) {
                        let key = egui::Id::new(("legend-capture-start", step));
                        let now = ctx.input(|i| i.time);
                        let start = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
                        if now - start < f64::from(ctx.style().animation_time) {
                            ctx.request_repaint();
                            return Ok(false);
                        }
                        eprintln!("layer-legend {step} settled after {:.3}s of UI time", now - start);
                    }
                    self.layer_legend_cycle(ctx, raw, step)?;
                }
                "tree-paint" => self.tree_paint_cycle(ctx, raw, self.clipboard_phase - 10972)?,
                "tree-instances" => self.tree_instances_cycle(ctx, raw, self.clipboard_phase - 10929)?,
                "tree-drop" => self.tree_drop_cycle(ctx, raw, self.clipboard_phase - 10865)?,
                "tree-heading" => self.tree_heading_cycle(ctx, raw, self.clipboard_phase - 10831)?,
                "owner-rims" | "nested-rims" | "mixed-rims" => {
                    self.owner_rims_cycle(ctx, raw, self.clipboard_phase + 26 - end, name)?
                }
                "loose-rims" => self.loose_rims_cycle(ctx, raw, self.clipboard_phase - 10127)?,
                "cut-curves" | "wrap-curves" => self.curve_family_cycle(
                    ctx, raw, self.clipboard_phase - if name == "cut-curves" { 10055 } else { 10100 },
                    name == "wrap-curves",
                )?,
                "transfer-twin" => self.transfer_twin_cycle(ctx, raw, self.clipboard_phase - 10022)?,
                "transfer-child" | "transfer-curves" => self.transfer_child_cycle(
                    ctx, raw, self.clipboard_phase + 38 - end, name == "transfer-curves",
                )?,
                "oblique-child" => self.oblique_child_cycle(ctx, raw, self.clipboard_phase - 9909)?,
                "child-values" => self.child_values_cycle(ctx, raw, self.clipboard_phase - 6656, "child-values.fm")?,
                "multi-values" => self.multi_values_cycle(ctx, raw, self.clipboard_phase - 6715)?,
                "aid-values" | "aid-weld" => {
                    self.aid_values_cycle(ctx, raw, self.clipboard_phase + 68 - end, name)?
                }
                "pane-fit" => self.pane_fit_cycle(ctx, raw, self.clipboard_phase - 6912)?,
                "brick-honeycomb" | "brick-block" | "brick-aac" | "brick-hollow"
                | "brick-perforated" | "brick-precast" => {
                    let steps = if name == "brick-honeycomb" { 71 } else { 79 };
                    self.brick_detail_cycle(ctx, raw, name, self.clipboard_phase - (end - steps))?
                }
                "reference-image" => self.reference_image_cycle(ctx, raw, self.clipboard_phase - 12277, "reference-image.fm")?,
                "reference-move" => self.reference_move_cycle(ctx, raw, self.clipboard_phase - 12523)?,
                "reference-opacity" => self.reference_property_cycle(ctx, raw, self.clipboard_phase - 12402, false)?,
                "reference-lock" => self.reference_lock_cycle(ctx, raw, self.clipboard_phase - 13006)?,
                "reference-explode" => self.reference_explode_cycle(ctx, raw, self.clipboard_phase - 13120)?,
                "reference-multi" => self.reference_multi_cycle(ctx, raw, self.clipboard_phase - 13507, "reference-multi.fm")?,
                "model-insert" => self.model_insert_cycle(ctx, raw, self.clipboard_phase - 13947)?,
                "model-file" | "model-legacy" | "model-legacy-paint" | "model-picture" => {
                    if !self.model_file_cycle(ctx, raw, self.clipboard_phase + 40 - end, name)? {
                        return Ok(false);
                    }
                }
                "scale-figure" => {
                    if !self.scale_figure_cycle(ctx,raw,self.clipboard_phase-13860)? {
                        return Ok(false);
                    }
                }
                "face-me" => self.face_me_cycle(ctx, raw, self.clipboard_phase - 13789)?,
                "reference-review" => self.reference_review_cycle(ctx, raw, self.clipboard_phase - 13657)?,
                "reference-group" => self.reference_group_cycle(ctx, raw, self.clipboard_phase - 13373)?,
                "reference-remove" => self.reference_remove_cycle(ctx, raw, self.clipboard_phase - 13240)?,
                "reference-scale" => self.reference_scale_cycle(ctx, raw, self.clipboard_phase - 12876)?,
                "reference-turn" => self.reference_turn_cycle(ctx, raw, self.clipboard_phase - 12745)?,
                "reference-size" => self.reference_property_cycle(ctx, raw, self.clipboard_phase - 12624, true)?,
                "texture-pins" => self.texture_pins_cycle(ctx, raw, self.clipboard_phase - 12216)?,
                "paint-sample" => self.paint_sample_cycle(ctx, raw, self.clipboard_phase - 12177)?,
                "terrain-build" => self.terrain_build_cycle(ctx, raw, self.clipboard_phase - 12063)?,
                "terrain-contour" => self.terrain_contour_cycle(ctx, raw, self.clipboard_phase - 11959)?,
                "site-trace" => self.site_trace_cycle(ctx, raw, self.clipboard_phase - 11897)?,
                "terrain-explode" | "solid-explode" => {
                    let terrain = name == "terrain-explode";
                    let start = if terrain { 14651 } else { 14713 };
                    if !self.special_explode_cycle(ctx, raw, self.clipboard_phase - start, terrain)? {
                        return Ok(false);
                    }
                }
                "terrain-brush" => {
                    if !self.terrain_cycle(ctx, raw, self.clipboard_phase - 11810, None)? {
                        return Ok(false);
                    }
                }
                "solid-transfer" | "solid-insert" | "terrain-transfer" | "terrain-insert" => {
                    let length = if name.starts_with("terrain-") { 119 } else { 86 };
                    if !self.container_transfer_cycle(ctx, raw, self.clipboard_phase + length - end, name)? {
                        return Ok(false);
                    }
                }
                "terrain-copy" | "terrain-cut" | "terrain-delete" => {
                    let length = match name {
                        "terrain-copy" => 119,
                        "terrain-cut" => 103,
                        _ => 79,
                    };
                    if !self.terrain_history_cycle(ctx, raw, self.clipboard_phase + length - end, name)? {
                        return Ok(false);
                    }
                }
                "solid-cut" | "solid-delete" => {
                    let length = if name == "solid-cut" { 81 } else { 54 };
                    if !self.solid_removal_cycle(ctx, raw, self.clipboard_phase + length - end, name)? {
                        return Ok(false);
                    }
                }
                "solid-copy" | "solid-turn" | "solid-clipboard" => {
                    if !self.solid_copy_cycle(ctx, raw, self.clipboard_phase + 81 - end, name)? {
                        return Ok(false);
                    }
                }
                "solid-text" | "solid-mixed" => {
                    let mixed = name == "solid-mixed";
                    let start = if mixed { 12338 } else { 11758 };
                    if !self.solid_text_cycle(ctx, raw, self.clipboard_phase - start, name)? {
                        return Ok(false);
                    }
                }
                "annotation-values" | "leader-ime" => {
                    let start = if name == "annotation-values" { 6855 } else { 11697 };
                    self.annotation_values_cycle(ctx, raw, self.clipboard_phase - start, name)?
                }
                "brick-mixed" => {
                    if !self.brick_mixed_cycle(ctx, raw, self.clipboard_phase - 6438)? {
                        return Ok(false);
                    }
                }
                "brick-bonds" => self.brick_bonds_cycle(ctx, raw, self.clipboard_phase - 6223)?,
                "brick-size" => self.brick_size_cycle(ctx, raw, self.clipboard_phase - 5928)?,
                "scale-values" => self.scale_values_cycle(ctx, raw, self.clipboard_phase - 5703, name)?,
                "paper-hatch" | "aggregate-hatch" | "stone-hatch" | "grain-hatch" | "band-hatch" | "paving-hatch" | "landscape-hatch" | "model-hatch" | "timber-hatch" => {
                    self.paper_hatch_cycle(ctx, raw, name, self.clipboard_phase + 50 - end)?
                }
                "scale-instance" => self.scale_values_cycle(ctx, raw, self.clipboard_phase - 7576, name)?,
                "nested-review" => self.nested_review_cycle(ctx, raw, self.clipboard_phase - 9706, "nested-review.fm")?,
                "mixed-review" => self.mixed_review_cycle(ctx, raw, self.clipboard_phase - 9753, "mixed-review.fm")?,
                "guide-scale" => self.scale_values_cycle(ctx, raw, self.clipboard_phase - 9651, name)?,
                "line-continue" => {
                    self.line_continue_cycle(ctx, raw, self.clipboard_phase - 5653)?
                }
                "family-division" => {
                    self.family_division_cycle(ctx, raw, self.clipboard_phase - 5596)?
                }
                "trace-soft" => self.trace_soft_cycle(ctx, raw, self.clipboard_phase - 5542)?,
                "division-values" => {
                    self.division_values_cycle(ctx, raw, self.clipboard_phase - 5492)?
                }
                "joined-line-values" => {
                    self.joined_line_values_cycle(ctx, raw, self.clipboard_phase - 5458)?
                }
                "box-switch" => {
                    self.box_switch_cycle(ctx, raw, self.clipboard_phase - 5406)?
                }
                "section-defaults" => {
                    self.section_defaults_cycle(ctx, raw, self.clipboard_phase - 5361)?
                }
                "section-style" => {
                    self.section_style_cycle(ctx, raw, self.clipboard_phase - 5312)?
                }
                "section-menu" => {
                    self.section_menu_cycle(ctx, raw, self.clipboard_phase - 5211)?
                }
                "box-motion" => {
                    self.box_motion_cycle(ctx, raw, self.clipboard_phase - 5148)?
                }
                "section-motion" => {
                    self.section_motion_cycle(ctx, raw, self.clipboard_phase - 5093)?
                }
                "mixed-preview" => {
                    self.mixed_preview_cycle(ctx, raw, self.clipboard_phase - 5050, "mixed-preview.fm")?
                }
                "follow-bend" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4983, name)?
                }
                "follow-panel" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4919, name)?
                }
                "angled-sphere" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4829, name)?
                }
                "circle-pull" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4766, name)?
                }
                "circle-rejoin" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4711, name)?
                }
                "circle-parts" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4671, name)?
                }
                "wire-sphere" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4581, name)?
                }
                "crossed-circles" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4510, name)?
                }
                "equator" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4459, name)?
                }
                "torus" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4388, name)?
                }
                "revolve" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4268, name)?
                }
                "follow-arc" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4150, name)?
                }
                "arc-across-copy" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 4061, name)?
                }
                "arc-across" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3919, name)?
                }
                "arc-scope-terrace" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3804, name)?
                }
                "arc-holes" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3649, name)?
                }
                "arc-boundary" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3596, name)?
                }
                "arc-junction" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3540, name)?
                }
                "arc-legacy" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3470, name)?
                }
                "arc-contact" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 3384, name)?
                }
                "arc-scope-fillet" => {
                    self.arc_fillet_cycle(ctx, raw, self.clipboard_phase - 3275, name)?
                }
                "arc-partition" => {
                    self.arc_partition_cycle(ctx, raw, self.clipboard_phase - 2349, name)?
                }
                "arc-wire" => self.arc_wire_cycle(ctx, raw, self.clipboard_phase - 2271)?,
                "arc-tangent" => self.arc_tangent_cycle(ctx, raw, self.clipboard_phase - 2210)?,
                "arc-values" => self.arc_values_cycle(ctx, raw, self.clipboard_phase - 2145)?,
                "pull-values" => self.pull_values_cycle(ctx, raw, self.clipboard_phase - 2082)?,
                "line-color" => self.line_color_cycle(ctx, raw, self.clipboard_phase - 8304)?,
                "model-lines" => self.model_lines_cycle(ctx, raw, self.clipboard_phase - 8273)?,
                "lin-import" => self.lin_cycle(ctx, raw, self.clipboard_phase - 8223, false)?,
                "layer-order" => self.layer_order_cycle(ctx, raw, self.clipboard_phase - 8603)?,
                "layer-rename" => self.layer_rename_cycle(ctx, raw, self.clipboard_phase - 8652)?,
                "layer-active" => self.layer_active_cycle(ctx, raw, self.clipboard_phase - 8703)?,
                "guide-array" => self.guide_array_cycle(ctx, raw, self.clipboard_phase - 8749)?,
                "move-base" => self.move_base_cycle(ctx, raw, self.clipboard_phase - 9046)?,
                "weld-paste" => self.welded_paste_cycle(ctx, raw, self.clipboard_phase - 8992)?,
                "sequence" => {
                    if !self.sequence_cycle(ctx, raw, self.clipboard_phase - 9510)? {
                        self.skip = 1;
                        return Ok(false);
                    }
                }
                "fold-turn" => self.fold_turn_cycle(ctx, raw, self.clipboard_phase - 9446, false)?,
                "turn-flat" => self.fold_turn_cycle(ctx, raw, self.clipboard_phase - 9478, true)?,
                "fold-box" => self.fold_box_cycle(ctx, raw, self.clipboard_phase - 9416)?,
                "fold-move" => self.fold_move_cycle(ctx, raw, self.clipboard_phase - 9378)?,
                "focus-return" | "pointer-return" => {
                    let start = if name == "focus-return" { 9362 } else { 11681 };
                    self.focus_return_cycle(ctx, raw, self.clipboard_phase - start, name)?
                }
                "zoom-lens" => self.zoom_lens_cycle(ctx, raw, self.clipboard_phase - 9336)?,
                "family-turn" => self.family_turn_cycle(ctx, raw, self.clipboard_phase - 9305)?,
                "direct-turn" => self.direct_turn_cycle(ctx, raw, self.clipboard_phase - 9276)?,
                "child-turn" => self.child_turn_cycle(ctx, raw, self.clipboard_phase - 9239)?,
                "move-turn" => self.move_turn_cycle(ctx, raw, self.clipboard_phase - 9204)?,
                "move-coordinates" => self.move_coordinates_cycle(ctx, raw, self.clipboard_phase - 9084)?,
                "weld-scope" | "weld-family" => {
                    self.welded_scope_cycle(ctx, raw, name, self.clipboard_phase + 50 - end)?
                }
                "weld-selection" | "weld-bridge" | "weld-reverse" => {
                    self.welded_selection_cycle(ctx, raw, name, self.clipboard_phase + 36 - end)?
                }
                "layer-isolation" => self.layer_isolation_cycle(ctx, raw, self.clipboard_phase - 8524)?,
                "layer-rows" => self.layer_rows_cycle(ctx, raw, self.clipboard_phase - 8466)?,
                "line-remove" => self.remove_line_cycle(ctx, raw, self.clipboard_phase - 8406)?,
                "line-text" => self.lin_cycle(ctx, raw, self.clipboard_phase - 8352, true)?,
                "layer-lines" => self.layer_line_cycle(ctx, raw, self.clipboard_phase - 8188)?,
                "pat-import" => {
                    let n = self.clipboard_phase - 8130;
                    match n {
                        7..=9 => {
                            if n == 7 {
                                let bytes = b"*Board,Boards\n0,0,0,0,2\n*Zig,Stagger\n20,0,0,2,3,3,-1,0,-1\n-45,1,2,0,4".to_vec();
                                ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-pat-file"), bytes));
                            }
                            preferences::click(ctx, raw, n - 7, "qa-import-pat")?;
                        }
                        10 | 11 => {}
                        54..=56 => {
                            if n == 54 {
                                let path = self.path.with_file_name("patterns.pat");
                                check(!path.exists(), "PAT fixture exists")?;
                                ctx.data_mut(|d| {
                                    d.insert_temp(egui::Id::new("qa-pat-destination"), path);
                                    d.insert_temp(egui::Id::new("qa-pat-before"),
                                        self.app.modeling.revision().unwrap().to_owned());
                                });
                            }
                            preferences::click(ctx, raw, n - 54, "qa-export-pat")?;
                        }
                        57 => {
                            let before = ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new("qa-pat-before")));
                            check(before.is_some() && self.app.modeling.revision() == before.as_deref()
                                && !self.app.dirty, "PAT export edited the document")?;
                            let text = std::fs::read_to_string(self.path.with_file_name("patterns.pat"))
                                .map_err(|e| e.to_string())?;
                            check(text.lines().filter(|line| line.starts_with('*')).count() == 44
                                && text.contains("*Zig, Stagger") && text.contains("*Board, Boards")
                                && text.contains("*IT-DIAG, "), "incomplete PAT export")?;
                            self.paper_hatch_cycle(ctx, raw, name, 49)?;
                        }
                        _ => self.paper_hatch_cycle(ctx, raw, name, if n < 7 { n } else { n - 5 })?,
                    }
                }
                "value-readout" | "calculation" => {
                    self.value_readout_cycle(ctx, raw, self.clipboard_phase + 55 - end, name)?
                }
                "drawing-values" => self.drawing_values_cycle(ctx, raw, self.clipboard_phase - 1981)?,
                "profile-values" => self.profile_values_cycle(ctx, raw, self.clipboard_phase - 1911)?,
                "shape-axes" => self.shape_axes_cycle(ctx, raw, self.clipboard_phase - 1860)?,
                "tape-axes" => {
                    let n = self.clipboard_phase - 1774;
                    if n == 6 {
                        // Two complete Ctrl taps switch Lines -> Points -> Measure.
                        let id = egui::Id::new("qa-tape-mode");
                        let tap = ctx.data(|d| d.get_temp::<u8>(id)).unwrap_or_default();
                        if tap < 4 {
                            if tap % 2 == 0 {
                                raw.modifiers = Modifiers::CTRL;
                            }
                            ctx.data_mut(|d| d.insert_temp(id, tap + 1));
                            return Ok(false);
                        }
                        check(self.app.tape_mode == super::TapeMode::Distance, "measure-only after two taps")?;
                    }
                    self.tape_axes_cycle(ctx, raw, n)?;
                }
                "move-axes" => self.move_axes_cycle(ctx, raw, self.clipboard_phase - 1736)?,
                "line-align" => self.line_align_cycle(ctx, raw, self.clipboard_phase - 1641)?,
                "line-points" => self.line_points_cycle(ctx, raw, self.clipboard_phase - 1577)?,
                "line-lock" => self.line_lock_cycle(ctx, raw, self.clipboard_phase - 1526)?,
                "line-inference" => {
                    self.line_inference_cycle(ctx, raw, self.clipboard_phase - 1483)?
                }
                "crossing" => self.crossing_cycle(ctx, raw, self.clipboard_phase - 1433)?,
                _ => self.clipboard_cycle(ctx, raw)?,
            }
            if matches!(
                name,
                "qt-scenes"
                    | "group-display"
                    | "save-history"
                    | "document-units"
                    | "dimension-style"
                    | "dimension-pull"
                    | "crossing"
                    | "line-inference"
                    | "line-lock"
                    | "line-points"
                    | "line-align"
                    | "move-axes"
                    | "tape-axes"
                    | "shape-axes"
                    | "profile-values"
                    | "drawing-values"
                    | "value-readout"
                    | "pull-values"
                    | "arc-values"
                    | "arc-tangent"
                    | "arc-wire"
                    | "arc-partition"
                    | "arc-fillet"
                    | "arc-enlarge"
                    | "arc-series"
                    | "arc-pull"
                    | "arc-copy"
                    | "arc-edit"
                    | "arc-scope"
                    | "arc-scope-pull"
                    | "arc-bridge"
                    | "arc-scope-draw"
                    | "arc-scope-fillet"
                    | "arc-contact"
                    | "arc-legacy"
                    | "arc-junction"
                    | "arc-boundary"
                    | "arc-holes"
                    | "arc-terrace"
                    | "arc-scope-terrace"
                    | "arc-across"
                    | "arc-across-edit"
                    | "arc-across-copy"
                    | "follow-arc"
                    | "revolve"
                    | "sphere"
                    | "torus"
                    | "equator"
                    | "crossed-circles"
                    | "wire-sphere"
                    | "circle-parts"
                    | "circle-rejoin"
                    | "circle-pull"
                    | "angled-sphere"
                    | "follow-panel"
                    | "follow-bend"
                    | "mixed-preview"
                    | "guide-array"
                    | "weld-selection"
                    | "weld-bridge"
                    | "weld-reverse"
                    | "weld-scope"
                    | "weld-family"
                    | "weld-paste"
                    | "move-base"
                    | "move-coordinates"
                    | "motion-coordinates"
                    | "move-turn"
                    | "child-turn"
                    | "direct-turn"
                    | "family-turn"
                    | "zoom-lens"
                    | "focus-return"
                    | "pointer-return"
                    | "fold-move"
                    | "fold-box"
                    | "fold-turn"
                    | "turn-flat"
                    | "sequence"
                    | "section-motion"
                    | "box-motion"
                    | "section-menu"
                    | "section-style"
                    | "section-defaults"
                    | "box-switch"
                    | "joined-line-values"
                    | "division-values"
                    | "trace-soft"
                    | "family-division"
                    | "line-continue"
                    | "scale-values"
                    | "layer-hatch"
                    | "brick-size"
                    | "wall-brick"
                    | "brick-joints"
                    | "brick-bonds"
                    | "brick-english"
                    | "brick-mixed"
                    | "copy-values"
                    | "motion-values"
                    | "child-values"
                    | "multi-values"
                    | "aid-values"
                    | "annotation-values"
                    | "leader-ime"
                    | "solid-text"
                    | "terrain-brush"
                    | "site-trace"
                    | "terrain-contour"
                    | "terrain-build"
                    | "paint-sample"
                    | "texture-pins"
                    | "reference-image"
                    | "solid-mixed"
                    | "reference-opacity"
                    | "reference-move"
                    | "reference-size"
                    | "reference-turn"
                    | "reference-scale"
                    | "reference-lock"
                    | "reference-explode"
                    | "reference-remove"
                    | "reference-group"
                    | "reference-multi"
                    | "reference-review"
                    | "face-me"
                    | "scale-figure"
                    | "model-insert"
                    | "model-file"
                    | "model-legacy"
                    | "model-legacy-paint"
                    | "model-picture"
                    | "pane-fit"
                    | "brick-honeycomb"
                    | "brick-block"
                    | "brick-aac"
                    | "brick-hollow"
                    | "brick-perforated"
                    | "brick-precast"
                    | "hinge"
                    | "hinge-continue"
                    | "guide-weld"
                    | "guide-scale"
                    | "nested-review"
                    | "mixed-review"
                    | "weld-group"
                    | "aid-weld"
                    | "oblique-child"
                    | "transfer-child"
                    | "transfer-curves"
                    | "transfer-twin"
                    | "cut-curves"
                    | "wrap-curves"
                    | "loose-rims"
                    | "owner-rims"
                    | "nested-rims"
                    | "mixed-rims"
                    | "earlier-rims"
                    | "near-panel"
                    | "front-wire"
                    | "tree-move"
                    | "tree-visibility"
                    | "box-extend"
                    | "tree-keys"
                    | "tree-range"
                    | "tree-filter"
                    | "tree-order"
                    | "tree-branch"
                    | "tree-lock"
                    | "tree-isolate"
                    | "tree-flags"
                    | "tree-heading"
                    | "tree-drop"
                    | "tree-instances"
                    | "tree-paint"
                    | "tree-layer"
                    | "tree-child"
                    | "library"
                    | "library-insert"
                    | "library-unique"
                    | "library-hidden"
                    | "library-replace"
                    | "library-kept"
                    | "library-rims"
                    | "library-nested"
                    | "library-replace-selection"
                    | "mixed-unique"
                    | "group-undo-move"
                    | "group-explode-selection"
                    | "component-undo-selection"
                    | "delete-undo-face"
                    | "delete-undo-edge"
                    | "weld-history"
                    | "guide-history-array"
                    | "guide-history-weld"
                    | "guide-history-delete"
                    | "guide-group-history"
                    | "guide-component-history"
                    | "guide-clipboard-copy"
                    | "guide-clipboard-cut"
                    | "annotation-clipboard-copy"
                    | "annotation-clipboard-cut"
                    | "annotation-group-history"
                    | "annotation-component-history"
                    | "annotation-move-copy"
                    | "annotation-move-array"
                    | "annotation-rotate-copy"
                    | "annotation-rotate-array"
                    | "annotation-explode-history"
                    | "annotation-explode-separated"
                    | "annotation-unique-history"
                    | "annotation-unique-vertex"
                    | "mixed-replace"
                    | "selection-layer"
                    | "mixed-layer"
                    | "reference-layer"
                    | "section-layer"
                    | "layer-membership"
                    | "member-layer"
                    | "qt-sections"
                    | "layer-folders"
                    | "layer-filter"
                    | "layer-print"
                    | "layer-template"
                    | "layer-new-hidden"
                    | "layer-merge"
                    | "layer-bricks"
                    | "layer-brick-project"
                    | "layer-opacity"
                    | "layer-pens"
                    | "layer-legend"
                    | "group-delete-history"
                    | "instance-cut-history"
                    | "child-copy-history"
                    | "child-turn-history"
                    | "child-mixed-history"
                    | "terrain-explode"
                    | "solid-explode"
                    | "solid-copy"
                    | "solid-turn"
                    | "solid-clipboard"
                    | "hover-delete"
                    | "hover-delete-priority"
                    | "hover-delete-group"
                    | "solid-cut"
                    | "solid-delete"
                    | "terrain-copy"
                    | "terrain-cut"
                    | "terrain-delete"
                    | "solid-transfer"
                    | "solid-insert"
                    | "terrain-transfer"
                    | "terrain-insert"
                    | "library-starter"
                    | "library-bench"
                    | "library-bench-unique"
                    | "library-bench-nested"
                    | "selection-boundary"
                    | "selection-nested-boundary"
                    | "group-feedback"
                    | "selection-endpoint"
                    | "selection-copy-endpoint"
                    | "endpoint-group"
                    | "member-component"
                    | "member-unique"
                    | "selection-feedback"
                    | "transform-context"
                    | "member-unique-mixed"
                    | "member-unique-many"
                    | "enter-mixed"
                    | "explode-mixed"
                    | "unlock-context"
                    | "lock-mixed"
                    | "align-face"
                    | "soften-faces"
                    | "show-edge"
                    | "explode-many"
                    | "unique-container"
                    | "explode-complete"
                    | "fit-reference"
                    | "cut-corner"
                    | "member-corner"
                    | "rotated-values"
                    | "rotated-front"
                    | "rotated-inset"
                    | "rotated-scope"
                    | "rotated-lock"
                    | "rotated-border"
                    | "rotated-axes"
                    | "rotated-placed"
                    | "rotated-alt"
                    | "mixed-many"
                    | "mixed-corner"
                    | "mixed-instance"
                    | "mixed-families"
                    | "mixed-nested"
                    | "unique-shell"
                    | "release-shell"
                    | "wrap-shell"
                    | "cabinet-task"
                    | "plate-task"
                    | "array-task"
                    | "furniture-task"
                    | "roof-task"
                    | "appearance"
                    | "ui-states"
                    | "release-copy"
                    | "parts-panel"
                    | "split-parts"
                    | "part-skins"
                    | "brick-scale"
                    | "guide-group"
                    | "weld-multi"
                    | "weld-values"
                    | "weld-turn"
                    | "scale-instance"
                    | "paper-hatch"
                    | "aggregate-hatch"
                    | "stone-hatch"
                    | "grain-hatch"
                    | "band-hatch"
                    | "paving-hatch"
                    | "landscape-hatch"
                    | "model-hatch"
                    | "timber-hatch"
                    | "pat-import"
                    | "layer-lines"
                    | "lin-import"
                    | "model-lines"
                    | "line-color"
                    | "line-text"
                    | "line-remove"
                    | "layer-rows"
                    | "layer-isolation"
                    | "layer-order"
                    | "layer-rename"
                    | "layer-active"
                    | "calculation"
            ) {
                self.clipboard_phase += 1;
                // Keep Shift held across keystrokes. Do not pad component
                // clicks with idle frames that can outlast the double-click
                // interval on a software adapter.
                let continuous = (name == "line-lock" && raw.modifiers.shift)
                    || (matches!(name, "weld-scope" | "weld-family" | "weld-group" | "move-coordinates" | "selection-nested-boundary"
                        | "mixed-review" | "nested-review" | "member-corner" | "child-mixed-history")
                        && raw.events.iter().any(|e| matches!(e, Event::PointerButton { .. })));
                self.skip = if continuous { 0 } else { 2 };
            }
            if self.clipboard_phase == end {
                self.finish_suite(name);
            }
            return Ok(false);
        }
        if n == 0 && self.suites.includes("rotation") && self.rotation.pending() {
            self.rotation_cycle(ctx, raw)?;
            if !self.rotation.pending() {
                self.finish_suite("rotation");
            }
            return Ok(false);
        }
        if n == 0 && self.suites.includes("inset") && self.inset.pending() {
            self.inset_cycle(ctx, raw)?;
            if !self.inset.pending() {
                self.finish_suite("inset");
            }
            return Ok(false);
        }
        if n == 0 && self.suites.includes("window") && self.window_phase < window::PHASES {
            self.window_cycle(ctx, raw)?;
            if self.window_phase == window::PHASES {
                self.finish_suite("window");
            }
            return Ok(false);
        }
        if n == 0 && !self.room.is_guided() && self.suites.includes("room") && self.room.pending() {
            self.room_cycle(ctx, raw)?;
            if !self.room.pending() {
                self.finish_suite("room");
            }
            return Ok(false);
        }
        if n == 0 && self.suites.includes("guide-room") {
            if !self.room.is_guided() {
                self.room = room::Room::guided();
            }
            if self.room.pending() {
                self.room_cycle(ctx, raw)?;
                if !self.room.pending() {
                    self.finish_suite("guide-room");
                }
                return Ok(false);
            }
        }
        if !self.suites.includes("modeling") {
            return Ok(true);
        }
        if n == 0 && self.path_phase < 47 {
            self.path_cycle(ctx, raw)?;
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
            53 => raw.events.push(Event::Text("5500mm".into())),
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
                        && ((bx - cx).abs() - 5.5).abs() < 1e-5,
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

// Keep the QA surface renderable for GPU readback without presenting it to
// the user. Install before eframe's first ShowWindow, which rewrites styles.
#[cfg(windows)]
mod passive_window {
    use eframe::{egui, wgpu::rwh::{HasWindowHandle, RawWindowHandle}};
    use std::io::{Error, Result};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    };

    fn style(bits: u32) -> u32 {
        (bits | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT)
            & !(WS_EX_APPWINDOW | WS_EX_TOPMOST)
    }

    fn place(pos: &mut WINDOWPOS) {
        pos.flags |= SWP_NOACTIVATE;
        if pos.flags & SWP_SHOWWINDOW != 0 || pos.flags & SWP_NOZORDER == 0 {
            pos.flags &= !SWP_NOZORDER;
            pos.hwndInsertAfter = HWND_BOTTOM;
        }
    }

    unsafe extern "system" fn guard(
        hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, id: usize, _: usize,
    ) -> LRESULT {
        // SAFETY: installed only on our own HWND on its creating thread.
        // Windows lends these writable structures for the duration of each message.
        unsafe {
            match msg {
                WM_STYLECHANGING if w as i32 == GWL_EXSTYLE && l != 0 => {
                    let change = &mut *(l as *mut STYLESTRUCT);
                    change.styleNew = style(change.styleNew);
                }
                WM_WINDOWPOSCHANGING if l != 0 => place(&mut *(l as *mut WINDOWPOS)),
                WM_MOUSEACTIVATE => return MA_NOACTIVATEANDEAT as LRESULT,
                WM_NCDESTROY => { RemoveWindowSubclass(hwnd, Some(guard), id); }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, w, l)
        }
    }

    pub(super) fn check(window: &impl HasWindowHandle, install: bool) -> Result<()> {
        let RawWindowHandle::Win32(handle) = window.window_handle().map_err(Error::other)?.as_raw() else {
            return Err(Error::other("Expected a Win32 replay window"));
        };
        // SAFETY: eframe owns this live window. No handles leave the event thread.
        unsafe {
            let hwnd = handle.hwnd.get() as HWND;
            if install {
                if IsWindowVisible(hwnd) != 0 || SetWindowSubclass(hwnd, Some(guard), 1, 0) == 0 {
                    return Err(Error::other("Cannot protect replay before first show"));
                }
                let bits = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                SetWindowLongW(hwnd, GWL_EXSTYLE, style(bits) as i32);
                if SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA) == 0 ||
                    SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED) == 0 {
                    return Err(Error::last_os_error());
                }
            }
            let current = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let mut alpha = 255;
            let mut flags = 0;
            if current != style(current) || GetForegroundWindow() == hwnd
                || GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags) == 0
                || flags & LWA_ALPHA == 0 || alpha != 0
            {
                return Err(Error::other("Replay lost passive window protection"));
            }
        }
        if install {
            eprintln!("Background replay protected before first show: bottom, alpha=0, no activation, mouse passthrough");
        }
        Ok(())
    }

    pub(super) struct PassiveOutput;

    impl egui::Plugin for PassiveOutput {
        fn debug_name(&self) -> &'static str { "Passive replay output" }

        fn output_hook(&mut self, output: &mut egui::FullOutput) {
            use egui::ViewportCommand::*;
            // Keep egui events inside the test, away from the OS clipboard,
            // browser, real pointer and the user's foreground window.
            output.platform_output.commands.clear();
            output.viewport_output.retain(|id, _| *id == egui::ViewportId::ROOT);
            for view in output.viewport_output.values_mut() {
                view.commands.retain(|cmd| !matches!(cmd,
                    Focus | RequestUserAttention(_) | CursorPosition(_) | CursorGrab(_)
                    | CursorVisible(_) | WindowLevel(_) | MousePassthrough(_) | Visible(_)
                    | StartDrag | BeginResize(_)
                ));
            }
        }
    }

    #[test]
    fn replay_window_keeps_passive_styles_and_bottom_during_first_show() {
        let flags = style(WS_EX_APPWINDOW | WS_EX_TOPMOST | WS_EX_ACCEPTFILES);
        assert_eq!(flags, WS_EX_ACCEPTFILES | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            | WS_EX_LAYERED | WS_EX_TRANSPARENT);
        for f in [SWP_SHOWWINDOW | SWP_NOZORDER, SWP_FRAMECHANGED] {
            let mut pos = WINDOWPOS { flags: f, hwndInsertAfter: HWND_TOPMOST, ..Default::default() };
            place(&mut pos);
            assert_eq!(pos.hwndInsertAfter, HWND_BOTTOM);
            assert_eq!(pos.flags, (f | SWP_NOACTIVATE) & !SWP_NOZORDER);
        }
    }

    #[test]
    fn replay_window_filters_external_actions_but_keeps_readback() {
        use egui::ViewportCommand::*;
        let ctx = egui::Context::default();
        ctx.add_plugin(PassiveOutput);
        let output = ctx.run(Default::default(), |ctx| {
            ctx.copy_text("qa".into());
            for cmd in [
                Focus, MousePassthrough(false), WindowLevel(egui::WindowLevel::AlwaysOnTop),
                CursorPosition(egui::Pos2::ZERO), Screenshot(Default::default()), Close,
            ] {
                ctx.send_viewport_cmd(cmd);
            }
        });
        assert!(output.platform_output.commands.is_empty());
        assert!(matches!(output.viewport_output[&egui::ViewportId::ROOT].commands.as_slice(),
            [Screenshot(_), Close]));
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
        // Check the window's real input before the replay supplies its own
        // synthetic focus. Never claim background coverage after activation.
        if self.background && (raw.focused || raw.events.iter().any(|e| matches!(e, Event::WindowFocused(true)))) {
            let _ = self.done.send(Err("Background replay received OS focus".into()));
            self.app.finish_close(ctx);
            return;
        }
        raw.events
            .retain(|event| matches!(event, Event::Screenshot { .. }));
        raw.dropped_files.clear();
        raw.hovered_files.clear();
        // A covered window may receive its next frame seconds later. Feed
        // injected gestures a bounded frame delta, so an idle compositor
        // cannot turn a scripted click into a hold. Keep the real focus
        // check above and all watchdogs and measurements on wall time.
        if self.background && let Some(now) = raw.time
            && let Some(last) = self.last_input_time.replace(now)
        {
            let dt = (now - last).max(0.);
            if dt > 0.25 {
                eprintln!("background frame gap {dt:.3}s at phase {}", self.clipboard_phase);
            }
            raw.time = Some(ctx.input(|i| i.time) + dt.min(0.05));
        }
        raw.focused = true;
        raw.modifiers = Modifiers::NONE;
        let phase = self.clipboard_phase;
        if self.stage == 0 {
            self.step_screenshots.extend(raw.events.iter().cloned());
        }
        let result = self.drive(ctx, raw);
        if self.stage == 0 {
            ui_states::hold_file_hover(raw, self.clipboard_phase);
        }
        if phase != self.clipboard_phase || self.stage != 0 {
            self.step_screenshots.clear();
        }
        let outcome = match result {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(error) => Err(format!("stage {}: {error}", self.stage)),
        };
        let _ = self.done.send(outcome);
        self.app.finish_close(ctx);
    }
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        #[cfg(windows)]
        if self.background && !self.app.closing && let Err(error) = passive_window::check(frame, false) {
            let _ = self.done.send(Err(error.to_string()));
            self.app.finish_close(ctx);
            return;
        }
        self.app.update(ctx, frame);
        if (ui_states::START..ui_states::END).contains(&self.clipboard_phase) {
            ui_states::observe(ctx);
        }
        // Inspect only the front dialog, after painting and before egui drains
        // its shapes. A matching name in the outliner must not count as a review.
        if self.app.dialog.is_some()
            && let Some(output) = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("read-container-review")))
            && let Some(layer) = ctx.memory(|m| m.top_modal_layer())
        {
            let labels = ctx.graphics(|g| {
                g.get(layer)
                    .into_iter()
                    .flat_map(|list| list.all_entries())
                    .filter_map(|entry| match &entry.shape {
                        egui::Shape::Text(t) if entry.clip_rect.intersects(t.visual_bounding_rect()) => {
                            Some(t.galley.text().to_owned())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            });
            ctx.data_mut(|d| d.insert_temp(output, labels));
        }
        ctx.request_repaint();
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let background = std::env::var("FORMO_QA_BACKGROUND").as_deref() == Ok("1");
    if background && !cfg!(windows) {
        return Err(Error::other("FORMO_QA_BACKGROUND=1 requires Windows focus protection.").into());
    }
    // Windows can report the same temporary directory through an 8.3
    // current path and long-form environment variables.
    let cwd = std::env::current_dir()?;
    let dir = cwd.canonicalize()?;
    let location = |key| std::env::var_os(key).and_then(|v| PathBuf::from(v).canonicalize().ok());
    let data = dir.join("testdata");
    if location("FORMO_WORKBENCH_DATA_DIR").as_ref() != Some(&data)
        || location("FORMO_QA_SCREENSHOTS").as_ref() != Some(&dir)
        || std::fs::read_dir(&data)?.next().is_some()
    {
        return Err(
            Error::other("Use a fresh isolated testdata directory and QA capture folder.").into(),
        );
    }
    let suites = Suites::requested()?;
    let selected = suites.0.join(",");
    // Optional layout matrix for running the same interactions at different
    // sizes. Exercise the real preference loader in the isolated QA profile.
    let mut window = [1500., 880.];
    let mut navigation = crate::viewport::NavigationPreferences {
        chinese: true,
        ..Default::default()
    };
    let layout = std::env::var_os("FORMO_QA_LAYOUT");
    if let Some(layout) = &layout {
        let value = layout.to_string_lossy();
        let mut parts = value.split(',');
        window = match parts.next() {
            Some("1280x720") => [1280., 720.],
            Some("1680x960") => [1680., 960.],
            Some("1920x1080") => [1920., 1080.],
            _ => return Err(Error::other("Unknown QA window size").into()),
        };
        navigation.sidebar_labels = match parts.next() {
            Some("icons") => false,
            Some("labels") => true,
            _ => return Err(Error::other("Expected icons or labels").into()),
        };
        navigation.interface_theme = match parts.next() {
            Some("light") => crate::chrome::InterfaceTheme::Light,
            Some("dark") => crate::chrome::InterfaceTheme::Dark,
            _ => return Err(Error::other("Expected light or dark").into()),
        };
        navigation.chinese = match parts.next() {
            None => true,
            Some("en") => false,
            _ => return Err(Error::other("Expected optional en locale").into()),
        };
        if parts.next().is_some() {
            return Err(Error::other("Unexpected QA layout argument").into());
        }
        eprintln!("Replay layout: {value}");
    }
    if suites.includes("group-display") || suites.includes("appearance") || layout.is_some() {
        // Simulate a previous launch only after validating an empty private profile.
        let group_edit = if suites.includes("group-display") {
            json!({"mode":"fade","fade_strength":43,"hide_similar":true})
        } else {
            json!(super::GroupPreferences::default())
        };
        let prefs = json!({
            "navigation": navigation,
            "group_edit": group_edit
        });
        std::fs::File::create_new(data.join("standalone-preferences-v1.json"))?
            .write_all(&serde_json::to_vec(&prefs)?)?;
    }
    let path = cwd.join("replay.fm");
    std::fs::File::create_new(&path)?.write_all(&Document::default().export_fm())?;
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(window)
        .with_decorations(!cfg!(windows));
    let options = eframe::NativeOptions {
        viewport: if background {
            viewport.with_active(false)
                .with_taskbar(false)
                .with_window_level(egui::WindowLevel::AlwaysOnBottom)
                .with_mouse_passthrough(true)
        } else {
            viewport
        },
        depth_buffer: 24,
        ..Default::default()
    };
    #[cfg(windows)]
    let options = if let Ok(name) = std::env::var("FORMO_TRACE_NATIVE_ADAPTER") {
        if name.trim().is_empty() || std::env::var("FORMO_QA_WARP").as_deref() == Ok("1") {
            return Err(Error::other("Select one named hardware adapter or WARP.").into());
        }
        // Fail before creating a window if the requested adapter is missing.
        // Full hardware timings must never silently include a software run.
        let mut options = options;
        let eframe::egui_wgpu::WgpuSetup::CreateNew(config) = &options.wgpu_options.wgpu_setup
        else {
            return Err(Error::other("expected a new QA graphics context").into());
        };
        let gpu = crate::windows_gpu::open(config, Some(&name)).map_err(Error::other)?;
        options.wgpu_options.wgpu_setup = gpu.into();
        options
    } else if std::env::var("FORMO_QA_WARP").as_deref() == Ok("1") {
        let mut options = options;
        let eframe::egui_wgpu::WgpuSetup::CreateNew(config) = &mut options.wgpu_options.wgpu_setup
        else {
            return Err(Error::other("expected a new QA graphics context").into());
        };
        config.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
            adapters.iter().find(|adapter| {
                let info = adapter.get_info();
                info.backend == wgpu::Backend::Dx12
                    && info.device_type == wgpu::DeviceType::Cpu
                    && surface.is_none_or(|s| adapter.is_surface_supported(s))
            }).cloned().ok_or_else(|| "DX12 software adapter unavailable".to_owned())
        }));
        options
    } else {
        crate::with_windows_graphics(options)?
    };
    let (tx, rx) = mpsc::channel();
    eframe::run_native(
        "FORMO · Desktop replay",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            if background {
                passive_window::check(cc, true)?;
                cc.egui_ctx.add_plugin(passive_window::PassiveOutput);
            }
            let mut app = Workbench::standalone(cc, Some(path.clone()))?;
            if layout.is_some() && app.imports.navigation != navigation {
                return Err(Error::other("QA toolbar preferences were not restored").into());
            }
            if suites.includes("group-display") {
                let settings = app.imports.group_edit;
                if settings.fade() != 110 || !settings.hides(true) || settings.hides(false) {
                    return Err(Error::other("startup preferences were not restored").into());
                }
                eprintln!("group-display startup read passed");
                app.apply_group_display(&cc.egui_ctx, Default::default());
            }
            Ok(Box::new(Replay {
                suites,
                background,
                app,
                path,
                done: tx,
                suite_start: Instant::now(),
                clipboard_checkpoint: None,
                software_adapter: cc.wgpu_render_state.as_ref().is_some_and(|gpu| {
                    gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu
                }),
                last_input_time: None,
                step_screenshots: Vec::new(),
                old_save: None,
                selection_edit: None,
                blocked: None,
                checked_search: false,
                material_phase: 0,
                offset_phase: 0,
                cut_phase: 0,
                window_phase: 0,
                repeat_phase: 0,
                room: room::Room::default(),
                inset: inset::Inset::default(),
                rotation: rotation::Rotation::default(),
                window_id: None,
                path_phase: 0,
                path_retry: 0,
                path_id: None,
                drawing_pixels: None,
                removal_phase: 0,
                regroup_phase: 0,
                clipboard_phase: 0,
                dimension_panel: None,
                style_phase: 0,
                restore_phase: 0,
                checked_group_click: false,
                stage: 0,
                skip: 6,
            }))
        }),
    )?;
    rx.try_recv().map_err(Error::other)?.map_err(Error::other)?;
    if background {
        println!("PASS background replay without OS focus");
    }
    if !selected.is_empty() {
        println!("PASS selected desktop suites {selected}");
        return Ok(());
    }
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
