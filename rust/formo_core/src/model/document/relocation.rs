// SPDX-License-Identifier: GPL-3.0-or-later
//! Existing independent parents, with no creation, dissolution or mesh copy.
use super::super::{
    data,
    geometry::{self, Orientation},
    hierarchy::{self, Pose},
    Mesh,
};
use super::{
    fail,
    regroup::{self, families},
    Creation, Document, Object, Result, Slots,
};
use formo_api::{ParentChange, DEFAULT_LAYER, MAX_GROUP_MEMBERS};
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub(in crate::model) struct Relocation {
    pub path: Vec<String>,
    pub destination: Vec<String>,
    pub members: Vec<String>,
    pub updated: Vec<String>,
    pub material_change: bool,
    slots: Slots,
    replacements: Vec<Object>,
    pub(super) transfers: Vec<families::Transfer>,
}

struct Parent<'a> {
    rows: &'a [Creation],
    pose: Pose,
    paint: Option<&'a str>,
}

// A pose rounded once for drawing is insufficient when removing a level:
// two distinct local origins can project to the same large f32 coordinate.
fn compose(parent: Pose, local: Pose) -> Result<Pose> {
    let offset = parent.orientation.apply(local.origin);
    if (0..3).any(|i| !geometry::placement_fits(parent.origin[i], offset[i])) {
        return fail(
            "precision",
            "Keep the original placement near its local origin.",
        );
    }
    parent.child(local)
}

fn parent<'a>(doc: &'a Document, path: &[String]) -> Result<Parent<'a>> {
    let mut rows = doc.objects.as_slice();
    let mut pose = Pose::default();
    let mut paint = None;
    for id in path {
        let c = rows
            .iter()
            .find(|c| c.object.id == *id)
            .ok_or_else(hierarchy::missing)?;
        let o = &c.object;
        if o.hidden
            || o.locked
            || !o.editable
            || doc
                .ctx
                .blocked_layers
                .contains(o.layer.as_deref().unwrap_or(DEFAULT_LAYER))
        {
            return fail("locked", "Keep hidden or locked groups in place.");
        }
        if c.mesh.is_some()
            || c.source_id().is_some()
            || c.children().is_empty()
            || o.instance_scale.is_some()
            || c.container
                .as_ref()
                .is_some_and(|b| b.text.is_some() || b.terrain.is_some())
        {
            return fail("placement", "Choose an independent container.");
        }
        pose = compose(pose, c.pose())?;
        paint = o.material.as_deref().or(paint);
        rows = c.children();
    }
    Ok(Parent { rows, pose, paint })
}

fn replacement(c: &Creation, world: Pose, from: &Parent<'_>, to: &Parent<'_>) -> Result<Object> {
    let mut object = c.object.clone();
    let inverse = Orientation::from_rows(to.pose.orientation.rows().transposed());
    let delta = std::array::from_fn(|i| world.origin[i] - to.pose.origin[i]);
    let local =
        geometry::precise_point(inverse.apply(delta), "Cannot preserve the local placement.")?;
    let orientation = inverse.after(world.orientation);
    object.translation = Some(local);
    orientation.write(&mut object);
    let stored = compose(
        to.pose,
        Pose {
            origin: local,
            orientation: Orientation::from(&object),
            exact_origin: None,
        },
    )?;
    // Identical accumulated inputs to every descendant, including the
    // unrounded origin used when validating oblique ancestor chains.
    if world.origin != stored.origin
        || world.orientation.linear() != stored.orientation.linear()
        || world.exact_origin.unwrap_or(world.origin)
            != stored.exact_origin.unwrap_or(stored.origin)
        || (0..3).any(|i| !geometry::placement_fits(to.pose.origin[i], delta[i]))
    {
        return fail(
            "precision",
            "Changing parent would shift the stored world placement.",
        );
    }
    if object.material.is_none() && from.paint != to.paint {
        let Some(material) = from.paint else {
            return fail(
                "material",
                "Moving into this painted group would change the inherited finish.",
            );
        };
        object.material = Some(material.to_owned());
    }
    Ok(object)
}

impl Relocation {
    pub(super) fn plan(
        doc: &Document,
        path: Vec<String>,
        ids: Vec<String>,
        destination: Vec<String>,
        mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<Self> {
        if ids.is_empty()
            || ids.len() > MAX_GROUP_MEMBERS
            || path.len() > hierarchy::MAX_DEPTH
            || destination.len() > hierarchy::MAX_DEPTH
        {
            return fail("limit", "Move 1 to 255 siblings within the nesting limit.");
        }
        if path == destination {
            return fail("placement", "Choose a different parent.");
        }
        let selected: HashSet<_> = ids.iter().map(String::as_str).collect();
        if selected.len() != ids.len() {
            return fail("duplicate_target", "Supply each ID once.");
        }
        if destination.iter().any(|s| selected.contains(s.as_str())) {
            return fail("cycle", "A group cannot contain itself.");
        }
        // Some imported files reuse child IDs. Only relocate unambiguous rows.
        let required: HashSet<_> = path
            .iter()
            .chain(&destination)
            .chain(&ids)
            .map(String::as_str)
            .collect();
        let mut seen = HashSet::new();
        for row in hierarchy::walk(&doc.objects) {
            let id = row.object.id.as_str();
            if required.contains(id) && !seen.insert(id) {
                return Err(hierarchy::ambiguous());
            }
        }
        let from = parent(doc, &path)?;
        let to = parent(doc, &destination)?;
        let mut moving = Vec::new();
        let mut slots = Slots::default();
        for (i, row) in from.rows.iter().enumerate() {
            if selected.contains(row.object.id.as_str()) {
                slots.0.push(i);
                moving.push(row);
            }
        }
        if moving.len() != ids.len() {
            return Err(hierarchy::missing());
        }
        if !path.is_empty() && moving.len() == from.rows.len() {
            return fail(
                "empty_group",
                "Keep at least one member in the original group.",
            );
        }
        let mut protected = HashSet::new();
        if let Some(id) = path.first() {
            protected.insert(id.as_str());
        } else {
            protected.extend(selected.iter().copied());
        }
        if let Some(id) = destination.first() {
            protected.insert(id.as_str());
        }
        let mut linked = HashSet::new();
        let mut replacements = Vec::new();
        let budget = std::cell::Cell::new(65_536);
        let mut material_change = false;
        for &c in &moving {
            let world = compose(from.pose, c.pose())?;
            let new = replacement(c, world, &from, &to)?;
            material_change |= c.object.material != new.material;
            replacements.push(new);
            if let Some(source) = c
                .source_id()
                .filter(|_| path.is_empty() && c.container.is_none())
            {
                let owner = &doc.objects[*doc.index.get(source).ok_or_else(hierarchy::missing)?];
                let mesh = owner.mesh.as_ref().ok_or_else(hierarchy::missing)?;
                if owner.source_id() != Some(source) || !doc.editable_leaf(&c.object, mesh) {
                    return fail("locked", "Keep protected component placements in place.");
                }
                linked.insert(source.to_owned());
                world.placed(mesh.extent())?;
                if mesh.radial().is_some() {
                    mesh.verify_radial(world.origin, world.orientation)?;
                }
                check(&c.object, mesh)?;
            } else {
                regroup::measure_branch(
                    doc,
                    c,
                    world,
                    destination.len(),
                    &budget,
                    regroup::BranchFamilies::CheckNow(&mut linked),
                    |o, m| {
                        if m.attributes().is_some_and(|a| {
                            a.faces.iter().any(|f| f.protected || f.hidden)
                                || a.edges.iter().any(|e| e.protected)
                        }) {
                            return fail("locked", "Keep protected geometry in place.");
                        }
                        check(o, m)
                    },
                )?;
            }
        }
        let transfers = families::relocate(
            doc,
            &linked,
            &moving,
            destination.last().map(String::as_str),
            &mut protected,
        )?;
        data::check_relocation(doc, &doc.plugin_data, &protected)?;
        let members: Vec<_> = moving.iter().map(|c| c.object.id.clone()).collect();
        let mut updated: Vec<_> = doc
            .objects
            .iter()
            .filter(|c| protected.contains(c.object.id.as_str()))
            .map(|c| c.object.id.clone())
            .collect();
        if destination.is_empty() {
            updated.extend_from_slice(&members);
        }
        Ok(Self {
            path,
            destination,
            members,
            updated,
            slots,
            replacements,
            transfers,
            material_change,
        })
    }

    pub fn parent_change(&self) -> ParentChange {
        let shared = self
            .path
            .iter()
            .zip(&self.destination)
            .take_while(|(a, b)| a == b)
            .count();
        ParentChange {
            path: self.path[..shared].to_vec(),
            before: self.path.last().cloned(),
            after: self.destination.last().cloned(),
            members: self.members.clone(),
            joined: Vec::new(),
            extracted: Vec::new(),
        }
    }

    pub(in crate::model) fn affected_definitions(&self) -> impl Iterator<Item = &str> {
        self.transfers.iter().flat_map(families::Transfer::visible)
    }
    pub(super) fn curve_successors(&self) -> impl Iterator<Item = (&str, &str)> {
        self.transfers.iter().filter_map(|t| t.curve_successor())
    }

    pub(super) fn apply(&mut self, doc: &mut Document, forward: bool) {
        fn edit<T>(
            doc: &mut Document,
            path: &[String],
            f: impl FnOnce(&mut Vec<Creation>) -> T,
        ) -> T {
            if path.is_empty() {
                return f(&mut doc.objects);
            }
            let mut rows = &mut doc.objects;
            for id in path {
                let c = rows
                    .iter_mut()
                    .find(|r| r.object.id == *id)
                    .expect("verified parent");
                rows = &mut c.container.as_mut().expect("verified group").children;
                if Some(id) == path.last() {
                    let result = f(rows);
                    c.object.child_count = rows.len();
                    return result;
                }
            }
            unreachable!()
        }
        let (from, to) = if forward {
            (&self.path, &self.destination)
        } else {
            (&self.destination, &self.path)
        };
        let mut moved = edit(doc, from, |rows| {
            if forward {
                self.slots.take_rows(rows)
            } else {
                rows.split_off(rows.len() - self.members.len())
            }
        });
        for (c, object) in moved.iter_mut().zip(&mut self.replacements) {
            // Handle transfer needs the current prototype key, including on redo.
            let o = &mut c.object;
            std::mem::swap(&mut o.translation, &mut object.translation);
            std::mem::swap(&mut o.rotation_z, &mut object.rotation_z);
            std::mem::swap(&mut o.frame, &mut object.frame);
            std::mem::swap(&mut o.mirrored, &mut object.mirrored);
            std::mem::swap(&mut o.material, &mut object.material);
            if from.is_empty() {
                doc.index.remove(&c.object.id);
            }
        }
        edit(doc, to, |rows| {
            if forward {
                rows.append(&mut moved)
            } else {
                self.slots.restore_rows(rows, &mut moved)
            }
        });
        if self.path.is_empty() {
            self.slots.reindex(doc);
        } else if to.is_empty() {
            for (i, row) in doc
                .objects
                .iter()
                .enumerate()
                .skip(doc.objects.len() - self.members.len())
            {
                doc.index.insert(row.object.id.clone(), i);
            }
        }
        families::apply(doc, &self.transfers, forward);
    }
}
