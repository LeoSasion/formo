// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve a display pick in the same snapshot. A transform never has to
//! look up another edge by its position, object name or current selection.
use super::*;
use glam::DVec3;

#[derive(Debug, Clone, Copy)]
pub struct PlaneAnchor {
    pub(crate) position: [f64; 3],
    pub(crate) normal: [f64; 3],
}

impl From<ConstructionPoint> for PlaneAnchor {
    fn from(p: ConstructionPoint) -> Self {
        Self {
            position: p.position.map(f64::from),
            normal: p.normal.map(f64::from),
        }
    }
}

impl PlaneAnchor {
    pub(crate) fn display(self) -> ConstructionPoint {
        ConstructionPoint {
            position: self.position.map(|v| v as f32),
            normal: self.normal.map(|v| v as f32),
        }
    }

    pub(super) fn opposite(self, end: [f32; 3]) -> Self {
        let end = Vec3::from(end).as_dvec3();
        Self {
            position: (2. * DVec3::from(self.position) - end).to_array(),
            ..self
        }
    }

    pub(super) fn outline(self, end: [f64; 3]) -> [DVec3; 4] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // The same f64 normal must select the same in-plane axis even at
            // the X/Y fallback threshold. Suppress an unrepresentable outline.
            formo_core::model::display::sketch_rectangle(
                self.position,
                end,
                self.normal,
                None,
                false,
            )
            .unwrap_or([self.position; 4])
            .map(DVec3::from)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let center = DVec3::from(self.position);
            let [u, v] = rectangle_axes(self.display().normal).map(|p| p.as_dvec3());
            let span = DVec3::from(end) - center;
            let (du, dv) = (u * span.dot(u), v * span.dot(v));
            [center, center + du, center + du + dv, center + dv]
        }
    }

    pub(crate) fn angle_label(self, arm: [f64; 3], target: [f64; 3]) -> String {
        let angle = self.degrees(arm, target);
        let angle = if angle.abs() < 0.05 { 0. } else { angle };
        format!("{angle:.1}°")
    }

    pub(crate) fn degrees(self, arm: [f64; 3], target: [f64; 3]) -> f64 {
        let axis = DVec3::from(self.normal).normalize_or_zero();
        let radial = |position| {
            let v = DVec3::from_array(position) - DVec3::from(self.position);
            v - axis * v.dot(axis)
        };
        let (a, b) = (radial(arm), radial(target));
        axis.dot(a.cross(b)).atan2(a.dot(b)).to_degrees()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Default)]
pub(super) struct PickKey {
    slot: u32,
    index: u32,
}

#[cfg(not(target_arch = "wasm32"))]
impl PickKey {
    // Native drawing limits bound the occurrence, edge and triangle counts.
    // Slot zero is reserved for synthetic and deserialized display geometry.
    pub(super) fn new(slot: usize, index: usize) -> Self {
        Self {
            slot: u32::try_from(slot).expect("bounded native placements"),
            index: u32::try_from(index).expect("bounded native geometry"),
        }
    }

    fn source(self, scene: &Geometry) -> Option<(&formo_core::model::display::PickSource, usize)> {
        let slot = self.slot.checked_sub(1)? as usize;
        Some((scene.pick_sources.get(slot)?, self.index as usize))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct PickRefs<'a> {
    pub(super) edge: Option<&'a Edge>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) face: Option<&'a Triangle>,
}

impl Geometry {
    pub(super) fn pick_edge(&self, edge: &Edge) -> [DVec3; 2] {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((source, index)) = edge.pick_key.source(self)
            && let Some(points) = source.edge(index)
        {
            return points.map(DVec3::from);
        }
        edge.points.map(|p| Vec3::from(p).as_dvec3())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn pick_plane(&self, tri: &Triangle) -> Option<[[f64; 3]; 2]> {
        let (source, index) = tri.pick_key.source(self)?;
        source.plane(index)
    }

    /// Keep the winning inference. A free cursor position remains approximate,
    /// but a surface pick must stay on the original plane at any world offset.
    pub(super) fn resolve_pick(&self, hit: ConstructionHit<'_>) -> PlaneAnchor {
        let mut anchor = PlaneAnchor::from(hit.point);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some([origin, normal]) = hit.source.face.and_then(|t| self.pick_plane(t)) {
            anchor.normal = normal;
            if matches!(hit.inference, Some(Inference::Face)) {
                let p = DVec3::from(anchor.position);
                let n = DVec3::from(normal);
                anchor.position = (p - n * (p - DVec3::from(origin)).dot(n)).to_array();
            }
        }
        if let Some(edge) = hit.source.edge {
            let [a, b] = self.pick_edge(edge);
            let p = match hit.inference {
                Some(Inference::Endpoint) if edge.points[0] == hit.point.position => a,
                Some(Inference::Endpoint) if edge.points[1] == hit.point.position => b,
                Some(Inference::Midpoint) => a.midpoint(b),
                Some(Inference::Edge) if a != b => {
                    let t = (DVec3::from(anchor.position) - a).dot(b - a) / a.distance_squared(b);
                    a.lerp(b, t.clamp(0., 1.))
                }
                _ => return anchor,
            };
            anchor.position = p.to_array();
        }
        anchor
    }

    pub(super) fn plane_edge(&self, hit: ConstructionHit<'_>) -> Option<[f64; 3]> {
        let shown = hit.edge?;
        let [a, b] = hit
            .source
            .edge
            .map(|e| self.pick_edge(e))
            .unwrap_or_else(|| shown.map(|p| Vec3::from(p).as_dvec3()));
        (b - a).try_normalize().map(|v| v.to_array())
    }
}
