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
pub(super) struct Assembly {
    variants: HashMap<String, HashMap<Orientation, u8>>,
    inputs: Vec<Projection>,
    order: Vec<u8>,
    // Only an image needs each translation. Summaries retain one byte per placement.
    origins: Option<Vec<[f64; 3]>>,
    summary_limit: Option<usize>,
}

impl Assembly {
    fn include(&mut self, owner: &str, pose: Pose) -> Result<()> {
        if self.order.len() >= self.summary_limit.unwrap_or(formo_api::MAX_OBJECT_EDITS) {
            return fail(
                "limit",
                if self.summary_limit.is_none() {
                    "Preview up to 8192 placed meshes in an assembly."
                } else {
                    LIMIT
                },
            );
        }
        if let Some(origins) = &mut self.origins {
            origins.push(pose.origin);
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
            let key = self.attach_member(node)?;
            plan.include(&key, pose)?;
            self.member_measurement(node)
        })?;
        self.tree_budget.set(remaining.get());
        Ok(result)
    }

    /// Reuse the world-space walk for quantities and previews. Ordinary
    /// top-level leaves stay on their existing single-placement path.
    fn collect_tree(
        &mut self,
        target: Target,
        plan: &mut Assembly,
    ) -> Result<Option<(String, Measurement)>> {
        let (id, geometry) = match target {
            Target::Member { root_id, mut path } => {
                let member = self.member(root_id, &path, true)?;
                let geometry =
                    self.collect_existing(member.node, member.world, path.len(), plan)?;
                (path.pop().expect("nonempty member path"), geometry)
            }
            target => {
                let object = self.read(target)?;
                if object.child_count == 0 {
                    return Ok(None);
                }
                let pose = Pose {
                    exact_origin: None,
                    orientation: (&object).into(),
                    origin: object.translation.ok_or_else(|| {
                        Failure::new("geometry", "Use a supported assembly placement.")
                    })?,
                };
                let geometry = if let Some(current) = self.creation(&object.id) {
                    // In an unpublished assembly, leaves refer directly to
                    // their current top-level sources, including aliases.
                    hierarchy::measure(current, pose, 0, &self.tree_budget, |c, world| {
                        let Some(id) = c.source_id() else {
                            return Ok(None);
                        };
                        plan.include(id, world)?;
                        self.local(id).map(Some)
                    })?
                } else {
                    self.collect_existing(self.host.root_group(&object.id)?, pose, 0, plan)?
                };
                (object.id, geometry)
            }
        };
        Ok(Some((id, geometry)))
    }

    pub(super) fn render_assembly(
        &mut self,
        target: Target,
        view: formo_api::PreviewView,
        size: usize,
    ) -> Result<Outcome> {
        self.analysis.reserve_render(size)?;
        let (id, plan) = if let Some(ready) = self.next_image.take() {
            *ready
        } else {
            let mut plan = Assembly {
                origins: Some(Vec::new()),
                ..Default::default()
            };
            let Some((id, _)) = self.collect_tree(target.clone(), &mut plan)? else {
                let part = self.locate(target)?;
                return super::super::analysis::render_selection(vec![part], view, size);
            };
            (id, plan)
        };
        let projections = plan
            .inputs
            .into_iter()
            .map(|source| self.locate_projection(source))
            .collect::<Result<Vec<_>>>()?;
        let origins = plan.origins.expect("preview placements");
        let poses = plan.order.into_iter().zip(origins);
        super::super::analysis::render_assembly(id, &projections, poses, view, size)
    }

    pub(super) fn summarize_assembly(&mut self, target: Target, image: bool) -> Result<Outcome> {
        let (tree, scan) = (self.tree_budget.get(), self.scan_budget);
        let mut plan = Assembly {
            summary_limit: Some(self.summary_budget),
            origins: image.then(Vec::new),
            ..Default::default()
        };
        let Some((id, geometry)) = self.collect_tree(target.clone(), &mut plan)? else {
            return self.summarize(EditTargets::Items(vec![target]));
        };
        self.summary_budget -= plan.order.len();
        // Only the immediately following image of this exact address may
        // reuse the walk. Charge both logical traversals, including the path
        // scan. On insufficient budget the second step must fail normally,
        // at its own index. Projection limits are checked again on render.
        let walked = tree - self.tree_budget.get();
        let scanned = scan - self.scan_budget;
        let share = image && walked <= self.tree_budget.get() && scanned <= self.scan_budget;
        let inputs = if share {
            plan.inputs.clone()
        } else {
            std::mem::take(&mut plan.inputs)
        };
        let mut quantities = Vec::with_capacity(inputs.len());
        for source in inputs {
            quantities.push(self.locate_projection(source)?.quantities());
        }
        let mut totals = Totals::default();
        for &slot in &plan.order {
            totals.add(quantities[slot as usize])?;
        }
        let result = totals.finish(plan.variants.len(), geometry);
        if share {
            self.tree_budget.set(self.tree_budget.get() - walked);
            self.scan_budget -= scanned;
            self.next_image = Some(Box::new((id, plan)));
        }
        Ok(result)
    }
}
