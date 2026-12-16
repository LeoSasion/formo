// SPDX-License-Identifier: GPL-3.0-or-later
//! A document library shares the ordinary plugin record budget, staging area
//! and undo slot. The ':' separator cannot occur in a public plugin ID.
use super::{data, fail, resource_zip, Host, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use formo_api::{
    valid_plugin_name, Failure, Outcome, Resource, ResourceConflict, ResourceDependency,
    ResourceInfo, ResourceRef, MAX_DOCUMENT_DATA_BYTES, MAX_RESOURCES,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) const SUFFIX: &str = ":resources";

fn valid_text(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

fn check_type(kind: &str, plugin: Option<&str>) -> Result<()> {
    let Some((owner, name)) = kind.split_once(':') else {
        return fail("resource_key", "Specify owner:type.");
    };
    if !valid_text(owner, 128) || !valid_text(name, 128) || name.contains(':') {
        return fail("resource_key", "Invalid owner or local resource type.");
    }
    if plugin.is_some_and(|p| p != owner) {
        return fail(
            "resource_owner",
            "A document library can only contain its owner's types and dependencies.",
        );
    }
    Ok(())
}

fn check_ref(kind: &str, id: &str, version: Option<&str>, plugin: Option<&str>) -> Result<()> {
    check_type(kind, plugin)?;
    if !valid_text(id, 256) || version.is_some_and(|v| !valid_text(v, 128)) {
        return fail("resource_key", "Invalid resource ID or version.");
    }
    Ok(())
}

fn version_matches(wanted: Option<&str>, actual: &ResourceRef) -> Result<()> {
    if wanted.is_some() && wanted != actual.version.as_deref() {
        return fail(
            "resource_version",
            "The available resource version does not match the reference.",
        );
    }
    Ok(())
}

fn key(item: &ResourceRef) -> (&str, &str) {
    (&item.type_key, &item.resource_id)
}

fn position(mut failure: Failure, i: usize) -> Failure {
    failure.item = Some(i);
    failure
}

pub(super) fn payload(encoded: &str) -> Result<Vec<u8>> {
    if encoded.len() > MAX_DOCUMENT_DATA_BYTES.div_ceil(3) * 4 {
        return fail("limit", "Resource payload exceeds 64 KiB.");
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| {
        Failure::new(
            "resource_payload",
            "Use standard padded base64 for resource bytes.",
        )
    })?;
    if bytes.len() > MAX_DOCUMENT_DATA_BYTES {
        return fail("limit", "Resource payload exceeds 64 KiB.");
    }
    Ok(bytes)
}

/// Build one dependency graph, keyed by (type, stable ID). A version
/// constrains a lookup, it never creates a second identity.
struct Graph<'a> {
    items: &'a [Resource],
    ids: HashMap<(&'a str, &'a str), usize>,
    edges: Vec<Vec<usize>>,
    external: Vec<ResourceDependency>,
}

impl<'a> Graph<'a> {
    fn new(items: &'a [Resource], plugin: Option<&str>, complete: bool) -> Result<Self> {
        if items.is_empty()
            || items.len() > MAX_RESOURCES
            || items.iter().map(|x| x.dependencies.len()).sum::<usize>() > 512
        {
            return fail(
                "limit",
                "Use 1 to 128 resources and at most 512 dependencies.",
            );
        }
        let mut ids = HashMap::with_capacity(items.len());
        for (i, x) in items.iter().enumerate() {
            let k = &x.reference;
            check_ref(&k.type_key, &k.resource_id, k.version.as_deref(), plugin)
                .map_err(|e| position(e, i))?;
            if ids.insert(key(k), i).is_some() {
                return Err(position(
                    Failure::new("resource_duplicate", "Repeated resource ID within a type."),
                    i,
                ));
            }
            payload(&x.data_base64).map_err(|e| position(e, i))?;
        }
        let mut edges = vec![Vec::new(); items.len()];
        let mut external = Vec::new();
        for (i, x) in items.iter().enumerate() {
            let mut used = HashSet::new();
            for dep in &x.dependencies {
                check_ref(
                    &dep.type_key,
                    &dep.resource_id,
                    dep.version.as_deref(),
                    plugin,
                )
                .map_err(|e| position(e, i))?;
                let k = (dep.type_key.as_str(), dep.resource_id.as_str());
                if !used.insert(k) {
                    return Err(position(
                        Failure::new("resource_duplicate", "Repeated dependency."),
                        i,
                    ));
                }
                if let Some(&j) = ids.get(&k) {
                    version_matches(dep.version.as_deref(), &items[j].reference)
                        .map_err(|e| position(e, i))?;
                    edges[i].push(j);
                } else if complete && !dep.optional {
                    return Err(position(
                        Failure::new("resource_missing", "Required dependency is missing."),
                        i,
                    ));
                } else if !external.contains(dep) {
                    external.push(dep.clone());
                }
            }
        }
        let graph = Self {
            items,
            ids,
            edges,
            external,
        };
        let mut visited = vec![0; items.len()];
        let mut order = Vec::with_capacity(items.len());
        for i in 0..items.len() {
            graph.visit(i, &mut visited, &mut order)?;
        }
        Ok(graph)
    }

    fn index(&self, reference: &ResourceRef) -> Result<usize> {
        check_ref(
            &reference.type_key,
            &reference.resource_id,
            reference.version.as_deref(),
            None,
        )?;
        let i = *self.ids.get(&key(reference)).ok_or_else(|| {
            Failure::new(
                "resource_missing",
                "Resource is not in this library or bundle.",
            )
        })?;
        version_matches(reference.version.as_deref(), &self.items[i].reference)?;
        Ok(i)
    }

    fn visit(&self, i: usize, visited: &mut [u8], order: &mut Vec<usize>) -> Result<()> {
        match visited[i] {
            1 => {
                return Err(position(
                    Failure::new("resource_cycle", "Cyclic resource dependency."),
                    i,
                ))
            }
            2 => return Ok(()),
            _ => {}
        }
        visited[i] = 1;
        for &j in &self.edges[i] {
            self.visit(j, visited, order)?;
        }
        visited[i] = 2;
        order.push(i);
        Ok(())
    }

    fn closure(&self, root: &ResourceRef) -> Result<Vec<usize>> {
        let mut order = Vec::new();
        self.visit(
            self.index(root)?,
            &mut vec![0; self.items.len()],
            &mut order,
        )?;
        Ok(order)
    }

    fn bundle(&self, root: &ResourceRef) -> Result<()> {
        if self.closure(root)?.len() != self.items.len()
            || self
                .edges
                .iter()
                .enumerate()
                .any(|(i, deps)| deps.iter().any(|&j| j >= i))
        {
            return fail(
                "bundle_order",
                "Use dependency-first order and include only entries reachable from the root.",
            );
        }
        Ok(())
    }
}

fn info(item: &Resource) -> ResourceInfo {
    let data = &item.data_base64;
    // Graph::new has already verified canonical padding and the complete payload.
    let bytes = data.len() / 4 * 3 - data.chars().rev().take_while(|&c| c == '=').count();
    ResourceInfo {
        reference: item.reference.clone(),
        dependencies: item.dependencies.clone(),
        bytes,
    }
}

pub(super) fn supported(plugin: &str, value: &Value) -> bool {
    valid_plugin_name(plugin)
        && serde_json::from_value::<Vec<Resource>>(value.clone())
            .is_ok_and(|items| Graph::new(&items, Some(plugin), true).is_ok())
}

pub(super) fn inspect(data: &str, budget: &mut data::Budget) -> Result<Outcome> {
    let (root, items) = resource_zip::unpack(data, budget)?;
    let graph = Graph::new(&items, None, false)?;
    graph.bundle(&root)?;
    Ok(Outcome::ResourceBundleInfo {
        root,
        items: items.iter().map(info).collect(),
        external: graph.external,
    })
}

pub(super) struct Library {
    plugin: String,
    storage: String,
    items: Vec<Resource>,
}

impl Library {
    pub(super) fn load(
        host: &impl Host,
        patch: &data::Pending,
        budget: &mut data::Budget,
        plugin: String,
    ) -> Result<Self> {
        let storage = format!("{}{SUFFIX}", data::key(&plugin)?);
        let items = match budget.read(host, patch, &storage)? {
            Some(value) => {
                let items = serde_json::from_value::<Vec<Resource>>(value)
                    .map_err(|_| Failure::new("resource_library", "Invalid document library."))?;
                Graph::new(&items, Some(&plugin), true)?;
                items
            }
            None => Vec::new(),
        };
        Ok(Self {
            plugin,
            storage,
            items,
        })
    }

    pub(super) fn list(
        &self,
        kind: Option<String>,
        offset: usize,
        limit: usize,
    ) -> Result<Outcome> {
        if let Some(t) = &kind {
            check_type(t, Some(&self.plugin))?;
        }
        let matches = self
            .items
            .iter()
            .filter(|x| kind.as_ref().is_none_or(|k| *k == x.reference.type_key));
        Ok(Outcome::Resources {
            total: matches.clone().count(),
            items: matches.skip(offset).take(limit).map(info).collect(),
        })
    }

    fn index(&self, reference: &ResourceRef) -> Result<usize> {
        check_ref(
            &reference.type_key,
            &reference.resource_id,
            reference.version.as_deref(),
            Some(&self.plugin),
        )?;
        let i = self
            .items
            .iter()
            .position(|x| key(&x.reference) == key(reference))
            .ok_or_else(|| {
                Failure::new(
                    "resource_missing",
                    "Resource is not in this document library.",
                )
            })?;
        version_matches(reference.version.as_deref(), &self.items[i].reference)?;
        Ok(i)
    }

    pub(super) fn verify_links(&self, links: &[ResourceRef]) -> Result<()> {
        for (i, link) in links.iter().enumerate() {
            self.index(link).map_err(|e| position(e, i))?;
        }
        Ok(())
    }

    pub(super) fn get(mut self, reference: ResourceRef) -> Result<Outcome> {
        let i = self.index(&reference)?;
        Ok(Outcome::Resource {
            item: self.items.swap_remove(i),
        })
    }

    pub(super) fn export(&self, root: ResourceRef, budget: &mut data::Budget) -> Result<Outcome> {
        check_type(&root.type_key, Some(&self.plugin))?;
        if self.items.is_empty() {
            return fail("resource_missing", "The document library is empty.");
        }
        let order = Graph::new(&self.items, Some(&self.plugin), true)?.closure(&root)?;
        let data_base64 = resource_zip::pack(&root, &self.items, &order, budget)?;
        Ok(Outcome::ResourceBundle {
            root,
            entries: order.len(),
            data_base64,
        })
    }

    pub(super) fn install(
        mut self,
        host: &impl Host,
        patch: &mut data::Pending,
        budget: &mut data::Budget,
        root: Option<ResourceRef>,
        incoming: Vec<Resource>,
        conflict: ResourceConflict,
    ) -> Result<Outcome> {
        let graph = Graph::new(&incoming, Some(&self.plugin), false)?;
        if let Some(root) = &root {
            graph.bundle(root)?;
        }
        // Incoming IDs are already unique. Only original slots can conflict.
        // When an empty library receives a complete graph, the incoming
        // validation is also the final validation. Unresolved requirements
        // still go through the normal diagnostic path below.
        let existing = self.items.len();
        let present = existing != 0;
        let recheck = present || graph.external.iter().any(|dep| !dep.optional);
        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        for (i, item) in incoming.into_iter().enumerate() {
            if let Some(old) = self.items[..existing]
                .iter_mut()
                .find(|x| key(&x.reference) == key(&item.reference))
            {
                if conflict == ResourceConflict::Skip
                    || (item.reference.version.is_some()
                        && old.reference.version == item.reference.version)
                {
                    skipped.push(item.reference);
                    continue;
                }
                if conflict == ResourceConflict::Error {
                    return Err(position(
                        Failure::new(
                            "resource_conflict",
                            "This resource ID already exists. Choose skip or replace.",
                        ),
                        i,
                    ));
                }
                imported.push(item.reference.clone());
                *old = item;
            } else {
                imported.push(item.reference.clone());
                self.items.push(item);
            }
        }
        if !imported.is_empty() {
            // Also verify reverse references from pre-existing items. A replacement
            // must not invalidate any exact version in the final document.
            if recheck {
                Graph::new(&self.items, Some(&self.plugin), true)?;
            }
            let value = serde_json::to_value(self.items)
                .map_err(|_| Failure::new("resource_library", "Invalid document library."))?;
            budget.stage(host, patch, self.storage, present, value)?;
        }
        Ok(Outcome::ResourcesStored {
            plugin: self.plugin,
            imported,
            skipped,
        })
    }
}
