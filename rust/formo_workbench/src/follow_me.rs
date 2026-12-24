//! Follow Me is temporary: preselect an edge chain or face, or trace after picking the profile.
use super::{Tool, Workbench};
use crate::{
    api,
    viewport::{ViewportCursor, ViewportResponse},
};
use eframe::egui::{self, Pos2, Ui};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::mpsc;

#[derive(Default, Deserialize)]
struct Preview {
    #[serde(skip)]
    crossed_disks: bool,
    #[serde(skip)]
    off_station: bool,
    attached: bool,
    path: Vec<[f32; 3]>,
    closed: bool,
    loops: Vec<Vec<[f32; 3]>>,
}

#[derive(Default)]
pub(super) struct FollowMe {
    selected: Vec<String>,
    profile: Option<String>,
    press: Option<Pos2>,
    edges: Vec<String>,
    toward_b: bool,
    perimeter: Option<String>,
    preview: Preview,
    wanted: Option<Value>,
    pending: Option<mpsc::Receiver<(Value, Result<Preview, String>)>>,
    dirty: bool,
    #[cfg(not(target_arch = "wasm32"))]
    native: Option<Result<Value, formo_api::Failure>>,
    #[cfg(not(target_arch = "wasm32"))]
    revision: Option<String>,
}

impl FollowMe {
    #[cfg(any(
        test,
        all(
            not(target_arch = "wasm32"),
            feature = "qa-benchmark",
            feature = "standalone"
        )
    ))]
    pub(super) fn preview_counts(&self) -> (usize, usize, bool) {
        (
            self.preview.path.len(),
            self.preview.loops.len(),
            self.preview.closed,
        )
    }

    fn request(&self, face: &str) -> Option<Value> {
        let (path, manual) = if !self.selected.is_empty() {
            (self.selected.as_slice(), false)
        } else if let Some(id) = self.perimeter.as_ref() {
            (std::slice::from_ref(id), false)
        } else {
            (self.edges.as_slice(), true)
        };
        (!path.is_empty() && !path.iter().any(|id| id == face)).then(|| {
            json!({
                "op":"follow_me","id":face,"path":path,"manual":manual,"toward_b":self.toward_b
            })
        })
    }

    // Keep only one request in flight; skipped pointer positions must not
    // discard the intermediate path edges that the user actually touched.
    fn poll(&mut self, ui: &Ui, url: String, error: &mut Option<String>) {
        if let Some((args, result)) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.pending = None;
            if self.wanted.as_ref() == Some(&args) {
                match result {
                    Ok(value) => self.preview = value,
                    Err(message) => {
                        self.preview = Preview::default();
                        *error = Some(message);
                    }
                }
            }
        }
        if self.dirty && self.pending.is_none() {
            self.dirty = false;
            if let Some(args) = self.wanted.clone() {
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let ctx = ui.ctx().clone();
                api::fetch(api::json_request(url, args.clone()), move |result| {
                    let preview = result.and_then(|bytes| {
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
                    });
                    let _ = tx.send((args, preview));
                    ctx.request_repaint();
                });
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_preview(
    view: &crate::viewport::Viewport,
    request: &Value,
) -> Result<(Value, Preview), formo_api::Failure> {
    use formo_core::model::display::FollowRoute;
    let invalid = || {
        formo_api::Failure::new(
            "follow_path",
            "Choose a visible profile and one connected path.",
        )
    };
    let (face, id) = request["id"]
        .as_str()
        .and_then(|s| s.strip_prefix('f')?.split_once('/'))
        .ok_or_else(invalid)?;
    let face = face.parse::<usize>().map_err(|_| invalid())?;
    let source = view.copy_source(id).ok_or_else(invalid)?;
    let keys = request["path"].as_array().ok_or_else(invalid)?;
    let first = keys.first().and_then(Value::as_str).ok_or_else(invalid)?;
    let outline = first.starts_with('f');
    let (_, owner) = first.split_once('/').ok_or_else(invalid)?;
    let guide = view.copy_source(owner).ok_or_else(invalid)?;
    let mut indices = Vec::new();
    for key in keys {
        let (index, other) = key
            .as_str()
            .and_then(|k| {
                k.strip_prefix(if outline { 'f' } else { 'e' })?
                    .split_once('/')
            })
            .ok_or_else(invalid)?;
        if owner != other {
            return Err(invalid());
        }
        indices.push(index.parse::<usize>().map_err(|_| invalid())?);
    }
    let route = if outline && indices.len() == 1 {
        FollowRoute::Outline(indices[0])
    } else if outline {
        return Err(invalid());
    } else if request["manual"] == true {
        FollowRoute::Trace(&indices, request["toward_b"] == true)
    } else {
        FollowRoute::Selection(&indices)
    };
    let plan = source.follow_preview(face, &guide, route)?;
    if (plan.crossed_disks || plan.off_station) && id != owner {
        return Err(invalid());
    }
    let cmd = json!({"op":"follow_me","id":id,"face":face,"path":plan.path,"closed":plan.closed,"revolve":plan.revolve});
    let world = source.local_box().0;
    let preview = Preview {
        path: plan
            .path
            .into_iter()
            .map(|p| world.transform_point(p).map(|x| x as f32))
            .collect(),
        loops: plan
            .loops
            .into_iter()
            .map(|ring| ring.into_iter().map(|p| p.map(|x| x as f32)).collect())
            .collect(),
        closed: plan.closed,
        crossed_disks: plan.crossed_disks,
        off_station: plan.off_station,
        attached: plan.attached,
    };
    Ok((cmd, preview))
}

impl Workbench {
    pub(super) fn start_follow_me(&mut self) {
        self.set_tool(Tool::Select);
        let mut selected: Vec<_> = self
            .selected
            .iter()
            .filter(|id| self.editable_edges.contains(id))
            .cloned()
            .collect();
        if selected.is_empty()
            && self.selected.len() == 1
            && self
                .objects
                .iter()
                .any(|o| o.id == self.selected[0] && o.editable && o.kind == "face")
        {
            selected = self.selected.clone();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            selected.clear();
            if let Some(parts) = self
                .part_selection
                .as_deref()
                .filter(|p| p.matches(&self.selected))
            {
                for p in parts.parts() {
                    selected.extend(p.edges.iter().map(|edge| format!("e{edge}/{}", p.id)));
                }
                if selected.is_empty()
                    && parts.others.is_empty()
                    && let [face] = parts.faces.as_slice()
                {
                    selected.push(format!("f{face}/{}", parts.id));
                }
            }
        }
        self.follow_me = Some(FollowMe {
            selected,
            #[cfg(not(target_arch = "wasm32"))]
            revision: self.modeling.revision().map(str::to_owned),
            ..Default::default()
        });
    }

    pub(super) fn follow_me_hint(&self) -> Option<&'static str> {
        let state = self.follow_me.as_ref()?;
        Some(if state.preview.off_station {
            self.t(
                "Follow Me · Click to rotate the profile to the nearest path vertex and turn both halves. This rejoins the split chords.",
                "路径跟随 · 单击将截面对齐到最近的路径顶点，旋转两个半圆并接回分割的路径边。",
            )
        } else if state.preview.attached {
            self.t(
                "Follow Me · Click to sweep this region along the path and keep its base.",
                "路径跟随 · 单击沿路径扫出所选区域，保留底面。",
            )
        } else if state.preview.crossed_disks {
            self.t(
                "Follow Me · Click to turn both halves of the profile. The path disk keeps its diameter.",
                "路径跟随 · 单击旋转截面的两个半圆，路径圆面保留直径分割线。",
            )
        } else if !state.selected.is_empty() {
            self.t(
                "Follow Me · Click a profile to sweep along the selection.",
                "路径跟随 · 单击截面，沿预选路径扫掠。",
            )
        } else if state.profile.is_none() {
            self.t(
                "Follow Me · Click the profile, then trace edges.",
                "路径跟随 · 单击截面，沿路径边移动鼠标。",
            )
        } else {
            self.t(
                "Trace edges or hold Alt over a face. Click to finish, Esc to cancel.",
                "沿边移动或按住 Alt 指向轮廓面。单击完成，Esc 取消。",
            )
        })
    }

    pub(super) fn follow_me_pane(
        &mut self,
        ui: &Ui,
        response: &ViewportResponse,
        interactive: bool,
        active: bool,
    ) {
        let native = self.is_native();
        let url = (!native)
            .then(|| self.session_url("follow-me-preview"))
            .flatten();
        if !native && url.is_none() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native
            && self.follow_me.as_ref().and_then(|s| s.revision.as_deref())
                != self.modeling.revision()
        {
            self.follow_me = None;
            return;
        }
        let state = self.follow_me.as_mut().unwrap();
        let mut focus = state.profile.clone();
        let mut commit = None;
        if interactive {
            let (pointer, press, release, alt) = ui.input(|i| {
                (
                    i.pointer.hover_pos(),
                    i.events.iter().find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } if active && ui.clip_rect().contains(*pos) => Some(*pos),
                        _ => None,
                    }),
                    i.pointer.primary_released(),
                    i.modifiers.alt,
                )
            });
            let pointer = pointer.filter(|_| {
                matches!(response.cursor, Some(ViewportCursor::Tool))
                    && !egui::Popup::is_any_open(ui.ctx())
            });
            if let Some(p) = pointer {
                let mut changed = false;
                let mut finish = false;
                // Press and release can arrive together. Pick the profile
                // at the press, then trace the edge at the current pointer.
                let starting = state.profile.is_none() && state.selected.is_empty();
                if starting && let Some(start) = press {
                    state.profile = self.viewport.sweep_face(start);
                    state.press = state.profile.as_ref().map(|_| start);
                    focus = state.profile.clone();
                }
                if let Some(face) = state.profile.as_ref() {
                    if alt {
                        let perimeter = self.viewport.sweep_face(p).filter(|id| id != face);
                        if state.perimeter != perimeter {
                            state.perimeter = perimeter;
                            changed = true;
                        }
                    } else {
                        changed = state.perimeter.take().is_some();
                        if let Some((id, toward_b)) = self.viewport.sweep_edge(p, face)
                            && state.edges.last() != Some(&id)
                            && state.edges.len() < 1024
                            && (!native
                                || state.edges.first().is_none_or(|first| {
                                    first.split_once('/').map(|p| p.1)
                                        == id.split_once('/').map(|p| p.1)
                                }))
                        {
                            if state.edges.is_empty() {
                                state.toward_b = toward_b;
                            }
                            state.edges.push(id);
                            changed = true;
                        }
                    }
                    finish = active
                        && ((press.is_some() && !starting)
                            || (release
                                && state.press.is_some_and(|start| start.distance(p) >= 6.)));
                } else {
                    focus = self.viewport.sweep_face(press.unwrap_or(p));
                    if let Some(face) = focus.as_ref() {
                        changed = state
                            .wanted
                            .as_ref()
                            .is_none_or(|a| a["id"] != face.as_str());
                        finish = press.is_some() && !starting;
                    } else {
                        changed = state.wanted.is_some();
                    }
                }
                if changed {
                    state.wanted = focus.as_deref().and_then(|face| state.request(face));
                    state.dirty = true;
                    if state.wanted.is_none() || state.profile.is_none() {
                        state.preview = Preview::default();
                    }
                    self.error = None;
                }
                if finish {
                    commit = state.wanted.clone();
                    if commit.is_some() && press.is_some() && !release {
                        self.viewport.consume_model_press();
                    }
                }
            }
            if release {
                state.press = None;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native {
            if state.dirty {
                state.dirty = false;
                state.preview = Preview::default();
                state.native = state.wanted.as_ref().map(|request| {
                    native_preview(&self.viewport, request).map(|(cmd, preview)| {
                        state.preview = preview;
                        cmd
                    })
                });
            }
            if commit.is_some() {
                match state.native.take() {
                    Some(Ok(cmd)) => commit = Some(cmd),
                    Some(Err(error)) => {
                        let hint = match error.code.as_str() {
                            "section_finish" => "请让截面的两个半圆使用相同的正反面材质和图层。",
                            "follow_profile" => "请选择独立、可见且没有受保护数据的单面截面。",
                            "sphere_poles" => {
                                "请使用偶数段的圆路径，并将截面圆的两个相对顶点放在旋转轴上。"
                            }
                            "revolve" => {
                                "请用垂直于圆面的独立截面，沿圆的轴线放置。跨轴截面须对称，洞须避开轴线。"
                            }
                            "wire_capacity" => {
                                "跟随后将超过 255 条独立曲线，请减少路径转角或截面弧线。"
                            }
                            "precision" => "扫掠后无法保证精度，请将局部原点移近截面。",
                            "limit" => "路径或截面过于复杂，请减少转角或截面顶点。",
                            _ => "请选择一条连续的可见路径，检查截面方向及转角处的净距。",
                        };
                        self.error = Some(self.t(&error.message, hint).to_owned());
                        self.follow_me = None;
                        return;
                    }
                    None => return,
                }
            }
        }
        if let Some(args) = commit {
            self.follow_me = None;
            self.edit(ui.ctx(), args);
            return;
        }
        if let Some(url) = url {
            state.poll(ui, url, &mut self.error);
        }
        self.viewport.draw_follow_me(
            ui.painter(),
            focus.as_deref(),
            &state.preview.path,
            state.preview.closed,
            &state.preview.loops,
        );
    }
}
