// SPDX-License-Identifier: GPL-3.0-or-later
//! Terrain remains a normal editable, triangulated mesh. Recheck the current
//! plan before sculpting, including after generic edits and FM round trips.
use super::{
    explicit::{boundary, pair},
    fail,
    geometry::{precise_point, Mesh, Point},
    Result,
};
use crate::terrain_triangulation::{triangulate, Operation};
use formo_api::MeshTopology;
use std::{
    collections::{HashMap, HashSet},
    f64::consts::PI,
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Display {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survey: Option<usize>,
    pub show_contours: bool,
    pub spacing: f64,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            survey: None,
            show_contours: true,
            spacing: 1.,
        }
    }
}
impl Display {
    pub(super) fn valid(self) -> bool {
        (0.001..=1e6).contains(&self.spacing)
    }
    /// Decorative chords from the already visible triangles. They are
    /// never fed back into picking, snapping, history or edge numbering.
    pub fn contours(
        self,
        triangles: impl Iterator<Item = [[f32; 3]; 3]> + Clone,
        site: &super::survey::Book,
        remaining: &mut usize,
        mut emit: impl FnMut([[f32; 3]; 2], bool),
    ) {
        use crate::section_clip::{clip_triangles, crossed_heights, ClipRows};
        if *remaining == 0 || !self.show_contours || !self.valid() {
            return;
        }
        let (min, max) = triangles
            .clone()
            .flatten()
            .map(|p| p[2] as f64)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| {
                (a.min(z), b.max(z))
            });
        if min >= max {
            return;
        }
        let altitude = site.altitude(self.survey).unwrap_or_default();
        let start = ((min + altitude) / self.spacing).floor() as i64 + 1;
        let levels = (start..start + 2001)
            .map(|i| i as f64 * self.spacing - altitude)
            .take_while(|&h| h < max)
            .collect::<Vec<_>>();
        let mut kept = ClipRows::default();
        let mut cut = ClipRows::default();
        for triangle in triangles {
            let row = std::array::from_fn(|i| triangle[i / 3][i % 3] as f64);
            for i in crossed_heights(&row, &levels) {
                if *remaining == 0 {
                    return;
                }
                *remaining -= 1;
                cut.flat.clear();
                cut.rows.clear();
                clip_triangles(
                    std::iter::once((0, &row)),
                    [0., 0., 1., levels[i]],
                    true,
                    &mut kept,
                    &mut cut,
                );
                if let [a, b, c, d, e, f] = cut.flat[..] {
                    let pts = [[a, b, c], [d, e, f]].map(|p| p.map(|x| x as f32));
                    if pts[0] != pts[1] {
                        emit(pts, (start + i as i64) % 5 == 0);
                    }
                }
            }
        }
    }
}

pub(crate) fn cosine_weight(angle: f64) -> f64 {
    #[cfg(feature = "python")]
    let c = crate::cos(angle);
    #[cfg(not(feature = "python"))]
    let c = angle.cos();
    0.5 * (1. + c)
}

pub(super) fn protected(a: &formo_api::MeshAttributes) -> bool {
    a.edges.iter().any(|e| e.protected)
        || a.faces
            .iter()
            .any(|f| f.protected || f.hidden || f.texture.is_some() || f.back_texture.is_some())
}

pub(super) fn upright(frame: &formo_api::Placement) -> bool {
    frame.frame.0[2] == [0., 0., 1.] && frame.frame.transposed().0[2] == [0., 0., 1.]
}

// Surface editability is a property of the stored mesh and the composed
// occurrence, not the presence of terrain display settings alone.
pub(super) fn check_independent(root: &super::Creation, site: &super::survey::Book) -> Result<()> {
    let invalid = || formo_api::Failure::new("terrain", "Choose one independent terrain surface.");
    let group = root.container.as_ref().ok_or_else(invalid)?;
    let display = group.terrain.ok_or_else(invalid)?;
    let [surface] = group.children.as_slice() else {
        return Err(invalid());
    };
    let mesh = surface.mesh.as_ref().ok_or_else(invalid)?;
    if !display.valid()
        || display.survey.is_some_and(|i| i >= site.surveys.len())
        || group.text.is_some()
        || root.mesh.is_some()
        || root.source_id().is_some()
        || root.object.child_count != 1
        || surface.object.child_count != 0
        || surface.container.is_some()
        // Whole-group scaling already resized the stored triangles and
        // placements. Only the root records those absolute grip values.
        || surface.object.scale_factors.is_some()
        || [root, surface].iter().any(|row| {
            let o = &row.object;
            o.translation.is_none()
                || o.prototype_id.is_some()
                || o.instance_scale.is_some()
                || !o.editable
                || o.hidden
                || o.locked
        })
        || !mesh.is_explicit()
        || mesh.has_hidden_elements()
        || mesh.has_rims()
        || mesh.pictures().is_some()
        || mesh.attributes().is_some_and(protected)
    {
        return Err(invalid());
    }
    check_plan(&super::topology::local(mesh)?)?;
    check_pose(root, root.pose())
}

// Placement is different for every array element, even though all elements
// can use the same immutable triangulation proof.
pub(super) fn check_pose(root: &super::Creation, pose: super::hierarchy::Pose) -> Result<()> {
    let [surface] = root.children() else {
        return fail("terrain", "Choose one independent terrain surface.");
    };
    let frame = formo_api::Placement::from(pose.child(surface.pose())?);
    if !upright(&frame) {
        return fail("terrain", "Keep the terrain upright.");
    }
    let mesh = surface
        .mesh
        .as_ref()
        .ok_or_else(super::hierarchy::missing)?;
    for &point in &mesh.wire().points {
        precise_point(
            frame.transform_point(point),
            "The placed terrain loses precision.",
        )?;
    }
    Ok(())
}

pub(super) fn brush_height([x, y, z]: Point, start: Point, radius: f64, height: f64) -> f64 {
    let d = (x - start[0]).hypot(y - start[1]);
    if d >= radius {
        z
    } else {
        z + height * cosine_weight(PI * d / radius)
    }
}

pub(super) fn at_height(frame: &formo_api::Placement, p: Point, z: f64) -> Result<Point> {
    let point = precise_point(
        [p[0], p[1], z - frame.origin[2]],
        "The elevation loses precision.",
    )?;
    let stored = frame.transform_point(point);
    precise_point(stored, "The placed surface loses precision.")?;
    if (stored[2] - z).abs() >= 0.00005 {
        return fail("precision", "Cannot preserve the requested height.");
    }
    Ok(point)
}

/// Match the original palette's nearest whole number of cells, including ties.
pub fn cells(span: f64, cell: f64) -> usize {
    (span.abs() / cell.abs().max(0.001))
        .round_ties_even()
        .clamp(1., 200.) as usize
}
pub(super) fn side(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
pub(super) fn length(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn bounds(points: impl Iterator<Item = Point>) -> [Point; 2] {
    points.fold(
        [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
        |[mut lo, mut hi], p| {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
            [lo, hi]
        },
    )
}

pub(super) struct Surface {
    pub points: Vec<Point>,
    pub triangles: Vec<[usize; 3]>,
}

impl Surface {
    /// Peel only across long *exposed* edges in plan. The directed boundary
    /// of each upward triangle finds its neighbour without rescanning the TIN.
    /// A long internal diagonal alone never opens a hole.
    pub(super) fn limit_rim(mut self, max_side: f64) -> Result<Self> {
        if !max_side.is_finite() || max_side < 0. {
            return fail("terrain", "Use a non-negative maximum plan length.");
        }
        if max_side == 0. {
            return Ok(self);
        }
        let mut owner = HashMap::new();
        for (i, triangle) in self.triangles.iter().enumerate() {
            for edge in boundary(triangle) {
                if owner.insert(edge, i).is_some() {
                    return fail("terrain", "Ambiguous terrain triangle adjacency.");
                }
            }
        }
        let long = |a: usize, b: usize| length(self.points[a], self.points[b]) > max_side;
        let mut removed = vec![false; self.triangles.len()];
        let mut exposed = Vec::new();
        for (&[a, b], &i) in &owner {
            if !removed[i] && !owner.contains_key(&[b, a]) && long(a, b) {
                removed[i] = true;
                exposed.push(i);
            }
        }
        while let Some(i) = exposed.pop() {
            for [a, b] in boundary(&self.triangles[i]) {
                if let Some(&j) = owner.get(&[b, a]) {
                    if !removed[j] && long(a, b) {
                        removed[j] = true;
                        exposed.push(j);
                    }
                }
            }
        }
        let mut keep = removed.iter();
        self.triangles.retain(|_| !*keep.next().unwrap());
        if self.triangles.is_empty() {
            return fail("terrain", "Increase the longest side to retain terrain triangles.");
        }
        // Preserve the original station order. Only the new surface is
        // compacted. The original observations and source wires stay intact.
        let mut remap = vec![usize::MAX; self.points.len()];
        for &v in self.triangles.iter().flatten() {
            remap[v] = 0;
        }
        let mut points = Vec::new();
        for (i, p) in self.points.into_iter().enumerate() {
            if remap[i] == 0 {
                remap[i] = points.len();
                points.push(p);
            }
        }
        for v in self.triangles.iter_mut().flatten() {
            *v = remap[*v];
        }
        self.points = points;
        Ok(self)
    }

    pub fn mesh(self, origin: Point, max_side: f64) -> Result<Mesh> {
        let mut edges = vec![];
        let mut soft = vec![];
        let mut seen = HashMap::new();
        let mut faces = vec![];
        for t in self.triangles {
            for e in boundary(&t) {
                if let Some(&i) = seen.get(&pair(e)) {
                    soft.push(i);
                } else {
                    seen.insert(pair(e), edges.len());
                    edges.push(e);
                }
            }
            faces.push(vec![t.to_vec()]);
        }
        let points = self
            .points
            .into_iter()
            .map(|p| {
                precise_point(
                    std::array::from_fn(|i| p[i] - origin[i]),
                    "The terrain loses local precision.",
                )
            })
            .collect::<Result<_>>()?;
        let graph = MeshTopology {
            points,
            edges,
            faces,
            soft,
            hidden: vec![],
            curved: vec![],
        };
        check_plan_with_rim(&graph, max_side)?;
        Mesh::explicit(graph, 1., &mut Vec::new())
    }
}

#[test]
fn rim_peeling_follows_newly_exposed_edges_in_either_order() {
    let points = vec![
        [0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.],
        [3., 0., 0.], [2., 1., 0.],
    ];
    // The second triangle in the extension has only short outside edges.
    // Its diagonal becomes exposed only after removing the first triangle.
    for reverse in [false, true] {
        let mut triangles = vec![[0, 1, 2], [0, 2, 3], [1, 4, 5], [1, 5, 2]];
        if reverse {
            triangles.reverse();
        }
        let ground = Surface { points: points.clone(), triangles }.limit_rim(1.).unwrap();
        assert_eq!(ground.points, points[..4]);
        assert_eq!(ground.triangles.len(), 2);
        assert!(ground.mesh([0.; 3], 1.).is_ok());
    }
}

// Upward triangles cancel on opposite half-edges. If the remaining directed
// boundary is a simple loop, its winding number bounds the covering degree by
// one. Preserving XY then preserves clearance during the entire vertical lift.
pub(super) fn check_plan(g: &MeshTopology) -> Result<()> {
    check_plan_with_rim(g, 0.)
}

fn check_plan_with_rim(g: &MeshTopology, max_side: f64) -> Result<()> {
    let bad = || {
        formo_api::Failure::new(
            "terrain",
            "Choose a single upward triangulated surface without holes, overlaps or loose edges.",
        )
    };
    if g.faces.is_empty() || !g.hidden.is_empty() || !g.curved.is_empty() {
        return Err(bad());
    }
    let mut directed = HashSet::new();
    for face in &g.faces {
        let [t] = face.as_slice() else {
            return Err(bad());
        };
        let &[a, b, c] = t.as_slice() else {
            return Err(bad());
        };
        if side(g.points[a], g.points[b], g.points[c]) <= 1e-10
            || !boundary(t).all(|e| directed.insert(e))
        {
            return Err(bad());
        }
    }
    let mut next = HashMap::new();
    for &[a, b] in &g.edges {
        let (u, v) = match (directed.contains(&[a, b]), directed.contains(&[b, a])) {
            (true, true) => continue,
            (false, false) => return Err(bad()),
            (true, false) => (a, b),
            (false, true) => (b, a),
        };
        if max_side > 0. && length(g.points[u], g.points[v]) > max_side {
            return fail("terrain", "The stored terrain exceeds the longest side in plan.");
        }
        if next.insert(u, v).is_some() {
            return Err(bad());
        }
    }
    let start = *next.keys().next().ok_or_else(bad)?;
    let mut a = start;
    let mut rim = vec![];
    loop {
        let b = next.remove(&a).ok_or_else(bad)?;
        rim.push([a, b]);
        if b == start {
            break;
        }
        a = b;
    }
    if !next.is_empty() || g.points.len() + g.faces.len() != g.edges.len() + 1 {
        return Err(bad());
    }
    for (i, &[a, b]) in rim.iter().enumerate() {
        let [p, q] = [a, b].map(|k| g.points[k]);
        for &[c, d] in &rim[..i] {
            if b == c || d == a {
                continue;
            }
            let [r, s] = [c, d].map(|k| g.points[k]);
            if (0..2).any(|k| p[k].max(q[k]) < r[k].min(s[k]) || r[k].max(s[k]) < p[k].min(q[k])) {
                continue;
            }
            if side(p, q, r) * side(p, q, s) <= 0. && side(r, s, p) * side(r, s, q) <= 0. {
                return Err(bad());
            }
        }
    }
    Ok(())
}

struct Grid {
    nx: usize,
    ny: usize,
    dx: f64,
    dy: f64,
    lo: Point,
    hi: Point,
}
impl Grid {
    fn new([lo, hi]: [Point; 2], cell: f64) -> Result<Self> {
        let [w, h] = [0, 1].map(|i| hi[i] - lo[i]);
        if !(w >= 0.001 && h >= 0.001 && cell >= 0.001 && cell.is_finite()) {
            return fail(
                "terrain",
                "Use positive width, depth and spacing of at least 1 mm.",
            );
        }
        let [nx, ny] = [w, h].map(|s| cells(s, cell));
        if 3 * nx * ny + nx + ny > super::linework::MAX_ITEMS {
            return fail(
                "limit",
                "Increase cell spacing to keep the terrain within 8192 edges.",
            );
        }
        Ok(Self {
            nx,
            ny,
            lo,
            hi,
            dx: w / nx as f64,
            dy: h / ny as f64,
        })
    }
    fn count(&self) -> usize {
        (self.nx + 1) * (self.ny + 1)
    }
    fn xy(&self, i: usize, j: usize) -> Point {
        [
            if i == self.nx {
                self.hi[0]
            } else {
                self.lo[0] + self.dx * i as f64
            },
            if j == self.ny {
                self.hi[1]
            } else {
                self.lo[1] + self.dy * j as f64
            },
            self.lo[2],
        ]
    }
    fn surface(&self, z: &[f64], keep: impl Fn(Point) -> bool) -> Surface {
        let mut points = vec![];
        let mut triangles = vec![];
        let mut mapped = vec![usize::MAX; self.count()];
        let n = self.nx + 1;
        for j in 0..self.ny {
            for i in 0..self.nx {
                let [x, y, _] = self.xy(i, j);
                if !keep([x + 0.5 * self.dx, y + 0.5 * self.dy, 0.]) {
                    continue;
                }
                let k = j * n + i;
                let [a, b, c, d] = [k, k + 1, k + n + 1, k + n].map(|v| {
                    if mapped[v] == usize::MAX {
                        let [x, y, _] = self.xy(v % n, v / n);
                        mapped[v] = points.len();
                        points.push([x, y, z[v]]);
                    }
                    mapped[v]
                });
                triangles.extend(if (i + j) % 2 == 0 {
                    [[a, b, c], [a, c, d]]
                } else {
                    [[a, b, d], [b, c, d]]
                });
            }
        }
        Surface { points, triangles }
    }
}

pub(super) fn grid(start: Point, end: Point, cell: f64, relief: f64, seed: u32) -> Result<Surface> {
    let g = Grid::new(bounds([start, end].into_iter()), cell)?;
    if !relief.is_finite() || relief < 0. {
        return fail("terrain", "Use a nonnegative relief.");
    }
    let mut z = vec![0.; g.count()];
    if relief > 0. {
        // Three octaves of smooth value noise. The seed belongs to the
        // gesture so a dry run and the eventual edit see the same heights.
        let mut state = seed as u64;
        let span = (g.hi[0] - g.lo[0]).max(g.hi[1] - g.lo[1]);
        for octave in [1., 2., 4.] {
            let wave = span / (2.5 * octave);
            let lattice: [f64; 144] = std::array::from_fn(|_| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 11) as f64 / (1u64 << 52) as f64 - 1.
            });
            let mix = |a, b, t: f64| b + (a - b) * cosine_weight(PI * t);
            for (k, value) in z.iter_mut().enumerate() {
                let [x, y, _] = g.xy(k % (g.nx + 1), k / (g.nx + 1));
                let (u, v) = ((x - g.lo[0]) / wave, (y - g.lo[1]) / wave);
                let q = (v as usize) * 12 + u as usize;
                let row = |i: usize| mix(lattice[i], lattice[i + 1], u.fract());
                *value += mix(row(q), row(q + 12), v.fract()) / octave;
            }
        }
        let mean = z.iter().sum::<f64>() / z.len() as f64;
        let peak = z.iter().map(|h| (h - mean).abs()).fold(0., f64::max);
        if peak > 1e-12 {
            for h in &mut z {
                *h = (*h - mean) * relief / peak;
            }
        }
    }
    for h in &mut z {
        *h += start[2];
    }
    Ok(g.surface(&z, |_| true))
}

pub(super) fn survey(points: Vec<Point>) -> Result<Surface> {
    let mut seen = HashMap::new();
    let mut merged: Vec<Point> = Vec::new();
    let mut counts = vec![];
    for p in points {
        let key = [0, 1].map(|i| (p[i] / 0.001).round_ties_even() as i64);
        let k = *seen.entry(key).or_insert_with(|| {
            counts.push(0usize);
            merged.push([p[0], p[1], 0.]);
            merged.len() - 1
        });
        counts[k] += 1;
        merged[k][2] += p[2];
    }
    for (p, n) in merged.iter_mut().zip(counts) {
        p[2] /= n as f64;
    }
    let n = merged.len();
    if !(3..=2048).contains(&n) {
        return fail("terrain", "Use 3 to 2048 distinct survey points.");
    }
    let [lo, hi] = bounds(merged.iter().copied());
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let mut xy = merged
        .iter()
        .map(|p| [0, 1].map(|i| (p[i] - (lo[i] + hi[i]) * 0.5) / span))
        .collect::<Vec<_>>();
    let mut order = (0..n).collect::<Vec<_>>();
    order.sort_by(|&i, &j| {
        let col = |k: usize| (xy[k][0] * 64.).round_ties_even();
        col(i)
            .partial_cmp(&col(j))
            .unwrap()
            .then_with(|| xy[i][1].total_cmp(&xy[j][1]))
    });
    xy.extend([[-1e4, -1e4], [1e4, -1e4], [0., 1e4]]);
    let triangles = triangulate(&xy, &order, true, Operation::compute);
    if triangles.is_empty() {
        return fail("terrain", "Choose non-collinear survey points.");
    }
    Ok(Surface {
        points: merged,
        triangles,
    })
}

pub(super) fn hull(mut p: Vec<Point>) -> Vec<Point> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| a[..2] == b[..2]);
    let mut out = vec![];
    for _ in 0..2 {
        let start = out.len();
        for &q in &p {
            while out.len() >= start + 2 && side(out[out.len() - 2], out[out.len() - 1], q) <= 0. {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        p.reverse();
    }
    out
}

pub(super) fn contours(mut segments: Vec<[Point; 2]>, cell: f64) -> Result<Surface> {
    segments.retain(|&[a, b]| length(a, b) > 0.001);
    let extent = bounds(segments.iter().flatten().copied());
    let [lo, hi] = extent;
    let cell = if cell == 0. {
        ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 50.).max(0.1)
    } else {
        cell
    };
    let g = Grid::new(extent, cell)?;
    let step = 0.5 * g.dx.min(g.dy);
    let mut count = vec![0usize; g.count()];
    let mut z = vec![0.; g.count()];
    let mut left = 500_000;
    let n = g.nx + 1;
    for &[a, b] in &segments {
        let m = (length(a, b) / step).ceil().max(1.) as usize;
        if m > left {
            return fail("limit", "Reduce the contour count or use a coarser grid.");
        }
        left -= m;
        for k in 0..=m {
            let t = k as f64 / m as f64;
            let at = |i: usize| a[i] + t * (b[i] - a[i]);
            let i = (((at(0) - lo[0]) / g.dx).round_ties_even() as usize).min(g.nx);
            let j = (((at(1) - lo[1]) / g.dy).round_ties_even() as usize).min(g.ny);
            count[j * n + i] += 1;
            z[j * n + i] += at(2);
        }
    }
    let outline = hull(segments.into_iter().flatten().collect());
    if outline.len() < 3 {
        return fail("terrain", "Select non-collinear contour lines.");
    }
    // Fixed contour nodes and mirrored outer neighbours, red-black SOR.
    let mut sum = 0.;
    let mut fixed = 0;
    for (v, &k) in z.iter_mut().zip(&count) {
        if k > 0 {
            *v /= k as f64;
            sum += *v;
            fixed += 1;
        }
    }
    for (v, &k) in z.iter_mut().zip(&count) {
        if k == 0 {
            *v = sum / fixed as f64;
        }
    }
    let omega = 2. / (1. + (PI / (n.max(g.ny + 1) as f64)).sin());
    let tol = (hi[2] - lo[2]).max(1e-6) * 1e-5;
    for _ in 0..4000 {
        let mut change = 0f64;
        for parity in 0..2 {
            for k in 0..z.len() {
                let (i, j) = (k % n, k / n);
                if count[k] != 0 || (i + j) % 2 != parity {
                    continue;
                }
                let avg = 0.25
                    * (z[if i == 0 { k } else { k - 1 }]
                        + z[if i == g.nx { k } else { k + 1 }]
                        + z[if j == 0 { k } else { k - n }]
                        + z[if j == g.ny { k } else { k + n }]);
                let delta = omega * (avg - z[k]);
                z[k] += delta;
                change = change.max(delta.abs());
            }
        }
        if change < tol {
            let walls = outline
                .iter()
                .copied()
                .zip(outline.iter().cycle().copied().skip(1))
                .map(|(a, b)| (a, b, -step * length(a, b)))
                .collect::<Vec<_>>();
            return Ok(g.surface(&z, |p| {
                walls.iter().all(|&(a, b, limit)| side(a, b, p) >= limit)
            }));
        }
    }
    fail(
        "terrain",
        "The contour elevations did not converge. Adjust the spacing.",
    )
}
