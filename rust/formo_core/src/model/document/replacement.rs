// SPDX-License-Identifier: GPL-3.0-or-later
//! Switch definition membership without moving or recreating an occurrence.
use super::super::{Access, GestureMode, RequestControl, data, hierarchy};
use super::{Creation, Document, Patch, Result, fail, regroup::families};
use formo_api::{Action, EventEntry, EventOrigin, EventSource, Outcome, Reply, Request};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
struct Slot {
    previous: usize,
    name: String,
    axes: Option<Box<formo_api::Placement>>,
    baked_scale: Option<Box<[f64; 3]>>,
}

#[derive(Clone, Debug)]
pub(in crate::model) struct Replacement {
    pub updated: Vec<String>,
    slots: HashMap<String, Slot>,
    source: usize,
    pub(super) transfers: Vec<families::Transfer>,
    retained: Vec<Creation>,
    curve_templates: Vec<(String, String)>,
    retired_figure: Option<String>,
    stored: bool,
}

impl Replacement {
    fn plan(doc: &Document, ids: &[String], source: &str) -> Result<Self> {
        if ids.is_empty()
            || ids.len() > formo_api::MAX_STEPS
            || doc.ctx.editing_group
        {
            return fail(
                "scope",
                "Select top-level component instances outside group editing.",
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
            doc.check_library_format()?;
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
        // Legacy envelopes cannot persist the native zero-instance table.
        // Check the actual transfers, including any remaining embedded uses.
        if doc.workbench.is_some() && transfers.iter().any(|t| t.unplaced()) {
            return fail(
                "legacy_last_component",
                "This older file format cannot store unplaced component definitions. Keep at least one instance of the original component.",
            );
        }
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
                        baked_scale: template.object.scale_factors.clone(),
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
            retired_figure: None,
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
        // A replaced occurrence keeps its ID, even if the new mesh is also
        // a camera-facing picture. The template marker belongs to the old
        // content. Swap it back on admission failure or undo.
        if self.retired_figure.is_some()
            || doc.initial_figure.as_ref().is_some_and(|id| self.slots.contains_key(id))
        {
            std::mem::swap(&mut doc.initial_figure, &mut self.retired_figure);
        }
        if forward {
            doc.kept.extend(self.retained.iter().cloned());
        } else {
            doc.kept.truncate(doc.kept.len() - self.retained.len());
        }
        for (id, slot) in &mut self.slots {
            let o = &mut doc.objects[doc.index[id]].object;
            std::mem::swap(&mut o.name, &mut slot.name);
            std::mem::swap(&mut o.drawing_axes, &mut slot.axes);
            std::mem::swap(&mut o.scale_factors, &mut slot.baked_scale);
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
    // The mesh is already scaled. Keep its absolute factors with its axes,
    // dropping only the additional transform of this one occurrence.
    o.instance_scale = None;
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

    // In older Qt projects only allow plain geometry that can stay in the
    // original FM 1 envelope. Never renumber legacy curves or promote file
    // versions to support a library operation. This also gates previews.
    fn check_library_format(&self) -> Result<()> {
        let Some(meta) = &self.workbench else { return Ok(()) };
        if !meta.rims.is_empty()
            || !self.curves.is_empty()
            || !self.kept.is_empty()
            || !self.plugin_data.is_empty()
            || !self.dimensions.is_empty()
            || !self.labels.is_empty()
            || !self.sections.is_empty()
            || !self.textures.is_empty()
            || !self.reference_images.is_empty()
            || !self.site.empty()
            || !self.scenes.empty()
            || super::super::fm::style_format(&self.scenes, self.view.views.as_deref()).is_some()
            || !self.patterns.is_empty()
            || !self.bricks.is_empty()
            || self.lines.has_colors()
            || !self.lines.custom.is_empty()
            || self.layers.iter().any(|l| l.hatch.is_some() || !l.linetype.continuous())
            || hierarchy::walk(&self.objects).any(|row| {
                row.object.drawing_axes.is_some()
                    || row.object.instance_scale.is_some()
                    || row.object.scale_factors.is_some()
                    || !row.pose().orientation.aligned()
                    || row.container.as_ref().is_some_and(|c| {
                        c.source.is_some() || c.terrain.is_some() || c.text.is_some()
                    })
                    || row.mesh.as_ref().is_some_and(|mesh| {
                        mesh.has_rims() || mesh.pictures().is_some()
                            || mesh.history().is_some_and(|h| !h.is_empty())
                    })
            })
        {
            return fail("scope", "Use plain components without protected data in this older file.");
        }
        Ok(())
    }

    // A nested-only definition has no root placement to copy. Re-resolve
    // its complete family and take the local origin, never a parent's pose.
    fn library_row(&self, id: &str) -> Result<(Option<hierarchy::Embedded>, Creation)> {
        if !self.nested.contains_key(id) {
            return self.kept_row(id).map(|(_, row)| (None, row.clone()));
        }
        if self.ctx.editing_group {
            return Err(hierarchy::missing());
        }
        self.check_library_format()?;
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

    /// Session-only association, recorded on the same undo entry as the
    /// initial insertion. The desktop supplies a key from its static catalog.
    pub fn bind_starter(&mut self, key: &'static str, owner: &str) -> bool {
        if key.is_empty()
            || key.len() > 64
            || self.starters.len() >= 8
            || self.starters.contains_key(key)
            || self.starters.values().any(|id| id == owner)
            || !self.is_root_definition(owner)
            || !self.redo.is_empty()
        {
            return false;
        }
        let Some(entry) = self.undo.back_mut() else {
            return false;
        };
        if entry.receipt.applied != self.ctx.revision()
            || !matches!(entry.output().created.as_slice(), [id] if id == owner)
        {
            return false;
        }
        entry
            .patch
            .previous_starters
            .get_or_insert_with(|| Box::new(self.starters.clone()));
        self.starters.insert(key, owner.to_owned());
        true
    }

    /// Prefer a root owner, otherwise keep the first nested handle. Locked
    /// placements still identify the family so the card cannot silently fork.
    pub fn starter_owner(&self, key: &str) -> Option<&str> {
        let owner = self.starters.get(key)?;
        (self.is_root_definition(owner)
            || self.nested.get(owner).is_some_and(|n| n.visible.is_none()))
        .then_some(owner.as_str())
    }

    fn surviving_starter<'a>(&'a self, patch: &'a Patch, mut id: &'a str) -> Option<&'a str> {
        let mut transfers = patch
            .regroups()
            .flat_map(|p| &p.transfers)
            .chain(patch.relocation.iter().flat_map(|p| &p.transfers))
            .chain(patch.replacement.iter().flat_map(|p| &p.transfers))
            .chain(patch.removal.iter().flat_map(|p| &p.roots));
        if let Some(plan) = transfers.find(|t| t.key() == id) {
            if plan.unplaced() {
                return None;
            }
            id = plan.successor();
        }
        if let Some(removal) = &patch.removal {
            id = removal.surviving_definition(id)?;
        }
        if let Some(edit) = &patch.member_edit {
            id = edit.transfers.surviving_definition(id)?;
        }
        for handoff in &patch.forks.handoffs {
            id = handoff.surviving_definition(id)?;
        }
        if let Some((_, to)) = patch
            .earlier_instances
            .iter()
            .find(|(from, _)| from.id == id)
        {
            id = &to.id;
        }
        id = patch.promotions.surviving_definition(id)?;
        // Exposing a nested-only component adds a new root without retiring
        // its embedded handle. The admitted registry records that exact pair.
        if let Some(nested) = self.nested.get(id) {
            let Some(root) = nested.visible.as_deref() else {
                return Some(id);
            };
            self.shared.get(root).filter(|link| link.id == id)?;
            id = root;
        }
        self.is_root_definition(id).then_some(id)
    }

    // Called after admission. Follow only proven handoffs. A replacement
    // can give an old owner ID to a different family, even when the two
    // components have identical names, geometry and transformation.
    pub(super) fn follow_starters(&mut self, patch: &mut Patch) {
        if self.starters.is_empty() {
            return;
        }
        let mut updated = None;
        for (&key, owner) in &self.starters {
            let next = self.surviving_starter(patch, owner);
            if next == Some(owner.as_str()) {
                continue;
            }
            let map = updated.get_or_insert_with(|| self.starters.clone());
            if let Some(id) = next {
                map.insert(key, id.to_owned());
            } else {
                map.remove(key);
            }
        }
        if let Some(next) = updated {
            patch.previous_starters = Some(Box::new(std::mem::replace(&mut self.starters, next)));
        }
    }

    // A bundled card always uses the definition's original coordinate frame,
    // even if the first occurrence has since been rotated, scaled or painted.
    fn live_starter(&self, id: &str) -> Result<(Option<hierarchy::Embedded>, Creation)> {
        // A legacy project can contain a newly placed native card. Only
        // the exact bound root may repeat there, never an imported Qt row.
        if self.ctx.editing_group
            || self.workbench.is_some() && (!self.is_root_definition(id)
                || !self.starters.values().any(|owner| owner == id))
        {
            return Err(hierarchy::missing());
        }
        if self.nested.contains_key(id) {
            let (anchor, row) = self.library_row(id)?;
            if row
                .mesh
                .as_ref()
                .ok_or_else(hierarchy::missing)?
                .has_hidden_elements()
            {
                return fail("locked", "Check the component and its layers.");
            }
            return Ok((anchor, row));
        }
        if !self.is_root_definition(id) {
            return Err(hierarchy::missing());
        }
        let row = &self.objects[self.index[id]];
        let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
        if !self.editable_leaf(&row.object, mesh) || mesh.has_hidden_elements() {
            return fail("locked", "Check the component and its layers.");
        }
        if let Some(anchor) = self.shared.get(id) {
            self.inspect_family(row, &anchor.id, None, &mut 65_536)?;
        } else if self
            .objects
            .iter()
            .any(|peer| peer.source_id() == Some(id) && !self.editable_leaf(&peer.object, mesh))
        {
            return fail("locked", "Check the component and its layers.");
        }
        Ok((None, normalized(row.clone())?))
    }

    pub fn starter_instance_preview(&self, id: &str) -> Result<Vec<[[f32; 3]; 2]>> {
        let (_, row) = self.live_starter(id)?;
        Ok(Self::preview_edges(&row, [0.; 3]))
    }

    pub fn library_preview(&self, id: &str) -> Result<([f64; 3], Vec<[[f32; 3]; 2]>)> {
        let (_, row) = self.library_row(id)?;
        let offset = row
            .object
            .drawing_axes
            .as_deref()
            .map_or([0.; 3], |a| a.origin);
        Ok((offset, Self::preview_edges(&row, offset)))
    }

    fn preview_edges(row: &Creation, offset: [f64; 3]) -> Vec<[[f32; 3]; 2]> {
        let mesh = row.mesh.as_ref().unwrap().wire();
        mesh.edges
            .iter()
            .enumerate()
            .filter(|(i, _)| mesh.flags(*i) & 2 == 0)
            .map(|(_, pair)| {
                pair.map(|vertex| {
                    std::array::from_fn(|i| (mesh.points[vertex][i] - offset[i]) as f32)
                })
            })
            .collect()
    }

    /// Place the first root of a stored or nested-only definition, in metres.
    pub fn place_library_component(&mut self, base: &str, id: &str, origin: [f64; 3]) -> Reply {
        self.place_definition(base, id, origin, false)
    }

    /// Add an untransformed occurrence of a live starter definition.
    pub fn place_starter_instance(&mut self, base: &str, id: &str, origin: [f64; 3]) -> Reply {
        self.place_definition(base, id, origin, true)
    }

    fn place_definition(&mut self, base: &str, id: &str, origin: [f64; 3], starter: bool) -> Reply {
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
                let (embedded, mut row) = if starter {
                    doc.live_starter(id)?
                } else {
                    doc.library_row(id)?
                };
                let repeat_root = starter && embedded.is_none();
                if repeat_root {
                    row.object.id = uuid::Uuid::new_v4().simple().to_string();
                } else if let Some(anchor) = embedded {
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
                if repeat_root {
                    // Keep the existing prototype as sole owner of the mesh.
                    row.mesh = None;
                }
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
