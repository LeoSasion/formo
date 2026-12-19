// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse element properties follow the original graph. Names are document
//! references. Never copy the palette or a host material dictionary into a mesh.
use super::{fail, Result};
use formo_api::{EdgeAttributes, FaceAttributes, Failure, MeshAttributes, DEFAULT_LAYER};

pub(super) const BUDGET: usize = 2 * 1024 * 1024;

fn invalid() -> Failure {
    Failure::new(
        "attributes",
        "Use nonempty rows with unique, increasing element indices and valid names.",
    )
}

fn protected() -> Failure {
    Failure::new(
        "protected_mesh",
        "This edit cannot preserve the selected element properties.",
    )
}

fn empty_edge(e: &EdgeAttributes) -> bool {
    e.layer.is_none() && e.material.is_none() && !e.protected
}

fn empty_face(f: &FaceAttributes) -> bool {
    f.layer.is_none()
        && f.material.is_none()
        && f.back_material.is_none()
        && !f.hidden
        && !f.double_sided
        && !f.protected
        && f.texture.is_none()
        && f.back_texture.is_none()
}

/// A conservative upper bound including JSON escaping and numbers. Do not
/// serialize or duplicate every mesh just to check the reply budget.
pub(super) fn cost(attrs: &MeshAttributes, edges: usize, faces: usize) -> Result<usize> {
    let mut total = 0;
    fn name(value: Option<&str>) -> Result<usize> {
        let Some(n) = value else { return Ok(0) };
        if n.len() > 1024 || n.trim().is_empty() || n.chars().any(char::is_control) {
            return Err(invalid());
        }
        Ok(2 * n.len())
    }
    let mut last = None;
    for e in &attrs.edges {
        if e.edge >= edges || last.is_some_and(|i| i >= e.edge) {
            return Err(invalid());
        }
        last = Some(e.edge);
        total += 80 + name(e.material.as_deref())? + name(e.layer.as_deref())?;
    }
    last = None;
    for f in &attrs.faces {
        if f.face >= faces
            || last.is_some_and(|i| i >= f.face)
            || (f.double_sided && f.back_material.is_some())
        {
            return Err(invalid());
        }
        last = Some(f.face);
        total += 144
            + name(f.material.as_deref())?
            + name(f.back_material.as_deref())?
            + name(f.layer.as_deref())?;
        for map in [f.texture.as_ref(), f.back_texture.as_ref()]
            .into_iter()
            .flatten()
        {
            if ![map.sw, map.sh, map.rot].into_iter().all(f64::is_finite)
                || map.uvw.is_some_and(|a| !a.into_iter().all(f64::is_finite))
            {
                return Err(invalid());
            }
            total += 384;
        }
    }
    Ok(total)
}

pub(super) fn charge(left: &mut usize, amount: usize) -> Result<()> {
    *left = left
        .checked_sub(amount)
        .ok_or_else(|| Failure::new("limit", "Read or edit fewer element properties."))?;
    Ok(())
}

pub(super) fn check(attrs: &MeshAttributes, edges: usize, faces: usize) -> Result<usize> {
    if attrs.edges.iter().any(|e| e.protected)
        || attrs
            .faces
            .iter()
            .any(|f| f.protected || f.texture.is_some() || f.back_texture.is_some())
    {
        return Err(protected());
    }
    if attrs.edges.iter().any(empty_edge)
        || attrs.faces.iter().any(empty_face)
        || attrs
            .edges
            .iter()
            .filter_map(|e| e.layer.as_deref())
            .chain(attrs.faces.iter().filter_map(|f| f.layer.as_deref()))
            .any(|n| n == DEFAULT_LAYER)
    {
        return Err(invalid());
    }
    let mut left = BUDGET;
    let bytes = cost(attrs, edges, faces)?;
    charge(&mut left, bytes)?;
    Ok(bytes)
}

pub(super) fn replace(
    old: &mut MeshAttributes,
    update: MeshAttributes,
    edges: usize,
    faces: usize,
) -> Result<()> {
    if update.is_empty() {
        return Err(invalid());
    }
    cost(&update, edges, faces)?;
    let mut next = old.clone();
    next.edges.retain(|e| {
        update
            .edges
            .binary_search_by_key(&e.edge, |u| u.edge)
            .is_err()
    });
    next.faces.retain(|f| {
        update
            .faces
            .binary_search_by_key(&f.face, |u| u.face)
            .is_err()
    });
    next.edges
        .extend(update.edges.into_iter().filter(|v| !empty_edge(v)));
    next.faces
        .extend(update.faces.into_iter().filter(|v| !empty_face(v)));
    next.edges.sort_unstable_by_key(|e| e.edge);
    next.faces.sort_unstable_by_key(|f| f.face);
    if next == *old {
        return fail("unchanged", "No element attributes changed.");
    }
    *old = next;
    Ok(())
}

pub(super) fn merge(
    attrs: &mut MeshAttributes,
    edge: usize,
    first: usize,
    other: usize,
) -> Result<()> {
    let row = |i| {
        attrs
            .faces
            .binary_search_by_key(&i, |f| f.face)
            .ok()
            .map(|j| {
                let mut f = attrs.faces[j].clone();
                f.face = first;
                f
            })
    };
    if row(first) != row(other) || attrs.edges.iter().any(|e| e.edge == edge) {
        return fail(
            "attribute_conflict",
            "Match the two faces and clear any seam properties before merging.",
        );
    }
    attrs.faces.retain(|f| f.face != other);
    for f in &mut attrs.faces {
        if f.face > other {
            f.face -= 1;
        }
    }
    for e in &mut attrs.edges {
        if e.edge > edge {
            e.edge -= 1;
        }
    }
    Ok(())
}
