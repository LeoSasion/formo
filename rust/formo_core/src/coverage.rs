// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
use crate::facegeom::{length, projected_triangles, Hypot, V3};

fn point(x: &[f64]) -> V3 {
    V3(x[0] as f32, x[1] as f32, x[2] as f32)
}

pub type Region = (Vec<[f32; 3]>, Vec<Vec<[f32; 3]>>);

/// A fan's first triangle can hug a circular opening closely enough to
/// pick the wrong side. Use the first largest triangle, even for ties.
fn largest_centroid(triangles: &[[u32; 3]], vertex: impl Fn(u32) -> V3, h: Hypot) -> Option<V3> {
    let mut best = None;
    for &tri in triangles {
        let [a, b, c] = tri.map(&vertex);
        let cross = b.sub(a).cross(c.sub(a), h);
        let size = cross.dot(cross, h);
        if best.is_none_or(|(previous, _)| size > previous) {
            best = Some((size, [a, b, c]));
        }
    }
    let (_, [a, b, c]) = best?;
    Some(a.add(b).add(c).div(3.))
}

/// Each region uses its own first corner as origin, but every region in
/// the rebuild projects onto the same Qt plane axes.
pub fn region_probe(
    (mut points, holes): Region,
    (u, v): (V3, V3),
    h: Hypot,
) -> Result<Option<V3>, &'static str> {
    if points.len() < 3 {
        return Ok(None);
    }
    let mut starts = vec![0, points.len()];
    for hole in holes {
        points.extend(hole);
        starts.push(points.len());
    }
    let count = u32::try_from(points.len()).map_err(|_| "too many region points")?;
    let ids: Vec<_> = (0..count).collect();
    let rings: Vec<_> = starts.windows(2).map(|s| &ids[s[0]..s[1]]).collect();
    let vertex = |i: u32| {
        let [x, y, z] = points[i as usize];
        V3(x, y, z)
    };
    let origin = vertex(0);
    let triangles = projected_triangles(&rings, |i| {
        let rel = vertex(i).sub(origin);
        (f64::from(rel.dot(u, h)), f64::from(rel.dot(v, h)))
    });
    Ok(largest_centroid(triangles.as_slice(), vertex, h))
}

struct Triangle {
    index: i64,
    normal: V3,
    sides: [(V3, V3, f64); 3],
}

impl Triangle {
    fn prepare(index: usize, [a, b, c]: [V3; 3], h: Hypot) -> Option<Self> {
        let normal = b.sub(a).cross(c.sub(a), h);
        let nl = f64::from(length(normal, h));
        let edges = [(a, b.sub(a)), (b, c.sub(b)), (c, a.sub(c))];
        let [mut longest, bc, ca] = edges.map(|(_, v)| v.dot(v, h));
        for value in [bc, ca] {
            if value > longest {
                longest = value;
            }
        }
        // A straight border can triangulate into slivers. They cover nothing.
        if nl < 1e-12 || nl < 1e-9 * f64::from(longest) {
            return None;
        }
        let sides = edges.map(|(start, edge)| (start, edge, nl * f64::from(length(edge, h))));
        Some(Self {
            index: index as i64,
            normal,
            sides,
        })
    }

    fn covers(&self, p: V3, h: Hypot) -> bool {
        for &(a, edge, scale) in &self.sides {
            let cross = edge.cross(p.sub(a), h);
            // Qt vector arithmetic is f32. Python divides in f64, in metres.
            if scale > 0.0 && f64::from(cross.dot(self.normal, h)) / scale < -1e-7 {
                return false;
            }
        }
        true
    }
}

/// Preserve input order on shared boundaries and overlapping faces.
pub fn first_hits(triangles: &[f64], probes: &[f64], h: Hypot) -> Vec<i64> {
    let prepared: Vec<_> = triangles
        .as_chunks::<9>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Triangle::prepare(i, [point(t), point(&t[3..]), point(&t[6..])], h))
        .collect();
    query(&prepared, probes.as_chunks::<3>().0, |p| Some(point(p)), h)
}

/// Use the triangulator's original buffers directly. Attach the face number
/// before dropping slivers, including when a face owns no usable triangle.
pub fn first_owners(
    points: &[[f32; 3]],
    mut triangles: &[[u32; 3]],
    counts: &[usize],
    probes: &[Option<V3>],
    h: Hypot,
) -> Result<Vec<i64>, &'static str> {
    if counts.iter().copied().try_fold(0, usize::checked_add) != Some(triangles.len()) {
        return Err("invalid triangle counts");
    }
    let vertex = |i: u32| -> Result<V3, &'static str> {
        let &[x, y, z] = points.get(i as usize).ok_or("invalid point index")?;
        Ok(V3(x, y, z))
    };
    let mut prepared = Vec::with_capacity(triangles.len());
    for (owner, &n) in counts.iter().enumerate() {
        let (part, rest) = triangles.split_at(n);
        triangles = rest;
        for &[a, b, c] in part {
            let corners = [vertex(a)?, vertex(b)?, vertex(c)?];
            if let Some(tri) = Triangle::prepare(owner, corners, h) {
                prepared.push(tri);
            }
        }
    }
    Ok(query(&prepared, probes, |p| *p, h))
}

fn query<T: Sync>(
    prepared: &[Triangle],
    queries: &[T],
    probe: impl Fn(&T) -> Option<V3> + Sync,
    h: Hypot,
) -> Vec<i64> {
    let hit = |item: &T| {
        let Some(p) = probe(item) else {
            return -1; // A region without any triangles has no owner.
        };
        prepared
            .iter()
            .find(|t| t.covers(p, h))
            .map_or(-1, |t| t.index)
    };
    // Different probes are independent. Search triangles in original order.
    if queries.len().saturating_mul(prepared.len()) >= 1_000_000 {
        use rayon::prelude::*;
        queries.par_iter().map(hit).collect()
    } else {
        queries.iter().map(hit).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largest_triangle_uses_first_winner_and_qt_precision() {
        let pair = [[0, 1, 2], [3, 4, 5]];
        for h in [Hypot::LibStdCxx, Hypot::Msvc, Hypot::LibCxx] {
            for (delta, first) in [(1. / 4096., true), (1. / 2048., false)] {
                let points = [
                    V3(0., 0., 0.),
                    V3(1., 0., 0.),
                    V3(0., 1., 0.),
                    V3(0., 0., 1.),
                    V3(1., 0., 1.),
                    V3(0., 1., 1. + delta),
                ];
                let center = largest_centroid(&pair, |i| points[i as usize], h).unwrap();
                assert_eq!(center.2 == 0., first);
            }
            let points = [
                V3(16777216., 0., 0.),
                V3(1., 1., 0.),
                V3(-16777216., 0., 1.),
            ];
            let center = largest_centroid(&pair[..1], |i| points[i as usize], h).unwrap();
            assert_eq!(center.0, 0.);
        }
    }

    #[test]
    fn nan_score_only_wins_in_first_position() {
        let points = [
            V3(0., 0., 7.),
            V3(1e20, 1e20, 7.),
            V3(2e20, 2e20, 7.),
            V3(0., 0., 0.),
            V3(1., 0., 0.),
            V3(0., 1., 0.),
        ];
        let center = |tris: &[[u32; 3]]| {
            largest_centroid(tris, |i| points[i as usize], Hypot::Msvc)
                .unwrap()
                .2
        };
        assert_eq!(center(&[[0, 1, 2], [3, 4, 5]]), 7.);
        assert_eq!(center(&[[3, 4, 5], [0, 1, 2]]), 0.);
    }

    #[test]
    fn first_retained_face_owns_the_shared_edge() {
        let points = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]];
        let triangles = [[1, 1, 1], [0, 2, 1], [3, 2, 1]];
        let p = [Some(V3(0.5, 0.5, 0.)), Some(V3(0.9, 0.9, 0.)), None];
        for h in [Hypot::LibStdCxx, Hypot::Msvc, Hypot::LibCxx] {
            assert_eq!(
                first_owners(&points, &triangles, &[1, 0, 1, 0, 1], &p, h),
                Ok(vec![2, 4, -1])
            );
        }
    }

    #[test]
    fn bad_rows_do_not_reach_the_query() {
        let h = Hypot::Msvc;
        assert_eq!(
            first_owners(&[], &[[0; 3]], &[1], &[], h),
            Err("invalid point index")
        );
        assert_eq!(
            first_owners(&[], &[], &[usize::MAX, 1], &[], h),
            Err("invalid triangle counts")
        );
    }
}
