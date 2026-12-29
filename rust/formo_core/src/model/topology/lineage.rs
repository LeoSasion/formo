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
    pub segmented: bool,
    pub circular_panel: Option<usize>,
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
fn fingerprint(graph: &MeshTopology, roles: Option<&[u8]>) -> String {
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
    if let Some(roles) = roles {
        buf.extend(b"formo.wire.1");
        buf.extend(roles);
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
        // A terrain stroke may cross the same original triangle repeatedly.
        // Extra targets must be new rows, with the original retained first.
        let extended = r.targets.len() > limit
            && r.source.kind != ElementKind::Vertex
            && r.targets.len() <= 32
            && r.targets[0] == r.source.index
            && r.targets[1..].iter().all(|&i| i >= item.input[k])
            && r.targets[1..].windows(2).all(|w| w[0] < w[1]);
        if r.source.index >= item.input[k]
            || !seen.insert(r.source)
            || r.targets.len() > limit && !extended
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

fn verify(graph: &MeshTopology, history: &[TopologyChange], roles: Option<&[u8]>) -> Result<()> {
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
        || last.graph != fingerprint(graph, roles)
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
            segmented: mesh.wire_roles().is_some(),
            circular_panel: mesh.wire_roles().and_then(|_| super::circular::panel(&mesh.wire())),
            history: mesh.history().cloned().unwrap_or_default(),
        })
    }

    pub(in crate::model) fn stamp(&self) -> String {
        self.history
            .last()
            .map_or_else(|| fingerprint(&self.graph, None), |c| c.after.clone())
    }

    #[cfg(feature = "python")]
    pub(in crate::model) fn live(
        graph: MeshTopology,
        history: Vec<TopologyChange>,
    ) -> Result<Self> {
        verify(&graph, &history, None)?;
        Ok(Self {
            graph,
            history: Arc::new(history),
            segmented: false,
            circular_panel: None,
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

/// Filtering preserves edge order. On a divided sheet a selected panel
/// carries only its own part of a run. Prove the complete source first.
/// A free segment or the side of a raised arc is never enough.
pub(super) fn filtered_roles(
    graph: &MeshTopology,
    source: &[u8],
    changes: &[Relation],
    copy: bool,
    original: Option<&Mesh>,
    mut retained: Option<&mut Vec<u8>>,
) -> Result<Option<Vec<u8>>> {
    let mut kept = vec![true; source.len()];
    for r in changes {
        if r.source.kind == ElementKind::Edge && r.targets.is_empty() {
            kept[r.source.index] = false;
        }
    }
    let mut partial = Vec::new();
    let mut roles = Vec::with_capacity(graph.edges.len());
    let mut next = 0u8;
    let mut i = 0;
    while i < source.len() {
        let slot = source[i];
        if slot == 0 {
            if kept[i] {
                roles.push(0);
            }
            i += 1;
            continue;
        }
        let len = source[i..].iter().take_while(|&&s| s == slot).count();
        let span = &kept[i..i + len];
        let n = span.iter().filter(|&&v| v).count();
        if n != 0 && n != len {
            let invalid = || {
                Failure::new(
                    "curve_selection",
                    "Keep each selected curve or panel boundary complete.",
                )
            };
            let start = span.iter().position(|&v| v).ok_or_else(invalid)?;
            if !copy || span[start..start + n].contains(&false) {
                return Err(invalid());
            }
            partial.push((i..i + len, i + start..i + start + n));
        }
        if n != 0 {
            next += 1;
            if let Some(r) = &mut retained {
                r.push(slot);
            }
            if !copy && retained.is_none() && next != slot {
                return fail("protected_curve", "The edit would renumber another curve.");
            }
            roles.resize(roles.len() + n, next);
        }
        i += len;
    }
    if !partial.is_empty() {
        let invalid = || {
            Failure::new(
                "curve_selection",
                "Keep each selected curve or panel boundary complete.",
            )
        };
        let sheet = local(original.ok_or_else(invalid)?)?;
        let g = super::connectivity::SurfaceGraph::read(&sheet)?;
        let mut selected = vec![true; sheet.faces.len()];
        for r in changes {
            if r.source.kind == ElementKind::Face && r.targets.is_empty() {
                selected[r.source.index] = false;
            }
        }
        for (run, mut span) in partial {
            edit::verify_divided_run(&g, run).map_err(|_| invalid())?;
            if span.any(|e| !g.uses[e].iter().any(|&k| selected[g.corners.at(k).face])) {
                return Err(invalid());
            }
        }
    }
    if roles.len() != graph.edges.len()
        || roles
            .iter()
            .enumerate()
            .filter_map(|(i, &r)| (r != 0).then_some(i))
            .ne(graph.curved.iter().copied())
    {
        return Err(corrupt());
    }
    Ok((next != 0).then_some(roles))
}

pub(in crate::model) fn copied_wire(
    mut graph: MeshTopology,
    source: &[u8],
    changes: &[Relation],
    original: Option<&Mesh>,
    slots: &mut Vec<u8>,
) -> Result<Mesh> {
    let roles = filtered_roles(&graph, source, changes, true, original, Some(slots))?;
    graph.curved.clear();
    let mut mesh = Mesh::explicit(graph, 1., &mut Vec::new())?;
    let Some(roles) = roles else {
        return Ok(mesh);
    };
    mesh.tag_wire(roles)?;
    created_curve(mesh)
}

pub(in crate::model) fn copied_circle(
    mut graph: MeshTopology,
    radial: crate::model::geometry::Radial,
) -> Result<Mesh> {
    graph.curved.clear();
    let mut mesh = Mesh::explicit(graph, 1., &mut Vec::new())?;
    mesh.tag_wire_circle(radial)?;
    created_curve(mesh)
}

// A copy gets a fresh definition with no history from its previous owner.
fn created_curve(mut mesh: Mesh) -> Result<Mesh> {
    let stored = local(&mesh)?;
    let mut created = TopologyChange {
        fork: None,
        before: fingerprint(&MeshTopology::default(), None),
        after: String::new(),
        graph: fingerprint(&stored, mesh.wire_roles()),
        input: [0; 3],
        output: counts(&stored),
        relations: Vec::new(),
    };
    created.after = transition(&created);
    mesh.attach_history(Arc::new(vec![created]));
    Ok(mesh)
}

pub(in crate::model) fn restore(mut mesh: Mesh, history: Vec<TopologyChange>) -> Result<Mesh> {
    if !history.is_empty() {
        verify(&local(&mesh)?, &history, mesh.wire_roles())?;
        mesh.attach_history(Arc::new(history));
    }
    Ok(mesh)
}

/// Compact extrusion stores rim/rim/wall triples. The explicit circular
/// pull contract uses two ordered rims followed by the wall seams. Publish
/// the permutation and apply it to every edge attachment in the same edit.
fn order_radial_edges(
    graph: &mut MeshTopology,
    attrs: &mut formo_api::MeshAttributes,
    roles: &mut [u8],
    n: usize,
) -> Result<Vec<Relation>> {
    if graph.edges.len() != 3 * n
        || !graph.hidden.is_empty()
        || roles.len() != 3 * n
        || roles.chunks_exact(3).any(|triple| triple != [1, 2, 0])
    {
        return Err(corrupt());
    }
    let target = |i: usize| (i % 3) * n + i / 3;
    let mut changes = Vec::new();
    let old = graph.edges.clone();
    for (i, edge) in old.into_iter().enumerate() {
        let j = target(i);
        graph.edges[j] = edge;
        roles[j] = [1, 2, 0][i % 3];
        if j != i {
            changes.push(Relation {
                source: Element {
                    kind: ElementKind::Edge,
                    index: i,
                },
                targets: vec![j],
            });
        }
    }
    for i in &mut graph.soft {
        *i = target(*i);
    }
    for row in &mut attrs.edges {
        row.edge = target(row.edge);
    }
    attrs.edges.sort_unstable_by_key(|row| row.edge);
    Ok(changes)
}

/// Scaling is an internal topology mutation. It must retain editing
/// controls, even when a raw vertex replacement would be geometrically valid.
pub(in crate::model) enum Mutation {
    Edit(TopologyEdit),
    Scale(crate::model::geometry::Point),
    Join(Box<super::join::Plan>),
    Imprint(edit::imprint::Cut),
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
    limits: (&mut usize, &mut usize),
) -> Result<(MeshHandle, TopologyChange, crate::model::attributes::Topics)> {
    apply_tracked(
        mesh,
        scope,
        detached_from,
        expected,
        edit,
        scale,
        limits,
        None,
    )
}

// The desktop and model API express travel in metres of the picked
// occurrence. Only the definition edit uses local distances.
fn occurrence_distance(
    object: &Object,
    mesh: &Mesh,
    graph: &MeshTopology,
    edit: &mut Mutation,
) -> Result<()> {
    let Some(scale) = object.instance_scale.as_deref() else {
        return Ok(());
    };
    let frame = crate::model::geometry::Orientation::from(object).linear();
    let Mutation::Edit(op) = edit else {
        return Ok(());
    };
    let unavailable = || {
        Failure::new(
            "shared_geometry",
            "Choose an unscaled occurrence for this edit.",
        )
    };
    match op {
        TopologyEdit::PullFace { face, distance, .. } => {
            if *face >= graph.faces.len() {
                return Err(unavailable());
            }
            let axis = super::pull_target(graph, *face, true)?.axis;
            *distance /= frame.axis_travel(axis).1;
        }
        TopologyEdit::MoveOpeningEdge { edge, distance } => {
            let controls = super::opening::edit_controls(&mesh.wire(), mesh.attributes());
            let rim = controls
                .opening
                .as_ref()
                .and_then(|o| o.rims.iter().find(|rim| rim.edges.contains(edge)))
                .ok_or_else(unavailable)?;
            *distance /= frame.axis_travel(rim.outward).1;
        }
        TopologyEdit::MovePartitionEdge { edge, distance } => {
            let controls = super::opening::edit_controls(&mesh.wire(), mesh.attributes());
            let seam = controls
                .dividers
                .available
                .iter()
                .find(|s| s.edges.iter().any(|e| e.0 == *edge))
                .ok_or_else(unavailable)?;
            *distance /= frame.axis_travel(seam.direction).1;
        }
        TopologyEdit::RoundCorner { edges, distance, .. } => {
            let [a, b] = *edges;
            let first = graph.edges.get(a).ok_or_else(unavailable)?;
            let second = graph.edges.get(b).ok_or_else(unavailable)?;
            let joint = *first.iter().find(|&i| second.contains(i)).ok_or_else(unavailable)?;
            let ends = [first, second].map(|&[p, q]| graph.points[if p == joint { q } else { p }]);
            *distance /= super::bevel::fillet_scale(frame, graph.points[joint], ends)
                .ok_or_else(unavailable)?;
        }
        TopologyEdit::OffsetFace { distance, .. } => {
            if scale[0] != scale[1] || scale[0] != scale[2] {
                return Err(unavailable());
            }
            *distance /= scale[0];
        }
        TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. } | TopologyEdit::RotateWithin { .. }
            if scale[0] != scale[1] || scale[0] != scale[2] =>
        {
            return Err(unavailable());
        }
        _ => {}
    }
    Ok(())
}

pub(in crate::model) fn apply_tracked(
    mesh: &mut Mesh,
    scope: (&str, &Object, Option<Vec<String>>),
    detached_from: Option<&Object>,
    expected: Option<MeshHandle>,
    edit: impl Into<Mutation>,
    scale: f64,
    limits: (&mut usize, &mut usize),
    tracking: Option<&mut std::collections::BTreeMap<String, Vec<u8>>>,
) -> Result<(MeshHandle, TopologyChange, crate::model::attributes::Topics)> {
    apply_for_placements(
        mesh, scope, detached_from, expected, edit, scale, limits, tracking, false,
    )
}

// Only the picked occurrence supplies paint for sampling. A change to
// winding must preserve finishes on every affected occurrence.
pub(in crate::model) fn apply_for_placements(
    mesh: &mut Mesh,
    scope: (&str, &Object, Option<Vec<String>>),
    detached_from: Option<&Object>,
    expected: Option<MeshHandle>,
    edit: impl Into<Mutation>,
    scale: f64,
    (budget, attribute_bytes): (&mut usize, &mut usize),
    tracking: Option<&mut std::collections::BTreeMap<String, Vec<u8>>>,
    other_owner_paint: bool,
) -> Result<(MeshHandle, TopologyChange, crate::model::attributes::Topics)> {
    let edit = edit.into();
    let painting = matches!(
        edit,
        Mutation::Edit(
            TopologyEdit::SetAttributes { .. }
                | TopologyEdit::PositionTexture { .. }
                | TopologyEdit::PaintSample { .. }
        )
    );
    let rounding = match &edit {
        Mutation::Edit(TopologyEdit::RoundCorner { segments, .. }) => Some(*segments),
        _ => None,
    };
    let round_pull = mesh.radial().filter(|_| {
        mesh.is_explicit() && matches!(&edit, Mutation::Edit(TopologyEdit::PullFace { .. }))
    });
    let round_style = match &edit {
        Mutation::Edit(TopologyEdit::StyleEdges {
            edges,
            style: formo_api::EdgeStyle::Restore | formo_api::EdgeStyle::Soften,
        }) => mesh.radial().filter(|r| {
            let wire = mesh.wire();
            r.smooth && r.height != 0. && edges.iter().all(|&i| wire.edge_roles.get(i) == Some(&0))
        }),
        _ => None,
    };
    let round_wall = round_pull.or(round_style);
    let inset_circle = matches!(&edit, Mutation::Edit(TopologyEdit::InsetCircle { .. }));
    let closed = mesh.wire_roles()
        .is_some_and(|r| super::circular::closed(&mesh.wire().edges, r));
    let cut_circle = closed && matches!(&edit,
        Mutation::Edit(TopologyEdit::PullFace { face, keep_base: false, .. })
        if super::circular::panel(&mesh.wire()) == Some(*face));
    let linked_move = matches!(
        &edit,
        Mutation::Edit(
            TopologyEdit::MoveElement { .. }
                | TopologyEdit::MoveElements { .. }
                | TopologyEdit::MoveWithFolds { .. }
                | TopologyEdit::MoveConnected { .. }
        )
    );
    if closed && !painting && !cut_circle && !linked_move {
        return fail("curve", "Keep the circular rims and their connecting faces intact.");
    }
    let circle_edit = inset_circle || cut_circle || (closed && linked_move);
    if circle_edit && tracking.is_none() {
        return fail("unsupported_host", "Use a document that preserves circular edge bindings.");
    }
    if circle_edit
        && (expected.is_none()
            || scope.1.prototype_id.is_some()
            || detached_from.is_some()
            || scope.1.instance_scale.is_some()
            || scope.2.is_some()
            || mesh.has_hidden_elements()
            || mesh.attributes().is_some_and(|a| {
                a.faces.iter().any(|f| f.protected) || a.edges.iter().any(|e| e.protected)
            }))
    {
        return fail(
            "conflict",
            "Pick an independent, visible plate on the current revision.",
        );
    }
    let arc_face = match &edit {
        Mutation::Edit(TopologyEdit::PullFace { face, distance, .. })
            if !closed && (mesh.wire_roles().is_some() || round_pull.is_some()) =>
        {
            Some((*face, *distance))
        }
        _ => None,
    };
    // Both a reviewed face erase and a matching group detachment keep the rim.
    // Dispatch binds a detachment to the same rows and handle.
    let wire_circle = mesh.radial().filter(|r| {
        r.smooth
            && r.height == 0.
            && expected.is_some()
            && scope.1.prototype_id.is_none()
            && detached_from.is_none()
            && matches!(&edit,Mutation::Edit(TopologyEdit::EraseElements{elements,..})
            if matches!(elements.as_slice(),[Element{kind:ElementKind::Face,index:0}]))
    });
    let disk = match &edit {
        Mutation::Join(plan) => plan.disk,
        Mutation::Edit(TopologyEdit::EraseElements {
            elements,
            keep_shared: true,
        }) if expected.is_some() && scope.1.prototype_id.is_none() && detached_from.is_none() => {
            mesh.radial().filter(|r| {
                r.smooth
                    && r.height == 0.
                    && elements.len() == r.sides as usize
                    && elements.iter().all(|e| e.kind == ElementKind::Edge)
            })
        }
        _ => None,
    };
    let mut crossing = match &edit {
        Mutation::Join(p) => p.crossing,
        Mutation::Edit(TopologyEdit::Revolve { .. }) => mesh.crossing(),
        _ => None,
    };
    let equator = match &edit {
        Mutation::Join(p) => p.equator.as_ref().map(|q| q.profile),
        _ => None,
    };
    let section_circle = if equator.is_some() {
        mesh.section_circle()
    } else {
        mesh.radial().filter(|r| {
            r.smooth
                && r.height == 0.
                && matches!(&edit, Mutation::Edit(TopologyEdit::Revolve { .. }))
        })
    };
    let arc_follow = mesh.wire_roles().is_some()
        && matches!(
            &edit,
            Mutation::Edit(TopologyEdit::FollowPath { .. } | TopologyEdit::Revolve { .. })
        );
    let arc_erase = mesh.wire_roles().is_some()
        && matches!(&edit, Mutation::Edit(TopologyEdit::EraseElements { .. }));
    let arc_copy = mesh.wire_roles().is_some()
        && matches!(
            &edit,
            Mutation::Edit(TopologyEdit::CopyWithin { .. } | TopologyEdit::RotateWithin { .. })
        );
    if (matches!(&edit, Mutation::Edit(TopologyEdit::Revolve { .. }))
        || arc_follow
        || arc_erase
        || round_style.is_some()
        || arc_copy
        || arc_face.is_some()
        || rounding.is_some())
        && (expected.is_none() || scope.1.prototype_id.is_some() || detached_from.is_some())
    {
        return fail(
            "conflict",
            "Pick current loose geometry on a single occurrence.",
        );
    }
    // The linked motion guard checks every chord, including both endpoints
    // and storage drift. A compact open stroke has exactly one complete run.
    let move_stroke = mesh
        .stroke_segments()
        .is_some_and(|n| n == mesh.loose_edges())
        && expected.is_some()
        && scope.1.prototype_id.is_none()
        && detached_from.is_none()
        && matches!(
            &edit,
            Mutation::Edit(TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. } | TopologyEdit::MoveConnected { .. })
        );
    let editing_path = move_stroke
        || cut_circle
        || section_circle.is_some()
        || crossing.is_some()
        || wire_circle.is_some()
        || disk.is_some()
        || round_wall.is_some()
        || (painting
            && (mesh.section_circle().is_some()
                || mesh.crossing().is_some()
                || mesh.is_explicit() && mesh.radial().is_some()))
        || mesh.wire_roles().is_some()
            && (painting
                || arc_erase
                || arc_follow
                || arc_copy
                || arc_face.is_some()
                || rounding.is_some()
                || linked_move);
    if mesh.has_rims()
        && !editing_path
        && !(mesh.section_circle().is_none()
            && mesh.crossing().is_none()
            && mesh.wire_circle().is_none()
            && matches!(&edit, Mutation::Join(p) if p.wire_roles.is_some()))
    {
        return fail("curve", "Keep analytic curve sources intact.");
    }
    // Both hosts check the operation's source on the original graph.
    // An unsupported compact pull cannot be made valid with a new handle.
    let mut snapshot = Snapshot::new(mesh)?;
    let mut roles = if inset_circle {
        Some(vec![0; snapshot.graph.edges.len()])
    } else if move_stroke {
        Some(vec![1; snapshot.graph.edges.len()])
    } else if round_wall.is_some() {
        Some(mesh.wire().edge_roles.clone())
    } else {
        mesh.wire_roles().map(<[u8]>::to_vec)
    };
    if let Mutation::Edit(ref op) = edit {
        if matches!(op, TopologyEdit::MoveWithFolds { .. }) && expected.is_none() {
            return fail("conflict", "Read the occurrence before moving with folds.");
        }
        if matches!(op, TopologyEdit::SetHidden { .. }) && expected.is_none() {
            return fail(
                "conflict",
                "Read the selected occurrence before changing visibility.",
            );
        }
        let scoped_profile = expected.is_some()
            && (scope.2.is_some() || scope.1.prototype_id.is_some())
            && mesh.is_profile();
        super::check_source(op, mesh.is_explicit(), &snapshot.graph, scoped_profile)?;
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
    let mut edit = edit;
    occurrence_distance(scope.1,mesh,&snapshot.graph,&mut edit)?;
    let edit = match edit {
        Mutation::Edit(
            copy @ (TopologyEdit::CopyWithin { .. } | TopologyEdit::RotateWithin { .. }),
        ) => {
            if expected.is_none() || current.path.len() == 1 && scope.1.prototype_id.is_none() {
                return fail("scope", "Copy inside an open group or shared definition.");
            }
            Mutation::Join(super::join::copy_within(
                scope.1,
                mesh,
                &snapshot.graph,
                copy,
                scale,
                budget,
            )?)
        }
        other => other,
    };
    let input = counts(&snapshot.graph);
    // Only an explicit graph has already passed construction, first-use
    // ordering and all face/triangle checks. A primitive still has to become
    // explicit before it can store a topology edit history.
    let keep_shape = mesh.is_explicit() && painting;
    let mut attrs = mesh.attributes().cloned().unwrap_or_default();
    let joined = matches!(edit, Mutation::Join(_));
    let erased = matches!(edit, Mutation::Edit(TopologyEdit::EraseElements { .. }));
    let preserves_uv = painting
        || rounding.is_some()
        || joined
        || matches!(
            edit,
            Mutation::Edit(
                TopologyEdit::EraseElements { .. }
                    | TopologyEdit::StyleEdges { .. }
                    | TopologyEdit::SetHidden { .. }
                    | TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }
            )
        );
    if !preserves_uv && crate::model::attributes::positioned(&attrs) {
        return fail(
            "protected",
            "Restore default texture positions before reshaping this definition.",
        );
    }
    if let Mutation::Edit(TopologyEdit::PositionTexture {
        face,
        back,
        material,
        ..
    }) = &edit
    {
        let mut row = attrs
            .faces
            .iter()
            .find(|r| r.face == *face)
            .cloned()
            .unwrap_or_default();
        // Positioning inherited paint would freeze a placement's color on every instance.
        let paints = row.paints(None);
        if row.hidden || paints[usize::from(*back)] != Some(material) {
            return fail("conflict", "Pick the visible textured side again.");
        }
        let [front, rear] = paints.map(|p| p.cloned());
        row.face = *face;
        row.material = front;
        row.back_material = rear;
        row.double_sided = false;
        match attrs.faces.binary_search_by_key(face, |f| f.face) {
            Ok(i) => attrs.faces[i] = row,
            Err(i) => attrs.faces.insert(i, row),
        }
    }
    let mut retained = if mesh.is_explicit()
        && matches!(
            edit,
            Mutation::Join(_)
                | Mutation::Imprint(_)
                | Mutation::Edit(
                    TopologyEdit::CutFace { .. }
                        | TopologyEdit::CutAcross { .. }
                        | TopologyEdit::SplitFace { .. }
                        | TopologyEdit::OffsetFace { .. }
                        | TopologyEdit::InsetLoop { .. }
                        | TopologyEdit::InsetCircle { .. }
                        | TopologyEdit::InsetRectangle { .. }
                )
        ) {
        super::opening::graph_controls(&snapshot.graph)?
    } else {
        Default::default()
    };
    let sweep = matches!(
        edit,
        Mutation::Edit(
            TopologyEdit::FollowPath { .. }
                | TopologyEdit::Revolve { .. }
                | TopologyEdit::Bevel { .. }
        )
    );
    // A continued circular pull retains each authored seam, including hard ones.
    let seam_marks = round_pull.map(|r| {
        if r.height == 0. {
            // The first pull creates new smooth walls on a flat disk.
            let n = r.sides as usize;
            (2 * n..3 * n).collect()
        } else {
            std::mem::take(&mut snapshot.graph.soft)
        }
    });
    // Only the verified, complete panel may translate its whole run.
    // Preserve the original handle and roles while checking every chord.
    if cut_circle {
        snapshot.graph.curved.clear();
    }
    let curve_pull = arc_face
        .map(|(face, distance)| {
            super::pull::ArcPull::prepare(
                &mut snapshot.graph,
                roles.as_deref().unwrap(),
                face,
                distance,
            )
        })
        .transpose()?;
    let allow_folds = matches!(edit, Mutation::Edit(TopologyEdit::RotateWithFolds { .. }));
    let mut deformation = None;
    let mut incoming = None;
    let mut relations = match edit {
        Mutation::Imprint(cut) => {
            let links = cut.apply(&mut snapshot.graph, &mut attrs)?;
            retained.remap(&links)?;
            links
        }
        Mutation::Join(plan) => {
            roles = plan.wire_roles;
            snapshot.graph = plan.graph;
            attrs = plan.attrs;
            retained.remap(&plan.relations)?;
            incoming = Some(plan.controls);
            plan.relations
        }
        Mutation::Edit(TopologyEdit::RotateElements {
            elements,
            axis,
            pivot,
            degrees,
        } | TopologyEdit::RotateWithFolds {
            elements,
            axis,
            pivot,
            degrees,
        }) => {
            if expected.is_none() {
                return fail("conflict", "Read the occurrence before rotating geometry.");
            }
            let (proof, links) = super::linked::turn(
                &mut snapshot.graph,
                &mut attrs,
                scope.1,
                &elements,
                axis,
                pivot.map(|v| v * scale),
                degrees,
                allow_folds,
                &mut retained,
            )?;
            deformation = Some(proof);
            links
        }
        Mutation::Edit(TopologyEdit::Revolve { face, path }) if crossing.is_some() => crossing
            .as_mut()
            .unwrap()
            .turn(&mut snapshot.graph, &mut attrs, face, &path, scale)?,
        Mutation::Edit(TopologyEdit::Revolve { face, path }) if section_circle.is_some() => {
            edit::follow::apply(
                &mut snapshot.graph,
                &mut attrs,
                face,
                &path,
                edit::follow::Sweep::TurnCircle(section_circle.unwrap()),
                scale,
                None,
            )?
        }
        Mutation::Edit(op) => edit::apply(
            &mut snapshot.graph,
            op,
            scale,
            &mut attrs,
            scope.1.material.as_ref(),
            other_owner_paint,
            &mut retained,
            &mut deformation,
            curve_pull.as_ref(),
            roles.as_mut(),
        )?,
        Mutation::Scale(factors) => {
            deformation = Some(super::scaling::Guard::read(
                &super::connectivity::SurfaceGraph::read(&snapshot.graph)?,
                Some(factors),
                mesh.attributes(),
            )?);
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
            edit::apply(
                &mut snapshot.graph,
                TopologyEdit::MoveVertices { positions },
                scale,
                &mut attrs,
                scope.1.material.as_ref(),
                other_owner_paint,
                &mut retained,
                &mut deformation,
                None,
                None,
            )?
        }
    };
    if let Some(r) = round_style.filter(|_| !mesh.is_explicit()) {
        relations = order_radial_edges(
            &mut snapshot.graph,
            &mut attrs,
            roles.as_mut().ok_or_else(corrupt)?,
            r.sides as usize,
        )?;
    }
    let mut retained_slots = wire_circle.map(|_| vec![1]);
    if arc_erase {
        let mut retained = Vec::new();
        roles = filtered_roles(
            &snapshot.graph,
            roles.as_deref().unwrap(),
            &relations,
            false,
            None,
            tracking.as_ref().map(|_| &mut retained),
        )?;
        retained_slots = Some(retained);
    }
    let arc_cap = if let Some(proof) = curve_pull {
        let face = arc_face.unwrap().0;
        let cap = relations
            .iter()
            .find(|r| r.source.kind == ElementKind::Face && r.source.index == face)
            .and_then(|r| r.targets.last().copied())
            .unwrap_or(face);
        let kept = proof.finish(
            &mut snapshot.graph,
            roles.as_mut().unwrap(),
            cap,
            &relations,
        )?;
        if !kept.is_empty() && kept.len() != usize::from(mesh.curve_count()) {
            if tracking.is_none()
                && kept
                    .iter()
                    .enumerate()
                    .any(|(i, &slot)| usize::from(slot) != i + 1)
            {
                return fail("protected_curve", "Keep the remaining curve identifiers.");
            }
            retained_slots = Some(kept);
        }
        Some(cap)
    } else {
        None
    };
    if let (Some(map), Some(retained)) = (tracking, retained_slots) {
        // Compose the actual edge filter, never derive lineage from nearby points.
        if let Some(previous) = map.get_mut(&scope.1.id) {
            *previous = retained
                .iter()
                .map(|&slot| previous.get(usize::from(slot) - 1).copied().unwrap_or(0))
                .collect();
        } else if retained.len() != usize::from(mesh.curve_count()) {
            map.insert(scope.1.id.clone(), retained);
        }
    }
    if let Some(segments) = rounding {
        if snapshot.graph.edges.len() != input[1] + segments {
            return fail("bevel", "The arc could not retain its ordered segments.");
        }
        let rows = roles.get_or_insert_with(|| vec![0; input[1]]);
        let slot = Mesh::next_curve_role(rows)?;
        rows.resize(snapshot.graph.edges.len(), slot);
    }
    if sweep || rounding.is_some() || arc_face.is_some() || inset_circle || cut_circle
        || snapshot.graph.faces.len() > input[2] && deformation.is_some() {
        charge(&snapshot.graph, budget)?;
    }
    if !attrs.is_empty() {
        let validate = if preserves_uv {
            crate::model::attributes::check_mapped
        } else {
            crate::model::attributes::check
        };
        let bytes = validate(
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
        if roles.is_some()
            || section_circle.is_some()
            || crossing.is_some()
            || wire_circle.is_some()
            || disk.is_some()
        {
            snapshot.graph.curved.clear();
        }
        if let Some(marks) = seam_marks {
            snapshot.graph.soft = marks;
        }
        let mut updated = Mesh::explicit(snapshot.graph, 1., &mut ids)?;
        if let Some(mut roles) = roles {
            if arc_face.is_some() || cut_circle {
                let total = updated.wire().edges.len();
                if total < roles.len() {
                    return fail("arc_pull", "Keep all original curve segments.");
                }
                roles.resize(total, 0);
            }
            if let Some(mut r) = round_wall {
                r.height = updated
                    .wire()
                    .points
                    .get(r.sides as usize)
                    .ok_or_else(corrupt)?[2];
                updated.tag_round_pull(r)?;
                if updated.wire().edge_roles != roles {
                    return Err(corrupt());
                }
            } else {
                updated.tag_wire(roles)?;
            }
        } else if let Some(r) = disk {
            updated.tag_flat_circle(r, true)?;
        } else if let Some(r) = wire_circle {
            updated.tag_wire_circle(r)?;
        } else if let Some(pair) = crossing {
            updated.tag_crossing(pair)?;
        } else if let Some(radial) = section_circle {
            updated.tag_section(radial, equator)?;
        }
        Some(updated)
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
        let mut graph = local(updated)?;
        // Inset and sweep edges are completed by the explicit builder.
        // Check the same final graph that will be used for the next pick.
        if joined || erased || rounding.is_some() {
            for f in &attrs.faces {
                for map in [&f.texture, &f.back_texture].into_iter().flatten() {
                    if let Some(uv) = map.uvw {
                        crate::model::textures::validate(
                            &graph.points,
                            &graph.faces[f.face][0],
                            uv,
                        )?;
                    }
                }
            }
        }
        if let Some(cap) = arc_cap {
            // tag_wire has separately verified the complete pair of ordered runs.
            let marks = std::mem::take(&mut graph.curved);
            let vertical = round_pull.map(|_| std::mem::take(&mut graph.soft));
            let controls = super::connectivity::SurfaceGraph::read(&graph)?;
            retained.check_on(&controls, &attrs, false, Some(cap))?;
            graph.curved = marks;
            if let Some(s) = vertical {
                graph.soft = s;
            }
        } else {
            retained.check(&graph, &attrs)?;
        }
        if let Some(controls) = incoming {
            controls.check(&graph, &attrs)?;
        }
        if let Some(proof) = deformation {
            proof.check(&graph, &attrs)?;
        }
        (fingerprint(&graph, updated.wire_roles()), counts(&graph))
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
    fn arc_holes_inner_run_survives_storage_and_repeated_pulls() {
        let owner: Object = serde_json::from_value(
            serde_json::json!({"id":"sheet","name":"sheet","editable":true}),
        )
        .unwrap();
        for height in [0.4f64, -0.4] {
            let graph = MeshTopology {
                points: vec![
                    [0., 0., 0.],
                    [4., 0., 0.],
                    [4., 4., 0.],
                    [0., 4., 0.],
                    [1., 1., 0.],
                    [1., 2., 0.],
                    [1.5, 2.5, 0.],
                    [2., 2., 0.],
                    [2., 1., 0.],
                ],
                edges: vec![
                    [0, 1],
                    [1, 2],
                    [2, 3],
                    [3, 0],
                    [4, 5],
                    [5, 6],
                    [6, 7],
                    [7, 8],
                    [8, 4],
                ],
                faces: vec![vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7, 8]]],
                curved: vec![5, 6],
                ..Default::default()
            };
            let mut mesh = copied_wire(
                graph,
                &[0, 0, 0, 0, 0, 1, 1, 0, 0],
                &[],
                None,
                &mut Vec::new(),
            )
            .unwrap();
            for (face, distance) in [(0, height), (1, 0.1)] {
                let stamp = Snapshot::new(&mesh).unwrap().stamp();
                let expected = handle("rings", &owner, None, stamp);
                apply(
                    &mut mesh,
                    ("rings", &owner, None),
                    None,
                    Some(expected),
                    TopologyEdit::PullFace {
                        face,
                        distance,
                        keep_base: false,
                    },
                    1.,
                    (&mut 100000, &mut 100000),
                )
                .unwrap();
                let mut stored = local(&mesh).unwrap();
                assert_eq!(stored.curved, [5, 6, 9, 10]);
                assert_eq!(stored.edges.len(), 27);
                let ids = mesh.wire_roles().unwrap().to_vec();
                assert_eq!(ids[9..11], [2, 2]);
                stored.curved.clear();
                let mut restored = Mesh::explicit(stored, 1., &mut Vec::new()).unwrap();
                let mut broken = ids.clone();
                broken[10] = 0;
                assert!(restored.clone().tag_wire(broken).is_err());
                restored.tag_wire(ids).unwrap();
                mesh = restore(restored, mesh.history().unwrap().as_ref().clone()).unwrap();
            }
            let g = local(&mesh).unwrap();
            for &v in g.faces[1].iter().flatten() {
                assert_eq!(g.points[v][2], height.signum() * 0.5);
            }
        }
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
