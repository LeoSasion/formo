// SPDX-License-Identifier: GPL-3.0-or-later
//! Preserve explicit workbench dimensions in native FM sessions. Vertices are
//! identified by first encounter in the directed edge stream. Ordinals are
//! private to a graph revision and are never trusted across edits or files.
pub(super) mod proof;

use super::{
    display::{placement_fits, DimensionLine},
    fm_input::unsupported,
    geometry::{self, Point},
    hierarchy::{FileTree, Pose},
    Creation, Mesh, Patch, Result,
};
use crate::ifc_ids;
use formo_api::{
    Axis, DimensionBinding, DimensionInfo, Failure, MeshInstance, MeshTopology, DEFAULT_LAYER,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub(super) const MAX_ROWS: usize = 8192;
pub(super) const QUERY_BYTES: usize = 1024 * 1024;

/// Bound the work before cloning any strings or resolving endpoint proofs.
/// A batch may repeat the same page, so charge it on every request.
pub(super) fn charge_page(rows: &[Dimension], left: &mut usize) -> Result<()> {
    for row in rows {
        let bytes = row.text.as_deref().map_or(0, str::len)
            + row.layer.as_deref().unwrap_or(DEFAULT_LAYER).len()
            + row.axis.as_deref().map_or(0, str::len)
            + row.path_ids().map(String::len).sum::<usize>();
        *left = left.checked_sub(bytes).ok_or_else(|| {
            Failure::new(
                "limit",
                "Request fewer dimension labels or paths per batch.",
            )
        })?;
    }
    Ok(())
}

/// A native formatted length starts with f32 model coordinates. Even the
/// largest feet-and-inches value, sign, decimals and unit fit in 128 bytes.
/// Count the worst-case expansion of every substitution before rendering.
pub(super) fn check_labels(rows: &[Dimension]) -> Result<()> {
    const LENGTH: usize = 128;
    const LABEL: usize = 4096;
    let mut remaining = 2 * 1024 * 1024;
    let full = || {
        Failure::new(
            "dimension_limit",
            "The desktop dimension labels exceed capacity.",
        )
    };
    if rows.len() > MAX_ROWS {
        return Err(full());
    }
    for row in rows {
        let bytes = if let Some(text) = &row.text {
            if text.len() > LABEL {
                return Err(full());
            }
            text.len() + text.matches("<>").count() * (LENGTH - 2)
        } else {
            LENGTH
        };
        if bytes > LABEL || bytes > remaining {
            return Err(full());
        }
        remaining -= bytes;
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dimension {
    a: Point,
    b: Point,
    offset: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) layer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    anchors: Anchors,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchors {
    version: u8,
    a: Option<Anchor>,
    b: Option<Anchor>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    path: Vec<String>,
    proto: usize,
    edge: usize,
    end: u8,
    local: Point,
    proof: String,
    #[serde(skip)]
    vertex: usize,
    // World projection before FM coordinate rounding. Two different local
    // heights can round to the same world point far from the origin.
    #[serde(skip)]
    exact: Point,
}

impl From<&Dimension> for DimensionLine {
    fn from(row: &Dimension) -> Self {
        Self {
            anchors: [row.a, row.b],
            offset: row.offset,
            axis: row.axis.clone(),
            layer: row.layer.clone(),
            text: row.text.clone(),
        }
    }
}

impl Dimension {
    fn layout(&self) -> ([Point; 2], f64) {
        DimensionLine::projected([self.a, self.b], self.offset, self.axis.as_deref())
    }

    pub(super) fn info(&self) -> DimensionInfo {
        DimensionInfo {
            anchors_m: [self.a, self.b],
            paths: [&self.anchors.a, &self.anchors.b].map(|v| v.as_ref().map(|a| a.path.clone())),
            offset_m: self.offset,
            length_m: self.layout().1,
            axis: self.axis.clone(),
            layer: self.layer.clone().unwrap_or_else(|| DEFAULT_LAYER.into()),
            text: self.text.clone(),
        }
    }

    /// A projected X/Y/Z dimension only uses the offset in its measurement
    /// plane. Check the very same line the viewport will draw.
    pub(super) fn check_new_line(&self) -> Result<()> {
        let (line, length) = self.layout();
        check_line(self.a, line, length)
    }

    /// Check the source *before* templates are reconstructed. Numeric FM
    /// comparison treats -0 as 0, but it changes the saved endpoint proof.
    pub(super) fn validate_input<'a>(
        &self,
        layers: &HashSet<&str>,
        source: impl Fn(usize) -> Option<&'a crate::jsondoc::Block>,
    ) -> Result<()> {
        if self
            .layer
            .as_deref()
            .is_some_and(|name| name.is_empty() || !layers.contains(name))
        {
            return Err(unsupported());
        }
        for (_, anchor) in self.endpoints() {
            let block = source(anchor.proto).ok_or_else(unsupported)?;
            if anchor.edge >= block.flags.len() || anchor.end > 1 {
                return Err(unsupported());
            }
            let index = 2 * anchor.edge + usize::from(anchor.end);
            let point = block
                .pos
                .as_chunks::<3>()
                .0
                .get(index)
                .ok_or_else(unsupported)?;
            if point.map(f64::to_bits) != anchor.local.map(f64::to_bits) {
                return Err(unsupported());
            }
        }
        Ok(())
    }

    pub(super) fn targets(&self) -> [Option<(&str, usize)>; 2] {
        [self.anchors.a.as_ref(), self.anchors.b.as_ref()].map(|a| {
            let a = a?;
            Some((a.path.first()?.as_str(), a.vertex))
        })
    }

    pub(super) fn bound(&self) -> [bool; 2] {
        [self.anchors.a.is_some(), self.anchors.b.is_some()]
    }

    fn endpoints(&self) -> impl Iterator<Item = (bool, &Anchor)> {
        [
            (false, self.anchors.a.as_ref()),
            (true, self.anchors.b.as_ref()),
        ]
        .into_iter()
        .filter_map(|(side, anchor)| Some((side, anchor?)))
    }

    pub(super) fn path_ids(&self) -> impl Iterator<Item = &String> {
        self.endpoints().flat_map(|(_, a)| &a.path)
    }

    pub(super) fn anchor_leaf_ids(&self) -> impl Iterator<Item = &str> {
        self.endpoints()
            .filter_map(|(_, anchor)| anchor.path.last().map(String::as_str))
    }

    pub(super) fn references(&self, id: &str) -> bool {
        self.anchor_leaf_ids().any(|leaf| leaf == id)
    }
}

/// Find a real edge covering the requested world extent. Prefer the outside
/// indicated by the offset, then the first directed edge in the observed
/// graph. Never bind a bounding-box corner that has no corresponding vertex.
pub(super) fn check_line(a: Point, line: [Point; 2], length: f64) -> Result<()> {
    if length <= 1e-4 || (0..3).all(|i| (line[0][i] - a[i]).abs() <= 1e-4) {
        return super::fail(
            "dimension",
            "Move the dimension line away from the measured edge in its plane.",
        );
    }
    if !line.into_iter().flatten().all(|x| placement_fits(0., x)) {
        return Err(precision());
    }
    Ok(())
}

fn span(
    instance: &MeshInstance,
    graph: &MeshTopology,
    axis: Axis,
    offset: Point,
) -> Result<[usize; 2]> {
    let i = axis.index();
    let points: Vec<_> = graph
        .points
        .iter()
        .map(|&p| instance.world_point(p))
        .collect();
    let (lo, hi) = points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p[i]), hi.max(p[i]))
        });
    let mut best: Option<(f64, [usize; 2])> = None;
    for &[a, b] in &graph.edges {
        let (a, b) = if points[a][i] < points[b][i] {
            (a, b)
        } else {
            (b, a)
        };
        let (p, q) = (points[a], points[b]);
        if p[i] != lo || q[i] != hi || (0..3).any(|j| i != j && p[j] != q[j]) {
            continue;
        }
        let score = (0..3).map(|j| p[j] * offset[j]).sum::<f64>();
        if best.is_none_or(|(prev, _)| score > prev) {
            best = Some((score, [a, b]));
        }
    }
    best.map(|(_, pair)| pair).ok_or_else(|| {
        Failure::new(
            "dimension_span",
            "No original edge spans this world axis. Choose two observed vertices.",
        )
    })
}

fn precision() -> Failure {
    Failure::new(
        "dimension_precision",
        "The dimension cannot be placed within 0.05 mm. Use a nearer origin.",
    )
}

#[derive(Clone, Debug)]
pub(super) enum Change {
    Text(usize, Option<String>),
    Layers(Vec<(usize, Option<String>)>),
    // Resolve after the geometry has moved and bound positions are known.
    PendingMove {
        indices: Vec<usize>,
        delta: Point,
    },
    Move(Vec<(usize, [Point; 3])>),
    Remove {
        slots: super::document::Slots,
        removed: Vec<Dimension>,
    },
}

impl Change {
    pub(super) fn growth_bound(&self) -> usize {
        match self {
            Self::Text(..) => 32 * 1024,
            Self::Layers(edits) => edits.len() * 2048,
            Self::PendingMove { indices, .. } => indices.len() * 512,
            Self::Move(edits) => edits.len() * 512,
            Self::Remove { .. } => 0,
        }
    }
    pub(super) fn toggle(&mut self, rows: &mut Vec<Dimension>) {
        match self {
            Self::Text(i, text) => std::mem::swap(&mut rows[*i].text, text),
            Self::Layers(edits) => {
                for (i, layer) in edits {
                    std::mem::swap(&mut rows[*i].layer, layer);
                }
            }
            Self::PendingMove { .. } => {}
            Self::Move(edits) => {
                for (i, [a, b, offset]) in edits {
                    let row = &mut rows[*i];
                    // Bound positions are already reversible via Motion.
                    if row.anchors.a.is_none() {
                        std::mem::swap(&mut row.a, a);
                    }
                    if row.anchors.b.is_none() {
                        std::mem::swap(&mut row.b, b);
                    }
                    std::mem::swap(&mut row.offset, offset);
                }
            }
            Self::Remove { slots, removed } if removed.is_empty() => {
                *removed = slots.take_rows(rows)
            }
            Self::Remove { slots, removed } => slots.restore_rows(rows, removed),
        }
    }
}

pub(super) fn edit(
    rows: &[Dimension],
    edit: formo_api::DimensionEdit,
    scale: f64,
    moves_geometry: bool,
    writable: impl Fn(&str) -> Result<()>,
) -> Result<(usize, Change)> {
    use formo_api::DimensionEdit;
    let existing = |i: usize| {
        let row = rows
            .get(i)
            .ok_or_else(|| Failure::new("not_found", "Select an existing dimension."))?;
        writable(row.layer.as_deref().unwrap_or(DEFAULT_LAYER))?;
        Ok(row)
    };
    let (mut indices, delta) = match edit {
        DimensionEdit::Text { index, text } => {
            let row = existing(index)?;
            if text.chars().count() > 2048
                || text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
            {
                return super::fail("dimension_limit", "Use up to 2,048 printable characters.");
            }
            let value = (!text.trim().is_empty()).then_some(text);
            if value == row.text {
                return super::fail("unchanged", "The dimension text is unchanged.");
            }
            return Ok((index, Change::Text(index, value)));
        }
        DimensionEdit::Move { indices, delta } => (indices, Some(delta.map(|x| x * scale))),
        DimensionEdit::Remove { indices } => (indices, None),
    };
    if indices.is_empty()
        || indices.len() > rows.len()
        || delta.is_none() && indices.len() > formo_api::MAX_REMOVALS
    {
        return super::fail("selection", "Select dimensions within the editing limit.");
    }
    let first = indices[0];
    indices.sort_unstable();
    if indices.windows(2).any(|w| w[0] == w[1]) {
        return super::fail("selection", "Select each dimension once.");
    }
    for &index in &indices {
        existing(index)?;
    }
    let change = match delta {
        Some(delta) if moves_geometry => Change::PendingMove { indices, delta },
        Some(delta) => move_rows(rows, &indices, delta, &[], false)?,
        None => Change::Remove {
            slots: super::document::Slots(indices),
            removed: Vec::new(),
        },
    };
    Ok((first, change))
}

// The row numbers in vertex transfers refer to the table after the
// explicitly confirmed removals. All other rows keep their protections.
pub(super) fn survivors<'a>(
    rows: &'a [Dimension],
    edit: Option<&'a Change>,
) -> impl Iterator<Item = &'a Dimension> {
    let removed = match edit {
        Some(Change::Remove { slots, .. }) => slots.0.as_slice(),
        _ => &[],
    };
    rows.iter()
        .enumerate()
        .filter_map(move |(i, row)| removed.binary_search(&i).is_err().then_some(row))
}

fn move_rows(
    rows: &[Dimension],
    indices: &[usize],
    delta: Point,
    riding: &[usize],
    mixed: bool,
) -> Result<Change> {
    let mut moves = Vec::new();
    for &index in indices {
        let row = &rows[index];
        if riding.binary_search(&index).is_ok() {
            continue;
        }
        let original = [row.a, row.b, row.offset];
        let moved =
            DimensionLine::moved_on_axis(original, row.bound(), delta, row.axis.as_deref())?;
        let (line, len) =
            DimensionLine::projected([moved[0], moved[1]], moved[2], row.axis.as_deref());
        check_line(moved[0], line, len)?;
        if moved != original {
            moves.push((index, moved));
        }
    }
    if !mixed && moves.is_empty() {
        return super::fail("unchanged", "The dimension did not move.");
    }
    Ok(Change::Move(moves))
}

impl DimensionLine {
    /// Shift only the free endpoints. Two attached ends keep their positions
    /// and slide the line perpendicular to the measured segment.
    pub fn moved(original: [Point; 3], bound: [bool; 2], delta: Point) -> Result<[Point; 3]> {
        Self::moved_on_axis(original, bound, delta, None)
    }

    /// Slide projected dimensions along the displayed extension, independent
    /// of the diagonal between the two measured vertices.
    pub fn moved_on_axis(
        [a, b, offset]: [Point; 3],
        bound: [bool; 2],
        delta: Point,
        axis: Option<&str>,
    ) -> Result<[Point; 3]> {
        use sculta_core::math::Vec3;
        let v = Vec3::from_array;
        let store = |p: Vec3| {
            geometry::precise_point(
                p.to_array(),
                "Move the dimension closer to the local origin.",
            )
        };
        let d = v(delta);
        if bound == [true, true] {
            let ab = v(b) - v(a);
            let norm = ab.dot(ab);
            if norm < 1e-18 {
                return super::fail("dimension", "Choose two distinct endpoints.");
            }
            let step = if let Some(e) =
                axis.and_then(|axis| Self::projected_frame([a, b], offset, Some(axis)).2)
            {
                let e = v(e);
                e * (d.dot(e) / e.dot(e))
            } else {
                d - ab * (d.dot(ab) / norm)
            };
            Ok([a, b, store(v(offset) + step)?])
        } else {
            Ok([
                if bound[0] { a } else { store(v(a) + d)? },
                if bound[1] { b } else { store(v(b) + d)? },
                offset,
            ])
        }
    }
}

pub(super) fn fixed(
    points: [Point; 2],
    offset: Point,
    axis: Option<Axis>,
    layer: String,
) -> Result<Dimension> {
    let [a, b, offset] = [points[0], points[1], offset];
    let store = |point: Point| {
        if !point.into_iter().all(|x| placement_fits(0., x)) {
            return Err(precision());
        }
        geometry::point(point)
    };
    let [a, b] = [store(a)?, store(b)?];
    if axis.is_some_and(|k| (a[k.index()] - b[k.index()]).abs() <= 1e-4) {
        return super::fail(
            "dimension",
            "Choose distinct endpoints along the measurement direction.",
        );
    }
    let dimension = Dimension {
        a,
        b,
        offset: store(offset)?,
        axis: axis.map(|k| ["x", "y", "z"][k.index()].into()),
        layer: Some(layer),
        text: None,
        anchors: Anchors {
            version: 1,
            a: None,
            b: None,
        },
    };
    dimension.check_new_line()?;
    Ok(dimension)
}

pub(super) fn bind(
    instance: &MeshInstance,
    second: Option<&MeshInstance>,
    graphs: &[MeshTopology],
    binding: DimensionBinding,
    offset: Point,
    layer: String,
) -> Result<(Dimension, [usize; 2])> {
    let stored = geometry::point(offset)?;
    if !offset.into_iter().all(|x| placement_fits(0., x)) {
        return Err(precision());
    }
    let offset = stored;
    let (pair, axis) = match binding {
        DimensionBinding::BetweenVertices {
            expected,
            vertices,
            axis,
        } => {
            if expected[0] != instance.handle || second.is_none_or(|s| expected[1] != s.handle) {
                return super::fail("stale", "Read both placements and endpoints again.");
            }
            (vertices, axis)
        }
        DimensionBinding::Span { axis } => (
            span(instance, &graphs[instance.definition], axis, offset)?,
            None,
        ),
        DimensionBinding::Vertices {
            expected,
            vertices,
            axis,
        } => {
            if expected != instance.handle {
                return super::fail("stale", "Read the selected placement and vertices again.");
            }
            (vertices, axis)
        }
    };
    // Ordinals in read_meshes and FM both use first encounter in the edge
    // stream. File locations and proofs are derived from the final ownership
    // tree, never accepted from a command or copied from a rendering buffer.
    let endpoint = |instance: &MeshInstance, vertex| -> Result<(Point, Anchor)> {
        let local = *graphs[instance.definition]
            .points
            .get(vertex)
            .ok_or_else(|| Failure::new("vertex", "Use a vertex in the observed topology."))?;
        let requested = instance.world_point(local);
        let world = geometry::point(requested)?;
        if !requested.into_iter().all(|x| placement_fits(0., x)) {
            return Err(precision());
        }
        let anchor = Anchor {
            path: instance.handle.path.clone(),
            vertex,
            exact: requested,
            local,
            proto: 0,
            edge: 0,
            end: 0,
            proof: String::new(),
        };
        Ok((world, anchor))
    };
    let (a, first) = endpoint(instance, pair[0])?;
    let (b, second) = endpoint(second.unwrap_or(instance), pair[1])?;
    let delta: Point = std::array::from_fn(|i| b[i] - a[i]);
    let distance = delta[0].hypot(delta[1]).hypot(delta[2]);
    if distance <= 1e-4 || axis.is_some_and(|k| delta[k.index()].abs() <= 1e-4) {
        return super::fail(
            "dimension",
            "Choose distinct endpoints along the measurement direction.",
        );
    }
    let dimension = Dimension {
        a,
        b,
        offset,
        axis: axis.map(|k| ["x", "y", "z"][k.index()].into()),
        layer: Some(layer),
        text: None,
        anchors: Anchors {
            version: 1,
            a: Some(first),
            b: Some(second),
        },
    };
    dimension.check_new_line()?;
    Ok((dimension, pair))
}

struct Site<'a> {
    path: Vec<&'a str>,
    pose: Pose,
    proto: usize,
}

struct Vertex {
    edge: usize,
    end: u8,
    point: Point,
}

fn vertices(mesh: &Mesh) -> Result<Vec<Vertex>> {
    let wire = mesh.wire();
    let mut seen = vec![false; wire.points.len()];
    let mut items = Vec::with_capacity(seen.len());
    for (edge, pair) in wire.edges.iter().enumerate() {
        for (end, &index) in pair.iter().enumerate() {
            if !std::mem::replace(seen.get_mut(index).ok_or_else(unsupported)?, true) {
                items.push(Vertex {
                    edge,
                    end: end as u8,
                    point: wire.points[index],
                });
            }
        }
    }
    Ok(items)
}

/// Build one coordinate table per referenced prototype, independent of the
/// number of dimensions or placements. Follow the same file order as FM.
#[derive(Default)]
struct Layout<'a> {
    sites: HashMap<&'a str, Site<'a>>,
    vertices: HashMap<usize, Vec<Vertex>>,
    owners: HashMap<&'a str, (usize, &'a Mesh)>,
    next: usize,
}

impl<'a> Layout<'a> {
    fn for_rows(rows: &[Dimension], tree: &FileTree<'a>) -> Result<Self> {
        let wanted: HashSet<_> = rows.iter().flat_map(Dimension::anchor_leaf_ids).collect();
        let mut layout = Self::default();
        if !wanted.is_empty() {
            let mut path = Vec::new();
            for root in tree.roots {
                layout.visit(tree, root, &mut path, None, &wanted)?;
            }
        }
        Ok(layout)
    }

    fn visit(
        &mut self,
        tree: &FileTree<'a>,
        node: &'a Creation,
        path: &mut Vec<&'a str>,
        parent: Option<Pose>,
        wanted: &HashSet<&str>,
    ) -> Result<()> {
        let id = node.object.id.as_str();
        path.push(id);
        let pose = match parent {
            Some(p) => p.child(node.pose())?,
            None => node.pose(),
        };
        if tree.defines(node) {
            if let Some(mesh) = &node.mesh {
                if node.source_id().is_some() || wanted.contains(id) {
                    self.owners.insert(id, (self.next, mesh));
                }
            }
            self.next += 1;
        }
        if wanted.contains(id) {
            let key = tree.owner(node.source_id().unwrap_or(id));
            let &(proto, mesh) = self.owners.get(key).ok_or_else(unsupported)?;
            if let std::collections::hash_map::Entry::Vacant(entry) = self.vertices.entry(proto) {
                entry.insert(vertices(mesh)?);
            }
            self.sites.insert(
                id,
                Site {
                    path: path.clone(),
                    pose,
                    proto,
                },
            );
        }
        for child in node.children() {
            self.visit(tree, child, path, Some(pose), wanted)?;
        }
        path.pop();
        Ok(())
    }
}

struct Address {
    proto: usize,
    edge: usize,
    end: u8,
    local: Point,
    world: Point,
    proof: String,
}

impl Anchor {
    fn position<'a>(
        &mut self,
        layout: &'a Layout<'_>,
        loading: bool,
    ) -> Result<(usize, &'a Vertex, Point)> {
        let leaf = self.path.last().ok_or_else(unsupported)?;
        let site = layout.sites.get(leaf.as_str()).ok_or_else(unsupported)?;
        if self.path != site.path {
            return Err(unsupported());
        }
        let vertices = &layout.vertices[&site.proto];
        if loading {
            self.vertex = vertices
                .binary_search_by_key(&(self.edge, self.end), |v| (v.edge, v.end))
                .map_err(|_| unsupported())?;
        }
        let v = vertices.get(self.vertex).ok_or_else(unsupported)?;
        let delta = site.pose.orientation.apply(v.point);
        let exact = std::array::from_fn(|i| site.pose.origin[i] + delta[i]);
        if loading {
            self.exact = exact;
        }
        Ok((site.proto, v, exact))
    }

    fn locate(
        &mut self,
        layout: &Layout<'_>,
        namespace: Uuid,
        which: &str,
        loading: bool,
    ) -> Result<Address> {
        let (proto, v, exact) = self.position(layout, loading)?;
        let world = geometry::point(exact)?;
        let proof = proof::stamp(
            namespace,
            which,
            &self.path,
            (Some(proto), v.edge, v.end),
            v.point,
        )
        .ok_or_else(unsupported)?;
        Ok(Address {
            proto,
            edge: v.edge,
            end: v.end,
            local: v.point,
            world,
            proof,
        })
    }
}

/// On open, prove both endpoints before admitting an annotated document.
/// On save, derive new addresses from already verified ordinals and paths.
/// A static endpoint stays static, including when a vertex moves onto it.
pub(super) fn project(
    rows: &mut [Dimension],
    tree: &FileTree<'_>,
    namespace: &str,
    loading: bool,
) -> Result<bool> {
    if rows.is_empty() {
        return Ok(false);
    }
    let namespace = Uuid::parse_str(namespace).map_err(|_| unsupported())?;
    let layout = Layout::for_rows(rows, tree)?;
    for row in rows {
        if row.anchors.version != 1
            || !matches!(row.axis.as_deref(), None | Some("x" | "y" | "z"))
            || row.text.as_ref().is_some_and(String::is_empty)
            || [row.a, row.b, row.offset].into_iter().any(|p| {
                p.iter()
                    .any(|&c| !c.is_finite() || f64::from(c as f32) != c)
            })
        {
            return Err(unsupported());
        }
        for (which, anchor, world) in [
            ("a", &mut row.anchors.a, &mut row.a),
            ("b", &mut row.anchors.b, &mut row.b),
        ] {
            let Some(anchor) = anchor else { continue };
            let resolved = anchor.locate(&layout, namespace, which, loading)?;
            if loading
                && (anchor.proto != resolved.proto
                    || anchor.local.map(f64::to_bits) != resolved.local.map(f64::to_bits)
                    || *world != resolved.world
                    || anchor.proof != resolved.proof)
            {
                return Err(unsupported());
            }
            anchor.proto = resolved.proto;
            anchor.edge = resolved.edge;
            anchor.end = resolved.end;
            anchor.local = resolved.local;
            anchor.proof = resolved.proof;
            *world = resolved.world;
        }
    }
    Ok(!layout.sites.is_empty())
}

/// World endpoints live with the current revision. Only an FM write needs
/// fresh prototype numbers and proofs. Save just changed points in history.
#[derive(Clone, Debug)]
pub(super) struct Motion {
    index: usize,
    second: bool,
    exact: Point,
}

pub(super) fn move_endpoints(
    rows: &mut Vec<Dimension>,
    tree: &FileTree<'_>,
    patch: &mut Patch,
) -> Result<()> {
    let layout = Layout::for_rows(rows, tree)?;
    let start = patch.dimension_start.unwrap_or(rows.len());
    let mut riding = Vec::new();
    let rebound = patch
        .transfers
        .iter()
        .filter(|t| t.leaf.is_some())
        .map(|t| (t.index, t.second))
        .collect::<std::collections::HashSet<_>>();
    for (index, row) in rows.iter_mut().enumerate() {
        let fresh = index >= start;
        let mut changed = fresh;
        let prior = patch.motions.len();
        for (second, anchor, world) in [
            (false, &mut row.anchors.a, &mut row.a),
            (true, &mut row.anchors.b, &mut row.b),
        ] {
            let Some(anchor) = anchor else { continue };
            let (_, _, exact) = anchor.position(&layout, false)?;
            if rebound.contains(&(index, second))
                && (geometry::point(exact)? != *world
                    || exact
                        .iter()
                        .zip(anchor.exact)
                        .any(|(a, b)| (a - b).abs() >= 1e-7))
            {
                return Err(precision());
            }
            // An unchanged endpoint from a pre-existing file need not pass
            // a new placement check. Compare before precision can be lost.
            if !fresh && exact == anchor.exact {
                continue;
            }
            let point = geometry::point(exact)?;
            if !exact.into_iter().all(|x| placement_fits(0., x)) {
                return Err(precision());
            }
            if !fresh {
                patch.motions.push(Motion {
                    index,
                    second,
                    exact: anchor.exact,
                });
            }
            anchor.exact = exact;
            *world = point;
            changed = true;
        }
        if changed {
            if let Some(Change::PendingMove { indices, .. }) = &patch.dimension_edit {
                // Both ends follow the picked occurrence. Do not also slide
                // its line. A single moving end needs the new segment axis.
                if patch.motions.len() - prior == 2 {
                    riding.push(index);
                } else if indices.binary_search(&index).is_ok() {
                    continue;
                }
            }
            row.check_new_line()?;
        }
    }
    if let Some(Change::PendingMove { indices, delta }) = &patch.dimension_edit {
        let mut change = move_rows(rows, indices, *delta, &riding, true)?;
        change.toggle(rows);
        patch.dimension_edit = Some(change);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Transfer {
    leaf: Option<String>,
    index: usize,
    second: bool,
    vertex: usize,
}

/// For a proven complete rim, the point on the surviving mesh is known
/// in its final vertex order. Only the last path component may change.
pub(super) fn bind_equator(
    rows: &[Dimension],
    parent: &[String],
    from: &str,
    to: &str,
    rim: &crate::model::topology::join::equator::Equator,
    changes: &mut Vec<Transfer>,
) -> Result<()> {
    if from == to {
        return Err(unsupported());
    }
    for (index, row) in rows.iter().enumerate() {
        for (second, anchor) in row.endpoints() {
            let (leaf, prefix) = anchor.path.split_last().ok_or_else(unsupported)?;
            if leaf != from {
                continue;
            }
            if prefix != parent {
                return Err(unsupported());
            }
            let vertex = *rim.vertices.get(anchor.vertex).ok_or_else(unsupported)?;
            changes.push(Transfer {
                index,
                second,
                vertex,
                leaf: Some(to.to_owned()),
            });
        }
    }
    Ok(())
}

/// Evaluate the removal check against the destination of each proven
/// endpoint. Other paths, including ancestors, remain protected as before.
pub(super) fn check_weld(
    rows: &[Dimension],
    changes: &[Transfer],
    selected: &std::collections::HashSet<&str>,
) -> Result<()> {
    let moved = changes
        .iter()
        .filter_map(|t| Some(((t.index, t.second), t.leaf.as_deref()?)))
        .collect::<HashMap<_, _>>();
    for (i, row) in rows.iter().enumerate() {
        for (second, anchor) in row.endpoints() {
            let (leaf, prefix) = anchor.path.split_last().ok_or_else(unsupported)?;
            let dest = moved.get(&(i, second)).copied().unwrap_or(leaf.as_str());
            if selected.contains(dest) || prefix.iter().any(|s| selected.contains(s.as_str())) {
                return super::fail(
                    "object_in_use",
                    "A dimension is attached to the selected object.",
                );
            }
        }
    }
    Ok(())
}

pub(super) fn transferred_vertex(map: &[u16], source: usize) -> Result<usize> {
    let vertex = *map.get(source).ok_or_else(unsupported)?;
    if vertex == u16::MAX {
        return super::fail(
            "protected_mesh",
            "The edit would retire a dimension endpoint.",
        );
    }
    Ok(usize::from(vertex))
}

/// The final owner matters when a definition is edited, forked and edited
/// again within a single batch. The same map drives workbench vertex holds.
pub(super) fn prepare(rows: &[Dimension], patch: &mut Patch) -> Result<()> {
    if rows.is_empty() || patch.vertex_maps.is_empty() {
        return Ok(());
    }
    let owners = vertex_owners(patch);
    let mut transfers = Vec::new();
    for (index, row) in survivors(rows, patch.dimension_edit.as_ref()).enumerate() {
        for (second, anchor) in row.endpoints() {
            let id = anchor.path.last().ok_or_else(unsupported)?;
            let owner = owners.get(id.as_str()).copied().unwrap_or(id);
            if let Some(map) = patch.vertex_maps.get(owner) {
                let vertex = transferred_vertex(map, anchor.vertex)?;
                if anchor.vertex != vertex {
                    transfers.push(Transfer {
                        leaf: None,
                        index,
                        second,
                        vertex,
                    });
                }
            }
        }
    }
    patch.transfers.extend(transfers);
    Ok(())
}

pub(super) fn vertex_owners(patch: &Patch) -> HashMap<&str, &str> {
    let mut owners: HashMap<_, _> = patch
        .edited
        .iter()
        .map(|edit| {
            let object = &edit.after;
            (
                object.id.as_str(),
                object.prototype_id.as_deref().unwrap_or(&object.id),
            )
        })
        .collect();
    owners.extend(
        patch
            .forks
            .links
            .iter()
            .map(|(id, (_, to))| (id.as_str(), to.as_str())),
    );
    if let Some(link) = &patch.family {
        owners.extend(link.members.iter().map(|id| (id.as_str(), link.key())));
    }
    owners
}

pub(super) fn swap(rows: &mut [Dimension], patch: &mut Patch) {
    if let Some(plan) = patch.relocation.as_ref().filter(|_| patch.has_anchors) {
        let ids: HashSet<_> = plan.members.iter().map(String::as_str).collect();
        for row in rows.iter_mut() {
            for anchor in [&mut row.anchors.a, &mut row.anchors.b].into_iter().flatten() {
                for (from, to) in [(&plan.path, &plan.destination), (&plan.destination, &plan.path)] {
                    if anchor.path.strip_prefix(from.as_slice()).and_then(|p| p.first())
                        .is_some_and(|id| ids.contains(id.as_str()))
                    {
                        anchor.path.splice(..from.len(), to.iter().cloned());
                        break;
                    }
                }
            }
        }
    }
    if let Some(plan) = patch.regroup.as_ref().filter(|_| patch.has_anchors) {
        // Regrouped branches are disjoint from local edits. Only add or
        // remove the wrapper. Preserve the complete path below each member.
        // All plans share one scope. Index the disjoint branches once so a
        // dimension spanning two released groups resolves each end separately.
        let parents: HashMap<_, _> = patch.regroups()
            .flat_map(|p| p.members.iter().map(move |id| (id.as_str(), &p.root.id)))
            .collect();
        for row in rows.iter_mut() {
            for anchor in [&mut row.anchors.a, &mut row.anchors.b]
                .into_iter()
                .flatten()
            {
                let Some(local) = anchor.path.strip_prefix(plan.path.as_slice()) else {
                    continue;
                };
                match local {
                    [member, ..] if parents.contains_key(member.as_str()) => {
                        anchor.path.insert(plan.path.len(), parents[member.as_str()].clone());
                    }
                    [parent, member, ..]
                        if parents.get(member.as_str()).copied() == Some(parent) =>
                    {
                        anchor.path.remove(plan.path.len());
                    }
                    _ => {}
                }
            }
        }
    }
    for motion in &mut patch.motions {
        let row = &mut rows[motion.index];
        let (anchor, world) = if motion.second {
            (&mut row.anchors.b, &mut row.b)
        } else {
            (&mut row.anchors.a, &mut row.a)
        };
        let anchor = anchor.as_mut().expect("validated dimension endpoint");
        std::mem::swap(&mut anchor.exact, &mut motion.exact);
        *world = geometry::point(anchor.exact).expect("validated dimension position");
    }
    for change in &mut patch.transfers {
        let anchors = &mut rows[change.index].anchors;
        let item = if change.second {
            &mut anchors.b
        } else {
            &mut anchors.a
        };
        let anchor = item.as_mut().expect("validated dimension endpoint");
        if let Some(leaf) = &mut change.leaf {
            std::mem::swap(
                anchor.path.last_mut().expect("validated dimension path"),
                leaf,
            );
        }
        std::mem::swap(&mut anchor.vertex, &mut change.vertex);
    }
}
