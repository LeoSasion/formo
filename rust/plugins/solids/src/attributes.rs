// SPDX-License-Identifier: GPL-3.0-or-later
//! Group explicit subelement assignments by name, once per source mesh.
use super::{Selection, ENTRIES};
use formo_plugin_api::{
    Capability, Context, Entry, Extension, ExtensionResult, Failure, MeshHandle, MeshProperties,
    Next, Outcome, Snapshot, Step,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, JsonSchema)]
struct Occurrence {
    handle: MeshHandle,
    /// Index in this report's definitions, never a persistent identifier.
    definition: usize,
}

#[derive(Serialize, JsonSchema)]
struct Uses {
    name: String,
    /// Original element indices at source_revision.
    indices: Vec<usize>,
}

#[derive(Serialize, JsonSchema)]
struct Assignments {
    attributed_edges: usize,
    attributed_faces: usize,
    edge_materials: Vec<Uses>,
    front_materials: Vec<Uses>,
    back_materials: Vec<Uses>,
    edge_layers: Vec<Uses>,
    face_layers: Vec<Uses>,
    hidden_edges: Vec<usize>,
    hidden_faces: Vec<usize>,
    double_sided_faces: Vec<usize>,
    protected_edges: Vec<usize>,
    protected_faces: Vec<usize>,
}

#[derive(Serialize, JsonSchema)]
pub struct Report {
    instances: Vec<Occurrence>,
    definitions: Vec<Assignments>,
}

#[derive(Default)]
struct Names(BTreeMap<String, Vec<usize>>);

impl Names {
    fn add(&mut self, name: Option<String>, index: usize) {
        if let Some(name) = name {
            self.0.entry(name).or_default().push(index);
        }
    }

    fn finish(self) -> Vec<Uses> {
        self.0
            .into_iter()
            .map(|(name, indices)| Uses { name, indices })
            .collect()
    }
}

fn malformed() -> Failure {
    Failure::new("topology", "Mesh attributes do not match the source graph.")
}

fn collect(mesh: MeshProperties) -> Result<Assignments, Failure> {
    let attrs = mesh.attributes;
    // Sparse rows are strictly ordered. Validate the join without allocating
    // a marker for every unpainted element in a large source mesh.
    if !attrs.edges.is_sorted_by(|a, b| a.edge < b.edge)
        || !attrs.faces.is_sorted_by(|a, b| a.face < b.face)
        || attrs
            .edges
            .last()
            .is_some_and(|a| a.edge >= mesh.edge_count)
        || attrs
            .faces
            .last()
            .is_some_and(|a| a.face >= mesh.face_count)
        || !mesh.hidden.is_sorted_by(|a, b| a < b)
        || mesh.hidden.last().is_some_and(|&i| i >= mesh.edge_count)
    {
        return Err(malformed());
    }
    let (mut edge_materials, mut edge_layers) = (Names::default(), Names::default());
    let (mut front, mut back, mut face_layers) =
        (Names::default(), Names::default(), Names::default());
    let (mut protected_edges, mut protected_faces) = (Vec::new(), Vec::new());
    let (mut hidden_faces, mut double_sided_faces) = (Vec::new(), Vec::new());
    let attributed_edges = attrs.edges.len();
    let attributed_faces = attrs.faces.len();
    for row in attrs.edges {
        let i = row.edge;
        edge_materials.add(row.material, i);
        edge_layers.add(row.layer, i);
        if row.protected {
            protected_edges.push(i);
        }
    }
    for row in attrs.faces {
        let i = row.face;
        front.add(row.material, i);
        back.add(row.back_material, i);
        face_layers.add(row.layer, i);
        if row.protected {
            protected_faces.push(i);
        }
        if row.hidden {
            hidden_faces.push(i);
        }
        if row.double_sided {
            double_sided_faces.push(i);
        }
    }
    Ok(Assignments {
        attributed_edges,
        attributed_faces,
        edge_materials: edge_materials.finish(),
        front_materials: front.finish(),
        back_materials: back.finish(),
        edge_layers: edge_layers.finish(),
        face_layers: face_layers.finish(),
        hidden_edges: mesh.hidden,
        hidden_faces,
        double_sided_faces,
        protected_edges,
        protected_faces,
    })
}

pub struct Attributes;
impl Extension for Attributes {
    type Arguments = Selection;
    type State = ();
    type Output = Report;
    const NAME: &'static str = "attributes";
    const DESCRIPTION: &'static str = "Group explicit edge and front/back face materials, layers and flags by source definition. Up to 1024 attributed edges and faces. Indices refer to source_revision. Selection filters use metres.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead];

    fn start(_: Context, args: Selection) -> ExtensionResult<Self> {
        Ok(Next::read(
            vec![Step::ReadMeshAttributes {
                targets: args.targets,
            }],
            (),
        ))
    }

    fn resume(_: Context, _: (), mut snapshot: Snapshot) -> ExtensionResult<Self> {
        let Some(Outcome::MeshProperties {
            instances,
            definitions,
        }) = snapshot.results.pop()
        else {
            return Err(malformed());
        };
        if instances
            .iter()
            .any(|item| item.definition >= definitions.len())
        {
            return Err(malformed());
        }
        // Bound the expansion into per-name indices independently of the
        // host's byte and fuel budgets. Shared placements consume no extra rows.
        if definitions
            .iter()
            .map(|d| d.attributes.edges.len() + d.attributes.faces.len())
            .sum::<usize>()
            > 1024
        {
            return Err(Failure::new(
                "limit",
                "Select up to 1024 attributed edges and faces across distinct definitions.",
            ));
        }
        let instances = instances
            .into_iter()
            .map(|item| Occurrence {
                handle: item.handle,
                definition: item.definition,
            })
            .collect();
        let definitions = definitions
            .into_iter()
            .map(collect)
            .collect::<Result<_, _>>()?;
        Ok(Next::report(Report {
            instances,
            definitions,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_plugin_api::{Action, EdgeAttributes, FaceAttributes, PreviewTargets, Target};

    #[test]
    fn all_entries_ask_for_exactly_one_scoped_read() {
        let spec = Attributes::spec();
        assert_eq!(spec.permissions, [Capability::ModelRead]);
        for entry in [Entry::Workbench, Entry::Cli, Entry::Mcp] {
            let args = Selection {
                targets: PreviewTargets::Items(vec![Target::Id { id: "panel".into() }]),
            };
            let context = Context {
                entry,
                action: Action::Query,
            };
            let Next::Read { recipe, .. } = Attributes::start(context, args).unwrap() else {
                panic!("Expected the scoped mesh read");
            };
            assert!(spec.permits(entry, &recipe));
            assert!(matches!(recipe.steps.as_slice(),
                [Step::ReadMeshAttributes { targets: PreviewTargets::Items(items) }]
                if matches!(items.as_slice(), [Target::Id {id}] if id == "panel")));
        }
    }

    #[test]
    fn protected_rows_keep_their_original_indices_and_require_an_ordered_join() {
        let mut mesh = MeshProperties {
            edge_count: 3,
            face_count: 1,
            hidden: vec![1],
            attributes: formo_plugin_api::MeshAttributes {
                edges: vec![EdgeAttributes {
                    edge: 2,
                    protected: true,
                    ..Default::default()
                }],
                faces: vec![FaceAttributes {
                    face: 0,
                    protected: true,
                    ..Default::default()
                }],
            },
            ..Default::default()
        };
        let report = collect(mesh.clone()).unwrap();
        assert_eq!(report.protected_edges, [2]);
        assert_eq!(report.protected_faces, [0]);
        assert_eq!(report.hidden_edges, [1]);
        mesh.hidden.push(3);
        assert!(collect(mesh.clone()).is_err());
        mesh.hidden.clear();
        mesh.attributes.edges.push(mesh.attributes.edges[0].clone());
        assert!(collect(mesh.clone()).is_err());
        mesh.attributes.edges.clear();
        mesh.attributes.faces[0].face = 1;
        assert!(collect(mesh).is_err());
    }
}
