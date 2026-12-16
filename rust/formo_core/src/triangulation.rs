// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Triangulate projected model rings without changing their vertex IDs.

/// `core.triangulate.is_convex`.
fn is_convex(poly: &[(f64, f64)]) -> bool {
    let n = poly.len();
    if n < 4 {
        return true;
    }
    let mut s = 0i8;
    for i in 0..n {
        let (o, a, b) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        let cr = (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
        if cr > 1e-9 {
            if s < 0 {
                return false;
            }
            s = 1;
        } else if cr < -1e-9 {
            if s > 0 {
                return false;
            }
            s = -1;
        }
    }
    true
}

pub(crate) enum Triangles {
    Empty,
    One([u32; 3]),
    Two([[u32; 3]; 2]),
    Many(Vec<[u32; 3]>),
}

impl Triangles {
    pub(crate) fn as_slice(&self) -> &[[u32; 3]] {
        match self {
            Self::Empty => &[],
            Self::One(tri) => std::slice::from_ref(tri),
            Self::Two(tris) => tris,
            Self::Many(tris) => tris,
        }
    }
}

pub(crate) fn projected_triangles(rings: &[&[u32]], proj: impl Fn(u32) -> (f64, f64)) -> Triangles {
    let outer = rings[0];
    let m = outer.len();
    if m < 3 {
        return Triangles::Empty;
    }
    let holes = rings[1..].iter().copied().filter(|r| r.len() >= 3);
    let no_holes = holes.clone().next().is_none();
    let mut pts = if no_holes {
        match *outer {
            [a, b, c] => return Triangles::One([a, b, c]),
            [a, b, c, d] => {
                let projected = [proj(a), proj(b), proj(c), proj(d)];
                if is_convex(&projected) {
                    return Triangles::Two([[a, b, c], [a, c, d]]);
                }
                projected.to_vec()
            }
            _ => {
                let projected: Vec<_> = outer.iter().map(|&i| proj(i)).collect();
                if is_convex(&projected) {
                    return Triangles::Many(
                        outer[1..]
                            .windows(2)
                            .map(|p| [outer[0], p[0], p[1]])
                            .collect(),
                    );
                }
                projected
            }
        }
    } else {
        outer.iter().map(|&i| proj(i)).collect()
    };
    let mut master: Vec<u32> = outer.to_vec();
    let mut hole_idx = Vec::new();
    for hr in holes {
        hole_idx.push(master.len());
        master.extend_from_slice(hr);
        pts.extend(hr.iter().map(|&i| proj(i)));
    }
    Triangles::Many(
        crate::earcut::earcut(&pts, &hole_idx)
            .into_iter()
            .map(|t| [master[t[0]], master[t[1]], master[t[2]]])
            .collect(),
    )
}
