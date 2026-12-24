// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, Batch, Creation, Host, Mesh, Outcome, Result};
use crate::model::{attributes, hierarchy::Container, topology};
use formo_api::SolidOperation as Op;

impl<H: Host> Batch<'_, H> {
    pub(super) fn solid_tools(&mut self, op: Op, ids: Vec<String>) -> Result<Outcome> {
        if !(2..=formo_api::MAX_REMOVALS).contains(&ids.len())
            || (matches!(op, Op::Split | Op::Trim | Op::Subtract) && ids.len() != 2)
        {
            return fail(
                "solid_count",
                "Choose two solids for a cut or split and at least two for a union or intersection.",
            );
        }
        self.check_distinct_roots(&ids)?;
        let mut left = self.topology_left;
        let plan = self.host.solid_plan(
            ids,
            op,
            |item, mesh| {
                self.control.check()?;
                if !self.allowed(&item.into()) {
                    return fail(
                        "locked",
                        "Keep hidden, locked or protected members in place.",
                    );
                }
                self.check_mesh_labels(mesh)
            },
            &mut left,
        )?;
        self.topology_left = left;
        let results = topology::solids::apply(op, plan.inputs, || self.control.check())?;
        let mut created = Vec::new();
        for (layer, solid) in results {
            let (graph, attrs) = solid.store(plan.base)?;
            topology::charge(&graph, &mut self.topology_left)?;
            let mut mesh = Mesh::explicit(graph, 1., &mut Vec::new())?;
            let local = mesh.local();
            self.charge_copies(&local, 1)?;
            let cost = attributes::check(&attrs, local.edges, local.faces)?;
            attributes::charge(&mut self.attribute_bytes, cost)?;
            self.patch
                .attribute_topics
                .include(attributes::Topics::between(None, &attrs));
            mesh.set_attributes(attrs);
            self.check_mesh_labels(&mesh)?;
            let id = self.new_root_id(None)?;
            let label = match op {
                Op::OuterShell => "Outer Shell",
                Op::Union => "Union",
                Op::Subtract => "Subtract",
                Op::Trim => "Trim",
                Op::Intersect => "Intersection",
                Op::Split => "Split",
            };
            let mut root = self.placement_record(id.clone(), None, [0.; 3], label, None)?;
            root.translation = Some(plan.base);
            root.layer = plan.layers[layer].clone();
            root.child_count = 1;
            let child = self.child_id()?;
            let mut object = self.placement_record(child, None, [0.; 3], "Solid", None)?;
            object.layer = None;
            super::placed(mesh.extent(), plan.base, Default::default())?;
            self.add_root(Creation {
                object: root,
                mesh: None,
                container: Some(Box::new(Container {
                    terrain: None,
                    text: None,
                    source: None,
                    children: vec![Creation {
                        object,
                        mesh: Some(mesh),
                        container: None,
                    }],
                })),
            });
            created.push(id);
        }
        self.patch.attribute_topics.include(plan.removal.topics);
        let removed = plan.removal.ids.clone();
        self.patch.removal = Some(Box::new(plan.removal));
        Ok(Outcome::Solids { removed, created })
    }
}
