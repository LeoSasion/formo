// SPDX-License-Identifier: GPL-3.0-or-later
//! Count every placed mesh once, including overlapping instances. Share
//! topology per oriented source while retaining the exact addition order.
use super::super::{
    analysis::Projection,
    geometry::{accumulate, empty_measurement},
    hierarchy::{self, Pose},
};
use super::{fail, Batch, Failure, Host, Orientation, Outcome, Result, Target};
use formo_api::{EditTargets, Measurement, MAX_ANALYSES};
use std::collections::HashMap;

const LIMIT: &str = "Summarize 1 to 8192 placements per recipe.";
type Numbers = (f64, Option<f64>);

#[derive(Default)]
struct Totals {
    placements: usize,
    solids: usize,
    area: f64,
    volume: f64,
}

impl Totals {
    fn add(&mut self, (area, solid): Numbers) -> Result<()> {
        self.placements += 1;
        self.area += area;
        if let Some(v) = solid {
            self.solids += 1;
            self.volume += v;
        }
        if !self.area.is_finite() || !self.volume.is_finite() {
            return fail("range", "The selected quantities exceed model precision.");
        }
        Ok(())
    }

    fn finish(self, sources: usize, geometry: Measurement) -> Outcome {
        Outcome::Summary {
            placements: self.placements,
            sources,
            geometry,
            solids: self.solids,
            area_m2: self.area,
            volume_m3: (self.solids == self.placements).then_some(self.volume),
        }
    }
}

/// During the traversal only immutable host geometry is borrowed. Project
/// the distinct sources afterwards, without looking up each child again.
/// A single byte per placement preserves depth-first floating-point order.
#[derive(Default)]
struct Assembly {
    variants: HashMap<String, HashMap<Orientation, u8>>,
    inputs: Vec<Projection>,
    order: Vec<u8>,
}

impl Assembly {
    fn include(&mut self, owner: &str, pose: Pose, limit: usize) -> Result<()> {
        if self.order.len() >= limit {
            return fail("limit", LIMIT);
        }
        if let Some(&slot) = self
            .variants
            .get(owner)
            .and_then(|v| v.get(&pose.orientation))
        {
            self.order.push(slot);
            return Ok(());
        }
        if self.inputs.len() >= MAX_ANALYSES {
            return fail("limit", "Analyze up to 64 oriented definitions per recipe.");
        }
        let slot = self.inputs.len() as u8;
        self.variants
            .entry(owner.to_owned())
            .or_default()
            .insert(pose.orientation, slot);
        self.inputs.push(Projection {
            id: owner.to_owned(),
            prototype_id: Some(owner.to_owned()),
            pose,
        });
        self.order.push(slot);
        Ok(())
    }
}

impl<'a, H: Host> Batch<'a, H> {
    pub(super) fn summarize(&mut self, targets: EditTargets) -> Result<Outcome> {
        let placements = targets.requested_count();
        if placements == 0 || placements > self.summary_budget {
            return fail("limit", LIMIT);
        }
        self.summary_budget -= placements;
        let mut geometry = empty_measurement();
        let mut totals = Totals::default();
        // Scope this map to a single step. Edits between two summaries
        // can replace the mesh or change which object owns a definition.
        let mut sources = HashMap::<String, HashMap<Orientation, _>>::new();
        self.map_selection(
            targets,
            "A summary must use distinct placements.",
            |batch, object| {
                let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
                let variants = sources.entry(owner.clone()).or_default();
                let orientation = Orientation::from(&object);
                let quantities = if let Some(&known) = variants.get(&orientation) {
                    known
                } else {
                    let values = batch.locate_object(object.clone())?.quantities();
                    variants.insert(orientation, values);
                    values
                };
                accumulate(&mut geometry, batch.measure(&object)?)?;
                totals.add(quantities)
            },
        )?;
        Ok(totals.finish(sources.len(), geometry))
    }

    /// Inspect the same nodes that contribute bounds to measure. Never
    /// infer that a non-leaf is empty or skip a hidden placement.
    fn collect_existing(
        &mut self,
        group: H::Group<'a>,
        world: Pose,
        depth: usize,
        plan: &mut Assembly,
    ) -> Result<Measurement> {
        let host = self.host;
        let remaining = self.tree_budget.clone();
        let result = host.assembly_measurement(group, world, depth, &remaining, |node, pose| {
            let key = self.attach_member(host.member_source(node)?);
            plan.include(&key, pose, self.summary_budget)
        })?;
        self.tree_budget.set(remaining.get());
        Ok(result)
    }

    pub(super) fn summarize_assembly(&mut self, target: Target) -> Result<Outcome> {
        let mut plan = Assembly::default();
        let geometry = match target {
            Target::Member { root_id, path } => {
                let member = self.member(root_id, &path, true)?;
                self.collect_existing(member.node, member.world, path.len(), &mut plan)?
            }
            target => {
                let object = self.read(target.clone())?;
                if object.child_count == 0 {
                    return self.summarize(EditTargets::Items(vec![target]));
                }
                let pose = Pose {
                    orientation: (&object).into(),
                    origin: object.translation.ok_or_else(|| {
                        Failure::new("geometry", "Use a supported assembly placement.")
                    })?,
                };
                if let Some(current) = self.creation(&object.id) {
                    // In an unpublished assembly, leaves refer directly to
                    // their current top-level sources, including aliases.
                    hierarchy::measure(current, pose, 0, &self.tree_budget, |c, world| {
                        let Some(id) = c.source_id() else {
                            return Ok(None);
                        };
                        plan.include(id, world, self.summary_budget)?;
                        self.local(id).map(Some)
                    })?
                } else {
                    self.collect_existing(self.host.root_group(&object.id)?, pose, 0, &mut plan)?
                }
            }
        };
        self.summary_budget -= plan.order.len();
        let mut quantities = Vec::with_capacity(plan.inputs.len());
        for source in plan.inputs {
            quantities.push(self.locate_projection(source)?.quantities());
        }
        let mut totals = Totals::default();
        for slot in plan.order {
            totals.add(quantities[slot as usize])?;
        }
        Ok(totals.finish(plan.variants.len(), geometry))
    }
}
