// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse element properties follow the original graph. Names are document
//! references. Never copy the palette or a host material dictionary into a mesh.
use super::{fail, Result};
use formo_api::{EdgeAttributes, FaceAttributes, Failure, MeshAttributes, DEFAULT_LAYER};

pub(super) const BUDGET: usize = 2 * 1024 * 1024;

/// Validated graph ordinals, in the same order as the sparse attribute tables.
/// An absent selection is a full read. Iterating an empty selection reads no rows.
pub(super) struct Selection {
    pub edges: Vec<usize>,
    pub faces: Vec<usize>,
}

impl Selection {
    pub(super) fn neighborhood(items: &[formo_api::Neighborhood]) -> Self {
        use formo_api::ElementKind::*;
        let (mut edges, mut faces) = (Vec::new(), Vec::new());
        for row in items {
            match row.source.kind {
                Edge => edges.push(row.source.index),
                Face => faces.push(row.source.index),
                Vertex => (),
            }
            edges.extend_from_slice(&row.edges);
            faces.extend_from_slice(&row.faces);
        }
        for list in [&mut edges, &mut faces] {
            list.sort_unstable();
            list.dedup();
        }
        Self { edges, faces }
    }
}

/// Staged and committed meshes use the same sorted sparse tables. A local
/// read must not clone every string and texture mapping in the definition.
pub(super) fn project(table: Option<&MeshAttributes>, scope: Option<&Selection>) -> MeshAttributes {
    let Some(table) = table else {
        return MeshAttributes::default();
    };
    let Some(scope) = scope else {
        return table.clone();
    };
    fn rows<T: Clone>(indices: &[usize], table: &[T], key: impl Fn(&T) -> usize) -> Vec<T> {
        indices
            .iter()
            .filter_map(|i| {
                table
                    .binary_search_by_key(i, &key)
                    .ok()
                    .map(|j| table[j].clone())
            })
            .collect()
    }
    MeshAttributes {
        edges: rows(&scope.edges, &table.edges, |e| e.edge),
        faces: rows(&scope.faces, &table.faces, |f| f.face),
    }
}

/// Record assignment changes separately from changes to the palette or layer table.
/// Compare sparse keys without copying names or expanding shared placements.
#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Topics {
    pub materials: bool,
    pub layers: bool,
}

impl Topics {
    pub(super) fn between(before: Option<&MeshAttributes>, after: &MeshAttributes) -> Self {
        let empty = MeshAttributes::default();
        let before = before.unwrap_or(&empty);
        fn edge_paint(a: &MeshAttributes) -> impl Iterator<Item = (usize, &str)> {
            a.edges
                .iter()
                .filter_map(|v| Some((v.edge, v.material.as_deref()?)))
        }
        fn face_paint(
            a: &MeshAttributes,
        ) -> impl Iterator<
            Item = (
                usize,
                Option<&str>,
                Option<&str>,
                bool,
                Option<&formo_api::TextureMap>,
                Option<&formo_api::TextureMap>,
            ),
        > {
            a.faces
                .iter()
                .filter(|v| v.material.is_some() || v.back_material.is_some() || v.double_sided)
                .map(|v| {
                    (
                        v.face,
                        v.material.as_deref(),
                        v.back_material.as_deref(),
                        v.double_sided,
                        v.texture.as_ref(),
                        v.back_texture.as_ref(),
                    )
                })
        }
        fn layers(a: &MeshAttributes) -> impl Iterator<Item = (bool, usize, &str)> {
            a.edges
                .iter()
                .filter_map(|v| Some((false, v.edge, v.layer.as_deref()?)))
                .chain(
                    a.faces
                        .iter()
                        .filter_map(|v| Some((true, v.face, v.layer.as_deref()?))),
                )
        }
        Self {
            materials: edge_paint(before).ne(edge_paint(after))
                || face_paint(before).ne(face_paint(after)),
            layers: layers(before).ne(layers(after)),
        }
    }

    pub(super) fn include(&mut self, other: Self) {
        self.materials |= other.materials;
        self.layers |= other.layers;
    }
}

pub(super) fn assigned_layers(table: &MeshAttributes) -> impl Iterator<Item = &str> {
    table
        .edges
        .iter()
        .filter_map(|e| e.layer.as_deref())
        .chain(table.faces.iter().filter_map(|f| f.layer.as_deref()))
}

pub(super) fn uses_default_layer(table: &MeshAttributes, rows: usize) -> bool {
    table.edges.len() + table.faces.len() < rows
        || table.edges.iter().any(|e| e.layer.is_none())
        || table.faces.iter().any(|f| f.layer.is_none())
}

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

pub(super) fn empty_face(f: &FaceAttributes) -> bool {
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
    if positioned(attrs) {
        return Err(protected());
    }
    check_mapped(attrs, edges, faces)
}
pub(super) fn positioned(attrs: &MeshAttributes) -> bool {
    attrs
        .faces
        .iter()
        .any(|f| f.texture.is_some() || f.back_texture.is_some())
}
pub(super) fn check_mapped(attrs: &MeshAttributes, edges: usize, faces: usize) -> Result<usize> {
    let canonical =
        |t: &formo_api::TextureMap| t.sw == 1. && t.sh == 1. && t.rot == 0. && t.uvw.is_some();
    if attrs.edges.iter().any(|e| e.protected)
        || attrs.faces.iter().any(|f| {
            f.protected
                || f.texture
                    .as_ref()
                    .is_some_and(|m| !canonical(m) || f.material.is_none() || f.double_sided)
                || f.back_texture
                    .as_ref()
                    .is_some_and(|m| !canonical(m) || f.back_material.is_none() || f.double_sided)
        })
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
    // A generic patch cannot import a map or silently drop it on an unchanged side.
    for f in &update.faces {
        let previous = old
            .faces
            .binary_search_by_key(&f.face, |v| v.face)
            .ok()
            .map(|i| &old.faces[i]);
        let same = previous.filter(|p| p.material == f.material);
        let rear = previous.filter(|p| p.back_material == f.back_material);
        if f.texture.as_ref() != same.and_then(|p| p.texture.as_ref())
            || f.back_texture.as_ref() != rear.and_then(|p| p.back_texture.as_ref())
            || f.double_sided && f.texture.is_some()
        {
            return Err(protected());
        }
    }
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
    check_merge(attrs, edge, first, other)?;
    remove_face(attrs, other);
    Ok(())
}

pub(super) fn check_merge(
    attrs: &MeshAttributes,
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
    if row(first) != row(other) || attrs.edges.binary_search_by_key(&edge, |e| e.edge).is_ok() {
        return fail(
            "attribute_conflict",
            "Match the two faces and clear any seam properties before merging.",
        );
    }
    Ok(())
}

/// Shift the remaining rows together with their faces.
pub(super) fn remove_face(attrs: &mut MeshAttributes, index: usize) {
    attrs.faces.retain_mut(|f| {
        if f.face == index {
            return false;
        }
        if f.face > index {
            f.face -= 1;
        }
        true
    });
}
