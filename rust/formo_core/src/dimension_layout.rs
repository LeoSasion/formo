// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Measure and place each dimension from one pair of resolved endpoints.
//! The owner of a vertex and its edit history stay on the document side.
use crate::drawing_vector::V3 as V;

// Suppress a linear frame for degenerate or nearly parallel segments.
pub(crate) fn frame<E>(
    ab: V,
    u: V,
    norm: &impl Fn(V) -> Result<f32, E>,
    dot: &impl Fn(V, V) -> Result<f32, E>,
) -> Result<Option<V>, E> {
    let length = norm(ab)?;
    if f64::from(length) < 1e-9 {
        return Ok(None);
    }
    let d = ab.div(length);
    let e = d.sub(u.mul(dot(d, u)?));
    let extent = norm(e)?;
    if f64::from(extent) < 1e-6 {
        return Ok(None);
    }
    Ok(Some(e.div(extent)))
}

type Projected = (f32, V, V, V, Option<V>);
pub(crate) fn project_row<E>(
    a: V,
    b: V,
    offset: V,
    axis: Option<V>,
    norm: &impl Fn(V) -> Result<f32, E>,
    dot: &impl Fn(V, V) -> Result<f32, E>,
) -> Result<Projected, E> {
    let ab = b.sub(a);
    let linear = match axis {
        Some(u) => frame(ab, u, norm, dot)?.map(|e| (u, e)),
        None => None,
    };
    if let Some((u, e)) = linear {
        let da = dot(offset, e)?;
        // Subtraction between two Qt floats is evaluated by Python in f64.
        let db = (f64::from(da) - f64::from(dot(ab, e)?)) as f32;
        let off = e.mul(da);
        return Ok((
            dot(ab, u)?.abs(),
            off,
            a.add(off),
            b.add(e.mul(db)),
            Some(e),
        ));
    }
    let length = norm(ab)?;
    let off = if f64::from(length) < 1e-9 {
        offset
    } else {
        let dir = ab.div(length);
        offset.sub(dir.mul(dot(offset, dir)?))
    };
    Ok((length, off, a.add(off), b.add(off), None))
}
