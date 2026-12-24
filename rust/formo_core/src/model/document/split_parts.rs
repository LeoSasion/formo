// SPDX-License-Identifier: GPL-3.0-or-later
//! Exchange one independent mesh for its physical pieces in the same local frame.
use super::{fail, Creation, Document, Patch, Result};
use crate::model::{
    batch::Batch,
    data,
    hierarchy::{self, Container},
    topology, Access, GestureMode, RequestControl,
};
use formo_api::{
    Action, EventEntry, EventOrigin, EventSource, MemberChange, Outcome, Reply, Request,
};

use std::collections::{BTreeMap, BTreeSet};

impl Document {
    /// A whole-object gesture. Preserve the placement and invalidate the
    /// old mesh handles. No nested item is ever looked up by an unscoped id.
    pub fn split_parts(&mut self, base: &str, id: &str, chinese: bool) -> Reply {
        self.split_parts_reviewed(Access::OWNER, base, id, chinese, &[])
    }

    /// Preview the exact original members that would cease to exist.
    pub fn split_parts_review(&self, base: &str, id: &str, chinese: bool) -> Result<Vec<String>> {
        if self.status().revision != base {
            return fail("conflict", "Select the group again.");
        }
        let mut patch = Patch::default();
        self.plan_pieces(id, chinese, &mut patch, &RequestControl::default())?;
        Ok(patch.group_change.ok_or_else(hierarchy::missing)?.removed)
    }

    /// The host binds a separate grant to the reviewed parent, revision and member list.
    pub fn split_parts_reviewed(
        &mut self,
        access: Access,
        base: &str,
        id: &str,
        chinese: bool,
        reviewed: &[String],
    ) -> Reply {
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        let control = RequestControl::default();
        crate::model::dispatch_with(
            self,
            access,
            request,
            EventOrigin::Model,
            &control,
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::SplitParts,
            |doc, patch, results| {
                let root = doc.plan_pieces(id, chinese, patch, &control)?;
                let delta = patch.group_change.as_ref().ok_or_else(hierarchy::missing)?;
                if delta.removed != reviewed || (!reviewed.is_empty() && !access.remove) {
                    return fail(
                        "permission",
                        "Confirm the exact original members to replace.",
                    );
                }
                results.push(Outcome::Object {
                    object: root.object.clone(),
                });
                patch.piece_swap = Some(Box::new(root));
                Ok(true)
            },
        )
        .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }

    fn plan_pieces(
        &self,
        id: &str,
        chinese: bool,
        patch: &mut Patch,
        control: &RequestControl,
    ) -> Result<Creation> {
        let source = &self.objects[*self.index.get(id).ok_or_else(hierarchy::missing)?];
        if self.ctx.editing_group
            || self.workbench.is_some()
            || source.source_id().is_some()
            || self.shared.contains_key(id)
        {
            return fail(
                "scope",
                "Select an independent mesh or a group of independent meshes.",
            );
        }
        let grouped = source.container.is_some();
        let rows = if grouped {
            self.visibility_scope(&[id.to_owned()])?.0
        } else {
            std::slice::from_ref(source)
        };
        if self
            .dimensions
            .iter()
            .flat_map(|d| d.path_ids())
            .any(|key| key == id)
        {
            return fail(
                "dimension_in_use",
                "A dimension is attached to this selection.",
            );
        }
        data::check_relocation(self, &self.plugin_data, &[id].into())?;
        let mut batch = Batch::new(self, formo_api::Unit::M, false, control);
        let mut change = MemberChange {
            path: vec![id.into()],
            ..Default::default()
        };
        let mut pieces = Vec::new();
        let mut seams = Seams::default();
        for row in rows {
            control.check()?;
            let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
            if row.container.is_some()
                || !self.loose(&row.object, mesh)
                || mesh.attributes().is_some_and(|a| {
                    a.edges.iter().any(|e| e.protected)
                        || a.faces.iter().any(|f| f.hidden || f.protected)
                })
            {
                return fail(
                    "locked",
                    "Check protected geometry, hidden faces and locked layers.",
                );
            }
            let graph = batch.piece_graph(mesh)?;
            let parts = topology::pieces::identify(&graph)?;
            if parts.is_empty() {
                return fail("empty", "Keep isolated points in their original mesh.");
            }
            if pieces.len() + parts.len() > formo_api::MAX_GROUP_MEMBERS {
                return fail("limit", "Too many parts in one group.");
            }
            if parts.len() == 1 {
                if grouped {
                    seams.add(pieces.len(), row, &graph)?;
                    pieces.push(row.clone());
                }
                continue;
            }
            let key = &row.object.id;
            if grouped {
                change.removed.push(key.clone());
            }
            let mut runs = Vec::new();
            for (i, selection) in parts.into_iter().enumerate() {
                control.check()?;
                let (piece, slots) = batch.extract_piece(mesh, &graph, &selection)?;
                let mut object = row.object.clone();
                object.id = fresh();
                if grouped {
                    source.pose().child(row.pose())?.placed(piece.extent())?;
                    if i > 0 && !generic(&object.name) {
                        object.name =
                            crate::model::batch::name(format!("{} {}", object.name, i + 1))?;
                    }
                } else {
                    source.pose().placed(piece.extent())?;
                    object.name.clear();
                    object.translation = Some([0.; 3]);
                    object.rotation_z = 0;
                    object.mirrored = false;
                    object.frame = None;
                    object.drawing_axes = None;
                    object.scale_factors = None;
                    object.instance_scale = None;
                    object.material = None;
                    object.layer = None;
                }
                if !slots.is_empty() {
                    runs.extend_from_slice(&slots);
                    patch
                        .curve_groups
                        .push((key.clone(), object.id.clone(), slots));
                }
                change.created.push(object.id.clone());
                pieces.push(Creation {
                    object,
                    mesh: Some(piece),
                    container: None,
                });
            }
            if mesh.has_rims() {
                runs.sort_unstable();
                if !runs.into_iter().eq(1..=mesh.curve_count()) {
                    return fail("curve", "Keep each original curve in a single part.");
                }
                patch.curve_retained.insert(key.clone(), vec![]);
            }
        }
        let mut skip = BTreeSet::new();
        let textured_parent = source
            .object
            .material
            .as_deref()
            .is_some_and(|name| self.textures().get(name).is_some());
        for indices in seams.complete(pieces.len()) {
            control.check()?;
            let skins = indices.iter().map(|&i| &pieces[i]).collect::<Vec<_>>();
            let joined = join(&mut batch, source, &skins, textured_parent)?;
            change
                .removed
                .extend(skins.iter().map(|x| x.object.id.clone()));
            change.created.push(joined.object.id.clone());
            pieces[indices[0]] = joined;
            skip.extend(indices.into_iter().skip(1));
        }
        if change.created.is_empty() {
            return fail("one_piece", "There are no separate pieces to split.");
        }
        if change.removed.len() > formo_api::MAX_REMOVALS {
            return fail("limit", "Review fewer original members.");
        }
        if grouped {
            let retired = change.removed.iter().collect::<BTreeSet<_>>();
            if rows
                .iter()
                .filter(|r| retired.contains(&r.object.id))
                .any(|r| self.scenes.views.iter().any(|v| v.hidden(&r.object)))
            {
                return fail(
                    "protected",
                    "A saved scene controls one of the original parts.",
                );
            }
        }
        let created = change.created.iter().collect::<BTreeSet<_>>();
        let mut children = Vec::new();
        for (i, mut piece) in pieces.into_iter().enumerate() {
            if skip.contains(&i) {
                continue;
            }
            if generic(&piece.object.name) {
                let n = children.len() + 1;
                let label = if chinese {
                    format!("零件 {n}")
                } else {
                    format!("Piece {n}")
                };
                if label != piece.object.name && !created.contains(&piece.object.id) {
                    change.updated.push(piece.object.id.clone());
                }
                piece.object.name = label;
            }
            children.push(piece);
        }
        patch.attribute_topics = batch.finish().0.attribute_topics;
        patch.attribute_topics.materials |= rows.iter().any(|r| r.object.material.is_some());
        patch.attribute_topics.layers |= rows.iter().any(|r| r.object.layer.is_some());
        patch.group_change = Some(change);
        let mut object = source.object.clone();
        object.child_count = children.len();
        Ok(Creation {
            object,
            mesh: None,
            container: Some(Box::new(Container {
                children,
                source: None,
                text: None,
                terrain: None,
            })),
        })
    }
}

fn fresh() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn generic(label: &str) -> bool {
    let s = label.trim();
    s.is_empty()
        || s.rsplit_once(' ').is_some_and(|(prefix, n)| {
            matches!(
                prefix.to_ascii_lowercase().as_str(),
                "part" | "piece" | "parte" | "pieza" | "零件"
            ) && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
        })
}

// Exact positions only. A near miss or a corner touch is never a seam.
type Key = [u64; 3];
fn key(pose: hierarchy::Pose, p: [f64; 3]) -> Key {
    let v = pose.orientation.apply(p);
    std::array::from_fn(|k| {
        let x = pose.origin[k] + v[k];
        if x == 0. {
            0
        } else {
            x.to_bits()
        }
    })
}

#[derive(Default)]
struct Seams(BTreeMap<[Key; 2], Vec<usize>>);

impl Seams {
    fn add(&mut self, i: usize, row: &Creation, g: &formo_api::MeshTopology) -> Result<()> {
        for edge in topology::pieces::open_rim(g)? {
            let mut pair = edge.map(|v| key(row.pose(), g.points[v]));
            pair.sort_unstable();
            self.0.entry(pair).or_default().push(i);
        }
        Ok(())
    }
    // All free sides of every contributing sheet must have exactly one
    // mate, even on sheets reached through more than one other child.
    fn complete(self, n: usize) -> Vec<Vec<usize>> {
        let mut links = crate::skin::incidence::Components::new(n);
        let mut blocked = vec![false; n];
        for owners in self.0.into_values() {
            if let &[a, b] = owners.as_slice() {
                if a != b {
                    links.connect(&mut Some(a), b);
                    continue;
                }
            }
            for i in owners {
                blocked[i] = true;
            }
        }
        let mut groups = BTreeMap::<usize, Vec<usize>>::new();
        for (i, k) in links.labels().into_iter().enumerate() {
            groups.entry(k).or_default().push(i);
        }
        groups
            .into_values()
            .filter(|g| g.len() > 1 && !g.iter().any(|&i| blocked[i]))
            .collect()
    }
}

fn join(
    batch: &mut Batch<'_, Document>,
    root: &Creation,
    skins: &[&Creation],
    textured_parent: bool,
) -> Result<Creation> {
    let mut object = skins[0].object.clone();
    object.id = fresh();
    object.name.clear();
    object.material = None;
    let mut expected = BTreeSet::new();
    let mut count = 0;
    let mut parts = vec![];
    for row in skins {
        let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
        let o = &row.object;
        if mesh.has_rims()
            || o.drawing_axes.is_some()
            || o.scale_factors.is_some()
            || o.instance_scale.is_some()
            || o.layer != object.layer
        {
            return fail(
                "protected",
                "Keep curved, scaled or differently layered fragments separate.",
            );
        }
        let world = root.pose().child(row.pose())?;
        let g = topology::local(mesh)?;
        // Default tiling uses each child's local coordinates. Baking a parent
        // finish into a face would sever inheritance on the next repaint.
        if textured_parent
            && o.material.is_none()
            && (row.pose().origin != skins[0].pose().origin
                || row.pose().orientation != skins[0].pose().orientation)
            && mesh.attributes().is_none_or(|attrs| {
                attrs.faces.len() < g.faces.len()
                    || attrs.faces.iter().any(|face| face.material.is_none())
            })
        {
            return fail(
                "protected",
                "Paint the fragments explicitly before changing the inherited texture frame.",
            );
        }
        count += g.faces.len();
        expected.extend(g.points.into_iter().map(|p| key(world, p)));
        parts.push((o.clone(), mesh.clone()));
    }
    let mesh = batch.join_skins(&object, parts)?;
    let joined = Creation {
        object,
        mesh: Some(mesh),
        container: None,
    };
    let world = root.pose().child(joined.pose())?;
    let mesh = joined.mesh.as_ref().unwrap();
    world.placed(mesh.extent())?;
    let g = batch.piece_graph(mesh)?;
    if g.faces.len() != count
        || !topology::pieces::closed_shell(&g)?
        || g.points.len() != expected.len()
        || !g.points.iter().all(|&p| expected.contains(&key(world, p)))
    {
        return fail(
            "seam",
            "Cannot prove one closed part at the original positions.",
        );
    }
    Ok(joined)
}
