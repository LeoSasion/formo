// SPDX-License-Identifier: GPL-3.0-or-later
//! Prepare private, undoable links to geometry before publishing a new tree.
use super::super::hierarchy::{Embedded, Handoff, Mount};
use super::{Creation, Document, HashMap, Patch, Result};

impl Document {
    pub(super) fn prepare_assemblies(&self, patch: &mut Patch) -> Result<()> {
        if !patch.created.iter().any(|c| c.container.is_some()) {
            return Ok(());
        }
        // A component can be created, edited, forked or resized earlier
        // in the same recipe. Mesh clones only retain immutable handles.
        let staged: HashMap<_, _> = patch
            .created
            .iter()
            .filter_map(|c| {
                c.mesh
                    .as_ref()
                    .map(|mesh| (c.object.id.clone(), mesh.clone()))
            })
            .collect();
        let mut anchors: HashMap<String, String> = HashMap::new();
        for (index, root) in patch.created.iter_mut().enumerate() {
            let Some(tree) = root.container.as_mut() else {
                continue;
            };
            // Use the same depth-first order as FM, even for repeated uses
            // across multiple new roots. Never walk the existing scene.
            visit(&mut tree.children, &mut |leaf| {
                let owner = leaf.object.prototype_id.as_mut().expect("staged component");
                if let Some(anchor) = anchors.get(owner) {
                    owner.clone_from(anchor);
                    return Ok(());
                }
                if let Some(prior) = Handoff::prior_owner(&patch.forks.handoffs, owner)
                    .and_then(|previous| self.shared.get(previous))
                {
                    anchors.insert(owner.clone(), prior.id.clone());
                    owner.clone_from(&prior.id);
                    return Ok(());
                }
                let source = patch.forks.sources.get(owner).unwrap_or(owner);
                let mesh = match patch
                    .definitions
                    .get(owner)
                    .or_else(|| staged.get(owner))
                    .or_else(|| patch.geometry.get(source).map(|g| &g.after))
                    .or_else(|| staged.get(source))
                {
                    Some(mesh) => mesh,
                    None => self.local_mesh(source)?,
                };
                let anchor = leaf.object.id.clone();
                patch.mounts.push(Mount {
                    owner: owner.clone(),
                    embedded: Embedded {
                        id: anchor.clone(),
                        root_index: self.objects.len() + index,
                        original: owner.clone(),
                    },
                    mesh: mesh.clone(),
                });
                anchors.insert(owner.clone(), anchor.clone());
                leaf.mesh = Some(mesh.clone());
                *owner = anchor;
                Ok(())
            })?;
        }
        Ok(())
    }

    pub(super) fn publish_mount(&mut self, mount: &Mount) {
        let id = &mount.embedded.id;
        if let Some(meta) = self.workbench.as_mut() {
            if let Some(&rims) = meta.rims.get(&mount.owner) {
                meta.rims.insert(id.clone(), rims);
            }
        }
        self.nested.insert(
            id.clone(),
            super::super::hierarchy::Nested {
                mesh: mount.mesh.clone(),
                visible: Some(mount.owner.clone()),
            },
        );
        self.shared
            .insert(mount.owner.clone(), mount.embedded.clone());
    }

    pub(super) fn retract_mount(&mut self, mount: &Mount) {
        let id = &mount.embedded.id;
        self.shared.remove(&mount.owner);
        self.nested.remove(id);
        if let Some(meta) = self.workbench.as_mut() {
            meta.rims.remove(id);
        }
    }
}

fn visit(nodes: &mut [Creation], f: &mut impl FnMut(&mut Creation) -> Result<()>) -> Result<()> {
    for node in nodes {
        match node.container.as_mut() {
            Some(tree) => visit(&mut tree.children, f)?,
            None => f(node)?,
        }
    }
    Ok(())
}
