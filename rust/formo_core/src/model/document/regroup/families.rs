// SPDX-License-Identifier: GPL-3.0-or-later
//! A root component and its first embedded peer each carry a handle to
//! one immutable mesh. Regrouping can change either or both first uses.
use super::{
    Creation, Document, Mesh, Result, fail,
    hierarchy::{self, Embedded, Nested},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
struct Handles {
    visible: Option<String>,
    embedded: Option<Embedded>,
}
impl Handles {
    fn ids(&self) -> impl Iterator<Item = &str> {
        self.visible
            .as_deref()
            .into_iter()
            .chain(self.embedded.as_ref().map(|e| e.id.as_str()))
    }
}

#[derive(Clone, Debug)]
pub(in crate::model::document) struct Transfer {
    before: Handles,
    after: Handles,
    mesh: Mesh,
}

impl Transfer {
    pub(in crate::model::document) fn visible(&self) -> impl Iterator<Item = &str> {
        self.before
            .visible
            .as_deref()
            .into_iter()
            .chain(self.after.visible.as_deref())
    }
}

enum Layout<'a> {
    Wrap(&'a str, &'a [usize]),
    Lift(&'a [usize]),
    Remove(&'a HashSet<&'a str>),
    Replace(&'a HashSet<&'a str>, &'a str),
    Relocate(&'a [&'a Creation], Option<&'a str>),
}

pub(super) fn plan<'a>(
    doc: &'a Document,
    linked: &HashSet<String>,
    grouping: bool,
    wrapper: &str,
    positions: &[usize],
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    let layout = if grouping {
        Layout::Wrap(wrapper, positions)
    } else {
        // The remaining slots are where the lifted children will go.
        Layout::Lift(&positions[..1])
    };
    resolve(doc, linked, layout, protected)
}

/// All indices refer to the original root list, sorted in FM order. Two
/// selected parents may share a family or release different families.
pub(super) fn lift_many<'a>(
    doc: &'a Document,
    indices: &[usize],
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    let mut linked = HashSet::new();
    let mut remaining = 65_536;
    for &index in indices {
        // A nested occurrence keeps its local parent but acquires a new root.
        for row in hierarchy::walk(doc.objects[index].children()) {
            if let Some(source) = row.source_id() {
                if linked.insert(source.to_owned()) {
                    doc.inspect_family(row, source, None, &mut remaining)?;
                }
            }
        }
    }
    if linked.is_empty() {
        return Ok(Vec::new());
    }
    resolve(doc, &linked, Layout::Lift(indices), protected)
}

pub(in crate::model::document) fn relocate<'a>(
    doc: &'a Document,
    linked: &HashSet<String>,
    moving: &[&Creation],
    target: Option<&str>,
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    if linked.is_empty() {
        return Ok(Vec::new());
    }
    resolve(doc, linked, Layout::Relocate(moving, target), protected)
}

pub(in crate::model::document) fn replace<'a>(
    doc: &'a Document,
    linked: &HashSet<String>,
    selected: &HashSet<&str>,
    source: &str,
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    resolve(doc, linked, Layout::Replace(selected, source), protected)
}

// Skip the old slots and emit the moved branches at their final FM positions.
fn relocated_order(
    rows: &[Creation],
    root: Option<&str>,
    moving: &[&Creation],
    skip: &HashSet<&str>,
    destination: Option<&str>,
    record: &mut impl FnMut(&Creation, Option<&str>) -> Result<()>,
) -> Result<()> {
    for row in rows {
        if skip.contains(row.object.id.as_str()) {
            continue;
        }
        record(row, root)?;
        let owner = Some(root.unwrap_or(&row.object.id));
        if !row.children().is_empty() {
            relocated_order(row.children(), owner, moving, skip, destination, record)?;
        }
        if destination == Some(&row.object.id) {
            for branch in moving {
                for child in hierarchy::walk(std::slice::from_ref(*branch)) {
                    record(child, owner)?;
                }
            }
        }
    }
    if root.is_none() && destination.is_none() {
        for branch in moving {
            record(branch, None)?;
            for child in hierarchy::walk(branch.children()) {
                record(child, Some(&branch.object.id))?;
            }
        }
    }
    Ok(())
}

fn resolve<'a>(
    doc: &'a Document,
    linked: &HashSet<String>,
    layout: Layout<'_>,
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    let mut plans = Vec::new();
    let mut sources = HashMap::new();
    let budget = std::cell::Cell::new(65_536);
    for source in linked {
        // Both a selected root and a selected subgroup can name this family.
        // Resolve its two existing handles once, regardless of pick order.
        if sources.contains_key(source) {
            continue;
        }
        let (before, mesh) = if let Some(&index) = doc.index.get(source) {
            let owner = &doc.objects[index];
            let embedded = doc.shared.get(source).cloned();
            if let Some(key) = embedded.as_ref().filter(|key| !linked.contains(&key.id)) {
                // Check other parents as well as the selected root. On a
                // dissolve check_occurrence already did the same walk.
                let link = doc
                    .embedded_copy_link(&key.id, &budget)?
                    .ok_or_else(hierarchy::missing)?;
                if link.visible.as_ref() != Some(source) || link.anchor.root != key.root {
                    return Err(hierarchy::missing());
                }
            }
            (
                Handles {
                    visible: Some(source.clone()),
                    embedded,
                },
                owner.mesh.as_ref().ok_or_else(hierarchy::missing)?,
            )
        } else if !doc.nested.contains_key(source)
            && matches!(layout, Layout::Replace(_, id) if id == source)
        {
            let template = doc
                .kept
                .iter()
                .find(|c| &c.object.id == source)
                .ok_or_else(hierarchy::missing)?;
            (
                Handles {
                    visible: Some(source.clone()),
                    embedded: None,
                },
                template.mesh.as_ref().ok_or_else(hierarchy::missing)?,
            )
        } else {
            let stored = doc.nested.get(source).ok_or_else(hierarchy::missing)?;
            let embedded = match &stored.visible {
                Some(top) => doc.shared[top].clone(),
                None => Embedded {
                    id: source.clone(),
                    root: String::new(),
                    original: source.clone(),
                },
            };
            (
                Handles {
                    visible: stored.visible.clone(),
                    embedded: Some(embedded),
                },
                &stored.mesh,
            )
        };
        for id in before.ids() {
            if sources.insert(id.to_owned(), plans.len()).is_some() {
                return Err(hierarchy::ambiguous());
            }
        }
        plans.push(Transfer {
            before,
            after: Handles::default(),
            mesh: mesh.clone(),
        });
    }
    // Scan the *result* in FM order without building a second placement
    // tree. Each embedded anchor follows the root containing its new path.
    let mut record = |row: &Creation, parent: Option<&str>| -> Result<()> {
        let source = match layout {
            Layout::Replace(selected, source)
                if parent.is_none() && selected.contains(row.object.id.as_str()) =>
            {
                Some(source)
            }
            _ => row.source_id(),
        };
        let Some(&i) = source.and_then(|s| sources.get(s)) else {
            return Ok(());
        };
        let transfer = &mut plans[i];
        if row.container.is_some() || !doc.editable_leaf(&row.object, &transfer.mesh) {
            return fail(
                "locked",
                "Keep locked and hidden component placements in place.",
            );
        }
        let id = &row.object.id;
        if let Some(root) = parent {
            if transfer.after.embedded.is_none() {
                transfer.after.embedded = Some(Embedded {
                    id: id.clone(),
                    root: root.to_owned(),
                    original: transfer.before.embedded.as_ref().map_or_else(
                        || transfer.before.visible.clone().unwrap(),
                        |e| e.original.clone(),
                    ),
                });
            }
        } else if transfer.after.visible.is_none() {
            transfer.after.visible = Some(id.clone());
        }
        Ok(())
    };
    if let Layout::Relocate(moving, target) = layout {
        for root in &doc.objects {
            if hierarchy::walk(std::slice::from_ref(root))
                .any(|row| row.source_id().is_some_and(|s| sources.contains_key(s)))
            {
                protected.insert(&root.object.id);
            }
        }
        let skip = moving.iter().map(|c| c.object.id.as_str()).collect();
        relocated_order(&doc.objects, None, moving, &skip, target, &mut record)?;
    } else {
        for (i, root) in doc.objects.iter().enumerate() {
            match layout {
                Layout::Wrap(wrapper, positions) => {
                    if i == positions[0] {
                        for &j in positions {
                            for member in hierarchy::walk(std::slice::from_ref(&doc.objects[j])) {
                                record(member, Some(wrapper))?;
                            }
                        }
                    }
                    if positions.binary_search(&i).is_ok() {
                        continue;
                    }
                }
                Layout::Lift(indices) if indices.binary_search(&i).is_ok() => {
                    for member in root.children() {
                        record(member, None)?;
                        for nested in hierarchy::walk(member.children()) {
                            record(nested, Some(&member.object.id))?;
                        }
                    }
                    continue;
                }
                Layout::Remove(selected) if selected.contains(root.object.id.as_str()) => continue,
                _ => {}
            }
            if root.source_id().is_some_and(|s| sources.contains_key(s)) {
                protected.insert(&root.object.id);
                record(root, None)?;
            }
            for row in hierarchy::walk(root.children()) {
                if row.source_id().is_some_and(|s| sources.contains_key(s)) {
                    protected.insert(&root.object.id);
                    record(row, Some(&root.object.id))?;
                }
            }
        }
    }
    // Whole-family removal already has an exact review and a reversible
    // release of its embedded mount. Only surviving families need a handoff.
    if matches!(layout, Layout::Remove(_)) {
        plans.retain(|t| t.after.ids().next().is_some());
    }
    for t in &plans {
        if t.mesh.attributes().is_some_and(|a| {
            a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.hidden || f.protected)
        }) {
            return fail("locked", "Keep protected instances in place.");
        }
    }
    Ok(plans)
}

/// The wrapper occupies the first selected slot. Only passing the actual
/// embedded owner changes a definition handle. Other skipped instances
/// keep their links even when their relative order changes.
pub(super) fn reorder<'a>(
    doc: &'a Document,
    root: &str,
    rows: &[Creation],
    positions: &[usize],
    protected: &mut HashSet<&'a str>,
) -> Result<Vec<Transfer>> {
    let mut plans = Vec::new();
    let mut skipped = HashSet::new();
    let mut changed = HashSet::new();
    let mut start = positions[0];
    for &at in positions {
        for item in hierarchy::walk(&rows[start..at]) {
            if item.source_id() == Some(item.object.id.as_str()) {
                skipped.insert(item.object.id.as_str());
            }
        }
        start = at + 1;
        for member in hierarchy::walk(std::slice::from_ref(&rows[at])) {
            let Some(source) = member.source_id().filter(|s| skipped.remove(*s)) else {
                continue;
            };
            let stored = &doc.nested[source];
            let old = match &stored.visible {
                Some(id) => doc.shared[id].clone(),
                None => Embedded {
                    id: source.into(),
                    root: root.into(),
                    original: source.into(),
                },
            };
            let new = Embedded {
                id: member.object.id.clone(),
                ..old.clone()
            };
            let handles = |anchor| Handles {
                visible: stored.visible.clone(),
                embedded: Some(anchor),
            };
            plans.push(Transfer {
                before: handles(old),
                after: handles(new),
                mesh: stored.mesh.clone(),
            });
            changed.insert(source);
        }
    }
    if !changed.is_empty() {
        for row in &doc.objects {
            if hierarchy::walk(row.children())
                .any(|c| c.source_id().is_some_and(|s| changed.contains(s)))
            {
                protected.insert(&row.object.id);
            }
        }
    }
    Ok(plans)
}

/// A reviewed removal can retire a root handle without deleting its
/// shared geometry. No other placement is removed or moved.
pub(in crate::model::document) fn root_transfers(
    doc: &Document,
    selected: &HashSet<&str>,
    reviewed: bool,
) -> Result<Vec<Transfer>> {
    let owners: HashSet<String> = selected
        .iter()
        .filter_map(|id| {
            let row = &doc.objects[*doc.index.get(*id)?];
            (row.container.is_none() && row.source_id() == Some(*id)).then(|| (*id).to_owned())
        })
        .collect();
    if owners.is_empty() {
        return Ok(Vec::new());
    }
    let mut affected = HashSet::new();
    let plans = resolve(doc, &owners, Layout::Remove(selected), &mut affected)?;
    if !plans.is_empty() {
        if !reviewed {
            return fail(
                "definition_conflict",
                "Keep the owner of a shared definition.",
            );
        }
        super::data::check_relocation(doc, &doc.plugin_data, &affected)?;
    }
    Ok(plans)
}

impl Transfer {
    pub(in crate::model::document) fn unplaced(&self) -> bool {
        self.after.ids().next().is_none()
    }

    pub(in crate::model::document) fn curve_successor(&self) -> Option<(&str, &str)> {
        // Either address suffices. The two FM trees resolve the actual
        // writer on each side, including a change in which handle is first.
        self.mesh.has_rims().then(|| {
            (
                self.before
                    .ids()
                    .next()
                    .expect("verified original placement"),
                self.successor(),
            )
        })
    }

    pub(in crate::model::document) fn key(&self) -> &str {
        self.before.ids().next().expect("verified source handle")
    }

    pub(in crate::model::document) fn original(&self) -> &str {
        self.before
            .visible
            .as_deref()
            .expect("verified top-level owner")
    }

    pub(in crate::model::document) fn successor(&self) -> &str {
        self.after
            .ids()
            .next()
            .expect("verified surviving placement")
    }

    pub(in crate::model::document) fn next_visible(&self) -> Option<&str> {
        self.after.visible.as_deref()
    }
}

pub(in crate::model::document) fn apply(doc: &mut Document, plans: &[Transfer], forward: bool) {
    apply_with(doc, plans, forward, |_| None);
}

pub(in crate::model::document) fn apply_with(
    doc: &mut Document,
    plans: &[Transfer],
    forward: bool,
    replacement: impl Fn(&str) -> Option<usize>,
) {
    if plans.is_empty() {
        return;
    }
    let mut map = HashMap::new();
    for t in plans {
        let (old, new) = if forward {
            (&t.before, &t.after)
        } else {
            (&t.after, &t.before)
        };
        for id in old.ids() {
            map.insert(id, (new, &t.mesh));
        }
        if let Some(top) = &old.visible {
            doc.shared.remove(top);
        }
        if let Some(e) = &old.embedded {
            doc.nested.remove(&e.id);
        }
    }
    // A replaced owner can become the first instance of another family.
    // Release all old keys before publishing any of the new ones.
    for t in plans {
        let new = if forward { &t.after } else { &t.before };
        if let Some(e) = &new.embedded {
            doc.nested.insert(
                e.id.clone(),
                Nested {
                    mesh: t.mesh.clone(),
                    visible: new.visible.clone(),
                },
            );
            if let Some(top) = &new.visible {
                doc.shared.insert(top.clone(), e.clone());
            }
        }
    }
    hierarchy::visit_mut(&mut doc.objects, true, &mut |row, root| {
        let target = replacement(&row.object.id).map(|i| {
            let t = &plans[i];
            (if forward { &t.after } else { &t.before }, &t.mesh)
        });
        if let Some((next, mesh)) =
            target.or_else(|| row.source_id().and_then(|id| map.get(id)).copied())
        {
            let owner = if root {
                next.visible.as_ref()
            } else {
                next.embedded.as_ref().map(|e| &e.id)
            }
            .expect("verified occurrence");
            row.object.prototype_id = Some(owner.clone());
            row.mesh = (&row.object.id == owner).then(|| mesh.clone());
        }
        Ok(())
    })
    .expect("infallible handle transfer");
}
