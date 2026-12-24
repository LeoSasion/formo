// SPDX-License-Identifier: GPL-3.0-or-later
//! Switch definition membership without moving or recreating an occurrence.
use super::super::{Access, GestureMode, RequestControl, data, hierarchy};
use super::{Creation, Document, Result, fail, regroup::families};
use formo_api::{Action, EventEntry, EventOrigin, EventSource, Outcome, Reply, Request};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
struct Slot {
    previous: usize,
    name: String,
    axes: Option<Box<formo_api::Placement>>,
}

#[derive(Clone, Debug)]
pub(in crate::model) struct Replacement {
    pub updated: Vec<String>,
    slots: HashMap<String, Slot>,
    source: usize,
    transfers: Vec<families::Transfer>,
    retained: Vec<Creation>,
    curve_templates: Vec<(String, String)>,
    stored: bool,
}

impl Replacement {
    fn plan(doc: &Document, ids: &[String], source: &str) -> Result<Self> {
        if ids.is_empty()
            || ids.len() > formo_api::MAX_STEPS
            || doc.ctx.editing_group
            || doc.workbench.is_some()
        {
            return fail(
                "scope",
                "Select top-level component instances in a native document.",
            );
        }
        let component = |id: &str| -> Result<(&Creation, &str)> {
            let row = &doc.objects[*doc.index.get(id).ok_or_else(hierarchy::missing)?];
            let Some(owner) = row.source_id().filter(|_| row.container.is_none()) else {
                return fail("placement", "Select component instances without children.");
            };
            if !doc.editable_leaf(&row.object, doc.local_mesh(owner)?) {
                return fail(
                    "locked",
                    "Keep locked and hidden component placements in place.",
                );
            }
            Ok((row, owner))
        };
        let stored = !doc.index.contains_key(source) && !doc.nested.contains_key(source);
        let normalized;
        let (template, owner, mesh) = if !doc.index.contains_key(source) {
            normalized = doc.library_row(source)?.1;
            let row = &normalized;
            (
                row,
                source,
                row.mesh.as_ref().ok_or_else(hierarchy::missing)?,
            )
        } else {
            let (row, owner) = component(source)?;
            (row, owner, doc.local_mesh(owner)?)
        };
        let mut linked = HashSet::from([owner.to_owned()]);
        let mut seen = HashSet::new();
        let mut selected = HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                return fail("selection", "Choose each component only once.");
            }
            let (row, old) = component(id)?;
            if owner == old {
                continue;
            }
            if let (Some(axes), Some(scale)) =
                (&template.object.drawing_axes, &row.object.instance_scale)
            {
                super::super::batch::scaling::in_child(axes.frame, **scale)?;
            }
            row.pose().placed(mesh.extent())?;
            linked.insert(old.to_owned());
            selected.insert(id.as_str());
        }
        if selected.is_empty() {
            return fail("same_component", "Choose a different component.");
        }
        if doc
            .dimensions
            .iter()
            .flat_map(|d| d.path_ids())
            .any(|id| selected.contains(id.as_str()))
        {
            return fail(
                "dimension_in_use",
                "A dimension is attached to a selected component.",
            );
        }
        let mut protected = HashSet::new();
        let transfers = families::replace(doc, &linked, &selected, owner, &mut protected)?;
        data::check_relocation(doc, &doc.plugin_data, &protected)?;
        let indices: HashMap<_, _> = transfers
            .iter()
            .enumerate()
            .map(|(i, t)| (t.key(), i))
            .collect();
        let source = indices[owner];
        let mut updated = Vec::new();
        let mut slots = HashMap::new();
        let mut retained = Vec::new();
        let mut curve_templates = Vec::new();
        for row in &doc.objects {
            let id = &row.object.id;
            if indices
                .get(id.as_str())
                .is_some_and(|&i| transfers[i].unplaced())
            {
                let stored = template_from(row)?;
                if row.mesh.as_ref().is_some_and(|m| m.has_rims()) {
                    curve_templates.push((id.clone(), stored.object.id.clone()));
                }
                retained.push(stored);
            }
            if protected.contains(id.as_str()) {
                updated.push(id.clone());
            }
            if selected.contains(id.as_str()) {
                slots.insert(
                    id.clone(),
                    Slot {
                        previous: indices[row.source_id().ok_or_else(hierarchy::missing)?],
                        name: template.object.name.clone(),
                        axes: template.object.drawing_axes.clone(),
                    },
                );
            }
        }
        Ok(Self {
            updated,
            slots,
            source,
            transfers,
            retained,
            curve_templates,
            stored,
        })
    }
    pub(in crate::model) fn affected_definitions(&self) -> impl Iterator<Item = &str> {
        self.transfers
            .iter()
            .flat_map(|t| t.visible())
            .filter(|&id| !self.stored || id != self.transfers[self.source].key())
    }
    // A previous definition key can now refer to the replacement even
    // when both meshes and both names happen to be identical.
    pub(super) fn reuses_owner(&self, owners: &HashSet<String>) -> bool {
        self.transfers
            .iter()
            .any(|t| t.next_visible() != Some(t.key()) && owners.contains(t.key()))
    }

    pub(super) fn curve_successors(&self) -> impl Iterator<Item = (&str, &str)> {
        self.transfers
            .iter()
            .filter(|t| !t.unplaced())
            .filter_map(|t| t.curve_successor())
            .chain(
                self.curve_templates
                    .iter()
                    .map(|(a, b)| (a.as_str(), b.as_str())),
            )
    }
    pub(super) fn apply(&mut self, doc: &mut Document, forward: bool) {
        if forward {
            doc.kept.extend(self.retained.iter().cloned());
        } else {
            doc.kept.truncate(doc.kept.len() - self.retained.len());
        }
        for (id, slot) in &mut self.slots {
            let o = &mut doc.objects[doc.index[id]].object;
            std::mem::swap(&mut o.name, &mut slot.name);
            std::mem::swap(&mut o.drawing_axes, &mut slot.axes);
        }
        families::apply_with(doc, &self.transfers, forward, |id| {
            self.slots
                .get(id)
                .map(|s| if forward { self.source } else { s.previous })
        });
    }
}

pub(in crate::model) fn valid_template(row: &Creation) -> bool {
    let o = &row.object;
    row.container.is_none()
        && row.source_id() == Some(&o.id)
        && o.layer.is_none()
        && o.material.is_none()
        && !o.hidden
        && !o.locked
        && o.translation == Some([0.; 3])
        && o.frame.is_none()
        && o.rotation_z == 0
        && !o.mirrored
        && o.instance_scale.is_none()
        && o.scale_factors.is_none()
        && row.mesh.as_ref().is_some_and(|m| {
            m.attributes().is_none_or(|a| {
                !a.edges.iter().any(|e| e.protected)
                    && !a.faces.iter().any(|f| f.hidden || f.protected)
            })
        })
}

fn template_from(original: &Creation) -> Result<Creation> {
    let mut row = original.clone();
    row.object.id = uuid::Uuid::new_v4().simple().to_string();
    normalized(row)
}

fn normalized(mut row: Creation) -> Result<Creation> {
    let o = &mut row.object;
    o.prototype_id = Some(o.id.clone());
    o.layer = None;
    o.material = None;
    o.frame = None;
    o.translation = Some([0.; 3]);
    o.rotation_z = 0;
    o.mirrored = false;
    o.instance_scale = None;
    o.scale_factors = None;
    if !valid_template(&row) {
        return fail(
            "last_component",
            "Keep one instance of this component to preserve protected data.",
        );
    }
    Ok(row)
}

impl Document {
    /// Library records are not addressable occurrences or drawing rows.
    pub fn kept_components(&self) -> impl Iterator<Item = (&str, &str, bool)> {
        self.kept.iter().map(|c| {
            (
                c.object.id.as_str(),
                c.object.name.as_str(),
                self.editable_leaf(&c.object, c.mesh.as_ref().unwrap()),
            )
        })
    }

    fn kept_row(&self, id: &str) -> Result<(usize, &Creation)> {
        let (at, row) = self
            .kept
            .iter()
            .enumerate()
            .find(|(_, c)| c.object.id == id)
            .ok_or_else(hierarchy::missing)?;
        if self.ctx.editing_group || !self.editable_leaf(&row.object, row.mesh.as_ref().unwrap()) {
            return fail(
                "locked",
                "Check the component layers and return to the model.",
            );
        }
        Ok((at, row))
    }

    pub fn is_library_source(&self, id: &str) -> bool {
        self.nested.get(id).is_some_and(|m| m.visible.is_none())
            || self.kept.iter().any(|row| row.object.id == id)
    }

    // A nested-only definition has no root placement to copy. Re-resolve
    // its complete family and take the local origin, never a parent's pose.
    fn library_row(&self, id: &str) -> Result<(Option<hierarchy::Embedded>, Creation)> {
        if !self.nested.contains_key(id) {
            return self.kept_row(id).map(|(_, row)| (None, row.clone()));
        }
        if self.ctx.editing_group || self.workbench.is_some() {
            return Err(hierarchy::missing());
        }
        let link = self
            .embedded_copy_link(id, &std::cell::Cell::new(65_536))?
            .filter(|l| l.visible.is_none() && l.anchor.id == id)
            .ok_or_else(hierarchy::missing)?;
        if !self.editable_leaf(&link.source, &link.mesh) {
            return fail("locked", "Check the component layers and its parents.");
        }
        let row = normalized(Creation {
            object: link.source,
            mesh: Some(link.mesh),
            container: None,
        })?;
        Ok((Some(link.anchor), row))
    }

    /// Use the same bounded renderer as the live instance card without
    /// exposing a library record to general occurrence queries.
    pub fn library_thumbnail(&self, id: &str) -> Result<String> {
        use super::super::analysis;
        let (_, row) = self.library_row(id)?;
        let mesh = row.mesh.as_ref().unwrap();
        if mesh.has_hidden_elements() {
            return fail("hidden", "Keep hidden parts out of the component card.");
        }
        let mut cache = analysis::Cache::default();
        cache.reserve_render(160)?;
        let part = cache.locate(
            self,
            analysis::Projection {
                id: row.object.id.clone(),
                prototype_id: None,
                pose: row.pose(),
            },
            None,
            Some(mesh),
            false,
        )?;
        let Outcome::RenderSelection { png_base64, .. } =
            analysis::render_selection(vec![part], formo_api::PreviewView::Iso, 160)?
        else {
            return fail("render", "No component preview available.");
        };
        Ok(png_base64)
    }

    pub fn library_preview(&self, id: &str) -> Result<([f64; 3], Vec<[[f32; 3]; 2]>)> {
        let (_, row) = self.library_row(id)?;
        let offset = row
            .object
            .drawing_axes
            .as_deref()
            .map_or([0.; 3], |a| a.origin);
        let mesh = row.mesh.as_ref().unwrap().wire();
        let edges = mesh
            .edges
            .iter()
            .enumerate()
            .filter(|(i, _)| mesh.flags(*i) & 2 == 0)
            .map(|(_, pair)| {
                pair.map(|vertex| {
                    std::array::from_fn(|i| (mesh.points[vertex][i] - offset[i]) as f32)
                })
            })
            .collect();
        Ok((offset, edges))
    }

    /// Place the first root of a stored or nested-only definition, in metres.
    pub fn place_library_component(&mut self, base: &str, id: &str, origin: [f64; 3]) -> Reply {
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::ComponentLibrary,
            |doc, patch, results| {
                let (embedded, mut row) = doc.library_row(id)?;
                if let Some(anchor) = embedded {
                    let owner = uuid::Uuid::new_v4().simple().to_string();
                    row.object.id = owner.clone();
                    row.object.prototype_id = Some(owner.clone());
                    patch.mounts.push(hierarchy::Mount {
                        kind: hierarchy::MountKind::Expose(owner),
                        embedded: anchor,
                        mesh: row.mesh.as_ref().unwrap().clone(),
                    });
                } else {
                    let (at, template) = doc.kept_row(id)?;
                    patch.placed_template = Some(Box::new((at, template.clone())));
                }
                row.object.layer = doc.ctx.active_layer.clone();
                row.object.translation = Some(super::super::geometry::precise_point(
                    origin,
                    "Check the component placement.",
                )?);
                let mesh = row.mesh.as_ref().unwrap();
                if !doc.editable_leaf(&row.object, mesh) {
                    return fail("layer", "Choose a visible and unlocked layer.");
                }
                row.pose().placed(mesh.extent())?;
                results.push(Outcome::Object {
                    object: row.object.clone(),
                });
                patch.created.push(row);
                Ok(false)
            },
        )
        .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }
}

impl Document {
    /// Replace selected root placements with a component from this revision.
    pub fn replace_components(&mut self, base: &str, ids: &[String], source: &str) -> Reply {
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::ComponentLibrary,
            |doc, patch, results| {
                let plan = Replacement::plan(doc, ids, source)?;
                let mut changed = ids.iter().filter(|id| plan.slots.contains_key(*id));
                let first_id = changed.next().ok_or_else(hierarchy::missing)?.clone();
                let last_id = changed.next_back().unwrap_or(&first_id).clone();
                results.push(Outcome::Edited {
                    count: plan.slots.len(),
                    first_id,
                    last_id,
                });
                if plan.stored {
                    let (at, row) = doc.kept_row(source)?;
                    patch.placed_template = Some(Box::new((at, row.clone())));
                }
                patch.replacement = Some(Box::new(plan));
                Ok(false)
            },
        )
        .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }
}
