// SPDX-License-Identifier: GPL-3.0-or-later
//! Plan a hierarchy of placements. All geometry comes from addressable
//! components. A command never reparents or consumes the original objects.
use super::super::hierarchy::{Container, Pose, MAX_DEPTH};
use super::{
    fail, Batch, Creation, Host, Object, Outcome, Point, Positions, Result, Uuid, MAX_CREATED,
};
use formo_api::AssemblyPart;

impl<H: Host> Batch<'_, H> {
    pub(super) fn place_assembly(
        &mut self,
        alias: Option<String>,
        name: String,
        origin: Point,
        children: Vec<AssemblyPart>,
    ) -> Result<Outcome> {
        self.index_batch(self.patch.created.len());
        // Do not expose this root to its own children as a recipe source.
        let id = self.new_root_id(None)?;
        let root = self.placement_record(id, Some(name), origin, "", None)?;
        let tree = self.assembly_group(root, children, Pose::default(), 0)?;
        if let Some(key) = alias {
            self.bind(key, &tree.object.id)?;
        }
        Ok(self.add_root(tree).outcome())
    }

    pub(super) fn check_embedded_source(&self, id: &str) -> Result<()> {
        if self.nested_sources.contains(id) {
            return fail("definition_conflict","A new assembly already uses this definition. Finish definition edits before placing it.");
        }
        Ok(())
    }

    fn child_id(&mut self) -> Result<String> {
        // The root is reserved, but still being assembled.
        if self.patch.created.len() + 1 + self.nested_created >= MAX_CREATED {
            return fail(
                "limit",
                "Create at most 8192 groups including all children per batch.",
            );
        }
        let index = self.nested_created;
        self.nested_created += 1;
        Ok(if self.dry_run {
            format!("preview:child:{index}")
        } else {
            Uuid::new_v4().simple().to_string()
        })
    }

    fn assembly_group(
        &mut self,
        mut object: Object,
        parts: Vec<AssemblyPart>,
        parent: Pose,
        depth: usize,
    ) -> Result<Creation> {
        if depth >= MAX_DEPTH {
            return fail("limit", "Use at most 32 child levels per assembly.");
        }
        if parts.is_empty() {
            return fail("children", "Provide at least one child in every new group.");
        }
        let world = parent.child(Pose {
            origin: object.translation.expect("new group"),
            exact_origin: None,
            orientation: (&object).into(),
        })?;
        let mut children = Vec::with_capacity(parts.len().min(MAX_CREATED));
        for part in parts {
            let (target, positions, names) = match part {
                AssemblyPart::Group {
                    name,
                    origin,
                    children: items,
                } => {
                    let id = self.child_id()?;
                    let group = self.placement_record(id, Some(name), origin, "", None)?;
                    children.push(self.assembly_group(group, items, world, depth + 1)?);
                    continue;
                }
                AssemblyPart::Instance {
                    target,
                    origin,
                    name,
                } => (
                    target,
                    Positions::Explicit(vec![origin]),
                    name.map(|n| vec![n]),
                ),
                AssemblyPart::PlaceInstances {
                    target,
                    origins,
                    grid,
                    names,
                } => (target, Positions::new(origins, grid)?, names),
            };
            let count = positions.len();
            if count == 0
                || count
                    > MAX_CREATED.saturating_sub(self.patch.created.len() + 1 + self.nested_created)
            {
                return fail(
                    "limit",
                    "Supply at least one origin and create at most 8192 groups including children.",
                );
            }
            if names.as_ref().is_some_and(|items| items.len() != count) {
                return fail("names", "Supply one name per origin or omit names.");
            }
            let source = self.placement_source(target)?;
            let owner = source.prototype_id.as_deref().expect("checked component");
            let bounds = self.local(owner)?;
            self.nested_sources.insert(owner.to_owned());
            let mut labels = names.unwrap_or_default().into_iter();
            let start = children.len();
            children.reserve(count);
            for index in 0..count {
                self.control.check()?;
                let mut append = || {
                    let id = self.child_id()?;
                    let object = self.placement_record(
                        id,
                        labels.next(),
                        positions.origin(index),
                        &source.name,
                        Some(&source),
                    )?;
                    let child = Creation {
                        object,
                        mesh: None,
                        container: None,
                    };
                    let pose = world.child(child.pose())?;
                    pose.placed(bounds.clone())?;
                    children.push(child);
                    // Containers start unrotated. The grid must retain
                    // neighbours after both local and world rounding.
                    positions.check_spacing(&children[start..], [0.; 3])?;
                    positions.check_spacing(&children[start..], world.origin)
                };
                append().map_err(|mut failure| {
                    failure.item = Some(index);
                    failure
                })?;
            }
        }
        object.child_count = children.len();
        Ok(Creation {
            object,
            mesh: None,
            container: Some(Box::new(Container {
                source: None,
                children,
            })),
        })
    }
}
