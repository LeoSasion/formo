// SPDX-License-Identifier: GPL-3.0-or-later
//! Reversible properties of direct children in one editable occurrence.
use super::{Creation, Document, Result};
use crate::model::{fail, hierarchy};
use formo_api::{ObjectEdit, DEFAULT_LAYER};
use std::collections::{BTreeMap, HashMap, HashSet};

impl Document {
    pub(super) fn member_parent_mut(&mut self, path: &[String]) -> &mut Creation {
        let mut parent = &mut self.objects[self.index[&path[0]]];
        for id in &path[1..] {
            parent = parent
                .container
                .as_mut()
                .expect("verified parent")
                .children
                .iter_mut()
                .find(|row| row.object.id == *id)
                .expect("verified member");
        }
        parent
    }
}

/// Every value in one edit has the same kind. Store only the property
/// exchanged during undo and redo, never the whole instance or its mesh.
#[derive(Clone, Debug)]
pub(in crate::model) enum MemberValue {
    Layer(Option<String>),
    Paint(Option<String>),
    Name(String),
    // Keep the occurrence selected even when it needs no name suffix.
    Unique(Option<String>),
    Locked(bool),
}

#[derive(Clone, Debug)]
pub(in crate::model) struct MemberProperty {
    pub path: Vec<String>,
    pub values: BTreeMap<String, MemberValue>,
    pub definitions: HashSet<String>,
}

impl MemberProperty {
    pub(in crate::model) fn unique_id(&self) -> Option<&String> {
        match self.values.first_key_value()? {
            (id, MemberValue::Unique(_)) => Some(id),
            _ => None,
        }
    }

    // Splitting the first embedded placement can hand the old definition
    // to a peer in another parent. Validate the whole family before staging.
    pub(super) fn check_unique(&self, doc: &Document) -> Result<()> {
        if self.unique_id().is_none() {
            return Ok(());
        }
        let (rows, inside_component) = doc.visibility_scope(&self.path)?;
        if inside_component {
            return fail("scope", "Select a child inside an ordinary group.");
        }
        // Resolve every fork against the same pre-edit families. Selecting
        // all siblings must not make the last one appear to be a singleton.
        let mut remaining = 65_536;
        let mut checked = HashSet::new();
        let mut roots = HashSet::new();
        let mut pending: HashSet<_> = self.values.keys().collect();
        for row in rows {
            let id = &row.object.id;
            if !pending.remove(id) {
                continue;
            }
            let source = row.source_id().ok_or_else(hierarchy::missing)?;
            if checked.insert(source) {
                let family = doc.inspect_family(row, source, None, &mut remaining)?;
                if family.poses.len() < 2 {
                    return fail(
                        "not_shared",
                        "The selected component is already independent.",
                    );
                }
                roots.extend(family.roots);
            }
            let stored = doc.nested.get(source).ok_or_else(hierarchy::missing)?;
            if !doc.editable_leaf(&row.object, &stored.mesh)
                || row.mesh.is_some() != (source == id.as_str())
                || doc.nested.contains_key(id) != (source == id.as_str())
            {
                return fail(
                    "definition_conflict",
                    "Reopen the component and check its instances.",
                );
            }
        }
        if !pending.is_empty() {
            return Err(hierarchy::missing());
        }
        let affected = roots.iter().map(String::as_str).collect();
        crate::model::data::check_relocation(doc, &doc.plugin_data, &affected)
    }

    pub(super) fn swap(&mut self, doc: &mut Document) {
        use std::mem::swap;
        for row in &mut doc
            .member_parent_mut(&self.path)
            .container
            .as_mut()
            .expect("verified open group")
            .children
        {
            let obj = &mut row.object;
            match self.values.get_mut(&obj.id) {
                Some(MemberValue::Layer(value)) => swap(value, &mut obj.layer),
                Some(MemberValue::Paint(value)) => swap(value, &mut obj.material),
                Some(MemberValue::Name(value) | MemberValue::Unique(Some(value))) => {
                    swap(value, &mut obj.name)
                }
                Some(MemberValue::Locked(value)) => swap(value, &mut obj.locked),
                Some(MemberValue::Unique(None)) | None => {}
            }
        }
    }
}

impl Document {
    pub(super) fn plan_member_property(
        &self,
        path: &[String],
        ids: &[String],
        edit: &ObjectEdit,
    ) -> Result<MemberProperty> {
        let (children, family) = self.visibility_scope(path)?;
        let keys: HashMap<_, _> = ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
        if path.is_empty() || family || keys.is_empty() || keys.len() != ids.len() {
            return fail("scope", "Select distinct children of one open group.");
        }
        match edit {
            ObjectEdit::Paint { material } if !self.materials.contains_key(material) => {
                return fail("missing_material", "Use an existing document material.")
            }
            ObjectEdit::Rename { names } if names.len() != ids.len() => {
                return fail("names", "Supply one name per selected object.")
            }
            _ => {}
        }
        let unlock = matches!(edit, ObjectEdit::SetLocked { locked: false });
        let mut values = BTreeMap::new();
        let mut definitions = HashSet::new();
        for child in children {
            let obj = &child.object;
            let Some(&index) = keys.get(&obj.id) else {
                continue;
            };
            if obj.hidden
                || obj.locked != unlock
                || !obj.editable
                || self
                    .ctx
                    .blocked_layers
                    .contains(obj.layer.as_deref().unwrap_or(DEFAULT_LAYER))
            {
                return fail("locked", "Choose visible editable group members.");
            }
            if let Some(source) = child.source_id() {
                if let Some(owner) = &self
                    .nested
                    .get(source)
                    .ok_or_else(hierarchy::missing)?
                    .visible
                {
                    definitions.insert(owner.clone());
                }
            }
            // Names follow the caller's target order even when the tree is sorted.
            // The batch checked the destination layer against staged resources.
            let value = match edit {
                ObjectEdit::Rename { names } => {
                    MemberValue::Name(crate::model::batch::name(names[index].clone())?)
                }
                ObjectEdit::SetLocked { locked } => MemberValue::Locked(*locked),
                ObjectEdit::AssignLayer { layer } => MemberValue::Layer(super::layer_label(layer)),
                ObjectEdit::Paint { material } => MemberValue::Paint(Some(material.clone())),
                ObjectEdit::ClearPaint => MemberValue::Paint(None),
                _ => return fail("scope", "Choose an editable member property."),
            };
            if values.insert(obj.id.clone(), value).is_some() {
                return Err(hierarchy::ambiguous());
            }
        }
        if values.len() != ids.len() {
            return fail("scope", "Select direct members of the current group.");
        }
        Ok(MemberProperty {
            path: path.to_vec(),
            values,
            definitions,
        })
    }
}
