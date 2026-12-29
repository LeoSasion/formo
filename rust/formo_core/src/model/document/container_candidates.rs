// SPDX-License-Identifier: GPL-3.0-or-later
//! A Qt component shell and each of its direct leaf columns have separate
//! definitions. Splitting only one of those definitions leaves a shared tree.
use super::{fail, Creation, Document, Failure, Object, Result};
use crate::model::{attributes, batch, data, hierarchy};
use formo_api::{DEFAULT_LAYER, MAX_GROUP_MEMBERS, MAX_OBJECT_EDITS};
use std::collections::{HashMap, HashSet};

fn unsupported() -> Failure {
    Failure::new(
        "not_component",
        "Select matching empty component containers with private leaf families.",
    )
}

// Count all uses, including occurrences buried in unrelated parents. The
// family vectors contain only top-level roots, in original FM order.
#[derive(Default)]
struct Families<'a> {
    roots: HashMap<&'a str, Vec<&'a Creation>>,
    uses: HashMap<&'a str, usize>,
    exposed: HashMap<&'a str, Vec<usize>>,
    referenced: HashSet<String>,
    dimensioned: HashSet<&'a str>,
}

impl Document {
    // Wrapping keeps the shell and its leaves intact. The reverse gesture
    // finds the same shell one level below its original root position.
    pub(super) fn check_shell_wrapper<'a>(
        &self,
        wrapper: &Object,
        members: impl Iterator<Item = &'a Creation> + Clone,
    ) -> Result<bool> {
        let mut shells = members
            .clone()
            .filter(|c| c.container.is_some() && c.source_id().is_some());
        let Some(shell) = shells.next() else {
            return Ok(false);
        };
        if shells.next().is_some()
            || !(2..=MAX_GROUP_MEMBERS).contains(&wrapper.child_count)
            || members.clone().count() != wrapper.child_count
        {
            return fail(
                "placement",
                "Wrap one private component with loose geometry.",
            );
        }
        if let Some(&index) = self.index.get(&wrapper.id) {
            let parent = &self.objects[index];
            if parent.mesh.is_some()
                || parent
                    .container
                    .as_ref()
                    .is_none_or(|c| c.source.is_some() || c.terrain.is_some() || c.text.is_some())
                || self.shared.contains_key(&wrapper.id)
            {
                return fail("placement", "Dissolve only an ordinary outer group.");
            }
        }
        // The ordinary wrapper carries any loose member anchors through
        // dimensions::swap. Only the private subtree must be unanchored.
        check_access(self, wrapper)?;
        let scan = Families::scan(self)?;
        // Do not infer uniqueness from the shell UID. A nested owner can
        // have a second use anywhere, including outside this wrapper.
        if scan.check(self, &[shell])? {
            return Err(unsupported());
        }
        check_scene_masks(self, wrapper, members)?;
        Ok(true)
    }

    pub fn unique_container_candidates(&self) -> HashSet<String> {
        self.container_edit_candidates().0
    }

    /// A copy can be eligible for both Make Unique and Explode.
    pub fn container_edit_candidates(&self) -> (HashSet<String>, HashSet<String>) {
        let (unique, release, _) = self.container_action_candidates();
        (unique, release)
    }

    /// Make Unique, Explode and wrapping with loose geometry, respectively.
    /// Only a private shell may change depth while keeping its children.
    pub fn container_action_candidates(
        &self,
    ) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
        let Ok(scan) = Families::scan(self) else {
            return Default::default();
        };
        let mut unique = HashSet::new();
        let mut release = HashSet::new();
        let mut wrap = HashSet::new();
        for rows in scan.roots.values() {
            let Ok(exposed) = scan.check(self, rows) else {
                continue;
            };
            if let [root] = rows.as_slice() {
                release.insert(root.object.id.clone());
                if !exposed {
                    wrap.insert(root.object.id.clone());
                }
                continue;
            }
            for (i, row) in rows.iter().enumerate() {
                if i != 0 && check_scene_masks(self, &row.object, row.children().iter()).is_ok() {
                    release.insert(row.object.id.clone());
                }
                let edits =
                    hierarchy::ContainerFork::edits(i == 0, rows.len(), row.children().len());
                if !exposed && edits <= MAX_OBJECT_EDITS {
                    unique.insert(row.object.id.clone());
                }
            }
        }
        (unique, release, wrap)
    }

    pub(super) fn check_container_family<'a>(&'a self, id: &str) -> Result<Vec<&'a Creation>> {
        self.checked_containers(id, false)
    }

    pub(super) fn check_container_release(&self, id: &str) -> Result<()> {
        self.checked_containers(id, true).map(drop)
    }

    fn checked_containers(&self, id: &str, release: bool) -> Result<Vec<&Creation>> {
        let root = self
            .index
            .get(id)
            .and_then(|&i| self.objects.get(i))
            .ok_or_else(unsupported)?;
        let source = root
            .container
            .as_ref()
            .and_then(|c| c.source.as_deref())
            .ok_or_else(unsupported)?;
        let mut scan = Families::scan(self)?;
        let rows = scan.roots.remove(source).ok_or_else(unsupported)?;
        if !release && rows.len() == 1 || release && rows.len() > 1 && id == source {
            return Err(unsupported());
        }
        let exposed = scan.check(self, &rows)?;
        if !release && exposed {
            return Err(unsupported());
        }
        if release && rows.len() > 1 {
            check_scene_masks(self, &root.object, root.children().iter())?;
        }
        Ok(rows)
    }
}

impl<'a> Families<'a> {
    fn scan(doc: &'a Document) -> Result<Self> {
        let mut scan = Self::default();
        // Ordinary projects without any embedded definition need no traversal.
        if doc.nested.is_empty() {
            return Ok(scan);
        }
        let mut left = 65_536usize;
        for (i, root) in doc.objects.iter().enumerate() {
            if let Some(source) = root.container.as_ref().and_then(|c| c.source.as_deref()) {
                scan.roots.entry(source).or_default().push(root);
            } else if let Some(key) = root.source_id().filter(|key| doc.shared.contains_key(*key)) {
                scan.exposed.entry(key).or_default().push(i);
            }
            for row in hierarchy::walk(std::slice::from_ref(root)) {
                left = left
                    .checked_sub(1)
                    .ok_or_else(|| Failure::new("limit", "Check at most 65536 placements."))?;
                if let Some(source) = row.source_id() {
                    *scan.uses.entry(source).or_default() += 1;
                }
            }
        }
        // The last top-level shell can have moved into an ordinary group.
        if !scan.uses.is_empty() {
            data::visit_relocation_roots(doc, &doc.plugin_data, |id| {
                scan.referenced.insert(id);
                Ok(())
            })?;
            scan.dimensioned.extend(
                doc.dimensions
                    .iter()
                    .flat_map(|d| d.path_ids())
                    .map(String::as_str),
            );
        }
        Ok(scan)
    }

    // A true result means previous lifts have introduced top-level leaf
    // peers. They may take part in another lift, never a private fork.
    fn check(&self, doc: &Document, roots: &[&Creation]) -> Result<bool> {
        let first = roots.first().ok_or_else(unsupported)?;
        let source = first.object.id.as_str();
        let columns = first.children();
        if roots.len() > MAX_OBJECT_EDITS
            || !(1..=MAX_GROUP_MEMBERS).contains(&columns.len())
            || first.source_id() != Some(source)
            || self.uses.get(source) != Some(&roots.len())
        {
            return Err(unsupported());
        }
        let mut forks = batch::FORK_BUDGET;
        let mut bytes = attributes::BUDGET;
        let mut exposed = false;
        for (index, root) in roots.iter().enumerate() {
            let shell = root.container.as_ref().ok_or_else(unsupported)?;
            if root.mesh.is_some()
                || root.object.prototype_id.is_some()
                || shell.text.is_some()
                || shell.terrain.is_some()
                || shell.children.len() != columns.len()
                || root.object.child_count != columns.len()
                || doc.nested.contains_key(&root.object.id)
                || doc.shared.contains_key(&root.object.id)
            {
                return Err(unsupported());
            }
            self.check_placement(doc, &root.object)?;
            for (leaf, owner) in shell.children.iter().zip(columns) {
                let key = owner.object.id.as_str();
                // Every first-row leaf must hold its own column. This also
                // rules out a repeated definition in another column.
                if leaf.container.is_some()
                    || leaf.object.child_count != 0
                    || leaf.source_id() != Some(key)
                    || leaf.mesh.is_some() != (index == 0)
                    || doc.nested.contains_key(&leaf.object.id) != (index == 0)
                    || doc.shared.contains_key(&leaf.object.id)
                {
                    return Err(unsupported());
                }
                self.check_placement(doc, &leaf.object)?;
                if index != 0 {
                    continue;
                }
                // Inspect each immutable mesh once. Every instance above
                // still has its own placement, layer, material and lock.
                let stored = doc.nested.get(key).ok_or_else(unsupported)?;
                let mesh = &stored.mesh;
                exposed |= stored.visible.is_some();
                if self.uses.get(key) != Some(&roots.len())
                    || !leaf.mesh.as_ref().is_some_and(|m| m.same_snapshot(mesh))
                    || mesh.pictures().is_some()
                    || mesh.has_rims()
                {
                    return Err(unsupported());
                }
                batch::charge_private_leaf(mesh, &mut forks, &mut bytes)?;
                if !doc.editable_leaf(&leaf.object, mesh)
                    || mesh.has_hidden_elements()
                    || mesh.attributes().is_some_and(|a| {
                        a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.protected)
                    })
                {
                    return fail("locked", "Keep protected component geometry in place.");
                }
            }
        }
        if exposed {
            // On the last lift the embedded leaves become visible owners.
            // All exposed rows must still follow them in complete columns.
            self.check_exposed(doc, first, roots.len())?;
        }
        if roots.len() == 1 {
            check_scene_masks(doc, &first.object, columns.iter())?;
        }
        Ok(exposed)
    }

    // A lift inserts the complete row in column order at the old shell's
    // slot. Prove those same links and positions from the current document
    // after reopening, without relying on an earlier transaction receipt.
    fn check_exposed(&self, doc: &Document, first: &Creation, shells: usize) -> Result<()> {
        let owner = &first.object.id;
        let head = *doc.index.get(owner).ok_or_else(unsupported)?;
        let mut starts: Option<&[usize]> = None;
        for (col, leaf) in first.children().iter().enumerate() {
            let key = &leaf.object.id;
            let stored = doc.nested.get(key).ok_or_else(unsupported)?;
            let top = stored.visible.as_deref().ok_or_else(unsupported)?;
            let link = doc.shared.get(top).ok_or_else(unsupported)?;
            let positions = self.exposed.get(top).ok_or_else(unsupported)?;
            let rows = *starts.get_or_insert(positions);
            if link.id != *key
                || link.root != *owner
                || link.original != *key
                || positions.len() != rows.len()
                || shells + positions.len() > MAX_OBJECT_EDITS
                || self.uses.get(top) != Some(&positions.len())
            {
                return Err(unsupported());
            }
            for (i, (&start, &at)) in rows.iter().zip(positions).enumerate() {
                let peer = &doc.objects[at];
                if start <= head
                    || at != start + col
                    || peer.container.is_some()
                    || peer.object.child_count != 0
                    || (peer.object.id == top) != (i == 0)
                    || peer.mesh.is_some() != (i == 0)
                    || peer
                        .mesh
                        .as_ref()
                        .is_some_and(|m| !m.same_snapshot(&stored.mesh))
                {
                    return Err(unsupported());
                }
                self.check_placement(doc, &peer.object)?;
            }
        }
        Ok(())
    }

    fn check_placement(&self, doc: &Document, o: &Object) -> Result<()> {
        check_access(doc, o)?;
        if self.referenced.contains(&o.id) {
            return fail(
                "object_in_use",
                "A document record references this component family.",
            );
        }
        if self.dimensioned.contains(o.id.as_str()) {
            return fail(
                "dimension_in_use",
                "A dimension is attached to this component family.",
            );
        }
        Ok(())
    }
}

fn check_access(doc: &Document, o: &Object) -> Result<()> {
    if !o.editable
        || o.locked
        || o.hidden
        || doc
            .ctx
            .blocked_layers
            .contains(o.layer.as_deref().unwrap_or(DEFAULT_LAYER))
    {
        return fail(
            "locked",
            "Keep locked or hidden component placements in place.",
        );
    }
    Ok(())
}

// Inserting or removing a parent must not change scene visibility. A child
// already hidden by its own layer or UID remains hidden at either depth.
fn check_scene_masks<'a>(
    doc: &Document,
    parent: &Object,
    children: impl Iterator<Item = &'a Creation> + Clone,
) -> Result<()> {
    for view in &doc.scenes.views {
        let layer_hidden = |o: &Object| {
            let layer = o.layer.as_deref().unwrap_or(DEFAULT_LAYER);
            view.hidden_layers()
                .binary_search_by(|name| name.as_str().cmp(layer))
                .is_ok()
        };
        if view.hidden(parent)
            || layer_hidden(parent)
                && children.clone().any(|child| {
                    child.object.layer != parent.layer
                        && !layer_hidden(&child.object)
                        && !view.hidden(&child.object)
                })
        {
            return fail(
                "placement",
                "Keep this component container to preserve saved scene visibility.",
            );
        }
    }
    Ok(())
}
