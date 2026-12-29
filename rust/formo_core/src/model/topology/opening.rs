// SPDX-License-Identifier: GPL-3.0-or-later
//! Local partitions and cuts. Work from original directed edges of a picked
//! surface, including after reload. A model can include other surfaces, open
//! boundaries and non-manifold seams elsewhere in the same definition.
use super::super::{
    explicit::{boundary, pair, plane, project},
    fail,
    geometry::{precise_point, swept_walls, Point, WireMesh},
    Result,
};
mod chain;
mod contact;
pub(in crate::model) use contact::rectangle_rim;
mod slide;
use super::connectivity::SurfaceGraph;
use super::pull::same_seam;
use crate::planar;
use formo_api::{EdgeUse, Failure, MeshTopology, VertexPosition};

const WELD: f64 = 0.0001;
const PRECISION: &str = "Move the local origin closer to the opening.";

fn unsupported() -> Failure {
    Failure::new(
        "opening_scope",
        "Choose an unambiguous pair of parallel surfaces and intact side faces.",
    )
}
fn size() -> Failure {
    Failure::new(
        "opening_size",
        "Keep the opening and every margin wider than 0.1 mm.",
    )
}
fn gap() -> Failure {
    Failure::new(
        "opening_gap",
        "Keep more than 0.1 mm of clear material between openings.",
    )
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    axis: usize,
    sign: f64,
    low: Point,
    high: Point,
}

impl Rect {
    /// The supporting face can have any simple outer ring. These tools still
    /// require an axis-aligned plane in definition coordinates.
    fn support(points: &[Point], ring: &[usize]) -> Result<Self> {
        let (_, normal, axis) = plane(points, ring)?;
        let level = points[ring[0]][axis];
        if ring.iter().any(|&v| points[v][axis] != level) {
            return Err(unsupported());
        }
        let [low, high] = WireMesh::bounds_of(&ring.iter().map(|&v| points[v]).collect::<Vec<_>>());
        Ok(Self {
            axis,
            sign: normal.to_array()[axis].signum(),
            low,
            high,
        })
    }

    fn read(points: &[Point], ring: &[usize]) -> Result<Self> {
        if ring.len() != 4
            || boundary(ring)
                .any(|[a, b]| (0..3).filter(|&k| points[a][k] != points[b][k]).count() != 1)
        {
            return Err(unsupported());
        }
        let frame = Self::support(points, ring)?;
        frame.check_span()?;
        Ok(frame)
    }

    fn axes(&self) -> [usize; 2] {
        [(self.axis + 1) % 3, (self.axis + 2) % 3]
    }

    fn check_span(&self) -> Result<()> {
        if self
            .axes()
            .into_iter()
            .any(|k| self.high[k] - self.low[k] <= WELD)
        {
            return Err(size());
        }
        Ok(())
    }
    fn corners(&self) -> [Point; 4] {
        let [u, v] = self.axes();
        let mut a = self.low;
        let mut b = self.low;
        a[u] = self.high[u];
        b[v] = self.high[v];
        let mut out = [self.low, a, self.high, b];
        if self.sign < 0. {
            out.swap(1, 3)
        }
        out
    }
    fn enlarged(&self) -> Self {
        let mut out = *self;
        for k in self.axes() {
            out.low[k] -= WELD;
            out.high[k] += WELD
        }
        out
    }

    /// Test containment on actual projected loops, not the host's bounds.
    /// Check both containment directions, including a completely enclosed
    /// hole or an open notch crossing between the proposed corners.
    fn clearance(&self, mesh: &MeshTopology, face: usize, own: Option<usize>) -> Result<()> {
        self.check_span()?;
        let area = self.enlarged().corners().map(|p| project(p, self.axis));
        for (i, ring) in mesh.faces[face].iter().enumerate() {
            if Some(i) == own {
                continue;
            }
            let outline = ring
                .iter()
                .map(|&v| project(mesh.points[v], self.axis))
                .collect::<Vec<_>>();
            let inside =
                |verts: &[[f64; 2]], p| planar::inside::<Failure>(verts, p, |_, _| Ok(false));
            if planar::outlines_meet(&area, &outline, 1e-12)
                || inside(&outline, area[0])? != (i == 0)
                || inside(&area, outline[0])?
            {
                return Err(if i == 0 { size() } else { gap() });
            }
        }
        Ok(())
    }
}

/// Index the authored half-edges once. Ownership is by vertex identity,
/// never by coincident world positions or equal face dimensions.
impl SurfaceGraph<'_> {
    fn mate(&self, u: EdgeUse) -> Result<EdgeUse> {
        self.twin(u).ok_or_else(unsupported)
    }
    fn ring(&self, face: usize, ring: usize) -> impl Iterator<Item = EdgeUse> + '_ {
        self.corners
            .face(face)
            .iter()
            .copied()
            .filter(move |u| u.ring == ring)
    }
}

/// The rectangular inset and boundary cut also support an unfinished
/// panel. A through hole with two closed rings uses the general slide.
#[derive(Clone, Copy, Debug)]
enum Path {
    Hole(usize),
    Span(usize),
}
impl Path {
    fn index(self) -> Option<usize> {
        if let Self::Span(start) = self {
            Some(start)
        } else {
            None
        }
    }
    fn ring(self) -> usize {
        if let Self::Hole(i) = self {
            i
        } else {
            0
        }
    }
    fn vertices(self, rings: &[Vec<usize>]) -> Result<[usize; 4]> {
        let ring = &rings[self.ring()];
        match self {
            Self::Hole(_) => ring.as_slice().try_into().map_err(|_| unsupported()),
            Self::Span(at) if ring.len() >= 7 => {
                Ok(std::array::from_fn(|j| ring[(at + j) % ring.len()]))
            }
            _ => Err(unsupported()),
        }
    }
    fn uses(self, g: &SurfaceGraph<'_>, face: usize) -> Vec<EdgeUse> {
        match self {
            Self::Hole(i) => g.ring(face, i).collect(),
            Self::Span(start) => {
                let n = g.mesh.faces[face][0].len();
                (0..3)
                    .map(|j| g.corners.face(face)[(start + j) % n])
                    .collect()
            }
        }
    }
    fn check(self, m: &MeshTopology, face: usize, rect: Rect) -> Result<()> {
        match self {
            Self::Hole(ring) => rect.clearance(m, face, Some(ring)),
            Self::Span(at) => contact::Span::locate(m, face, rect, Some(at)).map(|_| ()),
        }
    }
}

pub(super) struct Band {
    front: Rect,
    host: usize,
    path: Path,
    opposite: [usize; 4],
    pub(super) sides: Vec<usize>,
    panel: Option<usize>,
    back: usize,
    rear: Option<Path>,
    far: f64,
    support: Option<contact::Support>,
}

impl SurfaceGraph<'_> {
    /// Follow the directed edges of the chosen contour through side faces.
    /// A coplanar cap, a moved cap and a through rim share this walk.
    fn band(&self, host: usize, path: Path) -> Result<Band> {
        let m = self.mesh;
        let rim = path.vertices(&m.faces[host])?;
        let mut front = Rect::read(&m.points, &rim)?;
        front.sign = -front.sign;
        let axis = front.axis;
        let near = front.low[axis];
        if let Path::Span(i) = path {
            contact::check_path(m, host, i, &rim, front)?;
        }
        let mut sides = Vec::new();
        let mut end = None;
        let mut opposite = rim;
        let mut front_chain = None;
        for (idx, u) in path.uses(self, host).into_iter().enumerate() {
            let v = self.mate(u)?;
            let wall = &m.faces[v.face];
            if wall.len() != 1 {
                return Err(unsupported());
            }
            if idx == 0 && path.index().is_some() {
                front_chain = contact::panel_chain(m, &wall[0], rim);
            }
            if front_chain.is_some() || same_seam(&rim, &wall[0]) {
                if !sides.is_empty() {
                    return Err(unsupported());
                }
                end = Some((v.face, v.ring));
                break;
            }
            let ([k, q], across) = self.across_quad(v).ok_or_else(unsupported)?;
            let next = (idx + 1) % 4;
            let a = rim[idx];
            let b = rim[next];
            if front
                .axes()
                .into_iter()
                .any(|d| m.points[k][d] != m.points[a][d] || m.points[q][d] != m.points[b][d])
                || m.points[k][axis] != m.points[q][axis]
                || (idx > 0 && opposite[idx] != k)
                || (next == 0 && opposite[0] != q)
            {
                return Err(unsupported());
            }
            opposite[idx] = k;
            opposite[next] = q;
            sides.push(v.face);
            let rear = self.mate(across)?;
            let key = (rear.face, rear.ring);
            if *end.get_or_insert(key) != key {
                return Err(unsupported());
            }
        }
        let (target, ring) = end.ok_or_else(unsupported)?;
        let target_loop = &m.faces[target][ring];
        let level = m.points[opposite[0]][axis];
        if !sides.is_empty() && (near - level) * front.sign <= WELD {
            return Err(unsupported());
        }
        let closed = front_chain.is_some() || same_seam(&opposite, target_loop);
        let rear = if closed && ring == 0 && m.faces[target].len() == 1 {
            None
        } else if ring == 0 && path.index().is_some() {
            let start = target_loop
                .iter()
                .position(|&v| v == opposite[3])
                .ok_or_else(unsupported)?;
            let back = Path::Span(start);
            let mut other = opposite;
            other.reverse();
            if back.vertices(&m.faces[target])? != other {
                return Err(unsupported());
            }
            contact::check_path(
                m,
                target,
                start,
                &other,
                Rect {
                    sign: -front.sign,
                    ..front
                },
            )?;
            Some(back)
        } else {
            return Err(unsupported());
        };
        let mut trace = Band {
            front,
            host,
            path,
            opposite,
            sides,
            panel: rear.is_none().then_some(target),
            back: target,
            rear,
            far: level,
            support: None,
        };
        if trace.panel.is_some() {
            (trace.back, trace.far) = self.target(&trace)?;
        }
        if path.index().is_some() {
            trace.support = Some(contact::Support::read(self, &trace, front_chain)?);
        }
        Ok(trace)
    }
}

impl SurfaceGraph<'_> {
    /// The first opposing surface must cover the complete swept region.
    /// A second coincident surface, a partial obstruction, or a disconnected
    /// sheet is not a valid target. Keep the check local to the sweep.
    fn target(&self, s: &Band) -> Result<(usize, f64)> {
        let rect = s.front;
        let k = rect.axis;
        let near = rect.low[k];
        let depth = |x: f64| (near - x) * rect.sign;
        let mut best = None;
        let mut nearest = f64::INFINITY;
        for (i, rings) in self.mesh.faces.iter().enumerate() {
            if i == s.host || s.panel == Some(i) || s.sides.contains(&i) {
                continue;
            }
            let z = self.mesh.points[rings[0][0]][k];
            let d = depth(z);
            if d <= WELD || d >= nearest || rings[0].iter().any(|&v| self.mesh.points[v][k] != z) {
                continue;
            }
            let plane = Rect::support(&self.mesh.points, &rings[0])?;
            if plane.sign == rect.sign {
                continue;
            }
            let miss = match s.path {
                Path::Hole(_) => rect.clearance(self.mesh, i, None).is_err(),
                Path::Span(_) => contact::Span::locate(self.mesh, i, rect, None).is_err(),
            };
            if miss {
                continue;
            }
            best = Some((i, z));
            nearest = d;
        }
        let (back, far) = best.ok_or_else(unsupported)?;
        if !self.connected(s.host, back) || !self.oriented(back) || nearest - depth(s.far) <= WELD {
            return Err(unsupported());
        }
        Ok((back, far))
    }
}

impl SurfaceGraph<'_> {
    fn validate(&self, band: &Band, rect: Rect) -> Result<()> {
        if !self.oriented(band.host) || !self.oriented(band.back) {
            return Err(unsupported());
        }
        band.path.check(self.mesh, band.host, rect)?;
        if let Some(rear) = band.rear {
            rear.check(self.mesh, band.back, rect)?
        } else if band.support.is_none() {
            rect.clearance(self.mesh, band.back, None)?
        }
        let k = rect.axis;
        let near = rect.low[k];
        let bounds = rect.enlarged();
        let mut lo = bounds.low;
        let mut hi = bounds.high;
        lo[k] = near.min(band.far);
        hi[k] = near.max(band.far);
        // A separate sheet or loose segment in the swept volume cannot be
        // recut by this operation. Do not jump across a partial obstruction.
        use sculta_core::math::{Aabb, Vec3};
        let space = Aabb {
            min: Vec3::from_array(lo),
            max: Vec3::from_array(hi),
        };
        if let Some(base) = &band.support {
            base.check_strip(self, band, &space)?;
        }
        for (i, rings) in self.mesh.faces.iter().enumerate() {
            if i == band.host || i == band.back || band.panel == Some(i) || band.sides.contains(&i)
            {
                continue;
            }
            if let Some(ref base) = band.support {
                if base.contains(i) {
                    continue;
                }
                if base.abuts(self.mesh, rings, k, lo[k], hi[k]) {
                    base.check_slide(self.mesh, rings, band.front, rect)?;
                    continue;
                }
            }
            if super::volume::meets_face(&space, &self.mesh.points, rings)? {
                return Err(unsupported());
            }
        }
        for (i, e) in self.mesh.edges.iter().enumerate() {
            if self.uses[i].is_empty()
                && super::volume::meets_segment(&space, e.map(|v| self.mesh.points[v]))
            {
                return Err(unsupported());
            }
        }
        Ok(())
    }

    fn bands(&self) -> impl Iterator<Item = Band> + '_ {
        self.mesh
            .faces
            .iter()
            .enumerate()
            .flat_map(move |(i, rings)| {
                let outside = if rings[0].len() >= 7 {
                    rings[0].len()
                } else {
                    0
                };
                (1..rings.len())
                    .map(Path::Hole)
                    .chain((0..outside).map(Path::Span))
                    .filter_map(move |path| self.band(i, path).ok())
            })
    }
    fn editable_bands(&self, include_rims: bool) -> impl Iterator<Item = Band> + '_ {
        self.bands()
            .filter(move |s| s.panel.is_some() || (include_rims && s.host < s.back))
            .filter(|s| self.validate(s, s.front).is_ok())
    }
    fn edges(&self, s: &Band) -> Result<Vec<Rim>> {
        let mut list = Vec::with_capacity(3);
        let end = s.rear.ok_or_else(unsupported)?.uses(self, s.back);
        for (j, u) in s.path.uses(self, s.host).into_iter().enumerate() {
            let [a, b] = self.mesh.edges[u.edge];
            let axis = s
                .front
                .axes()
                .into_iter()
                .find(|&d| self.mesh.points[a][d] == self.mesh.points[b][d])
                .ok_or_else(unsupported)?;
            let expected = pair([s.opposite[j], s.opposite[(j + 1) % 4]]);
            let far = end
                .iter()
                .find(|v| pair(self.mesh.edges[v.edge]) == expected)
                .ok_or_else(unsupported)?;
            let mut outward = [0.; 3];
            outward[axis] = if self.mesh.points[a][axis] == s.front.low[axis] {
                -1.
            } else {
                1.
            };
            let reveal = *s.sides.get(j).ok_or_else(unsupported)?;
            list.push(Rim {
                edges: [u.edge, far.edge],
                supports: [[s.host, reveal], [s.back, reveal]],
                travel: [[outward; 2]; 2],
                flip_back: u.reversed == far.reversed,
                outward,
            });
        }
        Ok(list)
    }
}

pub(super) fn inset(
    mesh: &mut MeshTopology,
    face: usize,
    corners: [Point; 2],
    scale: f64,
    join_boundary: bool,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Vec<formo_api::Relation>> {
    let rings = mesh
        .faces
        .get(face)
        .ok_or_else(|| Failure::new("face", "Choose a current face."))?;
    if mesh.faces.iter().any(|f| f.len() > 1 || f[0].len() >= 7)
        && SurfaceGraph::read(mesh)?
            .editable_bands(false)
            .next()
            .is_some()
    {
        return fail(
            "opening_exists",
            "Finish the current inner panel before starting another.",
        );
    }
    let frame = Rect::support(&mesh.points, &rings[0])?;
    let axis = frame.axis;
    let mut points = corners.map(|p| p.map(|v| v * scale));
    for p in &mut points {
        if p.iter().any(|v| !v.is_finite()) || (p[axis] - frame.low[axis]).abs() >= WELD / 2. {
            return fail("plane", "Both corners must lie on the selected face.");
        }
        p[axis] = frame.low[axis];
    }
    let [low, high] = WireMesh::bounds_of(&points);
    let area = Rect { low, high, ..frame };
    if let Err(err) = area.clearance(mesh, face, None) {
        if !join_boundary || err.code != "opening_size" {
            return Err(err);
        }
        let contact = contact::Span::locate(mesh, face, area, None)?;
        let mut stored = area;
        stored.low = precise_point(stored.low, PRECISION)?;
        stored.high = precise_point(stored.high, PRECISION)?;
        let span = contact::Span::locate(mesh, face, stored, None)?;
        if span.chain != contact.chain {
            return Err(size());
        }
        let first_new = mesh.points.len();
        let cut = span.cut(mesh, face, attrs)?;
        cut.check_sides(mesh, first_new, contact.corners, axis)?;
        mesh.faces.push(vec![cut.panel()]);
        return Ok(cut.changes);
    }
    let mut stored = area.corners();
    for p in &mut stored {
        *p = precise_point(*p, PRECISION)?;
    }
    Rect {
        low: stored[0],
        high: stored[2],
        ..area
    }
    .clearance(mesh, face, None)?;
    let first = mesh.points.len();
    mesh.points.extend(stored);
    let inner = (first..first + 4).collect::<Vec<_>>();
    super::edit::insert_panel(mesh, face, inner, &[]);
    Ok(Vec::new())
}

pub(super) struct Pull {
    pub through: bool,
    pub edges: Vec<formo_api::Relation>,
    pub split: Option<usize>,
}

/// Resolve the panel on the current graph. A short inward push sweeps
/// four walls once. Subsequent edits reuse their vertices. Only when the
/// moving cap reaches the back does its loop become the new through hole.
pub(super) fn prepare_pull(
    graph: &SurfaceGraph<'_>,
    panel: usize,
    keep: bool,
) -> Result<Option<Band>> {
    let mesh = graph.mesh;
    let invalid = || {
        Failure::new(
            "pull_scope",
            "Choose an inner panel with a clear, facing surface.",
        )
    };
    let Some([rim]) = mesh.faces.get(panel).map(Vec::as_slice) else {
        return Ok(None);
    };
    if rim.len() < 4 || (rim.len() > 4 && !mesh.faces.iter().any(|f| f[0].len() >= 7)) {
        return Ok(None);
    }
    let mut candidates = graph.bands().filter(|s| s.panel == Some(panel));
    let Some(sweep) = candidates.next() else {
        return Ok(None);
    };
    if keep || candidates.next().is_some() {
        return Err(invalid());
    }
    drop(candidates);
    graph.validate(&sweep, sweep.front).map_err(|_| invalid())?;
    Ok(Some(sweep))
}
pub(super) fn pull(
    mesh: &mut MeshTopology,
    sweep: Band,
    panel: usize,
    distance: f64,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Pull> {
    super::pull::check_distance(distance)?;
    for &wall in &sweep.sides {
        super::edit::visible_face(attrs, wall)?;
    }
    let rim = &mesh.faces[panel][0];
    let k = sweep.front.axis;
    let near = sweep.front.low[k];
    let current = mesh.points[rim[0]][k];
    let sign = sweep.front.sign;
    let next = current + sign * distance;
    let through = (next - sweep.far).abs() < WELD / 2.;
    if through {
        super::edit::visible_face(attrs, sweep.back)?;
    }
    if let Some(ref contact) = sweep.support {
        if !through {
            return fail(
                "boundary_depth",
                "Push a boundary span all the way to its opposing face.",
            );
        }
        return contact::connect(mesh, attrs, panel, &sweep, contact);
    }
    let check = |plane: f64| {
        if !through && ((near - plane) * sign <= WELD || (plane - sweep.far) * sign <= WELD) {
            return fail(
                "pull_depth",
                "Push to the back or leave more than 0.1 mm on each side of the panel.",
            );
        }
        Ok(())
    };
    check(next)?;
    let mut p = mesh.points[rim[0]];
    p[k] = if through { sweep.far } else { next };
    let plane = precise_point(p, PRECISION)?[k];
    check(plane)?;
    if plane == current {
        return fail("unchanged", "No panel movement at model precision.");
    }
    if current == near {
        let cap = rim
            .iter()
            .map(|&v| {
                let mut p = mesh.points[v];
                p[k] = plane;
                p
            })
            .collect();
        super::pull::move_panel(mesh, panel, cap, None);
    } else {
        for &v in rim {
            mesh.points[v][k] = plane;
        }
    }
    Ok(finish(mesh, panel, through.then_some(sweep.back)))
}

/// A completed sweep transfers the moved rim to the opposing face. Common
/// edit bookkeeping then retires the old panel, never the support or its paint.
pub(super) fn finish(mesh: &mut MeshTopology, panel: usize, back: Option<usize>) -> Pull {
    if let Some(face) = back {
        let hole = std::mem::take(&mut mesh.faces[panel][0]);
        mesh.faces[face].push(hole);
    }
    Pull {
        through: back.is_some(),
        edges: Vec::new(),
        split: None,
    }
}

/// Small display hints derived only from the current geometry. These are
/// picks for this drawing, never persistent IDs or permission to edit.
#[derive(Debug)]
pub struct Opening {
    pub panel: Option<Panel>,
    pub rims: Vec<Rim>,
    /// A paired edge with no safe slide must not start a placement drag.
    pub blocked_edges: Vec<usize>,
}

#[derive(Debug)]
pub struct Panel {
    pub face: usize,
    pub opposite: usize,
    pub depth: f64,
    /// A span touching an existing boundary currently needs a complete cut.
    pub through_only: bool,
}

#[derive(Debug)]
pub struct Rim {
    /// Original edge ordinals on the two skins.
    pub edges: [usize; 2],
    /// The skin and reveal incident on each edge. Other surfaces of the
    /// same occurrence can still obscure the grip.
    pub supports: [[usize; 2]; 2],
    /// Local unit vector normal to the edge, pointing out of the void.
    pub outward: Point,
    /// Movement of each endpoint per unit width, ordered as edges[0].
    pub travel: [[Point; 2]; 2],
    /// Reverse the stored second segment to match the first.
    pub flip_back: bool,
}

// A floor can be the third surface attached to a moving door vertex.
// Derive the protected set from actual vertex incidence. This also keeps
// unrelated hidden geometry from blocking an edit on the opposite jamb.
pub(super) fn protected_vertices(
    mesh: &MeshTopology,
    attrs: Option<&formo_api::MeshAttributes>,
) -> std::collections::HashSet<usize> {
    let mut protected = std::collections::HashSet::new();
    for &edge in &mesh.hidden {
        protected.extend(mesh.edges[edge]);
    }
    if let Some(attrs) = attrs {
        for face in attrs.faces.iter().filter(|row| row.hidden) {
            if let Some(loops) = mesh.faces.get(face.face) {
                protected.extend(loops.iter().flatten().copied());
            }
        }
    }
    protected
}

impl Rim {
    fn blocked(&self, mesh: &MeshTopology, protected: &std::collections::HashSet<usize>) -> bool {
        self.edges
            .iter()
            .any(|&edge| mesh.edges[edge].iter().any(|v| protected.contains(v)))
    }
    fn visible(&self, mesh: &MeshTopology, attrs: &formo_api::MeshAttributes) -> Result<()> {
        if self.blocked(mesh, &protected_vertices(mesh, Some(attrs))) {
            return fail(
                "hidden",
                "An opening vertex belongs to a hidden face or edge.",
            );
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct EditControls {
    pub pulls: Vec<usize>,
    pub opening: Option<Opening>,
    pub dividers: super::Dividers,
}

/// Resolve drawing hints on stored edges, keeping curve runs separate from divider hints.
pub(in crate::model) fn edit_controls(
    wire: &WireMesh,
    attrs: Option<&formo_api::MeshAttributes>,
) -> EditControls {
    if wire.faces.is_empty() || wire.cylinder.is_some() {
        return EditControls::default();
    }
    let Ok(mut mesh) = super::local_wire(wire) else {
        return EditControls::default();
    };
    if wire.explicit.is_none() && !super::compact_pull_source(&mesh) {
        return EditControls::default();
    }
    let protected = protected_vertices(&mesh, attrs);
    if wire.explicit.is_some()
        && wire.radial.is_none()
        && super::circular::closed(&wire.edges, &wire.edge_roles)
    {
        // tag_wire already verified the complete opposing sweep on
        // this immutable graph. No need to run it again for each draw.
        let mut controls = EditControls::default();
        if protected.is_empty() {
            controls.pulls.extend(super::circular::panel(wire));
        }
        return controls;
    }
    let vertical =
        (wire.explicit.is_some() && wire.radial.is_some()).then(|| std::mem::take(&mut mesh.soft));
    let arc_pulls = (wire.explicit.is_some() && !wire.edge_roles.is_empty()).then(|| {
        super::pull::arc_faces(
            &mut mesh,
            &wire.edge_roles,
            attrs.unwrap_or(&Default::default()),
            &protected,
        )
        .unwrap_or_default()
    });
    if let Some(s) = vertical {
        mesh.soft = s;
    }
    let Ok(graph) = SurfaceGraph::read(&mesh) else {
        return EditControls::default();
    };
    let pulls = arc_pulls
        .unwrap_or_else(|| graph.pullable_faces(attrs.unwrap_or(&Default::default()), &protected));
    if wire.explicit.is_none() {
        return EditControls {
            pulls,
            ..Default::default()
        };
    }
    let mut controls = opening_hints(&graph);
    if let Some(opening) = controls.as_mut() {
        opening.rims.retain(|rim| {
            if rim.blocked(&mesh, &protected) {
                opening.blocked_edges.extend(rim.edges);
                false
            } else {
                true
            }
        });
    }
    EditControls {
        pulls,
        opening: controls,
        dividers: super::seam::hints(&graph, &protected),
    }
}

fn possible(mesh: &MeshTopology) -> bool {
    mesh.faces.iter().any(|f| f[0].len() >= 7 || f.len() > 1)
}

/// Controls that must still resolve on the actual stored mesh after an edit.
#[derive(Default)]
pub(super) struct Retained {
    pub(super) opening: Option<Opening>,
    pub(super) caps: Vec<usize>,
    pub(super) divider: Option<(usize, Point)>,
}

pub(super) fn graph_controls(mesh: &MeshTopology) -> Result<Retained> {
    let graph = SurfaceGraph::read(mesh)?;
    Ok(stored_controls(&graph))
}

pub(super) fn stored_controls(graph: &SurfaceGraph<'_>) -> Retained {
    // Preserve attached panels. An undivided prism face can intentionally
    // become a divided surface, e.g. when drawing the first window on it.
    let caps = (0..graph.mesh.faces.len())
        .filter(|&i| graph.attached_cap(i))
        .collect();
    Retained {
        opening: opening_hints(graph),
        caps,
        divider: None,
    }
}

impl Retained {
    /// A closing step compacts both wall and edge ordinals. Only a
    /// unique surviving control may be checked at its new address.
    pub(super) fn remap(&mut self, changes: &[formo_api::Relation]) -> Result<()> {
        use formo_api::{Element, ElementKind};
        let index: std::collections::HashMap<_, _> = changes
            .iter()
            .map(|r| (r.source, r.targets.as_slice()))
            .collect();
        let map = |kind, slot: &mut usize| -> Result<()> {
            if let Some(&targets) = index.get(&Element { kind, index: *slot }) {
                let [i] = targets else {
                    return fail(
                        "opening_controls",
                        "An opening or pull would lose its control.",
                    );
                };
                *slot = *i;
            }
            Ok(())
        };
        for i in &mut self.caps {
            map(ElementKind::Face, i)?;
        }
        if let Some(open) = &mut self.opening {
            if let Some(panel) = &mut open.panel {
                map(ElementKind::Face, &mut panel.face)?;
                map(ElementKind::Face, &mut panel.opposite)?;
            }
            for e in open
                .rims
                .iter_mut()
                .flat_map(|r| &mut r.edges)
                .chain(&mut open.blocked_edges)
            {
                map(ElementKind::Edge, e)?;
            }
        }
        if let Some((edge, _)) = &mut self.divider {
            map(ElementKind::Edge, edge)?;
        }
        Ok(())
    }

    pub(super) fn check(
        self,
        mesh: &MeshTopology,
        attrs: &formo_api::MeshAttributes,
    ) -> Result<()> {
        if self.opening.is_none() && self.caps.is_empty() && self.divider.is_none() {
            return Ok(());
        }
        let graph = SurfaceGraph::read(mesh)?;
        self.check_on(&graph, attrs, false, None)
    }

    pub(super) fn check_on(
        self,
        graph: &SurfaceGraph<'_>,
        attrs: &formo_api::MeshAttributes,
        scaled: bool,
        arc_cap: Option<usize>,
    ) -> Result<()> {
        if let Some((edge, direction)) = self.divider {
            super::seam::verify(graph, edge, direction, attrs)?;
        }
        if self.caps.iter().any(|&i| !graph.can_continue(i, arc_cap)) {
            return fail(
                "opening_controls",
                "The edit would prevent further adjustment of a local pull.",
            );
        }
        if let Some(prev) = self.opening {
            prev.check_openings(graph, scaled)?;
        }
        Ok(())
    }
}

impl Band {
    pub(super) fn stop(&self, mesh: &MeshTopology, face: usize) -> formo_api::PullStop {
        formo_api::PullStop {
            opposite: self.back,
            through_only: self.support.is_some(),
            depth_m: (mesh.points[mesh.faces[face][0][0]][self.front.axis] - self.far).abs(),
        }
    }
}

pub(super) fn opening_hints(graph: &SurfaceGraph<'_>) -> Option<Opening> {
    let mesh = graph.mesh;
    if !possible(mesh) {
        return None;
    }
    let mut panel = None;
    let mut rims = Vec::new();
    for s in graph.editable_bands(true) {
        if let Some(face) = s.panel {
            if panel.is_some() {
                return None;
            }
            let hint = s.stop(mesh, face);
            panel = Some(Panel {
                face,
                opposite: hint.opposite,
                through_only: hint.through_only,
                depth: hint.depth_m,
            })
        } else {
            rims.extend(graph.edges(&s).ok()?);
        }
    }
    let mut blocked_edges = Vec::new();
    slide::hints(graph, &mut rims, &mut blocked_edges);
    (panel.is_some() || !rims.is_empty() || !blocked_edges.is_empty()).then_some(Opening {
        panel,
        rims,
        blocked_edges,
    })
}

impl Opening {
    /// A face division appends edges, so each existing pair of rim edges
    /// must still address the same movable side. Either skin can be first
    /// after splitting the host face. The face containing a panel can change.
    fn check_openings(&self, graph: &SurfaceGraph<'_>, scaled: bool) -> Result<()> {
        let lost = || {
            Failure::new(
                "opening_controls",
                "This edit would remove an opening or panel control.",
            )
        };
        let next = opening_hints(graph).ok_or_else(lost)?;
        if let Some(panel) = &self.panel {
            let other = next.panel.as_ref().ok_or_else(lost)?;
            if other.face != panel.face
                // A scale changes metric depth but cannot replace the back
                // face. A split can change that ordinal but not depth.
                || if scaled { other.opposite != panel.opposite } else { other.depth != panel.depth }
                || other.through_only != panel.through_only
            {
                return Err(lost());
            }
        }
        let available: std::collections::HashMap<_, _> = next
            .rims
            .iter()
            .map(|r| (pair(r.edges), r.outward))
            .collect();
        if self.rims.iter().any(|r| {
            available.get(&pair(r.edges)).is_none_or(|v| {
                // After anisotropic scaling, both endpoints still belong
                // to this pair, but their in-plane normal may rotate.
                !scaled
                    && r.outward
                        .into_iter()
                        .zip(v)
                        .map(|(a, b)| a * b)
                        .sum::<f64>()
                        < 0.9999
            })
        }) {
            return Err(lost());
        }
        Ok(())
    }
}

pub(super) fn shifted(
    mesh: &MeshTopology,
    edge: usize,
    distance: f64,
    attrs: &formo_api::MeshAttributes,
    retained_controls: &mut Option<Opening>,
) -> Result<Vec<VertexPosition>> {
    let endpoints = mesh
        .edges
        .get(edge)
        .copied()
        .ok_or_else(|| Failure::new("edge", "Choose an opening edge."))?;
    let graph = SurfaceGraph::read(mesh)?;
    *retained_controls = opening_hints(&graph);
    if let Some(hole) = graph.uses[edge]
        .iter()
        .map(|&i| graph.corners.at(i))
        .find(|u| u.ring > 0)
    {
        return slide::shifted(&graph, hole, distance, attrs);
    }
    // An open span at the outer boundary must preserve every floor
    // segment and the original contact strip.
    let index = &graph;
    let mut candidates = graph.uses[edge].iter().flat_map(|&i| {
        let u = graph.corners.at(i);
        let n = mesh.faces[u.face][0].len();
        let steps = if n >= 7 { 3 } else { 0 };
        (0..steps).filter_map(move |j| {
            let path = Path::Span((u.corner + n - j) % n);
            index.band(u.face, path).ok().filter(|s| s.panel.is_none())
        })
    });
    let s = candidates.next().ok_or_else(unsupported)?;
    if candidates.next().is_some() {
        return Err(unsupported());
    }
    graph.validate(&s, s.front)?;
    let grip = graph
        .edges(&s)?
        .into_iter()
        .find(|r| r.edges[0] == edge)
        .ok_or_else(unsupported)?;
    grip.visible(mesh, attrs)?;
    let k = grip
        .outward
        .iter()
        .position(|&v| v != 0.)
        .ok_or_else(unsupported)?;
    let lower = grip.outward[k] < 0.;
    let x = if lower {
        s.front.low[k] - distance
    } else {
        s.front.high[k] + distance
    };
    let check = |value: f64| {
        if !value.is_finite() {
            return Err(size());
        }
        let mut next = s.front;
        if lower {
            next.low[k] = value;
        } else {
            next.high[k] = value;
        }
        graph.validate(&s, next)
    };
    check(x)?;
    let mut moved = Vec::with_capacity(4);
    for i in endpoints.into_iter().chain(mesh.edges[grip.edges[1]]) {
        let mut p = mesh.points[i];
        p[k] = x;
        let point = precise_point(p, PRECISION)?;
        if moved.is_empty() {
            check(point[k])?;
        }
        moved.push(VertexPosition { vertex: i, point });
    }
    Ok(moved)
}
