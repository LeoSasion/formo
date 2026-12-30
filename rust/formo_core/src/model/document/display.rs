// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only, in-process drawing access for the owner of a native document.
//! Borrow the current graph. Keep immutable mesh handles for picking.
//! Guest plugins use the scoped public queries, never this host interface.

use super::Document;
#[path = "parts.rs"]
mod parts;
#[path = "rotated_border.rs"]
mod rotated_border;
pub use rotated_border::BorderContact;
pub use parts::{Part, PartList, CutLine};
#[path = "arc_hint.rs"]
mod arc_hint;
pub use arc_hint::{ArcCorner, ArcSupport};
#[path = "dimension_pull.rs"]
mod dimension_pull;
use crate::model::{cuts::Section, scenes::View};
pub use dimension_pull::{DimensionPlacement, DimensionPull};
#[path = "environment.rs"]
mod environment;
pub use environment::{shadow_direction, FogDisplay};
#[path = "section_view.rs"]
mod section_view;
pub use section_view::{BondView, MasonryBond, SectionCap, SectionMesh, SectionVolume};
#[path = "follow_path.rs"]
mod follow_path;
pub use follow_path::{FollowPreview, FollowRoute};
pub use crate::model::fm_input::{DimensionStyle, FileView, Units};
use crate::model::geometry::DISPLAY_TOLERANCE_M;
pub use crate::model::topology::{
    Divider, Dividers, EditControls, Opening, Panel, Rim, SnapLine, StrokeSight,
};
use crate::model::{
    geometry::{self, Mesh, WireMesh},
    hierarchy::{self, FileTree, Pose},
    Creation, Result,
};
use formo_api::{Failure, Layer, MeshAttributes, Object, Placement, DEFAULT_LAYER};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

/// Recheck a display triangle with the kernel's ray predicate. Promote
/// *before* subtracting the vertices. Adjacent triangles must share the
/// same diagonal, even when a float pick put the cursor just outside both.
/// The viewport supplies a normalized direction and a finite clip distance.
pub fn confirm_pick(
    origin: [f32; 3],
    direction: [f32; 3],
    limit: f32,
    points: [[f32; 3]; 3],
) -> Option<f32> {
    let [a, b, c] = points.map(|p| p.map(f64::from));
    let (distance, hit) = crate::ray_triangle::intersect(
        origin.map(f64::from),
        direction.map(f64::from),
        a,
        std::array::from_fn(|i| b[i] - a[i]),
        std::array::from_fn(|i| c[i] - a[i]),
        [0; 3],
        1.,
    );
    (hit && distance <= f64::from(limit)).then_some(distance as f32)
}

/// Bind a three-click rectangle to the directed first edge and the
/// previewed width. Typed lengths retain their precision through submission.
pub fn rotated_rectangle(
    corners: [[f64; 3]; 4],
    typed: [Option<f64>; 2],
) -> Result<formo_api::Step> {
    use sculta_core::math::Vec3;
    let [a, b, _, d] = corners.map(Vec3::from_array);
    let first = b - a;
    let second = d - a;
    let [w, h] = [
        typed[0].map(f64::abs).unwrap_or(first.len()),
        typed[1].map(f64::abs).unwrap_or(second.len()),
    ];
    let plane = formo_api::WorkPlane {
        normal: first.cross(second).to_array(),
        x_hint: Some(first.to_array()),
    };
    let frame = crate::model::work_plane(plane)?;
    for (preview, local) in
        corners
            .into_iter()
            .zip([[0., 0., 0.], [w, 0., 0.], [w, h, 0.], [0., h, 0.]])
    {
        let delta = frame.apply(local);
        let p = std::array::from_fn(|i| corners[0][i] + delta[i]);
        let stored = geometry::precise_point(p, "The rotated rectangle loses precision here.")?;
        if (0..3).any(|i| (stored[i] - preview[i]).abs() >= DISPLAY_TOLERANCE_M) {
            return crate::model::fail(
                "precision",
                "Choose a nearer origin to keep all four corners.",
            );
        }
    }
    Ok(formo_api::Step::Rectangle {
        alias: None,
        name: None,
        origin: corners[0],
        size: [w, h],
        plane: Some(plane),
    })
}

/// Face a three-click rectangle toward the drawing plane. Keep the picked
/// first corner and the original winding when the panel stands upright.
pub fn rotated_rectangle_facing(
    corners: [[f64; 3]; 4],
    typed: [Option<f64>; 2],
    normal: [f64; 3],
) -> Result<formo_api::Step> {
    use sculta_core::math::Vec3;
    let n = geometry::direction(normal)
        .ok_or_else(|| Failure::new("plane", "Choose a valid drawing plane."))?;
    if !corners.iter().flatten().all(|v| v.is_finite()) {
        return crate::model::fail("precision", "Choose four finite rectangle corners.");
    }
    let original = rotated_rectangle(corners, typed)?;
    // Newell's area vector for a quadrilateral, independent of translation.
    let [a, b, c, d] = corners.map(Vec3::from_array);
    let (ac, bd) = (c - a, d - b);
    let area = ac.cross(bd);
    let facing = area.dot(n);
    let mut tolerance = 1e-12_f64;
    if facing.abs() < area.cross(n).len()
        && corners.iter().flatten().all(|&x| x == f64::from(x as f32))
    {
        // At a translated origin, rounding each displayed endpoint can tilt
        // an upright width. Project the half-ulp errors onto the signed area
        // before deciding its sign. Neither length nor vertex checks use it.
        let error = |p: Vec3, q: Vec3, gradient: Vec3| {
            let (p, q, g) = (p.to_array(), q.to_array(), gradient.to_array());
            (0..3)
                .map(|i| (p[i].abs() + q[i].abs()) * g[i].abs())
                .sum::<f64>()
        };
        let rounding = error(a, c, bd.cross(n)) + error(b, d, n.cross(ac));
        tolerance = tolerance.max(f64::from(f32::EPSILON) * (0.5 * rounding + 4. * area.len()));
    }
    if facing < -tolerance {
        let [a, b, c, d] = corners;
        rotated_rectangle([a, d, c, b], [typed[1], typed[0]])
    } else {
        Ok(original)
    }
}

/// Recover a coplanar three-click outline at the picked world anchor.
/// A clearly off-surface outline remains a standalone profile.
/// An uncertain fit must not silently turn a face edit into a new object.
pub fn rotated_rectangle_inset(
    mut corners: [[f64; 3]; 4],
    typed: [Option<f64>; 2],
    drawing: [f64; 3],
    anchor: [f64; 3],
    support: [f64; 3],
) -> Result<Option<[[f64; 3]; 4]>> {
    use sculta_core::math::Vec3;
    let invalid = || Failure::new("plane", "Choose a valid drawing plane.");
    let precision = || Failure::new("precision", "Cannot keep the rectangle on the picked face.");
    let formo_api::Step::Rectangle {
        size,
        plane: Some(mut plane),
        ..
    } = rotated_rectangle_facing(corners, typed, drawing)?
    else {
        return Err(invalid());
    };
    Mesh::rectangle(size[0], size[1])?;
    let origin = Vec3::from_array(anchor);
    if !anchor.iter().all(|v| v.is_finite())
        || (Vec3::from_array(corners[0]) - origin).len() >= DISPLAY_TOLERANCE_M
    {
        return Err(precision());
    }
    let drawing = geometry::direction(drawing).ok_or_else(invalid)?;
    let mut n = geometry::direction(support).ok_or_else(invalid)?;
    // Accept the dial's actual f32 representation, not any nearby locked axis.
    let display =
        geometry::direction(n.to_array().map(|v| f64::from(v as f32))).ok_or_else(invalid)?;
    let parallel = |axis: Vec3| drawing.cross(axis).len() < 1e-12;
    let displayed = corners.iter().flatten().all(|&v| v == f64::from(v as f32));
    let mut uncertain = false;
    for p in corners {
        let delta = Vec3::from_array(p) - origin;
        let height = delta.dot(n).abs();
        // Account for rounding of the world endpoint and the dial displacement
        // separately. Neither can grant more than the file precision limit.
        let projection = p
            .into_iter()
            .zip(n.to_array())
            .map(|(a, b)| (a * b).abs())
            .sum::<f64>();
        let noise = if displayed {
            f64::from(f32::EPSILON) * (projection + 4. * delta.len())
        } else {
            32. * f64::EPSILON * (projection + delta.len())
        };
        if height > DISPLAY_TOLERANCE_M + noise {
            return Ok(None);
        }
        uncertain |= height >= DISPLAY_TOLERANCE_M || height > noise;
    }
    // A locked dial can rotate the width back onto the original sheet.
    // It authorizes neither a partition nor a second, coincident face.
    if !parallel(n) && !parallel(display) {
        return crate::model::fail(
            "coincident_plane",
            "The locked plane would leave a duplicate face.",
        );
    }
    if uncertain {
        return Err(precision());
    }
    if n.dot(drawing) < 0. {
        n = n * -1.;
    }
    // The facing step keeps A and C fixed, swapping B and D together with
    // the two typed lengths. Retain its first axis on the exact support.
    let [a, b, _, d] = corners.map(Vec3::from_array);
    if (b - a).cross(d - a).dot(Vec3::from_array(plane.normal)) < 0. {
        corners.swap(1, 3);
    }
    plane.normal = n.to_array();
    let exact = sketch_rectangle_on_plane(anchor, corners[2], plane, Some(size), false)?;
    for (point, preview) in exact.into_iter().zip(corners) {
        let preview = Vec3::from_array(preview);
        let stored = Vec3::from_array(geometry::point(point)?);
        if (Vec3::from_array(point) - preview).len() >= DISPLAY_TOLERANCE_M
            || (stored - preview).len() >= DISPLAY_TOLERANCE_M
            || (stored - origin).dot(n).abs() >= DISPLAY_TOLERANCE_M
        {
            return Err(precision());
        }
    }
    Ok(Some(exact))
}

/// Ordered, signed work-plane corners for both a standalone profile and an
/// inset. Only the cursor decides the quadrant when lengths are supplied.
/// Building each opposite corner directly avoids reflecting a rounded point.
pub fn sketch_rectangle(
    start: [f64; 3],
    cursor: [f64; 3],
    normal: [f64; 3],
    size: Option<[f64; 2]>,
    centered: bool,
) -> Result<[[f64; 3]; 4]> {
    sketch_rectangle_on_plane(
        start,
        cursor,
        formo_api::WorkPlane {
            normal,
            x_hint: None,
        },
        size,
        centered,
    )
}

/// Use the same projected drawing direction for preview, locks and placement.
pub fn sketch_rectangle_on_plane(
    start: [f64; 3],
    cursor: [f64; 3],
    plane: formo_api::WorkPlane,
    size: Option<[f64; 2]>,
    centered: bool,
) -> Result<[[f64; 3]; 4]> {
    let frame = crate::model::work_plane(plane)?;
    let delta = frame
        .transposed()
        .apply(std::array::from_fn(|i| cursor[i] - start[i]));
    let extent = |i: usize| {
        let Some(size) = size else { return delta[i] };
        let value = if centered { size[i] * 0.5 } else { size[i] };
        if delta[i] < 0. {
            -value
        } else {
            value
        }
    };
    let (u, v) = (extent(0), extent(1));
    let low = if centered { -1. } else { 0. };
    let mut corners = [[0.; 3]; 4];
    for (out, [x, y]) in corners
        .iter_mut()
        .zip([[low, low], [1., low], [1., 1.], [low, 1.]])
    {
        let offset = frame.apply([u * x, v * y, 0.]);
        *out = std::array::from_fn(|i| start[i] + offset[i]);
        geometry::precise_point(*out, "A rectangle corner loses precision at this location.")?;
    }
    Ok(corners)
}

/// Keep the four previewed world corners. A world rectangle over a
/// rotated object need not align with either local face axis. The
/// boundary-joining rectangle edit is valid only if its two omitted
/// corners also reproduce the displayed outline at storage precision.
pub fn rectangle_edit(
    placement: &Placement,
    face: usize,
    world_m: [[f64; 3]; 4],
) -> formo_api::TopologyEdit {
    use formo_api::TopologyEdit;
    let points = world_m.map(|p| placement.local_point(p));
    let [a, _, c, _] = points;
    // An inclined face can have exactly one edge along a local axis.
    // Check the complete rectangle after storage and projection before
    // reducing the request to two corners for the boundary-join path.
    for (i, j) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        let mut b = a;
        b[i] = c[i];
        let mut d = a;
        d[j] = c[j];
        let mut diagonal = b;
        diagonal[j] = c[j];
        let matches = [a, b, diagonal, d]
            .into_iter()
            .zip(world_m)
            .all(|(local, expected)| {
                let stored = local.map(|v| f64::from(v as f32));
                let shown = placement.transform_point(stored);
                (0..3)
                    .all(|k| (f64::from(shown[k] as f32) - expected[k]).abs() < DISPLAY_TOLERANCE_M)
            });
        if matches {
            return TopologyEdit::InsetRectangle {
                face,
                corners: [a, c],
                join_boundary: true,
            };
        }
    }
    TopologyEdit::InsetLoop {
        face,
        points: points.to_vec(),
        join_crossings: true,
    }
}

/// Counts are upper bounds after instancing, before filtering individual
/// edges and faces. The host chooses its limits before accepting any edit.
#[derive(Clone, Copy, Debug)]
pub struct DrawingLimits {
    pub placements: usize,
    pub triangles: usize,
    pub edges: usize,
}

/// Headroom for the five desktop cameras, lens settings, split ratios
/// pane locks and resource-free styles, including the indented workbench encoding.
pub const DESKTOP_VIEW_RESERVE: usize = 16 * 1024;

pub(super) struct Window {
    limits: DrawingLimits,
    cache: Mutex<DrawingCache>,
}

/// Check the actual extent after an axis-aligned quarter turn. The same
/// signed permutation drives the model command. Extrema stay extrema.
pub fn rotation_fits(
    bounds: [[f32; 3]; 2],
    axis: formo_api::Axis,
    degrees: f64,
    pivot: [f64; 3],
) -> bool {
    if degrees % 90. != 0. || !pivot.into_iter().all(|x| placement_fits(0., x)) {
        return false;
    }
    let turn = geometry::Orientation::turn(axis, degrees);
    bounds.into_iter().all(|p| {
        let relative = std::array::from_fn(|i| f64::from(p[i]) - pivot[i]);
        let delta = turn.apply(relative);
        (0..3).all(|i| placement_fits(0., pivot[i] + delta[i]))
    })
}

pub use geometry::placement_fits;

/// Check both extremes of the original profile along its world-space axis.
pub fn extrusion_fits(bounds: [[f64; 3]; 2], axis: [f64; 3], height: f64) -> bool {
    bounds
        .iter()
        .all(|point| (0..3).all(|i| placement_fits(point[i], axis[i] * height)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct History {
    /// Stable when undo or redo returns to a saved state. Never a revision.
    pub state: u64,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub face: usize,
    pub vertices: [usize; 3],
}

pub struct Definition<'a> {
    pub pictures: Option<&'a [super::super::textures::Reference]>,
    pub id: &'a str,
    wire: Arc<WireMesh>,
    pub triangles: Arc<[Triangle]>,
    pub attributes: Option<&'a MeshAttributes>,
    table: Option<&'a Arc<MeshAttributes>>,
    /// An independent placement of this plain definition may be extruded.
    /// The transaction checks the scope and locks again when submitted.
    pub profile: bool,
    /// Absolute local extent in metres, only for the checked solid primitives.
    pub local_height: Option<f64>,
}

/// A display snapshot holds the same immutable definition and triangle
/// indices as the drawing. A hit only identifies an element of that snapshot.
/// Neither the object nor the document is pinned by the viewport.
#[derive(Clone)]
pub struct PickSource {
    table: Option<Arc<MeshAttributes>>,
    wire: Arc<WireMesh>,
    triangles: Arc<[Triangle]>,
    placement: Placement,
}

/// Only incident, partially selected loops. Keep local coordinates until the
/// cursor supplies the world displacement. No scratch document is needed.
#[derive(Clone, Debug)]
pub struct FoldPreview {
    placement: Placement,
    points: Vec<[f64; 3]>,
    moved: Vec<bool>,
}

impl FoldPreview {
    pub fn lines(&self, world_delta: [f64; 3]) -> Vec<[[f64; 3]; 2]> {
        let delta = self.placement.frame.inverse_axes().apply(world_delta);
        self.transformed(|p| Ok(std::array::from_fn(|i| p[i] + delta[i])))
    }

    pub fn turned(&self, pivot: [f64; 3], axis: [f64; 3], degrees: f64) -> Vec<[[f64; 3]; 2]> {
        let Ok(turn) = geometry::Orientation::about(formo_api::RotationAxis::Direction(axis), degrees)
        else { return Vec::new() };
        let inverse = self.placement.frame.inverse_axes();
        self.transformed(|p| {
            let start = self.placement.transform_point(p);
            let (_, end) = turn.pivoted(start, pivot)?;
            let d = inverse.apply(std::array::from_fn(|i| end[i] - start[i]));
            Ok(std::array::from_fn(|i| p[i] + d[i]))
        })
    }

    fn transformed(&self, transform: impl Fn([f64; 3]) -> Result<[f64; 3]>) -> Vec<[[f64; 3]; 2]> {
        crate::model::topology::fold::preview(&self.points, &self.moved, transform)
            .unwrap_or_default().into_iter()
            .map(|line| line.map(|p| self.placement.transform_point(p))).collect()
    }
}

/// Original edge strokes incident to a linked edit. A true flag means that
/// endpoint follows the cursor. The owner still validates the actual move.
pub struct LinkedOutline {
    pub folds: Vec<FoldPreview>,
    pub element: formo_api::Element,
    /// Complete ordered path for a direct move on a mixed wire.
    pub elements: Vec<formo_api::Element>,
    pub segments: Vec<([[f64; 3]; 2], [bool; 2])>,
    pub faces: Vec<usize>,
}

/// Selection uses original edge and face ordinals, never display triangles.
pub struct Selection {
    pub edges: Vec<usize>,
    pub faces: Vec<usize>,
    pub whole: bool,
}

pub struct BevelPreview {
    pub loops: Vec<Vec<[f64; 3]>>,
    pub section: Vec<[f64; 2]>,
}
impl PickSource {
    /// Transient brush overlay in metres. Only original edges incident to a
    /// displaced vertex are drawn. A preview grants no permission to edit.
    pub fn terrain_brush(
        &self,
        center: [f64; 3],
        radius: f64,
        height: f64,
        cuts: &SectionVolume,
        mut emit: impl FnMut([[f32; 3]; 2]),
    ) {
        use crate::model::terrain;
        if height == 0.
            || !height.is_finite()
            || !radius.is_finite()
            || radius < 0.001
            || !terrain::upright(&self.placement)
            || self.wire.edges.len() > crate::model::linework::MAX_ITEMS
            || self.wire.faces.iter().any(|f| f.len() != 3)
            || self.table.as_deref().is_some_and(terrain::protected)
        {
            return;
        }
        let mut points = Vec::with_capacity(self.wire.points.len());
        for &p in &self.wire.points {
            let world = self.placement.transform_point(p);
            let z = terrain::brush_height(world, center, radius, height);
            let next = if z == world[2] {
                p
            } else {
                let Ok(q) = terrain::at_height(&self.placement, p, z) else {
                    return;
                };
                q
            };
            let stored = if next == p {
                world
            } else {
                self.placement.transform_point(next)
            };
            points.push((stored.map(|x| x as f32), next != p));
        }
        for (i, &[a, b]) in self.wire.edges.iter().enumerate() {
            if self.wire.flags(i) & 2 == 0 && (points[a].1 || points[b].1) {
                if let Some(line) = cuts.segment([points[a].0, points[b].0]) {
                    emit(line);
                }
            }
        }
    }

    pub fn texture_sample(
        &self,
        face: usize,
        back: bool,
    ) -> Option<crate::model::textures::Sample> {
        let attr = self.face_attributes(face)?;
        let map = if back {
            attr.back_texture.as_ref()
        } else {
            attr.texture.as_ref()
        }?;
        let (anchor, normal, _) =
            crate::model::explicit::plane(&self.wire.points, self.wire.faces.get(face)?).ok()?;
        Some(crate::model::textures::Sample::new(
            self.placement.clone(),
            anchor.to_array(),
            normal.to_array(),
            map.uvw?,
        ))
    }
    pub fn sample_on_face(
        &self,
        sample: &crate::model::textures::Sample,
        face: usize,
    ) -> Option<[f64; 8]> {
        let outer = self.wire.faces.get(face)?;
        let (_, normal, _) = crate::model::explicit::plane(&self.wire.points, outer).ok()?;
        Some(sample.project(&self.placement, normal.to_array(), &self.wire.points, outer))
    }

    pub fn paint_mapping(
        &self,
        sample: Option<&crate::model::textures::Sample>,
        tile: &crate::model::textures::Tile,
        face: usize,
    ) -> Option<[f64; 8]> {
        if let Some(sample) = sample {
            return self.sample_on_face(sample, face);
        }
        let (_, n, _) =
            crate::model::explicit::plane(&self.wire.points, self.wire.faces.get(face)?).ok()?;
        Some(tile.mapping(n.to_array(), None))
    }

    pub fn wrap_texture(
        &self,
        seed: usize,
        selected: Option<&[usize]>,
        mapping: [f64; 8],
    ) -> Option<std::collections::BTreeMap<usize, [f64; 8]>> {
        self.wire.faces.get(seed)?;
        let maps = crate::model::textures::wrap(&self.wire, seed, selected, mapping)?;
        if maps.keys().any(|&f| {
            self.face_attributes(f)
                .is_some_and(|r| r.hidden || r.protected)
        }) {
            return None;
        }
        Some(maps)
    }

    /// Align a view to one original face, independent of which side was picked.
    /// The target is the mean of the outer corners, not a triangulated area
    /// centroid. A void or a display clip must not move the camera target.
    pub fn face_view(&self, face: usize) -> Option<([f64; 3], [f64; 3])> {
        use sculta_core::math::Vec3;
        let outer = self.wire.faces.get(face)?;
        if outer.len() < 3 {
            return None;
        }
        let points = &self.wire.points;
        let (origin, normal, _) = crate::model::explicit::plane(points, outer).ok()?;
        let offset = outer.iter().fold(Vec3::ZERO, |sum, &i| {
            sum + (Vec3::from_array(points[i]) - origin)
        });
        let local = origin + offset / outer.len() as f64;
        let center = self.placement.transform_point(local.to_array());
        if !center.iter().all(|v| v.is_finite()) {
            return None;
        }
        Some((center, self.world_front(normal.to_array())?))
    }

    // The inverse transpose includes instance scale and preserves the
    // definition's front side when the renderer swaps mirrored triangles.
    fn world_front(&self, normal: [f64; 3]) -> Option<[f64; 3]> {
        let frame = self.placement.frame.inverse_axes().transposed();
        Some(geometry::direction(frame.apply(normal))?.to_array())
    }

    /// The definition plane and original rings used by the native texture pins.
    pub fn texture_frame(&self, face: usize) -> Option<(Placement, [f64; 3], Vec<Vec<[f64; 3]>>)> {
        let w = &self.wire;
        let outer = w.faces.get(face)?;
        let normal =
            geometry::direction(crate::model::explicit::area_vector(&w.points, outer).to_array())?;
        let rings = std::iter::once(outer.as_slice())
            .chain(w.holes_at(face).iter().map(|r| r.as_slice()))
            .map(|r| {
                r.iter()
                    .map(|&i| self.placement.transform_point(w.points[i]))
                    .collect()
            })
            .collect();
        Some((self.placement.clone(), normal.to_array(), rings))
    }

    pub fn face_attributes(&self, face: usize) -> Option<&formo_api::FaceAttributes> {
        let faces = &self.table.as_ref()?.faces;
        faces
            .binary_search_by_key(&face, |f| f.face)
            .ok()
            .map(|i| &faces[i])
    }

    /// A complete, connected run between two displayed vertices. The screen
    /// coordinates identify endpoints only. Test collinearity on the stored
    /// local points so a rotated occurrence cannot introduce a false bend.
    pub fn straight_edge_chain(&self, ends: [[f32; 3]; 2]) -> Option<Vec<usize>> {
        if ends[0] == ends[1] {
            return None;
        }
        let wire = &self.wire;
        let mut vertices = [None; 2];
        for (v, &point) in wire.points.iter().enumerate() {
            let world = self.placement.transform_point(point);
            let shown = world.map(|x| x as f32);
            for i in 0..2 {
                if shown == ends[i]
                    && (vertices[i].replace(v).is_some()
                        || (0..3)
                            .any(|k| (world[k] - f64::from(shown[k])).abs() >= DISPLAY_TOLERANCE_M))
                {
                    return None;
                }
            }
        }
        let [Some(mut start), Some(mut end)] = vertices else {
            return None;
        };
        let line = [wire.points[start], wire.points[end]];
        let axis = (0..3).max_by(|&i, &j| {
            let extent = |k: usize| (line[1][k] - line[0][k]).abs();
            extent(i).total_cmp(&extent(j))
        })?;
        let coord = |v: usize| wire.points[v][axis];
        if coord(start) > coord(end) {
            std::mem::swap(&mut start, &mut end);
        }
        let mut next = HashMap::new();
        for (edge, &[mut a, mut b]) in wire.edges.iter().enumerate() {
            if coord(a) > coord(b) {
                std::mem::swap(&mut a, &mut b);
            }
            if coord(a) == coord(b)
                || coord(a) < coord(start)
                || coord(b) > coord(end)
                || ![a, b]
                    .iter()
                    .all(|&v| crate::model::topology::collinear(line, wire.points[v]))
            {
                continue;
            }
            if next.insert(a, (edge, b)).is_some() {
                return None;
            }
        }
        let mut chain = Vec::new();
        while start != end {
            let (edge, b) = *next.get(&start)?;
            self.visible_edge_softness(edge)?;
            chain.push(edge);
            start = b;
        }
        Some(chain)
    }

    /// Hidden edges are restored only by an explicit reveal gesture.
    pub fn visible_edge_softness(&self, edge: usize) -> Option<bool> {
        self.wire.edges.get(edge)?;
        let flags = self.wire.flags(edge);
        (flags & 2 == 0).then_some(flags & 1 != 0)
    }

    pub fn edge_attributes(&self, edge: usize) -> Option<&formo_api::EdgeAttributes> {
        let edges = &self.table.as_ref()?.edges;
        edges
            .binary_search_by_key(&edge, |e| e.edge)
            .ok()
            .map(|i| &edges[i])
    }

    pub fn selection(&self, element: formo_api::Element, clicks: u8) -> Option<Selection> {
        use crate::model::explicit::{boundary, pair};
        use formo_api::ElementKind as Kind;
        let wire = &self.wire;
        let i = element.index;
        let seed = match element.kind {
            Kind::Vertex => *crate::model::profile::first_use(wire)?.get(i)?,
            Kind::Edge => wire.edges.get(i)?[0],
            Kind::Face => wire.faces.get(i)?[0],
        };
        let mut edges = Vec::new();
        let mut faces = Vec::new();
        if clicks >= 3 {
            return Some(self.connected_selection(&[seed]));
        } else if element.kind == Kind::Face {
            faces.push(i);
            if clicks == 2 {
                let rim: std::collections::HashSet<_> = std::iter::once(&wire.faces[i])
                    .chain(wire.holes_at(i))
                    .flat_map(|ring| boundary(ring).map(pair))
                    .collect();
                edges.extend(
                    wire.edges
                        .iter()
                        .enumerate()
                        .filter_map(|(n, &edge)| rim.contains(&pair(edge)).then_some(n)),
                );
            }
        } else if element.kind == Kind::Edge {
            if let Some(&role) = wire.edge_roles.get(i).filter(|&&r| r != 0) {
                edges.extend(
                    wire.edge_roles
                        .iter()
                        .enumerate()
                        .filter_map(|(e, &r)| (r == role).then_some(e)),
                );
            } else {
                edges.push(i);
            }
            if clicks == 2 {
                faces = self.faces_at_edges(&edges, true);
            }
        }
        let whole = edges.len() == wire.edges.len() && faces.len() == wire.faces.len();
        Some(Selection {
            edges,
            faces,
            whole,
        })
    }

    fn connected_selection(&self, seeds: &[usize]) -> Selection {
        let wire = &self.wire;
        let rings = wire
            .faces
            .iter()
            .enumerate()
            .flat_map(|(f, outer)| wire.holes_at(f).iter().map(|ring| [outer[0], ring[0]]));
        let connected = crate::model::topology::connected_vertices(
            wire.points.len(),
            &wire.edges,
            rings,
            seeds,
        );
        let edges: Vec<_> = wire
            .edges
            .iter()
            .enumerate()
            .filter_map(|(n, e)| connected[e[0]].then_some(n))
            .collect();
        let faces: Vec<_> = wire
            .faces
            .iter()
            .enumerate()
            .filter_map(|(n, f)| {
                (connected[f[0]] && !self.face_attributes(n).is_some_and(|r| r.hidden)).then_some(n)
            })
            .collect();
        let whole = self.selection_covers_mesh(edges.len(), faces.len());
        Selection {
            edges,
            faces,
            whole,
        }
    }

    pub fn all_connected(
        &self,
        vertices: &[usize],
        edges: &[usize],
        faces: &[usize],
    ) -> Option<Selection> {
        let wire = &self.wire;
        let mut seeds = Vec::new();
        if !vertices.is_empty() {
            let order = crate::model::profile::first_use(wire)?;
            for &i in vertices {
                seeds.push(*order.get(i)?);
            }
        }
        for &i in edges {
            seeds.push(wire.edges.get(i)?[0]);
        }
        for &i in faces {
            seeds.push(wire.faces.get(i)?[0]);
        }
        Some(self.connected_selection(&seeds))
    }

    /// A seam internal to the selected faces is not part of their outline.
    pub fn bounding_edges(&self, faces: &[usize]) -> Option<Vec<usize>> {
        self.face_edges(faces, false)
    }

    /// Include internal seams when extracting the union of the selected faces.
    pub fn face_edges(&self, faces: &[usize], include_seams: bool) -> Option<Vec<usize>> {
        self.edges_by_face_use(faces.iter().copied(), |_, n| include_seams || n == 1)
    }

    /// Original seams whose entire incident face set is selected. A hidden
    /// neighbor still counts. Callers check each seam's own visibility.
    pub fn internal_face_edges(&self, faces: &[usize]) -> Option<Vec<usize>> {
        let wire = &self.wire;
        let mut selected = std::collections::HashSet::new();
        for &face in faces {
            if face >= wire.faces.len() || self.face_attributes(face).is_some_and(|f| f.hidden) {
                return None;
            }
            selected.insert(face);
        }
        if selected.len() < 2 {
            return Some(Vec::new());
        }
        // As in edges::local, only explicit graphs can have more than two
        // incident faces. The other multi-face primitives are closed shells.
        self.edges_by_face_use(selected, |edge, n| {
            n >= 2 && n == wire.explicit.as_ref().map_or(2, |g| g.incidence[edge])
        })
    }

    fn edges_by_face_use(
        &self,
        faces: impl IntoIterator<Item = usize>,
        include: impl Fn(usize, usize) -> bool,
    ) -> Option<Vec<usize>> {
        use crate::model::explicit::{boundary, pair};
        let wire = &self.wire;
        let mut uses = std::collections::HashMap::new();
        for f in faces {
            for ring in std::iter::once(wire.faces.get(f)?).chain(wire.holes_at(f)) {
                for e in boundary(ring) {
                    *uses.entry(pair(e)).or_insert(0usize) += 1;
                }
            }
        }
        Some(
            wire.edges
                .iter()
                .enumerate()
                .filter_map(|(i, &e)| {
                    uses.get(&pair(e))
                        .is_some_and(|&n| include(i, n))
                        .then_some(i)
                })
                .collect(),
        )
    }

    /// Resolve one hit in this immutable drawing. Never treat a triangulation
    /// index or the raw order of a compact prism as an editable vertex.
    pub fn linked_outline(
        &self,
        element: formo_api::Element,
        endpoint: Option<usize>,
    ) -> Option<LinkedOutline> {
        self.outline(element, endpoint, false)
    }

    /// A visible face may be copied with its hidden or softened boundary.
    /// This does not authorize a linked move of the protected seam.
    pub fn selection_outline(
        &self,
        element: formo_api::Element,
        endpoint: Option<usize>,
    ) -> Option<LinkedOutline> {
        self.outline(element, endpoint, true)
    }

    fn outline(
        &self,
        element: formo_api::Element,
        endpoint: Option<usize>,
        selecting: bool,
    ) -> Option<LinkedOutline> {
        use formo_api::{Element, ElementKind as Kind};
        let wire = &self.wire;
        let mut picked = vec![false; wire.points.len()];
        let mut element = element;
        let mut elements = Vec::new();
        let loops = |face: usize| {
            wire.faces[face]
                .iter()
                .chain(wire.holes_at(face).iter().flatten())
        };
        match element.kind {
            Kind::Edge => {
                self.visible_edge_softness(element.index)?;
                let pair = wire.edges.get(element.index)?;
                if let Some(end) = endpoint {
                    let v = *pair.get(end)?;
                    picked[v] = true;
                    let order = crate::model::profile::first_use(wire)?;
                    element = Element {
                        kind: Kind::Vertex,
                        index: order.iter().position(|&u| u == v)?,
                    };
                } else if !selecting
                    && wire.explicit.is_some()
                    && wire.edge_roles.get(element.index).is_some_and(|&r| r != 0)
                {
                    // Use the same range for direct M and single-click selection.
                    // Endpoint hits above remain individual vertex picks.
                    for index in self.selection(element, 1)?.edges {
                        elements.push(Element {
                            kind: Kind::Edge,
                            index,
                        });
                        for i in wire.edges[index] {
                            picked[i] = true;
                        }
                    }
                } else {
                    for &i in pair {
                        picked[i] = true;
                    }
                }
            }
            Kind::Face if endpoint.is_none() && element.index < wire.faces.len() => {
                for &i in loops(element.index) {
                    picked[i] = true;
                }
            }
            _ => return None,
        }
        let segments = self.moving_segments(&picked, selecting)?;
        let faces = (0..wire.faces.len())
            .filter(|&f| {
                if element.kind == Kind::Face {
                    return f == element.index;
                }
                if element.kind == Kind::Vertex {
                    return loops(f).any(|&i| picked[i]);
                }
                std::iter::once(&wire.faces[f])
                    .chain(wire.holes_at(f))
                    .any(|ring| {
                        crate::model::explicit::boundary(ring).any(|[a, b]| picked[a] && picked[b])
                    })
            })
            .collect();
        Some(LinkedOutline {
            folds: self.incident_folds(&picked),
            element,
            elements,
            segments,
            faces,
        })
    }

    pub fn selection_folds(&self, elements: &[formo_api::Element]) -> Vec<FoldPreview> {
        self.selection_points(elements).map_or_else(Vec::new, |mask| self.incident_folds(&mask))
    }

    fn incident_folds(&self, mask: &[bool]) -> Vec<FoldPreview> {
        let wire = &self.wire;
        if wire.edge_roles.iter().any(|&role| role != 0) {
            return Vec::new();
        }
        wire.faces.iter().enumerate().filter_map(|(face, ring)| {
            if !(4..=130).contains(&ring.len()) || !wire.holes_at(face).is_empty()
                || !ring.iter().any(|&i| mask[i]) || ring.iter().all(|&i| mask[i])
                || self.table.as_ref().is_some_and(|table| {
                    table.faces.binary_search_by_key(&face, |r| r.face).ok()
                        .is_some_and(|i| table.faces[i].hidden || table.faces[i].protected)
                }) {
                return None;
            }
            Some(FoldPreview {
                placement: self.placement.clone(),
                points: ring.iter().map(|&i| wire.points[i]).collect(),
                moved: ring.iter().map(|&i| mask[i]).collect(),
            })
        }).take(128).collect()
    }

    fn moving_segments(
        &self,
        picked: &[bool],
        selecting: bool,
    ) -> Option<Vec<([[f64; 3]; 2], [bool; 2])>> {
        let mut segments = Vec::new();
        for (e, pair) in self.wire.edges.iter().enumerate() {
            let moving = pair.map(|v| picked[v]);
            if moving.contains(&true) {
                let flags = self.wire.flags(e);
                // An incident hidden line is omitted from the selection
                // outline. Linked deformation still checks every incident row.
                if selecting && flags & 2 != 0 {
                    continue;
                }
                if flags & 2 != 0 || !selecting && flags & 1 != 0 {
                    return None;
                }
                segments.push((self.edge(e)?, moving));
            }
        }
        Some(segments)
    }

    /// Preview in this occurrence. The command resolves these elements again
    /// on the original mesh and checks the entire motion before storage.
    pub fn selection_segments(
        &self,
        elements: &[formo_api::Element],
    ) -> Option<Vec<([[f64; 3]; 2], [bool; 2])>> {
        if !elements
            .iter()
            .any(|e| e.kind == formo_api::ElementKind::Face)
            && elements.iter().any(|e| {
                e.kind == formo_api::ElementKind::Edge
                    && self.visible_edge_softness(e.index).is_none()
            })
        {
            return None;
        }
        self.moving_segments(&self.selection_points(elements)?, true)
    }

    /// In the same first-use order as dimension bindings, including hole rims.
    pub fn selection_vertices(&self, elements: &[formo_api::Element]) -> Option<Vec<bool>> {
        let mask = self.selection_points(elements)?;
        Some(
            crate::model::profile::first_use(&self.wire)?
                .into_iter()
                .map(|i| mask[i])
                .collect(),
        )
    }

    fn selection_points(&self, elements: &[formo_api::Element]) -> Option<Vec<bool>> {
        use formo_api::ElementKind;
        let wire = &self.wire;
        let mut picked = vec![false; wire.points.len()];
        let mut order = None;
        for e in elements {
            match e.kind {
                ElementKind::Vertex => {
                    if order.is_none() {
                        order = Some(crate::model::profile::first_use(wire)?);
                    }
                    picked[*order.as_ref()?.get(e.index)?] = true;
                }
                ElementKind::Edge => {
                    for &v in wire.edges.get(e.index)? {
                        picked[v] = true;
                    }
                }
                ElementKind::Face => {
                    for &v in wire
                        .faces
                        .get(e.index)?
                        .iter()
                        .chain(wire.holes_at(e.index).iter().flatten())
                    {
                        picked[v] = true;
                    }
                }
            }
        }
        Some(picked)
    }

    /// Match only original boundaries. Render diagonals do not count, even
    /// when a selection window crosses the middle of a triangulated panel.
    pub fn faces_at_edges(&self, edges: &[usize], crossing: bool) -> Vec<usize> {
        use crate::model::explicit::{boundary, pair};
        let wire = &self.wire;
        let keys: std::collections::HashSet<_> = edges
            .iter()
            .filter_map(|&i| wire.edges.get(i).copied().map(pair))
            .collect();
        wire.faces
            .iter()
            .enumerate()
            .filter_map(|(i, outer)| {
                if self.face_attributes(i).is_some_and(|r| r.hidden) {
                    return None;
                }
                let mut hits = std::iter::once(outer)
                    .chain(wire.holes_at(i))
                    .flat_map(|ring| boundary(ring))
                    .map(|e| keys.contains(&pair(e)));
                (if crossing {
                    hits.any(|v| v)
                } else {
                    hits.all(|v| v)
                })
                .then_some(i)
            })
            .collect()
    }

    /// Reuse a copy source after a weld only if the entire old
    /// definition is still a prefix in the canonical first-use order.
    /// A split edge, changed rim or reassigned finish invalidates the array.
    pub fn preserved_copy_rows(&self, next: &Self) -> Option<Vec<formo_api::Element>> {
        use crate::model::topology::local_wire;
        use formo_api::{Element, ElementKind};
        if self.placement != next.placement {
            return None;
        }
        let before = local_wire(&self.wire).ok()?;
        let after = local_wire(&next.wire).ok()?;
        if !after.points.starts_with(&before.points)
            || !after.edges.starts_with(&before.edges)
            || !after.faces.starts_with(&before.faces)
            || (0..before.edges.len()).any(|i| {
                self.wire.flags(i) != next.wire.flags(i)
                    || self.edge_attributes(i) != next.edge_attributes(i)
            })
            || (0..before.faces.len()).any(|i| self.face_attributes(i) != next.face_attributes(i))
        {
            return None;
        }
        let rows = |n, kind| (0..n).map(move |index| Element { kind, index });
        Some(
            rows(before.edges.len(), ElementKind::Edge)
                .chain(rows(before.faces.len(), ElementKind::Face))
                .collect(),
        )
    }

    pub fn selection_covers_mesh(&self, edges: usize, faces: usize) -> bool {
        edges == self.wire.edges.len() && faces == self.wire.faces.len()
    }

    /// A wire endpoint can start a line even with its owner selected.
    /// This does not grant permission to split the underlying edge.
    pub fn is_wire(&self) -> bool {
        self.wire.faces.is_empty()
    }

    /// Cheap menu filter. Validate connectivity, visibility and planarity
    /// in the transaction that actually requests the face.
    pub fn wire_candidate(&self) -> bool {
        self.wire.edge_roles.is_empty() && self.wire.faces.is_empty() && self.wire.edges.len() >= 3
    }

    /// ExtendPath operates only on the unbranched path drawn so far.
    pub fn is_open_path(&self, n: usize) -> bool {
        self.wire.edge_roles.is_empty()
            && self.wire.faces.is_empty()
            && self.wire.points.len() == n
            && self.wire.edges.len() + 1 == n
            && self
                .wire
                .edges
                .iter()
                .enumerate()
                .all(|(i, e)| *e == [i, i + 1])
    }

    /// Bounds of the complete definition in its own axes, including loose
    /// edges. Callers draw handles from this snapshot, never from triangles.
    pub fn local_box(&self) -> (&Placement, [[f64; 3]; 2]) {
        (&self.placement, self.wire.bounds)
    }

    /// Original endpoint IDs in the same first-use order as ReadMeshes.
    pub fn bevel_vertices(&self) -> Option<Vec<[usize; 2]>> {
        let mut rank = vec![0; self.wire.points.len()];
        for (i, v) in crate::model::profile::first_use(&self.wire)?
            .into_iter()
            .enumerate()
        {
            rank[v] = i
        }
        Some(self.wire.edges.iter().map(|e| e.map(|v| rank[v])).collect())
    }

    /// Return the changed face loops in world metres for this occurrence.
    pub fn bevel_preview(
        &self,
        elements: &[formo_api::Element],
        options: &formo_api::BevelOptions,
    ) -> Result<BevelPreview> {
        use crate::model::topology;
        if !self.wire.edge_roles.is_empty() {
            return crate::model::fail("curve", "Keep analytic curve sources intact.");
        }
        let mut graph = topology::local_wire(&self.wire)?;
        topology::check_source(
            &formo_api::TopologyEdit::Bevel {
                elements: elements.to_vec(),
                options: options.clone(),
            },
            self.wire.explicit.is_some(),
            &graph,
            false,
        )?;
        let mut attrs = self.table.as_deref().cloned().unwrap_or_default();
        let section = topology::bevel::preview(&mut graph, &mut attrs, elements, options)?;
        let mut loops = Vec::new();
        for (f, rings) in graph.faces.iter().enumerate() {
            if let Some(old) = self.wire.faces.get(f) {
                if old.len() == rings[0].len()
                    && old
                        .iter()
                        .zip(&rings[0])
                        .all(|(&a, &b)| self.wire.points[a] == graph.points[b])
                {
                    continue;
                }
            }
            for ring in rings {
                loops.push(
                    ring.iter()
                        .map(|&v| self.placement.transform_point(graph.points[v]))
                        .collect(),
                );
            }
        }
        Ok(BevelPreview { section, loops })
    }

    pub fn edge_vertices(&self, index: usize) -> Option<[usize; 2]> {
        let [a, b] = *self.wire.edges.get(index)?;
        let order = crate::model::profile::first_use(&self.wire)?;
        Some([
            order.iter().position(|&v| v == a)?,
            order.iter().position(|&v| v == b)?,
        ])
    }

    /// Face bounds stay available even when every boundary stroke is hidden.
    pub fn face_corners(&self, index: usize) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.wire.faces.get(index).into_iter().flatten()
            .map(|&i| self.placement.transform_point(self.wire.points[i]))
    }

    pub fn edge(&self, index: usize) -> Option<[[f64; 3]; 2]> {
        let ends = self.wire.edges.get(index)?;
        Some(ends.map(|i| self.placement.transform_point(self.wire.points[i])))
    }

    /// The full original face at a display triangle, including its voids.
    /// Transform the area vector by the cofactor of the occurrence.
    pub fn net_area(&self, index: usize) -> Option<f64> {
        let face = self.triangles.get(index)?.face;
        let area = |ring: &[usize]| {
            let v = crate::model::explicit::area_vector(&self.wire.points, ring);
            let [a,b,c]=self.placement.frame.transposed().0.map(sculta_core::math::Vec3::from_array);
            let [x,y,z]=v.to_array();
            let w=b.cross(c)*x+c.cross(a)*y+a.cross(b)*z;
            w.dot(w).sqrt() * 0.5
        };
        let value=area(self.wire.faces.get(face)?)-self.wire.holes_at(face).iter().map(|r|area(r)).sum::<f64>();
        (value>0.).then_some(value)
    }

    /// A point and the front normal in world metres. Form the cross product
    /// before translation. A reflected occurrence swaps triangle winding for
    /// display, so its front normal still follows the placement frame.
    pub fn plane(&self, index: usize) -> Option<[[f64; 3]; 2]> {
        use sculta_core::math::Vec3;
        let [a, b, c] = self
            .triangles
            .get(index)?
            .vertices
            .map(|i| Vec3::from_array(self.wire.points[i]));
        let normal = geometry::direction((b - a).cross(c - a).to_array())?;
        Some([
            self.placement.transform_point(a.to_array()),
            self.world_front(normal.to_array())?,
        ])
    }
}

/// C on an existing plate uses the same radius and first spoke as a free
/// circle. Keep the original f64 stations through the contact checks.
pub fn circle_edit(
    placement: &Placement,
    face: usize,
    center: [f64; 3],
    normal: [f64; 3],
    rim: [f64; 3],
    typed: Option<f64>,
    sides: u32,
) -> Result<formo_api::TopologyEdit> {
    let formo_api::Step::RadialProfile { plane: Some(plane), radius, .. } =
        radial_profile(center, normal, rim, typed, sides, true)?
    else {
        return Err(Failure::new("plane", "Pick a circle on the original face."));
    };
    let radial = geometry::Radial { height: 0., radius, sides, smooth: true };
    if !(12..=256).contains(&sides) || !radius.is_finite() || radius <= 0.0001 {
        return Err(Failure::new("segments", "Use a positive radius and 12 to 256 segments."));
    }
    let frame = geometry::Orientation::on_plane(plane)?;
    let mut points = Vec::with_capacity(sides as usize);
    for i in 0..sides {
        let [x, y] = radial.vertex(i);
        let d = frame.apply([x, y, 0.]);
        let world = std::array::from_fn(|j| center[j] + d[j]);
        let local = placement.local_point(world);
        let shown = placement.transform_point(local.map(|v| f64::from(v as f32)));
        if !(0..3).all(|j| (f64::from(shown[j] as f32) - world[j]).abs() < DISPLAY_TOLERANCE_M) {
            return Err(Failure::new("precision", "The circle would move at file precision."));
        }
        points.push(local);
    }
    Ok(formo_api::TopologyEdit::InsetCircle { face, points })
}

/// Convert a rim pick into the work plane's X direction. Typed radii
/// survive independently of the rounded construction cursor.
pub fn radial_profile(
    origin: [f64; 3],
    normal: [f64; 3],
    rim: [f64; 3],
    typed: Option<f64>,
    sides: u32,
    smooth: bool,
) -> std::result::Result<formo_api::Step, formo_api::Failure> {
    use sculta_core::math::Vec3;
    let n = geometry::direction(normal)
        .ok_or_else(|| formo_api::Failure::new("plane", "Pick a drawing plane."))?;
    let v = Vec3::from_array(rim) - Vec3::from_array(origin);
    let radial = v - n * n.dot(v);
    let radius = typed.unwrap_or_else(|| radial.dot(radial).sqrt());
    let x_hint = (radial.dot(radial) >= 1e-12).then(|| radial.to_array());
    Ok(formo_api::Step::RadialProfile {
        alias: None,
        name: None,
        origin,
        radius,
        sides,
        smooth,
        plane: Some(formo_api::WorkPlane { normal, x_hint }),
    })
}

impl Definition<'_> {
    pub fn radial_centers(&self) -> impl Iterator<Item = [f64; 3]> {
        self.wire
            .radial
            .or_else(|| self.wire.explicit.as_ref()?.wire_circle.as_deref().copied())
            .into_iter()
            .flat_map(|r| {
                [[0.; 3], [0., 0., r.height]]
                    .into_iter()
                    .take(if r.height != 0. { 2 } else { 1 })
            })
    }

    pub fn pick_source(&self, placement: &Placement) -> PickSource {
        PickSource {
            table: self.table.cloned(),
            wire: self.wire.clone(),
            triangles: self.triangles.clone(),
            placement: placement.clone(),
        }
    }

    pub fn texture_normal(&self, face: usize) -> Option<[f64; 3]> {
        let ring = self.wire.faces.get(face)?;
        let area = crate::model::explicit::area_vector(&self.wire.points, ring);
        geometry::direction(area.to_array()).map(|n| n.to_array())
    }

    pub fn texture_sides(
        &self,
        inherited: Option<&str>,
        library: &crate::model::textures::Library,
    ) -> [bool; 2] {
        if library.is_empty() {
            return [false; 2];
        }
        let painted = |m: Option<&str>| m.is_some_and(|m| library.get(m).is_some());
        let faces = self.attributes.map_or(&[][..], |a| a.faces.as_slice());
        let mut sides = [faces.len() < self.face_count() && painted(inherited); 2];
        for row in faces.iter().filter(|r| !r.hidden) {
            let front = painted(row.material.as_deref().or(inherited));
            sides[0] |= front;
            sides[1] |= if row.double_sided {
                front
            } else {
                painted(row.back_material.as_deref().or_else(|| {
                    if row.material.is_none() {
                        inherited
                    } else {
                        None
                    }
                }))
            };
        }
        sides
    }

    pub fn points(&self) -> &[[f64; 3]] {
        &self.wire.points
    }

    pub fn edges(&self) -> &[[usize; 2]] {
        &self.wire.edges
    }

    /// A loose stroke has no incident face, even on a mesh that also has
    /// closed regions. Reuse the topology built with the drawing.
    pub fn loose_edge(&self, edge: usize) -> bool {
        self.wire.edges.get(edge).is_some()
            && (self.wire.faces.is_empty()
                || self.wire.explicit.as_ref().is_some_and(|graph| {
                    graph.incidence.get(edge) == Some(&0)
                }))
    }

    pub fn soft(&self, edge: usize) -> bool {
        self.wire.flags(edge) & 1 != 0
    }

    pub fn has_hidden_elements(&self) -> bool {
        self.wire.explicit.as_ref().is_some_and(|g| g.has_hidden)
            || self
                .attributes
                .is_some_and(|a| a.faces.iter().any(|r| r.hidden))
    }

    pub fn hidden(&self, edge: usize) -> bool {
        self.wire.flags(edge) & 2 != 0
    }

    /// An extruded profile stores its original base first, outer ring
    /// then holes. A compact box only guarantees the four base corners.
    pub fn prism_outer_len(&self) -> Option<usize> {
        self.local_height?;
        self.wire
            .cylinder
            .is_none()
            .then(|| self.wire.faces[0].len())
    }

    pub fn face_count(&self) -> usize {
        self.wire.faces.len()
    }

    /// Unlike whole-profile extrusion, F also accepts a single explicit
    /// face, including a sloped one or one with element paint.
    pub fn can_offset(&self) -> bool {
        self.wire.edge_roles.is_empty() && crate::model::topology::isolated(
            self.face_count(),
            self.edges().len(),
            self.face_loops(0).map(<[usize]>::len),
        )
    }

    /// Reflect the definition-wide layer gate in the viewport. The write
    /// still checks grants and the current layer state in the transaction.
    pub fn editable_layers(&self, allowed: impl Fn(&str) -> bool) -> bool {
        use crate::model::attributes::{assigned_layers, uses_default_layer};
        if let Some(images) = self.pictures {
            return images.iter().all(|image| allowed(&image.layer));
        }
        let Some(table) = self.attributes else {
            return allowed(DEFAULT_LAYER);
        };
        (allowed(DEFAULT_LAYER)
            || !uses_default_layer(table, self.face_count() + self.edges().len()))
            && assigned_layers(table).all(allowed)
    }

    /// Ordered curve runs on an explicit mesh require a root-level pull.
    pub fn segmented_curves(&self) -> bool {
        self.wire.explicit.is_some() && !self.wire.edge_roles.is_empty()
    }

    /// Face ordinals for pulls, openings and movable dividers. Resolve
    /// once per drawing, then check the distance and sweep on the next edit.
    pub fn edit_controls(&self) -> EditControls {
        crate::model::topology::edit_controls(&self.wire, self.attributes)
    }

    pub fn face_loops(&self, face: usize) -> impl Iterator<Item = &[usize]> {
        self.wire
            .faces
            .get(face)
            .map(Vec::as_slice)
            .into_iter()
            .chain(self.wire.holes_at(face).iter().map(Vec::as_slice))
    }

    /// Query once when preparing the pick buffers, not on every pointer move.
    pub fn opening(&self) -> Option<Opening> {
        self.edit_controls().opening
    }
}

pub struct Item<'a> {
    /// The nearest assigned layer for display. Does not change edit scope.
    pub display_layer: &'a str,
    pub object: &'a Object,
    pub parent: Option<&'a str>,
    pub root: &'a str,
    pub terrain: Option<crate::model::terrain::Display>,
    pub depth: usize,
    pub world: Placement,
    pub mirrored: bool,
    pub material: Option<&'a str>,
    pub visible: bool,
    pub editable: bool,
    /// True for a special or noneditable container and all its descendants.
    /// Other branches of the same root do not inherit this restriction.
    pub protected_container: bool,
    /// A group may have both local geometry and children.
    pub component: bool,
    pub definition: Option<usize>,
    pub bounds: Option<[[f64; 3]; 2]>,
}

impl Item<'_> {
    pub fn absolute_scale(&self) -> Option<[f64; 3]> {
        let baked = self.object.scale_factors.as_deref().copied();
        let Some(s) = self.object.instance_scale.as_deref() else {
            return baked;
        };
        let base = baked.unwrap_or([1.; 3]);
        let local = self.object.drawing_axes.as_deref().map_or(*s, |axes| {
            crate::model::batch::scaling::in_child(axes.frame, *s).expect("validated drawing axes")
        });
        Some(std::array::from_fn(|i| base[i] * local[i]))
    }

    /// Drawing coordinates in this occurrence, independent of mesh storage.
    pub fn drawing_frame(&self) -> Placement {
        // Drawing axes and the scale grips are always unit length, even
        // when mesh vertices are transformed by a scaled placement.
        let mut rigid = self.world.clone();
        if let Some(scale) = self.object.instance_scale.as_deref() {
            if self.depth == 0 {
                rigid.frame = geometry::Orientation::from(self.object).rows();
            } else {
                for row in &mut rigid.frame.0 {
                    *row = std::array::from_fn(|i| row[i] / scale[i]);
                }
            }
        }
        let Some(axes) = self.object.drawing_axes.as_deref() else {
            return rigid;
        };
        let mut frame = crate::model::hierarchy::drawing_frame(&rigid, axes);
        frame.origin = self.world.transform_point(axes.origin);
        frame
    }


}

pub struct DimensionLine {
    pub anchors: [[f64; 3]; 2],
    pub offset: [f64; 3],
    pub axis: Option<String>,
    pub layer: Option<String>,
    pub text: Option<String>,
}

impl DimensionLine {
    /// Endpoints of the visible line and its measured length in metres.
    /// Rebase before projecting into the same f32 layout as the Qt host, so
    /// a short annotation far from the origin retains its measured length.
    pub fn layout(&self) -> ([[f64; 3]; 2], f64) {
        Self::projected(self.anchors, self.offset, self.axis.as_deref())
    }

    pub(in crate::model) fn projected(
        [a, b]: [[f64; 3]; 2],
        offset: [f64; 3],
        axis: Option<&str>,
    ) -> ([[f64; 3]; 2], f64) {
        let (line, distance, _) = Self::projected_frame([a, b], offset, axis);
        (line, distance)
    }

    pub(in crate::model) fn projected_frame(
        [a, b]: [[f64; 3]; 2],
        offset: [f64; 3],
        axis: Option<&str>,
    ) -> ([[f64; 3]; 2], f64, Option<[f64; 3]>) {
        use crate::drawing_vector::{length, Hypot, V3};
        use std::convert::Infallible;
        let ab: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let direction = match axis {
            Some("x") => Some(0),
            Some("y") => Some(1),
            Some("z") => Some(2),
            _ => None,
        };
        let v = |[x, y, z]: [f64; 3]| V3(x as f32, y as f32, z as f32);
        let axis = direction.map(|i| {
            let mut u = [0.; 3];
            u[i] = 1.;
            v(u)
        });
        let h = if cfg!(windows) {
            Hypot::Msvc
        } else {
            Hypot::LibStdCxx
        };
        let Ok((_, _, start, end, linear)) = crate::dimension_layout::project_row(
            V3(0., 0., 0.),
            v(ab),
            v(offset),
            axis,
            &|p| Ok::<_, Infallible>(length(p, h)),
            &|p, q| Ok(p.dot(q, h)),
        );
        let distance = if let Some(i) = direction.filter(|_| linear.is_some()) {
            ab[i].abs()
        } else {
            ab[0].hypot(ab[1]).hypot(ab[2])
        };
        let line = [start, end].map(|V3(x, y, z)| {
            [
                a[0] + f64::from(x),
                a[1] + f64::from(y),
                a[2] + f64::from(z),
            ]
        });
        (
            line,
            distance,
            linear.map(|V3(x, y, z)| [x, y, z].map(f64::from)),
        )
    }
}

/// Swatch for controls and edges, with the original channels for the matte
/// shader whenever the swatch alone would change the surface color.
pub struct Swatch<'a> {
    pub name: &'a str,
    pub color: [u8; 4],
    pub material_rgba: Option<[f64; 4]>,
}

impl<'a> Swatch<'a> {
    fn new(name: &'a str, channels: [f64; 3]) -> Self {
        let rgb @ [r, g, b] = crate::paint::rgb8(channels);
        let [red, green, blue] = channels;
        Self {
            name,
            color: [r, g, b, 255],
            material_rgba: (crate::paint::normalized(rgb) != channels)
                .then_some([red, green, blue, 1.0]),
        }
    }
}

pub struct Drawing<'a> {
    pub aids: formo_api::ModelingAids,
    pub cuts: SectionVolume,
    pub clipped: HashMap<usize, SectionMesh>,
    pub history: History,
    pub units: Option<&'a Units>,
    pub dimension_style: Option<&'a DimensionStyle>,
    pub definitions: Vec<Definition<'a>>,
    pub items: Vec<Item<'a>>,
    pub layers: &'a [Layer],
    pub layer_folders: &'a [formo_api::LayerFolder],
    pub hatch_patterns: &'a crate::model::pat::Library,
    pub bricks: &'a formo_api::BrickLibrary,
    pub line_types: &'a crate::model::lin::Styles,
    pub active_layer: &'a str,
    pub north_deg: f64,
    pub textures: &'a crate::model::textures::Library,
    pub reference_images: &'a [crate::model::textures::Reference],
    pub site: &'a crate::model::survey::Book,
    pub guides: &'a [formo_api::ConstructionGuide],
    pub materials: Vec<Swatch<'a>>,
    pub dimensions: Vec<DimensionLine>,
}

/// Local drawing axes and the full, unrounded vertex span of a grouped
/// selection. Keep this separate from edit permissions for loose meshes.
#[derive(Clone)]
pub struct ScaleBox {
    /// Only the original top-level scale targets can expose scale grips.
    pub scale_grips: bool,
    pub slot: usize,
    pub frame: Placement,
    pub limits: [[f64; 3]; 2],
}

impl Drawing<'_> {
    pub fn scale_boxes(&self) -> HashMap<String, ScaleBox> {
        let mut boxes = self.closed_boxes(0..self.items.len(), 0);
        boxes.retain(|_, b| b.scale_grips);
        boxes
    }

    /// Oriented boxes of the direct, closed placements in a resolved edit
    /// scope. These give drawing references only, never edit permissions.
    pub fn closed_boxes(
        &self,
        scope: std::ops::Range<usize>,
        depth: usize,
    ) -> HashMap<String, ScaleBox> {
        let Some(items) = self.items.get(scope.clone()) else {
            return HashMap::new();
        };
        if items.first().is_some_and(|item| item.depth != depth)
            || items.iter().any(|item| item.depth < depth)
            || self.items.get(scope.end).is_some_and(|item| item.depth > depth)
        {
            return HashMap::new();
        }
        let layers: HashMap<_, _> = self
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l.writable()))
            .collect();
        let mut boxes = HashMap::new();
        let mut roots = items
            .iter()
            .enumerate()
            .filter(|(_, r)| r.depth == depth)
            .peekable();
        while let Some((offset, root)) = roots.next() {
            let end = roots.peek().map_or(items.len(), |(i, _)| *i);
            if !root.editable
                || (root.component
                    && (root.object.child_count != 0 || root.definition.is_none()))
                || (!root.component && (root.object.child_count == 0 || root.definition.is_some()))
            {
                continue;
            }
            let rows = &items[offset..end];
            let mut scale = ScaleBox {
                scale_grips: depth == 0,
                slot: scope.start + offset,
                frame: root.drawing_frame(),
                limits: [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]],
            };
            let allowed = rows.iter().all(|item| {
                if item.component && item.depth != depth {
                    scale.scale_grips = false;
                }
                if !item.editable || item.component && item.object.child_count > 0 {
                    return false;
                }
                let Some(i) = item.definition else {
                    return item.object.child_count > 0;
                };
                let mesh = &self.definitions[i];
                if item.object.child_count > 0
                    || !mesh.editable_layers(|k| layers.get(k) == Some(&true))
                {
                    return false;
                }
                for image in mesh.pictures.unwrap_or_default() {
                    scale.scale_grips = false;
                    for p in image.plane_points() {
                        let q = scale.frame.local_point(item.world.transform_point(p));
                        geometry::extend_scale_bounds(&mut scale.limits, q);
                    }
                }
                for &p in mesh.points() {
                    let q = scale.frame.local_point(item.world.transform_point(p));
                    geometry::extend_scale_bounds(&mut scale.limits, q);
                }
                true
            });
            if allowed && scale.limits[0][0].is_finite() {
                boxes.insert(root.object.id.clone(), scale);
            }
        }
        boxes
    }
}

enum Source {
    Wire(Weak<WireMesh>),
    Primitive([u64; 3]),
}

impl Source {
    fn matches(&self, mesh: &Mesh) -> bool {
        match self {
            Self::Wire(key) => mesh.projection_source().is_some_and(|w| key.ptr_eq(&w)),
            Self::Primitive(key) => {
                mesh.projection_source().is_none() && mesh.primitive_key() == Some((*key, 0))
            }
        }
    }
}

struct Surface {
    source: Source,
    triangles: Arc<[Triangle]>,
}

fn invalid() -> Failure {
    Failure::new(
        "display",
        "Cannot resolve the complete drawing of this document.",
    )
}

impl Surface {
    fn build(mesh: &Mesh, wire: &WireMesh) -> Result<Self> {
        // The same surface used by sections and STEP already expands holes
        // under the original face ID. Its tessellation never becomes an edge.
        let indexed = mesh.projection_source();
        let projection = mesh.surface(&mut HashMap::new());
        let mut triangles = Vec::with_capacity(projection.faces.len() * 2);
        for (i, face) in projection.faces.iter().enumerate() {
            let source = if indexed.is_some() {
                (face.op_id as usize).checked_sub(1).ok_or_else(invalid)?
            } else {
                i
            };
            let pieces = projection.triangulate_face(i);
            if source >= wire.faces.len() || pieces.len() + 2 != face.verts.len() {
                return Err(invalid());
            }
            for vertices in pieces {
                if vertices.iter().any(|&v| v >= wire.points.len()) {
                    return Err(invalid());
                }
                triangles.push(Triangle {
                    face: source,
                    vertices,
                });
            }
        }
        let source = match indexed {
            Some(wire) => Source::Wire(wire),
            None => Source::Primitive(mesh.primitive_key().ok_or_else(invalid)?.0),
        };
        Ok(Self {
            source,
            triangles: triangles.into(),
        })
    }
}

/// One cache per project. Reuse only a verified local definition. Placements,
/// attributes, editability and visibility always come from the current state.
#[derive(Default)]
pub struct DrawingCache {
    entries: HashMap<String, Surface>,
}

impl DrawingCache {
    fn definition<'a>(
        &mut self,
        id: &'a str,
        mesh: &'a Mesh,
        identical: Option<&Definition<'_>>,
    ) -> Result<Definition<'a>> {
        let (wire, triangles) = if let Some(other) = identical {
            // This ID may previously have had a different, much larger surface.
            self.entries.remove(id);
            (other.wire.clone(), other.triangles.clone())
        } else {
            let wire = mesh.shared_wire();
            let triangles = match self.entries.get(id) {
                Some(hit) if hit.source.matches(mesh) => hit.triangles.clone(),
                _ => {
                    let surface = Surface::build(mesh, &wire)?;
                    let triangles = surface.triangles.clone();
                    self.entries.insert(id.to_owned(), surface);
                    triangles
                }
            };
            (wire, triangles)
        };
        let local_height = mesh.is_solid().then_some(wire.bounds[1][2]);
        Ok(Definition {
            pictures: mesh.pictures(),
            id,
            wire,
            triangles,
            attributes: mesh.attributes(),
            table: mesh.attribute_table(),
            profile: mesh.is_profile(),
            local_height,
        })
    }
}

struct Tree<'a> {
    view: Option<&'a View>,
    file: FileTree<'a>,
    owners: HashMap<&'a str, (usize, &'a Mesh)>,
    layers: HashMap<&'a str, &'a Layer>,
    items: Vec<Item<'a>>,
}

impl<'a> Tree<'a> {
    fn visit(&mut self, node: &'a Creation, parent: Option<(usize, Pose)>) -> Result<()> {
        let object = &node.object;
        let local = node.pose();
        let world = if let Some((_, pose)) = parent {
            pose.child(local)?
        } else {
            local
        };
        let ancestor = parent.map(|(i, _)| &self.items[i]);
        let root = ancestor.map_or(object.id.as_str(), |p| p.root);
        let hidden = self.view.map_or(object.hidden, |v| v.hidden(object));
        let visible = !hidden && ancestor.is_none_or(|p| p.visible);
        let layer = self
            .layers
            .get(object.layer.as_deref().unwrap_or(DEFAULT_LAYER))
            .ok_or_else(invalid)?;
        let visible = visible && layer.visible;
        let editable = self.view.is_none()
            && visible
            && !object.locked
            && !layer.locked
            && ancestor.is_none_or(|p| p.editable);
        let owner = self.file.owner(node.source_id().unwrap_or(&object.id));
        let definition = self.owners.get(owner).copied();
        let editable = editable && definition.and_then(|(_, mesh)| mesh.pictures())
            .is_none_or(|images| images.iter().all(|p| self.layers.get(p.layer.as_str()).is_some_and(|l| l.writable())));
        let (definition, bounds) = if let Some((index, mesh)) = definition {
            let placement = world.placed(mesh.extent())?;
            (Some(index), Some(placement.bounds))
        } else if node.container.is_some() && node.mesh.is_none() {
            (None, None)
        } else {
            return Err(invalid());
        };
        let index = self.items.len();
        self.items.push(Item {
            display_layer: object
                .layer
                .as_deref()
                .or_else(|| ancestor.map(|p| p.display_layer))
                .unwrap_or(DEFAULT_LAYER),
            object,
            root,
            terrain: node
                .container
                .as_ref()
                .and_then(|c| c.terrain)
                .or_else(|| ancestor.and_then(|a| a.terrain)),
            protected_container: ancestor.is_some_and(|p| p.protected_container)
                || node.container.as_ref().is_some_and(|c| {
                    !object.editable || node.mesh.is_some() || c.source.is_some()
                        || c.terrain.is_some() || c.text.is_some()
                }),
            component: node.source_id().is_some(),
            definition,
            bounds,
            visible,
            editable,
            parent: ancestor.map(|p| p.object.id.as_str()),
            depth: ancestor.map_or(0, |p| p.depth + 1),
            world: world.into(),
            mirrored: world.orientation.mirrored,
            material: object
                .material
                .as_deref()
                .or_else(|| ancestor.and_then(|p| p.material)),
        });
        for child in node.children() {
            let child_index = self.items.len();
            self.visit(child, Some((index, world)))?;
            if let Some([lo, hi]) = self.items[child_index].bounds {
                let bounds = self.items[index].bounds.get_or_insert([lo, hi]);
                crate::include_position(bounds, lo);
                crate::include_position(bounds, hi);
            }
        }
        Ok(())
    }
}

impl Document {
    pub fn file_view(&self) -> &FileView {
        &self.view
    }

    /// Stream the same canonical FM, replacing only the view captured by the
    /// owner. Saving a backup cannot advance a model revision or change undo.
    pub fn write_fm_with_view(
        &self,
        writer: impl std::io::Write,
        view: &FileView,
    ) -> std::io::Result<()> {
        if !view.supported() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Invalid view or camera.",
            ));
        }
        self.write_bounded_snapshot(
            writer,
            super::Encoding::Current,
            view,
            crate::model::MAX_NATIVE_FILE_BYTES,
        )
        .map(drop)
    }

    /// Install once, on a fresh project or a reopened file. All undo and redo
    /// states must have passed the very same checks as the current state.
    pub fn bind_drawing(&mut self, limits: DrawingLimits) -> Result<()> {
        if self.window.is_some() || self.ctx.generation != 0 {
            return Err(invalid());
        }
        let window = Window {
            limits,
            cache: Mutex::default(),
        };
        self.checked_drawing(&window)?;
        self.fm_bound = self.admit_fm(
            self.fm_bound,
            crate::model::MAX_NATIVE_FILE_BYTES - DESKTOP_VIEW_RESERVE,
            0,
        )?;
        self.window = Some(Box::new(window));
        Ok(())
    }

    pub fn window_drawing(&self) -> Result<Drawing<'_>> {
        self.checked_drawing(self.window.as_deref().ok_or_else(invalid)?)
    }

    /// Render a temporary masonry draft at the requested paper scale.
    /// Resolve the joint style before clipping so every cap, including
    /// openings and rotated wall bands, follows the normal drawing path.
    pub fn with_brick_drawing<T>(
        &self,
        layer: &str,
        draft: formo_api::LayerHatch,
        denominator: u16,
        read: impl FnOnce(&Drawing<'_>, &[Section]) -> T,
    ) -> Result<T> {
        use formo_api::{HatchPattern, JointStyle};
        let window = self.window.as_deref().ok_or_else(invalid)?;
        let mut layers = self.layers.clone();
        let row = layers
            .iter_mut()
            .find(|l| l.name == layer && l.visible && !l.locked)
            .ok_or_else(invalid)?;
        let mut h = crate::model::cuts::checked_hatch(draft)?.ok_or_else(invalid)?;
        if denominator == 0
            || !h.pattern.is_brick()
            || !row.hatch.is_some_and(|stored| stored.pattern == h.pattern)
        {
            return Err(invalid());
        }
        if h.joints.is_none() {
            match denominator {
                1..=15 => h.joints = Some(JointStyle::Double),
                16..=74 => h.joints = Some(JointStyle::Single),
                _ => {
                    // The paper diagonal uses 1.5 mm pitch at unit scale.
                    // on_layer normally draws it at 1:50.
                    h.pattern = HatchPattern::Diagonal;
                    h.scale *= f64::from(denominator) / 50.;
                    h.angle = 0.;
                    h.on_paper = Some(true);
                    h.offset_mm = None;
                    h.brick_mm = None;
                    h.mortar = false;
                }
            }
        }
        row.hatch = Some(h);
        let drawing = self.checked_view(window, &layers, &self.sections, None)?;
        Ok(read(&drawing, &self.sections))
    }

    /// Only a live workbench layer edit can restore its original plane.
    pub fn section_layer_pick(&self, event: &formo_api::Event, path: &[String]) -> Option<u64> {
        if !path.is_empty() {
            return None;
        }
        self.live_history_entry(event)?.patch.section_layer_pick
    }

    /// Render a transient section movement against this revision in metres.
    /// Keep the original view as the source for interaction and snapping.
    pub fn with_section_drawing<T>(
        &self,
        edit: formo_api::SectionEdit,
        read: impl FnOnce(&Drawing<'_>, &[Section]) -> T,
    ) -> Result<T> {
        if !matches!(
            edit,
            formo_api::SectionEdit::Translate { .. }
                | formo_api::SectionEdit::Rotate { .. }
                | formo_api::SectionEdit::Face { .. }
        ) {
            return Err(invalid());
        }
        let window = self.window.as_deref().ok_or_else(invalid)?;
        let (target, sections) = crate::model::cuts::edit(&self.sections, edit, 1.)?;
        crate::model::cuts::validate_layer_change(&self.sections, &sections, &self.layers, target)?;
        let drawing = self.checked_view(window, &self.layers, &sections, None)?;
        Ok(read(&drawing, &sections))
    }

    /// Project the live graph into a named scene without recalling the scene.
    /// The borrowed layers and section state are local to this read. The
    /// drawing is for rendering only and never authorizes a pick or an edit.
    pub fn with_scene_drawing<T>(
        &self,
        id: &str,
        read: impl FnOnce(&Drawing<'_>, &[Section], &View) -> T,
    ) -> Result<T> {
        let window = self.window.as_deref().ok_or_else(invalid)?;
        let view = self
            .scenes
            .views
            .iter()
            .find(|v| v.id == id)
            .ok_or_else(invalid)?;
        let mut layers = self.layers.clone();
        for layer in &mut layers {
            layer.visible = view.layer_visible(layer);
        }
        let sections = view.sections(&self.sections)?;
        let drawing = self.checked_view(window, &layers, &sections, Some(view))?;
        Ok(read(&drawing, &sections, view))
    }

    fn checked_drawing(&self, window: &Window) -> Result<Drawing<'_>> {
        self.checked_view(window, &self.layers, &self.sections, None)
    }

    fn checked_view<'a>(
        &'a self,
        window: &Window,
        layers: &'a [Layer],
        sections: &[Section],
        view: Option<&'a View>,
    ) -> Result<Drawing<'a>> {
        crate::model::dimensions::check_labels(&self.dimensions)?;
        let mut cache = window.cache.lock().map_err(|_| invalid())?;
        let mut drawing = self.drawing_for(&mut cache, layers, view)?;
        let shown: std::collections::HashSet<_> = drawing
            .layers
            .iter()
            .filter(|l| l.visible)
            .map(|l| l.name.as_str())
            .collect();
        if drawing.aids.show_section_cuts {
            drawing.cuts = SectionVolume::new(sections, drawing.aids.show_section_fill, &shown);
        }
        let mut remaining = window.limits;
        let capacity = || {
            Failure::new(
                "display_limit",
                "The expanded drawing exceeds the desktop capacity.",
            )
        };
        remaining.edges = remaining
            .edges
            .checked_sub(drawing.guides.len())
            .ok_or_else(capacity)?;
        if drawing.items.len() > remaining.placements {
            return Err(capacity());
        }
        // Tree::visit emits parents first. Hidden subtrees have no visible
        // descendants. Keep just one unrounded placement per active depth.
        let mut path: Vec<Placement> = Vec::new();
        let mut pat_work = crate::model::pat::InkBudget { work: 2_000_000 };
        let mut hatches = HashMap::new();
        let mut cut_pens = HashMap::new();
        if drawing.cuts.uses_layers() {
            // A cut weight is independent of the layer's hatch. The model
            // uses relative widths, with the normal cut pen at 0.50 mm.
            for l in layers {
                if let Some(mm) = l.cut_weight {
                    cut_pens.insert(l.name.as_str(), (mm / 0.5).clamp(0.4, 2.4) as f32);
                }
            }
            hatches.extend(
                layers
                    .iter()
                    .enumerate()
                    .filter_map(|(index, l)| {
                        // The model and the scale preview both use the same
                        // project sizes. Never write this into the layer row.
                        Some((l.name.as_str(), (index, self.bricks.resolve(l.hatch?))))
                    }),
            );
        }
        for (at, item) in drawing.items.iter().enumerate().filter(|(_, i)| i.visible) {
            path.truncate(item.depth);
            if path.len() != item.depth {
                return Err(invalid());
            }
            let exact = Placement {
                origin: path.last().map_or(item.world.origin, |parent| {
                    parent.transform_point(item.object.translation.unwrap_or_default())
                }),
                frame: item.world.frame,
            };
            path.push(exact);
            let Some(index) = item.definition else {
                continue;
            };
            let mesh = &drawing.definitions[index];
            // Count every raster quad and its four snap borders per placement.
            // The empty model mesh contributes no triangles of its own.
            let pictures = mesh.pictures.unwrap_or_default();
            remaining.triangles = remaining.triangles.checked_sub(2 * pictures.len()).ok_or_else(capacity)?;
            remaining.edges = remaining.edges.checked_sub(4 * pictures.len()).ok_or_else(capacity)?;
            remaining.triangles = remaining
                .triangles
                .checked_sub(mesh.triangles.len())
                .ok_or_else(capacity)?;
            remaining.edges = remaining
                .edges
                .checked_sub(mesh.edges().len())
                .ok_or_else(capacity)?;
            if !geometry::projects_accurately(
                &item.world,
                path[item.depth].origin,
                item.bounds.ok_or_else(invalid)?,
                mesh.points().iter().copied().chain(pictures.iter().flat_map(|image| image.plane_points())),
            ) {
                return Err(Failure::new(
                    "display_precision",
                    "Use a local origin. A displayed vertex would move by 0.05 mm or more.",
                ));
            }
            if let Some(mut view) = drawing.cuts.clip(
                mesh,
                &item.world,
                |l| shown.contains(l),
                &mut remaining,
                item.display_layer,
                &hatches,
                &cut_pens,
            )? {
                if !self.patterns.is_empty() {
                    view.draw_patterns(layers, &self.patterns, &mut pat_work, &mut remaining)?;
                }
                drawing.clipped.insert(at, view);
            }
        }
        Ok(drawing)
    }

    pub fn history_state(&self) -> History {
        History {
            state: self.history_state,
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
        }
    }

    /// Read the current state without consuming event cursors or command
    /// quotas. No parser, document clone or service request is involved.
    pub fn drawing(&self, cache: &mut DrawingCache) -> Result<Drawing<'_>> {
        self.drawing_for(cache, &self.layers, None)
    }

    fn drawing_for<'a>(
        &'a self,
        cache: &mut DrawingCache,
        layers: &'a [Layer],
        view: Option<&'a View>,
    ) -> Result<Drawing<'a>> {
        let file = FileTree::new(&self.objects, &self.index, &self.shared);
        // Reuse the previous definition count as a capacity hint. A cache
        // may come from another project, so cap it at the current root count.
        let hint = cache.entries.len().min(self.objects.len());
        let mut owners = HashMap::with_capacity(hint);
        let mut definitions = Vec::with_capacity(hint);
        // Only compact boxes and rectangles are determined by size alone.
        // Stop indexing after many distinct sizes and use the ordinary
        // per-definition path for the rest of this drawing.
        let mut templates = HashMap::new();
        for node in hierarchy::walk(&self.objects) {
            if let Some(mesh) = node.mesh.as_ref().filter(|_| file.defines(node)) {
                let id = node.object.id.as_str();
                owners.insert(id, (definitions.len(), mesh));
                let identical = match mesh.primitive_key() {
                    Some((size, 0)) if templates.len() < 64 => {
                        // A first occurrence points just past the completed entries.
                        let first = *templates.entry(size).or_insert(definitions.len());
                        definitions.get(first)
                    }
                    _ => None,
                };
                let definition = cache.definition(id, mesh, identical)?;
                definitions.push(definition);
            }
        }
        cache
            .entries
            .retain(|id, _| owners.contains_key(id.as_str()));
        let mut tree = Tree {
            file,
            owners,
            view,
            layers: layers.iter().map(|l| (l.name.as_str(), l)).collect(),
            items: Vec::with_capacity(self.objects.len()),
        };
        for root in &self.objects {
            tree.visit(root, None)?;
        }
        Ok(Drawing {
            aids: view.map_or(self.scenes.aids, |v| v.recalled_aids(self.scenes.aids)),
            cuts: SectionVolume::default(),
            clipped: HashMap::new(),
            history: self.history_state(),
            units: self
                .scenes
                .document_units
                .as_ref()
                .or_else(|| self.workbench.as_ref().and_then(|m| m.units.as_ref())),
            dimension_style: self.scenes.dimension_style.as_deref(),
            definitions,
            items: tree.items,
            layers,
            layer_folders: self.layer_folders(),
            hatch_patterns: &self.patterns,
            bricks: &self.bricks,
            line_types: &self.lines,
            north_deg: self.ctx.north_deg.unwrap_or_default(),
            textures: self.textures(),
            reference_images: self.reference_images(),
            site: self.survey_book(),
            guides: &self.guides,
            active_layer: self.ctx.active_layer.as_deref().unwrap_or(DEFAULT_LAYER),
            materials: self
                .materials
                .iter()
                .map(|(name, &rgb)| Swatch::new(name, rgb))
                .collect(),
            dimensions: self.dimensions.iter().map(DimensionLine::from).collect(),
        })
    }
}
