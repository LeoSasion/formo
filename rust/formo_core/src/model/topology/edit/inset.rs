// SPDX-License-Identifier: GPL-3.0-or-later
//! Insert one closed stroke wholly inside a picked face. Boundary contact
//! is a different operation: it can consume original edges and affect peers.
use super::{
    boundary, check_gap, fail, plane, precise_point, project, Contacts, Failure, MeshTopology,
    Point, Relation, Result,
};
use crate::{model::profile, planar, segment::Projection};
use formo_api::MeshAttributes;
use sculta_core::math::Vec3;

const HALF_WELD: f64 = 0.00005;
fn precision() -> Failure {
    Failure::new(
        "precision",
        "The partition cannot keep its position and contacts at file precision.",
    )
}

#[derive(PartialEq)]
struct Division {
    reverse: bool,
    enclosed: Vec<usize>,
}

/// For separated coplanar segments the minimum distance occurs at an
/// endpoint. Use actual metres rather than scaling the dominant projection.
fn clears(points: &[Point], seam: &[usize], other: &[usize]) -> bool {
    boundary(seam).all(|[a, b]| {
        let segment = Projection::new(points[a], points[b]);
        other.iter().all(|&v| segment.off2(points[v]) > 1e-8)
    })
}

fn classify(mesh: &MeshTopology, face: usize, ring: &[usize], axis: usize) -> Result<Division> {
    let rings = &mesh.faces[face];
    let points = &mesh.points;
    let projected = |indices: &[usize]| {
        indices
            .iter()
            .map(|&i| project(points[i], axis))
            .collect::<Vec<_>>()
    };
    let outline = projected(&rings[0]);
    let xy = projected(ring);
    let reverse = profile::checked_area(&xy)?.is_sign_positive()
        != profile::checked_area(&outline)?.is_sign_positive();
    profile::check_hole(&outline, &[], &xy)?;
    let mut enclosed = Vec::new();
    for (index, other) in rings.iter().enumerate() {
        if !clears(points, ring, other) || !clears(points, other, ring) {
            return fail(
                "size",
                "Keep the stroke over 0.1 mm from existing face boundaries.",
            );
        }
        if index == 0 {
            continue;
        }
        let hole = projected(other);
        if planar::outlines_meet(&xy, &hole, 1e-12)
            || planar::inside::<Failure>(&hole, xy[0], |_, _| Ok(false))?
        {
            return fail(
                "polygon",
                "Keep the stroke on the selected face and clear of its holes.",
            );
        }
        if planar::inside::<Failure>(&xy, hole[0], |_, _| Ok(false))? {
            enclosed.push(index);
        }
    }
    Ok(Division { reverse, enclosed })
}

pub(super) fn apply(
    mesh: &mut MeshTopology,
    face: usize,
    points: Vec<Point>,
    scale: f64,
    join: bool,
    attrs: &mut MeshAttributes,
) -> Result<Vec<Relation>> {
    if !(3..=256).contains(&points.len()) {
        return fail(
            "limit",
            "Use 3 to 256 corners without repeating the first corner.",
        );
    }
    let rings = mesh
        .faces
        .get(face)
        .ok_or_else(|| Failure::new("face", "Choose a current face."))?;
    if attrs
        .faces
        .binary_search_by_key(&face, |f| f.face)
        .is_ok_and(|i| attrs.faces[i].hidden)
    {
        return fail("hidden", "Choose a visible face before drawing an outline.");
    }
    let (anchor, normal, axis) = plane(&mesh.points, &rings[0])?;
    let first = mesh.points.len();
    let mut stored = Vec::with_capacity(points.len());
    let lift = |p: Point| (Vec3::from_array(p) - anchor).dot(normal);
    for p in points {
        let raw = p.map(|v| v * scale);
        let height = lift(raw);
        if !height.is_finite() || height.abs() >= HALF_WELD {
            return fail("plane", "Keep each corner on the selected face plane.");
        }
        check_gap(raw, mesh.points.iter())?;
        let corner = (Vec3::from_array(raw) - normal * height).to_array();
        let rounded = precise_point(corner, "Place the stroke closer to the local origin.")?;
        if lift(rounded).abs() >= HALF_WELD
            || raw
                .iter()
                .zip(rounded)
                .any(|(v, w)| (v - w).abs() >= HALF_WELD)
        {
            return Err(precision());
        }
        if corner != raw {
            check_gap(corner, mesh.points.iter())?;
        }
        mesh.points.push(corner);
        stored.push(rounded);
    }
    let corners: Vec<_> = (first..mesh.points.len()).collect();
    let sides: Vec<_> = boundary(&corners).collect();
    let division = classify(mesh, face, &corners, axis)?;
    let mut strokes = Contacts::find_all(mesh, &sides, join, anchor, normal)?;
    if mesh.points[first..] != stored {
        Contacts::check_gaps(&strokes, mesh)?;
        mesh.points[first..].copy_from_slice(&stored);
        if classify(mesh, face, &corners, axis)? != division {
            return Err(precision());
        }
        let final_strokes = Contacts::find_all(mesh, &sides, join, anchor, normal)?;
        for (before, after) in strokes.iter().zip(&final_strokes) {
            before.confirm(after)?;
        }
        strokes = final_strokes;
    }
    let mut changes = Vec::new();
    let paths = Contacts::connect_all(mesh, &sides, strokes, attrs, &mut changes)?;
    let mut inner = Vec::new();
    for (v, path) in corners.into_iter().zip(paths) {
        inner.push(v);
        inner.extend(path);
    }
    // A stored joint can bend a side. Recheck both the actual loop
    // and ownership before changing either face.
    if inner.len() != sides.len()
        && (classify(mesh, face, &inner, axis)? != division
            || inner
                .iter()
                .any(|&i| lift(mesh.points[i]).abs() >= HALF_WELD))
    {
        return Err(precision());
    }
    if division.reverse {
        inner[1..].reverse();
    }
    super::insert_panel(mesh, face, inner, &division.enclosed);
    Ok(changes)
}
