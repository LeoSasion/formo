use std::sync::mpsc;

use eframe::egui::{self, Align, Color32, Context, Pos2, RichText, Ui, Vec2};
use glam::{Vec2 as Uv, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Tool, Workbench};
use crate::api::{self, Object};
use crate::chrome;
use crate::viewport::ViewportResponse;

pub(crate) const PIN_COLORS: [Color32; 4] = [
    Color32::from_rgb(183, 55, 67),
    Color32::from_rgb(34, 132, 95),
    Color32::from_rgb(47, 103, 164),
    Color32::from_rgb(196, 157, 55),
];

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
struct TileMap {
    anchor: [f32; 3],
    uv: [f32; 2],
    u: [f32; 3],
    v: [f32; 3],
}

impl TileMap {
    fn at(self, uv: Uv) -> Vec3 {
        let delta = uv - Uv::from_array(self.uv);
        Vec3::from_array(self.anchor)
            + Vec3::from_array(self.u) * delta.x
            + Vec3::from_array(self.v) * delta.y
    }

    fn gradients(self) -> Option<[Vec3; 2]> {
        let u = Vec3::from_array(self.u);
        let v = Vec3::from_array(self.v);
        let det = u.cross(v).length_squared();
        if !det.is_finite() || det < 1e-24 {
            return None;
        }
        let dot = u.dot(v);
        Some([
            (u * v.length_squared() - v * dot) / det,
            (v * u.length_squared() - u * dot) / det,
        ])
    }

    fn uv_at(self, point: Vec3) -> Option<Uv> {
        let [u, v] = self.gradients()?;
        let delta = point - Vec3::from_array(self.anchor);
        Some(Uv::from_array(self.uv) + Uv::new(u.dot(delta), v.dot(delta)))
    }

    fn uvw(self) -> Option<[[f32; 4]; 2]> {
        let [u, v] = self.gradients()?;
        let anchor = Vec3::from_array(self.anchor);
        Some([
            u.extend(self.uv[0] - u.dot(anchor)).to_array(),
            v.extend(self.uv[1] - v.dot(anchor)).to_array(),
        ])
    }
}

#[derive(Deserialize)]
struct Loaded {
    id: String,
    side: String,
    #[serde(flatten)]
    map: TileMap,
    normal: [f32; 3],
    material: Option<String>,
    revision: String,
}

#[derive(Clone, Copy)]
struct Working {
    map: TileMap,
    pins: [Uv; 4],
}

impl Working {
    fn start(map: TileMap) -> Self {
        let uv = Uv::from_array(map.uv);
        Self {
            map,
            pins: [uv, uv + Uv::X, uv + Uv::Y, uv + Uv::ONE],
        }
    }

    fn about_red(self, u: Vec3, v: Vec3) -> TileMap {
        TileMap {
            anchor: self.map.at(self.pins[0]).to_array(),
            uv: self.pins[0].to_array(),
            u: u.to_array(),
            v: v.to_array(),
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    before: Working,
    start: Pointer,
    moved: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_texture_position.rs"]
mod native;

struct Draft {
    #[cfg(not(target_arch = "wasm32"))]
    native: Option<native::Binding>,
    id: String,
    back: bool,
    entry: Working,
    work: Working,
    normal: Vec3,
    material: Option<String>,
    revision: String,
    undo: Vec<Working>,
    drag: Option<Drag>,
    lifted: Option<(usize, Vec3)>,
}

impl Draft {
    fn new(loaded: Loaded) -> Self {
        let entry = Working::start(loaded.map);
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            native: None,
            id: loaded.id,
            back: loaded.side == "back",
            entry,
            work: entry,
            normal: Vec3::from_array(loaded.normal).normalize_or_zero(),
            material: loaded.material,
            revision: loaded.revision,
            undo: Vec::new(),
            drag: None,
            lifted: None,
        }
    }

    fn changed(&self) -> bool {
        self.work
            .map
            .uvw()
            .zip(self.entry.map.uvw())
            .is_some_and(|(a, b)| {
                a.into_iter()
                    .flatten()
                    .zip(b.into_iter().flatten())
                    .any(|(a, b)| (a - b).abs() > 1e-7)
            })
    }

    fn transform_controls(&mut self, ui: &mut Ui, chinese: bool, popup: bool) {
        let t = |en, zh| if chinese { zh } else { en };
        let mut transform = None;
        ui.menu_button(t("Flip…", "翻转…"), |ui| {
            chrome::menu_style(ui.style_mut());
            ui.set_width(136.0);
            for (horizontal, en, zh) in
                [(true, "Horizontal", "水平"), (false, "Vertical", "垂直")]
            {
                if chrome::menu_row(ui, t(en, zh), "", false, true).clicked() {
                    let mut u = Vec3::from_array(self.work.map.u);
                    let mut v = Vec3::from_array(self.work.map.v);
                    if horizontal {
                        u = -u;
                    } else {
                        v = -v;
                    }
                    transform = Some(self.work.about_red(u, v));
                    ui.close();
                }
            }
        });
        ui.menu_button(t("Rotate…", "旋转…"), |ui| {
            chrome::menu_style(ui.style_mut());
            ui.set_width(136.0);
            for degrees in [90.0_f32, 180.0, 270.0] {
                if chrome::menu_row(ui, &format!("{degrees:.0}°"), "", false, true).clicked() {
                    let q = glam::Quat::from_axis_angle(
                        self.normal,
                        degrees.to_radians(),
                    );
                    transform = Some(self.work.about_red(
                        q * Vec3::from_array(self.work.map.u),
                        q * Vec3::from_array(self.work.map.v),
                    ));
                    ui.close();
                }
            }
        });
        let label = t("Reset", "重置");
        let reset = if popup {
            chrome::menu_row(ui, label, "", false, true)
        } else {
            ui.button(label)
        };
        #[cfg(feature = "qa-benchmark")]
        if popup {
            ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-uv-reset"), reset.rect.center()));
        }
        let next = if reset.clicked() {
            self.entry
        } else if let Some(map) = transform {
            Working { map, ..self.work }
        } else {
            return;
        };
        if self.work.map != next.map || self.work.pins != next.pins {
            self.undo.push(self.work);
            self.work = next;
        }
        self.lifted = None;
        if popup {
            ui.close();
        }
    }

    fn drag_to(&mut self, pointer: Pointer, free: bool) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        drag.moved |= pointer.screen.distance(drag.start.screen) > 4.0;
        if !drag.moved {
            return;
        }
        let before = drag.before;
        let mut point = pointer.world;
        let map = match drag.start.pin {
            Some(1) => {
                if let Some(snap) = pointer.snapped {
                    point = snap;
                }
                let pivot = before.map.at(before.pins[0]);
                let start = before.map.at(before.pins[1]) - pivot;
                let end = point - pivot;
                let lengths = (start.length(), end.length());
                if lengths.0 < 1e-9 || lengths.1 < 1e-9 {
                    return;
                }
                let turn = self.normal.dot(start.cross(end)).atan2(start.dot(end));
                let step = 15_f32.to_radians();
                let turn = if pointer.snapped.is_some() {
                    turn
                } else if free {
                    ((turn.to_degrees() * 10.0).round_ties_even() / 10.0).to_radians()
                } else {
                    (turn / step).round_ties_even() * step
                };
                let rotation = glam::Quat::from_axis_angle(self.normal, turn);
                let scale = lengths.1 / lengths.0;
                before.about_red(
                    rotation * Vec3::from_array(before.map.u) * scale,
                    rotation * Vec3::from_array(before.map.v) * scale,
                )
            }
            Some(2) => {
                if let Some(snap) = pointer.snapped {
                    point = snap;
                }
                let [red, green, blue, _] = before.pins;
                let (a, b) = (green - red, blue - red);
                let det = a.perp_dot(b);
                if det.abs() < 1e-12 {
                    return;
                }
                let pivot = before.map.at(red);
                let g = before.map.at(green) - pivot;
                let b_world = point - pivot;
                before.about_red(
                    (g * b.y - b_world * a.y) / det,
                    (b_world * a.x - g * b.x) / det,
                )
            }
            _ => {
                let delta = point - drag.start.world;
                let delta = if drag.start.pin == Some(0) {
                    pointer
                        .snapped
                        .map_or(delta, |snap| snap - before.map.at(before.pins[0]))
                } else {
                    delta
                };
                TileMap {
                    anchor: (Vec3::from_array(before.map.anchor) + delta).to_array(),
                    ..before.map
                }
            }
        };
        if map
            .uvw()
            .is_some_and(|rows| rows.into_iter().flatten().all(f32::is_finite))
        {
            self.work.map = map;
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TexturePreview<'a> {
    pub face: Option<usize>,
    pub loops: Option<&'a [Vec<Vec3>]>,
    pub id: &'a str,
    pub back: bool,
    pub normal: Vec3,
    pub origin: Vec3,
    pub axes: [Vec3; 2],
    pub pins: [Vec3; 4],
    pub rotation_start: Option<Vec3>,
    pub red_grab_offset: Option<Vec3>,
    pub lifted: Option<usize>,
    pub uvw: [[f32; 4]; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Pointer {
    pub world: Vec3,
    pub screen: Pos2,
    pub snapped: Option<Vec3>,
    pub pin: Option<usize>,
    pub on_face: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TexturePointer {
    pub press: Option<Pointer>,
    pub latest: Option<Pointer>,
    pub release: bool,
    pub down: bool,
    pub free: bool,
}

pub(crate) struct TextureContext {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub face: Option<usize>,
    pub id: String,
    pub back: bool,
    pub point: [f32; 3],
}

type Reply = (u64, Result<Loaded, String>);

pub(super) struct TexturePosition {
    pub(super) context: Option<TextureContext>,
    seq: u64,
    loading: bool,
    draft: Option<Draft>,
    replies: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl Default for TexturePosition {
    fn default() -> Self {
        Self {
            context: None,
            seq: 0,
            loading: false,
            draft: None,
            replies: mpsc::channel(),
        }
    }
}

impl TexturePosition {
    pub(super) fn open(&self) -> bool {
        self.loading || self.draft.is_some()
    }

    pub(super) fn close(&mut self) {
        self.seq += 1;
        self.loading = false;
        self.draft = None;
        self.context = None;
    }

    pub(super) fn interrupt_drag(&mut self) {
        if let Some(draft) = &mut self.draft
            && let Some(drag) = draft.drag.take()
        {
            draft.work = drag.before;
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| !draft.undo.is_empty())
    }

    pub(super) fn preview(&self) -> Option<TexturePreview<'_>> {
        let draft = self.draft.as_ref()?;
        let map = draft.work.map;
        let mut pins = draft.work.pins.map(|uv| map.at(uv));
        if let Some((pin, position)) = draft.lifted {
            pins[pin] = position;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let (face, loops) = draft
            .native
            .as_ref()
            .map(|b| (Some(b.face), Some(b.loops.as_slice())))
            .unwrap_or_default();
        #[cfg(target_arch = "wasm32")]
        let (face, loops) = (None, None);
        Some(TexturePreview {
            face,
            loops,
            id: &draft.id,
            back: draft.back,
            normal: draft.normal,
            origin: map.at(draft.work.pins[0]),
            axes: [Vec3::from_array(map.u), Vec3::from_array(map.v)],
            pins,
            red_grab_offset: draft.drag
                .filter(|drag| drag.start.pin == Some(0))
                .map(|drag| drag.before.map.at(drag.before.pins[0]) - drag.start.world),
            rotation_start: draft
                .drag
                .filter(|drag| drag.moved && drag.start.pin == Some(1))
                .map(|drag| drag.before.map.at(drag.before.pins[1])),
            lifted: draft.lifted.map(|(pin, _)| pin),
            uvw: map.uvw()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_pin_dial_reads_the_actual_angle_from_the_original_arm() {
        let mut texture = TexturePosition::default();
        let mut draft = Draft::new(Loaded {
            id: "face".into(),
            side: "front".into(),
            map: TileMap {
                anchor: [2.0, 3.0, 4.0],
                uv: [0.0; 2],
                u: Vec3::X.to_array(),
                v: Vec3::Y.to_array(),
            },
            normal: Vec3::Z.to_array(),
            material: None,
            revision: "test".into(),
        });
        let pivot = draft.work.map.at(draft.work.pins[0]);
        let start = Pointer {
            world: pivot + Vec3::X,
            screen: Pos2::ZERO,
            pin: Some(1),
            snapped: None,
            on_face: true,
        };
        draft.drag = Some(Drag {
            before: draft.work,
            start,
            moved: false,
        });
        texture.draft = Some(draft);
        assert!(texture.preview().unwrap().rotation_start.is_none());
        let target = pivot + glam::Quat::from_rotation_z(37.134_f32.to_radians()) * Vec3::X * 2.0;
        for (free, snapped, expected) in [
            (false, None, 30.0),
            (true, None, 37.1),
            (false, Some(target), 37.134),
        ] {
            let pointer = Pointer {
                screen: Pos2::new(50.0, 5.0),
                world: target,
                snapped,
                ..start
            };
            texture.draft.as_mut().unwrap().drag_to(pointer, free);
            let view = texture.preview().unwrap();
            assert_eq!(view.rotation_start, Some(start.world));
            assert_eq!(view.pins[0], pivot);
            let arm = view.pins[1] - pivot;
            assert!((arm.length() - 2.0).abs() < 1e-5);
            assert!((arm.y.atan2(arm.x).to_degrees() - expected).abs() < 1e-4);
        }
        texture.draft.as_mut().unwrap().drag = None;
        assert!(texture.preview().unwrap().rotation_start.is_none());
    }
}

impl Workbench {
    pub(super) fn texture_target(&self) -> Option<&Object> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        self.objects.iter().find(|obj| {
            obj.id == *id
                && obj.kind == "face"
                && obj.editable
                && obj.texture_sides.into_iter().any(|value| value)
        })
    }

    pub(super) fn texture_target_at_context(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            return self.native_texture_side().is_some();
        }
        self.texture_target().is_some_and(|object| {
            self.texture_position
                .context
                .as_ref()
                .is_none_or(|context| {
                    context.id != object.id || object.texture_sides[usize::from(context.back)]
                })
        })
    }

    pub(super) fn open_texture_position(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if let Some(draft) = self.native_texture_draft() {
                self.set_tool(Tool::Select);
                self.camera_open = false;
                self.inspector_open = Some(true);
                self.texture_position.draft = Some(draft);
            } else {
                self.error = Some(
                    self.t("Pick a visible textured face.", "请重新拾取可见贴图面。")
                        .into(),
                );
            }
            return;
        }
        let Some(object) = self.texture_target() else {
            return;
        };
        let id = object.id.clone();
        let at = self
            .texture_position
            .context
            .as_ref()
            .filter(|at| at.id == id && object.texture_sides[usize::from(at.back)]);
        let use_back = at.map_or(!object.texture_sides[0], |at| at.back);
        let point = at.map(|at| at.point);
        let side = if use_back { "back" } else { "front" };
        let Some(url) = self.session_url("texture-position") else {
            return;
        };
        self.set_tool(Tool::Select);
        self.camera_open = false;
        self.inspector_open = Some(true);
        self.texture_position.loading = true;
        let seq = self.texture_position.seq;
        let tx = self.texture_position.replies.0.clone();
        let ctx = ctx.clone();
        let req = api::json_request(url, json!({"id": id, "side": side, "point": point}));
        api::fetch(req, move |reply| {
            let reply = reply
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|err| err.to_string()));
            let _ = tx.send((seq, reply));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_texture_position(&mut self) {
        while let Ok((seq, result)) = self.texture_position.replies.1.try_recv() {
            if seq != self.texture_position.seq {
                continue;
            }
            self.texture_position.loading = false;
            match result {
                Ok(data) if self.modeling.revision() == Some(data.revision.as_str()) => {
                    self.texture_position.draft = Some(Draft::new(data));
                }
                Ok(_) => {}
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn texture_position_viewport(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        let yellow_hint = self.t(
            "The yellow pin displays perspective placement.",
            "黄色图钉仅显示透视定位。",
        );
        let Some(draft) = self.texture_position.draft.as_mut() else {
            return self.texture_position.loading;
        };
        let Some(input) = response.texture_pointer else {
            return true;
        };
        if let Some(press) = input.press {
            if let Some((pin, _)) = draft.lifted.take() {
                if let Some(uv) = draft.work.map.uv_at(press.snapped.unwrap_or(press.world)) {
                    draft.work.pins[pin] = uv;
                }
            } else if press.pin == Some(3) {
                self.error = Some(yellow_hint.into());
            } else if press.pin.is_some() || press.on_face {
                self.error = None;
                draft.drag = Some(Drag {
                    before: draft.work,
                    start: press,
                    moved: false,
                });
            } else {
                self.finish_texture_position(ctx);
                return true;
            }
        }
        if let Some(pointer) = input.latest {
            if let Some((_, position)) = draft.lifted.as_mut() {
                *position = pointer.snapped.unwrap_or(pointer.world);
            } else if input.down || input.release {
                draft.drag_to(pointer, input.free);
            }
        }
        if input.release
            && let Some(drag) = draft.drag.take()
        {
            if drag.moved && drag.before.map != draft.work.map {
                draft.undo.push(drag.before);
            } else if !drag.moved
                && let Some(pin) = drag.start.pin
            {
                draft.lifted = Some((pin, draft.work.map.at(draft.work.pins[pin])));
            }
        } else if !input.down && draft.drag.is_some() {
            let drag = draft.drag.take().unwrap();
            draft.work = drag.before;
        }
        true
    }

    pub(super) fn cancel_texture_position(&mut self) -> bool {
        if !self.texture_position.open() {
            return false;
        }
        if let Some(draft) = self.texture_position.draft.as_mut()
            && draft.lifted.take().is_some()
        {
            self.error = None;
            return true;
        }
        if let Some(draft) = self.texture_position.draft.as_mut()
            && (draft.changed() || draft.drag.is_some())
        {
            draft.work = draft.entry;
            draft.undo.clear();
            draft.lifted = None;
            draft.drag = None;
        } else {
            self.texture_position.close();
        }
        self.error = None;
        true
    }

    pub(super) fn finish_texture_position(&mut self, ctx: &Context) -> bool {
        if !self.texture_position.open() || self.busy {
            return false;
        }
        if let Some(draft) = self.texture_position.draft.take().filter(Draft::changed) {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                self.apply_native_position(ctx, draft, false);
                return true;
            }
            let side = if draft.back { "back" } else { "front" };
            self.edit(
                ctx,
                json!({"op":"texture_position", "id":draft.id, "side":side,
                                 "revision":draft.revision, "map":draft.work.map}),
            );
        }
        self.texture_position.close();
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore_texture_tiling(&mut self, ctx: &Context) {
        if !self.busy
            && self
                .texture_position
                .draft
                .as_ref()
                .is_some_and(|d| d.native.as_ref().is_some_and(|b| b.custom))
            && let Some(draft) = self.texture_position.draft.take()
        {
            self.apply_native_position(ctx, draft, true);
        }
    }

    pub(super) fn undo_texture_position(&mut self) -> bool {
        let Some(draft) = self.texture_position.draft.as_mut() else {
            return self.texture_position.loading;
        };
        if let Some(previous) = draft.undo.pop() {
            draft.work = previous;
            draft.drag = None;
            draft.lifted = None;
        }
        true
    }

    pub(super) fn texture_position_hint(&self) -> Option<&str> {
        if self.texture_position.loading {
            return Some(self.t("Loading texture placement…", "正在加载纹理定位…"));
        }
        let draft = self.texture_position.draft.as_ref()?;
        Some(if draft.lifted.is_some() {
            self.t("Click where the lifted pin should sit.", "单击以放下图钉。")
        } else {
            self.t(
                "Drag a pin to position the texture. Click to lift or drop it. Enter finishes.",
                "拖动图钉定位纹理。单击提起或放下图钉，按 Enter 完成。",
            )
        })
    }

    pub(super) fn texture_position_menu(&mut self, response: &egui::Response) {
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let Some(draft) = self.texture_position.draft.as_mut() else {
            return;
        };
        if draft.drag.is_some() || self.busy {
            return;
        }
        let mut done = false;
        let mut undo = false;
        chrome::context_menu(response).show(|ui| {
            ui.set_min_width(204.);
            let finish = chrome::menu_row(ui, t("Done", "完成"), "Enter", false, true);
            done = finish.clicked();
            ui.separator();
            draft.transform_controls(ui, chinese, true);
            ui.separator();
            let previous = chrome::menu_row(
                ui, t("Undo", "撤销"), "Ctrl+Z", false, !draft.undo.is_empty(),
            );
            undo = previous.clicked();
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-uv-done"), finish.rect.center());
                d.insert_temp(egui::Id::new("qa-uv-undo"), previous.rect.center());
            });
            if done || undo {
                ui.close();
            }
        });
        if done {
            self.finish_texture_position(&response.ctx);
        } else if undo {
            self.undo_texture_position();
        }
    }

    pub(super) fn texture_position_panel(&mut self, ui: &mut Ui) {
        let mut undo = false;
        let mut done = false;
        #[cfg(not(target_arch = "wasm32"))]
        let mut restore = false;
        egui::TopBottomPanel::bottom("texture_position_footer")
            .frame(
                egui::Frame::new()
                    .fill(chrome::colors(ui).panel)
                    .inner_margin(super::inspector::panel_margin(ui, 16)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    done = ui
                        .add(
                            chrome::dialog_primary(self.t("Done", "完成"))
                                .min_size(Vec2::new(82.0, 36.0)),
                        )
                        .clicked();
                    undo = ui
                        .add_enabled(
                            self.texture_position.can_undo(),
                            chrome::dialog_secondary(self.t("Undo", "撤销"))
                                .min_size(Vec2::new(76.0, 36.0)),
                        )
                        .clicked();
                });
            });
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        if let Some(draft) = self.texture_position.draft.as_mut() {
            let object = self.objects.iter().find(|object| object.id == draft.id);
            let rgba = self
                .materials
                .iter()
                .find(|entry| Some(&entry.name) == draft.material.as_ref())
                .map(|entry| entry.color);
            egui::ScrollArea::vertical()
                .id_salt("texture_position_body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(super::inspector::panel_margin(ui, 20))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            let colors = chrome::colors(ui);
                            ui.label(
                                RichText::new(t("Texture position", "纹理定位"))
                                    .font(chrome::medium(19.0)),
                            );
                            if let Some(object) = object {
                                ui.colored_label(colors.muted, &object.name);
                            }
                            if let Some(name) = &draft.material {
                                ui.label(
                                    RichText::new(t("Material", "材质")).font(chrome::medium(16.0)),
                                );
                                ui.horizontal(|ui| {
                                    if let Some([r, g, b, a]) = rgba {
                                        let (_, area) = ui.allocate_space(Vec2::splat(38.0));
                                        ui.painter().rect_filled(
                                            area,
                                            0.0,
                                            Color32::from_rgba_unmultiplied(r, g, b, a),
                                        );
                                    }
                                    ui.add(egui::Label::new(name).truncate());
                                });
                            }
                            ui.separator();
                            ui.label(
                                RichText::new(t("Fixed pins", "固定图钉"))
                                    .font(chrome::medium(16.0)),
                            );
                            for (index, (en, zh)) in [
                                ("Move", "移动"),
                                ("Scale and rotate", "缩放与旋转"),
                                ("Scale and shear", "缩放与错切"),
                                ("Perspective distort", "透视变形"),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("●").color(PIN_COLORS[index]));
                                    ui.label(format!("{}  {}", index + 1, t(en, zh)));
                                    if index == 3 {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(t("Display only", "仅显示"))
                                                        .color(colors.muted)
                                                        .size(13.0),
                                                );
                                            },
                                        );
                                    }
                                });
                            }
                            ui.separator();
                            ui.label(
                                RichText::new(t("Transform", "变换")).font(chrome::medium(16.0)),
                            );
                            #[cfg(not(target_arch = "wasm32"))]
                            if draft.native.as_ref().is_some_and(|b| b.custom) {
                                restore = ui
                                    .button(t("Restore default tiling", "恢复默认铺贴"))
                                    .clicked();
                            }
                            ui.horizontal_wrapped(|ui| draft.transform_controls(ui, chinese, false));
                            ui.colored_label(
                                colors.muted,
                                t(
                                    "The green pin snaps every 15°. Hold Ctrl to rotate freely.",
                                    "绿钉以 15° 为步长吸附。按住 Ctrl 自由旋转。",
                                ),
                            );
                        });
                });
        } else {
            ui.colored_label(
                chrome::colors(ui).muted,
                self.t("Loading texture placement…", "正在加载纹理定位…"),
            );
        }
        if undo {
            self.undo_texture_position();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if restore {
            self.restore_texture_tiling(ui.ctx());
        }
        if done {
            self.finish_texture_position(ui.ctx());
        }
    }
}
