// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit object visibility belongs to an occurrence. Face and edge
//! visibility belongs to the editable definition in the open context.
use super::{Creation, Document, Host, Result};
use crate::model::{fail, hierarchy, scenes::Visibility, topology, Mesh};
use formo_api::{Element, ElementKind, Resolution, DEFAULT_LAYER};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default)]
pub struct HiddenSelection {
    pub objects: Vec<String>,
    pub elements: BTreeMap<String, Vec<Element>>,
}

impl HiddenSelection {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.elements.is_empty()
    }
}

impl Document {
    // Return direct siblings, or the open component itself. An occurrence
    // reached through an ordinary group must not expose other definitions.
    pub(super) fn visibility_scope(&self, path: &[String]) -> Result<(&[Creation], bool)> {
        let mut rows = &self.objects[..];
        for (level, key) in path.iter().enumerate() {
            let row = rows
                .iter()
                .find(|r| r.object.id == *key)
                .ok_or_else(hierarchy::missing)?;
            let obj = &row.object;
            if obj.hidden
                || obj.locked
                || !obj.editable
                || self
                    .ctx
                    .blocked_layers
                    .contains(obj.layer.as_deref().unwrap_or(DEFAULT_LAYER))
            {
                return fail("locked", "Reopen a visible, unlocked editing context.");
            }
            if level + 1 == path.len() && obj.child_count == 0 && row.source_id().is_some() {
                return Ok((std::slice::from_ref(row), true));
            }
            if !self.can_draw_in(&row)
                || row
                    .container
                    .as_ref()
                    .is_some_and(|c| c.terrain.is_some() || c.text.is_some())
            {
                return fail("scope", "Choose an ordinary editable group.");
            }
            rows = row.children();
        }
        Ok((rows, false))
    }

    pub(super) fn member_visibility(
        &self,
        path: &[String],
        ids: &[String],
        hide: bool,
    ) -> Result<Visibility> {
        let (children, family) = self.visibility_scope(path)?;
        let keys: HashSet<_> = ids.iter().collect();
        if path.is_empty()
            || family
            || keys.is_empty()
            || keys.len() != ids.len()
            || keys.len() > formo_api::MAX_GROUP_MEMBERS
        {
            return fail("scope", "Choose distinct children of one open group.");
        }
        for child in children.iter().filter(|r| keys.contains(&r.object.id)) {
            let o = &child.object;
            if o.hidden == hide
                || hide
                    && (o.locked
                        || !o.editable
                        || self
                            .ctx
                            .blocked_layers
                            .contains(o.layer.as_deref().unwrap_or(DEFAULT_LAYER)))
            {
                return fail("locked", "Check the selected members and layers.");
            }
        }
        let delta = Visibility::plan(
            &self.objects,
            |o| if keys.contains(&o.id) { hide } else { o.hidden },
            &[],
            &[],
        )?;
        if children
            .iter()
            .filter(|r| keys.contains(&r.object.id))
            .count()
            != keys.len()
            || delta.changed.len() != keys.len()
        {
            return fail("scope", "Choose direct members of the current group.");
        }
        Ok(delta)
    }

    /// Read-only hints for the native command binder. The command verifies
    /// scope, revision, mesh handles and all write permissions again.
    pub fn hidden_selection(&self, path: &[String], last: bool) -> Result<HiddenSelection> {
        let (rows, family) = self.visibility_scope(path)?;
        let mut all = HiddenSelection::default();
        if path.is_empty() {
            all.objects = hierarchy::walk(rows)
                .filter(|r| r.object.hidden)
                .map(|r| r.object.id.clone())
                .collect();
        } else if !family {
            all.objects = rows
                .iter()
                .filter(|r| r.object.hidden)
                .map(|r| r.object.id.clone())
                .collect();
        }
        let mut sources = HashMap::new();
        for row in rows {
            let o = &row.object;
            if o.child_count != 0
                || !family && (row.source_id().is_some() || self.shared.contains_key(&o.id))
            {
                continue;
            }
            let mesh = if family {
                let owner = row.source_id().ok_or_else(hierarchy::missing)?;
                if path.len() == 1 {
                    self.local_mesh(owner)?
                } else {
                    &self.nested.get(owner).ok_or_else(hierarchy::missing)?.mesh
                }
            } else if let Some(m) = &row.mesh {
                m
            } else {
                continue;
            };
            if !mesh.has_hidden_elements() || !self.editable_leaf(o, mesh) {
                continue;
            }
            if last {
                sources.insert(o.id.as_str(), (o, mesh));
            } else {
                all.elements.insert(o.id.clone(), hidden(mesh));
            }
        }
        if !last || all.objects.is_empty() && sources.is_empty() {
            return Ok(all);
        }
        let objects: HashSet<_> = all.objects.iter().collect();
        let mut current = HashMap::new();
        for entry in self.undo.iter().rev() {
            let mut found = HiddenSelection::default();
            if path.is_empty() {
                found.objects = entry
                    .patch
                    .edited
                    .iter()
                    .filter(|edit| {
                        !edit.before.hidden && edit.after.hidden && objects.contains(&edit.after.id)
                    })
                    .map(|edit| edit.after.id.clone())
                    .collect();
            } else if entry.patch.hidden_in.as_deref() == Some(path) {
                found.objects = entry
                    .patch
                    .scene_visibility
                    .changed
                    .iter()
                    .filter(|id| objects.contains(*id))
                    .cloned()
                    .collect();
                found.objects.sort_unstable();
            }
            for (from, parts) in &entry.patch.hidden_parts {
                let Some(id) = from.path.last() else { continue };
                let Some(&(o, mesh)) = sources.get(id.as_str()) else {
                    continue;
                };
                let route = if family {
                    path.to_vec()
                } else {
                    path.iter().cloned().chain([id.clone()]).collect()
                };
                if route != from.path {
                    continue;
                }
                let (handle, snap) = match current.entry(id) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let snap = topology::Snapshot::new(mesh)?;
                        let handle =
                            topology::handle(&self.ctx.namespace, o, Some(route), snap.stamp());
                        e.insert((handle, snap))
                    }
                };
                for item in topology::resolve(handle, snap, from, parts.clone())? {
                    if item.state != Resolution::Unique {
                        continue;
                    }
                    let part = Element {
                        kind: item.source.kind,
                        index: item.targets[0],
                    };
                    if is_hidden(mesh, part) {
                        found.elements.entry(id.clone()).or_default().push(part);
                    }
                }
            }
            if !found.is_empty() {
                return Ok(found);
            }
        }
        Ok(HiddenSelection::default())
    }
}

fn is_hidden(mesh: &Mesh, e: Element) -> bool {
    match e.kind {
        ElementKind::Vertex => false,
        ElementKind::Edge => mesh.wire().flags(e.index) & 2 != 0,
        ElementKind::Face => mesh.attributes().is_some_and(|a| {
            a.faces
                .binary_search_by_key(&e.index, |r| r.face)
                .is_ok_and(|i| a.faces[i].hidden)
        }),
    }
}

fn hidden(mesh: &Mesh) -> Vec<Element> {
    let mut parts = Vec::new();
    if mesh.is_explicit() {
        let wire = mesh.wire();
        parts.extend(
            (0..wire.edges.len())
                .filter(|&i| wire.flags(i) & 2 != 0)
                .map(|index| Element {
                    kind: ElementKind::Edge,
                    index,
                }),
        );
    }
    if let Some(attrs) = mesh.attributes() {
        parts.extend(attrs.faces.iter().filter(|r| r.hidden).map(|r| Element {
            kind: ElementKind::Face,
            index: r.face,
        }));
    }
    parts
}
