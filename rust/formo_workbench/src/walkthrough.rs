use std::{sync::mpsc, time::Duration};

use eframe::egui::{self, Align, Context, Id, Key, Pos2, RichText, Stroke, Ui, Vec2};
use glam::Vec3;
use serde::Deserialize;
use serde_json::json;

use super::{Tool, Workbench, inspector::field_row, units::ValueTarget};
use crate::{api, chrome};

const MOVE_KEYS: [Key; 6] = [Key::W, Key::S, Key::D, Key::A, Key::E, Key::Q];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Position,
    Walk,
    Look,
    FirstPerson,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Position, Self::Walk, Self::Look, Self::FirstPerson];

    pub(super) fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Position => ("Position Camera", "放置观察点"),
            Self::Walk => ("Walk", "步行"),
            Self::Look => ("Look Around", "环视"),
            Self::FirstPerson => ("First Person", "第一人称"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Position => "position_camera",
            Self::Walk => "walk",
            Self::Look => "look_around",
            Self::FirstPerson => "first_person",
        }
    }
}

#[derive(Deserialize)]
struct Preferences {
    eye_height: f32,
    look_sensitivity: u8,
}

#[derive(Clone, Copy)]
struct Drag {
    slot: usize,
    start: Pos2,
    last: Pos2,
    button: egui::PointerButton,
    base: Option<Vec3>,
}

type Reply = (u64, Option<usize>, Result<Preferences, String>);

pub(super) struct Walkthrough {
    mode: Option<Mode>,
    drag: Option<Drag>,
    focus: Option<Id>,
    focus_requested: bool,
    held: [bool; 6],
    prefs: Preferences,
    preference_sequence: u64,
    replies: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl Default for Walkthrough {
    fn default() -> Self {
        Self {
            mode: None,
            drag: None,
            focus: None,
            focus_requested: false,
            held: [false; 6],
            prefs: Preferences {
                eye_height: 1.68,
                look_sensitivity: 25,
            },
            preference_sequence: 0,
            replies: mpsc::channel(),
        }
    }
}

impl Walkthrough {
    pub(super) fn open(&self) -> bool {
        self.mode.is_some()
    }

    pub(super) fn active(&self, mode: Mode) -> bool {
        self.mode == Some(mode)
    }

    pub(super) fn close(&mut self) -> bool {
        let open = self.mode.take().is_some();
        self.drag = None;
        self.focus = None;
        self.focus_requested = false;
        self.held = [false; 6];
        open
    }

    fn request(&mut self, ctx: &Context, req: api::Request, slot: Option<usize>) {
        self.preference_sequence += 1;
        let sequence = self.preference_sequence;
        let tx = self.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(req, move |result| {
            let result = result.and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())
            });
            let _ = tx.send((sequence, slot, result));
            ctx.request_repaint();
        });
    }
}

impl Workbench {
    pub(super) fn load_walkthrough_preferences(&mut self, ctx: &Context) {
        let url = format!("{}/api/walkthrough-preferences", self.endpoint);
        self.walkthrough.request(ctx, api::Request::get(url), None);
    }

    pub(super) fn poll_walkthrough(&mut self) {
        while let Ok((sequence, slot, result)) = self.walkthrough.replies.1.try_recv() {
            if sequence != self.walkthrough.preference_sequence {
                continue;
            }
            match result {
                Ok(prefs) => {
                    let delta = prefs.eye_height - self.walkthrough.prefs.eye_height;
                    self.walkthrough.prefs = prefs;
                    if Some(self.viewport.slot()) == slot
                        && self
                            .walkthrough
                            .mode
                            .is_some_and(|mode| mode != Mode::Position)
                        && !self.viewport.locked
                    {
                        self.viewport.walkthrough_height(delta);
                    }
                }
                Err(error) if slot.is_some() => self.error = Some(error),
                Err(_) => {}
            }
        }
    }

    pub(super) fn open_walkthrough(&mut self, mode: Mode) {
        self.set_tool(Tool::Select);
        self.camera_open = false;
        self.inspector_open = Some(true);
        self.walkthrough.close();
        self.walkthrough.mode = Some(mode);
        self.walkthrough.focus_requested = true;
        if mode != Mode::Position && self.viewport.has_rect() && !self.viewport.locked {
            self.viewport.walkthrough_ready();
        }
    }

    pub(super) fn walkthrough_keyboard(&mut self, ctx: &Context, allowed: bool) {
        if self.walkthrough.mode != Some(Mode::FirstPerson) {
            return;
        }
        let focused = self
            .walkthrough
            .focus
            .is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)));
        if !allowed || !focused || self.viewport.locked {
            self.walkthrough.held = [false; 6];
            return;
        }
        ctx.input_mut(|input| {
            if !input.focused || input.modifiers.command || input.modifiers.ctrl {
                self.walkthrough.held = [false; 6];
                return;
            }
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let Some(index) = MOVE_KEYS.iter().position(|item| item == key) else {
                    return true;
                };
                if modifiers.command || modifiers.ctrl || *repeat {
                    return false;
                }
                self.walkthrough.held[index] = *pressed;
                false
            });
        });
    }

    pub(super) fn walkthrough_pane(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        interactive: bool,
        owns_pointer: bool,
    ) {
        let Some(mode) = self.walkthrough.mode else {
            return;
        };
        let slot = self.viewport.slot();
        let rect = response.rect;
        let focused = ui.input(|input| input.focused);
        if !focused || self.viewport.locked || self.busy {
            self.walkthrough.drag = None;
            self.walkthrough.held = [false; 6];
            return;
        }
        if self.walkthrough.focus_requested {
            response.request_focus();
            self.walkthrough.focus = Some(response.id);
            self.walkthrough.focus_requested = false;
        }
        if self.walkthrough.focus.is_some_and(|id| id != response.id) {
            self.walkthrough.held = [false; 6];
        }
        if self.walkthrough.drag.is_some_and(|drag| drag.slot != slot) {
            self.walkthrough.drag = None;
        }
        let (start, pointer, modifiers, dt) = ui.input(|input| {
            let start = input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } if rect.contains(*pos)
                    && (*button == egui::PointerButton::Primary
                        || mode == Mode::FirstPerson
                            && *button == egui::PointerButton::Secondary) =>
                {
                    Some((*pos, *button))
                }
                _ => None,
            });
            (
                start,
                input.pointer.latest_pos(),
                input.modifiers,
                input.stable_dt.clamp(0.0, 0.05),
            )
        });
        if interactive
            && owns_pointer
            && let Some((start, button)) = start
            && !self.viewport.cube_at(start)
        {
            response.request_focus();
            self.walkthrough.focus = Some(response.id);
            self.walkthrough.drag = Some(Drag {
                slot,
                start,
                last: start,
                button,
                base: (mode == Mode::Position)
                    .then(|| self.viewport.walkthrough_pick(start))
                    .flatten(),
            });
        }
        let qualified = response.has_focus() && !egui::Popup::is_any_open(ui.ctx());
        if mode == Mode::FirstPerson && qualified && !modifiers.ctrl && !modifiers.command {
            let [w, s, d, a, e, q] = self.walkthrough.held.map(|down| f32::from(u8::from(down)));
            let local = Vec3::new(w - s, d - a, e - q).normalize_or_zero();
            if local != Vec3::ZERO {
                let speed = if modifiers.shift { 4.5 } else { 1.5 };
                self.viewport.walkthrough_move(
                    local * speed * dt,
                    self.walkthrough.prefs.eye_height,
                    modifiers.alt,
                    local.z == 0.0,
                );
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        let Some(mut drag) = self.walkthrough.drag else {
            if mode == Mode::Position
                && interactive
                && let Some(base) = pointer.and_then(|pos| self.viewport.walkthrough_pick(pos))
            {
                self.viewport.draw_walkthrough_aim(
                    ui.painter(),
                    base,
                    None,
                    self.walkthrough.prefs.eye_height,
                );
            }
            return;
        };
        if !qualified || !interactive || !owns_pointer {
            self.walkthrough.drag = None;
            return;
        }
        let (released, down) = ui.input(|input| {
            (
                input.pointer.button_released(drag.button),
                input.pointer.button_down(drag.button),
            )
        });
        let cursor = pointer.unwrap_or(drag.last);
        let delta = cursor - drag.last;
        drag.last = cursor;
        let height = self.walkthrough.prefs.eye_height;
        match mode {
            Mode::Position => {
                if let Some(base) = drag.base {
                    let at = (cursor.distance(drag.start) > 6.0)
                        .then(|| self.viewport.walkthrough_pick(cursor))
                        .flatten();
                    self.viewport
                        .draw_walkthrough_aim(ui.painter(), base, at, height);
                    if released {
                        self.viewport.walkthrough_place(base, at, height);
                        self.walkthrough.mode = Some(Mode::Look);
                        self.walkthrough.drag = None;
                        ui.ctx().request_repaint();
                        return;
                    }
                }
            }
            Mode::Look if delta != Vec2::ZERO => {
                self.viewport.walkthrough_turn(
                    delta.x * 180.0 / rect.width().max(1.0),
                    delta.y * 90.0 / rect.height().max(1.0),
                );
                ui.ctx().request_repaint();
            }
            Mode::FirstPerson if delta != Vec2::ZERO => {
                let rate = f32::from(self.walkthrough.prefs.look_sensitivity) / 500.0;
                self.viewport
                    .walkthrough_turn(delta.x * rate, delta.y * rate);
                ui.ctx().request_repaint();
            }
            Mode::Walk => {
                let run = if modifiers.ctrl { 4.5 } else { 1.5 };
                let gain = |value: f32| {
                    if value.abs() < 4.0 {
                        0.0
                    } else {
                        (value / 150.0).clamp(-1.0, 1.0)
                    }
                };
                let horizontal = gain(cursor.x - drag.start.x);
                let vertical = gain(drag.start.y - cursor.y);
                if !released && (horizontal != 0.0 || vertical != 0.0) {
                    let local = if modifiers.shift {
                        Vec3::new(0.0, horizontal, vertical)
                    } else {
                        self.viewport.walkthrough_turn(horizontal * dt * 60.0, 0.0);
                        Vec3::new(vertical, 0.0, 0.0)
                    } * (run * dt);
                    self.viewport
                        .walkthrough_move(local, height, modifiers.alt, !modifiers.shift);
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
                let painter = ui.painter().with_clip_rect(rect);
                let colors = chrome::colors(ui);
                let stroke = Stroke::new(1.4_f32, colors.ink);
                for direction in [Vec2::X, Vec2::Y] {
                    painter.line_segment(
                        [drag.start - direction * 9.0, drag.start + direction * 9.0],
                        stroke,
                    );
                }
                painter.circle_stroke(drag.start, 4.0, Stroke::new(1.0_f32, colors.paper));
            }
            _ => {}
        }
        self.walkthrough.drag = (down && !released).then_some(drag);
    }

    pub(super) fn finish_walk_height(
        &mut self,
        ctx: &Context,
        slot: usize,
        text: String,
        value: Option<f32>,
    ) {
        if !self.walkthrough.open() || self.viewport.slot() != slot {
            return;
        }
        let Some(value) = value.filter(|value| (0.05..=100.0).contains(value)) else {
            self.error = Some(
                self.t(
                    "Enter an eye height between 0.05 and 100 m.",
                    "请输入 0.05 至 100 米的眼高。",
                )
                .into(),
            );
            ctx.data_mut(|data| data.insert_temp(Id::new("walkthrough_eye_draft"), text));
            return;
        };
        self.error = None;
        ctx.data_mut(|data| data.remove::<String>(Id::new("walkthrough_eye_draft")));
        if self.is_native() {
            let delta = value - self.walkthrough.prefs.eye_height;
            self.walkthrough.prefs.eye_height = value;
            if !self.walkthrough.active(Mode::Position) && !self.viewport.locked {
                self.viewport.walkthrough_height(delta);
            }
            return;
        }
        let url = format!("{}/api/walkthrough-preferences", self.endpoint);
        self.walkthrough.request(
            ctx,
            api::json_request(url, json!({"eye_height": value})),
            Some(slot),
        );
    }

    pub(super) fn walkthrough_hint(&self) -> Option<&str> {
        Some(match self.walkthrough.mode? {
            Mode::Position => self.t(
                "Click where to stand or drag toward what to look at.",
                "单击观察位置，或拖向要看的位置。",
            ),
            Mode::Walk => self.t(
                "Click and drag to walk. Drag farther to move faster.",
                "按住拖动步行，拖得越远速度越快。",
            ),
            Mode::Look => self.t(
                "Drag to look around. The eye stays where it is.",
                "拖动环视，观察点保持原位。",
            ),
            Mode::FirstPerson => self.t(
                "WASD to walk, Q/E to lower or raise, drag to look. Esc exits.",
                "WASD 步行，Q/E 升降，拖动环视，按 Esc 退出。",
            ),
        })
    }

    pub(super) fn walkthrough_panel(&mut self, ui: &mut Ui) {
        let Some(mode) = self.walkthrough.mode else {
            return;
        };
        let mut close = false;
        let colors = chrome::colors(ui);
        egui::TopBottomPanel::bottom("walkthrough_footer")
            .frame(
                egui::Frame::new()
                    .fill(colors.panel)
                    .inner_margin(super::inspector::panel_margin(ui, 16)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add(
                            egui::Button::new(self.t("Exit walk", "退出漫游"))
                                .min_size(Vec2::new(88.0, 36.0)),
                        )
                        .clicked();
                });
            });
        let mut picked = None;
        let mut length = None;
        egui::ScrollArea::vertical()
            .id_salt("walkthrough_panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(super::inspector::panel_margin(ui, 20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.label(
                            RichText::new(self.t("Viewport navigation", "视口导航")).size(22.0),
                        );
                        let (en, zh) = mode.label();
                        ui.label(RichText::new(self.t(en, zh)).color(colors.muted));
                        ui.label(RichText::new(self.t("Navigation mode", "导航模式")).size(17.0));
                        let columns = if ui.available_width() >= 292.0 { 2 } else { 1 };
                        let width =
                            (ui.available_width() - 8.0 * (columns - 1) as f32) / columns as f32;
                        for row in Mode::ALL.chunks(columns) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for &entry in row {
                                    let (en, zh) = entry.label();
                                    let label = self.t(en, zh);
                                    let (id, rect) = ui.allocate_space(Vec2::new(width, 40.0));
                                    if chrome::sidebar_tab(
                                        ui,
                                        rect,
                                        id,
                                        self.icons.image(entry.icon(), 18.0),
                                        label,
                                        entry == mode,
                                        Some(7.0),
                                    )
                                    .clicked()
                                    {
                                        picked = Some(entry);
                                    }
                                }
                            });
                        }
                        ui.separator();
                        ui.label(RichText::new(self.t("Eye level", "观察高度")).size(17.0));
                        let draft = Id::new("walkthrough_eye_draft");
                        let mut value = ui
                            .data(|data| data.get_temp::<String>(draft))
                            .unwrap_or_else(|| {
                                self.units.length(self.walkthrough.prefs.eye_height)
                            });
                        field_row(
                            ui,
                            if mode == Mode::Position {
                                self.t("Height offset", "高度偏移")
                            } else {
                                self.t("Eye height", "眼高")
                            },
                            |ui| {
                                let field = ui.add(chrome::dialog_input(
                                    egui::TextEdit::singleline(&mut value)
                                        .id(draft)
                                        .return_key(None),
                                ));
                                if field.changed() {
                                    ui.data_mut(|data| data.insert_temp(draft, value.clone()));
                                }
                                if field.has_focus()
                                    && ui.input_mut(|input| {
                                        input.consume_key(egui::Modifiers::NONE, Key::Escape)
                                    })
                                {
                                    ui.data_mut(|data| data.remove::<String>(draft));
                                    field.surrender_focus();
                                }
                                if field.has_focus()
                                    && ui.input_mut(|input| {
                                        input.consume_key(egui::Modifiers::NONE, Key::Enter)
                                    })
                                {
                                    length = Some(value.clone());
                                }
                            },
                        );
                        if let Some(hint) = self.walkthrough_hint() {
                            ui.separator();
                            ui.label(RichText::new(hint).color(colors.muted));
                            if mode == Mode::Walk {
                                ui.label(self.t(
                                    "Ctrl runs · Shift strafes or rises · Alt passes walls",
                                    "Ctrl 加速 · Shift 平移或升降 · Alt 穿墙",
                                ));
                            } else if mode == Mode::FirstPerson {
                                ui.label(
                                    self.t(
                                        "Shift runs · Alt passes walls",
                                        "Shift 加速 · Alt 穿墙",
                                    ),
                                );
                            }
                        }
                    });
            });
        if close {
            self.walkthrough.close();
        } else if let Some(mode) = picked {
            self.open_walkthrough(mode);
        } else if let Some(text) = length {
            let copy = text.clone();
            self.parse_measurements(
                ui.ctx(),
                ValueTarget::WalkHeight(self.viewport.slot()),
                "length",
                text,
                &[&copy],
            );
        }
    }
}
