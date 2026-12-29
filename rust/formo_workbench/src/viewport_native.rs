// SPDX-License-Identifier: GPL-3.0-or-later
//! Project the owner's borrowed drawing into the same pickable geometry used
//! by the workbench. Never feed these f32 buffers back to the document.
use super::{BackMaterial, Dimension, DimensionEnds, DimensionInk, Edge, RenderScene, Triangle};
use crate::app::units::LengthFormat;
use formo_core::model::display::Drawing;
use std::collections::HashMap;

// Match the stable name palette in core/layers.py. Layer order and visibility
// may change without repainting unrelated geometry.
pub(crate) fn layer_color(layer: &formo_api::Layer) -> [u8; 4] {
    if let Some(color) = layer.color {
        return color.rgba().map(|c| (c * 255.).round_ties_even() as u8);
    }
    let name = layer.name.as_str();
    const PALETTE: [[f64; 3]; 12] = [
        [0.86, 0.42, 0.36],
        [0.36, 0.60, 0.84],
        [0.52, 0.74, 0.40],
        [0.92, 0.70, 0.30],
        [0.62, 0.48, 0.80],
        [0.34, 0.74, 0.72],
        [0.88, 0.52, 0.70],
        [0.66, 0.58, 0.44],
        [0.56, 0.66, 0.30],
        [0.46, 0.50, 0.70],
        [0.84, 0.60, 0.48],
        [0.40, 0.66, 0.56],
    ];
    let rgb = if name == formo_api::DEFAULT_LAYER {
        [0.96, 0.95, 0.925]
    } else {
        PALETTE[crc32fast::hash(name.as_bytes()) as usize % PALETTE.len()]
    };
    let [r, g, b] = rgb.map(|v| (v * 255.).round_ties_even() as u8);
    [r, g, b, 255]
}

const DEFAULT_FACE: [u8; 4] = [235, 235, 235, 255];

// Like the layer effect in the legacy material resolver, keep any clearer
// paint. The exact channels feed the GPU, the byte swatch feeds previews.
fn face_opacity(
    (mut color, precise): ([u8; 4], Option<[f64; 4]>),
    opacity: f64,
) -> ([u8; 4], Option<[f64; 4]>) {
    if opacity >= 1. {
        return (color, precise);
    }
    let mut rgba = precise.unwrap_or_else(|| color.map(|v| f64::from(v) / 255.));
    rgba[3] = rgba[3].min(opacity);
    color[3] = (rgba[3] * 255.).round_ties_even() as u8;
    (color, Some(rgba))
}

#[derive(Clone, Default)]
pub(super) struct EdgeControls {
    moves: Vec<Motion>,
    by_edge: HashMap<usize, Binding>,
    blocked_edges: std::collections::HashSet<usize>,
}

#[derive(Clone, Copy)]
struct Binding {
    motion: usize,
    // Exempt exactly the two original incident faces from occlusion tests.
    supports: [usize; 2],
}

#[derive(Clone, Copy)]
struct Motion {
    line: super::SlidingLine,
    kind: super::BoundaryKind,
    direction: [f64; 3],
}

impl EdgeControls {
    fn insert(&mut self, edges: impl IntoIterator<Item = (usize, [usize; 2])>, motion: Motion) {
        for (e, supports) in edges {
            if self
                .by_edge
                .insert(
                    e,
                    Binding {
                        motion: self.moves.len(),
                        supports,
                    },
                )
                .is_some()
            {
                self.blocked_edges.insert(e);
            }
        }
        self.moves.push(motion);
    }
}

/// A stroke or rectangle can divide a visible face. For a rectangle on an edge the
/// second corner determines whether the user drew into the face or away.
#[derive(Default, Debug, PartialEq)]
pub(crate) enum PartitionTarget {
    #[default]
    Free,
    Face {
        id: String,
        face: usize,
        support: [f64; 3],
    },
    Border {
        owner: Option<(String, usize)>,
        support: [f64; 3],
        inward: super::Vec3,
    },
    Blocked,
}

/// A screen pick is only evidence of visibility. Original outer-loop
/// membership is resolved from the two snapped elements at commit time.
#[derive(Debug)]
pub(crate) struct CutPick {
    pub owner: String,
    pub kind: formo_api::SnapFeature,
    pub visible: std::collections::BTreeSet<usize>,
    pub path: Vec<usize>,
}

fn near_segment(point: super::Vec3, [a, b]: [super::Vec3; 2]) -> f32 {
    let d = b - a;
    let t = (point - a).dot(d) / d.length_squared();
    point.distance(a + t.clamp(0., 1.) * d)
}

fn touches(point: super::Vec3, t: &Triangle) -> bool {
    let [a, b, c] = t.points.map(super::Vec3::from_array);
    [[a, b], [b, c], [c, a]]
        .into_iter()
        .any(|e| near_segment(point, e) < 0.00005)
}

/// Only triangles from this exact occurrence can witness a shared interval.
/// Projecting the endpoints to f32 can put the stroke just outside the face.
struct RotatedRim {
    slot: usize,
    face: usize,
    contact: formo_core::model::display::BorderContact,
}

impl RotatedRim {
    fn interval(&self, geometry: &super::Geometry, tri: &Triangle) -> Option<(bool, [f64; 2])> {
        if !tri.native_face || tri.pick_key.source_slot()? != self.slot {
            return None;
        }
        let (_, index) = tri.pick_key.source(geometry)?;
        let (host, range) = self.contact.triangle(index, tri.points)?;
        (host == (usize::from(tri.source_face?) == self.face)).then_some((host, range))
    }

    fn wall(&self, geometry: &super::Geometry, tri: &Triangle) -> bool {
        matches!(self.interval(geometry, tri), Some((false, _)))
    }
}

impl super::Geometry {
    // An in-place paste can share its support with the faded source.
    // Compare the original planes, not rounded display depths.
    pub(super) fn same_support(&self, a: &Triangle, b: &Triangle) -> bool {
        let (Some([p, n]), Some([q, m])) = (self.pick_plane(a), self.pick_plane(b)) else {
            return false;
        };
        let delta = glam::DVec3::from(p) - glam::DVec3::from(q);
        let (n, m) = (glam::DVec3::from(n), glam::DVec3::from(m));
        n.cross(m).length() <= 1e-12 && delta.dot(n).abs() <= 1e-12 && delta.dot(m).abs() <= 1e-12
    }

    /// Ignore tessellation diagonals within the same face, never an entire
    /// object. Coincident faces on the same object can also be ambiguous.
    pub(super) fn covers(
        &self,
        ray: super::Ray,
        depth: f32,
        ignore: impl Fn(&Triangle) -> bool,
    ) -> bool {
        self.face_pick_index
            .get_or_init(|| super::face_pick::FacePickIndex::new(&self.triangles))
            .first_hit_by(
                &self.triangles,
                ray,
                |t, p| {
                    if ignore(t) {
                        None
                    } else {
                        ray.face_distance(t, p, 0.)
                    }
                },
                |_| false,
                |_, _| None,
            )
            .is_some_and(|(t, _)| t <= depth + 0.0001)
    }

    // An independent sketch on a solid can still be picked. If there are
    // two editable sheets at that depth, triangle order cannot choose one.
    pub(super) fn overlapping_profiles(&self, ray: super::Ray, depth: f32, owner: &str) -> bool {
        self.face_outlines.len() > 1
            && self.face_outlines.contains_key(owner)
            && self.covers(ray, depth, |t| {
                !t.native_face
                    || t.object
                        .as_deref()
                        .is_none_or(|id| id == owner || !self.face_outlines.contains_key(id))
            })
    }

    fn movement(&self, edge: &Edge) -> Option<(usize, &Motion, Binding)> {
        let index = usize::from(edge.source_edge?);
        let controls = self.edge_controls.get(edge.object.as_ref()?)?;
        let binding = *controls.by_edge.get(&index)?;
        Some((index, &controls.moves[binding.motion], binding))
    }

    /// With no preselection a loose edge wins over a guide. A guide wins
    /// over the face or group behind it. Use the press for drag gestures.
    pub(super) fn move_pick(&self, cursor: super::CursorProjection) -> Option<super::BoundaryPick> {
        use super::InferenceOptions;
        if self.editable_sources.is_empty() && self.guides.is_empty() {
            return None;
        }
        let hit = self.linked_hit(cursor, InferenceOptions::default());
        let loose_edge = hit.as_ref().is_some_and(|h| {
            h.edge.is_some()
                && h.object
                    .is_some_and(|id| self.editable_sources.contains_key(id))
        });
        if !loose_edge && let Some(guide) = self.guide_pick(cursor) {
            return Some(guide);
        }
        self.editable_pick(cursor, hit?, false)
    }

    pub(super) fn guide_pick(
        &self,
        cursor: super::CursorProjection,
    ) -> Option<super::BoundaryPick> {
        use super::{BoundaryPick, ConstructionPoint, LinkedGrip, Vec3};
        let pick = self.guide_at(cursor, None, false)?;
        let index = pick.guide.native_index?;
        let Some(id) = &pick.guide.id else {
            return Some(BoundaryPick::Blocked);
        };
        let anchor = ConstructionPoint {
            position: pick.point.to_array(),
            normal: Vec3::Z.to_array(),
        }
        .into();
        Some(BoundaryPick::Linked(
            id.clone(),
            LinkedGrip::guide(index, anchor),
        ))
    }

    /// Select editable geometry, without promoting a guide or an inferred
    /// workplane to a model hit. The hover marker uses the same winner.
    pub(super) fn linked_hit(
        &self,
        cursor: super::CursorProjection,
        options: super::InferenceOptions,
    ) -> Option<super::ConstructionHit<'_>> {
        use super::{ConstructionHit, ConstructionPoint, EdgePick, Inference, Vec3};
        let hits = self.edge_hits(cursor, EdgePick::Linked(options));
        let visible = |h: &&super::EdgeHit<'_>| self.visible_at(cursor, h.point, h.pixel);
        let Some(first) = hits.iter().find(visible) else {
            // A tracing edge wins. A face behind a picture group does not.
            if self.picture_owner(cursor.ray()).is_some() { return None; }
            return self.surface(cursor.ray());
        };
        // The normal inference order favors endpoints and midpoints.
        // An interior hit much closer to the pointer can belong to a
        // different edge in the same fan. Compare screen distances first.
        let hit = if first.endpoint || matches!(first.inference, Inference::Midpoint) {
            hits.iter().fold(first, |best, h| {
                if matches!(h.inference, Inference::Midpoint | Inference::Edge)
                    && h.distance + 1. < first.distance
                    && h.distance < best.distance
                    && visible(&h)
                {
                    h
                } else {
                    best
                }
            })
        } else {
            first
        };
        Some(ConstructionHit {
            source: super::rotation::PickRefs {
                edge: Some(hit.edge),
                face: None,
            },
            region: None,
            point: ConstructionPoint {
                position: hit.point.to_array(),
                normal: Vec3::Z.to_array(),
            },
            inference: Some(hit.inference),
            object: hit.edge.object.as_deref(),
            edge: Some(hit.edge.points),
        })
    }

    /// Resolve the original geometry once at the first click. A fallback
    /// workplane, a guide, or an occluded hit cannot start an object move.
    pub(super) fn linked_pick(
        &self,
        cursor: super::CursorProjection,
        selected: &[String],
        hit: super::ConstructionHit<'_>,
    ) -> Option<super::BoundaryPick> {
        self.pick_element(cursor, selected, hit, false)
    }

    pub(super) fn pick_element(
        &self,
        cursor: super::CursorProjection,
        selected: &[String],
        hit: super::ConstructionHit<'_>,
        selecting: bool,
    ) -> Option<super::BoundaryPick> {
        use super::{BoundaryPick, EdgePick, Inference, LinkedGrip, Vec3};
        use formo_api::{Element, ElementKind};
        let id = hit.object?;
        // A previous single pick highlights its owner but does not lock the
        // next Shift+M gesture to that mesh. Never reinterpret a multi-select.
        if selected.len() > 1 {
            return None;
        }
        let source = self.pick_sources.get(*self.editable_sources.get(id)?)?;
        let point = Vec3::from(hit.point.position);
        let anchor = self.resolve_pick(hit);
        let pixel = cursor.frame.screen(cursor.rect, point)?;
        let ray = cursor.frame.ray(cursor.rect, pixel);
        let depth = (point - ray.origin).dot(ray.direction);
        let (element, endpoint) = if let Some(e) = hit.source.edge {
            let end = match hit.inference? {
                Inference::Endpoint => {
                    if e.points[0] == e.points[1] {
                        return None;
                    }
                    Some(e.points.iter().position(|&v| v == hit.point.position)?)
                }
                Inference::Midpoint | Inference::Edge => None,
                _ => return None,
            };
            let index = usize::from(e.source_edge?);
            // The snapped midpoint can be several pixels from the pointer.
            // Check the actual 3D mark against every nearby original segment,
            // including segments whose surface does not own any triangle.
            let on_mark = super::CursorProjection {
                pointer: pixel,
                ..cursor
            };
            let p = glam::DVec3::from(anchor.position);
            for other in self.pick_edges(on_mark, EdgePick::Snap(None)) {
                if other.object.as_deref() == Some(id) && other.source_edge == e.source_edge {
                    continue;
                }
                let [a, b] = self.pick_edge(other);
                let d = b - a;
                let fraction = (p - a).dot(d) / d.length_squared();
                let nearest = a + d * fraction.clamp(0., 1.);
                if nearest.distance_squared(p) > 0.00005_f64.powi(2) {
                    continue;
                }
                if end.is_none() || other.object.as_deref() != Some(id) || (p != a && p != b) {
                    return None;
                }
            }
            (
                Element {
                    kind: ElementKind::Edge,
                    index,
                },
                end,
            )
        } else {
            if !matches!(hit.inference, Some(Inference::Face)) {
                return None;
            }
            let face = hit.source.face?;
            (
                Element {
                    kind: ElementKind::Face,
                    index: usize::from(face.source_face?),
                },
                None,
            )
        };
        let outline = if selecting {
            source.selection_outline(element, endpoint)?
        } else {
            source.linked_outline(element, endpoint)?
        };
        // A coincident exterior sheet cannot own an edge of the open
        // group. Resolve both endpoints in the original frame. A nearer
        // sheet, or an ambiguous edge within the scope, still blocks it.
        let segment = hit.source.edge.map(|edge| self.pick_edge(edge));
        if self.covers(ray, depth, |t| {
            // Healing a flat hole leaves loose lines on the restored face.
            // They can be picked, without granting a deformation through it.
            if selecting
                && t.outside
                && hit
                    .source
                    .face
                    .is_some_and(|face| self.same_support(face, t))
            {
                return true;
            }
            let loose = selecting && outline.faces.is_empty() && t.object.as_deref() == Some(id);
            if (t.outside || loose)
                && let Some(ends) = segment
                && let Some([origin, normal]) = self.pick_plane(t)
            {
                let n = glam::DVec3::from(normal);
                let origin = glam::DVec3::from(origin);
                if ends.iter().all(|p| (*p - origin).dot(n).abs() <= 1e-12) {
                    return true;
                }
            }
            t.object.as_deref() == Some(id)
                && t.source_face
                    .is_some_and(|f| outline.faces.binary_search(&usize::from(f)).is_ok())
        }) {
            return None;
        }
        let kind = match outline.element.kind {
            ElementKind::Vertex => "vertex",
            ElementKind::Edge => "edge",
            ElementKind::Face => "face",
        };
        Some(BoundaryPick::Linked(
            id.to_owned(),
            LinkedGrip {
                folds: outline.folds,
                elements: outline.elements,
                index: outline.element.index,
                connected: false,
                kind,
                anchor,
                segments: outline
                    .segments
                    .into_iter()
                    .map(|(points, moved)| {
                        (points.map(|v| Vec3::from_array(v.map(|x| x as f32))), moved)
                    })
                    .collect(),
            },
        ))
    }

    pub(super) fn boundary_pick(
        &self,
        cursor: super::CursorProjection,
        selected: &[String],
    ) -> Option<super::BoundaryPick> {
        use super::{BoundaryGrip, BoundaryPick, ConstructionPoint, EdgePick, Inference};
        if self.edge_controls.is_empty() || selected.len() > 1 {
            return None;
        }
        let in_scope = |e: &Edge| {
            selected
                .first()
                .is_none_or(|id| e.object.as_ref() == Some(id))
        };
        let blocked = |e: &Edge| {
            in_scope(e)
                && e.object
                    .as_ref()
                    .and_then(|id| self.edge_controls.get(id))
                    .is_some_and(|o| {
                        e.source_edge
                            .is_some_and(|edge| o.blocked_edges.contains(&usize::from(edge)))
                    })
        };
        let hits = self.edge_hits(cursor, EdgePick::Snap(None));
        let visible = |h: &&super::EdgeHit<'_>| self.visible_at(cursor, h.point, h.pixel);
        let first = hits.iter().find(visible)?;
        // A short divider can fit entirely within two endpoint snap radii.
        // Prefer a closer interior hit for M. At a shared corner there
        // is no unique line, so never fall through to a placement drag.
        let hit = if first.endpoint {
            let line = hits
                .iter()
                .filter(|h| {
                    matches!(h.inference, Inference::Edge) && h.distance + 1. < first.distance
                })
                .find(visible);
            if let Some(line) = line {
                line
            } else {
                let mut divider = None;
                for h in hits.iter().filter(|h| h.endpoint && h.point == first.point && in_scope(h.edge)) {
                    if blocked(h.edge) {
                        return Some(BoundaryPick::Blocked);
                    }
                    if let Some((_, motion, binding)) = self.movement(h.edge) {
                        let key = (h.edge.object.as_ref()?, binding.motion);
                        if !matches!(motion.kind, super::BoundaryKind::Divider)
                            || divider.replace(key).is_some_and(|prior| prior != key)
                        {
                            return Some(BoundaryPick::Blocked);
                        }
                    }
                }
                // A single exposed divider end can be an unambiguous vertex.
                // Keep opening controls and intersections of dividers blocked.
                let (owner, _) = divider?;
                if selected.is_empty()
                    && let Some(BoundaryPick::Linked(id, grip)) = self.move_pick(cursor)
                    && id == *owner && grip.kind == "vertex"
                    && grip.anchor.display().position == first.point.to_array()
                {
                    return Some(BoundaryPick::Linked(id, grip));
                }
                return Some(BoundaryPick::Blocked);
            }
        } else {
            first
        };
        let eligible = |e: &Edge| in_scope(e).then(|| self.movement(e)).flatten();
        if blocked(hit.edge) {
            return Some(BoundaryPick::Blocked);
        }
        let chosen = eligible(hit.edge);
        // A ray on a triangle boundary can miss both adjoining faces. Check
        // coincident original edges too, independent of their draw order.
        if hits.iter().any(|other| {
            (other.edge.object != hit.edge.object || other.edge.source_edge != hit.edge.source_edge)
                && other.point.distance_squared(hit.point) <= 0.00005_f32.powi(2)
                && (chosen.is_some() || eligible(other.edge).is_some() || blocked(other.edge))
        }) {
            return Some(BoundaryPick::Blocked);
        }
        let (edge, motion, binding) = chosen?;
        let id = hit.edge.object.as_ref()?;
        let ray = cursor.frame.ray(cursor.rect, hit.pixel);
        let depth = (hit.point - ray.origin).dot(ray.direction);
        if self.covers(ray, depth, |t| {
            t.object.as_ref() == Some(id)
                && t.source_face
                    .is_some_and(|f| binding.supports.contains(&usize::from(f)))
        }) {
            return Some(BoundaryPick::Blocked);
        }
        let outward = super::Vec3::from_array(motion.direction.map(|x| x as f32)).normalize();
        Some(BoundaryPick::Edge(
            id.clone(),
            BoundaryGrip {
                edge,
                base: None,
                line: motion.line,
                kind: motion.kind,
                direction: motion.direction,
                outward,
                anchor: ConstructionPoint {
                    position: hit.point.to_array(),
                    normal: outward.to_array(),
                },
            },
        ))
    }

    /// Resolve a source face on a visible edge independent of how the
    /// tessellator treats the intermediate point on a subdivided side.
    fn border_face(
        &self,
        object: Option<&str>,
        normal: super::Vec3,
        [a, b]: [super::Vec3; 2],
    ) -> PartitionTarget {
        use super::Vec3;
        let Some(across) = normal.cross(b - a).try_normalize() else {
            return PartitionTarget::Free;
        };
        // Keep collinear subdivisions even if triangulation skipped their
        // intermediate vertex. Both endpoints must lie on one triangle side.
        let low = a.min(b);
        let high = a.max(b);
        let mut result = PartitionTarget::Free;
        self.face_pick_index
            .get_or_init(|| super::face_pick::FacePickIndex::new(&self.triangles))
            .visit(
                &self.triangles,
                |bounds| bounds.min.cmple(low).all() && bounds.max.cmpge(high).all(),
                |tri| {
                    if !tri.native_face || result == PartitionTarget::Blocked {
                        return;
                    }
                    let [p, q, r] = tri.points.map(Vec3::from_array);
                    let n = (q - p).cross(r - p).normalize_or_zero();
                    if normal.dot(n).abs() < 0.99999 {
                        return;
                    }
                    for [u, v, w] in [[p, q, r], [q, r, p], [r, p, q]] {
                        if !u.min(v).cmple(low).all()
                            || !u.max(v).cmpge(high).all()
                            || (a - u).cross(v - u) != Vec3::ZERO
                            || (b - u).cross(v - u) != Vec3::ZERO
                        {
                            continue;
                        }
                        if object != tri.object.as_deref() || result != PartitionTarget::Free {
                            result = PartitionTarget::Blocked;
                            return;
                        }
                        // The lock is a requested work plane, never evidence
                        // that the hit belongs to it. Bind the original surface.
                        let Some([_, support]) = self.pick_plane(tri) else {
                            result = PartitionTarget::Blocked;
                            return;
                        };
                        let owner = tri.object.clone().zip(tri.source_face.map(usize::from));
                        result = PartitionTarget::Border {
                            owner,
                            support,
                            inward: across * (w - a).dot(across).signum(),
                        };
                        return;
                    }
                },
            );

        result
    }

    /// Pick the original boundary on the first click only. An ordinary
    /// corner is a construction reference. A straight split can start a
    /// division if both parts identify the same accessible face and side.
    fn border_target(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
    ) -> PartitionTarget {
        use super::{EdgePick, Inference, Vec3};
        let point = Vec3::from_array(hit.point.position);
        let normal = Vec3::from_array(hit.point.normal);
        let overlaps = |edge| near_segment(point, edge) <= 0.00005;
        let edges = self.pick_edges(cursor, EdgePick::Snap(None));
        let result = if matches!(hit.inference, Some(Inference::Endpoint)) {
            let mut parts = Vec::with_capacity(2);
            let mut crossing = false;
            for e in edges {
                let [a, b] = e.points.map(Vec3::from_array);
                let end = if a == point {
                    b
                } else if b == point {
                    a
                } else {
                    crossing |= overlaps([a, b]);
                    continue;
                };
                let Some(dir) = (end - point).try_normalize() else {
                    continue;
                };
                // The original endpoint pick can belong to any coincident
                // object. Check ownership even on out-of-plane branches.
                crossing |= e.object.as_deref() != hit.object;
                // Other faces of this object can share the vertex out of this plane.
                if normal.dot(dir).abs() > 0.00001 {
                    continue;
                }
                parts.push((dir, end));
            }
            let [(u, p), (v, q)] = parts.as_slice() else {
                // Keep split corners usable as drawing references. At a
                // junction, a straight axis-aligned run has no unique side.
                if parts.len() > 2
                    && [Vec3::X, Vec3::Y, Vec3::Z].into_iter().any(|axis| {
                        parts.iter().any(|(d, _)| d.dot(axis) > 0.99999)
                            && parts.iter().any(|(d, _)| d.dot(axis) < -0.99999)
                    })
                {
                    return PartitionTarget::Blocked;
                }
                return PartitionTarget::Free;
            };
            if u.dot(*v) > -0.99999 {
                return PartitionTarget::Free;
            }
            if crossing {
                return PartitionTarget::Blocked;
            }
            let a = self.border_face(hit.object, normal, [point, *p]);
            if self.border_face(hit.object, normal, [point, *q]) != a {
                return PartitionTarget::Blocked;
            }
            a
        } else {
            let Some([a, b]) = hit.edge.map(|e| e.map(Vec3::from_array)) else {
                return PartitionTarget::Free;
            };
            // Include locked and loose coincident edges, independent of order.
            let mut owners = edges.filter(|e| {
                let [u, v] = e.points.map(Vec3::from_array);
                [u, v] == [a, b] || [u, v] == [b, a] || overlaps([u, v])
            });
            if owners.nth(1).is_some() {
                return PartitionTarget::Blocked;
            }
            self.border_face(hit.object, normal, [a, b])
        };
        if let PartitionTarget::Border {
            owner: Some((id, face)),
            ..
        } = &result
        {
            let Some(pixel) = cursor.frame.screen(cursor.rect, point) else {
                return PartitionTarget::Blocked;
            };
            let ray = cursor.frame.ray(cursor.rect, pixel);
            let depth = (point - ray.origin).dot(ray.direction);
            // Ignore the selected face and incident triangles sharing the
            // actual point. A nearer sheet of the same mesh is still opaque.
            if self.covers(ray, depth, |t| {
                if t.object.as_ref() != Some(id) {
                    return false;
                }
                if t.source_face.map(usize::from) == Some(*face) {
                    return true;
                }
                touches(point, t)
            }) {
                return PartitionTarget::Blocked;
            }
        }
        result
    }

    /// Test original rings, including holes, not tessellation diagonals.
    /// A near miss on a seam could otherwise select the surrounding sheet.
    pub(super) fn pull_interior(&self, id: &str, face: u16, point: [f32; 3]) -> bool {
        let Some(loops) = self.face_boundaries(id, Some(face)) else {
            return false;
        };
        let point = super::Vec3::from_array(point);
        loops.iter().all(|ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .all(|(&a, &b)| near_segment(point, [a, b]) > 0.0001)
        })
    }

    pub(super) fn rectangle_target(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
    ) -> PartitionTarget {
        use super::{Inference, Vec3};
        if matches!(
            hit.inference,
            Some(Inference::Endpoint | Inference::Edge | Inference::Midpoint)
        ) {
            return self.border_target(cursor, hit);
        }
        let surface_pick = matches!(hit.inference, Some(Inference::Face | Inference::FaceCenter));
        let miss = if surface_pick {
            PartitionTarget::Blocked
        } else {
            PartitionTarget::Free
        };
        self.face_target(
            cursor,
            Vec3::from_array(hit.point.position),
            hit.object,
            miss,
        )
    }

    pub(super) fn circle_target(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
    ) -> PartitionTarget {
        // An origin, guide or other inferred center can still coincide
        // with a real support. Resolve it at the snap, not the raw mouse.
        let miss = if matches!(hit.inference, Some(super::Inference::Face | super::Inference::FaceCenter)) {
            PartitionTarget::Blocked
        } else {
            PartitionTarget::Free
        };
        let target = self.face_target(cursor, hit.point.position.into(), hit.object, miss);
        if let PartitionTarget::Face { id, face, .. } = &target
            && !self.editable_inset_face(id, *face)
        {
            return PartitionTarget::Blocked;
        }
        target
    }

    pub(super) fn rotated_rectangle_target(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
    ) -> PartitionTarget {
        use super::Inference;
        // A construction reference can project onto an unrelated face.
        // Only an actual surface pick can start an interior partition.
        match hit.inference {
            Some(Inference::Face | Inference::FaceCenter) => {}
            Some(Inference::Endpoint | Inference::Edge | Inference::Midpoint)
                if hit.source.edge.is_some() => return self.rectangle_target(cursor, hit),
            _ => return PartitionTarget::Free,
        }
        let target = self.rectangle_target(cursor, hit);
        if let PartitionTarget::Face { id, face, .. } = &target
            && (!self.editable_inset_face(id, *face)
                || !hit.source.face.is_some_and(|t| {
                    t.native_face && t.object.as_ref() == Some(id)
                        && t.source_face.map(usize::from) == Some(*face)
                }))
        {
            return PartitionTarget::Blocked;
        }
        target
    }

    fn editable_inset_face(&self, id: &str, face: usize) -> bool {
        self.editable_sources.get(id)
            .and_then(|&slot| self.pick_sources.get(slot))
            .is_some_and(|source| {
                !source.face_attributes(face).is_some_and(|a| a.hidden || a.protected)
            })
    }

    /// Start only on an actual interior pick. An ambiguous or hidden edge
    /// must not fall through to drawing a loop. Subsequent points may be
    /// projected onto the initial plane, but we still verify the owner,
    /// visibility and original face at the inferred position on each click.
    pub(super) fn stroke_target(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
        first: bool,
    ) -> PartitionTarget {
        use super::{Inference, Vec3};
        if first && matches!(hit.inference, Some(Inference::Endpoint | Inference::Midpoint | Inference::Edge))
            && let Some(edge) = hit.source.edge
            && !edge.outside && !edge.decorative
            && let Some((source, _)) = edge.pick_key.source(self)
            && source.is_wire()
            && hit.object.and_then(|id| self.editable_sources.get(id))
                .and_then(|&i| self.pick_sources.get(i))
                .is_some_and(|editable| std::ptr::eq(source, editable))
        {
            return PartitionTarget::Free;
        }
        if first
            && (!matches!(hit.inference, Some(Inference::Face | Inference::FaceCenter))
                || hit.object.is_none())
        {
            return PartitionTarget::Blocked;
        }
        self.face_target(
            cursor,
            Vec3::from_array(hit.point.position),
            hit.object,
            PartitionTarget::Blocked,
        )
    }

    fn face_target(
        &self,
        cursor: super::CursorProjection,
        point: super::Vec3,
        owner: Option<&str>,
        miss: PartitionTarget,
    ) -> PartitionTarget {
        use super::CursorProjection;
        let Some(pointer) = cursor.frame.screen(cursor.rect, point) else {
            return PartitionTarget::Blocked;
        };
        let ray = CursorProjection { pointer, ..cursor }.ray();
        let Some((depth, tri)) = self.first_hit(ray) else {
            return miss;
        };
        let delta = depth - (point - ray.origin).dot(ray.direction);
        if delta.abs() >= 0.00005 {
            return if delta < 0.0 {
                PartitionTarget::Blocked
            } else {
                miss
            };
        }
        let (Some(id), Some(face)) = (&tri.object, tri.source_face) else {
            return PartitionTarget::Blocked;
        };
        if owner.is_some_and(|x| x != id)
            || self.covers(ray, depth, |t| {
                t.object.as_ref() == Some(id) && t.source_face == Some(face)
            })
        {
            return PartitionTarget::Blocked;
        }
        let Some([_, support]) = self.pick_plane(tri) else {
            return PartitionTarget::Blocked;
        };
        PartitionTarget::Face {
            id: id.clone(),
            face: usize::from(face),
            support,
        }
    }

    /// Only run at the final click. The local face index screens visible
    /// candidates. Coverage of the same face can span many render triangles.
    /// Check all interior and seam contacts in the same camera frame.
    pub(super) fn stroke_faces(
        &self,
        cursor: super::CursorProjection,
        id: &str,
        start: super::Vec3,
        end: super::Vec3,
    ) -> Option<Vec<usize>> {
        self.stroke_on_support(cursor, id, start, end, None)
    }

    pub(super) fn stroke_on_support(
        &self,
        cursor: super::CursorProjection,
        id: &str,
        start: super::Vec3,
        end: super::Vec3,
        original_faces: Option<&[usize]>,
    ) -> Option<Vec<usize>> {
        self.stroke_path(cursor, id, [start, end], original_faces, None, None)
    }

    fn stroke_path(
        &self,
        cursor: super::CursorProjection,
        id: &str,
        [start, end]: [super::Vec3; 2],
        original_faces: Option<&[usize]>,
        inset: Option<usize>,
        rim: Option<&RotatedRim>,
    ) -> Option<Vec<usize>> {
        use super::Vec3;
        let distance = f64::from(start.distance(end));
        if !distance.is_finite() || distance <= 0.0001 {
            return None;
        }
        let tol = 0.00005 / distance;
        let pad = Vec3::splat(0.00005);
        let low = start.min(end) - pad;
        let high = start.max(end) + pad;
        let line = [start.to_array(), end.to_array()];
        let frame = cursor.frame;
        frame.screen(cursor.rect, start)?;
        frame.screen(cursor.rect, end)?;
        let sight = formo_core::model::display::StrokeSight::new(
            line,
            frame.eye_position.to_array(),
            frame.eye.to_array(),
            frame.near,
            frame.perspective,
        )?;
        let index = self
            .face_pick_index
            .get_or_init(|| super::face_pick::FacePickIndex::new(&self.triangles));
        // A resampled fillet can extend past the current faceted rim.
        // The transaction rechecks containment on the original face.
        let path = if let Some(faces) = original_faces {
            faces.to_vec()
        } else {
            let mut spans = HashMap::new();
            let mut coverage = Vec::new();
            let mut contacts = Vec::new();
            index.visit(
                &self.triangles,
                |b| b.min.cmple(high).all() && b.max.cmpge(low).all(),
                |t| {
                    if !t.native_face || t.object.as_deref() != Some(id) || spans.len() > 64 {
                        return;
                    }
                    let Some(face) = t.source_face.map(usize::from) else {
                        return;
                    };
                    let interval = match rim.and_then(|r| r.interval(self, t)) {
                        Some((false, range)) => {
                            contacts.push(range);
                            return;
                        }
                        Some((true, range)) => Some(range),
                        None => sight.interval(t.points),
                    };
                    if let Some([a, b]) = interval {
                        if inset == Some(face) {
                            coverage.push([a, b]);
                        }
                        let row = spans.entry(face).or_insert([a, b]);
                        row[0] = row[0].min(a);
                        row[1] = row[1].max(b);
                    }
                },
            );
            if spans.len() > 64 {
                return None;
            }
            let mut rows = spans
                .into_iter()
                .filter(|(_, [a, b])| b - a > tol)
                .collect::<Vec<_>>();
            rows.sort_unstable_by(|a, b| a.1[0].total_cmp(&b.1[0]));
            let mut path = Vec::with_capacity(rows.len());
            let mut covered = 0.;
            for (face, [a, b]) in rows {
                if (a - covered).abs() > tol {
                    return None;
                }
                path.push(face);
                covered = b;
            }
            if covered < 1. - tol {
                return None;
            }
            if let Some(face) = inset {
                if path != [face] {
                    return None;
                }
                // One side wall can have several consecutive triangles,
                // but two different folds on the same interval are ambiguous.
                contacts.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
                if contacts.windows(2).any(|w| w[0][1] > w[1][0]) {
                    return None;
                }
                // A single face may resume on the far side of a hole.
                // Its min/max span alone does not prove continuous coverage.
                coverage.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
                let mut reach = 0_f64;
                for [a, b] in coverage {
                    if a > reach + tol {
                        return None;
                    }
                    reach = reach.max(b);
                }
                // Reference pictures have no model triangles. Use the same
                // finite ray fan and the actual quad for this camera.
                for image in &self.reference_images {
                    if let Some([a, b, c, d]) = image.displayed(frame, image.corners)
                        && (sight.blocked([a, b, c], false) || sight.blocked([a, c, d], false))
                    {
                        return None;
                    }
                }
            }
            path
        };

        // Test the whole finite fan of viewing rays. A narrow cover can
        // hide a seam or part of one face while leaving every midpoint clear.
        let near = if frame.perspective {
            [frame.eye_position; 2]
        } else {
            [start, end]
                .map(|p| p + frame.eye * ((frame.eye_position - p).dot(frame.eye) - frame.near))
        };
        let low = low.min(near[0].min(near[1]) - pad);
        let high = high.max(near[0].max(near[1]) + pad);
        let mut blocked = false;
        index.visit(
            &self.triangles,
            |b| b.min.cmple(high).all() && b.max.cmpge(low).all(),
            |t| {
                if blocked {
                    return;
                }
                let same = t.object.as_deref() == Some(id);
                if same
                    && t.native_face
                    && t.source_face.is_some_and(|f| {
                        (path.contains(&usize::from(f))
                            && rim.is_none_or(|r| t.pick_key.source_slot() == Some(r.slot)))
                            || rim.is_some_and(|r| r.wall(self, t))
                    })
                {
                    return;
                }
                blocked = sight.blocked(t.points, same);
            },
        );
        (!blocked).then_some(path)
    }

    /// A constrained position is not an object hit. Verify ownership and
    /// visibility at the snapped pixel before the model resolves an edge.
    pub(super) fn cut_feature(
        &self,
        cursor: super::CursorProjection,
        hit: super::ConstructionHit<'_>,
        selection: &[String],
        locked: bool,
        from: Option<[f32; 3]>,
    ) -> Option<CutPick> {
        use super::Inference;
        use formo_api::SnapFeature;
        let [id] = selection else { return None };
        if hit.object != Some(id.as_str()) && !(locked && hit.object.is_none()) {
            return None;
        }
        let feature = match hit.inference? {
            Inference::Endpoint => SnapFeature::Vertex,
            Inference::Midpoint => SnapFeature::Midpoint,
            Inference::Edge => SnapFeature::Edge,
            Inference::Intersection if locked => SnapFeature::Edge,
            _ => return None,
        };

        self.cut_boundary_pick(cursor, id, hit.point.position, Some(feature), from)
    }

    fn cut_boundary_pick(
        &self,
        cursor: super::CursorProjection,
        id: &String,
        position: [f32; 3],
        kind: Option<formo_api::SnapFeature>,
        from: Option<[f32; 3]>,
    ) -> Option<CutPick> {
        use super::{CursorProjection, EdgePick, Vec3, loop_segments};
        use formo_api::SnapFeature;
        let outer = self.face_outlines.get(id).and_then(|rings| rings.first());
        let point = Vec3::from_array(position);
        let pointer = cursor
            .frame
            .screen(cursor.rect, point)
            // The pointer already passed the viewport's hit test. Only
            // measured endpoints require a separate on-screen check.
            .filter(|p| kind.is_some() || cursor.rect.contains(*p))?;
        let cursor = CursorProjection { pointer, ..cursor };
        let ray = cursor.ray();
        let depth = (point - ray.origin).dot(ray.direction);
        let mut inferred = kind;
        // Only actual displayed edges can supply a pick. An incident
        // edge at a vertex may belong to a different face of this object.
        let mut nearby = None;
        let mut found = false;
        for edge in self.pick_edges(cursor, EdgePick::Snap(None)) {
            let [a, b] = edge.points.map(Vec3::from_array);
            let distance = near_segment(point, [a, b]);
            if distance > 0.0001 {
                continue;
            }
            let ordinal = edge.source_edge?;
            // A measured endpoint must independently meet the displayed edge.
            let feature = *inferred.get_or_insert_with(|| {
                if point == a || point == b {
                    SnapFeature::Vertex
                } else {
                    SnapFeature::Edge
                }
            });
            if edge.object.as_deref() != Some(id.as_str()) {
                return None;
            }
            if feature == SnapFeature::Vertex {
                if point != a && point != b {
                    return None;
                }
            } else if nearby.replace(ordinal).is_some_and(|e| e != ordinal) {
                return None;
            }
            if distance < if kind.is_some() { 0.00005 } else { 0.000001 }
                && outer.is_none_or(|ring| loop_segments(ring).any(|e| e == [a, b] || e == [b, a]))
            {
                found = true;
            }
        }
        if !found {
            return None;
        }
        let incident = |t: &Triangle| {
            t.native_face
                && t.object.as_ref() == Some(id)
                && t.source_face.is_some()
                && touches(point, t)
        };
        if self.covers(ray, depth, incident) {
            return None;
        }
        let mut visible = std::collections::BTreeSet::new();
        let radius = Vec3::splat(0.00005);
        self.face_pick_index
            .get_or_init(|| super::face_pick::FacePickIndex::new(&self.triangles))
            .visit(
                &self.triangles,
                |b| b.min.cmple(point + radius).all() && b.max.cmpge(point - radius).all(),
                |t| {
                    if !incident(t) {
                        return;
                    }
                    let [a, b, c] = t.points.map(Vec3::from_array);
                    let normal = (b - a).cross(c - a).normalize_or_zero();
                    if normal.dot(ray.direction).abs() > 0.00001 {
                        visible.insert(usize::from(t.source_face.unwrap()));
                    }
                },
            );
        let path = if let Some(start) = from {
            let faces = self.stroke_faces(cursor, id, Vec3::from_array(start), point)?;
            visible.retain(|f| Some(f) == faces.last());
            faces
        } else {
            Vec::new()
        };
        (!visible.is_empty()).then_some(CutPick {
            owner: id.clone(),
            kind: inferred?,
            visible,
            path,
        })
    }
}

// Share the original pick index only while the latest line is revisable.
// The newly created seam and its endpoints must never become snap candidates.
#[derive(Clone)]
pub(crate) struct DivisionSource {
    geometry: std::sync::Arc<super::Geometry>,
    owner: String,
    kind: formo_api::SnapFeature,
}

impl super::Viewport {
    pub(crate) fn has_radial_center(&self, center: [f64; 3]) -> bool {
        self.geometry.circle_centers.contains(&center.map(|v| v as f32))
    }

    /// Use the kernel's actual vertices, including the radial phase chosen
    /// for a typed radius. A visible center cannot authorize an obscured arc.
    pub(crate) fn visible_circle_inset(
        &self,
        id: &str,
        face: usize,
        center: [f64; 3],
        placement: &formo_api::Placement,
        points: &[[f64; 3]],
    ) -> bool {
        use super::{CursorProjection, Vec3};
        let g = &self.geometry;
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() || !self.shows_model()
            || !g.editable_inset_face(id, face) || !(12..=256).contains(&points.len())
        {
            return false;
        }
        let Some(source) = g.editable_sources.get(id).and_then(|&i| g.pick_sources.get(i)) else {
            return false;
        };
        if source.face_edges(&[face], true).is_none_or(|edges| {
            edges.is_empty() || edges.into_iter().any(|i| {
                source.visible_edge_softness(i).is_none()
                    || source.edge_attributes(i).is_some_and(|a| a.protected)
            })
        }) {
            return false;
        }
        let frame = self.camera.frame(rect, g.bounds);
        let cursor = CursorProjection { frame, rect, pointer: rect.center() };
        let visible = |world: [f64; 3]| {
            let p = Vec3::from_array(world.map(|v| v as f32));
            if !p.is_finite() || p.as_dvec3().distance(world.into()) >= 0.00005 {
                return None;
            }
            let pointer = frame.screen(rect, p).filter(|q| rect.contains(*q))?;
            let ray = frame.ray(rect, pointer);
            let depth = (p - ray.origin).dot(ray.direction);
            (g.front_image(ray, Some(depth), false).is_none()
                && matches!(g.face_target(cursor, p, Some(id), PartitionTarget::Blocked),
                    PartitionTarget::Face { face: actual, .. } if actual == face))
                .then_some(p)
        };
        if visible(center).is_none() {
            return false;
        }
        let Some(ring) = points.iter().map(|&p| visible(placement.transform_point(p)))
            .collect::<Option<Vec<_>>>() else {
            return false;
        };
        super::loop_segments(&ring).all(|edge| {
            g.stroke_path(cursor, id, edge, None, Some(face), None).is_some()
        })
    }

    /// Check the picked occurrence again after navigation. Do not scan the
    /// definition's edges per pointer frame. The kernel checks the actual
    /// stored inset, including its contacts and any attached references.
    pub(crate) fn offset_target_visible(
        &self,
        id: &str,
        reference: super::OffsetReference,
        distance: Option<f64>,
    ) -> bool {
        use super::{CursorProjection, Vec3};
        let g = &self.geometry;
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() || !self.shows_model() {
            return false;
        }
        let frame = self.camera.frame(rect, g.bounds);
        let Some(pointer) = frame.screen(rect, reference.hit.into()).filter(|p| rect.contains(*p))
        else {
            return false;
        };
        let cursor = CursorProjection { frame, rect, pointer };
        if !g.offset_reference(cursor).is_some_and(|(owner, pick)|
            owner == id && pick.panel == reference.panel)
        {
            return false;
        }
        let Some(face) = reference.panel.map(usize::from) else {
            return true;
        };
        let Some(source) = g.editable_sources.get(id).and_then(|&i| g.pick_sources.get(i)) else {
            return false;
        };
        let Some(loops) = g.offset_loops(id, reference.panel) else {
            return false;
        };
        let [outer] = loops.as_ref() else { return false };
        if !(3..=256).contains(&outer.len())
            || source.face_edges(&[face], true).is_none_or(|edges| {
                edges.len() != outer.len() || edges.into_iter().any(|i| {
                    source.visible_edge_softness(i).is_none()
                        || source.edge_attributes(i).is_some_and(|a| a.protected)
                })
            })
        {
            return false;
        }
        // A convex preview gives the exact miter construction at display
        // precision. Screen the entire projected loop, not just its corners.
        let Some(ring) = super::convex_offset(
            outer, Vec3::from_array(reference.normal), distance.unwrap_or(0.) as f32,
        ) else {
            return false;
        };
        distance.is_none() || super::loop_segments(&ring).all(|edge| {
            frame.screen(rect, edge[0]).is_some_and(|p| rect.contains(p))
                && g.stroke_path(cursor, id, edge, None, Some(face), None).is_some()
        })
    }

    /// Right-click can restore either a hidden line or a smooth seam.
    pub(crate) fn hidden_edge_target(&self, pos: super::Pos2) -> Option<(String, usize)> {
        use super::{CursorProjection, EdgePick};
        let rect = self.last_rect;
        let g = &self.geometry;
        if !self.shows_model()
            || !self.modeling_aids().show_hidden_geometry
            || g.restore_edges.is_empty()
            || !rect.is_positive()
            || !rect.contains(pos)
        {
            return None;
        }
        let cursor = CursorProjection {
            frame: self.camera.frame(rect, g.bounds),
            rect,
            pointer: pos,
        };
        let edge = g.visible_local_edge(cursor, EdgePick::Restore)?;
        let owner = edge.object.as_ref()?;
        let slot = *g.editable_sources.get(owner)?;
        let source = g.pick_sources.get(slot)?;
        let index = usize::from(edge.source_edge?);
        source.edge(index)?;
        if source.visible_edge_softness(index) == Some(false)
            || source.edge_attributes(index).is_some_and(|a| a.protected)
        {
            return None;
        }
        // The eraser considers only restorable edges. Here the actual drawn
        // stroke must also win against ordinary lines and closed occurrences.
        let mut hits = g
            .edge_hits(cursor, EdgePick::Displayed)
            .into_iter()
            .filter(|h| g.visible_at(cursor, h.point, h.pixel));
        let hit = hits.next()?;
        let (drawn, row) = hit.edge.pick_key.source(g)?;
        if !hit.edge.decorative
            || !std::ptr::eq(source, drawn)
            || row != index
            // A subpixel tie must not be resolved by display order.
            || hits
                .next()
                .is_some_and(|h| h.distance <= hit.distance + 0.1)
        {
            return None;
        }
        let ray = cursor.frame.ray(rect, hit.pixel);
        let depth = (hit.point - ray.origin).dot(ray.direction);
        if g.front_image(ray, Some(depth), false).is_some()
            || g.covers(ray, depth, |t| {
                t.native_face && t.pick_key.source_slot() == Some(slot)
            })
        {
            return None;
        }
        Some((owner.clone(), index))
    }

    /// Only complete seams in the current editable occurrence qualify.
    /// Restore picks also include explicitly hidden edges, which must never
    /// be revealed by drawing. Check the actual visible model edges again.
    pub(crate) fn traced_soft_edges(&self, ends: [[f32; 3]; 2]) -> Option<(String, Vec<usize>)> {
        use super::{CursorProjection, EdgePick, Vec3};
        if !self.modeling_aids().show_hidden_geometry || self.geometry.restore_edges.is_empty() {
            return None;
        }
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let [a, b] = ends.map(Vec3::from_array);
        let pointer = frame.screen(rect, a)?;
        if !rect.contains(pointer) || !rect.contains(frame.screen(rect, b)?) {
            return None;
        }
        let cursor = CursorProjection {
            frame,
            rect,
            pointer,
        };
        let g = &self.geometry;
        let owners = g
            .pick_edges(cursor, EdgePick::Snap(None))
            .chain(g.pick_edges(cursor, EdgePick::Restore))
            .filter(|edge| edge.points.contains(&ends[0]) && edge.caps.is_none())
            .filter_map(|edge| edge.object.as_deref())
            .collect::<std::collections::BTreeSet<_>>();
        let mut found = None;
        for id in owners {
            let Some(source) = self.copy_source(id) else {
                continue;
            };
            let Some(chain) = source.straight_edge_chain(ends) else {
                continue;
            };
            let soft: Vec<_> = chain
                .iter()
                .copied()
                .filter(|&i| source.visible_edge_softness(i) == Some(true))
                .collect();
            if soft.is_empty() {
                continue;
            }
            if found.is_some() {
                return None;
            }
            let mut needed: std::collections::HashSet<_> = chain.iter().copied().collect();
            for edge in &g.line_segments {
                if !edge.outside
                    && !edge.decorative
                    && edge.caps.is_none()
                    && edge.object.as_deref() == Some(id)
                    && let Some(index) = edge.source_edge
                {
                    needed.remove(&usize::from(index));
                }
            }
            if !needed.is_empty() {
                return None;
            }
            let faces = source.faces_at_edges(&chain, true);
            g.stroke_on_support(cursor, id, a, b, Some(&faces))?;
            found = Some((id.to_owned(), soft));
        }
        found
    }

    pub(crate) fn division_source(&self, pick: &CutPick) -> DivisionSource {
        DivisionSource {
            geometry: self.geometry.clone(),
            owner: pick.owner.clone(),
            kind: pick.kind,
        }
    }

    pub(crate) fn revised_division(
        &self,
        source: &DivisionSource,
        start: [f32; 3],
        end: [f64; 3],
    ) -> Option<formo_core::model::ProfileValue> {
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let pointer = frame.screen(rect, super::Vec3::from_array(start))?;
        if !rect.contains(pointer) {
            return None;
        }
        let cursor = super::CursorProjection {
            frame,
            rect,
            pointer,
        };
        let first = source.geometry.cut_boundary_pick(
            cursor,
            &source.owner,
            start,
            Some(source.kind),
            None,
        )?;
        let last = source.geometry.cut_boundary_pick(
            cursor,
            &source.owner,
            end.map(|v| v as f32),
            None,
            Some(start),
        )?;
        if !first.visible.contains(last.path.first()?) {
            return None;
        }
        Some(formo_core::model::ProfileValue::Division {
            faces: last.path,
            ends: [(start.map(f64::from), source.kind), (end, last.kind)],
        })
    }

    pub(crate) fn measured_boundary(
        &self,
        id: &String,
        start: Option<[f32; 3]>,
        end: [f32; 3],
    ) -> Option<CutPick> {
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        self.geometry.cut_boundary_pick(
            super::CursorProjection {
                frame,
                rect,
                pointer: rect.center(),
            },
            id,
            end,
            None,
            start,
        )
    }

    /// Recheck the complete perimeter in the active pane. The document
    /// still verifies clearance on the original rings at file precision.
    pub(crate) fn visible_rotated_inset(
        &self,
        id: &str,
        face: usize,
        corners: [[f64; 3]; 4],
    ) -> bool {
        self.visible_rotated_perimeter(id, face, corners, None)
    }

    /// `side` is the outer-ring run already identified on the original mesh.
    /// A ray on that line can miss the surface or hit both incident faces.
    pub(crate) fn visible_rotated_border(
        &self,
        id: &str,
        face: usize,
        corners: [[f64; 3]; 4],
        side: usize,
    ) -> bool {
        side < 4 && self.visible_rotated_perimeter(id, face, corners, Some(side))
    }

    fn visible_rotated_perimeter(
        &self,
        id: &str,
        face: usize,
        corners: [[f64; 3]; 4],
        border: Option<usize>,
    ) -> bool {
        use super::{CursorProjection, Vec3};
        let rect = self.last_rect;
        let geometry = &self.geometry;
        if !rect.is_positive() || !rect.is_finite() || !geometry.editable_inset_face(id, face) {
            return false;
        }
        let frame = self.camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection { frame, rect, pointer: rect.center() };
        let shown = corners.map(|p| Vec3::from_array(p.map(|x| x as f32)));
        let rim = if let Some(i) = border {
            let Some(&slot) = geometry.editable_sources.get(id) else {
                return false;
            };
            let mut ordered = corners;
            ordered.rotate_left(i);
            let Some(contact) = geometry.pick_sources.get(slot)
                .and_then(|source| source.border_contact(face, ordered))
            else {
                return false;
            };
            Some(RotatedRim { slot, face, contact })
        } else {
            None
        };
        for (i, (p, world)) in shown.into_iter().zip(corners).enumerate() {
            if !p.is_finite() || p.as_dvec3().distance(world.into()) >= 0.00005 {
                return false;
            }
            let Some(pointer) = frame.screen(rect, p).filter(|q| rect.contains(*q)) else {
                return false;
            };
            let ray = frame.ray(rect, pointer);
            let depth = (p - ray.origin).dot(ray.direction);
            if geometry.front_image(ray, Some(depth), false).is_some() {
                return false;
            }
            if let Some(rim) = rim.as_ref().filter(|_| border == Some(i) || border == Some((i + 3) % 4)) {
                let mut found = false;
                let at = CursorProjection { pointer, ..cursor };
                for edge in geometry.pick_edges(at, super::EdgePick::Snap(None)) {
                    if near_segment(p, edge.points.map(Vec3::from_array)) < 0.00005 {
                        if edge.object.as_deref() != Some(id) || edge.source_edge.is_none() {
                            return false;
                        }
                        found = true;
                    }
                }
                if !found || geometry.covers(ray, depth, |t| {
                    t.native_face && t.object.as_deref() == Some(id)
                        && t.pick_key.source_slot() == Some(rim.slot)
                        && t.source_face.is_some_and(|f| {
                            usize::from(f) == face || (touches(p, t) && rim.wall(geometry, t))
                        })
                }) {
                    return false;
                }
            } else if !matches!(
                geometry.face_target(cursor, p, Some(id), PartitionTarget::Blocked),
                PartitionTarget::Face { face: actual, .. } if actual == face
            ) {
                return false;
            }
        }
        (0..4).all(|i| {
            geometry.stroke_path(
                cursor, id, [shown[i], shown[(i + 1) % 4]], None, Some(face),
                rim.as_ref().filter(|_| border == Some(i)),
            ).is_some()
        })
    }

    // Confirm a typed endpoint in the same active view as a pointer pick.
    // A measured length does not authorize a hidden or off-sheet target.
    pub(crate) fn visible_stroke_point(&self, id: &str, face: usize, point: [f32; 3]) -> bool {
        use super::{CursorProjection, Vec3};
        let rect = self.last_rect;
        if !rect.is_positive() || !rect.is_finite() {
            return false;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let p = Vec3::from_array(point);
        let Some(pointer) = frame.screen(rect, p).filter(|q| rect.contains(*q)) else {
            return false;
        };
        matches!(self.geometry.face_target(
            CursorProjection{frame,rect,pointer},p,Some(id),PartitionTarget::Blocked),
            PartitionTarget::Face{face:actual,..} if actual==face)
    }
}

impl RenderScene {
    pub(crate) fn bind_dimensions(
        &mut self,
        doc: &formo_core::model::Document,
        drawing: &Drawing<'_>,
        length: &LengthFormat,
        snapshot: &mut crate::app::annotations::AnnotationSnapshot,
    ) {
        let format = std::sync::Arc::new(length.clone());
        self.dimension_format = Some(format.clone());
        for row in &mut self.dimensions {
            let Some(index) = row.index() else { continue };
            let dim = &drawing.dimensions[index];
            let Some(targets) = doc.dimension_targets(index) else {
                continue;
            };
            row.source = Some(Box::new(super::leaders::DimensionSource {
                original: [dim.anchors[0], dim.anchors[1], dim.offset],
                axis: dim.axis.clone(),
                targets: targets.map(|end| end.map(|(id, vertex)| (id.to_owned(), vertex))),
                format: format.clone(),
                text: dim.text.clone(),
            }));
            snapshot.push_dimension(
                &row.id,
                &row.label,
                length.format(dim.layout().1),
                dim.text.as_deref().unwrap_or_default(),
                dim.layer.clone(),
                row.editable,
            );
        }
    }

    pub(crate) fn push_leader(
        &mut self,
        index: usize,
        row: &formo_core::model::leaders::Leader,
        editable: bool,
    ) {
        self.text_labels.push(super::LeaderText {
            id: format!("label:{index}"),
            editable,
            anchor: row.anchor.map(|v| v as f32),
            position: row.position().map(|v| v as f32),
            text: row.text.clone(),
        });
    }

    pub(crate) fn show_sections(
        &mut self,
        rows: &[formo_core::model::cuts::Section],
        annotations: &crate::app::annotations::AnnotationSnapshot,
    ) {
        use formo_core::model::cuts::Shape;
        for row in rows.iter().filter(|s| s.frame) {
            match &row.shape {
                Shape::Plane { plane, symbol } => {
                    let Some((active, editable)) = annotations.visible_plane(row.id) else { continue };
                    self.section_frames.push(super::SectionFrame {
                        uid: row.id,
                        point: plane.origin.map(|v| v as f32),
                        normal: plane.normal.map(|v| v as f32),
                        symbol: symbol.clone(),
                        active,
                        editable,
                    });
                }
                // An inactive box is only painted and picked by its explicit editing tool.
                Shape::Box { .. } if !row.active || !self.modeling_aids.show_section_cuts => {}
                Shape::Box { lo, hi } => self.section_boxes.push(super::SectionBoxFrame {
                    uid: row.id,
                    lo: lo.map(|v| v as f32),
                    hi: hi.map(|v| v as f32),
                }),
            }
        }
    }

    pub(crate) fn from_native(
        drawing: &Drawing<'_>,
        length: &LengthFormat,
        focus: &crate::native::scope::Focus,
        prefs: crate::app::GroupPreferences,
    ) -> Self {
        let colors: HashMap<_, _> = drawing.materials.iter().map(|m| (m.name, m)).collect();
        let layers: HashMap<_, _> = drawing
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l))
            .collect();
        let visible = |layer: Option<&str>| {
            layers
                .get(layer.unwrap_or(formo_api::DEFAULT_LAYER))
                .is_some_and(|l| l.visible)
        };
        let paint = |name: &str| {
            colors
                .get(name)
                .map_or((DEFAULT_FACE, None), |m| (m.color, m.material_rgba))
        };
        let mut scene = Self::default();
        scene.modeling_aids = drawing.aids;
        scene
            .textures
            .extend(drawing.textures.iter().map(|(_, tile)| {
                (
                    tile.id.clone(),
                    super::SurfaceAsset::from_tile(tile.clone()),
                )
            }));
        scene.drawing_frame = focus.frame;
        // Use the resolved occurrence, never a matching name or bounding box.
        // Hide only from this projection. The kernel still sees every peer.
        let edited_definition = focus
            .family
            .and_then(|_| drawing.items[focus.rows.start].definition);
        scene.outside_fade = prefs.fade();
        if focus.family.is_none() {
            scene.scale_boxes = drawing.closed_boxes(focus.rows.clone(), focus.depth);
        }
        let mut figure_cuts = None;
        let show_context = focus.frame.is_none() || !prefs.hides(false);
        if show_context {
            for row in drawing.reference_images {
                if !visible(Some(&row.layer)) {
                    continue;
                }
                let Some(tile) = drawing.textures.get(&row.material) else { continue };
                let corners = row.corners();
                // Avoid picking or showing a full raster through a section.
                if !corners.iter().all(|p| drawing.cuts.contains(*p)) {
                    continue;
                }
                scene.reference_images.push(super::material::ReferenceImage {
                    owner: None,
                    source: Some(row.clone()),
                    foot: None,
                    cuts: None,
                    texture: tile.id.clone(),
                    corners,
                    snap: true,
                    opacity: f32::from(row.opacity) / 100.,
                });
            }
        }
        scene.guides = drawing
            .guides
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                show_context && drawing.aids.show_guides && visible(g.layer.as_deref())
            })
            .map(|(i, g)| super::Guide {
                native_index: Some(i),
                layer: g.layer.clone(),
                id: layers
                    .get(g.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))
                    .filter(|l| !l.locked && focus.frame.is_none())
                    .map(|_| format!("guide:{i}")),
                kind: if g.radius.is_some() {
                    super::GuideKind::Circle
                } else if g.direction.is_some() {
                    super::GuideKind::Line
                } else {
                    super::GuideKind::Point
                },
                position: g.point.map(|v| v as f32),
                origin: g.origin.map(|p| p.map(|v| v as f32)),
                direction: g.direction.map(|p| p.map(|v| v as f32)),
                radius: g.radius.map(|v| v as f32),
            })
            .collect();
        scene.terrain_brush.cuts = drawing.cuts.clone();
        let mut contour_budget = 65536usize;
        // References remain stable across placement-only patches. A changed
        // library rebuilds the scene. Only one row per project definition.
        let mut custom = HashMap::new();
        for (key, definition) in drawing
            .line_types
            .custom
            .iter()
            .filter(|_| drawing.aids.model_linetypes)
        {
            let mut row = [0.; 32];
            let mut end = 0.;
            for (i, mm) in formo_core::model::lin::drawn_dashes(&definition.pattern)
                .into_iter()
                .enumerate()
            {
                end += 4. * mm;
                row[i] = end;
            }
            let slot = scene.line_patterns.len() as u32;
            scene.line_patterns.push(row);
            let id = 0x8000_0000 | slot;
            if definition.text.is_some() {
                scene.line_words.insert(id, definition.clone());
            }
            custom.insert(key.as_str(), [end.to_bits(), id]);
        }
        let palette = drawing.aids.color_by_layer.then(|| {
            drawing
                .layers
                .iter()
                .map(|l| {
                    let color = layer_color(l);
                    // Preserve a fractional palette alpha through lighting and
                    // the shadow threshold, even if its swatch rounds down.
                    let precise = l.color.and_then(|c| {
                        let alpha = c.rgba()[3];
                        let mut rgba = color.map(|v| f64::from(v) / 255.);
                        if rgba[3] == alpha {
                            return None;
                        }
                        rgba[3] = alpha;
                        Some(rgba)
                    });
                    (l.name.as_str(), (color, precise))
                })
                .collect::<HashMap<_, _>>()
        });
        let mut selected_owner = None;
        let mut locked_owner = None;
        let mut definition_layers = HashMap::<usize, std::sync::Arc<[String]>>::new();
        for (at, item) in drawing.items.iter().enumerate().filter(|(_, i)| i.visible) {
            let outside = !focus.rows.contains(&at);
            if outside
                && prefs.hides(edited_definition.is_some() && item.definition == edited_definition)
            {
                // Source slots also identify active tool previews. Keep their
                // positions stable without adding selectable or snap geometry.
                if let Some(i) = item.definition {
                    scene
                        .pick_sources
                        .push(drawing.definitions[i].pick_source(&item.world));
                }
                continue;
            }
            let owner_opacity = layers.get(item.display_layer).map_or(1., |l| l.opacity);
            let by_layer = |layer: Option<&str>| {
                let key = layer.unwrap_or(item.display_layer);
                palette.as_ref()?.get(key).copied()
            };
            let direct = !outside && item.depth == focus.depth;
            if direct {
                selected_owner = item.editable.then_some(item.object.id.as_str());
                // Descendants share their direct occurrence's context menu.
                // Neither a locked layer nor a locked child locks its parent.
                locked_owner = (item.object.locked && focus.family.is_none())
                    .then(|| std::sync::Arc::<str>::from(item.object.id.as_str()));
                if item.editable {
                    scene.groups.push(item.object.id.clone());
                    // A mesh with no writable rows is not a closed group.
                    // Only direct placements in this focus may join a pick.
                    if focus.family.is_none() && (item.component || item.object.child_count > 0) {
                        scene.closed_owners.insert(item.object.id.clone());
                    }
                }
            }
            let owner = if outside { None } else { selected_owner };
            let selectable = owner.is_some();
            let locked = locked_owner.as_ref().filter(|_| !outside);
            let owner = owner
                .or_else(|| locked.map(AsRef::as_ref))
                .unwrap_or(item.root);
            let Some(index) = item.definition else {
                continue;
            };
            let mesh = &drawing.definitions[index];
            let place = &item.world;
            scene.pick_sources.push(mesh.pick_source(place));
            if let Some(pictures) = mesh.pictures {
                for picture in pictures {
                    if !visible(Some(&picture.layer)) { continue; }
                    let Some(tile) = drawing.textures.get(&picture.material) else { continue };
                    let Ok(placed) = picture.placed(place) else { continue };
                    let corners = placed.corners();
                    if !picture.face_me && !corners.iter().all(|p| drawing.cuts.contains(*p)) { continue; }
                    if direct && selectable {
                        scene.closed_owners.insert(owner.to_owned());
                    }
                    scene.reference_images.push(super::material::ReferenceImage {
                        owner: selectable.then(|| owner.to_owned()),
                        source: None,
                        foot: picture.face_me.then(|| tile.foot_fraction()),
                        cuts: picture.face_me.then(|| figure_cuts.get_or_insert_with(|| std::sync::Arc::new(drawing.cuts.clone())).clone()),
                        texture: tile.id.clone(),
                        corners,
                        snap: !picture.face_me,
                        opacity: f32::from(placed.opacity) / 100.,
                    });
                }
                continue;
            }
            let slot = scene.pick_sources.len();
            if let Some(locked) = locked {
                scene.locked_sources.insert(slot - 1, locked.clone());
            }
            let points: Vec<[f32; 3]> = mesh
                .points()
                .iter()
                .map(|&p| place.transform_point(p).map(|x| x as f32))
                .collect();
            let faces = mesh.attributes.map_or(&[][..], |a| a.faces.as_slice());
            let edges = mesh.attributes.map_or(&[][..], |a| a.edges.as_slice());
            for (cap, center) in mesh.radial_centers().enumerate() {
                // A wire has no cap to carry visibility. Don't offer a
                // center through a hidden part of its circumference.
                if mesh.face_count() == 0 && edges.iter().any(|a| !visible(a.layer.as_deref())) {
                    continue;
                }
                let attr = faces
                    .binary_search_by_key(&cap, |f| f.face)
                    .ok()
                    .map(|i| &faces[i]);
                if !attr.is_some_and(|a| a.hidden) && visible(attr.and_then(|a| a.layer.as_deref()))
                {
                    let center = place.transform_point(center).map(|v| v as f32);
                    if drawing.cuts.contains(center) {
                        scene.circle_centers.push(center);
                    }
                }
            }
            let first_triangle = scene.triangles.len();
            let local_mesh = direct
                && item.object.child_count == 0
                && (!item.component || focus.family.is_some());
            let independent = selectable && local_mesh;
            // A full loose selection can be represented by just the owner ID.
            // Keep the explicit labels once per definition, never scanning
            // descendants of a closed group or component for the layer panel.
            if independent && let Some(attrs) = mesh.attributes {
                let names = definition_layers.entry(index).or_insert_with(|| {
                    attrs.edges.iter().filter_map(|e| e.layer.as_deref())
                        .chain(attrs.faces.iter().filter_map(|f| f.layer.as_deref()))
                        .collect::<std::collections::HashSet<_>>()
                        .into_iter().map(str::to_owned).collect()
                });
                if !names.is_empty() {
                    scene.loose_layers.insert(item.object.id.clone(), names.clone());
                }
            }
            // Mirror the transaction's definition-wide layer check for
            // partitions as well as opening handles, including edge layers.
            let writable = independent
                && mesh
                    .editable_layers(|name| layers.get(name).is_some_and(|layer| layer.writable()));
            if writable {
                scene
                    .editable_sources
                    .insert(item.object.id.clone(), slot - 1);
            }
            let isolated = independent && mesh.can_offset();
            // Rely on the definition-wide layer gate, including edge layers.
            // A segmented curve needs its own identity-preserving offset.
            let offset_panel = writable && mesh.face_count() > 1 && !item.component
                && !mesh.segmented_curves() && mesh.radial_centers().next().is_none()
                && item.object.instance_scale.as_deref()
                    .is_none_or(|s| s[0] == s[1] && s[1] == s[2]);
            let formo_core::model::display::EditControls {
                pulls: mut pullable,
                opening,
                dividers,
            } = if independent && !isolated {
                mesh.edit_controls()
            } else {
                Default::default()
            };
            let loops = |face| {
                mesh.face_loops(face)
                    .map(|ring| {
                        ring.iter()
                            .map(|&i| super::Vec3::from_array(points[i]))
                            .collect()
                    })
                    .collect()
            };
            if opening.is_some() || !dividers.available.is_empty() || !dividers.blocked.is_empty() {
                use super::{BoundaryKind, SlidingLine, Vec3};
                let mut controls = EdgeControls::default();
                let world = |values: [f64; 3]| {
                    Vec3::from_array(place.frame.apply(values).map(|v| v as f32))
                };
                let line = |ends: [usize; 2], travel: [[f64; 3]; 2], span:f64| SlidingLine {
                    points: ends.map(|i| Vec3::from_array(points[i])),
                    travel: travel.map(|v|world(v.map(|x|x/span))),
                };
                if let Some(info) = opening {
                    if let Some(p) = info.panel.filter(|p| {
                        let attr = faces
                            .binary_search_by_key(&p.opposite, |f| f.face)
                            .ok()
                            .map(|i| &faces[i]);
                        !attr.is_some_and(|f| f.hidden)
                            && visible(attr.and_then(|a| a.layer.as_deref()))
                    }) && let Err(at) = pullable.binary_search(&p.face)
                    {
                        pullable.insert(at, p.face);
                    }
                    controls.blocked_edges.extend(info.blocked_edges);
                    for rim in info.rims {
                        // Match the authored side wall, even with a reversed edge.
                        let [a, mut b] = rim.edges.map(|e| mesh.edges()[e]);
                        if rim.flip_back {
                            b.reverse();
                        }
                        let (direction,span)=place.frame.axis_travel(rim.outward);
                        controls.insert(
                            rim.edges.into_iter().zip(rim.supports),
                            Motion {
                                line: line(a, rim.travel[0],span),
                                kind: BoundaryKind::Opening(line(b, rim.travel[1],span)),
                                direction,
                            },
                        );
                    }
                }
                controls.blocked_edges.extend(dividers.blocked);
                for seam in dividers.available {
                    let (direction,span)=place.frame.axis_travel(seam.direction);
                    controls.insert(
                        seam.edges,
                        Motion {
                            line: line(seam.ends, seam.travel,span),
                            kind: BoundaryKind::Divider,
                            direction,
                        },
                    );
                }
                if !writable {
                    controls
                        .blocked_edges
                        .extend(controls.by_edge.keys().copied());
                }
                scene.edge_controls.insert(owner.into(), controls);
            }
            if !writable || (mesh.segmented_curves() && item.component) {
                pullable.clear();
            }
            if !pullable.is_empty() {
                let partitions = pullable.iter().map(|&i| (i, loops(i))).collect();
                scene.partitions.insert(owner.into(), partitions);
            }
            let mut texture_normals = HashMap::new();
            let cut = drawing.clipped.get(&at);
            let count = cut.map_or(mesh.triangles.len(), |c| c.faces.len());
            for shown in 0..count {
                let (index, mut corners) = cut.map_or_else(
                    || (shown, mesh.triangles[shown].vertices.map(|i| points[i])),
                    |c| c.faces[shown],
                );
                let tri = &mesh.triangles[index];
                let attr = faces
                    .binary_search_by_key(&tri.face, |f| f.face)
                    .ok()
                    .map(|i| &faces[i]);
                let tag = attr.and_then(|a| a.layer.as_deref());
                let Some(face_layer) = layers.get(tag.unwrap_or(formo_api::DEFAULT_LAYER)) else {
                    continue;
                };
                if attr.is_some_and(|a| a.hidden) || !face_layer.visible {
                    continue;
                }
                // An explicit face layer with its own effect wins. Untagged
                // faces and layers without effects inherit this occurrence.
                let opacity = if tag.is_some() && (face_layer.opacity < 1. || face_layer.locked) {
                    face_layer.opacity
                } else {
                    owner_opacity
                };
                let front = attr.and_then(|a| a.material.as_deref());
                let layer = by_layer(tag);
                let material = front.or(item.material).filter(|_| layer.is_none());
                let (color, material_rgba) = face_opacity(
                    material.map_or(layer.unwrap_or((DEFAULT_FACE, None)), paint),
                    opacity,
                );
                let mut project = |name: Option<&str>, mapping: Option<&formo_api::TextureMap>| {
                    let Some(tile) = name.and_then(|n| drawing.textures.get(n)) else {
                        return (None, [[0.; 2]; 3]);
                    };
                    let Some(normal) = *texture_normals
                        .entry(tri.face)
                        .or_insert_with(|| mesh.texture_normal(tri.face))
                    else {
                        return (None, [[0.; 2]; 3]);
                    };
                    let [a, b, c, s, d, e, f, t] = tile.mapping(normal, mapping);
                    let local = if cut.is_some() {
                        corners.map(|p| place.local_point(p.map(f64::from)))
                    } else {
                        tri.vertices.map(|i| mesh.points()[i])
                    };
                    let mut uv = local.map(|p| {
                        let dot = |a: [f64; 3]| a[0] * p[0] + a[1] * p[1] + a[2] * p[2];
                        [
                            (dot([a, b, c]) + s) as f32,
                            (1. - (dot([d, e, f]) + t)) as f32,
                        ]
                    });
                    if item.mirrored {
                        uv.swap(1, 2);
                    }
                    (Some(tile.id.clone()), uv)
                };
                let (texture, uv) = project(material, attr.and_then(|a| a.texture.as_ref()));
                let shared = layer.is_some()
                    || attr.is_some_and(|a| a.double_sided)
                    || (front.is_none()
                        && attr.is_none_or(|a| a.back_material.is_none())
                        && item.material.is_some());
                let back = if shared && texture.is_some() {
                    Some(BackMaterial::Paint {
                        color,
                        material_rgba,
                        texture: texture.clone(),
                        uv,
                    })
                } else if shared {
                    Some(BackMaterial::Shared(true))
                } else if let Some(name) = attr.and_then(|a| a.back_material.as_deref()) {
                    let (color, material_rgba) = face_opacity(paint(name), opacity);
                    let (texture, uv) =
                        project(Some(name), attr.and_then(|a| a.back_texture.as_ref()));
                    Some(BackMaterial::Paint {
                        color,
                        material_rgba,
                        texture,
                        uv,
                    })
                } else if opacity < 1. {
                    Some(BackMaterial::StyleOpacity(opacity as f32))
                } else {
                    None
                };
                if item.mirrored {
                    corners.swap(1, 2);
                }
                let source_face = u16::try_from(tri.face).ok().filter(|_| independent);
                scene.triangles.push(Triangle {
                    native_face: true,
                    default_front: material.is_none() && layer.is_none(),
                    outside,
                    pick_key: super::rotation::PickKey::new(slot, index),
                    source_face,
                    offset_panel: offset_panel && mesh.face_loops(tri.face).nth(1).is_none(),
                    region: source_face.filter(|_| {
                        (isolated && (!mesh.profile || focus.frame.is_some()) && writable)
                            || pullable.binary_search(&tri.face).is_ok()
                    }),
                    points: corners,
                    object: selectable.then(|| owner.into()),
                    color,
                    material_rgba,
                    texture,
                    uv,
                    back,
                    ..Default::default()
                });
            }
            if let Some(display) = item.terrain {
                if selectable
                    && item.editable
                    && item.depth == 1
                    && item.parent == Some(owner)
                    && !item.component
                    && mesh.editable_layers(|name| layers.get(name).is_some_and(|l| l.writable()))
                {
                    scene.terrain_brush.slots.insert(owner.to_owned(), slot - 1);
                }
                display.contours(
                    scene.triangles[first_triangle..].iter().map(|t| t.points),
                    drawing.site,
                    &mut contour_budget,
                    |points, major| {
                        scene.edges.push(Edge {
                            points,
                            ink: Some(if major {
                                [156, 147, 133]
                            } else {
                                [187, 178, 165]
                            }),
                            decorative: true,
                            ..Default::default()
                        });
                    },
                );
            }
            let outline_only = scene.triangles.len() == first_triangle;
            if let Some(c) = cut {
                scene.cut_ink.extend(c.weighted_ink());
                let section_color = |color: Option<[u8; 3]>| color.map_or_else(
                    || drawing.aids.section_fill_color.map(f64::from),
                    |rgb| rgb.map(|v| f64::from(v) / 255.),
                );
                let colors = |index: usize, section| {
                    let owner = &drawing.layers[index];
                    let [r, g, b, _] = layer_color(owner);
                    let hatch = owner.hatch.expect("resolved cap layer");
                    let (ink, ground) = formo_core::model::cuts::hatch_colors(
                        hatch,
                        [r, g, b].map(|v| f64::from(v) / 255.),
                        section,
                    );
                    (hatch, ink, ground)
                };
                for (index, color, lines) in &c.pat_ink {
                    let (_, ink, _) = colors(*index, section_color(*color));
                    let rgb = ink.map(|v| v as f32);
                    scene.pat_ink.extend(lines.iter().map(|&p| (p, rgb)));
                }
                for cap in c.section_caps() {
                    let formo_core::model::display::SectionCap {
                        pattern,
                        points,
                        color,
                        uv: hatch_uv,
                        cell_origin,
                        joint_widths,
                        bond,
                        wythes,
                        key,
                        layer,
                    } = cap;
                    use formo_api::HatchPattern;
                    use formo_api::SectionFill::*;
                    let section_fill = match pattern {
                        Solid => 1,
                        Hatch => 2,
                        Cross => 3,
                        Layers => 4,
                        None => continue,
                    };
                    let section = section_color(color);
                    let mut mortar = false;
                    let mut no_joints = false;
                    let ([r, g, b], paper) = if let Some(index) = layer {
                        let (hatch, ink, ground) = colors(index, section);
                        if key.is_some_and(HatchPattern::coursed) {
                            mortar = hatch.mortar;
                            no_joints = hatch.joints == Some(formo_api::JointStyle::None);
                        }
                        let [pr, pg, pb] = ground.map(|v| (v * 255.).round_ties_even() as u8);
                        let plain = no_joints || key == Some(HatchPattern::Pat);
                        (if plain { ground } else { ink }, [pr, pg, pb, 255])
                    } else {
                        (section, [0; 4])
                    };
                    let bond = bond.filter(|_| !no_joints);
                    // The flat side varying holds an exact 24-bit integer.
                    // Five low bits select the motif (including the +4 in
                    // viewport.rs), three select a depth or mixed layout,
                    // and sixteen preserve the second horizontal phase.
                    let mut count = if no_joints { 0 } else { wythes };
                    let mut ratio = bond.map_or(0., |b| {
                        b.block_mm.map_or(b.ratio as f32, |[pitch, _]| pitch)
                    });
                    let cell_fill = if let Some(hatch) = layer
                        .and_then(|i| drawing.layers[i].hatch)
                        .filter(|h| count > 0 && h.pattern.cellular_brick())
                        .map(|h| drawing.bricks.resolve(h))
                    {
                        let upright = pattern == Cross;
                        let base = 14 + 2 * u32::from(upright)
                            + u32::from(mortar && joint_widths.is_some());
                        // Six bits for wall rows (<=50), five each for columns
                        // (<=19) and rows (<=14) inside one piece.
                        let layout = formo_core::model::cuts::brick_cells(hatch, upright);
                        Some(base + layout.map_or(0, |cells| {
                            let kind = match hatch.pattern {
                                HatchPattern::HollowBrick => 3,
                                HatchPattern::PerforatedBlock => 4,
                                _ => 5,
                            };
                            ratio = 1. + cells.joint_fraction;
                            (kind << 21) | (u32::from(cells.columns) << 11)
                                | (u32::from(cells.rows) << 16)
                        }))
                    } else {
                        Option::None
                    };
                    let bond_fill = bond.map(|b| {
                        use formo_core::model::display::BondView;
                        if let Some([_, depth]) = b.block_mm {
                            // Codes 18..21 normally carry at most 50 wythes.
                            // Use the upper three bits to tag a fitted block
                            // and 16 bits for 0..1500 mm in 0.025 mm steps.
                            let kind = if key == Some(HatchPattern::AacBlock) { 2 } else { 1 };
                            let depth = (depth * 40.).round().max(1.) as u32;
                            return 14 + 2 * u32::from(b.view == BondView::Upright)
                                + u32::from(mortar && joint_widths.is_some())
                                + (depth << 5) + (kind << 21);
                        }
                        let (style, detail) = match (key, b.view) {
                            (Some(HatchPattern::BrickFlemish), BondView::Face) => (26, 0),
                            (Some(HatchPattern::BrickDutch), BondView::Face) => (26, 1),
                            (
                                Some(HatchPattern::BrickFlemish | HatchPattern::BrickDutch),
                                BondView::Plan,
                            ) => (26, 2),
                            (Some(HatchPattern::BrickFlemish), BondView::Upright) => (26, 3),
                            (Some(HatchPattern::BrickDutch), BondView::Upright) => (26, 4),
                            (Some(HatchPattern::BrickHoneycomb), BondView::Face) => (26, 5),
                            (Some(HatchPattern::BrickHoneycomb), BondView::Plan) => (26, 6),
                            (Some(HatchPattern::BrickHoneycomb), BondView::Upright) => (26, 7),
                            (Some(HatchPattern::BrickCross), BondView::Face) => {
                                (20, b.half_bricks - 1)
                            }
                            (_, BondView::Face) => (18, b.half_bricks - 1),
                            (_, BondView::Plan) => (22, b.half_bricks - 1),
                            (_, BondView::Upright) => (24, b.half_bricks - 1),
                        };
                        count = detail;
                        let phase = (b.header_phase * 65536.).round() as u32 & 65535;
                        style + u32::from(mortar && joint_widths.is_some()) + (phase << 8)
                    });
                    if let Some(batt) = layer.and_then(|i| drawing.layers[i].hatch)
                        .filter(|h| h.pattern == HatchPattern::Insulation)
                    {
                        ratio = 1. + batt.batt_radius() as f32;
                    }
                    // A seeded cap has neither mortar nor a bond. Store its
                    // signed block address in those same two 24-bit slots.
                    // The +1 keeps the opacity slot opaque for a zero block.
                    let joints = if cell_origin != [0; 2] {
                        let [x, y] = cell_origin.map(|v| ((v / 180) as u32) & 0xffffff);
                        ratio = (y + 1) as f32;
                        x
                    } else {
                        (u32::from(count) << 24) | joint_widths.map_or(0, |gaps| {
                            let [a, b] = gaps.map(|v| (v * 4095.).round() as u32);
                            a | (b << 12)
                        })
                    };
                    scene.triangles.push(Triangle {
                        points,
                        section_bond_ratio: ratio,
                        section_joints: joints,
                        // Codes 5..8 use the section frame. Codes 9..27 add
                        // repeating layer patterns (viewport.wgsl).
                        section_fill: cell_fill.or(bond_fill).unwrap_or_else(|| match key {
                            Some(HatchPattern::DoubleDiagonal) => 9,
                            Some(HatchPattern::DashedDiagonal) => 10,
                            Some(HatchPattern::Dots) => 11,
                            Some(HatchPattern::Plus) => 12,
                            // A zero low field after the +4 selects a paper motif.
                            // Upper bits index paper_ink in viewport.wgsl.
                            Some(HatchPattern::Steel) => 1 * 32 - 4,
                            Some(HatchPattern::Aluminium) => 2 * 32 - 4,
                            Some(HatchPattern::Bronze) => 3 * 32 - 4,
                            Some(HatchPattern::Lead) => 4 * 32 - 4,
                            Some(HatchPattern::Glass) => 5 * 32 - 4,
                            Some(HatchPattern::Plastic) => 6 * 32 - 4,
                            Some(HatchPattern::Mesh) => 7 * 32 - 4,
                            Some(HatchPattern::FireBrick) => 8 * 32 - 4,
                            Some(HatchPattern::Tile) => 9 * 32 - 4,
                            Some(HatchPattern::RigidInsulation) => 10 * 32 - 4,
                            Some(HatchPattern::Parquet) => 11 * 32 - 4,
                            Some(HatchPattern::Hexagon) => 12 * 32 - 4,
                            Some(HatchPattern::Crops) => 13 * 32 - 4,
                            Some(HatchPattern::Water) => 14 * 32 - 4,
                            Some(HatchPattern::Earth) => 15 * 32 - 4,
                            Some(HatchPattern::Clay) => 16 * 32 - 4,
                            Some(HatchPattern::Waterproofing) => 17 * 32 - 4,
                            Some(HatchPattern::Plywood) => 18 * 32 - 4,
                            Some(HatchPattern::Clt) => 19 * 32 - 4,
                            Some(HatchPattern::Concrete) => 20 * 32 - 4,
                            Some(HatchPattern::Reinforced) => 21 * 32 - 4,
                            Some(HatchPattern::LeanConcrete) => 22 * 32 - 4,
                            Some(HatchPattern::Sand) => 23 * 32 - 4,
                            Some(HatchPattern::Fill) => 24 * 32 - 4,
                            Some(HatchPattern::Gravel) => 25 * 32 - 4,
                            Some(HatchPattern::RammedEarth) => 26 * 32 - 4,
                            Some(HatchPattern::Plaster) => 27 * 32 - 4,
                            Some(HatchPattern::Asphalt) => 28 * 32 - 4,
                            Some(HatchPattern::Stone) => 29 * 32 - 4,
                            Some(HatchPattern::Rock) => 30 * 32 - 4,
                            Some(HatchPattern::Rubble) => 31 * 32 - 4,
                            Some(HatchPattern::Cobblestone) => 32 * 32 - 4,
                            Some(HatchPattern::Osb) => 33 * 32 - 4,
                            Some(HatchPattern::Shrubs) => 34 * 32 - 4,
                            Some(HatchPattern::Grass) => 35 * 32 - 4,
                            Some(HatchPattern::Wetland) => 36 * 32 - 4,
                            Some(HatchPattern::WoodBoards) => 37 * 32 - 4,
                            Some(HatchPattern::WoodGrain) => 38 * 32 - 4,
                            Some(HatchPattern::WoodOpen) => 39 * 32 - 4,
                            Some(HatchPattern::WoodFlame) => 40 * 32 - 4,
                            Some(HatchPattern::Acoustic) => 41 * 32 - 4,
                            Some(HatchPattern::Tactile) => 42 * 32 - 4,
                            Some(HatchPattern::Canopy) => 43 * 32 - 4,
                            Some(HatchPattern::WoodEnd) => 44 * 32 - 4,
                            Some(HatchPattern::ChequerPlate) => 45 * 32 - 4,
                            Some(HatchPattern::RoofTile) => 46 * 32 - 4,
                            Some(HatchPattern::Wood) => 47 * 32 - 4,
                            Some(HatchPattern::WoodDiagonal) => 48 * 32 - 4,
                            Some(HatchPattern::Herringbone) => 49 * 32 - 4,
                            Some(HatchPattern::WoodHerringbone) => 50 * 32 - 4,
                            Some(HatchPattern::Insulation) => 51 * 32 - 4,
                            Some(HatchPattern::InsulationZigzag) => 52 * 32 - 4,
                            Some(HatchPattern::WoodCross) => 53 * 32 - 4,
                            Some(k) if k.coursed() && no_joints => 1,
                            Some(k) if k.coursed() && joint_widths.is_some() => {
                                14 + 2 * u32::from(pattern == Cross) + u32::from(mortar)
                            }
                            Some(k) if k.coursed() && pattern != Cross => 13,
                            _ => section_fill + if hatch_uv.is_some() { 4 } else { 0 },
                        }),
                        uv: hatch_uv.unwrap_or_default(),
                        outside,
                        color: paper,
                        material_rgba: Some([r, g, b, 1.]),
                        ..Default::default()
                    });
                }
            }
            if isolated && !outline_only {
                scene.face_outlines.push(super::FaceOutline {
                    object: owner.into(),
                    loops: mesh
                        .face_loops(0)
                        .map(|ring| ring.iter().map(|&i| points[i]).collect())
                        .collect(),
                });
            }
            for (edge, vertices) in mesh.edges().iter().enumerate() {
                let attr = edges
                    .binary_search_by_key(&edge, |e| e.edge)
                    .ok()
                    .map(|i| &edges[i]);
                if !visible(attr.and_then(|a| a.layer.as_deref())) {
                    continue;
                }
                let full = vertices.map(|i| points[i]);
                let Some(segment) = drawing.cuts.segment(full) else {
                    continue;
                };
                let caps =
                    (segment != full).then(|| std::array::from_fn(|i| segment[i] == full[i]));
                if local_mesh && (mesh.hidden(edge) || mesh.soft(edge)) {
                    scene.restore_edges.push(Edge {
                        source_edge: u16::try_from(edge).ok(),
                        points: segment,
                        caps,
                        object: writable.then(|| owner.into()),
                        // A protected seam blocks a mixed restore stroke. It
                        // cannot supply an editable ID for tracing or picking.
                        locked_owner: (!writable).then(|| owner.into()),
                        pick_key: super::rotation::PickKey::new(slot, edge),
                        ..Default::default()
                    });
                }
                if drawing.aids.show_hidden_geometry
                    && !outside
                    && (mesh.hidden(edge) || mesh.soft(edge))
                {
                    scene.edges.push(Edge {
                        points: segment,
                        ink: Some([144; 3]),
                        pick_key: super::rotation::PickKey::new(slot, edge),
                        decorative: true,
                        ..Default::default()
                    });
                }
                if mesh.hidden(edge) {
                    continue;
                }
                let edge_layer = layers
                    .get(attr.and_then(|a| a.layer.as_deref()).unwrap_or(item.display_layer))
                    .filter(|_| drawing.aids.model_linetypes);
                let fixed_ink = edge_layer
                    .and_then(|layer| drawing.line_types.color(layer))
                    .map(|rgb| rgb.map(|x| (255. * x).round_ties_even() as u8));
                let material_color = by_layer(attr.and_then(|a| a.layer.as_deref()))
                    .map(|(color, _)| color)
                    .or_else(|| {
                        attr.and_then(|a| a.material.as_deref())
                            .map(|name| paint(name).0)
                    })
                    .map(|[r, g, b, _]| [r, g, b]);
                scene.edges.push(Edge {
                    pick_key: super::rotation::PickKey::new(slot, edge),
                    source_edge: u16::try_from(edge).ok().filter(|_| independent),
                    points: segment,
                    caps,
                    object: selectable.then(|| owner.into()),
                    select_owner: outline_only,
                    loose: outline_only || mesh.loose_edge(edge),
                    outside,
                    outside_fade: outside.then_some(scene.outside_fade),
                    locked_owner: (!selectable && !outside).then(|| owner.into()),
                    material_color: fixed_ink.or(material_color),
                    linetype: edge_layer.map(|layer| layer.linetype).unwrap_or_default(),
                    custom_dash: edge_layer
                        .and_then(|l| l.lin.as_deref())
                        .and_then(|key| custom.get(key))
                        .copied()
                        .unwrap_or_default(),
                    soft: mesh.soft(edge),
                    ..Default::default()
                });
            }
        }
        if let Some(style) = drawing.dimension_style {
            scene.dimension_ink = DimensionInk {
                font_size: if (6..=28).contains(&style.font_size) {
                    style.font_size
                } else {
                    9
                },
                color: style.color,
            };
            scene.dimension_ends = match style.ends.as_str() {
                "tick" => DimensionEnds::Tick,
                "none" => DimensionEnds::None,
                _ => DimensionEnds::Arrow,
            };
        }
        for (index, dim) in drawing
            .dimensions
            .iter()
            .enumerate()
            .filter(|(_, d)| show_context && visible(d.layer.as_deref()))
        {
            if !dim
                .anchors
                .iter()
                .all(|p| drawing.cuts.contains(p.map(|v| v as f32)))
            {
                continue;
            }
            let (line, metres) = dim.layout();
            let value = length.format(metres);
            scene.dimensions.push(Dimension {
                id: format!("dimension:{index}"),
                editable: focus.frame.is_none()
                    && layers
                        .get(dim.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))
                        .is_some_and(|l| l.writable()),
                source: None,
                anchors: dim.anchors.map(|a| a.map(|x| x as f32)),
                line: line.map(|a| a.map(|x| x as f32)),
                label: dim
                    .text
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| value.clone(), |s| s.replace("<>", &value)),
            });
        }
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::super::BoundaryPick;
    use super::*;
    use crate::native::{Job, Projects};
    use serde_json::json;

    mod part_tests {
        include!("viewport_part_tests.rs");
    }

    mod restore_tests {
        include!("viewport_restore_tests.rs");
    }

    // Exercise the actual egui event path, including more than one pointer
    // transition in a redraw. Only the matching up can submit a drag.
    fn opening_motion(
        owners: usize,
        selected_count: usize,
        copy: bool,
        sequence: &[&[(f32, Option<bool>)]],
    ) -> Vec<super::super::ViewportResponse> {
        opening_motion_on(
            opening_scene(4),
            owners,
            selected_count,
            copy,
            1.65,
            sequence,
        )
    }

    fn opening_motion_on(
        mut scene: RenderScene,
        owners: usize,
        selected_count: usize,
        copy: bool,
        z: f32,
        sequence: &[&[(f32, Option<bool>)]],
    ) -> Vec<super::super::ViewportResponse> {
        use super::super::{CubeFace, Pos2, Rect, Vec2, Vec3, Viewport, ViewportTool};
        use eframe::egui::{self, Event, Modifiers, PointerButton};
        let id = scene.groups[0].clone();
        if owners == 2 {
            let other = String::from("twin");
            scene.groups.push(other.clone());
            scene
                .edge_controls
                .insert(other.clone(), scene.edge_controls[&id].clone());
            scene
                .edges
                .extend(scene.edges.clone().into_iter().map(|mut e| {
                    e.object = Some(other.clone());
                    e
                }));
            scene
                .triangles
                .extend(scene.triangles.clone().into_iter().map(|mut t| {
                    t.object = Some(other.clone());
                    t
                }));
        }
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
        let selected = scene.groups[..selected_count].to_vec();
        let mut viewport = Viewport::empty_in(1, canvas);
        viewport.set_scene(scene);
        viewport.camera.look_at(CubeFace::Front);
        let frame = viewport.camera.frame(canvas, viewport.geometry.bounds);
        let mut preview = None;
        let ctx = egui::Context::default();
        let mut step = |input: &[(f32, Option<bool>)]| {
            let mut answer = None;
            let mut events = Vec::new();
            for &(x, action) in input {
                let pos = frame.screen(canvas, Vec3::new(x, 0., z)).unwrap();
                assert!(canvas.contains(pos));
                events.push(Event::PointerMoved(pos));
                if let Some(pressed) = action {
                    events.push(Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            answer = Some(viewport.show_pane(
                                ui,
                                &selected,
                                ViewportTool::Move(None),
                                true,
                                true,
                                &mut preview,
                                copy,
                            ));
                        });
                },
            );
            answer.unwrap()
        };
        step(&[]);
        sequence.iter().map(|events| step(events)).collect()
    }

    #[test]
    fn opening_rim_cannot_start_an_object_move_on_ambiguous_hits() {
        let sequence: &[&[_]] = &[&[(2.6, None)], &[(2.6, Some(true)), (2.9, Some(false))]];
        for select in [0, 1] {
            let result = opening_motion(1, select, false, sequence);
            assert!(result[1].transform_released);
            let Some(BoundaryPick::Edge(_, grip)) = &result[1].boundary_pick else {
                panic!("no rim")
            };
            assert_eq!(grip.edge, 13);
            assert!((grip.distance(result[1].point.unwrap().position.into()) - 0.3).abs() < 1e-4);
            let duplicate = opening_motion(2, select, false, sequence);
            assert!(
                duplicate[1].drag_anchor.is_none(),
                "ambiguous rim became a whole-object drag"
            );
            assert!(matches!(
                duplicate[1].boundary_pick,
                Some(BoundaryPick::Blocked)
            ));
            assert!(!duplicate[1].clicked);
            let clicks = opening_motion(
                2,
                select,
                false,
                &[&[(2.6, None)], &[(2.6, Some(true)), (2.6, Some(false))]],
            );
            assert!(!clicks[1].clicked);
            assert!(matches!(
                clicks[1].boundary_pick,
                Some(BoundaryPick::Blocked)
            ));
        }
        for (owners, selected, copy) in [(1, 1, true), (2, 2, false)] {
            let moves = opening_motion(owners, selected, copy, sequence);
            assert!(moves[1].clicked && moves[1].transform_released);
            assert!(moves[1].boundary_pick.is_none() && moves[1].drag_anchor.is_some());
        }
    }

    #[test]
    fn a_shared_window_corner_never_starts_a_placement_drag() {
        let sequence: &[&[_]] = &[&[(2.6, None)], &[(2.6, Some(true)), (2.9, Some(false))]];
        for z in [0.9, 2.4] {
            let motion = opening_motion_on(opening_scene(4), 1, 1, false, z, sequence);
            assert!(
                motion[1].drag_anchor.is_none() && !motion[1].clicked,
                "corner at {z}"
            );
            assert!(matches!(
                motion[1].boundary_pick,
                Some(BoundaryPick::Blocked)
            ));
            let copy = opening_motion_on(opening_scene(4), 1, 1, true, z, sequence);
            assert!(copy[1].drag_anchor.is_some() && copy[1].clicked);
        }
    }

    #[test]
    fn opening_drag_on_a_split_or_hidden_rim_keeps_the_placement_fixed() {
        for split in [false, true] {
            let data: serde_json::Value =
                serde_json::from_str(include_str!("../../../examples/model/free-window.json"))
                    .unwrap();
            let mut steps = data["steps"].as_array().unwrap()[..4].to_vec();
            if split {
                let outer = steps[2]["edit"]["face"].clone();
                steps[2]["edit"] = json!({"kind":"inset_loop","face":outer,"points":[
                    [1400,0,900],[2600,0,900],[2600,0,1200],[2600,0,2400],[1400,0,2400]
                ]});
            } else {
                steps.push(json!({"op":"edit_topology","target":{"ref":"block"},"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":2,"hidden":true}]}}}));
            }
            let sequence: &[&[_]] = &[&[(2.6, None)], &[(2.6, Some(true)), (2.9, Some(false))]];
            let scene = view(json!(steps));
            assert!(
                !scene.edge_controls[&scene.groups[0]]
                    .blocked_edges
                    .is_empty()
            );
            let response = opening_motion_on(scene, 1, 1, false, 1.65, sequence);
            assert!(
                response[1].drag_anchor.is_none() && !response[1].clicked,
                "split={split}"
            );
            assert!(matches!(
                response[1].boundary_pick,
                Some(BoundaryPick::Blocked)
            ));
        }
    }

    #[test]
    fn opening_rim_never_pairs_a_press_with_an_earlier_release() {
        let frames = opening_motion(
            1,
            1,
            false,
            &[
                &[(2.2, None)],
                &[(2.2, Some(true))],
                &[(2.2, Some(false)), (2.6, Some(true))],
                &[(2.9, Some(false)), (2.0, None)],
            ],
        );
        assert!(
            !frames[2].transform_released && frames[2].boundary_pick.is_none(),
            "second press was paired with the first release"
        );
        let complete = &frames[3];
        assert!(complete.transform_released);
        let Some(BoundaryPick::Edge(_, grip)) = &complete.boundary_pick else {
            panic!("no rim")
        };
        assert!((grip.distance(complete.point.unwrap().position.into()) - 0.3).abs() < 1e-4);
        let clicks = opening_motion(
            1,
            1,
            false,
            &[
                &[(2.6, None)],
                &[
                    (2.6, Some(true)),
                    (2.6, Some(false)),
                    (2.9, Some(true)),
                    (2.9, Some(false)),
                ],
            ],
        );
        assert!(!clicks[1].transform_released, "two clicks became a drag");
    }

    fn scale_motion(
        scene: RenderScene,
        side: super::super::CubeFace,
        height: f32,
        press: [f32; 3],
        release: [f32; 3],
        restart: Option<[f32; 3]>,
    ) -> super::super::ViewportResponse {
        use super::super::{Pos2, Rect, Vec2, Vec3, Viewport, ViewportTool};
        use eframe::egui::{self, Event, Modifiers, PointerButton};

        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
        let selected = scene.groups.clone();
        let mut viewport = Viewport::empty_in(1, canvas);
        viewport.set_scene(scene);
        viewport.fit();
        viewport.camera.look_at(side);
        viewport.camera.keep_height(height);
        let frame = viewport.camera.frame(canvas, viewport.geometry.bounds);
        let at = |p| frame.screen(canvas, Vec3::from_array(p)).unwrap();
        let (a, b) = (at(press), at(release));
        assert!(canvas.contains(a) && canvas.contains(b), "{a:?} {b:?}");
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let ctx = egui::Context::default();
        let mut step = |events| {
            let mut answer = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            answer = Some(viewport.show_selection(
                                ui,
                                &selected,
                                ViewportTool::Scale {
                                    grip: None,
                                    about_center: false,
                                    uniform: false,
                                },
                            ));
                        });
                },
            );
            answer.unwrap()
        };
        step(vec![]);
        step(vec![Event::PointerMoved(a)]);
        if let Some(next) = restart {
            step(vec![button(a, true)]);
            step(vec![
                Event::PointerMoved(b),
                button(b, false),
                button(at(next), true),
            ])
        } else {
            step(vec![
                button(a, true),
                Event::PointerMoved(b),
                button(b, false),
            ])
        }
    }

    #[test]
    fn scale_axis_grip_wins_over_projected_depth_on_principal_views() {
        use super::super::CubeFace;
        for (side, start, end, axis) in [
            (CubeFace::Top, [4., 1., 0.5], [3., 1., 0.5], 0),
            (CubeFace::Front, [4., 1., 0.5], [3., 1., 0.5], 0),
            (CubeFace::Right, [2., 2., 0.5], [2., 1.5, 0.5], 1),
        ] {
            let scene = || view(json!([{"op":"box","size":[4000,2000,1000]}]));
            let click = scale_motion(scene(), side, 5., start, start, None);
            let mut mask = [0; 3];
            mask[axis] = 1;
            assert_eq!(click.scale_grip.unwrap().direction, mask);
            assert!(click.clicked && click.scale_factor.is_none());
            let drag = scale_motion(scene(), side, 5., start, end, None);
            assert!(drag.clicked && drag.transform_released);
            let values = drag.scale_factor.unwrap();
            for (i, value) in values.into_iter().enumerate() {
                assert!((value - if i == axis { 0.75 } else { 1. }).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn scale_finishes_the_active_grip_before_a_second_press_in_the_same_frame() {
        let scene = view(json!([{"op":"rectangle","size":[4000,2000]}]));
        let reply = scale_motion(
            scene,
            super::super::CubeFace::Top,
            5.,
            [4., 1., 0.],
            [3., 1., 0.],
            Some([0., 1., 0.]),
        );
        assert!(reply.clicked && reply.transform_released);
        assert_eq!(reply.scale_grip.unwrap().direction, [1, 0, 0]);
        let [x, y, z] = reply.scale_factor.unwrap();
        assert!((x - 0.75).abs() < 1e-5 && y == 1. && z == 1.);
    }

    #[test]
    fn scale_drag_uses_the_local_span_at_a_distant_placement() {
        let scene = view(json!([{"op":"rectangle","size":[2.5,40],"origin":[1000000,0,0]}]));
        let reply = scale_motion(
            scene,
            super::super::CubeFace::Top,
            0.32,
            [1000.0025, 0.02, 0.],
            [1000.125, 0.02, 0.],
            None,
        );
        assert!(reply.clicked && reply.transform_released);
        let [x, y, z] = reply.scale_factor.unwrap();
        // 125 mm from the anchor, within one displayed pixel at this zoom.
        assert!(
            (x * 2.5 - 125.).abs() < 0.36 && y == 1. && z == 1.,
            "{x} {y} {z}"
        );
    }

    fn distant_dial(drag: bool) -> super::super::ViewportResponse {
        use super::super::{CubeFace, Pos2, Rect, Vec2, Vec3, Viewport, ViewportTool};
        use eframe::egui::{self, Event, Modifiers, PointerButton};
        let scene = view(json!([{"op":"build_mesh","origin":[1000000,0,0],
            "mesh":{"points":[[0,0,0],[10,10,0],[0,0,10]],"faces":[[[0,1,2]]]}}]));
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
        let selected = scene.groups.clone();
        let mut viewport = Viewport::empty_in(1, canvas);
        viewport.set_scene(scene);
        viewport.fit();
        viewport.camera.look_at(CubeFace::Front);
        viewport.camera.keep_height(0.025);
        let frame = viewport.camera.frame(canvas, viewport.geometry.bounds);
        let at = |x, y, z| frame.screen(canvas, Vec3::new(x, y, z)).unwrap();
        let (a, b) = if drag {
            (at(1000., 0., 0.), at(1000.01, 0.01, 0.))
        } else {
            let p = at(1000.003, 0.003, 0.003);
            (p, p)
        };
        assert!(canvas.contains(a) && canvas.contains(b), "{a:?} {b:?}");
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let ctx = egui::Context::default();
        let mut preview = None;
        let mut step = |events| {
            let mut answer = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            answer = Some(viewport.show_pane(
                                ui,
                                &selected,
                                ViewportTool::Rotate {
                                    center: None,
                                    arm: None,
                                },
                                true,
                                true,
                                &mut preview,
                                false,
                            ));
                        });
                },
            );
            answer.unwrap()
        };
        step(vec![]);
        step(vec![Event::PointerMoved(a)]);
        let reply = step(vec![
            button(a, true),
            Event::PointerMoved(b),
            button(b, false),
        ]);
        assert!(reply.clicked && !reply.transform_released);
        reply
    }

    #[test]
    fn distant_dial_drag_uses_both_original_endpoints() {
        let reply = distant_dial(true);
        let anchor = reply.anchor.unwrap();
        assert_eq!(anchor.position, [1000., 0., 0.]);
        assert!((anchor.normal[0] - anchor.normal[1]).abs() < 1e-12);
        let [x, y, z] = reply.point.unwrap().normal;
        assert!(
            x > 0.7 && (x - y).abs() < 1e-6 && z.abs() < 1e-6,
            "{x} {y} {z}"
        );
    }

    #[test]
    fn distant_dial_surface_uses_local_face_normal() {
        let reply = distant_dial(false);
        let anchor = reply.anchor.unwrap();
        assert!((anchor.position[0] - anchor.position[1] - 1000.).abs() < 1e-12);
        assert!((anchor.normal[0] + anchor.normal[1]).abs() < 1e-12);
        let [x, y, z] = reply.point.unwrap().normal;
        assert!(
            x > 0.7 && (x + y).abs() < 1e-6 && z.abs() < 1e-6,
            "{x} {y} {z}"
        );
    }

    #[test]
    fn distant_dial_mirrored_instance_uses_its_visible_face_without_edit_access() {
        use super::super::{Geometry, Ray, Vec3};
        let scene = view(json!([
            {"op":"build_mesh","as":"guide",
             "mesh":{"points":[[0,0,0],[10,10,0],[0,0,10]],"faces":[[[0,1,2]]]}},
            {"op":"make_component","target":{"ref":"guide"}},
            {"op":"instance","as":"other","target":{"ref":"guide"},"origin":[1000000,0,0]},
            {"op":"mirror","axis":"x","target":{"ref":"other"}}
        ]));
        assert_eq!(scene.triangles.len(), 2);
        assert!(scene.triangles.iter().all(|t| t.source_face.is_none()));
        assert!(scene.edges.iter().all(|e| e.source_edge.is_none()));
        let id = scene.groups[1].clone();
        let geometry = Geometry::new(scene);
        let ray = Ray {
            eye_position: None,
            origin: Vec3::new(999.997, -1., 0.003),
            direction: Vec3::Y,
            limit: 2.,
        };
        assert!(geometry.surface(Ray { limit: 0.9, ..ray }).is_none());
        let hit = geometry.surface(ray).unwrap();
        assert_eq!(hit.object, Some(id.as_str()));
        assert!(hit.region.is_none());
        let anchor = geometry.resolve_pick(hit);
        let [x, y, z] = anchor.normal;
        assert!(x < -0.7 && (x - y).abs() < 1e-12 && z == 0., "{x} {y} {z}");
        assert!((anchor.position[0] + anchor.position[1] - 1000.).abs() < 1e-12);
    }

    fn opening_scene(n: usize) -> RenderScene {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/free-window.json")).unwrap();
        view(json!(data["steps"].as_array().unwrap()[..n]))
    }

    fn view(steps: serde_json::Value) -> RenderScene {
        view_with_probe(steps).0
    }

    fn view_with_probe(
        steps: serde_json::Value,
    ) -> (
        RenderScene,
        impl Fn(&str, usize) -> crate::native::PullProbe,
    ) {
        let host = Projects::default();
        let doc = host.run(Job::New).unwrap();
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"mm","base":doc.revision,"steps":steps
        }))
        .unwrap();
        let reply = host
            .run(Job::Command {
                session: doc.session,
                request,
            })
            .unwrap();
        let session = reply.session;
        let revision = reply.revision.unwrap();
        (reply.mesh.unwrap(), move |id, face| {
            host.pull_probe(&session, &revision, id, face).unwrap()
        })
    }

    fn matching_paint_scene() -> RenderScene {
        view(json!([
            {"op":"define_material","name":"Match","rgb":[235,235,235]},
            {"op":"build_mesh","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,0],[2,3],[3,0]],"faces":[[[0,1,2]],[[0,2,3]]]},
                "attributes":{"faces":[{"face":0,"back_material":"Match"},{"face":1,"material":"Match"}]}}
        ]))
    }

    #[test]
    fn dark_workspace_distinguishes_default_faces_from_identical_paint() {
        use super::super::{Geometry, Vertex};
        let geometry = Geometry::new(matching_paint_scene());
        assert_eq!(geometry.triangles.len(), 2);
        for (triangle, vertices) in geometry.triangles.iter().zip(geometry.faces.chunks_exact(3)) {
            assert_eq!(triangle.color, DEFAULT_FACE);
            let plain = triangle.source_face.unwrap() == 0;
            for vertex in vertices {
                assert_eq!(vertex.face_flags & Vertex::DEFAULT_FRONT != 0, plain);
                assert_eq!(vertex.color_and_shade[0], 57. / 64.);
            }
        }
    }

    #[test]
    fn dark_workspace_distinguishes_loose_and_attached_edges_in_one_mesh() {
        let scene = view(json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1200,0,0],[1200,1000,0],[0,1000,0],[1800,0,0]],
            "edges":[[1,4],[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
        }}]));
        assert_eq!(scene.edges.len(), 5);
        assert_eq!(scene.triangles.len(), 2);
        for edge in &scene.edges {
            let free = edge.points.iter().any(|p| p[0] > 1.3);
            assert_eq!(edge.loose, free);
        }
        assert_eq!(scene.edges.iter().filter(|edge| edge.loose).count(), 1);
    }

    #[test]
    fn segment_crossing_checks_both_clipped_intervals() {
        use super::super::Geometry;
        let scene = view(json!([{"op":"build_mesh","mesh":{
            "points":[[-1000,1000,0],[4000,1000,0],[1000,-1000,0],[1000,5000,0]],
            "edges":[[0,1],[2,3]],"faces":[]
        }}]));
        let edges = scene.edges.clone();
        let geometry = Geometry::new(scene);
        for i in 0..2 {
            let start = edges[i].points[0];
            let end = edges[i].points[1];
            let mut clipped = edges[i].clone();
            clipped.caps = Some([false, true]);
            // First leave the crossing in view, then clip just beyond it.
            for (t, visible) in [(0.25, true), (0.55, false)] {
                clipped.points[0] = std::array::from_fn(|j| start[j] + (end[j] - start[j]) * t);
                let other = &edges[1 - i];
                for (a, b) in [(&clipped, other), (other, &clipped)] {
                    assert_eq!(
                        geometry.edge_crossing(a, b),
                        visible.then_some([1., 1., 0.])
                    );
                }
            }
        }
    }

    #[test]
    fn line_types_resolve_an_edge_override_before_the_object_layer() {
        let scene = view(json!([
            {"op":"define_layer","name":"Hidden lines"},
            {"op":"set_layer_linetype","name":"Hidden lines","linetype":"dashed_short"},
            {"op":"set_layer_linetype","name":"Layer 0","linetype":"center"},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1200,0,0],[1200,1200,0]],
                "edges":[[0,1],[1,2],[2,0]],"faces":[[[0,1,2]]]},
                "attributes":{"edges":[{"edge":0,"layer":"Hidden lines"}]}}
        ]));
        assert_eq!(scene.edges.len(), 3);
        assert_eq!(scene.edges[0].linetype, formo_api::LineType::DashedShort);
        assert_eq!(scene.edges[1].linetype, formo_api::LineType::Center);
        assert_eq!(scene.edges[2].linetype, formo_api::LineType::Center);

        let scene = view(json!([
            {"op":"define_layer","name":"Plot"},
            {"op":"define_lin","name":"Ticks","pieces":[12.1234,-0.375,0.,-1.,2.,-1.,3.,-1.5]},
            {"op":"set_layer_lin","name":"Plot","lin":"Ticks"},
            {"op":"set_layer_linetype","name":"Layer 0","linetype":"center"},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1200,0,0],[1200,1200,0]],
                "edges":[[0,1],[1,2],[2,0]],"faces":[[[0,1,2]]]},
                "attributes":{"edges":[{"edge":0,"layer":"Plot"},{"edge":2,"layer":"Plot"}]}}
        ]));
        assert_eq!(scene.line_patterns.len(), 1);
        let row = scene.line_patterns[0];
        assert_eq!(row[0], 12.1234f32 * 4.);
        assert_eq!(row[1], row[0] + 1.5);
        assert_eq!(row[2], row[1] + 1.);
        assert_eq!(scene.edges[0].custom_dash, [row[7].to_bits(), 0x8000_0000]);
        assert_eq!(scene.edges[2].custom_dash, scene.edges[0].custom_dash);
        assert_eq!(scene.edges[1].custom_dash, [0; 2]);
        assert_eq!(scene.edges[1].linetype, formo_api::LineType::Center);
        assert_eq!(super::super::Geometry::new(scene).line_patterns, vec![row]);
    }

    #[test]
    fn line_words_use_edge_visibility_for_ortho_and_perspective() {
        use super::super::{DisplayOptions, Geometry, Uniform, line_words};
        use bytemuck::Zeroable;
        let geometry = Geometry::new(view(json!([
            {"op":"define_layer","name":"Plot"},
            {"op":"define_lin","name":"Pipe","pieces":[6.,-8.,2.,-4.],"lettering":{"text":"GAS","size":2.5,"at":1}},
            {"op":"set_layer_lin","name":"Plot","lin":"Pipe"},
            {"op":"build_mesh","as":"route","mesh":{"points":[[0,0,0],[1000,0,0]],"edges":[[0,1]],"faces":[]}},
            {"op":"assign_layer","target":{"ref":"route"},"layer":"Plot"},
            {"op":"box","origin":[100,-300,500],"size":[800,600,500]}
        ])));
        assert_eq!(geometry.words.len(), 1);
        let display=DisplayOptions{edges:true,..Default::default()};
        let mut uniform=Uniform::zeroed();
        let mut ranges=Vec::new();
        for projection in [0.,1.] {
            uniform.edge_view[3]=projection;
            uniform.eye_and_fog_start=[0.5,0.,2.,0.];
            uniform.forward_and_fog_end=[0.,0.,-1.,0.];
            line_words::visible_ranges(&geometry,&uniform,display,&mut ranges);
            assert!(ranges.is_empty());
            uniform.eye_and_fog_start=[0.5,0.,-2.,0.];
            uniform.forward_and_fog_end=[0.,0.,1.,0.];
            line_words::visible_ranges(&geometry,&uniform,display,&mut ranges);
            assert_eq!(ranges.len(),1);
            uniform.eye_and_fog_start=[0.5,2.,0.,0.];
            uniform.forward_and_fog_end=[0.,-1.,0.,0.];
            line_words::visible_ranges(&geometry,&uniform,display,&mut ranges);
            assert!(ranges.is_empty());
        }
    }

    #[test]
    fn line_words_are_display_only_and_centered_on_the_real_gap() {
        for (end, length) in [
            ([2000, 0, 0], 2.0),
            ([-2000, 0, 0], 2.0),
            ([0, 0, 2000], 2.0),
            ([0, 2000, 0], 2.0),
            ([200, 0, 0], 0.2),
        ] {
            let scene = view(json!([
                {"op":"define_lin","name":"Pipe","pieces":[6.,-8.,2.,-4.],"lettering":{"text":"A水","size":2.5,"at":1}},
                {"op":"set_layer_lin","name":"Layer 0","lin":"Pipe"},
                {"op":"set_line_type_color","name":"Layer 0","rgb":[1.,0.,0.]},
                {"op":"build_mesh","mesh":{"points":[[0,0,0],end],"edges":[[0,1]],"faces":[]}}
            ]));
            assert_eq!(scene.edges.len(), 1);
            let g = super::super::Geometry::new(scene);
            assert_eq!(g.line_segments.len(), 1);
            assert_eq!(g.edges.len(), 1);
            assert_eq!(g.technical_lines.len(), g.word_vertices as usize);
            assert!(((g.bounds.max - g.bounds.min).length() - length).abs() < 1e-5);
            if length < 0.5 {
                assert_eq!(g.word_vertices, 0);
                continue;
            }
            assert!(g.word_vertices > 100);
            let axis = super::super::Vec3::from_array(end.map(|v| v as f32)).normalize();
            let mut spans = [(f32::INFINITY, f32::NEG_INFINITY); 2];
            for v in &g.technical_lines {
                let d = super::super::Vec3::from_array(v.point).dot(axis);
                let span = &mut spans[(d > 1.) as usize];
                span.0 = span.0.min(d);
                span.1 = span.1.max(d);
                assert_eq!(v.color_and_shade, [1., 0., 0., 1.]);
            }
            for (i, (min, max)) in spans.into_iter().enumerate() {
                assert!((0.5 * (min + max) - i as f32 - 0.5).abs() < 1e-4);
                assert!(max - min < 0.4);
            }
        }
    }

    #[test]
    fn model_line_switch_keeps_all_edges_and_layer_overrides() {
        let steps = json!([
            {"op":"define_layer","name":"Plot"},
            {"op":"define_lin","name":"Ticks","pieces":[3.,-1.,0.,-1.]},
            {"op":"set_layer_lin","name":"Plot","lin":"Ticks"},
            {"op":"set_layer_linetype","name":"Layer 0","linetype":"center"},
            {"op":"set_line_type_color","name":"Layer 0","rgb":[1.,0.,0.]},
            {"op":"set_line_type_color","name":"Plot","rgb":[0.5,0.25,1.]},
            {"op":"define_material","name":"Green","rgb":[0,255,0]},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1200,0,0],[1200,1200,0]],
                "edges":[[0,1],[1,2],[2,0]],"faces":[[[0,1,2]]]},
                "attributes":{"edges":[{"edge":0,"layer":"Plot","material":"Green"}]}}
        ]);
        let host = Projects::default();
        let mut doc = host.run(Job::New).unwrap();
        let mut apply = |steps: serde_json::Value| {
            let request = serde_json::from_value(json!({
                "version":1,"action":"apply","unit":"mm","base":doc.revision,"steps":steps
            }))
            .unwrap();
            doc = host
                .run(Job::Command {
                    session: doc.session.clone(),
                    request,
                })
                .unwrap();
            doc.mesh.take().unwrap()
        };
        let on = apply(steps);
        let off = apply(
            json!([{"op":"edit_scene","edit":{"kind":"modeling_aids","aids":{"model_linetypes":false}}}]),
        );
        assert_eq!(on.edges[0].material_color, Some([128, 64, 255]));
        assert_eq!(on.edges[1].material_color, Some([255, 0, 0]));
        assert_eq!(off.edges[0].material_color, Some([0, 255, 0]));
        assert_eq!(off.edges[1].material_color, None);
        assert_eq!(on.line_patterns.len(), 1);
        assert!(off.line_patterns.is_empty());
        assert_ne!(on.edges[0].custom_dash, [0; 2]);
        assert_eq!(on.edges[1].linetype, formo_api::LineType::Center);
        assert_eq!(on.edges.len(), off.edges.len());
        for (a, b) in on.edges.iter().zip(&off.edges) {
            assert_eq!(a.points, b.points);
            assert_eq!(a.source_edge, b.source_edge);
            assert_eq!(b.custom_dash, [0; 2]);
            assert!(b.linetype.continuous());
        }
    }

    #[test]
    fn painted_soft_seam_stays_a_model_edge_and_hidden_edges_stay_out() {
        let scene = view(json!([
            {"op":"define_material","name":"Red","rgb":[255,0,0]},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1200,0,0],[1200,1200,0],[0,1200,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]],
                "soft":[4],"hidden":[3]},
             "attributes":{"edges":[{"edge":0,"material":"Red"},{"edge":3,"material":"Red"},
                {"edge":4,"material":"Red"}]}}
        ]));
        assert_eq!(scene.triangles.len(), 2);
        assert_eq!(scene.edges.len(), 4);
        assert!(scene.edges[3].soft);
        let geometry = super::super::Geometry::new(scene);
        assert_eq!(geometry.technical_lines.len(), 0);
        assert_eq!(geometry.edges.len(), 4);
    }

    #[test]
    fn precise_paints_reach_front_back_swatches_and_edges_without_quantizing_the_file() {
        let host = Projects::default();
        let doc = host.run(Job::New).unwrap();
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"mm","base":doc.revision,
            "steps":[
                {"op":"define_material","name":"A","rgb":[255,0,0]},
                {"op":"define_material","name":"B","rgb":[0,0,255]},
                {"op":"build_mesh","mesh":{"points":[[0,0,0],[100,0,0],[0,100,0]],
                    "edges":[[0,1],[1,2],[2,0]],"faces":[[[0,1,2]]]},
                 "attributes":{"edges":[{"edge":0,"material":"A"}],
                    "faces":[{"face":0,"material":"A","back_material":"B"}]}}
            ]
        }))
        .unwrap();
        let sheet = host
            .run(Job::Command {
                session: doc.session,
                request,
            })
            .unwrap();
        assert_eq!(sheet.mesh.unwrap().triangles[0].material_rgba, None);
        let base = host
            .save(&sheet.session, sheet.revision.as_deref().unwrap(), None)
            .unwrap();
        let enriched = String::from_utf8(base)
            .unwrap()
            .replace(r#""color":[1.0,0.0,0.0]"#, r#""color":[0.3,0.5,0.7]"#)
            .replace(r#""color":[0.0,0.0,1.0]"#, r#""color":[0.4,0.31,0.99]"#);
        let opened = host
            .run(Job::Open {
                name: "精确色.fm".into(),
                bytes: enriched.clone().into_bytes(),
            })
            .unwrap();
        let view = opened.mesh.unwrap();
        let front = &view.triangles[0];
        assert_eq!(front.color, [76, 128, 178, 255]);
        assert_eq!(front.color, opened.materials[0].color);
        assert_eq!(front.material_rgba, Some([0.3, 0.5, 0.7, 1.0]));
        assert_eq!(view.edges[0].material_color, Some([76, 128, 178]));
        assert!(matches!(
            &front.back,
            Some(BackMaterial::Paint {
                color: [102, 79, 252, 255],
                material_rgba: Some([0.4, 0.31, 0.99, 1.0]),
                ..
            })
        ));
        let saved = host
            .save(&opened.session, opened.revision.as_deref().unwrap(), None)
            .unwrap();
        assert_eq!(saved, enriched.as_bytes());
    }

    #[test]
    fn opening_interior_pick_uses_original_face_and_refuses_ambiguous_geometry() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let scene = opening_scene(2);
        let id = scene.groups[0].clone();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Front);
        let pick = |scene| {
            let geometry = Geometry::new(scene);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(1.4, 0., 0.9)).unwrap(),
            };
            let sample = geometry
                .construction(cursor, ViewportTool::Rectangle(None))
                .unwrap();
            geometry.rectangle_target(cursor, sample)
        };
        assert!(
            matches!(pick(scene), PartitionTarget::Face { id: owner, face: 2, support }
            if owner == id && support == [0.,-1.,0.])
        );
        for variant in 0..3 {
            let mut twin = opening_scene(2);
            let other =
                [Some("other".to_owned()), None, Some(twin.groups[0].clone())][variant].clone();
            twin.triangles
                .extend(twin.triangles.clone().into_iter().map(|mut tri| {
                    tri.object = other.clone();
                    tri.source_face = Some(77);
                    tri
                }));
            assert_eq!(pick(twin), PartitionTarget::Blocked);
        }
        let mut locked = opening_scene(2);
        for t in &mut locked.triangles {
            t.object = None;
            t.source_face = None;
        }
        assert_eq!(pick(locked), PartitionTarget::Blocked);
    }

    fn direct_pick(
        steps: serde_json::Value,
        point: [f32; 3],
        height: f32,
        pixels: f32,
    ) -> Option<BoundaryPick> {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        let geometry = Geometry::new(view(steps));
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.target = Vec3::from(point);
        camera.target.z = 0.;
        camera.keep_height(height);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::from(point)).unwrap() + Vec2::new(pixels, 0.),
        };
        let hit = geometry.linked_hit(cursor, Default::default())?;
        geometry.linked_pick(cursor, &[], hit)
    }

    #[test]
    fn linked_view_interior_pick_on_a_short_wire_moves_both_ends() {
        let seed = json!([{"op":"linework","points":[[0,0,0],[1000,0,0]]}]);
        for height in [8., 1100. / 12.] {
            for (point, kind) in [([0.5, 0., 0.], "edge"), ([0., 0., 0.], "vertex")] {
                let Some(BoundaryPick::Linked(_, g)) = direct_pick(seed.clone(), point, height, 0.)
                else {
                    panic!("pick {point:?}, {height}")
                };
                assert_eq!(g.kind, kind, "{point:?} at {height}");
                assert_eq!(g.segments[0].1, [true, kind == "edge"]);
            }
        }
    }

    #[test]
    fn linked_view_coincident_wire_is_ambiguous_at_the_snap_not_only_under_the_pointer() {
        let line = json!({"op":"linework","points":[[1000,0,0],[2000,0,0]]});
        for offset in [0., 2., -2.] {
            let pick = direct_pick(json!([line, line]), [1.5, 0., 0.], 5., offset);
            assert!(pick.is_none(), "{offset} px {pick:?}");
        }
    }

    #[test]
    fn linked_view_nearer_long_edge_wins_over_midpoint_at_an_acute_junction() {
        for reverse in [false, true] {
            for separate in [true, false] {
                let ends = if reverse {
                    [[10000, 0, 0], [940, 342, 0]]
                } else {
                    [[940, 342, 0], [10000, 0, 0]]
                };
                let seed = if separate {
                    json!([{"op":"linework","points":[[0,0,0],ends[0]]},
                        {"op":"linework","points":[[0,0,0],ends[1]]}])
                } else {
                    json!([{"op":"linework","points":[ends[0],[0,0,0],ends[1]]}])
                };
                let Some(BoundaryPick::Linked(_, g)) =
                    direct_pick(seed, [0.5, 0., 0.], 1100. / 12., 0.)
                else {
                    panic!("missed long edge, reverse {reverse}, separate {separate}")
                };
                assert_eq!(g.kind, "edge");
                let (ends, _) = g
                    .segments
                    .iter()
                    .find(|(_, flags)| *flags == [true; 2])
                    .unwrap();
                assert!(ends.iter().any(|p| p[0] == 10.), "picked {ends:?}");
            }
        }
    }

    fn grid_pick(
        steps: serde_json::Value,
        point: [f32; 3],
        height: f32,
        selected: bool,
    ) -> Option<BoundaryPick> {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        let scene = view(steps);
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.target = Vec3::new(2.5, 2., 0.);
        camera.keep_height(height);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::from_array(point)).unwrap(),
        };
        geometry.boundary_pick(
            cursor,
            if selected {
                std::slice::from_ref(&id)
            } else {
                &[]
            },
        )
    }
    fn grid() -> serde_json::Value {
        let mut data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/inclined-grid.json"))
                .unwrap();
        data["steps"].take()
    }

    #[test]
    fn a_divider_grip_tracks_the_line_and_short_spans_do_not_drag_the_owner() {
        use super::super::Vec3;
        for selected in [false, true] {
            // The short middle span covers 15 pixels. Both endpoints are
            // in snap range even at the exact center of the edge.
            for height in [6., 1100. / 15.] {
                for y in [0.5, 1.5, 3.] {
                    let point = [2.5, y, y / 2.];
                    let Some(BoundaryPick::Edge(_, grip)) =
                        grid_pick(grid(), point, height, selected)
                    else {
                        panic!("lost divider at {point:?} height={height} selected={selected}")
                    };
                    assert!(grip.divider());
                    assert_eq!(grip.outward, Vec3::X);
                    assert!(
                        (grip.distance(Vec3::from_array(point) + Vec3::X * 0.35) - 0.35).abs()
                            < 1e-5
                    );
                    let mut ends = grip.line.moved(0.35);
                    ends.sort_by(|a, b| a.y.total_cmp(&b.y));
                    assert_eq!(ends, [Vec3::new(2.85, 0., 0.), Vec3::new(2.85, 4., 2.)]);
                    let mut locked = grid();
                    locked.as_array_mut().unwrap().push(json!({"op":"edit_topology","target":{"ref":"grid"},
                        "edit":{"kind":"set_attributes","attributes":{"faces":[{"face":8,"hidden":true}]}}}));
                    assert!(matches!(
                        grid_pick(locked, point, height, selected),
                        Some(BoundaryPick::Blocked)
                    ));
                }
            }
        }
    }

    #[test]
    fn a_shared_crossing_does_not_choose_one_of_the_two_dividers_or_drag_the_object() {
        for selected in [false, true] {
            assert!(matches!(
                grid_pick(grid(), [2.5, 1., 0.5], 6., selected),
                Some(BoundaryPick::Blocked)
            ));
        }
    }
    #[test]
    fn a_submillimeter_cover_in_the_same_mesh_cannot_expose_a_divider_from_far_away() {
        let mut steps = grid();
        let m = &mut steps[0]["mesh"];
        for p in m["points"].as_array_mut().unwrap() {
            p[2] = json!(0);
        }
        let at = [2.5, 1.5, 0.];
        assert!(matches!(
            grid_pick(steps.clone(), at, 40., true),
            Some(BoundaryPick::Edge(_, _))
        ));
        let m = &mut steps[0]["mesh"];
        m["points"].as_array_mut().unwrap().extend([
            json!([2000, 1100, 0.5]),
            json!([3000, 1100, 0.5]),
            json!([3000, 1900, 0.5]),
            json!([2000, 1900, 0.5]),
        ]);
        m["faces"]
            .as_array_mut()
            .unwrap()
            .push(json!([[16, 17, 18, 19]]));
        for selected in [false, true] {
            assert!(!matches!(
                grid_pick(steps.clone(), at, 40., selected),
                Some(BoundaryPick::Edge(_, _))
            ));
        }
    }

    #[test]
    fn a_nearer_face_on_the_same_wall_cannot_expose_a_recessed_grip() {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        for (depth, allowed) in [(0.0005, true), (-0.0005, false)] {
            let mut scene = opening_scene(4);
            let id = scene.groups[0].clone();
            // A separate part of this mesh projects over the right jamb.
            let surface = |y| Triangle {
                object: Some(id.clone()),
                native_face: true,
                source_face: Some(99),
                points: [[2., y, 0.9], [3.2, y, 0.9], [2.6, y, 2.2]],
                ..Default::default()
            };
            scene.triangles.push(surface(depth));
            let g = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Front);
            camera.keep_height(40.);
            let frame = camera.frame(rect, g.bounds);
            let cursor = CursorProjection {
                rect,
                frame,
                pointer: frame.screen(rect, Vec3::new(2.6, 0., 1.5)).unwrap(),
            };
            assert_eq!(
                matches!(
                    g.boundary_pick(cursor, std::slice::from_ref(&id)),
                    Some(BoundaryPick::Edge(..))
                ),
                allowed
            );
        }
    }

    #[test]
    fn opening_pick_matches_the_visible_skin_and_the_selected_hole() {
        use super::super::{
            BoundaryPick, Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3,
        };
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/two-windows.json")).unwrap();
        let scene = view(json!(data["steps"].as_array().unwrap()[..7]));
        let id = scene.groups[0].clone();
        let openings = &scene.edge_controls[&id];
        assert_eq!(openings.moves.len(), 8);
        assert!(!scene.partitions.contains_key(&id));
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
        let mut camera = Camera::default();
        let mut edges = std::collections::BTreeSet::new();
        for (side, y) in [(CubeFace::Front, 0.), (CubeFace::Back, 0.2)] {
            camera.look_at(side);
            let frame = camera.frame(rect, geometry.bounds);
            for (x, direction) in [(0.2, -1.), (1., 1.), (1.4, -1.), (2.9, 1.)] {
                let point = Vec3::new(x, y, 1.47);
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, point).unwrap(),
                };
                let Some(BoundaryPick::Edge(owner, grip)) = geometry.boundary_pick(cursor, &[])
                else {
                    panic!("no rim at {point:?}");
                };
                assert_eq!(owner, id);
                assert!(edges.insert(grip.edge), "reused edge at {point:?}");
                assert_eq!(grip.outward, Vec3::X * direction);
                assert!(Vec3::from_array(grip.anchor.position).distance(point) < 0.00005);
                assert!(
                    [
                        grip.line.points,
                        match grip.kind {
                            super::super::BoundaryKind::Opening(other) => other.points,
                            _ => panic!("expected an opening"),
                        }
                    ]
                    .iter()
                    .flatten()
                    .all(|p| (p.x - x).abs() < 0.00005)
                );
                assert!(
                    geometry
                        .boundary_pick(cursor, &["not-this-block".into()])
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn opening_preview_pairs_the_four_original_endpoints_on_an_incline() {
        use super::super::{
            BoundaryPick, Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3,
        };
        use formo_core::model::{Access, Document};
        let mut body: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/sloped-through.json"))
                .unwrap();
        let mut doc = Document::default();
        body["base"] = json!(doc.status().revision);
        body["action"] = json!("preview");
        let query = |doc: &mut Document, body: &serde_json::Value| {
            let reply = doc.execute_json(Access::OWNER, body.to_string().as_bytes());
            assert!(reply.error.is_none(), "{:?}", reply.error);
            json!(reply.results.last().unwrap())
        };
        let panel = query(&mut doc, &body)["items"][0]["face"].clone();
        let steps = body["steps"].as_array_mut().unwrap();
        steps.push(
            json!({"op":"edit_topology","target":{"ref":"panel"},"edit":{
                "kind":"pull_face","face":panel,"distance":-223.606798
            }}),
        );
        steps.push(json!({"op":"read_meshes","targets":[{"ref":"panel"}]}));
        let mut raw = query(&mut doc, &body)["definitions"][0].clone();
        for p in raw["points"].as_array_mut().unwrap() {
            for v in p.as_array_mut().unwrap() {
                *v = json!(v.as_f64().unwrap() * 1000.);
            }
        }
        for reverse in [false, true] {
            if reverse {
                let upper: Vec<_> = raw["points"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| (p[1].as_f64().unwrap() - 400.).abs() < 0.05)
                    .collect();
                for e in raw["edges"].as_array_mut().unwrap() {
                    if e.as_array()
                        .unwrap()
                        .iter()
                        .all(|i| upper[i.as_u64().unwrap() as usize])
                    {
                        e.as_array_mut().unwrap().reverse();
                    }
                }
            }
            let scene = view(json!([{"op":"build_mesh","mesh":raw}]));
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1300., 1000.));
            let mut camera = Camera::default();
            for (side, y, z) in [(CubeFace::Top, 0.4, 0.45), (CubeFace::Bottom, 0.5, 0.25)] {
                camera.look_at(side);
                let frame = camera.frame(rect, geometry.bounds);
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, Vec3::new(1.05, y, z)).unwrap(),
                };
                let Some(BoundaryPick::Edge(_, grip)) = geometry.boundary_pick(cursor, &[]) else {
                    panic!("no opening rim on {side:?}")
                };
                assert!(grip.outward.distance(Vec3::new(0., -2., -1.).normalize()) < 1e-6);
                let delta = grip.world_delta(1000.);
                assert!((delta[1] + 2000. / 5_f64.sqrt()).abs() < 1e-10);
                assert!((delta[2] + 1000. / 5_f64.sqrt()).abs() < 1e-10);
                let super::super::BoundaryKind::Opening(back) = grip.kind else {
                    panic!("expected an opening")
                };
                let moved = [grip.line, back].map(|l| l.moved(0.17 * 1.25_f32.sqrt()));
                for k in 0..2 {
                    assert!((moved[0][k].x - moved[1][k].x).abs() < 1e-6);
                    assert!((moved[0][k].distance(moved[1][k]) - 0.1 * 5_f32.sqrt()).abs() < 1e-6);
                    for p in [moved[0][k], moved[1][k]] {
                        let x = if p.x < 1. { 0.45 } else { 1.88 };
                        assert!(
                            p.distance(Vec3::new(x, 0.23, 0.365))
                                .min(p.distance(Vec3::new(x, 0.33, 0.165)))
                                < 1e-6
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn closed_shell_partitions_use_real_coplanar_neighbors_and_definition_layers() {
        let mut points = Vec::new();
        let mut faces = Vec::new();
        for (base, z) in [(0usize, 600), (16, 0)] {
            for i in 0..16 {
                let x = i % 4;
                let y = i / 4;
                points.push([1000 * x, 1000 * y, z]);
                if x < 3 && y < 3 {
                    let a = i + base;
                    let mut ring = [a, a + 1, a + 5, a + 4];
                    if base != 0 {
                        ring.reverse();
                    }
                    faces.push([ring]);
                }
            }
        }
        for [a, b] in [0, 1, 2, 3, 7, 11, 15, 14, 13, 12, 8, 4, 0]
            .windows(2)
            .map(|w| [w[0], w[1]])
        {
            faces.push([[b, a, a + 16, b + 16]]);
        }
        let build = json!({"op":"build_mesh","as":"grid","mesh":{"points":points,"edges":[[5,6]],"faces":faces}});
        let raised = json!({"op":"edit_topology","target":{"ref":"grid"},"edit":{"kind":"pull_face","face":4,"distance":100}});
        for steps in [vec![build.clone()], vec![build.clone(), raised]] {
            let scene = view(json!(steps));
            assert_eq!(scene.partitions[&scene.groups[0]].len(), 2);
            for tri in &scene.triangles {
                let f = tri.source_face.unwrap();
                assert_eq!(tri.region, [4, 13].contains(&f).then_some(f));
            }
        }
        for state in [json!({"locked":true}), json!({"visible":false})] {
            let mut lock = json!({"op":"set_layer_state","name":"seam"});
            lock.as_object_mut()
                .unwrap()
                .extend(state.as_object().unwrap().clone());
            let scene = view(json!([build,{"op":"define_layer","name":"seam"},
                {"op":"edit_topology","target":{"ref":"grid"},
                 "edit":{"kind":"set_attributes","attributes":{"edges":[{"edge":0,"layer":"seam"}]}}},
                lock]));
            assert!(scene.triangles.iter().all(|t| t.region.is_none()));
            assert!(scene.partitions.is_empty());
            assert!(scene.triangles.iter().any(|t| t.source_face == Some(4)));
        }
    }

    #[test]
    fn do_not_offer_a_pull_against_a_hidden_support_or_wall() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/inclined-grid.json"))
                .unwrap();
        let edit = |edit: serde_json::Value| json!({"op":"edit_topology","target":{"ref":"grid"},"edit":edit});
        for (lift, hidden, allowed) in [(false, 5, false), (true, 10, false), (true, 0, true)] {
            let mut steps = data["steps"].as_array().unwrap().clone();
            if lift {
                steps.push(edit(json!({"kind":"pull_face","face":4,"distance":250})));
            }
            steps.push(edit(json!({"kind":"set_attributes","attributes":{"faces":[{"face":hidden,"hidden":true}]}})));
            let scene = view(json!(steps));
            let centers: Vec<_> = scene
                .triangles
                .iter()
                .filter(|t| t.source_face == Some(4))
                .collect();
            assert!(!centers.is_empty());
            assert!(centers.iter().all(|t| t.region.is_some() == allowed));
        }
    }

    #[test]
    fn pull_hints_follow_both_seams_and_caps_but_never_their_walls() {
        use super::super::Geometry;
        let mut steps = vec![json!({"op":"rectangle","as":"sheet","size":[4000,3000]})];
        for x in [1000, 3000] {
            steps.push(json!({"op":"edit_topology","target":{"ref":"sheet"},
                "edit":{"kind":"inset_loop","face":0,"points":[[x-500,500,0],[x+500,500,0],[x,1500,0]]}}));
        }
        for count in 0..=2 {
            let scene = view(json!(steps));
            let id = scene.groups[0].clone();
            let geometry = Geometry::new(scene);
            // Initially the outside face can rise around both openings.
            // After either lift only the two independent caps can move.
            let available: &[u16] = if count == 0 { &[0, 1, 2] } else { &[1, 2] };
            for tri in &geometry.triangles {
                let face = tri.source_face.unwrap();
                assert_eq!(tri.region, available.contains(&face).then_some(face));
            }
            for i in 0..=2 {
                assert_eq!(
                    geometry.face_boundaries(&id, Some(i)).is_some(),
                    available.contains(&i)
                );
            }
            if count < 2 {
                steps.push(json!({"op":"edit_topology","target":{"ref":"sheet"},
                    "edit":{"kind":"pull_face","face":count+1,"distance":250}}));
            }
        }
    }

    #[test]
    fn box_tools_follow_the_visible_element_under_the_cursor_across_objects() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let block = json!({"op":"box","size":[2000,2000,1500]});
        let other = json!({"op":"box","origin":[3000,0,0],"size":[2000,2000,1500]});
        let shared = json!({"op":"box","as":"part","origin":[6000,0,0],"size":[2000,2000,1500]});
        let component = json!({"op":"make_component","target":{"ref":"part"}});
        for extra in [false, true] {
            let mut steps = vec![
                block.clone(),
                other.clone(),
                shared.clone(),
                component.clone(),
            ];
            if extra {
                steps.push(block.clone());
            }
            let scene = view(json!(steps));
            let ids = scene.groups.clone();
            let g = Geometry::new(scene);
            let mut camera = Camera {
                target: g.bounds.center(),
                ..Default::default()
            };
            camera.look_at(CubeFace::Top);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.));
            let frame = camera.frame(rect, g.bounds);
            let at = |x, y| CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(x, y, 1.5)).unwrap(),
            };
            let pick = |x| {
                let cursor = at(x, 1.);
                let hit = g.construction(cursor, ViewportTool::Extrude { face: None })?;
                let loops = g.pull_boundaries(hit)?;
                assert_eq!(hit.source.face?.source_face, Some(hit.region?));
                assert_eq!(loops.len(), 1);
                assert!(loops[0].iter().all(|p| p.z == 1.5));
                hit.object
            };
            assert_eq!(pick(1.), (!extra).then_some(ids[0].as_str()));
            assert_eq!(pick(4.), Some(ids[1].as_str()));
            assert_eq!(pick(7.), None);
            assert_eq!(pick(3.00005), None);
            for (cursor, kind) in [
                (at(4., 1.), "face"),
                (at(4., 0.), "edge"),
                (at(3., 0.), "vertex"),
            ] {
                let hit = g.linked_hit(cursor, Default::default()).unwrap();
                assert!(matches!(g.linked_pick(cursor, &ids[..1], hit),
                    Some(BoundaryPick::Linked(id, grip)) if id == ids[1] && grip.kind == kind));
                assert!(g.linked_pick(cursor, &ids[..2], hit).is_none());
            }
        }
    }

    #[test]
    fn locked_face_target_requires_one_front_owner_without_enabling_an_ordinary_pick() {
        use super::super::{CubeFace, Pos2, Rect, Vec2, Vec3, Viewport};
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(900.));
        for reversed in [false, true] {
            for z in [-250, 0, 250] {
                let mut shapes = [
                    json!({"op":"rectangle","as":"base","size":[4000,4000]}),
                    json!({"op":"rectangle","origin":[0,0,z],"size":[1000,1000]}),
                ];
                if reversed {
                    shapes.reverse();
                }
                let scene = view(json!([
                    shapes[0], shapes[1],
                    {"op":"make_component","target":{"ref":"base"}},
                    {"op":"edit_objects","targets":[{"ref":"base"}],
                     "edit":{"op":"set_locked","locked":true}}
                ]));
                let id = scene.edges.iter().find_map(|e| e.locked_owner.clone()).unwrap();
                let mut v = Viewport::empty_in(0, rect);
                v.set_scene(scene);
                v.camera.look_at(CubeFace::Top);
                let frame = v.camera.frame(rect, v.geometry.bounds);
                let at = |x| frame.screen(rect, Vec3::new(x, x, 0.)).unwrap();
                // Both triangles of the locked rectangle meet on this diagonal.
                assert_eq!(v.locked_face_target(at(2.)).as_ref(), Some(&id));
                assert!(v.geometry.pick(frame.ray(rect, at(2.))).is_none());
                assert_eq!(v.locked_face_target(at(0.5)), (z < 0).then_some(id));
            }
        }
    }

    #[test]
    fn push_pull_needs_one_visible_editable_profile_in_either_order() {
        use super::super::{
            CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, Viewport, ViewportTool,
        };
        let mut viewport = Viewport::empty(0);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 1000.));
        viewport.camera.look_at(CubeFace::Top);
        viewport.camera.target = Vec3::new(2., 2., 0.);
        for reversed in [false, true] {
            for z in [0., 0.5, -0.5] {
                let mut steps = [
                    json!({"op":"rectangle","size":[4000,4000]}),
                    json!({"op":"rectangle","origin":[0,0,z],"size":[1000,1000]}),
                ];
                if reversed {
                    steps.reverse();
                }
                let g = Geometry::new(view(json!(steps)));
                assert_eq!(g.face_outlines.len(), 2);
                let frame = viewport.camera.frame(rect, g.bounds);
                let at = |x| CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, Vec3::new(x, 0.5, 0.)).unwrap(),
                };
                let target = |x| {
                    g.construction(at(x), ViewportTool::Extrude { face: None })
                        .and_then(|hit| hit.object)
                };
                assert!(g.offset_reference(at(2.)).is_some());
                assert_eq!(g.offset_reference(at(0.25)).is_some(), z != 0.);
                let isolated = target(2.).unwrap();
                let overlap = target(0.25);
                if z == 0. {
                    assert!(overlap.is_none(), "unresolved overlap picked {overlap:?}");
                } else {
                    assert_eq!(overlap.unwrap() == isolated, z < 0.);
                }
            }
        }
    }

    fn inset_view(scene: RenderScene) -> (super::super::Viewport, String) {
        use super::super::{CubeFace, Geometry, Pos2, Rect, Vec2, Vec3, Viewport};
        let id = scene.groups[0].clone();
        let mut v = Viewport::empty(0);
        v.last_rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1000.));
        v.camera.look_at(CubeFace::Top);
        v.camera.target = Vec3::new(2., 2., 0.);
        v.camera.orthographic = true;
        v.geometry = std::sync::Arc::new(Geometry::new(scene));
        (v, id)
    }

    #[test]
    fn rotated_placed_sheet_picks_the_real_midpoint_and_keeps_the_entire_side_visible() {
        placed_rim(false, None);
    }

    #[test]
    fn rotated_placed_wall_can_touch_the_rim_without_covering_it() {
        placed_rim(true, None);
    }

    #[test]
    fn rotated_placed_narrow_cover_blocks_only_in_front_of_the_rim() {
        placed_rim(true, Some(100));
        placed_rim(true, Some(-1200));
    }

    fn placed_rim(wall: bool, cover: Option<i32>) {
        use super::super::{CursorProjection, Inference, SketchMode, Vec3, ViewportTool};
        let sheet = if wall {
            json!({"op":"build_mesh","as":"sheet","mesh":{
                "points":[[0,0,0],[6000,0,0],[6000,6000,0],[0,6000,0],[0,0,-1000],[6000,0,-1000]],
                "faces":[[[0,1,2,3]],[[1,0,4,5]]]
            }})
        } else {
            json!({"op":"rectangle","as":"sheet","size":[6000,6000]})
        };
        let turn = |target| json!({
            "op":"rotate","target":{"ref":target},"axis":"z","degrees":30,"pivot":[0,0,0]
        });
        let mut steps = vec![sheet, turn("sheet")];
        if let Some(z) = cover {
            // Intersect only the sight lines to x=3.30..3.31 m in local
            // coordinates, clear of both corners and the side's midpoint.
            steps.push(json!({"op":"rectangle","as":"cover","origin":[3300,-100,z],"size":[10,200]}));
            steps.push(turn("cover"));
        }
        let (v, id) = inset_view(view(json!(steps)));
        let source = v.copy_source(&id).unwrap();
        let (placement, _) = source.local_box();
        let world = |p| placement.transform_point(p);
        let corners = [[3.,0.,0.],[4.5,0.,0.],[4.5,1.,0.],[3.,1.,0.]].map(world);
        let preview = corners.map(|p| p.map(|x| f64::from(x as f32)));
        let rim = source.rotated_border(0, corners, preview, None).unwrap().unwrap();
        let g = &v.geometry;
        let rect = v.last_rect;
        let frame = v.camera.frame(rect, g.bounds);
        let pointer = frame.screen(rect, Vec3::from_array(corners[0].map(|x| x as f32))).unwrap();
        let cursor = CursorProjection { frame, rect, pointer };
        let tool = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle, start: None, second: None, segments: 12,
        };
        let hit = g.construction(cursor, tool).unwrap();
        assert!(matches!(hit.inference, Some(Inference::Midpoint)));
        let ordinal = hit.source.edge.unwrap().source_edge.unwrap();
        let edge = source.edge(usize::from(ordinal)).unwrap();
        let base = [[0.; 3], [6.,0.,0.]].map(world);
        assert!(edge == base || edge == [base[1], base[0]]);
        assert!(matches!(g.rotated_rectangle_target(cursor, hit),
            PartitionTarget::Border { owner: Some((ref owner, 0)), .. } if owner == &id));
        assert_eq!(v.visible_rotated_border(&id, 0, rim, 0), cover.is_none_or(|z| z < 0),
            "wall={wall}, cover={cover:?}, rim={rim:?}");
    }

    #[test]
    fn rotated_border_accepts_the_incident_return_but_not_an_outward_rectangle() {
        use super::super::{CubeFace, Vec3};
        let (mut v, id) = inset_view(opening_scene(2));
        v.camera.look_at(CubeFace::Front);
        v.camera.target = Vec3::new(2., 0., 1.5);
        let mut corners = [[1.,0.,0.],[3.,0.,0.],[3.,0.,2.],[1.,0.,2.]];
        // The sill belongs to both the front and the bottom. A strict
        // interior stroke must not silently acquire the new exception.
        assert!(!v.visible_rotated_inset(&id, 2, corners));
        for side in 0..4 {
            assert!(v.visible_rotated_border(&id, 2, corners, side), "side={side}");
            corners.rotate_right(1);
        }
        assert!(!v.visible_rotated_border(&id, 2, corners, 4));
        assert!(!v.visible_rotated_border(&id, 2, corners, 1));
        corners[2][2] = -0.25;
        corners[3][2] = -0.25;
        assert!(!v.visible_rotated_border(&id, 2, corners, 0));
    }

    #[test]
    fn rotated_border_requires_visible_endpoints_and_continuous_coverage() {
        let scene = view(json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[2000,0,0],[4000,0,0],[4000,4000,0],[0,4000,0]],
            "faces":[[[0,1,2,3,4]]]
        }}]));
        let (mut v, id) = inset_view(scene);
        let corners = [[1.,0.,0.],[3.,0.,0.],[3.,2.,0.],[1.,2.,0.]];
        assert!(v.visible_rotated_border(&id, 0, corners, 0));
        std::sync::Arc::get_mut(&mut v.geometry).unwrap().editable_sources.remove(&id);
        assert!(!v.visible_rotated_border(&id, 0, corners, 0));

        let mut scene = view(json!([
            {"op":"rectangle","as":"sheet","size":[4000,4000]},
            {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"inset_loop",
                "face":0,"points":[[1500,1500,0],[2500,1500,0],[2500,2500,0],[1500,2500,0]]}}
        ]));
        scene.triangles.retain(|t| t.source_face != Some(1));
        let (v, id) = inset_view(scene);
        assert!(!v.visible_rotated_border(&id, 0, corners, 0));
    }

    #[test]
    fn rotated_border_tests_the_entire_rim_for_same_owner_covers_and_pictures() {
        let corners = [[1.,0.,0.],[3.,0.,0.],[3.,2.,0.],[1.,2.,0.]];
        for picture in [false, true] {
            for z in [-100, 100] {
                let sheet = json!({"op":"rectangle","size":[4000,4000]});
                // A 10 mm cover crosses only the rim, away from both ends and its midpoint.
                let scene = if picture {
                    let mut scene = view(json!([sheet]));
                    let h = f64::from(z) * 0.001;
                    scene.reference_images.push(serde_json::from_value(json!({
                        "texture":"rim","opacity":1.,
                        "corners":[[1.3,-0.2,h],[1.31,-0.2,h],[1.31,0.2,h],[1.3,0.2,h]]
                    })).unwrap());
                    scene
                } else {
                    let mut scene = view(json!([sheet,{"op":"rectangle","origin":[1300,-200,z],"size":[10,400]}]));
                    for t in &mut scene.triangles {
                        if t.object.as_ref() == Some(&scene.groups[1]) {
                            t.object = Some(scene.groups[0].clone());
                            t.source_face = Some(7);
                        }
                    }
                    scene
                };
                let (mut v, id) = inset_view(scene);
                for parallel in [true, false] {
                    v.camera.orthographic = parallel;
                    assert_eq!(v.visible_rotated_border(&id, 0, corners, 0), z < 0,
                        "picture={picture}, z={z}, parallel={parallel}");
                }
            }
        }
    }

    #[test]
    fn rotated_inset_requires_a_real_face_not_a_reference_at_the_same_pixel() {
        use super::super::{CursorProjection, Inference, SketchMode, Vec3, ViewportTool};
        let scene = view(json!([{"op":"rectangle","size":[4000,4000]}]));
        let (mut v, id) = inset_view(scene);
        let g = &v.geometry;
        let rect = v.last_rect;
        let frame = v.camera.frame(rect, g.bounds);
        let cursor = CursorProjection {
            frame, rect, pointer: frame.screen(rect, Vec3::new(1., 1.5, 0.)).unwrap(),
        };
        let tool = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle, start: None, second: None, segments: 12,
        };
        let hit = g.construction(cursor, tool).unwrap();
        assert!(matches!(g.rotated_rectangle_target(cursor, hit),
            PartitionTarget::Face { id: ref owner, face: 0, .. } if owner == &id));
        for inference in [None, Some(Inference::GuidePoint), Some(Inference::GuideLine)] {
            let mut reference = hit;
            reference.inference = inference;
            assert_eq!(g.rotated_rectangle_target(cursor, reference), PartitionTarget::Free);
        }
        // The triangle may still have a source face when an edge layer is locked.
        std::sync::Arc::get_mut(&mut v.geometry).unwrap().editable_sources.remove(&id);
        let g = &v.geometry;
        let hit = g.construction(cursor, tool).unwrap();
        assert_eq!(g.rotated_rectangle_target(cursor, hit), PartitionTarget::Blocked);
        assert!(!v.visible_rotated_inset(&id, 0,
            [[1.,1.,0.],[3.,1.,0.],[3.,3.,0.],[1.,3.,0.]]));
    }

    #[test]
    fn rotated_inset_rechecks_the_closing_segment_for_narrow_covers_and_pictures() {
        let sheet = json!({"op":"rectangle","size":[4000,4000]});
        let corners = [[1.,1.,0.],[3.,1.,0.],[3.,3.,0.],[1.,3.,0.]];
        for picture in [false, true] {
            for z in [-100, 100] {
                // Cross only the final edge, clear of the corners and midpoint.
                let scene = if picture {
                    let mut scene = view(json!([sheet]));
                    let h = f64::from(z) * 0.001;
                    scene.reference_images.push(serde_json::from_value(json!({
                        "texture":"scan","opacity":1.,
                        "corners":[[0.8,1.3,h],[1.2,1.3,h],[1.2,1.31,h],[0.8,1.31,h]]
                    })).unwrap());
                    scene
                } else {
                    view(json!([sheet,{"op":"rectangle","origin":[800,1300,z],"size":[400,10]}]))
                };
                let (mut v, id) = inset_view(scene);
                for parallel in [true, false] {
                    v.camera.orthographic = parallel;
                    assert_eq!(v.visible_rotated_inset(&id, 0, corners), z < 0,
                        "picture={picture}, z={z}, parallel={parallel}");
                }
            }
        }
    }

    #[test]
    fn rotated_inset_cannot_bridge_a_hole_or_reuse_a_different_view() {
        use super::super::Vec3;
        let mut scene = view(json!([
            {"op":"rectangle","as":"sheet","size":[4000,4000]},
            {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"inset_loop",
                "face":0,"points":[[1500,1500,0],[2500,1500,0],[2500,2500,0],[1500,2500,0]]}}
        ]));
        scene.triangles.retain(|t| t.source_face != Some(1));
        let (mut v, id) = inset_view(scene);
        let clear = [[1.,1.,0.],[3.,1.,0.],[3.,3.,0.],[1.,3.,0.]];
        let crossing = [[1.,2.,0.],[3.,2.,0.],[3.,3.,0.],[1.,3.,0.]];
        assert!(v.visible_rotated_inset(&id, 0, clear));
        assert!(!v.visible_rotated_inset(&id, 0, crossing));
        assert!(!v.visible_rotated_inset(&id, 1, clear));
        v.camera.target = Vec3::splat(100.);
        assert!(!v.visible_rotated_inset(&id, 0, clear));
    }

    #[test]
    fn stroke_points_and_panel_picks_respect_visibility_and_the_original_face() {
        use super::super::{
            CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, Viewport, ViewportTool,
        };
        let sheet = json!({"op":"rectangle","as":"sheet","size":[4000,4000]});
        let inset = json!({"op":"edit_topology","target":{"ref":"sheet"},
            "edit":{"kind":"inset_loop","face":0,"points":[[1000,1000,0],[3000,1000,0],[3000,3000,0],[1000,3000,0]]}});
        let mut viewport = Viewport::empty(0);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 1000.));
        viewport.last_rect = rect;
        viewport.camera.look_at(CubeFace::Top);
        viewport.camera.target = Vec3::new(2., 2., 0.);
        for (cover, z) in [(false, 0), (true, 0), (true, 200)] {
            let mut steps = vec![sheet.clone(), inset.clone()];
            if cover {
                steps.push(json!({"op":"rectangle","origin":[1650,1650,z],"size":[700,700]}));
            }
            let scene = view(json!(steps));
            let id = scene.groups[0].clone();
            viewport.geometry = std::sync::Arc::new(Geometry::new(scene));
            let g = &viewport.geometry;
            let frame = viewport.camera.frame(rect, g.bounds);
            assert!(!viewport.visible_stroke_point(&id, 0, [2., 2., 0.]));
            assert!(!viewport.visible_stroke_point(&id, 1, [2., 1., 0.]));
            assert!(viewport.visible_stroke_point(&id, 1, [2., 1.4, 0.]));
            assert!(viewport.visible_stroke_point(&id, 0, [0.5, 1.4, 0.]));
            assert_eq!(viewport.visible_stroke_point(&id, 1, [2., 2., 0.]), !cover);
            for (y, visible) in [(1., false), (1.4, true), (2., !cover)] {
                let p = Vec3::new(2., y, 0.);
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, p).unwrap(),
                };
                let hit = g
                    .construction(cursor, ViewportTool::Extrude { face: None })
                    .unwrap();
                assert_eq!(
                    matches!(g.rectangle_target(cursor,hit),
                    PartitionTarget::Face{id:ref owner,face:1,..} if owner==&id),
                    visible
                );
            }
        }
    }

    #[test]
    fn opening_recess_center_remains_pickable_on_the_display_diagonal() {
        use super::super::{
            Camera, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/window-niche.json"))
                .unwrap();
        let mut steps = data["steps"].as_array().unwrap()[..6].to_vec();
        steps.push(json!({"op":"edit_topology","target":{"ref":"block"},
            "edit":{"kind":"pull_face","face":10,"distance":20}}));
        let mut occluder = view(json!(steps));
        for tri in &mut occluder.triangles {
            if tri.source_face == Some(10) {
                tri.source_face = None;
                tri.region = None;
                tri.object = None;
            } else if tri.source_face == Some(3) {
                tri.region = Some(3);
            }
        }
        let covered = Geometry::new(occluder);
        let scene = view(json!(steps));
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let camera = Camera {
            target: geometry.bounds.center(),
            ..Default::default()
        };
        for width in 840..1350 {
            let rect = Rect::from_min_size(
                Pos2::new(112., 141.),
                Vec2::new(width as f32, (width as f32) * 0.7),
            );
            let frame = camera.frame(rect, geometry.bounds);
            let center = Vec3::new(0.6, 0.06, 1.65);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, center).unwrap(),
            };
            let hit = geometry
                .construction(cursor, ViewportTool::Extrude { face: None })
                .expect("panel center");
            assert_eq!(
                hit.region,
                Some(10),
                "width {width} hit {:?}",
                hit.point.position
            );
            assert!(
                matches!(geometry.rectangle_target(cursor, hit),
                PartitionTarget::Face { id: owner, face: 10, .. } if owner == id),
                "width {width}"
            );
            let hole = frame.screen(rect, Vec3::new(2., 0., 1.65)).unwrap();
            assert!(geometry.surface(frame.ray(rect, hole)).is_none());
            let front = covered.surface(cursor.ray()).expect("front occluder");
            assert!(
                front.object.is_none() && front.region.is_none(),
                "through locked face at width {width}"
            );
            assert_eq!(
                covered.rectangle_target(cursor, front),
                PartitionTarget::Blocked
            );
        }
    }

    #[test]
    fn opening_near_miss_cannot_expand_a_face_or_reach_beyond_the_clip_plane() {
        use super::super::{Ray, Vec3};
        let tri = Triangle {
            native_face: true,
            source_face: Some(2),
            ..Default::default()
        };
        let vertices = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let pick = |x, limit| {
            Ray {
                eye_position: None,
                origin: Vec3::new(x, 0.5, 1.),
                direction: Vec3::NEG_Z,
                limit,
            }
            .face_distance(&tri, vertices, 0.)
        };
        assert_eq!(pick(0.5, 2.), Some(1.));
        assert_eq!(pick(0.49999, 0.99999), None);
        assert_eq!(pick(0.50001, 2.), None);
        assert_eq!(pick(-0.00001, 2.), None);
        assert_eq!(pick(f32::from_bits(0.5_f32.to_bits() + 1), 2.), None);
    }

    #[test]
    fn opening_a_large_authored_mesh_keeps_the_actual_panel_index() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        for expected in [255, 256, 258] {
            let mut points = vec![
                [0, 0, 0],
                [4000, 0, 0],
                [4000, 0, 3000],
                [0, 0, 3000],
                [0, 200, 0],
                [4000, 200, 0],
                [4000, 200, 3000],
                [0, 200, 3000],
            ];
            let mut faces = vec![
                vec![vec![0, 1, 2, 3]],
                vec![vec![5, 4, 7, 6]],
                vec![vec![1, 0, 4, 5]],
                vec![vec![1, 5, 6, 2]],
                vec![vec![3, 2, 6, 7]],
                vec![vec![3, 7, 4, 0]],
            ];
            while faces.len() < expected {
                let i = points.len();
                let x = 4100 + (i as i32 % 30) * 13;
                let z = (i as i32 / 30) * 40;
                points.extend([[x, 0, z], [x + 10, 0, z], [x, 0, z + 10]]);
                faces.push(vec![vec![i, i + 1, i + 2]]);
            }
            let scene = view(json!([
                {"op":"build_mesh","as":"block","mesh":{"points":points,"edges":[[0,1]],"faces":faces}},
                {"op":"edit_topology","target":{"ref":"block"},"edit":{"kind":"inset_rectangle","face":0,
                "corners":[[1000,0,900],[2200,0,2400]]}}
            ]));
            let id = scene.groups[0].clone();
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Front);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(1.5, 0., 1.5)).unwrap(),
            };
            let hit = geometry
                .construction(cursor, ViewportTool::Extrude { face: None })
                .unwrap();
            assert!(matches!(geometry.rectangle_target(cursor, hit),
                PartitionTarget::Face { id: owner, face, .. } if owner == id && face == expected));
            assert_eq!(hit.region.map(usize::from), Some(expected));
            assert_eq!(
                geometry.face_boundaries(&id, hit.region).unwrap()[0].len(),
                4
            );
        }
    }

    #[test]
    fn opening_click_on_a_subdivision_uses_the_same_face_on_both_sides() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Inference, Pos2, Rect, Vec2, Vec3,
            ViewportTool,
        };
        let scene = || {
            view(json!([
                {"op":"build_mesh","mesh":{"points":[[0,0,0],[1200,0,0],[4000,0,0],[4000,0,3000],[0,0,3000],[1200,200,0]],
                    "edges":[[1,5],[1,2],[1,0]],"faces":[[[0,1,2,3,4]]]}}
            ]))
        };
        let click = |data, x: f32| {
            let geometry = Geometry::new(data);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Front);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(x, 0., 0.)).unwrap(),
            };
            let hit = geometry
                .construction(cursor, ViewportTool::Rectangle(None))
                .unwrap();
            assert!(
                matches!(hit.inference, Some(Inference::Endpoint)),
                "endpoint {x}: {:?}",
                hit.point
            );
            geometry.rectangle_target(cursor, hit)
        };
        for reversed in [false, true] {
            let mut data = scene();
            if reversed {
                data.edges.reverse();
            }
            let r = click(data, 1.2);
            assert!(
                matches!(r, PartitionTarget::Border{owner:Some((_,0)),inward,..} if inward==Vec3::Z),
                "{r:?}"
            );
        }
        assert_eq!(click(scene(), 0.), PartitionTarget::Free);
        let mut covered = scene();
        let mut mask = covered.triangles[0].clone();
        mask.source_face = Some(10);
        mask.points = [
            [0., -0.00015, -0.5],
            [2.4, -0.00015, -0.5],
            [1.2, -0.00015, 1.],
        ];
        covered.triangles.push(mask);
        let hidden = click(covered, 1.2);
        let mut corner = scene();
        let mut diagonal = corner.edges[0].clone();
        diagonal.points = [[0., 0., 0.], [4., 0., 3.]];
        corner.edges.push(diagonal);
        let fan = click(corner, 0.);
        let mut coincident = Vec::new();
        for locked in [true, false] {
            for reversed in [true, false] {
                let mut scene = scene();
                let mut line = scene.edges[0].clone();
                line.points = [[1.2, 0., 0.], [1.2, 0.2, 0.3]];
                line.object = (!locked).then(|| "other".into());
                line.locked_owner = locked.then(|| "other".into());
                scene.edges.push(line);
                if reversed {
                    scene.edges.reverse();
                    for e in &mut scene.edges {
                        e.points.reverse();
                    }
                }
                coincident.push(click(scene, 1.2));
            }
        }
        assert!(
            hidden == PartitionTarget::Blocked
                && fan == PartitionTarget::Free
                && coincident.iter().all(|v| *v == PartitionTarget::Blocked),
            "hidden={hidden:?}, corner={fan:?}, other={coincident:?}"
        );

        let mut other = scene();
        let mut line = other
            .edges
            .iter()
            .find(|e| e.points.iter().all(|p| p[1] == 0. && p[2] == 0.))
            .unwrap()
            .clone();
        line.object = Some("other".into());
        other.edges.push(line);
        assert_eq!(click(other, 1.2), PartitionTarget::Blocked);
    }

    #[test]
    fn opening_rectangle_from_a_visible_border_can_divide_the_same_face() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Inference, Pos2, Rect, Vec2, Vec3,
            ViewportTool,
        };
        let scene = opening_scene(2);
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Front);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(1.4, 0., 0.)).unwrap(),
        };
        let hit = geometry
            .construction(cursor, ViewportTool::Rectangle(None))
            .unwrap();
        assert!(matches!(hit.inference, Some(Inference::Edge)));
        let picked = geometry.rectangle_target(cursor, hit);
        assert!(
            matches!(picked, PartitionTarget::Border{owner:Some((ref picked,2)),inward,..} if *picked==id && inward==Vec3::Z),
            "{picked:?} {:?}",
            hit.point
        );
    }

    #[test]
    fn opening_border_order_is_independent_of_loose_edges_and_large_world_offsets() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Inference, Pos2, Rect, Vec2, Vec3,
            ViewportTool,
        };
        let pick = |scene, x, z| {
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 900.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Front);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(x, 0., z)).unwrap(),
            };
            let hit = geometry
                .construction(cursor, ViewportTool::Rectangle(None))
                .unwrap();
            assert!(
                matches!(hit.inference, Some(Inference::Edge | Inference::Midpoint)),
                "expected border, got {:?}",
                hit.point
            );
            geometry.rectangle_target(cursor, hit)
        };
        for at in [0, 4096] {
            let mut scene = opening_scene(2);
            for t in &mut scene.triangles {
                for p in &mut t.points {
                    p[2] += at as f32;
                }
            }
            for e in &mut scene.edges {
                for p in &mut e.points {
                    p[2] += at as f32;
                }
            }
            let hit = pick(scene, 2., at as f32);
            assert!(
                matches!(hit, PartitionTarget::Border { owner: Some(_), .. }),
                "at {at} got {hit:?}"
            );
        }
        for locked in [false, true] {
            for first in [false, true] {
                let mut scene = opening_scene(2);
                let mut extra = scene
                    .edges
                    .iter()
                    .find(|e| e.points.iter().all(|p| p[1] == 0. && p[2] == 0.))
                    .unwrap()
                    .clone();
                extra.object = (!locked).then(|| "loose".to_string());
                extra.locked_owner = locked.then(|| "loose".to_string());
                let i = if first { 0 } else { scene.edges.len() };
                scene.edges.insert(i, extra);
                assert_eq!(pick(scene, 1.4, 0.), PartitionTarget::Blocked);
            }
        }
        let mut locked = opening_scene(2);
        for e in &mut locked.edges {
            e.locked_owner = e.object.take();
            e.source_edge = None;
        }
        for t in &mut locked.triangles {
            t.object = None;
            t.source_face = None;
        }
        let reference = pick(locked, 1.4, 0.);
        assert!(
            matches!(reference, PartitionTarget::Border { owner: None, .. }),
            "{reference:?}"
        );
    }

    #[test]
    fn pull_starts_inside_the_original_outline_away_from_both_sides_of_a_seam() {
        use super::super::Geometry;
        for slope in [0, 1500] {
            let z = slope / 6;
            let scene = view(json!([
                {"op":"build_mesh","as":"sheet","mesh":{
                    "points":[[0,0,0],[4000,0,0],[4000,3000,slope],[0,3000,slope]],
                    "faces":[[[0,1,2,3]]]}},
                {"op":"edit_topology","target":{"ref":"sheet"},"edit":{"kind":"inset_loop","face":0,
                    "points":[[500,500,z],[1500,500,z],[1000,1500,3*z]]}}
            ]));
            let id = scene.groups[0].clone();
            let graph = Geometry::new(scene);
            for dy in [-0.0002, -0.00005, 0.0, 0.00005, 0.0002] {
                let y: f32 = 0.5 + dy;
                let p = [1., y, y * slope as f32 / 3000.];
                let face = u16::from(dy > 0.);
                assert_eq!(graph.pull_interior(&id, face, p), dy.abs() > 0.0001);
            }
        }
    }

    #[test]
    fn a_pull_on_another_surface_must_not_snap_to_the_pending_reveal_depth() {
        use super::super::{
            Camera, ConstructionPoint, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3,
        };
        let mut base: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/free-window.json")).unwrap();
        let steps = base["steps"].as_array_mut().unwrap();
        steps.truncate(3);
        let initial = opening_scene(3);
        let side = initial
            .triangles
            .iter()
            .find(|t| t.points.iter().all(|p| p[0] == 4.))
            .unwrap()
            .source_face
            .unwrap();
        steps.push(json!({"op":"edit_topology","target":{"ref":"block"},
            "edit":{"kind":"inset_loop","face":side,"points":[[4000,50,1000],[4000,150,1000],[4000,100,1600]]}}));
        let (scene, probe) = view_with_probe(json!(steps));
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let parts = &geometry.partitions[&id];
        let (&other, _) = parts.iter().find(|(_, loops)| loops[0].len() == 3).unwrap();
        let (_, rect) = parts.iter().find(|(_, loops)| loops[0].len() == 4).unwrap();
        assert_eq!(rect.len(), 1);
        assert_eq!(
            geometry.face_boundaries(&id, Some(other as u16)).unwrap()[0].len(),
            3
        );
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
        let frame = Camera::default().frame(rect, geometry.bounds);
        let start = ConstructionPoint {
            position: [4., 0.1, 1.3],
            normal: [1., 0., 0.],
        };
        // Close enough for the window stop to capture the pointer if it
        // were incorrectly offered on this unrelated triangular region.
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(3.8, 0.1, 1.3)).unwrap(),
        };
        let (_, stop) = geometry
            .extrusion_height(
                cursor,
                super::super::PullPreview {
                    object: &id,
                    region: Some(other as u16),
                    start,
                    stop: probe(&id, other).stop,
                    levels: &[],
                },
                Default::default(),
            )
            .unwrap();
        assert!(
            !stop.is_some_and(|s| matches!(
                s.inference,
                Some(super::super::Inference::Intersection)
            ) && s.object.is_none()),
            "borrowed the depth of a different panel"
        );
    }

    #[test]
    fn probe_uses_current_permissions_for_every_existing_reveal() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/free-window.json")).unwrap();
        let mut seed = data["steps"].as_array().unwrap()[..4].to_vec();
        seed[3]["edit"]["distance"] = json!(-120);
        let (scene, probe) = view_with_probe(json!(seed));
        let id = &scene.groups[0];
        let cap = *scene.partitions[id].keys().next().unwrap();
        let stop = probe(id, cap).stop.unwrap();
        assert!((stop.depth_m - 0.08).abs() < 1e-6);
        let restrict = |attributes: serde_json::Value| {
            json!({"op":"edit_topology","target":{"ref":"block"},
            "edit":{"kind":"set_attributes","attributes":attributes}})
        };
        for restrictions in [
            vec![restrict(json!({"faces":[{"face":8,"hidden":true}]}))],
            vec![
                json!({"op":"define_layer","name":"Rim"}),
                restrict(json!({"edges":[{"edge":13,"layer":"Rim"}]})),
                json!({"op":"set_layer_state","name":"Rim","locked":true}),
            ],
        ] {
            let mut steps = seed.clone();
            steps.extend(restrictions);
            let (scene, probe) = view_with_probe(json!(steps));
            let id = &scene.groups[0];
            assert!(probe(id, cap).stop.is_none());
        }
    }

    #[test]
    fn pull_level_follows_a_visible_original_face_on_an_axial_view() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, PullPreview, Rect, Vec2, Vec3,
            ViewportTool,
        };
        let steps = json!([
            {"op":"build_mesh","as":"pair","mesh":{
                "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
                "faces":[[[0,1,4,3]],[[1,2,5,4]]]}},
            {"op":"edit_topology","target":{"ref":"pair"},"edit":{"kind":"pull_face","face":0,"distance":250}},
            {"op":"edit_topology","target":{"ref":"pair"},"edit":{"kind":"pull_face","face":1,"distance":450}}
        ]);
        let (scene, probe) = view_with_probe(steps.clone());
        let id = scene.groups[0].clone();
        let g = Geometry::new(scene);
        let mut camera = Camera {
            target: g.bounds.center(),
            orthographic: true,
            ..Default::default()
        };
        camera.look_at(CubeFace::Top);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.));
        let frame = camera.frame(rect, g.bounds);
        let cursor = |x, z| CursorProjection {
            rect,
            frame,
            pointer: frame.screen(rect, Vec3::new(x, 0.5, z)).unwrap(),
        };
        for (a, b) in [
            (cursor(0.5, 0.25), cursor(1.5, 0.45)),
            (cursor(1.5, 0.45), cursor(0.5, 0.25)),
        ] {
            let start = g
                .construction(a, ViewportTool::Extrude { face: None })
                .unwrap();
            let hint = probe(&id, usize::from(start.region.unwrap()));
            let [level] = hint.levels.as_slice() else {
                panic!("missing match")
            };
            let pick = PullPreview {
                object: &id,
                region: start.region,
                start: start.point,
                stop: hint.stop,
                levels: &hint.levels,
            };
            let (height, hit) = g.extrusion_height(b, pick, Default::default()).unwrap();
            assert_eq!(height, level.distance_m);
            assert_eq!(
                hit.unwrap().source.face.unwrap().source_face,
                Some(level.face as u16)
            );
            assert!((height - if a.pointer.x < b.pointer.x { 0.2 } else { -0.2 }).abs() < 1e-7);
            assert!(g.extrusion_height(a, pick, Default::default()).is_none());
            assert!(
                g.extrusion_height(
                    b,
                    PullPreview {
                        levels: &[],
                        ..pick
                    },
                    Default::default()
                )
                .is_none()
            );

            // Another surface at the same depth consumes the cursor.
            let mut twin = view(steps.clone());
            // The fixture creates a new document. Use its actual occurrence.
            let twin_id = twin.groups[0].clone();
            let copies = twin
                .triangles
                .iter()
                .filter(|t| t.source_face == Some(level.face as u16))
                .cloned()
                .map(|mut t| {
                    t.source_face = Some(97);
                    t
                })
                .collect::<Vec<_>>();
            twin.triangles.extend(copies);
            assert!(
                Geometry::new(twin)
                    .extrusion_height(
                        b,
                        PullPreview {
                            object: &twin_id,
                            ..pick
                        },
                        Default::default()
                    )
                    .is_none()
            );
        }
    }

    #[test]
    fn opening_panel_snaps_at_back_only_and_supplies_the_real_border() {
        use super::super::{
            Camera, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/free-window.json")).unwrap();
        let (scene, probe) = view_with_probe(json!(data["steps"].as_array().unwrap()[..3]));
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1100.));
        let frame = Camera::default().frame(rect, geometry.bounds);
        let cursor = |x, y| CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(x, y, 1.5)).unwrap(),
        };
        let c = cursor(2., 0.);
        let tool = ViewportTool::Extrude { face: None };
        let hit = geometry.construction(c, tool).unwrap();
        assert_eq!(hit.region, Some(6));
        assert_eq!(
            geometry.face_boundaries(&id, hit.region).unwrap()[0].len(),
            4
        );
        assert_eq!(
            geometry
                .construction(cursor(0.75, 0.), tool)
                .unwrap()
                .region,
            None
        );
        let pick = super::super::PullPreview {
            object: &id,
            region: hit.region,
            start: hit.point,
            stop: probe(&id, usize::from(hit.region.unwrap())).stop,
            levels: &[],
        };
        let (distance, reference) = geometry
            .extrusion_height(cursor(2., 0.2), pick, Default::default())
            .unwrap();
        assert!((distance + 0.2).abs() < 1e-7);
        assert!((reference.unwrap().point.position[1] - 0.2).abs() < 1e-5);
        let (at_start, _) = geometry
            .extrusion_height(c, pick, Default::default())
            .unwrap();
        assert!(at_start.abs() < 0.00005);
    }

    fn common_visible_cut(
        scene: RenderScene,
        camera: super::super::Camera,
        a: super::super::Vec3,
        b: super::super::Vec3,
        offset: f32,
    ) -> bool {
        use super::super::{CursorProjection, Geometry, Pos2, Rect, Vec2, ViewportTool};
        let id = scene.groups[0].clone();
        let g = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 900.));
        let frame = camera.frame(rect, g.bounds);
        let pick = |p, start: Option<super::super::ConstructionPoint>, dy| {
            let mut pointer = frame.screen(rect, p)?;
            pointer.y += dy;
            let cursor = CursorProjection {
                frame,
                rect,
                pointer,
            };
            let hit = g.construction(
                cursor,
                ViewportTool::Line {
                    start,
                    close: None,
                    outline: &[],
                    divide: start.map(|_| crate::viewport::LineDivision::Explicit(&id)),
                },
            )?;
            let bound = g.cut_feature(
                cursor,
                hit,
                std::slice::from_ref(&id),
                false,
                start.map(|a| a.position),
            )?;
            Some((hit.point, bound.visible))
        };
        let Some((start, first)) = pick(a, None, offset) else {
            return false;
        };
        let Some((end, second)) = pick(b, Some(start), 0.) else {
            return false;
        };
        let at = |v: super::super::ConstructionPoint, p| {
            super::super::Vec3::from_array(v.position).distance(p) < 0.00005
        };
        at(start, a) && at(end, b) && !first.is_disjoint(&second)
    }

    #[test]
    fn a_vertex_only_touch_is_not_a_traversed_face() {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/inclined-grid.json"))
                .unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 860.));
        for parallel in [true, false] {
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            camera.orthographic = parallel;
            camera.target = Vec3::new(2.5, 2., 1.);
            let mut seed = fixture["steps"].clone();
            for cover in [false, true] {
                if cover {
                    seed.as_array_mut()
                        .unwrap()
                        .push(json!({"op":"rectangle","size":[600,600],
                    "origin":[2200,1700,1800]}));
                }
                let scene = view(seed.clone());
                let id = scene.groups[0].clone();
                let g = Geometry::new(scene);
                let frame = camera.frame(rect, g.bounds);
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: rect.center(),
                };
                let [a, b] = [Vec3::ZERO, Vec3::new(5., 4., 2.)];
                assert_eq!(
                    g.stroke_faces(cursor, &id, a, b),
                    (!cover).then_some(vec![0, 4, 8])
                );
                assert_eq!(
                    g.stroke_faces(cursor, &id, b, a),
                    (!cover).then_some(vec![8, 4, 0])
                );
            }
        }
    }

    #[test]
    fn cut_across_requires_visible_contact_on_every_original_seam() {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../examples/model/span-panels.json")).unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 900.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.orthographic = true;
        camera.target = Vec3::new(3., 1.5, 0.75);
        let path = |steps, reverse| {
            let scene = view(steps);
            let id = scene.groups[0].clone();
            let g = Geometry::new(scene);
            let frame = camera.frame(rect, g.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: rect.center(),
            };
            let mut segment = [Vec3::new(0., 1.5, 0.75), Vec3::new(6., 1.5, 0.75)];
            if reverse {
                segment.reverse();
            }
            g.stroke_faces(cursor, &id, segment[0], segment[1])
        };
        let base = &fixture["steps"];
        assert_eq!(path(base.clone(), false), Some(vec![0, 1, 2]));
        assert_eq!(path(base.clone(), true), Some(vec![2, 1, 0]));
        for x in [2000, 4000, 3100, 0, 6000] {
            let mut masked = base.clone();
            masked
                .as_array_mut()
                .unwrap()
                .push(json!({"op":"rectangle","size":[50,400],
                "origin":[x-25,1300,2500]}));
            assert_eq!(path(masked, false), None, "occluder at {x}");
        }
    }

    #[test]
    fn cut_checks_only_the_part_of_a_segment_over_each_triangle() {
        use super::super::{Camera, CubeFace, Vec3};
        let scene = view(json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[5000,0,0],[5000,4000,0.14],[0,4000,0]],
            "faces":[[[0,1,2,3]]]}}]));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.target = Vec3::new(2.5, 2., 0.);
        assert!(common_visible_cut(
            scene,
            camera,
            Vec3::new(0., 2., 0.),
            Vec3::new(5., 2., 0.00007),
            0.
        ));
    }

    #[test]
    fn cut_never_joins_two_silhouettes_through_an_occluded_bottom() {
        use super::super::{Camera, Vec3};
        for pitch in [0.5, -0.5] {
            let scene = view(json!([{"op":"rectangle","size":[4000,3000],"as":"slab"},
                {"op":"extrude","target":{"ref":"slab"},"height":2000}]));
            let camera = Camera {
                pitch,
                orthographic: true,
                target: Vec3::new(2., 1.5, 1.),
                ..Camera::default()
            };
            let bound = common_visible_cut(
                scene,
                camera,
                Vec3::new(2., 0., 0.),
                Vec3::new(4., 1.5, 0.),
                1.,
            );
            assert_eq!(bound, pitch < 0., "pitch {pitch}");
        }
    }

    #[test]
    fn cut_on_a_slope_does_not_depend_on_the_first_pixels_ground_plane() {
        use super::super::{Camera, CubeFace, Vec3};
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/data/standalone/sloped-section.json"
        ))
        .unwrap();
        for dy in [-2., 2.] {
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            camera.target = Vec3::new(2., 1.5, 0.);
            let scene = view(fixture["steps"].clone());
            assert!(
                common_visible_cut(
                    scene,
                    camera,
                    Vec3::new(2., 0., 0.),
                    Vec3::new(2., 3., 1.5),
                    dy
                ),
                "offset {dy}"
            );
        }
    }

    #[test]
    fn cut_rejects_ambiguous_parallel_edges_in_either_order() {
        use super::super::{Camera, CubeFace, Vec3};
        for flip in [false, true] {
            let mut scene = view(json!([{"op":"build_mesh","mesh":{
                "points":[[0,0,0],[4000,0,0],[4000,2000,0],[0,2000,0],[700,0.075,0],[3300,0.075,0]],
                "edges":[[4,5],[0,1]],"faces":[[[0,1,2,3]]]}}]));
            if flip {
                scene.edges.reverse();
            }
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            camera.target = Vec3::new(2., 1., 0.);
            assert!(
                !common_visible_cut(
                    scene,
                    camera,
                    Vec3::new(2., 0., 0.),
                    Vec3::new(2., 2., 0.),
                    0.
                ),
                "order {flip}"
            );
        }
    }

    #[test]
    fn cut_a_visible_slope_at_an_existing_vertex_and_a_shared_eave() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let steps: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/data/standalone/sloped-section.json"
        ))
        .unwrap();
        for turn in [false, true] {
            let mut input = steps["steps"].clone();
            if turn {
                input[0]["mesh"]["faces"].as_array_mut().unwrap().reverse();
                for e in input[0]["mesh"]["edges"].as_array_mut().unwrap() {
                    e.as_array_mut().unwrap().reverse();
                }
            }
            let scene = view(input);
            let id = scene.groups[0].clone();
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1024., 768.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            let frame = camera.frame(rect, geometry.bounds);
            for p in [
                Vec3::ZERO,
                Vec3::new(2., 0., 0.),
                Vec3::new(4., 1.5, 0.75),
                Vec3::new(2., 3., 1.5),
            ] {
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, p).unwrap(),
                };
                let hit = geometry
                    .construction(
                        cursor,
                        ViewportTool::Line {
                            outline: &[],
                            divide: None,
                            start: None,
                            close: None,
                        },
                    )
                    .unwrap();
                let pick =
                    geometry.cut_feature(cursor, hit, std::slice::from_ref(&id), false, None);
                assert_eq!(
                    pick.unwrap().visible,
                    [usize::from(!turn)].into_iter().collect(),
                    "slope at {p:?}"
                );
            }
        }
    }

    #[test]
    fn cut_requires_the_outer_loop_and_accepts_axis_crossings_on_it() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, ModelAxis, Pos2, Rect, Vec2, Vec3,
            ViewportTool,
        };
        use formo_api::SnapFeature;
        let scene = view(json!([{"op":"build_mesh","mesh":{"points":[
            [0,0,0],[4000,0,0],[4000,3000,0],[0,3000,0],
            [1000,1000,0],[1000,2000,0],[2000,2000,0],[2000,1000,0]],
            "faces":[[[0,1,2,3],[4,5,6,7]]]}}]));
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = |x, y| CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(x, y, 0.)).unwrap(),
        };
        let line = ViewportTool::Line {
            outline: &[],
            divide: None,
            start: None,
            close: None,
        };
        let selected = std::slice::from_ref(&id);
        let bottom = cursor(3., 0.);
        let start = geometry.construction(bottom, line).unwrap();
        assert_eq!(
            geometry
                .cut_feature(bottom, start, selected, false, None)
                .map(|p| p.kind),
            Some(SnapFeature::Edge)
        );
        assert!(
            geometry
                .cut_feature(bottom, start, &[], false, None)
                .is_none()
        );
        assert!(
            geometry
                .cut_feature(bottom, start, &[id.clone(), "other".into()], false, None)
                .is_none()
        );
        let hole = cursor(1.5, 1.);
        let hit = geometry.construction(hole, line).unwrap();
        assert!(
            geometry
                .cut_feature(hole, hit, selected, false, None)
                .is_none(),
            "hole accepted as starting boundary"
        );
        let top = cursor(3., 3.);
        let locked = geometry.locked_point(top, start.point, None, ModelAxis::Y);
        assert!(locked.object.is_none());
        assert_eq!(
            geometry
                .cut_feature(top, locked, selected, true, None)
                .map(|p| p.kind),
            Some(SnapFeature::Edge)
        );
    }

    #[test]
    fn cut_rejects_other_owners_and_hidden_or_overlapping_boundaries() {
        use super::super::{
            Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3, ViewportTool,
        };
        let floor = json!({"op":"rectangle","size":[4000,3000]});
        for other in [
            floor.clone(),
            json!({"op":"linework","points":[[1000,0,0],[3000,0,0]]}),
            json!({"op":"rectangle","size":[5000,5000],"origin":[-500,-500,0]}),
            json!({"op":"rectangle","size":[5000,5000],"origin":[-500,-500,100]}),
        ] {
            let scene = view(json!([floor, other]));
            let id = scene.groups[0].clone();
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, Vec3::new(2., 0., 0.)).unwrap(),
            };
            let hit = geometry
                .construction(
                    cursor,
                    ViewportTool::Line {
                        outline: &[],
                        divide: None,
                        start: None,
                        close: None,
                    },
                )
                .unwrap();
            assert!(
                geometry
                    .cut_feature(cursor, hit, &[id], false, None)
                    .is_none(),
                "occluded or ambiguous hit: {other}"
            );
        }
    }

    #[test]
    fn offset_picks_one_painted_explicit_face_but_no_loose_edges_or_instances() {
        use super::super::{Camera, CubeFace, CursorProjection, Geometry, Pos2, Rect, Vec2, Vec3};
        let points = [[0, 0, 0], [4000, 0, 0], [4000, 3000, 0], [0, 3000, 0]];
        let panel = json!({"op":"build_mesh","as":"panel","mesh":{"points":points,
            "faces":[[[0,1,2,3]]]},"attributes":{"faces":[{"face":0,"material":"Brick"}]}});
        let paint = json!({"op":"define_material","name":"Brick","rgb":[199,102,61]});
        let scene = view(json!([paint, panel]));
        let id = scene.groups[0].clone();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(2., 0.1, 0.)).unwrap(),
        };
        assert_eq!(geometry.offset_reference(cursor).unwrap().0, id);
        let component =
            view(json!([paint, panel, {"op":"make_component","target":{"ref":"panel"}}]));
        assert!(component.face_outlines.is_empty());
        let loose = view(
            json!([{"op":"build_mesh","mesh":{"points":points,"edges":[[0,2]],
            "faces":[[[0,1,2,3]]]}}]),
        );
        assert!(loose.face_outlines.is_empty());
    }

    #[test]
    fn a_visible_outline_cannot_select_the_face_behind_it() {
        use super::super::{
            Camera, CubeFace, CursorProjection, EdgePick, Geometry, Pos2, Rect, Vec2, Vec3,
        };
        for (layer_hidden, locked) in [(true, false), (false, false), (true, true)] {
            let attr = if layer_hidden {
                json!({"face":0,"layer":"skin"})
            } else {
                json!({"face":0,"hidden":true})
            };
            let scene = view(json!([
                {"op":"rectangle","size":[4000,4000],"origin":[-1500,-1500,-500]},
                {"op":"define_layer","name":"outline"},
                {"op":"define_layer","name":"skin"},
                {"op":"activate_layer","name":"outline"},
                {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                    "faces":[[[0,1,2,3]]]},"attributes":{"faces":[attr]}},
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"set_layer_state","name":"skin","visible":false},
                {"op":"set_layer_state","name":"outline","locked":locked}
            ]));
            assert_eq!(scene.triangles.len(), 2);
            let back = scene.groups[0].clone();
            let outline = scene.groups.get(1).cloned();
            assert_eq!(outline.is_none(), locked);
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.));
            let mut camera = Camera::default();
            camera.look_at(CubeFace::Top);
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = |p| CursorProjection {
                frame,
                rect,
                pointer: frame.screen(rect, p).unwrap(),
            };
            let edge = cursor(Vec3::new(0.5, 0., 0.));
            assert_eq!(geometry.pick(edge.ray()).as_ref(), Some(&back));
            let hit = geometry.edge_at(edge, EdgePick::Snap(None)).unwrap();
            assert!(hit.edge.id.is_none());
            assert_eq!(hit.edge.selection_id(), outline);
            assert_eq!(geometry.pick_target(Some(edge), Some(edge.ray())), outline);
            let inside = cursor(Vec3::new(0.5, 0.5, 0.));
            assert_eq!(
                geometry.pick_target(Some(inside), Some(inside.ray())),
                Some(back.clone())
            );
            let mut viewport = super::super::Viewport::empty_in(1, rect);
            viewport.geometry = std::sync::Arc::new(geometry);
            let plugin_hit = |cursor| viewport.tool_pointer(cursor, None).hit.map(|p| p.key);
            assert_eq!(plugin_hit(edge), outline);
            assert_eq!(plugin_hit(inside), Some(back));
        }
    }

    #[test]
    fn only_editable_roots_are_selection_targets_and_lines_are_not_loose_edges() {
        let scene = view(json!([
            {"op":"define_layer","name":"frozen"},
            {"op":"activate_layer","name":"frozen"},
            {"op":"box","size":[1000,2000,3000]},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"set_layer_state","name":"frozen","locked":true},
            {"op":"linework","points":[[0,0,0],[100,0,0]]}
        ]));
        assert_eq!(scene.groups.len(), 1);
        assert_eq!((scene.triangles.len(), scene.edges.len()), (12, 13));
        assert!(scene.triangles.iter().all(|t| t.object.is_none()));
        for edge in &scene.edges[..12] {
            assert!(
                edge.selection_id().is_none()
                    && edge.object.is_none()
                    && edge.locked_owner.is_some()
            );
        }
        let line = &scene.edges[12];
        assert_eq!(line.selection_id().as_ref(), scene.groups.first());
        assert!(line.id.is_none() && line.locked_owner.is_none());
    }

    #[test]
    fn untagged_parts_of_closed_groups_follow_the_default_layer() {
        let scene = view(json!([
            {"op":"define_layer","name":"shell"},
            {"op":"activate_layer","name":"shell"},
            {"op":"box","size":[1000,2000,3000]},
            {"op":"set_layer_state","name":"Layer 0","visible":false}
        ]));
        assert!(scene.edges.is_empty() && scene.triangles.is_empty());
    }
}

#[cfg(test)]
#[test]
fn file_units_control_input_and_dimension_style_controls_annotations() {
    use crate::native::{Job, Projects};
    use serde_json::json;
    let mut file: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/model/measured.fm")).unwrap();
    file["scene"]["units"] = json!({"length":"mm","precision":0,"angle":"grad","decimal":","});
    let style = &mut file["scene"]["dimension_style"];
    style["units"] = json!("cm");
    style["decimals"] = json!(1);
    style["show_unit"] = json!(false);
    style["ends"] = json!("tick");
    style["font_size"] = json!(17);
    style["color"] = json!([11, 33, 55]);
    let host = Projects::default();
    let bytes = serde_json::to_vec(&file).unwrap();
    let opened = host
        .run(Job::Open {
            name: "units.fm".into(),
            bytes,
        })
        .unwrap();
    assert_eq!(opened.units.parse_native("length", "250"), Some(0.25));
    assert_eq!(opened.units.parse_native("length", "1,5 m"), Some(1.5));
    assert_eq!(opened.units.length.format(1.5), "1500 mm");
    assert!(
        (opened.units.parse_native("angle", "100").unwrap() - std::f64::consts::FRAC_PI_2).abs()
            < 1e-12
    );
    assert_eq!(
        opened.units.parse_native("angle", "90deg"),
        Some(std::f64::consts::FRAC_PI_2)
    );
    let scene = opened.mesh.unwrap();
    assert_eq!(scene.dimensions[0].label, "200,0");
    assert!(matches!(scene.dimension_ends, DimensionEnds::Tick));
    assert_eq!(scene.dimension_ink.color, [11, 33, 55]);
    assert_eq!(scene.dimension_ink.font_size, 17);
    let saved = host
        .save(&opened.session, opened.revision.as_deref().unwrap(), None)
        .unwrap();
    let new: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    for key in ["units", "dimension_style", "dimensions"] {
        assert_eq!(new["scene"][key], file["scene"][key]);
    }
    file["scene"]["units"]["length"] = json!("unknown");
    assert!(
        host.run(Job::Open {
            name: "unsupported.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap()
        })
        .is_err()
    );
}
