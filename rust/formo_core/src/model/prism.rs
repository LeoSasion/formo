// SPDX-License-Identifier: GPL-3.0-or-later
//! Recover a possible source from ordered FORMO edges. A caller must prove
//! the complete encoding (FM) or the complete live topology before use.
use super::fm_input::unsupported;
use super::geometry::{Cylinder, Point};
use super::profile::{MAX_CORNERS, MAX_HOLES};
use super::{Mesh, Result};

pub(super) fn candidate(
    edges: usize,
    counts: &[i64],
    sizes: &[i64],
    cylinder: Option<Cylinder>,
    edge: impl Fn(usize) -> Option<[Point; 2]>,
) -> Result<Mesh> {
    let n = edges / 3;
    if !(3..=2048).contains(&n) || n * 3 != edges || counts.len() != n + 2 {
        return Err(unsupported());
    }
    if let Some(c) = cylinder {
        if c.segments as usize != n {
            return Err(unsupported());
        }
        let mesh = Mesh::cylinder(c.radius, c.height, c.segments)?;
        if mesh.source() != Some(c) {
            return Err(unsupported());
        }
        return Ok(mesh);
    }
    let at = |i| edge(i).ok_or_else(unsupported);
    // The cuboid template starts at its top. Ordered profile prisms start
    // at the base and store bottom, top and upright edges per segment.
    if n == 4 && at(0)?[0][2] > 0. {
        let mut extent = [0_f64; 3];
        for i in 0..edges {
            for point in at(i)? {
                for (v, x) in extent.iter_mut().zip(point) {
                    *v = v.max(x);
                }
            }
        }
        return Mesh::cuboid(extent[0], extent[1], extent[2]);
    }
    let rings = counts[0] as usize;
    if !(1..=MAX_HOLES + 1).contains(&rings) || n > MAX_CORNERS {
        return Err(unsupported());
    }
    let sizes = sizes.get(..rings).ok_or_else(unsupported)?;
    if sizes.iter().any(|&v| v < 3 || v as usize > n) || sizes.iter().sum::<i64>() != n as i64 {
        return Err(unsupported());
    }
    let mut base = 0;
    let mut negative_z = Vec::new();
    let mut rings = sizes.iter().map(|&len| {
        (0..len)
            .map(|_| {
                let [[x, y, z], _] = at(base)?;
                if z != 0. {
                    return Err(unsupported());
                }
                if z.is_sign_negative() {
                    negative_z.push(base / 3);
                }
                base += 3;
                Ok([x, y])
            })
            .collect::<Result<Vec<_>>>()
    });
    let outer = rings.next().ok_or_else(unsupported)??;
    let mut mesh = Mesh::stored_profile(outer, rings.collect::<Result<_>>()?, negative_z)?;
    mesh.extrude(at(1)?[0][2])?;
    Ok(mesh)
}
