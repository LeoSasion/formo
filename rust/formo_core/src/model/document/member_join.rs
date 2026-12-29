// SPDX-License-Identifier: GPL-3.0-or-later
//! Join newly exposed leaf boundaries in their immediate parent frame.
//! Keep the original slots so an inverse edit restores identities and order.
use super::{fail, Creation, Document, Patch, Result, Slots};
use crate::model::{
    attributes,
    geometry::{placed, Point},
    topology,
};
use formo_api::{Failure, Outcome};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum JoinKind<'a> {
    Draw {
        bound: Option<&'a str>,
        stroke: bool,
    },
    Dissolve,
    Paste,
    Copy,
    Edit,
}
use std::collections::{BTreeMap, HashSet};

// Scoped copies extend an existing mesh. Clipboard placements start as
// separate siblings. Keep their subsequent joins in application order.
#[derive(Debug)]
pub(super) struct CopyJoin {
    pub owner: String,
    pub source: String,
    pub rows: topology::join::Incoming,
    pub change: formo_api::TopologyChange,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Weld {
    pub copy_joins: Vec<std::sync::Arc<CopyJoin>>,
    pub pairs: Vec<[String; 2]>,
    slots: Slots,
    displaced: Vec<Creation>,
    replacements: BTreeMap<usize, Creation>,
}

impl Weld {
    // After publication replacements contain the old rows. A straight
    // member that just gained its first arc had no prior curve ordinal.
    pub(super) fn previously_straight(&self) -> impl Iterator<Item = &String> {
        self.replacements
            .values()
            .filter(|c| c.mesh.as_ref().is_some_and(|m| !m.has_rims()))
            .map(|c| &c.object.id)
    }

    pub fn apply(&mut self, rows: &mut Vec<Creation>, forward: bool) {
        if self.slots.0.is_empty() {
            return;
        }
        if !forward {
            self.slots.restore_rows(rows, &mut self.displaced);
        }
        for (&i, row) in &mut self.replacements {
            std::mem::swap(&mut rows[i], row);
        }
        if forward {
            self.displaced = self.slots.take_rows(rows);
        }
    }
}

#[derive(Clone, Debug)]
struct Component {
    source: String,
    // Only an in-place promotion exchanges the original name during history.
    promoted_name: Option<String>,
}

#[derive(Clone, Debug)]
pub(in crate::model) struct MemberEdit {
    pub(in crate::model) path: Vec<String>,
    component: Option<Box<Component>>,
    pub(super) ids: Vec<String>,
    pub(in crate::model) removed: Vec<String>,
    // Only a reviewed workbench operation may append whole child rows.
    pub(in crate::model) reviewed_children: usize,
    pub(super) transfers: super::removal::InstanceTransfers,
    pub(in crate::model) affected_definitions: Vec<String>,
    pub(in crate::model) poses: BTreeMap<String, crate::model::hierarchy::Pose>,
    pub(super) rows: Vec<Creation>,
    pub(super) weld: Weld,
}

impl MemberEdit {
    pub(in crate::model) fn new(path: Vec<String>, rows: Vec<Creation>) -> Self {
        Self {
            path,
            component: None,
            removed: Vec::new(),
            reviewed_children: 0,
            transfers: Default::default(),
            affected_definitions: Vec::new(),
            poses: BTreeMap::new(),
            ids: rows.iter().map(|row| row.object.id.clone()).collect(),
            rows,
            weld: Weld::default(),
        }
    }

    pub(in crate::model) fn removal(path: Vec<String>) -> Self {
        Self::new(path, Vec::new())
    }

    pub(in crate::model) fn component(
        path: Vec<String>,
        source: String,
        object: &formo_api::Object,
        mesh: Option<crate::model::Mesh>,
    ) -> Self {
        let promoted_name = mesh.is_none().then(|| object.name.clone());
        let rows = mesh
            .into_iter()
            .map(|mesh| Creation {
                object: object.clone(),
                mesh: Some(mesh),
                container: None,
            })
            .collect();
        let mut plan = Self::new(path, rows);
        plan.component = Some(Box::new(Component {
            source,
            promoted_name,
        }));
        plan
    }

    pub(in crate::model) fn component_id(&self) -> Option<&String> {
        let component = self.component.as_ref()?;
        Some(self.ids.first().unwrap_or(&component.source))
    }

    pub(super) fn check_component(&self, doc: &Document) -> Result<()> {
        let Some(component) = &self.component else {
            return Ok(());
        };
        let (rows, family) = doc.visibility_scope(&self.path)?;
        let row = rows
            .iter()
            .find(|row| row.object.id == component.source)
            .ok_or_else(crate::model::hierarchy::missing)?;
        if family
            || row.source_id().is_some()
            || doc.nested.contains_key(&component.source)
            || !row
                .mesh
                .as_ref()
                .is_some_and(|mesh| doc.loose(&row.object, mesh))
            || row.object.drawing_axes.is_some()
            || row.object.scale_factors.is_some()
            || row.object.instance_scale.is_some()
        {
            return fail("placement", "Select an independent editable leaf.");
        }
        crate::model::data::check_relocation(
            doc,
            &doc.plugin_data,
            &HashSet::from([self.path[0].as_str()]),
        )
    }

    // Resolve reviewed whole children and complete meshes against the same revision.
    pub(super) fn prepare_removal(&mut self, doc: &Document) -> Result<()> {
        if self.removed.is_empty() {
            return Ok(());
        }
        let selected: HashSet<_> = self.removed.iter().collect();
        let closed: HashSet<_> = self
            .removed
            .iter()
            .rev()
            .take(self.reviewed_children)
            .collect();
        let mut parent = &doc.objects[doc.index[&self.path[0]]];
        for child in &self.path[1..] {
            parent = parent
                .children()
                .iter()
                .find(|c| c.object.id == *child)
                .ok_or_else(crate::model::hierarchy::missing)?;
        }
        let rows = parent.children();
        for (i, row) in rows.iter().enumerate() {
            if !selected.contains(&row.object.id) {
                continue;
            }
            let allowed = if closed.contains(&row.object.id) {
                match row.source_id() {
                    Some(source) => {
                        row.container.is_none() && row.mesh.is_some() == (source == row.object.id)
                    }
                    None => row.container.is_some(),
                }
            } else {
                row.source_id().is_none()
                    && row.mesh.as_ref().is_some_and(|m| doc.loose(&row.object, m))
            };
            if !allowed {
                return fail("placement", "Keep protected or shared members in place.");
            }
            self.weld.slots.0.push(i);
        }
        if self.weld.slots.0.len() != self.removed.len() {
            return Err(crate::model::hierarchy::missing());
        }
        if self.removed.len() == rows.len() {
            return fail(
                "empty_group",
                "Exit the group and confirm removal of the group itself.",
            );
        }
        if doc
            .dimensions
            .iter()
            .flat_map(|d| d.path_ids())
            .any(|id| selected.contains(id))
        {
            return fail("object_in_use", "A dimension refers to a selected member.");
        }
        crate::model::data::check_relocation(
            doc,
            &doc.plugin_data,
            &HashSet::from([self.path[0].as_str()]),
        )
    }

    pub(in crate::model) fn changes(&self) -> formo_api::MemberChange {
        let mut changes = formo_api::MemberChange {
            path: self.path.clone(),
            removed: self.removed.clone(),
            updated: self.poses.keys().cloned().collect(),
            ..Default::default()
        };
        if let Some(component) = &self.component {
            changes.updated.push(component.source.clone());
        }
        changes.created.extend(
            self.ids
                .iter()
                .filter(|id| !self.weld.pairs.iter().any(|[old, _]| old == *id))
                .cloned(),
        );
        for [old, owner] in &self.weld.pairs {
            if !self.ids.contains(old) {
                changes.removed.push(old.clone());
            }
            if !self.ids.contains(owner) && !changes.updated.contains(owner) {
                changes.updated.push(owner.clone());
            }
        }
        changes
    }

    pub(super) fn apply(&mut self, doc: &mut Document, forward: bool) {
        if forward {
            self.transfers.detach(doc);
        }
        let parent = doc.member_parent_mut(&self.path);
        let rows = &mut parent
            .container
            .as_mut()
            .expect("verified open group")
            .children;
        if let Some(Component {
            source,
            promoted_name: Some(name),
        }) = self.component.as_deref_mut()
        {
            // The member stays in its original slot and frame. It keeps its
            // own mesh, including any legacy curve IDs, in both directions.
            let row = rows
                .iter_mut()
                .find(|r| r.object.id == *source)
                .expect("verified leaf");
            std::mem::swap(&mut row.object.name, name);
            row.object.prototype_id = forward.then(|| source.clone());
            if forward {
                let mesh = row.mesh.clone().expect("verified independent mesh");
                doc.nested.insert(
                    source.clone(),
                    crate::model::hierarchy::Nested {
                        mesh,
                        visible: None,
                    },
                );
            } else {
                doc.nested.remove(source);
            }
            return;
        }
        if forward {
            rows.append(&mut self.rows);
            self.weld.apply(rows, true);
        } else {
            self.weld.apply(rows, false);
            if !self.ids.is_empty() {
                self.rows = rows.split_off(rows.len() - self.ids.len());
            }
        }
        if !self.poses.is_empty() {
            // The weld only affects loose siblings. Closed children retain
            // their original identity on both sides of this transaction.
            for row in rows.iter_mut() {
                if let Some(pose) = self.poses.get_mut(&row.object.id) {
                    let old = row.pose();
                    row.object.translation = Some(pose.origin);
                    pose.orientation.write(&mut row.object);
                    *pose = old;
                }
            }
        }
        parent.object.child_count = rows.len();
        if !forward {
            self.transfers.restore(doc);
        }
    }
}

fn bounds(item: &Creation) -> Result<[Point; 2]> {
    let mesh = item
        .mesh
        .as_ref()
        .ok_or_else(|| Failure::new("placement", "Expected an independent leaf."))?;
    Ok(placed(mesh.extent(), item.pose().origin, item.pose().orientation)?.bounds)
}

impl Document {
    pub(super) fn join_edited_members(
        &mut self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
        copying: bool,
    ) -> Result<bool> {
        if copying && patch.member_contacts.is_empty() {
            return Ok(true);
        }
        let paths = &patch.member_paths;
        let first = paths
            .values()
            .next()
            .ok_or_else(crate::model::hierarchy::missing)?;
        let path = first[..first.len() - 1].to_vec();
        if paths.len() != patch.geometry.len() || paths.values().any(|p| p[..p.len() - 1] != path) {
            return fail("member_contact", "Edit within one open group at a time.");
        }
        let ids = paths.keys().cloned().collect::<Vec<_>>();
        self.publish_geometry(patch, true);
        let kind = if copying {
            JoinKind::Copy
        } else {
            JoinKind::Edit
        };
        let weld = self.join_members(&path, &ids, patch, kind, results);
        self.publish_geometry(patch, false);
        let weld = weld?;
        if weld.pairs.is_empty() {
            return Ok(false);
        }
        for [old, owner] in &weld.pairs {
            if copying
                && patch.member_paths.contains_key(old)
                && !patch.member_paths.contains_key(owner)
            {
                // Only this verified pair was reversed to keep a stationary arc.
                patch.member_contacts.remove(&(old.clone(), owner.clone()));
            } else {
                patch.member_contacts.remove(&(owner.clone(), old.clone()));
            }
        }
        patch.member_edit = Some(Box::new(MemberEdit {
            path,
            component: None,
            removed: Vec::new(),
            reviewed_children: 0,
            transfers: Default::default(),
            affected_definitions: Vec::new(),
            poses: BTreeMap::new(),
            ids: Vec::new(),
            rows: Vec::new(),
            weld,
        }));
        Ok(true)
    }

    pub(super) fn join_members(
        &self,
        path: &[String],
        moved: &[String],
        patch: &mut Patch,
        kind: JoinKind<'_>,
        results: &mut Vec<Outcome>,
    ) -> Result<Weld> {
        let mut parent = &self.objects[self.index[&path[0]]];
        let mut world = parent.pose();
        for id in &path[1..] {
            parent = parent
                .children()
                .iter()
                .find(|c| c.object.id == *id)
                .ok_or_else(crate::model::hierarchy::missing)?;
            world = world.child(parent.pose())?;
        }
        let rows = parent.children();
        let drawing = matches!(kind, JoinKind::Draw { .. } | JoinKind::Paste);
        let bound = match kind {
            JoinKind::Draw {
                bound: Some(id), ..
            } => Some(
                rows.iter()
                    .position(|c| c.object.id == id)
                    .ok_or_else(crate::model::hierarchy::missing)?,
            ),
            _ => None,
        };
        let moving: HashSet<_> = moved.iter().collect();
        let anchored: HashSet<_> = self.dimensions.iter().flat_map(|d| d.path_ids()).collect();
        let mut work = 4_194_304usize;
        let mut topology_left = 131_072usize;
        let mut bytes = attributes::BUDGET;
        let mut touched = BTreeMap::<usize, Creation>::new();
        let mut absorbed = BTreeMap::<usize, usize>::new();
        let mut copy_joins = Vec::new();
        let mut lifted = (kind == JoinKind::Dissolve).then(|| super::array::LiftedRows::new(moved));
        let eligible = |row: &Creation| {
            row.mesh
                .as_ref()
                .is_some_and(|m| self.loose(&row.object, m))
        };
        let limit = || Failure::new("limit", "Too many neighboring group members.");
        for (i, row) in rows.iter().enumerate() {
            if !moving.contains(&row.object.id) || !eligible(row) {
                continue;
            }
            let [min, max] = bounds(row)?;
            let mut survivor = absorbed.get(&i).copied().unwrap_or(i);
            let plain = row.mesh.as_ref().is_some_and(|m| !m.has_rims());
            for j in super::loose::contact_order(rows, bound, drawing || plain) {
                if bound.is_some() && bound != Some(j) && survivor == i {
                    break;
                }
                let peer = &rows[j];
                work = work.checked_sub(1).ok_or_else(limit)?;
                if j == survivor
                    || absorbed.contains_key(&j)
                    || row.object.layer != peer.object.layer
                    || !eligible(peer)
                {
                    continue;
                }
                if kind == JoinKind::Copy
                    && (!patch
                        .member_contacts
                        .contains(&(row.object.id.clone(), peer.object.id.clone()))
                        || moving.contains(&peer.object.id))
                {
                    continue;
                }
                // The candidate must contact a newly exposed member. A
                // previous join cannot draw in unrelated, distant neighbors.
                let [low, high] = bounds(peer)?;
                if (0..3).any(|k| min[k] > high[k] + 0.00005 || max[k] < low[k] - 0.00005) {
                    continue;
                }
                // A lifted patch can share its entire curve with a face that
                // stayed in the parent. Preserve the stationary occurrence.
                let restore_arc = kind == JoinKind::Dissolve
                    && survivor == i
                    && !moving.contains(&peer.object.id)
                    && row
                        .mesh
                        .as_ref()
                        .zip(peer.mesh.as_ref())
                        .is_some_and(|(a, b)| topology::join::restore_boundary(a, b));
                let stationary_arc = plain
                    && survivor == i
                    && !moving.contains(&peer.object.id)
                    && peer.mesh.as_ref().is_some_and(|m| m.authored_curve());
                let (dst, src) = if stationary_arc
                    || kind != JoinKind::Copy
                        && (restore_arc
                            || anchored.contains(&peer.object.id)
                            || drawing && survivor == i)
                {
                    (j, survivor)
                } else {
                    (survivor, j)
                };
                let keep = touched.get(&dst).unwrap_or(&rows[dst]);
                let take = touched.get(&src).unwrap_or(&rows[src]);
                let dst_mesh = (&keep.object, keep.mesh.as_ref().unwrap());
                let src_mesh = (&take.object, take.mesh.as_ref().unwrap());
                let plan = if drawing && survivor == i && src == i {
                    if matches!(kind, JoinKind::Draw { stroke: true, .. })
                        && (src_mesh.1.has_rims() || dst_mesh.1.has_rims())
                    {
                        topology::join::draw_wire(dst_mesh, src_mesh, &mut work, bound.is_some())?
                    } else {
                        topology::join::new_leaf(dst_mesh, src_mesh, &mut work)?
                    }
                } else if restore_arc {
                    topology::join::reunite(dst_mesh, src_mesh, &mut work)?
                } else {
                    topology::join::plan(dst_mesh, src_mesh, &mut work, kind == JoinKind::Dissolve)?
                };
                let Some(mut plan) = plan else {
                    continue;
                };
                if kind == JoinKind::Dissolve
                    && self.scenes.views.iter().any(|view| {
                        view.hidden(&keep.object) != view.hidden(&take.object)
                    })
                {
                    return fail(
                        "protected",
                        "A saved scene shows only one side of this shared edge.",
                    );
                }
                if let Some(rim) = &plan.equator {
                    crate::model::dimensions::bind_equator(
                        &self.dimensions,
                        path,
                        &take.object.id,
                        &keep.object.id,
                        rim,
                        &mut patch.transfers,
                    )?;
                } else if anchored.contains(&take.object.id) {
                    return fail(
                        "object_in_use",
                        "A dimension refers to a member that would be absorbed.",
                    );
                }
                if !restore_arc
                    && !(drawing && survivor == i && src == i)
                    && src_mesh.1.has_rims()
                    && dst_mesh.1.has_rims()
                {
                    patch.curve_transfers.push(super::curve_ids::Transfer {
                        source: take.object.id.clone(),
                        owner: keep.object.id.clone(),
                        offset: dst_mesh.1.curve_count(),
                        count: src_mesh.1.curve_count(),
                    });
                }
                let mut item = keep.clone();
                if plan.per_face_paint {
                    item.object.material = None;
                }
                let mut route = path.to_vec();
                route.push(item.object.id.clone());
                let pose = world.child(item.pose())?;
                let mut object = item.object.clone();
                object.translation = Some(pose.origin);
                pose.orientation.write(&mut object);
                let mesh = item.mesh.as_mut().unwrap();
                let incoming = if matches!(kind, JoinKind::Copy | JoinKind::Paste | JoinKind::Dissolve) {
                    plan.incoming.take()
                } else {
                    None
                };
                let (handle, change, topics) = topology::apply(
                    mesh,
                    (&self.ctx.namespace, &object, Some(route)),
                    None,
                    None,
                    topology::Mutation::Join(plan),
                    1.,
                    (&mut topology_left, &mut bytes),
                )?;
                pose.placed(mesh.extent())?;
                if kind == JoinKind::Dissolve {
                    if lifted.as_mut().is_some_and(|rows| {
                        rows.join(&item.object.id, &take.object.id, &change, incoming.as_ref()).is_none()
                    }) {
                        lifted = None;
                    }
                } else if let Some(rows) = incoming {
                    copy_joins.push(std::sync::Arc::new(CopyJoin {
                        owner: item.object.id.clone(),
                        source: take.object.id.clone(),
                        rows,
                        change: change.clone(),
                    }));
                }
                if anchored.contains(&item.object.id) {
                    topology::transfer_vertices(
                        patch.vertex_maps.entry(item.object.id.clone()).or_default(),
                        &change,
                    )?;
                }
                if kind != JoinKind::Dissolve {
                    if drawing {
                        results.clear();
                    } else {
                        results.retain(|r|!matches!(r,Outcome::TopologyChanged{object,..} if object.id==item.object.id || object.id==take.object.id));
                    }
                    results.push(Outcome::TopologyChanged {
                        object,
                        handle,
                        change: Box::new(change),
                    });
                }
                patch.attribute_topics.include(topics);
                touched.remove(&src);
                touched.insert(dst, item);
                for previous in absorbed.values_mut() {
                    if *previous == src {
                        *previous = dst;
                    }
                }
                absorbed.insert(src, dst);
                survivor = dst;
            }
        }
        if bound.is_some() && absorbed.is_empty() {
            return fail(
                "conflict",
                "The stroke no longer touches its original owner.",
            );
        }
        if drawing && absorbed.len() > 1
            || matches!(kind, JoinKind::Copy | JoinKind::Edit) && !absorbed.is_empty()
        {
            crate::model::data::check_relocation(
                self,
                &self.plugin_data,
                &HashSet::from([path[0].as_str()]),
            )?;
        }
        if let Some(rows) = lifted {
            rows.remember(patch);
        }
        Ok(Weld {
            copy_joins,
            pairs: absorbed
                .iter()
                .map(|(&src, &dst)| [rows[src].object.id.clone(), rows[dst].object.id.clone()])
                .collect(),
            slots: Slots(absorbed.into_keys().collect()),
            replacements: touched,
            displaced: Vec::new(),
        })
    }
}
