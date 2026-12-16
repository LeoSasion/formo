// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit child paths are read-only. Never add child IDs to the editable
//! index or allow a path to confer ownership of a shared definition.
use super::super::hierarchy::{self, Node};
use super::{fail, valid_id, Batch, Host, Object, Outcome, Result, Target};

impl<'a, H: Host> Batch<'a, H> {
    pub(super) fn member(
        &mut self,
        root_id: String,
        path: &[String],
        geometry: bool,
    ) -> Result<hierarchy::Resolved<H::Group<'a>>> {
        if path.is_empty() || path.len() > hierarchy::MAX_DEPTH {
            return fail("limit", "Supply 1 to 32 child IDs.");
        }
        if !valid_id(&root_id) || path.iter().any(|id| !valid_id(id)) {
            return fail("id", "Use object IDs from this document.");
        }
        let root = self.by_id(&root_id)?;
        if root.child_count == 0 {
            return Err(hierarchy::missing());
        }
        let host = self.host;
        let resolved = hierarchy::resolve(
            host.root_group(&root.id)?,
            &root,
            path,
            &mut self.scan_budget,
            |node| {
                if geometry {
                    host.check_member(node)
                } else {
                    Ok(())
                }
            },
            |parent, key, count| host.member_child(parent, key, count),
        )?;
        if path.len() == hierarchy::MAX_DEPTH && resolved.node.count()? > 0 {
            return fail("limit", "This group exceeds the supported nesting depth.");
        }
        Ok(resolved)
    }

    fn member_object(found: &hierarchy::Resolved<H::Group<'_>>) -> Result<Object> {
        let item = found.node.describe(found.local, found.world)?;
        let orientation = found.world.orientation;
        Ok(Object {
            id: item.id,
            name: item.name,
            layer: item.layer,
            material: item.material,
            prototype_id: None,
            child_count: item.child_count,
            translation: Some(found.world.origin),
            rotation_z: orientation.degrees,
            mirrored: orientation.mirrored,
            frame: orientation.frame,
            hidden: item.hidden,
            locked: item.locked,
            editable: false,
        })
    }

    pub(super) fn member_info(&mut self, root_id: String, path: Vec<String>) -> Result<Outcome> {
        let found = self.member(root_id, &path, false)?;
        Ok(Outcome::Object {
            object: Self::member_object(&found)?,
        })
    }

    pub(super) fn measure_member(&mut self, root_id: String, path: Vec<String>) -> Result<Outcome> {
        let found = self.member(root_id, &path, true)?;
        let geometry = self.host.assembly_measurement(
            found.node,
            found.world,
            path.len(),
            &self.tree_budget,
            |_, _| Ok(()),
        )?;
        Ok(Outcome::Measurement {
            id: path.into_iter().next_back().expect("nonempty path"),
            geometry,
        })
    }

    /// Use the first current top-level owner for analysis and summary
    /// caching while it shares this mesh. Once detached, use the embedded
    /// anchor so the two independent definitions never share an edit.
    pub(super) fn query_leaf(&mut self, target: Target) -> Result<Object> {
        let Target::Member { root_id, path } = target else {
            return self.read(target);
        };
        let found = self.member(root_id, &path, true)?;
        let mut object = Self::member_object(&found)?;
        if object.child_count != 0 {
            return fail("placement", "Choose a leaf placement without children.");
        }
        object.prototype_id = Some(self.attach_member(self.host.member_source(&found.node)?));
        Ok(object)
    }

    pub(super) fn attach_member(&mut self, source: hierarchy::MemberSource) -> String {
        let owner = hierarchy::Handoff::current_owner(&self.patch.forks.handoffs, source.visible);
        if let Some(id) = owner {
            id
        } else {
            if let Some(mesh) = source.mesh {
                self.member_meshes
                    .entry(source.embedded.clone())
                    .or_insert(mesh);
            }
            source.embedded
        }
    }
}
