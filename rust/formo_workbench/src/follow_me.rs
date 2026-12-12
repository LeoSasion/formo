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
}

impl FollowMe {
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
        self.follow_me = Some(FollowMe {
            selected,
            ..Default::default()
        });
    }

    pub(super) fn follow_me_hint(&self) -> Option<&'static str> {
        let state = self.follow_me.as_ref()?;
        Some(if !state.selected.is_empty() {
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
        let Some(url) = self.session_url("follow-me-preview") else {
            return;
        };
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
                }
            }
            if release {
                state.press = None;
            }
        }
        if let Some(args) = commit {
            self.follow_me = None;
            self.edit(ui.ctx(), args);
            return;
        }
        state.poll(ui, url, &mut self.error);
        self.viewport.draw_follow_me(
            ui.painter(),
            focus.as_deref(),
            &state.preview.path,
            state.preview.closed,
            &state.preview.loops,
        );
    }
}
