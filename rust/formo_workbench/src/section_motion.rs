// SPDX-License-Identifier: GPL-3.0-or-later
//! A render-only section draft. Camera, picks and inference continue to
//! use the original drawing until the bound command succeeds.
use super::{Gesture, Workbench};
#[cfg(not(target_arch = "wasm32"))]
use super::{Tool, ViewportResponse};
use crate::viewport::{PlaneAnchor, SectionOverlay};
#[cfg(not(target_arch = "wasm32"))]
use eframe::egui::Context;
use formo_api::SectionEdit;

pub(in crate::app) struct Motion {
    pub(super) id: u64,
    session: String,
    revision: String,
    #[cfg(not(target_arch = "wasm32"))]
    last: Option<SectionEdit>,
    overlay: Option<SectionOverlay>,
}

impl Motion {
    pub(super) fn valid(&self, app: &Workbench) -> bool {
        app.is_native()
            && app.session.as_ref() == Some(&self.session)
            && app.modeling.revision() == Some(self.revision.as_str())
            && app.edit_path.is_empty()
            && app.can_move_section(self.id)
            && app.selected.is_empty()
            && app.selected_guides.is_empty()
            && app.hidden_selection.is_empty()
            && app.annotations.selected_labels.is_empty()
            && app.annotations.selected_dimensions.is_empty()
    }

    pub(super) fn rotation(&self, center: PlaneAnchor, degrees: f64) -> SectionEdit {
        SectionEdit::Rotate {
            id: self.id,
            axis: formo_api::RotationAxis::Direction(center.normal),
            pivot: center.position,
            degrees,
        }
    }
}

impl Gesture {
    pub(in crate::app) fn section_motion(&self) -> Option<&Motion> {
        match self {
            Self::MoveSection { motion, .. }
            | Self::Rotate {
                section: Some(motion),
                ..
            } => Some(motion),
            _ => None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn section_preview_failed(&self) -> bool {
        self.section_motion().is_some_and(|m| m.last.is_some() && m.overlay.is_none())
    }

    pub(in crate::app) fn section_overlay(&self) -> Option<&SectionOverlay> {
        self.section_motion()?.overlay.as_ref()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Workbench {
    pub(super) fn grab_section(&mut self, ctx: &Context, response: &ViewportResponse) -> bool {
        let Some(pick) = response.section_grab else {
            return false;
        };
        if !matches!(self.gesture, Gesture::Idle) || !self.is_native() {
            return false;
        }
        let (Some(session), Some(revision)) = (self.session.clone(), self.modeling.revision())
        else {
            return true;
        };
        let Ok((id, anchor)) = pick else {
            self.error = Some(
                self.t(
                    "Pick a single section frame.",
                    "请单击一条没有重叠的剖面框线。",
                )
                .to_owned(),
            );
            return true;
        };
        if !self.can_move_section(id) {
            self.error = Some(self.t("Choose a plane on a visible, unlocked layer.", "请选择可见且未锁定图层上的剖面。").into());
            return true;
        }
        if self.alternate_mode {
            self.error = Some(
                self.t(
                    "Turn off copy mode to edit a section.",
                    "请先关闭复制模式，再编辑剖面。",
                )
                .into(),
            );
            return true;
        }
        let motion = Box::new(Motion {
            id,
            session,
            revision: revision.to_owned(),
            last: None,
            overlay: None,
        });
        if !motion.valid(self) {
            return true;
        }
        self.transform_preview = None;
        self.array_seed = None;
        self.value_point = None;
        self.error = None;
        match self.tool {
            Tool::Move => {
                let grip = crate::viewport::LinkedGrip {
                    folds: vec![],
                    kind: "section",
                    index: 0,
                    anchor,
                    connected: false,
                    elements: vec![],
                    segments: vec![],
                };
                self.gesture = Gesture::MoveSection { motion, grip };
                if response.transform_released
                    && let Some(end) = response.anchor
                {
                    self.transform_click(ctx, None, end, None);
                }
            }
            Tool::Rotate => {
                if !response.clicked {
                    return true;
                }
                self.gesture = Gesture::Rotate {
                    ids: vec![],
                    center: anchor,
                    arm: None,
                    preview_angle: None,
                    outline: None,
                    selection: None,
                    rows: None,
                    section: Some(motion),
                };
            }
            _ => return false,
        }
        true
    }

    pub(super) fn preview_section(&mut self, ctx: &Context, response: &ViewportResponse) {
        let Some(end) = response.anchor else { return };
        let (motion, edit) = match &mut self.gesture {
            Gesture::MoveSection { motion, grip } => {
                let delta = self.viewport.linked_delta(grip.anchor, end);
                let edit = (delta.length() >= 0.0001).then(|| SectionEdit::Translate {
                    id: motion.id,
                    delta: delta.to_array(),
                });
                (motion, edit)
            }
            Gesture::Rotate {
                section: Some(motion),
                center,
                arm: Some(arm),
                ..
            } => {
                let angle = response
                    .dial_degrees
                    .unwrap_or_else(|| center.degrees(*arm, end.position));
                let edit =
                    (angle.to_radians().abs() >= 0.00001).then(|| motion.rotation(*center, angle));
                (motion, edit)
            }
            _ => return,
        };
        if edit == motion.last {
            return;
        }
        motion.last = edit.clone();
        motion.overlay = None;
        if let (Some(edit), Some(projects)) = (edit, &self.native)
            && let Ok(scene) = projects.section_preview(&motion.session, &motion.revision, edit)
        {
            motion.overlay = Some(self.viewport.section_overlay(scene));
        }
        ctx.request_repaint();
    }
}
