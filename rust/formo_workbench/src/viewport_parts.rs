// SPDX-License-Identifier: GPL-3.0-or-later
//! A selection belongs to a single original hit in the current drawing.
//! GPU membership and motion grips never become saved model data.
use super::*;

#[cfg(not(target_arch = "wasm32"))]
type StyleEdges = std::collections::BTreeMap<String, Vec<usize>>;

// The two context commands share one incidence query. Weak identities keep
// neither an old selection nor an old drawing alive, even across pane changes.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default)]
struct EdgeStyleCache {
    drawing: std::sync::Weak<Geometry>,
    selection: std::sync::Weak<PartSelection>,
    soften: Option<Arc<StyleEdges>>,
    harden: Option<Arc<StyleEdges>>,
}

#[derive(Clone, Debug)]
pub(crate) struct PartSelection {
    pub id: String,
    // Keep one original hit per owner. The latest hit supplies the M anchor.
    pub others: Vec<Arc<PartSelection>>,
    pub grip: LinkedGrip,
    pub faces: Vec<usize>,
    pub edges: Vec<usize>,
    pub vertices: Vec<(usize, Vec3)>,
    pub whole: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub clicks: u8,
    #[cfg(not(target_arch = "wasm32"))]
    pub additive: bool,
    pub center: Vec3,
    owner_bounds: [Vec3; 2],
    pub opening: Option<BoundaryGrip>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) dimension_vertices: std::sync::OnceLock<Vec<bool>>,
    // Mixed picks only. This mask excludes explicitly picked vertices.
    #[cfg(not(target_arch = "wasm32"))]
    copy_vertices: std::sync::OnceLock<Vec<bool>>,
    #[cfg(not(target_arch = "wasm32"))]
    edge_styles: std::sync::OnceLock<Arc<std::sync::Mutex<EdgeStyleCache>>>,
    #[cfg(not(target_arch = "wasm32"))]
    pixel: Pos2,
    #[cfg(not(target_arch = "wasm32"))]
    time: f64,
}

impl PartSelection {
    pub(crate) fn parts(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.others.iter().map(Arc::as_ref))
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        self.parts().map(|p| p.id.clone()).collect()
    }

    pub(crate) fn matches(&self, ids: &[String]) -> bool {
        self.parts().map(|p| &p.id).eq(ids.iter())
    }

    pub(crate) fn closed(&self) -> bool {
        self.whole && self.grip.kind == "object"
    }

    pub(crate) fn partial(&self) -> bool {
        self.parts().any(|part| !part.whole)
    }

    // A complete loose mesh still moves as a whole. Compacting it to an
    // owner ID during selection would lose explicitly selected vertices.
    pub(crate) fn requires_element_rows(&self) -> bool {
        self.parts().any(|part| !part.whole || !part.vertices.is_empty())
    }

    pub(crate) fn counts(&self) -> [usize; 3] {
        self.parts().fold([0; 3], |[v, e, f], p| {
            [v + p.vertices.len(), e + p.edges.len(), f + p.faces.len()]
        })
    }

    pub(super) fn bounds(&self) -> Option<Bounds> {
        edit::bounds_of(self.parts().flat_map(|p| p.owner_bounds))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn gather(mut parts: Vec<Arc<Self>>) -> BoundaryPick {
        // Keep an actual editable hit as the primary grip for local M.
        if parts.last().is_some_and(|p| p.closed())
            && let Some(i) = parts.iter().rposition(|p| !p.closed())
        {
            let last = parts.len() - 1;
            parts.swap(i, last);
        }
        let Some(first) = parts.pop() else {
            return BoundaryPick::ClearParts;
        };
        if parts.is_empty() {
            return BoundaryPick::Selected(first);
        }
        let mut combined = Arc::unwrap_or_clone(first);
        combined.others = parts;
        if !combined.additive {
            combined.clicks = 0;
        }
        let Some(bounds) = combined.bounds() else {
            return BoundaryPick::Blocked;
        };
        combined.center = bounds.center();
        BoundaryPick::Selected(Arc::new(combined))
    }

    // History rows have no click position. Reattach the original world hits
    // to freshly resolved rows, retaining the primary owner across UID sorting.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn with_prior_hits<'a>(
        self: Arc<Self>,
        hits: impl Iterator<Item = (&'a str, Option<PlaneAnchor>)>,
    ) -> Arc<Self> {
        let order: std::collections::HashMap<_, _> = hits.enumerate()
            .map(|(i, (id, hit))| (id, (i, hit)))
            .collect();
        if order.len() != self.others.len() + 1 || self.parts().any(|p| {
            order.get(p.id.as_str()).is_none_or(|(_, hit)| hit.is_none() != p.closed())
        }) {
            return self;
        }
        let mut first = Arc::unwrap_or_clone(self);
        let center = first.center;
        let mut rows = std::mem::take(&mut first.others);
        rows.push(Arc::new(first));
        rows.sort_unstable_by_key(|p| order[p.id.as_str()].0);
        for row in &mut rows {
            if let Some(anchor) = order[row.id.as_str()].1 {
                Arc::make_mut(row).grip.anchor = anchor;
            }
        }
        let mut primary = Arc::unwrap_or_clone(rows.remove(0));
        primary.center = center;
        primary.others = rows;
        Arc::new(primary)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn split_owners(
        &self,
    ) -> (
        Vec<String>,
        std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    ) {
        let mut whole = Vec::new();
        let mut parts = std::collections::BTreeMap::new();
        for owner in self.parts() {
            if owner.whole {
                whole.push(owner.id.clone());
            } else {
                parts.insert(owner.id.clone(), owner.elements());
            }
        }
        (whole, parts)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn motion_targets(&self) -> serde_json::Value {
        let mut rows = std::collections::BTreeMap::new();
        let mut placements = Vec::new();
        for p in self.parts() {
            if p.closed() {
                placements.push(&p.id);
            } else {
                rows.insert(&p.id, p.elements());
            }
        }
        let mut command = serde_json::json!({"parts":rows});
        if !placements.is_empty() {
            command["placements"] = serde_json::json!(placements);
        }
        command
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn by_owner(&self) -> std::collections::BTreeMap<String, Vec<formo_api::Element>> {
        self.parts().map(|p| (p.id.clone(), p.elements())).collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn elements(&self) -> Vec<formo_api::Element> {
        use formo_api::{Element, ElementKind};
        self.vertices
            .iter()
            .map(|&(index, _)| Element {
                index,
                kind: ElementKind::Vertex,
            })
            .chain(self.edge_face_elements())
            .collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn edge_face_elements(&self) -> impl Iterator<Item = formo_api::Element> {
        use formo_api::{Element, ElementKind};
        self.edges
            .iter()
            .map(|&index| Element {
                index,
                kind: ElementKind::Edge,
            })
            .chain(self.faces.iter().map(|&index| Element {
                index,
                kind: ElementKind::Face,
            }))
    }

    pub(crate) fn has_geometry(&self) -> bool {
        !self.edges.is_empty() || !self.faces.is_empty()
    }

    pub(crate) fn vertex(&self) -> Option<Vec3> {
        (self.others.is_empty()
            && self.vertices.len() == 1
            && self.edges.is_empty()
            && self.faces.is_empty())
        .then_some(self.center)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Geometry {
    // Both selection buttons use the same precedence. A guide can win
    // over a loose face, never an original edge, vertex or closed group.
    pub(super) fn selection_guide(
        &self,
        cursor: CursorProjection,
        object: Option<&str>,
        part: Option<&BoundaryPick>,
    ) -> Option<BoundaryPick> {
        if self.blocks_overlay_pick(object, part) {
            return None;
        }
        self.guide_pick(cursor)
    }

    pub(super) fn blocks_overlay_pick(&self, object: Option<&str>, part: Option<&BoundaryPick>) -> bool {
        object.is_some_and(|id| self.groups.contains(id) && !self.editable_sources.contains_key(id))
            || part.is_some_and(|hit| !matches!(hit, BoundaryPick::Selected(p) if p.grip.kind=="face"))
    }

    pub(super) fn selection_hit<'a>(
        &'a self,
        cursor: CursorProjection,
        hit: ConstructionHit<'a>,
    ) -> Option<ConstructionHit<'a>> {
        // Construction snaps reach farther than selection. A nearby group
        // edge must not turn the visible loose face under the pointer into
        // a whole-object selection or move. Respect locked and direct group hits.
        if hit.source.edge.is_some()
            && hit
                .object
                .is_some_and(|id| !self.editable_sources.contains_key(id))
            && let Some(target) = self.pick_target(Some(cursor), Some(cursor.ray()))
            && self.editable_sources.contains_key(&target)
        {
            return self
                .surface(cursor.ray())
                .filter(|f| f.object == Some(target.as_str()));
        }
        Some(hit)
    }

    pub(super) fn editable_pick(
        &self,
        cursor: CursorProjection,
        hit: ConstructionHit<'_>,
        selecting: bool,
    ) -> Option<BoundaryPick> {
        let Some(hit) = self.selection_hit(cursor, hit) else {
            return Some(BoundaryPick::Blocked);
        };
        self.editable_sources.get(hit.object?)?;
        Some(
            self.pick_element(cursor, &[], hit, selecting)
                .unwrap_or(BoundaryPick::Blocked),
        )
    }

    pub(super) fn part_pick(
        &self,
        cursor: CursorProjection,
        previous: Option<&PartSelection>,
        time: f64,
        delay: f64,
        radius: f32,
    ) -> Option<BoundaryPick> {
        let hit = self.linked_hit(cursor, InferenceOptions::default())?;
        let BoundaryPick::Linked(id, mut grip) = self.editable_pick(cursor, hit, true)? else {
            return Some(BoundaryPick::Blocked);
        };
        let source = self.pick_sources.get(*self.editable_sources.get(&id)?)?;
        let clicks = previous
            .filter(|p| {
                p.id == id
                    && p.grip.kind == grip.kind
                    && p.grip.index == grip.index
                    && p.pixel.distance(cursor.pointer) <= radius
                    && (0.0..=delay).contains(&(time - p.time))
                    && p.clicks < 3
            })
            .map_or(1, |p| p.clicks + 1);
        let element = formo_api::Element {
            index: grip.index,
            kind: match grip.kind {
                "face" => formo_api::ElementKind::Face,
                "edge" => formo_api::ElementKind::Edge,
                _ => formo_api::ElementKind::Vertex,
            },
        };
        let picked = source.selection(element, clicks)?;
        if clicks == 3 {
            grip.connected = true;
            grip.segments = picked
                .edges
                .iter()
                .filter(|&&i| source.visible_edge_softness(i).is_some())
                .map(|&i| {
                    Some((
                        source
                            .edge(i)?
                            .map(|p| Vec3::from_array(p.map(|x| x as f32))),
                        [true; 2],
                    ))
                })
                .collect::<Option<_>>()?;
        }
        let bounds = grip.moving_bounds(source, &picked.faces)?;
        let opening = if grip.kind == "edge" && picked.faces.is_empty() && clicks < 3 {
            match self.boundary_pick(cursor, &[]) {
                Some(BoundaryPick::Edge(owner, boundary))
                    if owner == id && boundary.edge == grip.index && !boundary.divider() =>
                {
                    Some(boundary)
                }
                _ => None,
            }
        } else {
            None
        };
        let expand = clicks < 3
            && grip.kind == "edge"
            && (picked.edges.len() > 1 || !picked.faces.is_empty());
        let vertices = if grip.kind == "vertex" && clicks < 3 {
            vec![(grip.index, bounds.center())]
        } else {
            Vec::new()
        };
        let mut part = PartSelection {
            dimension_vertices: Default::default(),
            copy_vertices: Default::default(),
            edge_styles: Default::default(),
            vertices,
            id,
            others: vec![],
            grip,
            faces: picked.faces,
            edges: picked.edges,
            whole: self.drawing_frame.is_none() && picked.whole,
            clicks,
            additive: false,
            pixel: cursor.pointer,
            time,
            center: bounds.center(),
            owner_bounds: [bounds.min, bounds.max],
            opening,
        };
        if expand && !self.update_parts(&mut part) {
            return Some(BoundaryPick::Blocked);
        }
        Some(BoundaryPick::Selected(Arc::new(part)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Geometry {
    // Right-clicking an endpoint of a selected edge keeps the same command
    // target. A face alone does not select its rim. Compare vertex ordinals
    // in this occurrence rather than positions shared by different objects.
    fn selected_endpoint(&self, part: &PartSelection, vertex: usize) -> bool {
        if part.whole || part.vertices.iter().any(|&(i, _)| i == vertex) {
            return true;
        }
        if part.edges.is_empty() {
            return false;
        }
        let Some(source) = self
            .editable_sources
            .get(&part.id)
            .and_then(|&i| self.pick_sources.get(i))
        else {
            return false;
        };
        let edges: Vec<_> = part
            .edges
            .iter()
            .map(|&index| formo_api::Element {
                kind: formo_api::ElementKind::Edge,
                index,
            })
            .collect();
        source
            .selection_vertices(&edges)
            .is_some_and(|mask| mask.get(vertex) == Some(&true))
    }

    fn update_parts(&self, part: &mut PartSelection) -> bool {
        let Some(source) = self
            .editable_sources
            .get(&part.id)
            .and_then(|&i| self.pick_sources.get(i))
        else {
            return false;
        };
        let elements = part.elements();
        let Some(segments) = source.selection_segments(&elements) else {
            return false;
        };
        part.whole = self.drawing_frame.is_none()
            && source.selection_covers_mesh(part.edges.len(), part.faces.len());
        part.dimension_vertices.take();
        part.copy_vertices.take();
        part.edge_styles.take();
        part.grip.folds = source.selection_folds(&elements);
        part.grip.elements = elements;
        part.grip.connected = false;
        part.grip.segments = segments
            .into_iter()
            .map(|(edge, moving)| (edge.map(|p| Vec3::from_array(p.map(|x| x as f32))), moving))
            .collect();
        let Some(bounds) = part.grip.moving_bounds(source, &part.faces) else {
            return false;
        };
        part.center = bounds.center();
        part.owner_bounds = [bounds.min, bounds.max];
        part.opening = None;
        true
    }

    // Closed placements have an identity and a world outline, never mesh
    // row numbers. Keep preview strokes separate from the visible bounds.
    fn closed_rows<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Option<Vec<Arc<PartSelection>>> {
        let mut rows = std::collections::BTreeMap::new();
        for id in ids {
            if !self.closed_owners.contains(id) {
                return None;
            }
            rows.insert(id, (Vec::new(), None::<Bounds>));
        }
        if rows.is_empty() {
            return Some(vec![]);
        }
        for edge in &self.line_segments {
            if !edge.outside
                && !edge.decorative
                && let Some((lines, _)) = edge.object.as_deref().and_then(|id| rows.get_mut(id))
            {
                lines.push((self.pick_edge(edge).map(|p| p.as_vec3()), [true; 2]));
            }
        }
        // Hiding even a few edges can shrink the placement to a single
        // line or leave no strokes at all. Include displayed faces without
        // turning hidden edges or tessellation diagonals into preview lines.
        for t in &self.triangles {
            if t.native_face && !t.outside
                && let Some((_, bounds)) = t.object.as_deref().and_then(|id| rows.get_mut(id))
            {
                for p in t.points.map(Vec3::from_array) {
                    let b = bounds.get_or_insert(Bounds { min: p, max: p });
                    b.min = b.min.min(p);
                    b.max = b.max.max(p);
                }
            }
        }
        rows.into_iter()
            .map(|(id, (segments, faces))| {
                let lines = segments.iter().flat_map(|(line, _)| *line);
                let corners = faces.into_iter().flat_map(|b| [b.min, b.max]);
                let bounds = edit::bounds_of(lines.chain(corners))?;
                let center = bounds.center();
                Some(Arc::new(PartSelection {
                    id: id.to_owned(),
                    whole: true,
                    center,
                    owner_bounds: [bounds.min, bounds.max],
                    others: vec![],
                    vertices: vec![],
                    edges: vec![],
                    faces: vec![],
                    opening: None,
                    dimension_vertices: Default::default(),
                    copy_vertices: Default::default(),
                    edge_styles: Default::default(),
                    clicks: 0,
                    additive: false,
                    pixel: Pos2::ZERO,
                    time: f64::NEG_INFINITY,
                    grip: LinkedGrip {
                        folds: vec![],
                        kind: "object",
                        index: 0,
                        connected: false,
                        elements: vec![],
                        segments,
                        anchor: PlaneAnchor {
                            position: center.as_dvec3().to_array(),
                            x_hint: None,
                            normal: [0., 0., 1.],
                        },
                    },
                }))
            })
            .collect()
    }

    pub(super) fn combine_hits(
        &self,
        previous: Option<&PartSelection>,
        owners: &[String],
        pick: Option<BoundaryPick>,
        hits: &[String],
        mods: egui::Modifiers,
    ) -> Option<BoundaryPick> {
        if pick.is_none()
            && (mods.ctrl || mods.shift)
            && previous.is_some_and(PartSelection::requires_element_rows)
            && !hits.is_empty()
        {
            let Some(added) = self.closed_rows(hits.iter().map(String::as_str)) else {
                return Some(BoundaryPick::IncompatibleParts);
            };
            return self.combine_parts(previous, owners, Some(PartSelection::gather(added)), mods);
        }
        self.combine_parts(previous, owners, pick, mods)
    }

    pub(super) fn combine_parts(
        &self,
        previous: Option<&PartSelection>,
        owners: &[String],
        pick: Option<BoundaryPick>,
        mods: egui::Modifiers,
    ) -> Option<BoundaryPick> {
        use BoundaryPick::*;
        if !mods.ctrl && !mods.shift {
            return pick;
        }
        let Some(Selected(mut next)) = pick else {
            return if previous.is_some_and(PartSelection::requires_element_rows) && pick.is_none() {
                Some(IncompatibleParts)
            } else {
                pick
            };
        };
        // Additive clicks accumulate the face, its boundary, then its
        // connected set. Shift changes membership on each individual hit.
        if mods.ctrl && !mods.shift {
            Arc::make_mut(&mut next).additive = true;
        } else {
            Arc::make_mut(&mut next).clicks = 0;
        }
        let mut parts = if let Some(prev) = previous {
            let mut primary = prev.clone();
            // Keep the grip for M, but an intervening group hit ends a
            // run of Ctrl-clicks on the local face, even on subtraction.
            if next.closed() {
                primary.clicks = 0;
            }
            let mut parts = std::mem::take(&mut primary.others);
            primary.center = primary.bounds()?.center();
            parts.push(Arc::new(primary));
            parts
        } else if owners.is_empty() {
            return Some(if mods.ctrl && mods.shift {
                ClearParts
            } else {
                Selected(next)
            });
        } else if owners
            .iter()
            .any(|id| self.editable_sources.contains_key(id))
        {
            // Ctrl+A and complete mixed selections store only root IDs.
            // Reconstruct every row before subtracting a single hit.
            let Some(Selected(rows)) = self.select_rows(owners, false, &[], None, None) else {
                return Some(IncompatibleParts);
            };
            if rows.partial() || rows.parts().count() != owners.len() {
                return Some(IncompatibleParts);
            }
            let mut primary = Arc::unwrap_or_clone(rows);
            let mut parts = std::mem::take(&mut primary.others);
            primary.center = primary.bounds()?.center();
            parts.push(Arc::new(primary));
            parts
        } else {
            let Some(parts) = self.closed_rows(owners.iter().map(String::as_str)) else {
                return Some(IncompatibleParts);
            };
            parts
        };
        let mut incoming = Arc::unwrap_or_clone(next);
        let mut added = std::mem::take(&mut incoming.others);
        incoming.center = incoming.bounds()?.center();
        added.push(Arc::new(incoming));
        for hit in added {
            if let Some(i) = parts.iter().position(|p| p.id == hit.id) {
                let old = parts.remove(i);
                if hit.closed() && old.closed() {
                    if !mods.shift {
                        parts.push(old);
                    }
                    continue;
                }
                match self.combine_owner(&old, Arc::unwrap_or_clone(hit), mods) {
                    Ok(Some(p)) => parts.push(p),
                    Ok(None) => (),
                    Err(()) => return Some(Blocked),
                }
            } else if !(mods.ctrl && mods.shift) {
                parts.push(hit)
            }
        }
        Some(PartSelection::gather(parts))
    }

    fn combine_owner(
        &self,
        prev: &PartSelection,
        mut result: PartSelection,
        mods: egui::Modifiers,
    ) -> Result<Option<Arc<PartSelection>>, ()> {
        fn combine<T: Copy>(
            old: &[T],
            new: &mut Vec<T>,
            index: impl Fn(&T) -> usize,
            mods: egui::Modifiers,
        ) {
            let mut set: std::collections::BTreeMap<_, _> =
                old.iter().map(|v| (index(v), *v)).collect();
            for val in new.drain(..) {
                let i = index(&val);
                if mods.shift && set.remove(&i).is_some() {
                    continue;
                }
                if !(mods.shift && mods.ctrl) {
                    set.insert(i, val);
                }
            }
            new.extend(set.into_values());
        }
        combine(&prev.vertices, &mut result.vertices, |v| v.0, mods);
        combine(&prev.edges, &mut result.edges, |i| *i, mods);
        combine(&prev.faces, &mut result.faces, |i| *i, mods);
        if result.edges.is_empty() && result.faces.is_empty() && result.vertices.is_empty() {
            return Ok(None);
        }
        if !result.additive {
            result.clicks = 0;
        }
        if !self.update_parts(&mut result) {
            return Err(());
        }
        Ok(Some(Arc::new(result)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Geometry {
    // Use the same span, front clipping and circle chords as drawing.
    // A construction line extends to infinity and cannot fit inside a window.
    pub(super) fn box_guides(
        &self,
        frame: Frame,
        rect: Rect,
        area: Rect,
        crossing: bool,
    ) -> Vec<(usize, PlaneAnchor)> {
        let inside = |p| frame.screen(rect, p).is_some_and(|q| area.contains(q));
        let crosses = |segment| {
            frame
                .project_segment(rect, segment)
                .is_some_and(|[(_, a, _), (_, b, _)]| clip_segment(area, a, b).is_some())
        };
        self.guides
            .iter()
            .filter_map(|g| {
                let index = g.native_index?;
                g.id.as_ref()?;
                let center = Vec3::from_array(g.position);
                let anchor = match g.kind {
                    GuideKind::Point => inside(center).then_some(center)?,
                    GuideKind::Line => {
                        if !crossing {
                            return None;
                        }
                        let segment = guide_span(center, g.direction()?, frame, self.bounds);
                        if !crosses(segment) {
                            return None;
                        }
                        CursorProjection {
                            frame,
                            rect,
                            pointer: area.center(),
                        }
                        .nearest_on_segment(segment)?
                        .0
                    }
                    GuideKind::Circle => {
                        let normal = g.direction()?;
                        let u = normal.any_orthonormal_vector() * g.radius?;
                        let mut rim = radial_points(center, u, normal.cross(u), 64);
                        let hit = if crossing {
                            let mut prev = center + u;
                            rim.by_ref().skip(1).chain(std::iter::once(prev)).any(|p| {
                                let hit = crosses([prev, p]);
                                prev = p;
                                hit
                            })
                        } else {
                            rim.all(inside)
                        };
                        hit.then_some(center)?
                    }
                };
                Some((
                    index,
                    ConstructionPoint {
                        position: anchor.to_array(),
                        normal: Vec3::Z.to_array(),
                    }
                    .into(),
                ))
            })
            .collect()
    }

    pub(super) fn box_parts(
        &self,
        frame: Frame,
        rect: Rect,
        area: Rect,
        crossing: bool,
        owners: &[String],
        combining: bool,
    ) -> Option<BoundaryPick> {
        if self.editable_sources.is_empty() {
            return None;
        }
        let mut rows = std::collections::BTreeMap::<&str, (Vec<usize>, Vec<usize>)>::new();
        for e in &self.line_segments {
            let (Some(id), Some(index)) = (e.object.as_deref(), e.source_edge) else {
                continue;
            };
            if e.soft || !self.editable_sources.contains_key(id) {
                continue;
            }
            let [Some(a), Some(b)] = e.points.map(|p| frame.screen(rect, p.into())) else {
                continue;
            };
            if if crossing {
                clip_segment(area, a, b).is_some()
            } else {
                area.contains(a) && area.contains(b)
            } {
                rows.entry(id).or_default().0.push(usize::from(index));
            }
        }
        if crossing && rows.is_empty() {
            return None;
        }
        let mut visible = std::collections::HashSet::new();
        for t in &self.triangles {
            let (Some(id), Some(index)) = (t.object.as_deref(), t.source_face) else {
                continue;
            };
            let face = usize::from(index);
            if crossing {
                if rows.contains_key(id) {
                    visible.insert((id, face));
                }
                continue;
            }
            // A visible face can have hidden or softened rims. For a window,
            // test its original outer loop once, independent of drawn strokes
            // and any new triangle corners generated by section clipping.
            let Some(&source) = self.editable_sources.get(id) else {
                continue;
            };
            if !visible.insert((id, face)) {
                continue;
            }
            let source = &self.pick_sources[source];
            if !source.face_attributes(face).is_some_and(|a| a.hidden)
                && source.face_corners(face).all(|p| {
                    frame.screen(rect, Vec3::from_array(p.map(|v| v as f32)))
                        .is_some_and(|p| area.contains(p))
                })
            {
                rows.entry(id).or_default().1.push(face);
            }
        }
        if rows.is_empty() {
            return None;
        }
        let owners: std::collections::HashSet<_> = owners.iter().map(String::as_str).collect();
        let mut picked = Vec::new();
        // A complete leaf inside an open group is still editable geometry.
        // Preserve its original rows for M, regroup and confirmed deletion.
        // A whole loose mesh also needs its individual rows when toggling
        // or adding to an existing subelement selection.
        let mut keep_rows = combining || self.drawing_frame.is_some();
        let foreign: Vec<_> = owners
            .iter()
            .copied()
            .filter(|id| !rows.contains_key(id))
            .collect();
        for (id, (mut indices, mut faces)) in rows {
            indices.sort_unstable();
            indices.dedup();
            let source = &self.pick_sources[self.editable_sources[id]];
            if crossing {
                faces = source.faces_at_edges(&indices, true);
                faces.retain(|&i| visible.contains(&(id, i)));
            } else {
                faces.sort_unstable();
            }
            keep_rows |=
                !source.selection_covers_mesh(indices.len(), faces.len()) || !owners.contains(id);
            match self.edge_selection(id, indices, faces, area.center())? {
                BoundaryPick::Selected(p) => picked.push(p),
                other => return Some(other),
            }
        }
        if !keep_rows {
            return None;
        }
        if !foreign.is_empty() {
            let Some(closed) = self.closed_rows(foreign) else {
                return Some(BoundaryPick::IncompatibleParts);
            };
            picked.extend(closed);
        }
        Some(PartSelection::gather(picked))
    }

    pub(super) fn edge_selection(
        &self,
        id: &str,
        indices: Vec<usize>,
        faces: Vec<usize>,
        pixel: Pos2,
    ) -> Option<BoundaryPick> {
        self.row_selection(id, Vec::new(), indices, faces, pixel)
    }

    fn row_selection(
        &self,
        id: &str,
        vertices: Vec<(usize, [f64; 3])>,
        indices: Vec<usize>,
        faces: Vec<usize>,
        pixel: Pos2,
    ) -> Option<BoundaryPick> {
        let source = self.pick_sources.get(*self.editable_sources.get(id)?)?;
        let (kind, index, position) = if let Some(&(vertex, point)) = vertices.first() {
            ("vertex", vertex, point)
        } else if let Some(&edge) = indices.first() {
            ("edge", edge, source.edge(edge)?[0])
        } else {
            let face = *faces.first()?;
            let edge = *source.face_edges(&[face], true)?.first()?;
            ("face", face, source.edge(edge)?[0])
        };
        let mut part = PartSelection {
            dimension_vertices: Default::default(),
            copy_vertices: Default::default(),
            edge_styles: Default::default(),
            id: id.to_owned(),
            others: vec![],
            vertices: vertices
                .into_iter()
                .map(|(i, p)| (i, DVec3::from(p).as_vec3()))
                .collect(),
            edges: indices,
            faces,
            clicks: 0,
            additive: false,
            pixel,
            time: f64::NEG_INFINITY,
            center: Vec3::ZERO,
            owner_bounds: [Vec3::ZERO; 2],
            whole: false,
            opening: None,
            grip: LinkedGrip {
                folds: vec![],
                kind,
                index,
                connected: false,
                segments: vec![],
                elements: vec![],
                anchor: PlaneAnchor {
                    position,
                    x_hint: None,
                    normal: [0., 0., 1.],
                },
            },
        };
        if !self.update_parts(&mut part) {
            return Some(BoundaryPick::Blocked);
        }
        Some(BoundaryPick::Selected(Arc::new(part)))
    }
}

impl Viewport {
    pub(crate) fn can_copy_parts(&self, pick: &PartSelection) -> bool {
        pick.parts().all(|p| self.can_copy_part(p))
    }

    pub(crate) fn can_copy_part(&self, part: &PartSelection) -> bool {
        if part.vertices.is_empty() {
            return part.closed() || part.has_geometry();
        }
        #[cfg(target_arch = "wasm32")]
        return part.closed();
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !part.has_geometry() || part.closed() {
                return false;
            }
            let Some(source) = self
                .geometry
                .editable_sources
                .get(&part.id)
                .and_then(|&slot| self.geometry.pick_sources.get(slot))
            else {
                return false;
            };
            // Exclude the explicit vertices themselves from the mask. Only
            // original edge ends and face rings in this occurrence count.
            let mask = part.copy_vertices.get_or_init(|| {
                let rows: Vec<_> = part.edge_face_elements().collect();
                source.selection_vertices(&rows).unwrap_or_default()
            });
            part.vertices.iter().all(|&(i, _)| mask.get(i) == Some(&true))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Viewport {
    pub(crate) fn loose_layer_names(&self, id: &str) -> &[String] {
        self.geometry.loose_layers.get(id).map_or(&[], |names| names.as_ref())
    }

    /// A partial selection refers to original row indices, never to the
    /// triangles or cap strokes that happen to cover them in this view.
    pub(crate) fn visit_part_layers(&self, part: &PartSelection, mut visit: impl FnMut(&str)) {
        let Some(source) = self.geometry.editable_sources.get(&part.id)
            .and_then(|&slot| self.geometry.pick_sources.get(slot))
        else { return };
        for &edge in &part.edges {
            if let Some(layer) = source.edge_attributes(edge).and_then(|r| r.layer.as_deref()) {
                visit(layer);
            } else if source.edge(edge).is_some() {
                visit(formo_api::DEFAULT_LAYER);
            }
        }
        for &face in &part.faces {
            if let Some(layer) = source.face_attributes(face).and_then(|r| r.layer.as_deref()) {
                visit(layer);
            } else if source.face_corners(face).next().is_some() {
                visit(formo_api::DEFAULT_LAYER);
            }
        }
    }

    pub(crate) fn painted_face(&self, id: &str, face: usize) -> Option<formo_api::FaceAttributes> {
        let source = self
            .geometry
            .pick_sources
            .get(*self.geometry.editable_sources.get(id)?)?;
        Some(
            source
                .face_attributes(face)
                .cloned()
                .unwrap_or(formo_api::FaceAttributes {
                    face,
                    ..Default::default()
                }),
        )
    }

    // A face selection carries its entire outline for copy/group, including
    // already hidden seams. A new hide may record only the visible subset.
    pub(crate) fn hide_targets(&self, selected: &PartSelection) -> Option<serde_json::Value> {
        let mut rows = std::collections::BTreeMap::new();
        let mut placements = Vec::new();
        for p in selected.parts() {
            if p.closed() {
                placements.push(&p.id);
                continue;
            }
            let source = self
                .geometry
                .pick_sources
                .get(*self.geometry.editable_sources.get(&p.id)?)?;
            let items: Vec<_> = p
                .elements()
                .into_iter()
                .filter(|e| match e.kind {
                    formo_api::ElementKind::Vertex => false,
                    formo_api::ElementKind::Edge => source.visible_edge_softness(e.index).is_some(),
                    formo_api::ElementKind::Face => {
                        !source.face_attributes(e.index).is_some_and(|a| a.hidden)
                    }
                })
                .collect();
            if items.is_empty() {
                return None;
            }
            rows.insert(&p.id, items);
        }
        Some(serde_json::json!({"op":"hide_elements","parts":rows,"placements":placements}))
    }

    pub(crate) fn edges_to_style(
        &self,
        selected: &Arc<PartSelection>,
        soften: bool,
    ) -> Option<Arc<StyleEdges>> {
        if selected.others.is_empty() && selected.edges.is_empty() && selected.faces.len() < 2 {
            return None;
        }
        let mut cache = selected.edge_styles.get_or_init(Default::default).lock().ok()?;
        let drawing = Arc::downgrade(&self.geometry);
        let selection = Arc::downgrade(selected);
        if !cache.drawing.ptr_eq(&drawing) || !cache.selection.ptr_eq(&selection) {
            *cache = self.edge_style_changes(selected).unwrap_or_default();
            cache.drawing = drawing;
            cache.selection = selection;
        }
        if soften { cache.soften.clone() } else { cache.harden.clone() }
    }

    fn edge_style_changes(&self, selected: &PartSelection) -> Option<EdgeStyleCache> {
        let mut soften = Some(StyleEdges::new());
        let mut harden = Some(StyleEdges::new());
        for part in selected.parts() {
            let source = self
                .geometry
                .pick_sources
                .get(*self.geometry.editable_sources.get(&part.id)?)?;
            let mut edges = if part.faces.len() >= 2 {
                source.internal_face_edges(&part.faces)?
            } else {
                Vec::new()
            };
            if !part.edges.is_empty() {
                edges.extend_from_slice(&part.edges);
                edges.sort_unstable();
                edges.dedup();
            }
            let mut hard = Vec::new();
            let mut soft = Vec::new();
            for i in edges {
                let Some(is_soft) = source.visible_edge_softness(i) else {
                    // Reject stale indices. A hidden edge is valid, but
                    // Restore would reveal it as well as hardening it.
                    source.edge(i)?;
                    continue;
                };
                if source.edge_attributes(i).is_some_and(|a| a.protected) {
                    // Reject this entire operation across all owners, not
                    // just the protected seam. The other mode is independent.
                    if is_soft { harden = None } else { soften = None }
                } else if is_soft {
                    soft.push(i);
                } else {
                    hard.push(i);
                }
            }
            if !hard.is_empty() && let Some(rows) = &mut soften {
                rows.insert(part.id.clone(), hard);
            }
            if !soft.is_empty() && let Some(rows) = &mut harden {
                rows.insert(part.id.clone(), soft);
            }
        }
        let changes = |rows: Option<StyleEdges>| rows.filter(|r| !r.is_empty()).map(Arc::new);
        Some(EdgeStyleCache {
            soften: changes(soften),
            harden: changes(harden),
            ..Default::default()
        })
    }

    /// The placement handle is the minimum world corner, including hole
    /// boundaries. Keep original precision until subtracting the reference.
    pub(crate) fn clip_preview(
        &self,
        ids: &[String],
        part: Option<&PartSelection>,
    ) -> Option<([f64; 3], Vec<[[f32; 3]; 2]>)> {
        self.preview_at(ids, part, None)
    }

    pub(crate) fn preview_at(
        &self,
        ids: &[String],
        part: Option<&PartSelection>,
        pin: Option<[f64; 3]>,
    ) -> Option<([f64; 3], Vec<[[f32; 3]; 2]>)> {
        let mut lines = Vec::new();
        use glam::DVec3;
        let mut low = DVec3::splat(f64::INFINITY);
        let mut push = |line: [DVec3; 2]| {
            low = low.min(line[0]).min(line[1]);
            lines.push(line);
        };
        let mut owners: HashMap<_, _> = ids.iter().map(|id| (id, false)).collect();
        if let Some(parts) = part {
            for p in parts.parts() {
                if p.closed() {
                    continue;
                }
                owners.remove(&p.id)?;
                let source = self.copy_source(&p.id)?;
                let mut edges = source.face_edges(&p.faces, true)?;
                edges.extend_from_slice(&p.edges);
                edges.sort_unstable();
                edges.dedup();
                for edge in edges {
                    let line = source.edge(edge)?.map(DVec3::from);
                    if source.visible_edge_softness(edge).is_some() {
                        push(line);
                    }
                }
            }
        }
        if !owners.is_empty() {
            for edge in &self.geometry.line_segments {
                if let Some(found) = edge.object.as_ref().and_then(|id| owners.get_mut(id))
                    && !edge.decorative
                    && !edge.outside
                {
                    *found = true;
                    push(self.geometry.pick_edge(edge));
                }
            }
            if owners.values().any(|v| !*v) {
                return None;
            }
        }
        if !low.is_finite() {
            return None;
        }
        let low = pin.map_or(low, DVec3::from);
        Some((
            low.to_array(),
            lines
                .into_iter()
                .map(|line| line.map(|p| (p - low).as_vec3().to_array()))
                .collect(),
        ))
    }

    pub(crate) fn copy_source(&self, id: &str) -> Option<formo_core::model::display::PickSource> {
        self.geometry
            .pick_sources
            .get(*self.geometry.editable_sources.get(id)?)
            .cloned()
    }

    pub(crate) fn preserved_copy_rows(
        before: &formo_core::model::display::PickSource,
        scene: &RenderScene,
        id: &str,
    ) -> Option<Vec<formo_api::Element>> {
        let after = scene.pick_sources.get(*scene.editable_sources.get(id)?)?;
        before.preserved_copy_rows(after)
    }

    pub(crate) fn boundary_selection(
        &self,
        id: &str,
        grip: BoundaryGrip,
    ) -> Option<Arc<PartSelection>> {
        let BoundaryPick::Selected(part) =
            self.geometry
                .edge_selection(id, vec![grip.edge], vec![], self.last_rect.center())?
        else {
            return None;
        };
        let mut part = Arc::unwrap_or_clone(part);
        part.grip.anchor = PlaneAnchor {
            position: grip.anchor.position.map(f64::from),
            x_hint: None,
            normal: grip.anchor.normal.map(f64::from),
        };
        part.opening = Some(grip);
        Some(Arc::new(part))
    }

    pub(crate) fn copy_grip(&self, part: &PartSelection) -> Option<LinkedGrip> {
        if part.closed() {
            return Some(part.grip.clone());
        }
        let source = self
            .geometry
            .pick_sources
            .get(*self.geometry.editable_sources.get(&part.id)?)?;
        let mut indices = source.face_edges(&part.faces, true)?;
        indices.extend_from_slice(&part.edges);
        indices.sort_unstable();
        indices.dedup();
        let mut grip = part.grip.clone();
        grip.segments = indices
            .into_iter()
            .filter(|&i| source.visible_edge_softness(i).is_some())
            .map(|i| {
                Some((
                    source
                        .edge(i)?
                        .map(|p| Vec3::from_array(p.map(|x| x as f32))),
                    [true; 2],
                ))
            })
            .collect::<Option<_>>()?;
        Some(grip)
    }

    pub(crate) fn context_part(
        &self,
        pointer: Pos2,
        previous: Option<&Arc<PartSelection>>,
        target: Option<&str>,
    ) -> Option<BoundaryPick> {
        if self.geometry.editable_sources.is_empty() && self.geometry.guides.is_empty() {
            return None;
        }
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer,
        };
        let pick = self
            .geometry
            .part_pick(cursor, None, f64::NEG_INFINITY, 0., 0.);
        if let Some(guide) = self.geometry.selection_guide(cursor, target, pick.as_ref()) {
            return Some(guide);
        }
        let pick = pick?;
        if let BoundaryPick::Selected(p) = &pick
            && let Some(group) = previous
            && let Some(prev) = group.parts().find(|prev| prev.id == p.id)
            && match p.grip.kind {
                "face" => prev.faces.contains(&p.grip.index),
                "edge" => prev.edges.contains(&p.grip.index),
                "vertex" => self.geometry.selected_endpoint(prev, p.grip.index),
                _ => false,
            }
        {
            return Some(BoundaryPick::Selected(Arc::clone(group)));
        }
        Some(pick)
    }

    pub(crate) fn has_selectable_guides_or_dimensions(&self) -> bool {
        self.geometry.guides.iter().any(|g| g.id.is_some())
            || self
                .geometry
                .dimensions
                .iter()
                .any(|d| d.editable && d.source.is_some())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn selected_guides_editable(&self, guides: &GuideSelection) -> bool {
        self.visit_guide_layers(guides, |_| {})
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn visit_guide_layers(&self, guides: &GuideSelection, mut visit: impl FnMut(&str)) -> bool {
        guides.is_empty() || self.geometry.guides.iter()
            .filter(|g| g.id.is_some())
            .filter_map(|g| {
                let index = g.native_index.filter(|i| guides.contains_key(i))?;
                visit(g.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER));
                Some(index)
            })
            .eq(guides.keys().copied())
    }

    pub(crate) fn select_guide_rows(&self, include: impl Fn(usize) -> bool) -> GuideSelection {
        self.geometry
            .guides
            .iter()
            .filter_map(|g| {
                let index = g.native_index?;
                g.id.as_ref()?;
                if !include(index) {
                    return None;
                }
                let anchor = ConstructionPoint {
                    position: g.position,
                    normal: Vec3::Z.to_array(),
                };
                Some((index, (1, anchor.into())))
            })
            .collect()
    }

    pub(crate) fn select_guides_and_dimensions(
        &self,
        invert: bool,
        guides: &GuideSelection,
        dimensions: &[usize],
    ) -> (GuideSelection, Vec<usize>) {
        let guides = self.select_guide_rows(|index| !invert || !guides.contains_key(&index));
        let dimensions = self
            .geometry
            .dimensions
            .iter()
            .filter(|d| d.editable && d.source.is_some())
            .filter_map(Dimension::index)
            .filter(|index| !invert || dimensions.binary_search(index).is_err())
            .collect();
        (guides, dimensions)
    }

    // In an editing context, Select All and Invert use the same original
    // rows as a selection box. There is no camera or depth filter here.
    pub(crate) fn select_rows(
        &self,
        ids: &[String],
        invert: bool,
        old: &[String],
        previous: Option<&PartSelection>,
    ) -> Option<BoundaryPick> {
        self.geometry.select_rows(ids, invert, old, previous, None)
    }

    // Toggle a tree row without replacing a previous subset by its owner.
    // The outliner toggles whole rows, including when a subset of that row
    // was the primary hit and other meshes must retain their original grips.
    pub(crate) fn toggle_outliner_part(
        &self,
        previous: &PartSelection,
        id: &str,
    ) -> Option<BoundaryPick> {
        if previous.parts().any(|part| part.id == id) {
            let mut rows = previous.others.clone();
            rows.retain(|part| part.id != id);
            if previous.id != id {
                let mut primary = previous.clone();
                primary.others.clear();
                primary.center = primary.bounds()?.center();
                primary.clicks = 0;
                rows.push(Arc::new(primary));
            }
            return Some(PartSelection::gather(rows));
        }
        let row = self.select_rows(&[id.to_owned()], false, &[], None)?;
        let BoundaryPick::Selected(_) = row else {
            return None;
        };
        self.geometry.combine_parts(
            Some(previous),
            &previous.ids(),
            Some(row),
            egui::Modifiers::CTRL,
        )
    }

    pub(crate) fn copied_parts(
        &self,
        rows: formo_core::model::CopiedSelection,
    ) -> Option<Arc<PartSelection>> {
        self.visible_parts(rows.whole, &rows.parts, false)
    }

    // A copy may intentionally select just its visible rows. Restoring a
    // regroup instead requires every original row in this exact edit scope.
    // Never let an incomplete match become a move of the entire owner.
    pub(crate) fn regroup_parts(
        &self,
        rows: formo_core::model::CopiedSelection,
    ) -> Option<Arc<PartSelection>> {
        if rows.parts.is_empty() {
            return None;
        }
        let count = rows.whole.len() + rows.parts.len();
        let selected = self.visible_parts(rows.whole, &rows.parts, true)?;
        if selected.parts().count() != count {
            return None;
        }
        for owner in selected.parts() {
            if let Some(expected) = rows.parts.get(&owner.id) {
                // select_rows intersects the input with visible original
                // indices and deduplicates them. Any missing row changes
                // the count, including repeated vertices and stale faces.
                if expected.len() != owner.vertices.len() + owner.edges.len() + owner.faces.len() {
                    return None;
                }
            } else if !owner.closed() {
                // A complete leaf in an open group is still a local row.
                let g = &self.geometry;
                let source = g.pick_sources.get(*g.editable_sources.get(&owner.id)?)?;
                if !source.selection_covers_mesh(owner.edges.len(), owner.faces.len()) {
                    return None;
                }
            }
        }
        Some(selected)
    }

    fn visible_parts(
        &self,
        mut ids: Vec<String>,
        parts: &std::collections::BTreeMap<String, Vec<formo_api::Element>>,
        restore_vertices: bool,
    ) -> Option<Arc<PartSelection>> {
        ids.extend(parts.keys().cloned());
        let filter = RowFilter {
            parts,
            restore_vertices,
        };
        let BoundaryPick::Selected(parts) =
            self.geometry
                .select_rows(&ids, false, &[], None, Some(filter))?
        else {
            return None;
        };
        Some(parts)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct RowFilter<'a> {
    parts: &'a std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    restore_vertices: bool,
}

#[cfg(not(target_arch = "wasm32"))]
struct VertexRows<'a> {
    source: &'a formo_core::model::display::PickSource,
    endpoints: Vec<[usize; 2]>,
    points: std::collections::BTreeMap<usize, Option<[f64; 3]>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl VertexRows<'_> {
    fn observe(&mut self, scene: &Geometry, line: &Edge, edge: usize) {
        if line.outside || line.decorative || line.soft || line.points[0] == line.points[1] {
            return;
        }
        let Some((source, index)) = line.pick_key.source(scene) else {
            return;
        };
        if !std::ptr::eq(source, self.source)
            || index != edge
            || source.visible_edge_softness(edge) != Some(false)
        {
            return;
        }
        let Some(ends) = self.endpoints.get(edge) else {
            return;
        };
        let Some(points) = source.edge(edge) else {
            return;
        };
        let caps = line.caps.unwrap_or([true; 2]);
        for side in 0..2 {
            // A section cut may expose just one real endpoint. Its
            // intersection with the other end cannot supply a vertex.
            if caps[side]
                && points[side].map(|x| x as f32) == line.points[side]
                && let Some(slot) = self.points.get_mut(&ends[side])
            {
                *slot = Some(points[side]);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Geometry {
    fn select_rows(
        &self,
        ids: &[String],
        invert: bool,
        old: &[String],
        previous: Option<&PartSelection>,
        filter: Option<RowFilter<'_>>,
    ) -> Option<BoundaryPick> {
        let g = self;
        let mut vertices = std::collections::BTreeMap::new();
        if let Some(filter) = filter.as_ref().filter(|f| f.restore_vertices) {
            for (id, elements) in filter.parts {
                let points: std::collections::BTreeMap<_, _> = elements
                    .iter()
                    .filter(|e| e.kind == formo_api::ElementKind::Vertex)
                    .map(|e| (e.index, None))
                    .collect();
                if !points.is_empty() {
                    // First-use ordinals are private to the original mesh.
                    // Resolve once per occurrence, then scan visible lines once.
                    let source = g.pick_sources.get(*g.editable_sources.get(id)?)?;
                    let endpoints = source.bevel_vertices()?;
                    vertices.insert(
                        id.as_str(),
                        VertexRows {
                            source,
                            endpoints,
                            points,
                        },
                    );
                }
            }
        }
        let mut hits = std::collections::BTreeMap::new();
        let mut closed = vec![];
        let excluded: std::collections::HashSet<_> = old.iter().collect();
        for id in ids {
            if g.editable_sources.contains_key(id) {
                hits.insert(id.as_str(), (Vec::new(), Vec::new()));
            } else if g.closed_owners.contains(id) {
                if !invert || !excluded.contains(id) {
                    closed.push(id.as_str());
                }
            } else {
                return None;
            }
        }
        for line in &g.line_segments {
            if invert && line.soft {
                continue;
            }
            if let (Some(id), Some(index)) = (line.object.as_deref(), line.source_edge)
                && let Some((edges, _)) = hits.get_mut(id)
            {
                let index = usize::from(index);
                edges.push(index);
                if let Some(rows) = vertices.get_mut(id) {
                    rows.observe(g, line, index);
                }
            }
        }
        for triangle in &g.triangles {
            if let (Some(id), Some(index)) = (triangle.object.as_deref(), triangle.source_face)
                && let Some((_, faces)) = hits.get_mut(id)
            {
                faces.push(usize::from(index));
            }
        }
        if let Some(filter) = filter {
            use formo_api::{
                Element,
                ElementKind::{Edge, Face},
            };
            for (id, elements) in filter.parts {
                let (edges, faces) = hits.get_mut(id.as_str())?;
                let include: std::collections::HashSet<_> = elements.iter().copied().collect();
                edges.retain(|&index| include.contains(&Element { kind: Edge, index }));
                faces.retain(|&index| include.contains(&Element { kind: Face, index }));
                if edges.is_empty() && faces.is_empty() && !vertices.contains_key(id.as_str()) {
                    return None;
                }
            }
        }
        if invert {
            if let Some(previous) = previous.filter(|p| p.matches(old)) {
                for part in previous.parts() {
                    if let Some((edges, faces)) = hits.get_mut(part.id.as_str()) {
                        let selected: std::collections::HashSet<_> =
                            part.edges.iter().copied().collect();
                        edges.retain(|e| !selected.contains(e));
                        let selected: std::collections::HashSet<_> =
                            part.faces.iter().copied().collect();
                        faces.retain(|f| !selected.contains(f));
                    }
                }
            } else {
                for id in old {
                    hits.remove(id.as_str());
                }
            }
        }
        let mut parts = Vec::new();
        for (id, (mut edges, mut faces)) in hits {
            let points = match vertices.remove(id) {
                Some(rows) => rows
                    .points
                    .into_iter()
                    .map(|(index, point)| Some((index, point?)))
                    .collect::<Option<Vec<_>>>()?,
                None => Vec::new(),
            };
            if points.is_empty() && edges.is_empty() && faces.is_empty() {
                continue;
            }
            edges.sort_unstable();
            edges.dedup();
            faces.sort_unstable();
            faces.dedup();
            match g
                .row_selection(id, points, edges, faces, Pos2::ZERO)
                .unwrap_or(BoundaryPick::Blocked)
            {
                BoundaryPick::Selected(part) => parts.push(part),
                other => return Some(other),
            }
        }
        if !closed.is_empty() {
            let Some(rows) = g.closed_rows(closed) else {
                return Some(BoundaryPick::Blocked);
            };
            parts.extend(rows);
        }
        Some(PartSelection::gather(parts))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Viewport {
    /// Resolve original row attributes and effective owner defaults in the
    /// current drawing. Hidden rows have no visible stroke or triangle.
    pub(crate) fn match_parts(
        &self,
        original: &PartSelection,
        objects: &[crate::api::Object],
        layer: bool,
    ) -> Option<Arc<PartSelection>> {
        let g = &self.geometry;
        let owners: std::collections::HashMap<_, _> = objects
            .iter()
            .filter_map(|o| {
                let source = g.pick_sources.get(*g.editable_sources.get(&o.id)?)?;
                Some((o.id.as_str(), (o, source)))
            })
            .collect();
        let key = |id: &str, index: usize, face: bool| {
            let &(o, source) = owners.get(id)?;
            let attr = face.then(|| source.face_attributes(index)).flatten();
            Some(if layer {
                let explicit = if face {
                    attr.and_then(|a| a.layer.as_deref())
                } else {
                    source
                        .edge_attributes(index)
                        .and_then(|a| a.layer.as_deref())
                };
                Some(explicit.unwrap_or(&o.layer))
            } else {
                attr.and_then(|a| a.material.as_deref())
                    .or(o.material.as_deref())
            })
        };
        let mut keys = std::collections::HashSet::new();
        let closed: std::collections::HashSet<_> = original
            .parts()
            .filter(|p| p.closed())
            .map(|p| p.id.as_str())
            .collect();
        let mut paints = std::collections::HashSet::new();
        for o in objects.iter().filter(|o| closed.contains(o.id.as_str())) {
            if layer {
                keys.insert(Some(o.layer.as_str()));
            } else if let Some(name) = o.material.as_deref() {
                paints.insert(name);
            }
        }
        for p in original.parts() {
            for &i in &p.faces {
                keys.insert(key(&p.id, i, true)?);
            }
            if layer {
                for &i in &p.edges {
                    keys.insert(key(&p.id, i, false)?);
                }
            }
        }
        let mut hits = std::collections::BTreeMap::<&str, (Vec<usize>, Vec<usize>)>::new();
        for t in &g.triangles {
            if let (Some(id), Some(i)) = (t.object.as_deref(), t.source_face.map(usize::from))
                && key(id, i, true).is_some_and(|k| keys.contains(&k))
            {
                hits.entry(id).or_default().1.push(i);
            }
        }
        if layer {
            for e in &g.line_segments {
                if !e.soft
                    && let (Some(id), Some(i)) =
                        (e.object.as_deref(), e.source_edge.map(usize::from))
                    && key(id, i, false).is_some_and(|k| keys.contains(&k))
                {
                    hits.entry(id).or_default().0.push(i);
                }
            }
        }
        let mut parts = Vec::new();
        for (id, (mut edges, mut faces)) in hits {
            edges.sort_unstable();
            edges.dedup();
            faces.sort_unstable();
            faces.dedup();
            let BoundaryPick::Selected(p) = g.edge_selection(id, edges, faces, original.pixel)?
            else {
                return None;
            };
            parts.push(p);
        }
        // A group participates by its own layer or explicitly assigned
        // paint. Never match the faces behind its closed boundary.
        if layer || !paints.is_empty() {
            parts.extend(
                g.closed_rows(
                    objects
                        .iter()
                        .filter(|o| {
                            o.editable
                                && !o.hidden
                                && !o.locked
                                && g.closed_owners.contains(&o.id)
                                && if layer {
                                    keys.contains(&Some(o.layer.as_str()))
                                } else {
                                    o.material
                                        .as_deref()
                                        .is_some_and(|name| paints.contains(name))
                                }
                        })
                        .map(|o| o.id.as_str()),
                )?,
            );
        }
        if let Some(i) = parts.iter().position(|p| p.id == original.id) {
            let mut first = parts.remove(i);
            Arc::make_mut(&mut first).grip.anchor = original.grip.anchor;
            parts.push(first);
        }
        let BoundaryPick::Selected(result) = PartSelection::gather(parts) else {
            return None;
        };
        Some(result)
    }

    pub(crate) fn expand_parts(
        &self,
        original: &PartSelection,
        outline: bool,
    ) -> Option<Arc<PartSelection>> {
        let source = self
            .geometry
            .pick_sources
            .get(*self.geometry.editable_sources.get(&original.id)?)?;
        if !original.others.is_empty() {
            let mut parts = Vec::new();
            for p in original
                .others
                .iter()
                .map(Arc::as_ref)
                .chain(std::iter::once(original))
            {
                if p.closed() || outline && p.faces.is_empty() {
                    continue;
                }
                let mut one = p.clone();
                one.others.clear();
                parts.push(self.expand_parts(&one, outline)?);
            }
            let BoundaryPick::Selected(result) = PartSelection::gather(parts) else {
                return None;
            };
            return Some(result);
        }
        let mut next = original.clone();
        if outline {
            next.edges = source.bounding_edges(&next.faces)?;
            next.faces.clear();
        } else {
            let vertices: Vec<_> = next.vertices.iter().map(|&(v, _)| v).collect();
            let set = source.all_connected(&vertices, &next.edges, &next.faces)?;
            next.faces = set.faces;
            next.edges = set.edges;
        }
        next.vertices.clear();
        next.clicks = 0;
        self.geometry
            .update_parts(&mut next)
            .then(|| Arc::new(next))
    }
}
