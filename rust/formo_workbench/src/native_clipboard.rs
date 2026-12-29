// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent clips can transfer between open projects. Arrays stay local.
//! Independent geometry is frozen. Whole instances retain a checked definition.
use super::{Gesture, Tool, Workbench};
use crate::viewport::ViewportResponse;
use eframe::egui;
use serde_json::{Value, json};

pub(super) struct Clip {
    pub(super) session: String,
    pub(super) revision: String,
    path: Vec<String>,
    pub(super) reference: [f64; 3],
    pub(super) mesh: Vec<[[f32; 3]; 2]>,
    command: Value,
    pub(super) frozen: Option<std::sync::Arc<formo_core::model::GeometryClip>>,
}

impl Clip {
    pub(super) fn target(&self, response: &ViewportResponse) -> Option<[f64; 3]> {
        let point = response.point?;
        let mut target = response
            .anchor
            .map_or_else(|| point.position.map(f64::from), |p| p.position);
        if let Some(pixel) = response.free_paste_pixel {
            // A free ray can drift even on an axis through world zero. Bound
            // alignment by the projected pixel size and one micron. The
            // principal plane itself always passes through the exact grip.
            let tolerance = (f64::from(pixel) / 1024.).min(1e-6);
            for ((v, origin), normal) in target.iter_mut().zip(self.reference).zip(point.normal) {
                if normal.abs() == 1. || (*v - origin).abs() <= tolerance {
                    *v = origin;
                }
            }
        }
        Some(target)
    }
}

impl Workbench {
    pub(super) fn can_copy_native(&self) -> bool {
        !self.selected.is_empty()
            && self.hidden_selection.is_empty()
            && (!self.geometry_with_project_rows() || self.can_retain_project_rows())
            && self.part_selection.as_ref().map_or_else(
                || !self.local_selection(),
                |pick| pick.matches(&self.selected) && self.viewport.can_copy_parts(pick),
            )
    }

    pub(super) fn vertex_clipboard_hint(&self, cut: bool) -> Option<&'static str> {
        let pick = self.part_selection.as_deref()?;
        if !self.is_native()
            || self.busy
            || self.session.is_none()
            || self.modeling.revision().is_none()
            || self.sheets_active()
            || self.dialog.is_some()
            || self.confirm.is_some()
            || self.document_modal()
            || !self.hidden_selection.is_empty()
            || self.geometry_with_project_rows()
            || self.annotations.selected_plane.is_some()
            || !self.reference_image.selected.is_empty()
            || self.python_console.edit_ids.len() != self.edit_path.len()
            || !pick.matches(&self.selected)
            || !pick.parts().any(|p| !p.vertices.is_empty())
            || cut && (self.selected.len() > formo_api::MAX_REMOVALS || self.can_cut_native())
            || !cut && self.viewport.can_copy_parts(pick)
        {
            return None;
        }
        // Only diagnose current loose rows. A missing source, a closed
        // placement or another blocked row can disable the command itself.
        if self.edit_instances.is_some()
            && (self.selected.len() != 1
                || self.selected.first() != self.python_console.edit_ids.last())
        {
            return None;
        }
        if pick.parts().any(|p| {
            p.closed()
                || p.vertices.is_empty() && !p.has_geometry()
                || !self.editable_member_rows(p)
                || !self
                    .layer_owner(&p.id)
                    .is_some_and(|o| o.editable && !o.hidden && !o.locked)
        }) {
            return None;
        }
        Some(if cut {
            self.t(
                "To cut with vertices selected, select part of one loose mesh at the project root. Each vertex must belong to a selected edge or face.",
                "带顶点剪切时，请只选项目顶层一个散件的局部边面。每个顶点都须属于所选边或面。",
            )
        } else {
            self.t(
                "A vertex cannot be copied alone. Select an adjoining edge or face, or deselect the vertex.",
                "顶点不能单独复制。请选中它所在的边或面，或取消选择该顶点。",
            )
        })
    }

    // Explain a scope restriction from the same frozen selection used at paste.
    // Never infer a binding from a matching object ID in the active project.
    pub(super) fn paste_scope_hint(&self) -> Option<&'static str> {
        if !self.is_native() || self.busy || self.sheets_active() {
            return None;
        }
        let session = self.session.as_ref()?;
        let clip = self.clip.as_ref()?;
        let geometry = clip.frozen.as_deref()?;
        if !geometry.root_only() {
            return None;
        }
        if session != &clip.session {
            if !self.projects.inactive_session(&clip.session) {
                return None;
            }
            if geometry.local_only() {
                return Some(self.t(
                    "Terrain linked to survey points or a profile can only be pasted at the root of the source project.",
                    "地形关联了测量点或纵断面，只能粘贴到源项目顶层。",
                ));
            }
        }
        (!self.python_console.edit_ids.is_empty() || self.edit_instances.is_some()).then(|| {
            self.t(
                "Exit group or component editing and paste at the project root.",
                "请退出组或组件编辑，再粘贴到项目顶层。",
            )
        })
    }

    pub(super) fn current_clip(&self) -> Option<&Clip> {
        self.clip.as_ref().filter(|c| {
            self.live_source(c)
                || c.frozen.as_ref().is_some_and(|geometry| {
                    (self.edit_instances.is_none()
                        || geometry.independent() && !geometry.includes_group())
                        && if self.session.as_ref() == Some(&c.session) {
                            geometry.permits_path(&self.python_console.edit_ids)
                        } else {
                            geometry.permits_transfer(&self.python_console.edit_ids)
                                && self.projects.inactive_session(&c.session)
                        }
                })
        })
    }

    fn live_source(&self, c: &Clip) -> bool {
        self.session.as_ref() == Some(&c.session)
            && self.modeling.revision() == Some(c.revision.as_str())
            && self.python_console.edit_ids == c.path
    }

    fn paste_from_snapshot(&self, clip: &Clip) -> bool {
        !self.live_source(clip)
            || !clip.path.is_empty() && clip.frozen.as_ref().is_some_and(|g| g.includes_group())
    }

    pub(super) fn can_paste_in_place(&self) -> bool {
        self.current_clip().is_some_and(|c| {
            // Coincident loose geometry would overlap its source. Groups
            // retain independent members and the new group stays selected.
            c.frozen
                .as_ref()
                .is_some_and(|g| !self.live_source(c) || g.groups_only())
        })
    }

    // Resolve whole and partial families together before showing the
    // removal review. The kernel also verifies ancestors and live owners.
    pub(super) fn cuts_root_components(&self) -> bool {
        if !self.edit_path.is_empty()
            || self.selected.is_empty()
            || self.selected.len() > formo_api::MAX_REMOVALS
            || !self
                .selected
                .iter()
                .any(|id| self.viewport.copy_source(id).is_none())
            || self.local_selection()
                && !self
                    .part_selection
                    .as_ref()
                    .is_some_and(|p| p.matches(&self.selected) && p.parts().any(|row| row.closed()))
        {
            return false;
        }
        let selected: std::collections::HashSet<_> = self.selected.iter().collect();
        let mut roots = 0;
        let mut inside = false;
        let mut families = std::collections::HashSet::new();
        let mut blocked = std::collections::HashSet::new();
        for row in &self.outliner_groups {
            if row.depth == 0 {
                inside = selected.contains(&row.id);
                roots += usize::from(inside);
            }
            if inside && (row.hidden || row.locked || row.protected_text
                || row.depth > 0 && row.solid_text)
            {
                return false;
            }
            if row.component {
                if let Some(key) = row.definition {
                    if inside {
                        families.insert(key);
                    } else if row.hidden || row.locked {
                        blocked.insert(key);
                    }
                } else if inside {
                    return false;
                }
            }
        }
        roots == selected.len() && !families.is_empty() && families.is_disjoint(&blocked)
    }

    pub(super) fn editable_child_selection(&self, limit: usize) -> bool {
        !self.selected.is_empty()
            && self.selected.len() <= limit
            && self.hidden_selection.is_empty()
            && self
                .selected
                .iter()
                .all(|id| self.editable_closed_child(id))
    }

    pub(super) fn editable_closed_child(&self, id: &str) -> bool {
        if self.edit_path.is_empty() || self.edit_instances.is_some() || !self.can_enter_native(id)
        {
            return false;
        }
        let Some(index) = self
            .outliner_groups
            .iter()
            .position(|g| g.id == id && g.parent.as_ref() == self.python_console.edit_ids.last())
        else {
            return false;
        };
        let row = &self.outliner_groups[index];
        if row.component {
            return !row.hidden && !row.locked && row.definition.is_some();
        }
        std::iter::once(row)
            .chain(
                self.outliner_groups[index + 1..]
                    .iter()
                    .take_while(|g| g.depth > row.depth),
            )
            .all(|g| {
                (!g.component || g.definition.is_some()) && !g.hidden && !g.locked && !g.solid_text
            })
    }

    pub(super) fn can_cut_native(&self) -> bool {
        if !self.can_copy_native() {
            return false;
        }
        if let Some(pick) = self.part_selection.as_deref()
            && pick.parts().any(|row| !row.vertices.is_empty())
        {
            // Copy already checked each vertex against this occurrence's
            // selected edges and face rings. Only the dedicated cut review
            // can omit those vertices from the erase operation.
            return self.is_native()
                && self.edit_path.is_empty()
                && self.python_console.edit_ids.is_empty()
                && self.edit_instances.is_none()
                && !self.sheets_active()
                && self.idle_context_pick()
                && !self.preview_active()
                && !self.geometry_with_project_rows()
                && self.annotations.selected_plane.is_none()
                && self.reference_image.selected.is_empty()
                && pick.others.is_empty()
                && !pick.whole
                && self.layer_owner(&pick.id).is_some_and(|owner| {
                    owner.placement.is_some() && owner.editable && !owner.hidden && !owner.locked
                })
                && self.layers.iter().any(|layer| {
                    layer.name == formo_api::DEFAULT_LAYER && layer.visible && !layer.locked
                })
                && self.editable_member_rows(pick)
                && self.viewport.copy_source(&pick.id).is_some_and(|source| {
                    !source.selection_covers_mesh(pick.edges.len(), pick.faces.len())
                });
        }
        if self.edit_instances.is_some() {
            return self.selected.len() == 1
                && self.selected.first() == self.python_console.edit_ids.last()
                && self
                    .part_selection
                    .as_ref()
                    .is_some_and(|p| p.partial() && !p.whole && p.others.is_empty());
        }
        if !self.edit_path.is_empty() && !self.local_selection() {
            return self.editable_child_selection(formo_api::MAX_REMOVALS);
        }
        if self.cuts_root_components() {
            return true;
        }
        // Other partial cuts must retain their editable top-level owner.
        let mut available = None;
        let mut retained = |definition: Option<usize>| {
            let owners = available.get_or_insert_with(|| {
                let mut owners = std::collections::HashMap::new();
                for peer in self
                    .outliner_groups
                    .iter()
                    .filter(|g| g.depth == 0 && g.component)
                {
                    if let Some(key) = peer.definition {
                        owners.entry(key).or_insert_with(|| {
                            !peer.locked && !peer.hidden && !self.selected.contains(&peer.id)
                        });
                    }
                }
                owners
            });
            definition.is_some_and(|key| owners.get(&key) == Some(&true))
        };
        (self.edit_path.is_empty() || self.local_selection())
            && self.selected.len() <= formo_api::MAX_REMOVALS
            && self.selected.iter().all(|id| {
                if self.viewport.copy_source(id).is_some() {
                    return true;
                }
                if !self.edit_path.is_empty() {
                    return self.editable_closed_child(id);
                }
                if !self.can_enter_native(id) {
                    return false;
                }
                let Some(index) = self
                    .outliner_groups
                    .iter()
                    .position(|g| &g.id == id && g.depth == 0 && !g.protected_text)
                else {
                    return false;
                };
                let row = &self.outliner_groups[index];
                let mut children = self.outliner_groups[index + 1..]
                    .iter()
                    .take_while(|g| g.depth > 0);
                if row.component {
                    children.next().is_none() && retained(row.definition)
                } else {
                    children
                        .filter(|g| g.component)
                        .all(|g| retained(g.definition))
                }
            })
    }

    fn freeze_selection(
        &self,
        purpose: crate::native::CapturePurpose,
    ) -> Option<std::sync::Arc<formo_core::model::GeometryClip>> {
        let selection = if let Some(p) = self.part_selection.as_ref().filter(|p| p.partial()) {
            if p.others.is_empty() {
                vec![(p.id.clone(), p.elements())]
            } else {
                // The clipboard creates rows in capture order. Resolve the
                // selection in the open scope's drawing order, not UUID order.
                let mut picked = p.by_owner();
                let ordered: Vec<_> = self
                    .objects
                    .iter()
                    .filter_map(|row| picked.remove_entry(&row.id))
                    .collect();
                if !picked.is_empty() || ordered.len() != self.selected.len() {
                    return None;
                }
                ordered
            }
        } else {
            self.selected
                .iter()
                .map(|id| (id.clone(), Vec::new()))
                .collect()
        };
        self.native.as_ref()?.capture_geometry(
            self.session.as_deref()?,
            self.modeling.revision()?,
            &self.python_console.edit_ids,
            selection,
            purpose,
        )
    }

    pub(super) fn capture_clip(&self) -> Option<Clip> {
        if !self.can_copy_native() {
            return None;
        }
        // Only picked model rows contribute to the reference corner,
        // preview, paste recipe and subsequent array placements.
        let part = self.part_selection.as_deref().filter(|p| p.partial());
        let (reference, mesh) = self.viewport.clip_preview(&self.selected, part)?;
        let command = match part {
            None => json!({"op":"move","copy":true,"ids":self.selected}),
            Some(p) if p.others.is_empty() => {
                json!({"op":"move","copy":true,"id":p.id,"elements":p.elements()})
            }
            Some(p) => {
                let mut cmd = p.motion_targets();
                cmd["op"] = json!("move");
                cmd["copy"] = json!(true);
                cmd["ids"] = json!(p.ids());
                cmd
            }
        };
        let frozen = self.freeze_selection(crate::native::CapturePurpose::Clipboard);
        if frozen.is_none() {
            // A live move recipe cannot preserve a rejected container snapshot
            // (for example lettering with a painted glyph). Keep the old clip.
            let picked: std::collections::HashSet<_> = self.selected.iter().collect();
            if self.geometry_with_project_rows()
                || !self.edit_path.is_empty()
                    && part.is_some_and(|p| p.parts().any(|p| p.closed()))
                || self.outliner_groups.iter().any(|row| {
                    row.parent.as_ref().is_some_and(|id| picked.contains(id))
                })
            {
                return None;
            }
        }
        Some(Clip {
            frozen,
            session: self.session.clone()?,
            revision: self.modeling.revision()?.to_owned(),
            path: self.python_console.edit_ids.clone(),
            reference,
            mesh,
            command,
        })
    }

    pub(super) fn copy_native(&mut self) {
        self.paste_pending = false;
        let Some(clip) = self.capture_clip() else {
            self.error = Some(
                self.t(
                    "Could not copy this selection. The clipboard is unchanged.",
                    "无法复制当前选区，剪贴板内容未变。",
                )
                .to_owned(),
            );
            return;
        };
        self.clip = Some(clip);
        self.error = None;
    }

    pub(super) fn start_native_paste(&mut self) {
        self.set_tool(Tool::Select);
        self.paste_pending = self.current_clip().is_some();
    }

    pub(super) fn paste_snapshot(&mut self, ctx: &egui::Context, delta: [f64; 3]) {
        let Some(clip) = self.current_clip().filter(|clip| {
            self.paste_from_snapshot(clip)
                || delta == [0.; 3] && clip.frozen.as_ref().is_some_and(|g| g.groups_only())
        }) else {
            return;
        };
        let (Some(mut frozen), Some(session)) = (clip.frozen.clone(), &self.session) else {
            return;
        };
        if &clip.session != session {
            let Some(host) = self.native.as_ref() else {
                return;
            };
            frozen = match host.transfer_clip(&clip.session, session, &frozen) {
                Ok(clip) => clip,
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            };
        }
        // Source IDs are for review only. All placements and replacements
        // use the same immutable geometry even if Ctrl+C changes the clipboard.
        let ids: Vec<_> = frozen.source_labels().map(|(_, id)| id).collect();
        let command = json!({"ids":ids,"copy":true,"op":"paste","delta":delta});
        self.set_tool(Tool::Select);
        self.paste_pending = false;
        self.submit_paste(ctx, command, frozen, None, None);
    }

    // Closed children cannot be addressed by CopyElements. Use the same
    // immutable, occurrence-bound selection as paste, without changing Ctrl+C.
    pub(super) fn copy_closed_members(&mut self, ctx: &egui::Context, command: &Value) {
        let rotate = command["op"] == "rotate";
        if (!rotate && command["op"] != "move")
            || command["copy"] != true
            || self.geometry_with_project_rows()
            || !self.can_copy_native()
        {
            self.error = Some(
                self.t(
                    "Select editable group members before copying.",
                    "请先选中可编辑的组内成员再复制。",
                )
                .into(),
            );
            return;
        }
        let Some(frozen) = self.freeze_selection(crate::native::CapturePurpose::MemberCopy).filter(|clip| {
            clip.includes_group() && clip.permits_path(&self.python_console.edit_ids)
        }) else {
            self.error = Some(
                self.t(
                    "Select editable members of the open group again.",
                    "请重新选取当前组内可编辑的成员。",
                )
                .into(),
            );
            return;
        };
        let ids: Vec<_> = frozen.source_labels().map(|(_, id)| id).collect();
        let command = if rotate {
            json!({"op":"rotate","ids":ids,"copy":true,"center":command["center"],
                "axis":command["axis"],"angle_deg":command["angle_deg"]})
        } else {
            json!({"op":"paste","ids":ids,"copy":true,"delta":command["delta"]})
        };
        self.submit_paste(ctx, command, frozen, None, None);
    }

    pub(super) fn continue_paste_array(
        &mut self,
        ctx: &egui::Context,
        command: Value,
        replacement: Option<(String, usize)>,
    ) {
        let Some(frozen) = self.array_seed.as_ref().and_then(|s| s.frozen.clone()) else {
            return;
        };
        self.submit_paste(ctx, command, frozen, replacement, None);
    }

    pub(super) fn submit_paste(
        &mut self,
        ctx: &egui::Context,
        command: Value,
        frozen: std::sync::Arc<formo_core::model::GeometryClip>,
        replacement: Option<(String, usize)>,
        inserted_source: Option<(String, String)>,
    ) {
        let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) else {
            return;
        };
        if self.busy {
            return;
        }
        use crate::native::ClipMotion;
        let cost = command["ids"].as_array().map_or(1, Vec::len);
        let factors = match crate::native::array_factors(&command, cost) {
            Ok(factors) => factors,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let (motion, repeat) = if command["op"] == "rotate" {
            let (Ok(axis), Ok(pivot), Some(angle)) = (
                serde_json::from_value(command["axis"].clone()),
                serde_json::from_value(command["center"].clone()),
                command["angle_deg"].as_f64(),
            ) else {
                return;
            };
            let degrees = factors
                .into_iter()
                .map(|(_, factor)| angle * factor)
                .collect();
            (
                ClipMotion::Rotate {
                    axis,
                    pivot,
                    degrees,
                },
                true,
            )
        } else {
            let Ok(delta) = serde_json::from_value::<[f64; 3]>(command["delta"].clone()) else {
                return;
            };
            let deltas = factors
                .into_iter()
                .map(|(_, factor)| delta.map(|v| v * factor))
                .collect();
            (
                ClipMotion::Translate(deltas),
                glam::DVec3::from(delta).length() >= 0.0001,
            )
        };
        let job = crate::native::Job::PasteGeometry {
            inserted_source,
            session: session.clone(),
            base: base.to_owned(),
            path: self.python_console.edit_ids.clone(),
            clip: frozen.clone(),
            motion,
            replacement,
        };
        if repeat {
            self.pending_gesture = Some(Gesture::CopyCommitted(super::ArraySeed {
                direction: self.copy_direction(&command),
                move_base: None,
                copies: Vec::new(),
                guide_copies: 0..0,
                command,
                pasted: true,
                rebuild: false,
                frozen: Some(frozen),
                originals: Default::default(),
            }));
        }
        self.native_snapshot(
            ctx,
            job,
            crate::api::Update::Edited {
                select_result: true,
                line: false,
            },
        );
    }

    pub(super) fn place_native_clip(&mut self, ctx: &egui::Context, response: &ViewportResponse) {
        let Some(clip) = self.current_clip() else {
            self.paste_pending = false;
            return;
        };
        if !response.clicked {
            return;
        }
        let Some(target) = clip.target(response) else {
            return;
        };
        let delta = glam::DVec3::from(target) - glam::DVec3::from(clip.reference);
        if !delta.is_finite() {
            return;
        }
        if self.paste_from_snapshot(clip) {
            self.paste_snapshot(ctx, delta.to_array());
            return;
        }
        if delta.length() < 0.0001 {
            return;
        }
        let mut command = clip.command.clone();
        command["delta"] = json!(delta.to_array());
        // Selection can change between Copy and Paste. Never collect
        // currently selected guides or annotations into this placement.
        self.paste_pending = false;
        let mut seed = self.copy_seed(command.clone());
        seed.pasted = true;
        self.pending_gesture = Some(Gesture::CopyCommitted(seed));
        self.edit(ctx, command);
    }
}
