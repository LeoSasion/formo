// SPDX-License-Identifier: GPL-3.0-or-later
//! Scope an ordinal to a particular graph. Only explicit, checked transitions
//! can carry it to another graph. Never recover a reference by nearest point.
use super::{charge, edit, fail, local, Mesh, MeshTopology, Result};
use crate::model::linework::{key, MAX_ITEMS};
use formo_api::{
    Element, ElementKind, ElementMatch, Failure, MeshHandle, Object, Relation, Resolution,
    TopologyChange, TopologyEdit,
};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};
use uuid::Uuid;

const MAX_HISTORY: usize = 64;
const MAX_RELATIONS: usize = 8192;
type Trail = Arc<Vec<TopologyChange>>;

pub(in crate::model) struct Snapshot {
    pub graph: MeshTopology,
    pub history: Trail,
}

fn counts(graph: &MeshTopology) -> [usize; 3] {
    [graph.points.len(), graph.edges.len(), graph.faces.len()]
}

fn digest(data: &[u8]) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, data)
        .simple()
        .to_string()
}

fn indices(buf: &mut Vec<u8>, row: &[usize]) {
    buf.extend((row.len() as u32).to_le_bytes());
    for &v in row {
        buf.extend((v as u32).to_le_bytes());
    }
}

/// Points use their exact stored precision. The encoding is independent of
/// usize width, host endianness, signed zero and JSON number formatting.
fn fingerprint(graph: &MeshTopology) -> String {
    let mut buf = b"formo.graph.1".to_vec();
    indices(&mut buf, &counts(graph));
    for &point in &graph.points {
        for value in key(point) {
            buf.extend(value.to_le_bytes());
        }
    }
    for edge in &graph.edges {
        indices(&mut buf, edge);
    }
    for face in &graph.faces {
        buf.extend((face.len() as u32).to_le_bytes());
        for ring in face {
            indices(&mut buf, ring);
        }
    }
    for flags in [&graph.soft, &graph.hidden, &graph.curved] {
        indices(&mut buf, flags);
    }
    digest(&buf)
}

fn slot(kind: ElementKind) -> usize {
    match kind {
        ElementKind::Vertex => 0,
        ElementKind::Edge => 1,
        ElementKind::Face => 2,
    }
}

fn transition(item: &TopologyChange) -> String {
    let mut buf = b"formo.edit.1".to_vec();
    buf.extend(item.before.as_bytes());
    buf.extend(item.graph.as_bytes());
    indices(&mut buf, &item.input);
    indices(&mut buf, &item.output);
    for r in &item.relations {
        indices(&mut buf, &[slot(r.source.kind), r.source.index]);
        indices(&mut buf, &r.targets);
    }
    if let Some(proof) = &item.fork {
        buf.extend(b"formo.fork.1");
        buf.extend(proof.as_bytes());
    }
    digest(&buf)
}

// Changing a family's first placement can re-key its remaining members.
// Only an explicit, recorded detachment proves an owner transition.
fn fork_proof(from: &MeshHandle, to: &MeshHandle) -> String {
    digest(format!("formo.detach.1/{}/{}/{}", from.owner, to.owner, to.path[0]).as_bytes())
}

pub(in crate::model) fn handle(
    namespace: &str,
    object: &Object,
    path: Option<Vec<String>>,
    stamp: String,
) -> MeshHandle {
    let formo_api::SurfaceTarget { path, owner, .. } =
        surface_target(namespace, object, path, None);
    MeshHandle { path, owner, stamp }
}

pub(in crate::model) fn surface_target(
    namespace: &str,
    object: &Object,
    path: Option<Vec<String>>,
    stamp: Option<String>,
) -> formo_api::SurfaceTarget {
    let path = path.unwrap_or_else(|| vec![object.id.clone()]);
    let (kind, id) = if path.len() > 1 {
        // Nested definitions can have a different private lookup key in each
        // host. Bind the public handle to the persisted occurrence itself.
        ("nested", &object.id)
    } else if let Some(owner) = &object.prototype_id {
        ("component", owner)
    } else {
        ("group", &object.id)
    };
    let scope = if path[0].starts_with("preview:") {
        "preview"
    } else {
        namespace
    };
    let owner = digest(format!("formo.owner.1/{scope}/{kind}/{id}").as_bytes());
    formo_api::SurfaceTarget { path, owner, stamp }
}

fn corrupt() -> Failure {
    Failure::new(
        "topology_history",
        "The topology record does not describe this mesh.",
    )
}

fn valid(item: &TopologyChange) -> bool {
    if item
        .input
        .iter()
        .chain(&item.output)
        .any(|&n| n > MAX_ITEMS)
        || [&item.before, &item.graph, &item.after]
            .into_iter()
            .chain(item.fork.as_ref())
            .any(|s| s.len() != 32 || !s.bytes().all(|v| v.is_ascii_hexdigit()))
    {
        return false;
    }
    let mut seen = HashSet::with_capacity(item.relations.len());
    for r in &item.relations {
        let k = slot(r.source.kind);
        // A boundary span can divide a single edge in two places.
        let limit = if r.source.kind == ElementKind::Edge {
            3
        } else {
            2
        };
        if r.source.index >= item.input[k]
            || !seen.insert(r.source)
            || r.targets.len() > limit
            || r.targets
                .iter()
                .enumerate()
                .any(|(n, &i)| i >= item.output[k] || r.targets[..n].contains(&i))
        {
            return false;
        }
    }
    for (k, kind) in [ElementKind::Vertex, ElementKind::Edge, ElementKind::Face]
        .into_iter()
        .enumerate()
    {
        if (item.output[k]..item.input[k]).any(|index| !seen.contains(&Element { kind, index })) {
            return false;
        }
    }
    item.after == transition(item)
}

fn verify(graph: &MeshTopology, history: &[TopologyChange]) -> Result<()> {
    let Some(last) = history.last() else {
        return Ok(());
    };
    if history.len() > MAX_HISTORY
        || history
            .iter()
            .map(|step| step.relations.len())
            .sum::<usize>()
            > MAX_RELATIONS
        || last.output != counts(graph)
        || last.graph != fingerprint(graph)
        || history
            .windows(2)
            .any(|p| p[0].after != p[1].before || p[0].output != p[1].input)
        || history.iter().any(|step| !valid(step))
    {
        return Err(corrupt());
    }
    Ok(())
}

impl Snapshot {
    pub(in crate::model) fn new(mesh: &Mesh) -> Result<Self> {
        Ok(Self {
            graph: local(mesh)?,
            history: mesh.history().cloned().unwrap_or_default(),
        })
    }

    pub(in crate::model) fn stamp(&self) -> String {
        self.history
            .last()
            .map_or_else(|| fingerprint(&self.graph), |c| c.after.clone())
    }

    #[cfg(feature = "python")]
    pub(in crate::model) fn live(
        graph: MeshTopology,
        history: Vec<TopologyChange>,
    ) -> Result<Self> {
        verify(&graph, &history)?;
        Ok(Self {
            graph,
            history: Arc::new(history),
        })
    }

    #[cfg(feature = "python")]
    pub(in crate::model) fn editable(self) -> Result<Mesh> {
        let mut ids = Vec::new();
        let ne = self.graph.edges.len();
        let mut mesh = Mesh::explicit(self.graph, 1., &mut ids)?;
        if mesh.local().edges != ne || ids.iter().enumerate().any(|(i, &v)| i != usize::from(v)) {
            return fail(
                "topology",
                "The stored edge and vertex order must be complete.",
            );
        }
        mesh.attach_history(self.history);
        Ok(mesh)
    }
}

pub(in crate::model) fn restore(mut mesh: Mesh, history: Vec<TopologyChange>) -> Result<Mesh> {
    if !history.is_empty() {
        verify(&local(&mesh)?, &history)?;
        mesh.attach_history(Arc::new(history));
    }
    Ok(mesh)
}

/// Scaling is an internal topology mutation. It must retain editing
/// controls, even when a raw vertex replacement would be geometrically valid.
pub(in crate::model) enum Mutation {
    Edit(TopologyEdit),
    Scale(crate::model::geometry::Point),
}

impl From<TopologyEdit> for Mutation {
    fn from(edit: TopologyEdit) -> Self {
        Self::Edit(edit)
    }
}

pub(in crate::model) fn apply(
    mesh: &mut Mesh,
    scope: (&str, &Object, Option<Vec<String>>),
    detached_from: Option<&Object>,
    expected: Option<MeshHandle>,
    edit: impl Into<Mutation>,
    scale: f64,
    (budget, attribute_bytes): (&mut usize, &mut usize),
) -> Result<(MeshHandle, TopologyChange, crate::model::attributes::Topics)> {
    if mesh.source().is_some() {
        return fail("curve", "Keep analytic curve sources intact.");
    }
    // Both hosts check the operation's source on the original graph.
    // An unsupported compact pull cannot be made valid with a new handle.
    let mut snapshot = Snapshot::new(mesh)?;
    let edit = edit.into();
    if let Mutation::Edit(ref op) = edit {
        super::check_source(op, mesh.is_explicit(), &snapshot.graph)?;
    }
    charge(&snapshot.graph, budget)?;
    let mut current = handle(scope.0, scope.1, scope.2, snapshot.stamp());
    let previous =
        detached_from.map(|original| handle(scope.0, original, None, current.stamp.clone()));
    if expected
        .as_ref()
        .is_some_and(|h| h != previous.as_ref().unwrap_or(&current))
    {
        return fail(
            "conflict",
            "Read the current topology and check the element again.",
        );
    }
    let input = counts(&snapshot.graph);
    let (edit, mut deformation) = match edit {
        Mutation::Edit(op) => (op, None),
        Mutation::Scale(factors) => {
            let proof = super::scaling::Guard::read(
                &super::connectivity::SurfaceGraph::read(&snapshot.graph)?,
                Some(factors),
                mesh.attributes(),
            )?;
            let positions = snapshot
                .graph
                .points
                .iter()
                .enumerate()
                .map(|(vertex, p)| formo_api::VertexPosition {
                    vertex,
                    point: std::array::from_fn(|i| p[i] * factors[i]),
                })
                .collect();
            (TopologyEdit::MoveVertices { positions }, Some(proof))
        }
    };
    // Only an explicit graph has already passed construction, first-use
    // ordering and all face/triangle checks. A primitive still has to become
    // explicit before it can store a topology edit history.
    let keep_shape = mesh.is_explicit() && matches!(edit, TopologyEdit::SetAttributes { .. });
    let mut attrs = mesh.attributes().cloned().unwrap_or_default();
    let mut retained = if mesh.is_explicit()
        && matches!(
            edit,
            TopologyEdit::CutFace { .. }
                | TopologyEdit::CutAcross { .. }
                | TopologyEdit::SplitFace { .. }
                | TopologyEdit::InsetLoop { .. }
                | TopologyEdit::InsetRectangle { .. }
        ) {
        super::opening::graph_controls(&snapshot.graph)?
    } else {
        Default::default()
    };
    let mut relations = edit::apply(
        &mut snapshot.graph,
        edit,
        scale,
        &mut attrs,
        &mut retained,
        &mut deformation,
    )?;
    if !attrs.is_empty() {
        let bytes = crate::model::attributes::check(
            &attrs,
            snapshot.graph.edges.len(),
            snapshot.graph.faces.len(),
        )?;
        crate::model::attributes::charge(attribute_bytes, bytes)?;
    }
    let mut ids = Vec::new();
    let rebuilt = if keep_shape {
        None
    } else {
        Some(Mesh::explicit(snapshot.graph, 1., &mut ids)?)
    };
    // Edits append vertices or compact retired rows in original order.
    // Compose compaction with the builder's first-use permutation once.
    let retired: HashSet<_> = relations
        .iter()
        .filter(|r| r.source.kind == ElementKind::Vertex && r.targets.is_empty())
        .map(|r| r.source.index)
        .collect();
    let kept = (0..input[0]).filter(|i| retired.is_empty() || !retired.contains(i));
    for (index, &id) in kept.zip(&ids) {
        if index != usize::from(id) {
            relations.push(Relation {
                source: Element {
                    kind: ElementKind::Vertex,
                    index,
                },
                targets: vec![usize::from(id)],
            });
        }
    }
    if relations.len() > MAX_RELATIONS || relations.len() > *budget {
        return fail("limit", "This edit changes too many element references.");
    }
    *budget -= relations.len();
    let (graph, output) = if let Some(updated) = &rebuilt {
        let graph = local(updated)?;
        // Inset and sweep edges are completed by the explicit builder.
        // Check the same final graph that will be used for the next pick.
        retained.check(&graph, &attrs)?;
        if let Some(proof) = deformation {
            proof.check(&graph, &attrs)?;
        }
        (fingerprint(&graph), counts(&graph))
    } else {
        // An imported trail was verified against this graph. Without a
        // trail, the handle itself already contains its fingerprint.
        let digest = snapshot
            .history
            .last()
            .map_or(&current.stamp, |last| &last.graph);
        (digest.clone(), input)
    };
    let mut change = TopologyChange {
        fork: previous
            .filter(|old| old.owner != current.owner)
            .map(|old| fork_proof(&old, &current)),
        before: current.stamp,
        after: String::new(),
        graph,
        input,
        output,
        relations,
    };
    change.after = transition(&change);
    current.stamp = change.after.clone();
    let mut room = MAX_RELATIONS - change.relations.len();
    let mut retained = 0;
    for prior in snapshot.history.iter().rev().take(MAX_HISTORY - 1) {
        let Some(left) = room.checked_sub(prior.relations.len()) else {
            break;
        };
        room = left;
        retained += 1;
    }
    let mut history = Vec::with_capacity(retained + 1);
    history.extend_from_slice(&snapshot.history[snapshot.history.len() - retained..]);
    history.push(change.clone());
    let topics = crate::model::attributes::Topics::between(mesh.attributes(), &attrs);
    if let Some(updated) = rebuilt {
        *mesh = updated;
    }
    mesh.attach_history(Arc::new(history));
    mesh.set_attributes(attrs);
    Ok((current, change, topics))
}

/// Compose only changes produced in this batch. File history may already
/// contain older permutations and may truncate before the recipe ends.
pub(in crate::model) fn transfer_vertices(
    map: &mut Arc<Vec<u16>>,
    change: &TopologyChange,
) -> Result<()> {
    let n = change.input[0];
    let invalid = || {
        Failure::new(
            "protected_mesh",
            "Cannot transfer dimension vertices uniquely.",
        )
    };
    let mut step: Vec<_> = (0..n).map(|i| i as u16).collect();
    for link in &change.relations {
        if link.source.kind == ElementKind::Vertex {
            // A retired corner has no successor. Only a hold on that
            // actual corner must fail, even with a later edit or fork.
            *step.get_mut(link.source.index).ok_or_else(invalid)? = match link.targets.as_slice() {
                [] => u16::MAX,
                &[v] if v < MAX_ITEMS => v as u16,
                _ => return Err(invalid()),
            };
        }
    }
    let mut seen = vec![false; change.output[0]];
    for &v in &step {
        if v == u16::MAX {
            continue;
        }
        let used = seen.get_mut(usize::from(v)).ok_or_else(invalid)?;
        if std::mem::replace(used, true) {
            return Err(invalid());
        }
    }
    if map.is_empty() {
        *map = Arc::new(step);
    } else {
        for v in Arc::make_mut(map) {
            if *v != u16::MAX {
                *v = *step.get(usize::from(*v)).ok_or_else(invalid)?;
            }
        }
    }
    Ok(())
}

pub(in crate::model) fn resolve(
    current: &MeshHandle,
    snapshot: &Snapshot,
    from: &MeshHandle,
    elements: Vec<Element>,
) -> Result<Vec<ElementMatch>> {
    use std::collections::HashMap;
    let trail = &snapshot.history;
    let first = if from.path != current.path {
        None
    } else if from.stamp == current.stamp {
        (from.owner == current.owner).then_some(trail.len())
    } else {
        trail
            .iter()
            .position(|c| c.before == from.stamp)
            .filter(|&start| {
                if from.owner == current.owner {
                    return true;
                }
                if current.path.len() != 1 {
                    return false;
                }
                let proof = fork_proof(from, current);
                trail[start..]
                    .iter()
                    .any(|c| c.fork.as_ref() == Some(&proof))
            })
    };
    let Some(start) = first else {
        return Ok(elements
            .into_iter()
            .map(|source| ElementMatch {
                source,
                state: Resolution::Stale,
                targets: Vec::new(),
            })
            .collect());
    };
    let sizes = trail
        .get(start)
        .map_or_else(|| counts(&snapshot.graph), |c| c.input);
    let mut rows: Vec<_> = elements
        .into_iter()
        .map(|source| {
            if source.index >= sizes[slot(source.kind)] {
                ElementMatch {
                    source,
                    state: Resolution::Stale,
                    targets: Vec::new(),
                }
            } else {
                ElementMatch {
                    source,
                    state: Resolution::Unique,
                    targets: vec![source.index],
                }
            }
        })
        .collect();
    for item in &trail[start..] {
        if item.relations.is_empty() {
            continue;
        }
        let map: HashMap<_, _> = item
            .relations
            .iter()
            .map(|r| (r.source, &r.targets))
            .collect();
        let mut remaining = MAX_RELATIONS;
        for row in &mut rows {
            if row.targets.is_empty() {
                continue;
            }
            let mut next = BTreeSet::new();
            for &index in &row.targets {
                if let Some(targets) = map.get(&Element {
                    kind: row.source.kind,
                    index,
                }) {
                    next.extend(targets.iter().copied());
                } else {
                    next.insert(index);
                }
            }
            if next.len() > remaining {
                return fail("limit", "Resolve fewer ambiguous elements.");
            }
            remaining -= next.len();
            row.targets = next.into_iter().collect();
            row.state = match row.targets.len() {
                0 => Resolution::Removed,
                1 => Resolution::Unique,
                _ => Resolution::Ambiguous,
            };
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod vertex_transfer_tests {
    use super::*;

    fn split() -> TopologyChange {
        TopologyChange {
            input: [3, 2, 0],
            output: [4, 3, 0],
            relations: vec![
                Relation {
                    source: Element {
                        kind: ElementKind::Edge,
                        index: 0,
                    },
                    targets: vec![0, 2],
                },
                Relation {
                    source: Element {
                        kind: ElementKind::Vertex,
                        index: 1,
                    },
                    targets: vec![2],
                },
                Relation {
                    source: Element {
                        kind: ElementKind::Vertex,
                        index: 2,
                    },
                    targets: vec![3],
                },
            ],
            before: String::new(),
            after: String::new(),
            graph: String::new(),
            fork: None,
        }
    }

    #[test]
    fn compose_uses_the_last_ordinal_and_keeps_the_sibling_map() {
        let mut a = Arc::default();
        transfer_vertices(&mut a, &split()).unwrap();
        let b = a.clone();
        let mut next = split();
        next.input = next.output;
        next.output[0] += 1;
        next.relations[1].source.index = 3;
        next.relations[1].targets = vec![4];
        transfer_vertices(&mut a, &next).unwrap();
        assert_eq!(&*a, &[0, 3, 4]);
        assert_eq!(&*b, &[0, 2, 3]);
    }

    #[test]
    fn a_retired_vertex_cannot_be_reassigned_to_a_later_insertion() {
        let mut map = Arc::default();
        let mut change = split();
        change.relations[1].targets.clear();
        transfer_vertices(&mut map, &change).unwrap();
        assert_eq!(&*map, &[0, u16::MAX, 3]);
        change.input[0] = 4;
        change.output[0] = 5;
        change.relations[2].source.index = 3;
        change.relations[2].targets = vec![4];
        transfer_vertices(&mut map, &change).unwrap();
        assert_eq!(&*map, &[0, u16::MAX, 4]);
    }

    #[test]
    fn reject_ambiguous_merged_and_unknown_destinations() {
        for targets in [vec![1, 2], vec![0], vec![4], vec![usize::from(u16::MAX)]] {
            let mut change = split();
            change.relations[1].targets = targets;
            let mut map = Arc::default();
            assert_eq!(
                transfer_vertices(&mut map, &change).unwrap_err().code,
                "protected_mesh"
            );
            assert!(map.is_empty());
        }
    }
}
