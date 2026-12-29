// SPDX-License-Identifier: GPL-3.0-or-later
//! Folders only organize layers. Geometry and saved views still use layer names.
use super::{fail, name, Batch, Failure, Host, Layer, Outcome, Result, DEFAULT_LAYER};
use formo_api::{LayerFolder, LayerFolderEdit};
use std::collections::{HashMap, HashSet};

pub(in crate::model) const MAX_FOLDERS: usize = 128;
const MAX_ANCESTORS: usize = 32;

fn missing() -> Failure {
    Failure::new("layer_folder", "Choose an existing layer folder.")
}

fn unavailable() -> Failure {
    Failure::new("unsupported", "Use a native document for layer folders.")
}

type Parents<'a> = HashMap<&'a str, Option<&'a str>>;

fn parents(folders: &[LayerFolder]) -> Result<Parents<'_>> {
    if folders.len() > MAX_FOLDERS {
        return fail("limit", "Keep at most 128 layer folders.");
    }
    let mut parents = HashMap::with_capacity(folders.len());
    for row in folders {
        name(row.name.clone())?;
        if parents
            .insert(row.name.as_str(), row.parent.as_deref())
            .is_some()
        {
            return fail("layer_folder", "Use distinct folder names.");
        }
    }
    for &parent in parents.values() {
        let mut next = parent;
        for _ in 0..MAX_ANCESTORS {
            let Some(key) = next else { break };
            next = *parents.get(key).ok_or_else(missing)?;
        }
        if next.is_some() {
            return fail(
                "layer_folder",
                "Avoid cycles or more than 32 nested folders.",
            );
        }
    }
    Ok(parents)
}

pub(in crate::model) fn validate(folders: &[LayerFolder], layers: &[Layer]) -> Result<()> {
    let tree = parents(folders)?;
    for layer in layers {
        if let Some(parent) = layer.folder.as_deref() {
            if layer.name == DEFAULT_LAYER || !tree.contains_key(parent) {
                return Err(missing());
            }
        }
    }
    Ok(())
}

// Model insertion can bring in a layer, but not invent its missing parents
// or bind it to a different branch with the same last name.
pub(in crate::model) fn shared_paths<'a>(
    source: &'a [LayerFolder],
    target: &[LayerFolder],
) -> Result<HashSet<&'a str>> {
    let from = parents(source)?;
    let to = parents(target)?;
    let mut matched = HashSet::new();
    for &key in from.keys() {
        let mut at = Some(key);
        while let Some(folder) = at {
            let parent = from[folder];
            if to.get(folder) != Some(&parent) {
                break;
            }
            at = parent;
        }
        if at.is_none() {
            matched.insert(key);
        }
    }
    Ok(matched)
}

// The bounded, validated tree has no cycles. A folder and its contents
// cannot both be move roots: that would silently flatten a branch.
fn under<'a>(tree: &Parents<'a>, first: Option<&'a str>, selected: &HashSet<&str>) -> bool {
    std::iter::successors(first, |key| tree[*key]).any(|key| selected.contains(key))
}

impl<H: Host> Batch<'_, H> {
    pub(super) fn list_layer_folders(&self) -> Result<Outcome> {
        let (folders, _) = self.host.layer_tree().ok_or_else(unavailable)?;
        Ok(Outcome::LayerFolders {
            items: folders.to_vec(),
        })
    }

    fn file_layer(&mut self, layer: &Layer, parent: Option<&str>) -> Result<()> {
        if layer.name == DEFAULT_LAYER || !layer.writable() {
            return fail("layer", "Choose a visible, unlocked non-default layer.");
        }
        if layer.folder.as_deref() != parent {
            let mut next = layer.clone();
            next.folder = parent.map(str::to_owned);
            self.record_layer(layer.clone(), next)?;
        }
        Ok(())
    }

    pub(super) fn edit_layer_folder(&mut self, edit: LayerFolderEdit) -> Result<Outcome> {
        use LayerFolderEdit::*;
        let host = self.host;
        let (before, layers) = host.layer_tree().ok_or_else(unavailable)?;
        let tree = parents(before)?;
        let mut next = before.to_vec();
        let index = |key: &str| {
            before
                .iter()
                .position(|f| f.name == key)
                .ok_or_else(missing)
        };
        let focus = match edit {
            Create { name, parent } => {
                next.push(LayerFolder {
                    name: name.clone(),
                    parent,
                });
                Some(name)
            }
            CreateLayer { name, parent } => {
                index(&parent)?;
                self.define_layer_in(name, Some(parent.clone()))?;
                Some(parent)
            }
            CreateLayerHiddenInScenes { name, parent } => {
                if let Some(folder) = &parent {
                    index(folder)?;
                }
                let book = host.scenes().ok_or_else(unavailable)?;
                let layer = self.define_layer_in(name, parent.clone())?;
                self.patch.scenes = book.hide_new_layer(&layer.name, self.control)?;
                parent
            }
            Rename { name, new_name } => {
                let new_name = super::name(new_name)?;
                next[index(&name)?].name.clone_from(&new_name);
                for folder in &mut next {
                    if folder.parent.as_ref() == Some(&name) {
                        folder.parent = Some(new_name.clone());
                    }
                }
                for layer in layers.iter().filter(|l| l.folder.as_ref() == Some(&name)) {
                    self.control.check()?;
                    self.file_layer(layer, Some(&new_name))?;
                }
                Some(new_name)
            }
            Remove { name } => {
                let parent = next.remove(index(&name)?).parent;
                for folder in &mut next {
                    if folder.parent.as_ref() == Some(&name) {
                        folder.parent.clone_from(&parent);
                    }
                }
                for layer in layers.iter().filter(|l| l.folder.as_ref() == Some(&name)) {
                    self.control.check()?;
                    self.file_layer(layer, parent.as_deref())?;
                }
                parent
            }
            Move {
                folders,
                layers: names,
                parent,
            } => {
                if let Some(key) = &parent {
                    index(key)?;
                }
                if folders.len() > before.len()
                    || names.len() > layers.len()
                    || folders.is_empty() && names.is_empty()
                {
                    return fail("layer_folder", "Choose existing folders or layers to move.");
                }
                let roots: HashSet<_> = folders.iter().map(String::as_str).collect();
                let mut moving: HashSet<_> = names.iter().map(String::as_str).collect();
                if roots.len() != folders.len()
                    || moving.len() != names.len()
                    || under(&tree, parent.as_deref(), &roots)
                {
                    return fail("layer_folder", "Avoid duplicate rows and cyclic moves.");
                }
                for key in &folders {
                    let i = index(key)?;
                    if under(&tree, before[i].parent.as_deref(), &roots) {
                        return fail("layer_folder", "Move only the outer selected folders.");
                    }
                    next[i].parent.clone_from(&parent);
                }
                for layer in layers {
                    if moving.remove(layer.name.as_str()) {
                        self.control.check()?;
                        if under(&tree, layer.folder.as_deref(), &roots) {
                            return fail("layer_folder", "Move each layer only once.");
                        }
                        self.file_layer(layer, parent.as_deref())?;
                    }
                }
                if !moving.is_empty() {
                    return fail("missing_layer", "Use existing document layers.");
                }
                parent
            }
            State {
                name,
                visible,
                locked,
            } => {
                index(&name)?;
                if visible.is_none() && locked.is_none() {
                    return fail("layer_state", "Specify visible, locked or both.");
                }
                let root = HashSet::from([name.as_str()]);
                for layer in layers {
                    if under(&tree, layer.folder.as_deref(), &root) {
                        self.control.check()?;
                        self.change_layer_state(layer.clone(), visible, locked)?;
                    }
                }
                Some(name)
            }
        };
        if next != before {
            // Moving a parent must not bypass the permission check on a
            // descendant whose immediate folder name stays the same.
            let unchanged = shared_paths(before, &next)?;
            if layers.iter().any(|layer| {
                !layer.writable()
                    && layer
                        .folder
                        .as_deref()
                        .is_some_and(|f| !unchanged.contains(f))
            }) {
                return fail("layer", "Show and unlock the layers in this folder first.");
            }
            self.patch.layer_folders = Some(next);
        }
        Ok(Outcome::LayerFolderEdited { name: focus })
    }
}
